//! E84 (the simulator's seed 22768): a write Hearth answered, whose
//! record the store then lost to a power cut. The next life finds the
//! item on both sides with no record of it: the state of a lost database
//! (I12), the plan's 3.5 creation rows (two files of one name and one
//! content are adopted as one node, no transfer; two folders of one name
//! are one folder). The lead's ruling of 2026-12-05.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// The writes of the kit's Hearth that change something there.
const WRITES: [&str; 8] = [
    "create_file",
    "upload_start",
    "replace_content",
    "move",
    "delete_file",
    "delete_folder",
    "make_folder",
    "copy",
];

fn writes_since(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|r| WRITES.contains(&r.as_str()))
        .cloned()
        .collect()
}

/// Runs a change of the person's until Hearth holds `done` (the answer
/// given), then on for `more` steps, and cuts the power losing every
/// batch not yet durable; the next life settles. Hearth's answer stands
/// and the store has lost its record: the next life must take what both
/// sides hold as one, send nothing again, and list nothing.
fn cut_after_the_answer(
    seed: u64,
    more: usize,
    change: impl Fn(&mut World),
    done: impl Fn(&World) -> bool,
) -> (World, Engine<MemStore>, Vec<String>, usize) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.client_write(&["a", "f.txt"], b"f");
    w.remote.client_write(&["b", "g.txt"], b"g");
    settle(&mut w, &mut e);
    change(&mut w);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["b"])));
    for _ in 0..BOUND {
        if done(&w) {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(done(&w), "Hearth answered the write");
    for _ in 0..more {
        let _ = step_or_wake(&mut w, &mut e);
    }
    let mut store = e.into_store();
    let lost = store.lose_unsynced(0);
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let again = writes_since(&w, from);
    (w, e, again, lost)
}

fn check(name: &str, w: &World, e: &Engine<MemStore>, again: &[String], more: usize) {
    assert!(
        again.is_empty(),
        "{name}, {more} steps after the answer: sent again {again:?}"
    );
    assert!(
        w.remote.repeated.is_empty(),
        "{name}: refused and repeated {:?}",
        w.remote.repeated
    );
    assert!(
        !w.fs.user_files().keys().any(|k| k.contains(" (conflict ")),
        "{name}: a conflict copy {:?}",
        w.fs.user_files()
    );
    assert_converged(w, e);
}

/// The seed's shape: a file made on the device, its creation answered
/// Done, the record lost. Hearth and the device hold one file of one
/// content: adopted, no upload again (Hearth refused it 409 `exists`).
#[test]
fn a_file_made_whose_answer_was_lost_is_adopted() {
    for more in 0..6 {
        let (w, e, again, _) = cut_after_the_answer(
            66_000,
            more,
            |w| w.fs.write(&["n3"], b"c9"),
            |w| w.remote.files().contains_key("n3"),
        );
        check("a file made", &w, &e, &again, more);
    }
}

/// A folder made on the device with a file in it, both creations
/// answered, their records lost: one folder, one file, nothing made again.
#[test]
fn a_folder_made_whose_answer_was_lost_is_one_folder() {
    for more in 0..6 {
        let (w, e, again, _) = cut_after_the_answer(
            66_010,
            more,
            |w| w.fs.write(&["c", "h.txt"], b"h"),
            |w| w.remote.files().contains_key("c/h.txt"),
        );
        check("a folder made", &w, &e, &again, more);
    }
}

/// A file moved on the device, the move answered, the record lost.
#[test]
fn a_move_whose_answer_was_lost_is_not_sent_again() {
    for more in 0..6 {
        let (w, e, again, _) = cut_after_the_answer(
            66_020,
            more,
            |w| w.fs.rename(&["a", "f.txt"], &["b", "f.txt"]),
            |w| w.remote.files().contains_key("b/f.txt"),
        );
        check("a move", &w, &e, &again, more);
    }
}

/// A file removed on the device, the removal answered, the record lost.
#[test]
fn a_delete_whose_answer_was_lost_is_not_sent_again() {
    for more in 0..6 {
        let (w, e, again, _) = cut_after_the_answer(
            66_030,
            more,
            |w| w.fs.remove(&["a", "f.txt"]),
            |w| !w.remote.files().contains_key("a/f.txt"),
        );
        check("a delete", &w, &e, &again, more);
    }
}
