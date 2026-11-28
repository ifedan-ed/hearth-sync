//! The rulings of 2026-11-27, R42 to R51 (docs/sync.md 3.17), as they bind
//! the engine: each test is named after the plan's test of the ruling.
//! Rulings with nothing for the engine (R45 moot, R47, R50) are answered in
//! docs/core-design.md with the tests that show it.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn kinds(e: &Engine<MemStore>) -> Vec<ProblemKind> {
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| p.kind)
        .collect()
}

fn reasons(e: &Engine<MemStore>) -> Vec<String> {
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| format!("{:?} {}: {}", p.kind, p.path, p.reason))
        .collect()
}

/// R42 clash-rename: the web renames `x.txt` to `REPORT.TXT` beside the
/// device's `report.txt` on NTFS. The device holds both files byte for byte
/// under `x.txt` and `report.txt`, the renamed item is listed, nothing left
/// the device, and an edit of `x.txt` arrives in Hearth's `REPORT.TXT`.
#[test]
fn r42_clash_rename() {
    let (mut w, mut e) = synced(
        4201,
        VolumeRules::WINDOWS,
        &[(&["x.txt"], b"x"), (&["report.txt"], b"r")],
    );
    w.remote.client_move(&["x.txt"], &["REPORT.TXT"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["x.txt"]).as_deref(), Some(&b"x"[..]));
    assert_eq!(w.fs.read_file(&["report.txt"]).as_deref(), Some(&b"r"[..]));
    assert!(w.fs.trash.is_empty());
    assert!(
        kinds(&e).contains(&ProblemKind::NameClash),
        "{:?}",
        reasons(&e)
    );
    w.fs.write(&["x.txt"], b"x2");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["REPORT.TXT"]).as_deref(),
        Some(&b"x2"[..])
    );
    assert_eq!(
        w.remote.read_path(&["report.txt"]).as_deref(),
        Some(&b"r"[..])
    );
}

/// R42 clash-rename-freed: the device then deletes its `report.txt`: its
/// `x.txt` becomes `REPORT.TXT` and nothing is listed.
#[test]
fn r42_clash_rename_freed() {
    let (mut w, mut e) = synced(
        4202,
        VolumeRules::WINDOWS,
        &[(&["x.txt"], b"x"), (&["report.txt"], b"r")],
    );
    w.remote.client_move(&["x.txt"], &["REPORT.TXT"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.remove(&["report.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["REPORT.TXT"]).as_deref(), Some(&b"x"[..]));
    assert!(!w.fs.exists(&["x.txt"]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    assert_converged(&w, &e);
}

/// R42 clash-rename-lost-db: the database is lost at the settled point
/// after the clash: no file is deleted or replaced on either side, and
/// Hearth ends with the content under both names.
#[test]
fn r42_clash_rename_lost_db() {
    let (mut w, mut e) = synced(
        4203,
        VolumeRules::WINDOWS,
        &[(&["x.txt"], b"x"), (&["report.txt"], b"r")],
    );
    w.remote.client_move(&["x.txt"], &["REPORT.TXT"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    drop(e);
    let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::WINDOWS)).expect("ok");
    let start = w.remote.log.len();
    settle(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(start);
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("delete") || r == "replace_content"),
        "{asked:?}"
    );
    assert_eq!(w.fs.read_file(&["x.txt"]).as_deref(), Some(&b"x"[..]));
    assert_eq!(w.fs.read_file(&["report.txt"]).as_deref(), Some(&b"r"[..]));
    assert!(w.fs.trash.is_empty());
    assert_eq!(
        w.remote.read_path(&["REPORT.TXT"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_eq!(w.remote.read_path(&["x.txt"]).as_deref(), Some(&b"x"[..]));
    assert_eq!(
        w.remote.read_path(&["report.txt"]).as_deref(),
        Some(&b"r"[..])
    );
}

/// R43 kept-folder-returns: the device holds a synced `build/` with a
/// synced `old.txt` and an ignored `Thumbs.db`; the web deletes `build`,
/// then makes a new `build` holding `a.txt`. Settled: the device's
/// `build/` holds `a.txt` and the same `Thumbs.db`, `old.txt` is gone
/// from the device and in Hearth's trash, nothing is listed, and Hearth's
/// `build` holds `a.txt` alone.
#[test]
fn r43_kept_folder_returns() {
    let (mut w, mut e) = synced(4301, VolumeRules::LINUX, &[(&["build", "old.txt"], b"o")]);
    w.fs.write(&["build", "Thumbs.db"], b"thumbs");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["build"])));
    settle(&mut w, &mut e);
    w.remote.client_delete(&["build"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        kinds(&e),
        vec![ProblemKind::KeptForIgnored],
        "{:?}",
        reasons(&e)
    );
    w.remote.client_write(&["build", "a.txt"], b"a");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["build", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_eq!(
        w.fs.read_file(&["build", "Thumbs.db"]).as_deref(),
        Some(&b"thumbs"[..])
    );
    assert!(!w.fs.exists(&["build", "old.txt"]));
    assert!(
        w.remote.keeps(&Hash::of(b"o")),
        "old.txt is in Hearth's trash"
    );
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    let on_hearth: Vec<String> = w.remote.files().into_keys().collect();
    assert_eq!(on_hearth, vec!["build/a.txt".to_owned()]);
}

/// R43 kept-folder-file: the web instead creates a file `build`: it is on
/// Hearth under that name, listed `name_clash` on the device, never
/// renamed, and the folder is as it was.
#[test]
fn r43_kept_folder_file() {
    let (mut w, mut e) = synced(4302, VolumeRules::LINUX, &[(&["build", "old.txt"], b"o")]);
    w.fs.write(&["build", "Thumbs.db"], b"thumbs");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["build"])));
    settle(&mut w, &mut e);
    w.remote.client_delete(&["build"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_write(&["build"], b"a file");
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["build"]).as_deref(),
        Some(&b"a file"[..])
    );
    assert!(
        !w.remote
            .busy_requests_since(from)
            .iter()
            .any(|r| r == "move")
    );
    assert!(
        kinds(&e).contains(&ProblemKind::NameClash),
        "{:?}",
        reasons(&e)
    );
    assert_eq!(
        w.fs.read_file(&["build", "Thumbs.db"]).as_deref(),
        Some(&b"thumbs"[..])
    );
}
