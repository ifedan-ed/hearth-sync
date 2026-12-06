//! R27 as the lead ruled it on 2026-12-06 (docs/decisions.md): after a
//! restore of Hearth (a new epoch, 6.8) the engine drops every base of
//! the mount, and may take one up again only for content it has read
//! since. A file it cannot read at that moment (denied, held open by a
//! program, behind a root that is away) stays without a base and listed
//! until it is read; then 3.5's creation row decides: equal content is
//! adopted with no transfer, different content kept (sent up, or a
//! conflict copy beside Hearth's). The simulator's seeds 22935 (no file
//! visible at all), 22967 (held open after a restore), 23051 (denied
//! after a restore, with a change the engine never read) and the restore
//! half of 20530 and 22968 (a base re-taken from the hash of an older
//! read). Before the fix each scene below took the base from the hash the
//! engine held from before the restore.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::testkit::run_to_idle;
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

/// How the file is kept from the engine after the restore.
#[derive(Clone, Copy, Debug)]
enum Unread {
    /// The disk refuses the read (access rules).
    Denied,
    /// A program holds the file open without sharing (reads refused).
    Held,
    /// The sync root is away: no file is visible at all.
    RootAway,
}

/// `d/f4.txt` synced with "c2"; then `edit` (if any) written on the disk
/// without the engine being told, Hearth restored (a new epoch), and the
/// file kept from every read as `how` says. The engine runs until it is
/// idle; the base must not come back.
fn restored_over_an_unread_file(seed: u64, edit: Option<&[u8]>, how: Unread) {
    let tag = format!("edit {:?}, {how:?}", edit.map(String::from_utf8_lossy));
    let (mut w, mut e) = synced(seed, VolumeRules::WINDOWS, &[(&["d", "f4.txt"], b"c2")]);
    assert!(held_synced(&e), "{tag}: synced before the restore");
    if let Some(b) = edit {
        w.fs.write(&["d", "f4.txt"], b);
    }
    let path = LocalPath::from_strs(&["d", "f4.txt"]);
    match how {
        Unread::Denied => w.fs.denied.push(path),
        Unread::Held => w.fs.locked.push(path),
        Unread::RootAway => w.fs.set_root_present(false),
    }
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    // Paused (the root away) or idle: either way the run comes to rest.
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        !held_synced(&e),
        "{tag}: a base taken up again without a read: {:?}",
        listed(&e)
    );
    if !matches!(how, Unread::RootAway) {
        assert!(
            listed(&e).iter().any(|(_, p)| p == "d/f4.txt"),
            "{tag}: not listed: {:?}",
            listed(&e)
        );
    }
    assert_eq!(
        w.remote.read_path(&["d", "f4.txt"]).as_deref(),
        Some(&b"c2"[..]),
        "{tag}: Hearth's entry untouched"
    );
    // The read is allowed again: the file is read, and 3.5 decides.
    w.fs.denied.clear();
    w.fs.locked.clear();
    w.fs.set_root_present(true);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.resume();
    settle(&mut w, &mut e);
    w.clock.advance(3_600_000_000_000);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert!(held_synced(&e), "{tag}: adopted once read");
    if let Some(b) = edit {
        assert!(
            w.remote.files().values().any(|v| v == b),
            "{tag}: the edit reached Hearth: {:?}",
            w.remote.files().keys().collect::<Vec<_>>()
        );
    }
    assert_nothing_lost(&w, &[b"c2", edit.unwrap_or(b"c2")]);
}

/// Seed 22967: held open by a program after the restore.
#[test]
fn seed_22967_a_file_held_open_after_a_restore_is_not_taken_up_again() {
    restored_over_an_unread_file(22_967, None, Unread::Held);
}

/// Seed 23051's shape: denied after the restore.
#[test]
fn seed_23051_a_file_denied_after_a_restore_is_not_taken_up_again() {
    restored_over_an_unread_file(23_051, None, Unread::Denied);
}

/// Seed 22935: the root away during the restore, so no file is visible.
#[test]
fn seed_22935_no_base_is_taken_up_while_the_root_is_away() {
    restored_over_an_unread_file(22_935, None, Unread::RootAway);
}

/// Seed 23051 and 20530: a change the engine never read, then the
/// restore and a refusal: the older read's hash is not taken for the
/// file, and the change survives.
#[test]
fn seed_23051_an_unread_change_survives_a_restore_and_a_refusal() {
    restored_over_an_unread_file(23_052, Some(b"edited here"), Unread::Denied);
}

/// The same held open.
#[test]
fn seed_22967_an_unread_change_survives_a_restore_while_held_open() {
    restored_over_an_unread_file(22_968, Some(b"edited here"), Unread::Held);
}

/// The same behind a root that is away.
#[test]
fn seed_22935_an_unread_change_survives_a_restore_with_the_root_away() {
    restored_over_an_unread_file(22_936, Some(b"edited here"), Unread::RootAway);
}
