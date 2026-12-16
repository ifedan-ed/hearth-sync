//! E95, the lead's ruling of 2026-12-15 (the simulator's seeds 90343 and
//! 91805): a folder put in place of a file that Hearth edited.
//!
//! A file is synced. Hearth's copy is edited, and on the device the
//! person deletes the file and makes a folder of the same name, before
//! the device has seen the edit. A retype is a delete and a creation at
//! the same name (plan 3.5). The delete loses to Hearth's edit (row E),
//! so Hearth's file stays; and of a file and a folder at one name the
//! folder keeps the name, the file becoming a conflict copy on its own
//! side (3.5, creations; R11: a rename on Hearth with the file's
//! condition). So every device ends with the folder at the name and
//! Hearth's edited file beside it under a conflict copy's name, its
//! content whole. Before, the folder was renamed on the device and
//! Hearth's file took the name.

use super::*;
use crate::engine::Event;

/// The names in `files` that are conflict copies of `stem`, with their
/// contents.
fn copies_of<'a>(
    files: impl IntoIterator<Item = (&'a String, &'a Vec<u8>)>,
    stem: &str,
) -> Vec<(String, Vec<u8>)> {
    files
        .into_iter()
        .filter(|(n, _)| n.starts_with(stem) && n.contains("(conflict "))
        .map(|(n, b)| (n.clone(), b.clone()))
        .collect()
}

/// The scene: `at` (a file, synced) is edited on Hearth and replaced on
/// the device by a folder holding `inside` (a new file) when given.
fn folder_in_place_of_an_edited_file(seed: u64, rules: VolumeRules, at: &[&str], inside: bool) {
    let what = format!("{rules:?}, {at:?}, a file inside: {inside}");
    let (mut w, mut e) = synced(seed, rules, &[(at, b"synced"), (&["keep.txt"], b"k")]);
    w.remote.client_write(at, b"edited on Hearth");
    w.fs.remove(at);
    w.fs.mkdir_all(at);
    if inside {
        let mut p = at.to_vec();
        p.push("new.txt");
        w.fs.write(&p, b"the person's new file");
    }
    let from = w.remote.log.len();
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    // The folder has the name on both sides.
    assert!(
        w.fs.exists(at) && w.fs.read_file(at).is_none(),
        "{what}: the folder keeps its name on the device"
    );
    assert!(
        w.remote.id_at(at).is_some() && w.remote.read_path(at).is_none(),
        "{what}: the folder has the name on Hearth: {asked:?}"
    );
    // Hearth's edit is whole under a conflict copy's name, on both sides,
    // once.
    let stem = at.join("/");
    let stem = stem.rsplit_once('.').map_or(stem.as_str(), |(s, _)| s);
    let remote = w.remote.files();
    let on_hearth = copies_of(&remote, stem);
    assert_eq!(on_hearth.len(), 1, "{what}: {remote:?}\n{asked:?}");
    assert_eq!(on_hearth[0].1, b"edited on Hearth", "{what}");
    let local = w.fs.user_files();
    let on_device = copies_of(&local, stem);
    assert_eq!(on_device, on_hearth, "{what}: {local:?}");
    // By a rename of Hearth's entry: the edit was never sent from here,
    // and nothing was deleted on Hearth.
    assert!(
        !asked.iter().any(|r| r.starts_with("delete")),
        "{what}: {asked:?}"
    );
    assert!(
        e.observe().expect("observable").problems.is_empty(),
        "{what}: {:#?}",
        e.observe().expect("observable").problems
    );
    assert_nothing_lost(&w, &[b"edited on Hearth"]);
    assert_converged(&w, &e);
}

/// Seed 90343: the file is in a folder; the new folder is empty, and
/// with a file in it.
#[test]
fn e95_a_folder_put_in_place_of_a_file_hearth_edited_keeps_the_name() {
    let mut seed = 90_343;
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for inside in [false, true] {
            seed += 1;
            folder_in_place_of_an_edited_file(seed, rules, &["d1", "f8.txt"], inside);
        }
    }
}

/// Seed 91805: at the top of home, under a name with a zero-width space
/// and no extension.
#[test]
fn e95_the_same_at_the_top_of_home_under_a_name_with_a_zero_width_space() {
    folder_in_place_of_an_edited_file(91_805, VolumeRules::MACOS, &["ZERO\u{200b}WIDTH"], true);
}

/// The review of E95, finding 1: the person's new folder cannot be read
/// for a while (it is listed for that), and the engine is started again
/// before it can. A start has no memory of the refused read, and the
/// folder, which only waits for Hearth's file to leave its name, has no
/// plan of its own that would end its listing: it stayed listed
/// `refused` and Hearth's file `name_clash` against it, each for the
/// other, for good. Now the read that succeeds ends the listing it finds.
#[test]
fn e95_the_folder_listed_as_not_readable_before_a_start_is_read_and_keeps_the_name() {
    let at: &[&str] = &["d1", "f8.txt"];
    let (mut w, mut e) = synced(
        90_350,
        VolumeRules::LINUX,
        &[(at, b"synced"), (&["keep.txt"], b"k")],
    );
    w.remote.client_write(at, b"edited on Hearth");
    w.fs.remove(at);
    w.fs.mkdir_all(at);
    w.fs.write(&["d1", "f8.txt", "new.txt"], b"the person's new file");
    // The disk refuses the folder's listing, and the engine is stopped.
    w.fs.unlistable.push(crate::names::LocalPath::from_strs(at));
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let listed = |e: &Engine<MemStore>| -> Vec<(crate::tree::ProblemKind, String)> {
        e.observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect()
    };
    assert!(
        listed(&e).iter().any(|(_, p)| p == "d1/f8.txt"),
        "the folder is listed while it cannot be read: {:?}",
        listed(&e)
    );
    let mut e =
        Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings");
    w.fs.unlistable.clear();
    for _ in 0..3 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.clock.advance(3_600_000_000_000);
    }
    settle(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert!(
        w.remote.id_at(at).is_some() && w.remote.read_path(at).is_none(),
        "the folder has the name on Hearth"
    );
    assert_eq!(
        w.remote
            .read_path(&["d1", "f8.txt", "new.txt"])
            .as_deref(),
        Some(&b"the person's new file"[..])
    );
    assert_nothing_lost(&w, &[b"edited on Hearth"]);
    assert_converged(&w, &e);
}
