//! A file the engine could not read is never recorded as synced (I12,
//! R5, R22; the simulator's seed 21655). After a lost database, without
//! a base, a file is one item with Hearth's entry only when its content
//! was read and found equal. One whose read the disk refuses (or that a
//! program holds open) is listed, and Hearth's entry at its name waits,
//! until it is read; then an edit the person made is kept (sent up, or
//! a conflict copy beside Hearth's).

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Whether the store holds `d/f4.txt` as synced.
fn held_synced(e: &Engine<MemStore>) -> bool {
    e.observe().expect("observable").nodes.iter().any(|n| {
        n.local_path.as_ref().map(LocalPath::display).as_deref() == Some("d/f4.txt")
            && n.synced.is_some()
    })
}

/// `d/f4.txt` synced with "c2"; then `edit` (if any) written on the disk,
/// the file refused to every read (`held`: held open by a program
/// instead), and the database lost.
fn lost_database_over_an_unread_file(
    seed: u64,
    edit: Option<&[u8]>,
    held: bool,
) -> (World, Engine<MemStore>) {
    let (mut w, e) = synced(seed, VolumeRules::WINDOWS, &[(&["d", "f4.txt"], b"c2")]);
    drop(e);
    if let Some(b) = edit {
        w.fs.write(&["d", "f4.txt"], b);
    }
    let path = LocalPath::from_strs(&["d", "f4.txt"]);
    if held {
        w.fs.in_use.push(path);
    } else {
        w.fs.denied.push(path);
    }
    let e = Engine::new(new_store(&mut w), World::config(VolumeRules::WINDOWS))
        .expect("valid settings");
    (w, e)
}

fn scene(seed: u64, edit: Option<&[u8]>, held: bool) {
    let tag = format!("edit {:?}, held {held}", edit.map(String::from_utf8_lossy));
    let (mut w, mut e) = lost_database_over_an_unread_file(seed, edit, held);
    settle(&mut w, &mut e);
    assert!(
        !held_synced(&e),
        "{tag}: recorded as synced without a read: {:?}",
        listed(&e)
    );
    assert!(
        listed(&e).iter().any(|(_, p)| p == "d/f4.txt"),
        "{tag}: not listed: {:?}",
        listed(&e)
    );
    assert_eq!(
        w.remote.read_path(&["d", "f4.txt"]).as_deref(),
        Some(&b"c2"[..]),
        "{tag}: Hearth's entry untouched"
    );
    // The read is allowed again: the file is read and decided.
    w.fs.denied.clear();
    w.fs.in_use.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    if let Some(b) = edit {
        assert!(
            w.remote.files().values().any(|v| v == b),
            "{tag}: the edit reached Hearth: {:?}",
            w.remote.files().keys().collect::<Vec<_>>()
        );
    }
}

/// The seed as it ran: the content is Hearth's, but it was never read.
#[test]
fn seed_21655_a_file_denied_to_every_read_is_not_taken_as_synced_after_a_lost_database() {
    scene(21_655, None, false);
}

/// The same with an edit made before the refusal: it must survive.
#[test]
fn seed_21655_an_edit_denied_to_every_read_survives_a_lost_database() {
    scene(21_656, Some(b"edited here"), false);
}

/// The same with the file held open by a program instead.
#[test]
fn seed_21655_an_edit_held_open_survives_a_lost_database() {
    scene(21_657, Some(b"edited here"), true);
}
