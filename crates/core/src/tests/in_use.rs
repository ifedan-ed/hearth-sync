//! 3.10's "file in use" (Hearth c609e721, the lead's ruling of
//! 2026-11-28): an item the disk reports in use is retried with the
//! backoff once, listed `in_use` at the second failure in a row, then
//! tried again on the slow timer and on any read of its folder. No retry
//! ever writes a download into a file in use (I2): the download waits with
//! its bytes, and its later tries are the swap alone, with no request.

use super::*;
use crate::engine::Event;
use crate::env::Clock;
use crate::names::LocalPath;
use crate::tree::{OpKind, ProblemKind};

fn kinds(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| (p.kind, p.path.clone()))
        .collect()
}

/// How many times the disk was asked for `call` so far.
fn calls(w: &World, call: &str) -> usize {
    w.fs.calls.iter().filter(|c| **c == call).count()
}

/// Steps until something is listed, and says how many times the disk was
/// asked for `call` meanwhile.
fn calls_until_listed(w: &mut World, e: &mut Engine<MemStore>, call: &str) -> usize {
    let before = calls(w, call);
    for _ in 0..BOUND {
        if !kinds(e).is_empty() {
            break;
        }
        step_or_wake(w, e);
    }
    calls(w, call) - before
}

/// Lets the slow timer's period pass and runs to idle again.
fn after_the_slow_timer(w: &mut World, e: &mut Engine<MemStore>) {
    let period = World::config(VolumeRules::WINDOWS).problem_retry_s;
    let t = w.clock.now_ns() + i64::try_from(period).expect("small") * 1_000_000_000 + 1;
    w.clock.set(t);
    settle(w, e);
}

/// The ruling's test. Hearth edits a synced file that another program
/// holds open on the device. The first refused swap is retried with the
/// backoff; the second lists it `in_use`. Over the slow periods that
/// follow (the runner waits them out) and a hint, the file is never
/// written into and nothing is downloaded again: each try is the swap
/// alone, with no request. When the program lets go, a read of the folder
/// brings the download in.
#[test]
fn in_use_a_download_waits_and_is_never_written_into() {
    let (mut w, mut e) = synced(1001, VolumeRules::WINDOWS, &[(&["d", "f.txt"], b"base")]);
    let swaps = calls(&w, "exchange");
    w.fs.in_use.push(LocalPath::from_strs(&["d", "f.txt"]));
    w.remote.client_write(&["d", "f.txt"], b"edited on Hearth");
    e.notify(Event::RemoteHint);
    let refused = calls_until_listed(&mut w, &mut e, "exchange");
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "d/f.txt".into())]);
    assert_eq!(refused, 2, "listed at the second refusal");
    let ops = e.observe().expect("ok").ops;
    assert!(
        ops.iter()
            .any(|o| o.kind == OpKind::Download && o.state == "Verified"),
        "the download waits with its bytes: {ops:?}"
    );
    let reads = w.remote.log.iter().filter(|r| *r == "read").count();
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    after_the_slow_timer(&mut w, &mut e);
    let tried = calls(&w, "exchange");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d", "f.txt"])));
    settle(&mut w, &mut e);
    assert!(calls(&w, "exchange") > tried, "a hint tries the swap again");
    assert!(calls(&w, "exchange") - swaps > 3, "the slow timer tries it");
    assert_eq!(
        w.fs.read_file(&["d", "f.txt"]).as_deref(),
        Some(&b"base"[..])
    );
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "d/f.txt".into())]);
    let asked = w.remote.busy_requests_since(from);
    assert!(
        asked.is_empty(),
        "a slow retry is never a download: {asked:?}"
    );
    w.fs.in_use.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["d", "f.txt"]).as_deref(),
        Some(&b"edited on Hearth"[..])
    );
    assert_eq!(
        w.remote.log.iter().filter(|r| *r == "read").count(),
        reads,
        "downloaded once"
    );
    assert!(kinds(&e).is_empty(), "{:?}", kinds(&e));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"base", b"edited on Hearth"]);
}

/// The person edits the file while it waits in use: the kept download's
/// next try finds the change and goes back to the planner, which keeps
/// both contents (I2): nothing is written into the edited file.
#[test]
fn in_use_an_edit_while_the_download_waits_keeps_both() {
    let (mut w, mut e) = synced(1002, VolumeRules::WINDOWS, &[(&["f.txt"], b"base")]);
    w.fs.in_use.push(LocalPath::from_strs(&["f.txt"]));
    w.remote.client_write(&["f.txt"], b"edited on Hearth");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "f.txt".into())]);
    w.fs.in_use.clear();
    w.fs.write(&["f.txt"], b"edited here");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"base", b"edited on Hearth", b"edited here"]);
    let mut contents: Vec<Vec<u8>> = w.fs.user_files().into_values().collect();
    contents.sort();
    assert_eq!(
        contents,
        vec![b"edited here".to_vec(), b"edited on Hearth".to_vec()]
    );
}

