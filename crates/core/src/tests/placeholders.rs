//! A synced file or folder that another program turns into a placeholder
//! where it stands (a cloud drive that keeps the folder, Windows' data
//! deduplication): the person deleted nothing, so nothing is deleted on
//! Hearth. It is held and listed, and syncs again as an ordinary item (the
//! review of the Windows engine, finding 1: it was deleted on Hearth).

use super::*;
use crate::engine::Event;

const DAY_NS: i64 = 86_400_000_000_000;

fn world(seed: u64) -> (World, Engine<MemStore>) {
    let files: [(&[&str], &[u8]); 4] = [
        (&["a.txt"], b"a"),
        (&["docs", "b.txt"], b"b"),
        (&["docs", "in", "c.txt"], b"c"),
        (&["other", "d.txt"], b"d"),
    ];
    let (mut w, mut e) = setup(seed, VolumeRules::WINDOWS);
    w.fs.change_times = false;
    for (path, bytes) in files {
        w.remote.client_write(path, bytes);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Everything is read, a day passes, and everything is read again.
fn a_day_later(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..3 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(w, e);
        w.clock.advance(DAY_NS / 3);
        settle(w, e);
    }
}

fn listed(e: &Engine<MemStore>) -> BTreeMap<String, String> {
    let problems = e.observe().expect("observable").problems;
    problems.into_iter().map(|p| (p.path, p.reason)).collect()
}

fn told(e: &Engine<MemStore>) -> Vec<String> {
    listed(e).into_keys().collect()
}

fn hearth(w: &World) -> Vec<String> {
    w.remote.files().into_keys().collect()
}

const ALL: [&str; 4] = ["a.txt", "docs/b.txt", "docs/in/c.txt", "other/d.txt"];

/// What a person does to the rest of the folder still syncs.
fn the_rest_syncs(w: &mut World, e: &mut Engine<MemStore>, name: &str) {
    w.fs.write(&["other", name], b"new");
    a_day_later(w, e);
    assert_eq!(
        w.remote.read_path(&["other", name]).as_deref(),
        Some(&b"new"[..])
    );
    w.fs.remove(&["other", name]);
    a_day_later(w, e);
    assert!(w.remote.read_path(&["other", name]).is_none(), "removed");
}

#[test]
fn a_file_turned_into_a_placeholder_is_held_and_not_deleted_on_hearth() {
    let (mut w, mut e) = world(1);
    w.fs.set_placeholder(&["a.txt"], true);
    a_day_later(&mut w, &mut e);
    assert_eq!(hearth(&w), ALL);
    let said = listed(&e);
    assert_eq!(said.len(), 1, "{said:?}");
    let why = said.get("a.txt").expect("listed by its path");
    assert!(why.starts_with("not deleted on Hearth: another"), "{why}");
    the_rest_syncs(&mut w, &mut e, "n1.txt");
    assert_eq!(hearth(&w), ALL);
    assert_eq!(told(&e), ["a.txt"]);

    w.fs.set_placeholder(&["a.txt"], false);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    w.fs.write(&["a.txt"], b"edited here");
    a_day_later(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_converged(&w, &e);
}

#[test]
fn a_folder_turned_into_a_placeholder_keeps_everything_below_it() {
    for told_of in [&["docs", "in"][..], &["docs"][..], &[][..]] {
        let (mut w, mut e) = world(2);
        w.fs.set_placeholder(&["docs"], true);
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(
            told_of,
        )));
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), ALL, "{told_of:?}");
        assert!(told(&e).contains(&"docs".to_owned()), "{:?}", listed(&e));
        the_rest_syncs(&mut w, &mut e, "n2.txt");
        assert_eq!(hearth(&w), ALL, "{told_of:?}");

        // Changed out of the engine's sight: sent once it is a folder again.
        w.fs.set_placeholder(&["docs"], false);
        w.fs.write(&["docs", "in", "c.txt"], b"edited out of sight");
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.read_path(&["docs", "in", "c.txt"]).as_deref(),
            Some(&b"edited out of sight"[..])
        );
    }
}

/// The program is started again meanwhile: what it held in memory is read
/// again from the disk.
#[test]
fn a_start_holds_them_again() {
    let (mut w, mut e) = world(3);
    w.fs.set_placeholder(&["a.txt"], true);
    w.fs.set_placeholder(&["docs"], true);
    for _ in 0..2 {
        let cfg = e.config().clone();
        e = Engine::new(e.into_store(), cfg).expect("valid settings");
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), ALL);
        assert_eq!(told(&e), ["a.txt", "docs"]);
    }
    w.fs.set_placeholder(&["a.txt"], false);
    w.fs.set_placeholder(&["docs"], false);
    a_day_later(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// An editor saved the file as a new one before the cloud drive took it:
/// another item, at the name of the known one. And a file moved and then
/// taken: known by its identity.
#[test]
fn a_new_file_at_the_name_and_a_moved_file_are_held_too() {
    let (mut w, mut e) = world(4);
    w.fs.remove(&["a.txt"]);
    w.fs.write(&["a.txt"], b"saved anew");
    w.fs.set_placeholder(&["a.txt"], true);
    w.fs.rename(&["docs", "b.txt"], &["other", "b.txt"]);
    w.fs.set_placeholder(&["other", "b.txt"], true);
    a_day_later(&mut w, &mut e);
    assert_eq!(hearth(&w), ALL);
    let said = told(&e);
    assert!(said.contains(&"a.txt".to_owned()), "{said:?}");
    assert!(said.contains(&"docs/b.txt".to_owned()), "{said:?}");

    w.fs.set_placeholder(&["a.txt"], false);
    w.fs.set_placeholder(&["other", "b.txt"], false);
    a_day_later(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        hearth(&w),
        ["a.txt", "docs/in/c.txt", "other/b.txt", "other/d.txt"]
    );
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"saved anew"[..])
    );
}

