//! The volume's facts stored with the root and compared at every start
//! (docs/sync.md 3.8; docs/core-design.md, "The volume probe"): a start
//! whose facts differ from the stored ones stops, naming each change, and
//! nothing is synced until the person sets the root up again.

use super::*;
use crate::engine::PauseReason;
use crate::fs::Fs;
use crate::store::{MetaKey, Store, Write};
use crate::testkit::{FakeFs, kit_volume};

/// The facts record the store holds.
fn stored_facts(e: &Engine<MemStore>) -> Option<String> {
    e.store().meta(MetaKey::VolumeFacts).expect("readable")
}

/// The disk of `w` copied to a new kit volume with `rules`: the person's
/// files and the root's marker, under the same volume id, as a folder
/// copied whole to another disk whose number happens to match (the
/// marker and the volume id then cannot tell; only the facts can).
fn moved_to(w: &mut World, rules: VolumeRules) -> FakeFs {
    let mut to = FakeFs::new(rules);
    to.volume = w.fs.volume;
    for (path, bytes) in w.fs.user_files() {
        let parts: Vec<&str> = path.split('/').collect();
        to.write(&parts, &bytes);
    }
    let marker = w.fs.read_marker().expect("readable").expect("a marker");
    to.write_marker(&marker).expect("written");
    to
}

/// A first start stores the facts of the volume it was given; a start
/// with the same facts goes on.
#[test]
fn the_first_start_stores_the_facts_and_the_next_compares_them() {
    let (mut w, e) = synced(9101, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    assert_eq!(
        stored_facts(&e),
        Some(kit_volume(VolumeRules::LINUX).facts().record())
    );
    let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    w.remote.client_write(&["b.txt"], b"b");
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
}

/// The folder moved to another disk that answers otherwise (case folded,
/// two Unicode forms one name, a longer limit in UTF-16 units): the
/// start stops with the changes named, sends nothing to Hearth and
/// touches nothing on the disk; resuming with the same facts stops again;
/// the person's confirmation of a new root stores the new facts and syncs
/// on them.
#[test]
fn a_folder_moved_to_a_disk_that_answers_otherwise_stops_naming_the_changes() {
    let (mut w, e) = synced(
        9102,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["docs", "b.txt"], b"b")],
    );
    let mut store = e.into_store();
    w.fs = moved_to(&mut w, VolumeRules::MACOS);
    watch_durability(&mut w, &mut store);
    let disk_before = w.fs.user_files();
    let requests_before = w.remote.log.len();
    let mut e2 = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::VolumeChanged(changes)) = r else {
        panic!("expected a stop for the volume's facts, got {r:?}");
    };
    let facts: Vec<&str> = changes.iter().map(|c| c.fact.as_str()).collect();
    assert_eq!(
        facts,
        [
            "ascii_case_one_name",
            "accented_case_one_name",
            "forms_one_name",
            "angstrom_one_name",
            "long_s_one_name",
            "sharp_s_one_name",
            "name_lengths",
            "three_byte_255"
        ]
    );
    assert_eq!(
        changes[0].to_string(),
        "ascii_case_one_name: was no, now yes"
    );
    assert_eq!(w.fs.user_files(), disk_before, "the disk is untouched");
    assert!(
        w.remote.busy_requests_since(requests_before).is_empty(),
        "nothing was asked of Hearth: {:?}",
        w.remote.busy_requests_since(requests_before)
    );
    assert_eq!(
        stored_facts(&e2),
        Some(kit_volume(VolumeRules::LINUX).facts().record()),
        "the stored facts are not replaced by a start"
    );

    e2.resume();
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(r, Settled::Paused(PauseReason::VolumeChanged(_))),
        "{r:?}"
    );

    e2.confirm_replaced_root(&mut w.env()).expect("ok");
    assert_eq!(
        stored_facts(&e2),
        Some(kit_volume(VolumeRules::MACOS).facts().record())
    );
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
}

/// The same facts on a volume with another id: the root guard's own
/// answer, as before the facts were stored.
#[test]
fn the_same_facts_on_another_volume_id_is_the_root_guards_answer() {
    let (mut w, e) = synced(9103, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let mut store = e.into_store();
    let mut moved = moved_to(&mut w, VolumeRules::LINUX);
    moved.volume = w.fs.volume + 1;
    w.fs = moved;
    watch_durability(&mut w, &mut store);
    let mut e2 = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("no store failure");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
}

/// A store with no facts (a database of an older schema, or one lost)
/// records the facts of the start, and goes on.
#[test]
fn a_store_without_facts_records_the_starts() {
    let (mut w, e) = synced(9104, VolumeRules::WINDOWS, &[(&["a.txt"], b"a")]);
    let mut store = e.into_store();
    store
        .apply(vec![Write::DelMeta(MetaKey::VolumeFacts)])
        .expect("applied");
    let mut e2 = Engine::new(store, World::config(VolumeRules::WINDOWS)).expect("ok");
    w.remote.client_write(&["b.txt"], b"b");
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
    assert_eq!(
        stored_facts(&e2),
        Some(kit_volume(VolumeRules::WINDOWS).facts().record())
    );
}

/// Facts stored by an older question set are compared on the facts both
/// sets hold; the start goes on and stores the new record.
#[test]
fn facts_of_an_older_question_set_are_compared_on_what_both_hold() {
    let (mut w, e) = synced(9105, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let mut store = e.into_store();
    let now = kit_volume(VolumeRules::LINUX).facts().record();
    let older: Vec<&str> = now
        .lines()
        .filter(|l| !l.starts_with("time_grain_ns"))
        .map(|l| {
            if l.starts_with("questions\t") {
                "questions\t0"
            } else {
                l
            }
        })
        .collect();
    store
        .apply(vec![Write::PutMeta(MetaKey::VolumeFacts, older.join("\n"))])
        .expect("applied");
    let mut e2 = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
    assert_eq!(stored_facts(&e2), Some(now));
}

/// A root that cannot be read at a start is no answer about its volume
/// (the eighth review's F5, mutant V6): the engine pauses for the root
/// (`RootUnavailable`, I6), not for a changed volume, though the facts the
/// host gives this start differ from those stored; and nothing is
/// recorded over the stored facts.
#[test]
fn a_root_that_cannot_be_read_at_a_start_is_no_change_of_its_volume() {
    let (mut w, mut e) = setup(64_010, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"a");
    settle(&mut w, &mut e);
    let before = stored_facts(&e);
    assert!(before.is_some());
    let store = e.into_store();
    w.fs.set_root_present(false);
    let mut e2 = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("no store failure");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable), "{r:?}");
    assert_eq!(stored_facts(&e2), before);
}