/// A removal Hearth asks for, of a file held open on the device: listed at
/// the second refusal, settled, and taken away by the slow timer's try
/// once the program let go, with no hint.
#[test]
fn in_use_a_removal_waits_listed_and_the_slow_timer_completes_it() {
    let (mut w, mut e) = synced(
        1003,
        VolumeRules::WINDOWS,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.fs.in_use.push(LocalPath::from_strs(&["a.txt"]));
    w.remote.client_delete(&["a.txt"]);
    w.remote.client_write(&["b.txt"], b"b edited");
    e.notify(Event::RemoteHint);
    let refused = calls_until_listed(&mut w, &mut e, "rename_noreplace");
    assert_eq!(refused, 2, "listed at the second refusal");
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "a.txt".into())]);
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_eq!(
        w.fs.read_file(&["b.txt"]).as_deref(),
        Some(&b"b edited"[..]),
        "nothing else waits for it (I10)"
    );
    w.fs.in_use.clear();
    after_the_slow_timer(&mut w, &mut e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert!(kinds(&e).is_empty(), "{:?}", kinds(&e));
    assert_converged(&w, &e);
}

/// A new file another program holds open against reading: the hash read
/// is refused twice and the file is listed `in_use`, nothing is sent up;
/// a read of its folder once it is free hashes and uploads it.
#[test]
fn in_use_a_file_locked_against_reading_is_listed_then_uploaded() {
    let (mut w, mut e) = synced(1004, VolumeRules::WINDOWS, &[(&["a.txt"], b"a")]);
    w.fs.write(&["new.txt"], b"new work");
    w.fs.locked.push(LocalPath::from_strs(&["new.txt"]));
    e.notify(Event::FolderChanged(LocalPath::root()));
    let refused = calls_until_listed(&mut w, &mut e, "read");
    assert_eq!(refused, 2, "listed at the second refusal");
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "new.txt".into())]);
    assert!(!w.remote.files().contains_key("new.txt"));
    w.fs.locked.clear();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(kinds(&e).is_empty(), "{:?}", kinds(&e));
    assert_converged(&w, &e);
}

/// The lead's ruling of 2026-12-01 on NTFS: the engine may try to move a
/// folder that holds a file in use. Hearth renames the synced folder `d`
/// to `e` while another program holds `d/f.txt` open; NTFS refuses the
/// folder's rename (a sharing violation). The move waits as 3.10 says for
/// an item in use: retried with the backoff once, listed `in_use` at the
/// second refusal, tried again on the slow timer, never forced. The file
/// in use is never changed, lost or overwritten, and nothing of the
/// folder is fetched again or removed meanwhile. Once the program lets go,
/// the slow timer's try moves the folder, with no hint.
#[test]
fn in_use_a_folder_holding_an_open_file_waits_to_move_and_is_never_forced() {
    let (mut w, mut e) = synced(
        1005,
        VolumeRules::WINDOWS,
        &[(&["d", "f.txt"], b"open"), (&["d", "g.txt"], b"g")],
    );
    assert!(w.fs.open_files_pin_folders, "NTFS pins a folder");
    let f_id = w.fs.file_id_at(&["d", "f.txt"]);
    w.fs.in_use.push(LocalPath::from_strs(&["d", "f.txt"]));
    w.remote.client_move(&["d"], &["e"]);
    e.notify(Event::RemoteHint);
    let refused = calls_until_listed(&mut w, &mut e, "rename_noreplace");
    assert_eq!(refused, 2, "listed at the second refusal");
    let reads = w.remote.log.iter().filter(|r| *r == "read").count();
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "d".into())]);
    after_the_slow_timer(&mut w, &mut e);
    assert!(
        calls(&w, "rename_noreplace") > refused,
        "the slow timer tries the move again"
    );
    assert_eq!(kinds(&e), vec![(ProblemKind::InUse, "d".into())]);
    assert_eq!(
        w.fs.read_file(&["d", "f.txt"]).as_deref(),
        Some(&b"open"[..])
    );
    assert_eq!(
        w.fs.file_id_at(&["d", "f.txt"]),
        f_id,
        "the file in use is the same file"
    );
    assert!(
        !w.fs.exists(&["e"]),
        "nothing made at the new place meanwhile"
    );
    assert_eq!(w.remote.log.iter().filter(|r| *r == "read").count(), reads);
    let asked = w.remote.busy_requests_since(from);
    assert!(asked.is_empty(), "nothing sent while it waits: {asked:?}");
    w.fs.in_use.clear();
    after_the_slow_timer(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["e", "f.txt"]).as_deref(),
        Some(&b"open"[..])
    );
    assert_eq!(w.fs.file_id_at(&["e", "f.txt"]), f_id, "moved, not copied");
    assert!(!w.fs.exists(&["d"]));
    assert!(kinds(&e).is_empty(), "{:?}", kinds(&e));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"open", b"g"]);
}