/// Hearth changes the held items: nothing is written to or removed from
/// the placeholders, and it all comes down once they are ordinary items.
#[test]
fn changes_on_hearth_wait_for_the_ordinary_item() {
    let (mut w, mut e) = world(5);
    w.fs.set_placeholder(&["a.txt"], true);
    w.fs.set_placeholder(&["docs"], true);
    w.remote.client_write(&["a.txt"], b"edited on Hearth");
    w.remote.client_write(&["docs", "b.txt"], b"b on Hearth");
    w.remote.client_delete(&["docs", "in", "c.txt"]);
    a_day_later(&mut w, &mut e);
    assert!(w.fs.exists(&["a.txt"]) && w.fs.exists(&["docs"]));
    assert!(told(&e).contains(&"a.txt".to_owned()), "{:?}", listed(&e));
    w.fs.set_placeholder(&["a.txt"], false);
    w.fs.set_placeholder(&["docs"], false);
    a_day_later(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["a.txt"]).as_deref(),
        Some(&b"edited on Hearth"[..])
    );
    assert!(!w.fs.exists(&["docs", "in", "c.txt"]));
}

/// A file made here and taken at any step of its way to Hearth is listed,
/// and is there, whole, once it can be read.
#[test]
fn a_new_file_taken_before_it_was_sent_is_sent_later() {
    let mut unsent = 0;
    for steps in 0..40 {
        let (mut w, mut e) = world(6);
        w.fs.write(&["n.txt"], b"new");
        e.notify(Event::WatcherOverflow);
        for _ in 0..steps {
            let _ = step_or_wake(&mut w, &mut e);
        }
        w.fs.set_placeholder(&["n.txt"], true);
        a_day_later(&mut w, &mut e);
        let why = listed(&e).remove("n.txt").expect("listed");
        assert!(why.contains("another program"), "after {steps}: {why}");
        unsent += usize::from(why.starts_with("not sent to Hearth"));
        w.fs.set_placeholder(&["n.txt"], false);
        a_day_later(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert!(hearth(&w).contains(&"n.txt".to_owned()), "after {steps}");
    }
    assert!(unsent > 0, "no stop fell between its read and its upload");
}

/// The person deletes the placeholder: that is a delete, and goes to
/// Hearth, with no listing left.
#[test]
fn a_placeholder_the_person_deletes_is_deleted_on_hearth() {
    let (mut w, mut e) = world(7);
    w.fs.set_placeholder(&["a.txt"], true);
    a_day_later(&mut w, &mut e);
    assert_eq!(hearth(&w), ALL);
    w.fs.remove(&["a.txt"]);
    a_day_later(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(hearth(&w), ALL[1..]);
}

/// A held file is moved over another synced file ("replace"): the name is
/// that file's, and the moved one is known there by its identity (the
/// second review of the Windows engine, A: it was deleted on Hearth).
#[test]
fn a_placeholder_moved_over_another_file_is_still_held() {
    for held_before in [true, false] {
        let (mut w, mut e) = world(8);
        if held_before {
            w.fs.set_placeholder(&["a.txt"], true);
            a_day_later(&mut w, &mut e);
        }
        w.fs.remove(&["other", "d.txt"]);
        w.fs.rename(&["a.txt"], &["other", "d.txt"]);
        w.fs.set_placeholder(&["other", "d.txt"], true);
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), ALL, "held before: {held_before}");
        assert!(told(&e).contains(&"a.txt".to_owned()), "{:?}", listed(&e));
        the_rest_syncs(&mut w, &mut e, "n3.txt");
        assert_eq!(hearth(&w), ALL, "held before: {held_before}");

        w.fs.set_placeholder(&["other", "d.txt"], false);
        a_day_later(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(hearth(&w), ALL[1..]);
        assert_eq!(
            w.remote.read_path(&["other", "d.txt"]).as_deref(),
            Some(&b"a"[..])
        );
    }
}

/// The same of a folder, renamed to a name just freed or to a new one,
/// with everything below it, also what a read had found out of sight.
#[test]
fn a_placeholder_folder_renamed_keeps_everything_below_it() {
    for to in ["other", "moved"] {
        for told_of in [&[][..], &["docs"][..], &["docs", "in"][..]] {
            let (mut w, mut e) = world(9);
            let hint = || Event::FolderChanged(crate::names::LocalPath::from_strs(told_of));
            w.fs.set_placeholder(&["docs"], true);
            e.notify(hint());
            a_day_later(&mut w, &mut e);
            if to == "other" {
                w.fs.remove(&["other"]);
            }
            w.fs.rename(&["docs"], &[to]);
            e.notify(hint());
            a_day_later(&mut w, &mut e);
            assert_eq!(hearth(&w), ALL, "{to} {told_of:?}");
            assert!(told(&e).contains(&"docs".to_owned()), "{:?}", listed(&e));

            w.fs.set_placeholder(&[to], false);
            a_day_later(&mut w, &mut e);
            assert_empty(&listed(&e));
            assert_converged(&w, &e);
            assert_eq!(
                w.remote.read_path(&[to, "in", "c.txt"]).as_deref(),
                Some(&b"c"[..]),
                "{to} {told_of:?}"
            );
            assert!(w.remote.read_path(&["docs", "b.txt"]).is_none());
        }
    }
}
