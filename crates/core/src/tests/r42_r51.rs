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

/// Whether any request since `from` made a folder or sent content up.
fn made_or_uploaded(w: &World, from: usize) -> Vec<String> {
    w.remote
        .busy_requests_since(from)
        .into_iter()
        .filter(|r| {
            matches!(
                r.as_str(),
                "make_folder" | "create_file" | "replace_content" | "upload_start"
            )
        })
        .collect()
}

/// The kinds listed for one path.
fn listed_at(e: &Engine<MemStore>, path: &str) -> Vec<ProblemKind> {
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .filter(|p| p.path == path)
        .map(|p| p.kind)
        .collect()
}

/// R44 holds-denied: the device's `d/` holds a synced `a.txt` and a file
/// the disk refuses to read; the web deletes `d`. Settled: `a.txt` is gone
/// from the device and in Hearth's trash, `d/` and the denied file are on
/// the disk untouched, `d` is listed `holds_listed` and the file `denied`,
/// Hearth has no `d`, and no folder was made there. Then the person deletes
/// the denied file: `d/` goes and nothing is listed.
#[test]
fn r44_holds_denied() {
    let (mut w, mut e) = synced(4401, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.write(&["d", "b.bin"], b"secret");
    w.fs.denied.push(LocalPath::from_strs(&["d", "b.bin"]));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert_eq!(listed_at(&e, "d/b.bin"), vec![ProblemKind::Denied]);
    let from = w.remote.log.len();
    w.remote.client_delete(&["d"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d", "a.txt"]));
    assert!(
        w.remote.keeps(&Hash::of(b"a")),
        "a.txt is in Hearth's trash"
    );
    assert!(w.fs.exists(&["d"]));
    w.fs.denied.clear();
    assert_eq!(
        w.fs.read_file(&["d", "b.bin"]).as_deref(),
        Some(&b"secret"[..])
    );
    w.fs.denied.push(LocalPath::from_strs(&["d", "b.bin"]));
    assert_eq!(listed_at(&e, "d"), vec![ProblemKind::HoldsListed]);
    assert_eq!(listed_at(&e, "d/b.bin"), vec![ProblemKind::Denied]);
    assert!(w.remote.files().is_empty(), "{:?}", w.remote.files());
    assert!(w.remote.read_path(&["d"]).is_none());
    assert!(
        made_or_uploaded(&w, from).is_empty(),
        "{:?}",
        made_or_uploaded(&w, from)
    );
    // The listing outlives a restart (R49).
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(listed_at(&e, "d"), vec![ProblemKind::HoldsListed]);
    assert!(made_or_uploaded(&w, from).is_empty());
    w.fs.remove(&["d", "b.bin"]);
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    assert!(made_or_uploaded(&w, from).is_empty());
}

/// R44 holds-in-use: the kept item is a synced file the disk will not let
/// go (open elsewhere), unchanged. While it is held the folder stays with
/// it; once the disk lets go the file is removed (it is in Hearth's
/// trash), `d/` goes, and neither an upload nor a folder was sent.
#[test]
fn r44_holds_in_use() {
    let (mut w, mut e) = synced(
        4402,
        VolumeRules::WINDOWS,
        &[(&["d", "a.txt"], b"a"), (&["d", "held.txt"], b"h")],
    );
    w.fs.in_use.push(LocalPath::from_strs(&["d", "held.txt"]));
    let from = w.remote.log.len();
    w.remote.client_delete(&["d"]);
    e.notify(Event::RemoteHint);
    // While the file is held its removal is retried with backoff (3.10
    // "retry soon"), so the run does not settle: step it a while.
    let held = crate::testkit::run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(held, crate::testkit::Settled::Unbounded),
        "{held:?}"
    );
    assert!(!w.fs.exists(&["d", "a.txt"]));
    assert_eq!(
        w.fs.read_file(&["d", "held.txt"]).as_deref(),
        Some(&b"h"[..])
    );
    assert!(w.remote.files().is_empty(), "{:?}", w.remote.files());
    w.fs.in_use.clear();
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]), "{:?}", w.fs.user_files());
    assert!(
        w.remote.keeps(&Hash::of(b"h")),
        "held.txt is in Hearth's trash"
    );
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    assert!(
        made_or_uploaded(&w, from).is_empty(),
        "{:?}",
        made_or_uploaded(&w, from)
    );
    assert_converged(&w, &e);
}

/// R44 with a symbolic link (an item sync never takes, listed by its path):
/// the folder stays holding just the link, listed `holds_listed`, and is
/// not made again on Hearth; when the link goes, so does the folder.
#[test]
fn r44_holds_a_symlink() {
    let (mut w, mut e) = synced(4403, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.symlink(&["d", "link"], "/elsewhere");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote.client_delete(&["d"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d", "a.txt"]));
    assert!(w.fs.exists(&["d", "link"]));
    assert_eq!(listed_at(&e, "d"), vec![ProblemKind::HoldsListed]);
    assert_eq!(listed_at(&e, "d/link"), vec![ProblemKind::Symlink]);
    assert!(w.remote.read_path(&["d"]).is_none());
    assert!(
        made_or_uploaded(&w, from).is_empty(),
        "{:?}",
        made_or_uploaded(&w, from)
    );
    w.fs.remove(&["d", "link"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
}

/// R44 with R42's item: Hearth renames `d/x.txt` to `d/REPORT.TXT` beside
/// the device's `d/report.txt` on NTFS (the item keeps its name here,
/// R42), then moves it to the top as `REPORT.TXT` and deletes `d`. The top
/// holds both a `report.txt` and an `x.txt` of the device's, so neither
/// Hearth's name nor the item's own is free there (R42's fourth point):
/// the item stays in `d`, `d` stays holding just it, listed `holds_listed`,
/// and is not made again on Hearth.
#[test]
fn r44_holds_an_item_kept_by_r42() {
    let (mut w, mut e) = synced(
        4404,
        VolumeRules::WINDOWS,
        &[
            (&["d", "x.txt"], b"x"),
            (&["d", "report.txt"], b"r"),
            (&["x.txt"], b"top"),
            (&["report.txt"], b"top r"),
        ],
    );
    w.remote.client_move(&["d", "x.txt"], &["d", "REPORT.TXT"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(listed_at(&e, "d/x.txt").contains(&ProblemKind::NameClash));
    w.remote.client_move(&["d", "REPORT.TXT"], &["REPORT.TXT"]);
    w.remote.client_delete(&["d"]);
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["d", "x.txt"]).as_deref(), Some(&b"x"[..]));
    assert!(!w.fs.exists(&["d", "report.txt"]));
    assert!(w.remote.keeps(&Hash::of(b"r")));
    assert_eq!(listed_at(&e, "d"), vec![ProblemKind::HoldsListed]);
    assert!(w.remote.read_path(&["d"]).is_none());
    assert_eq!(
        w.remote.read_path(&["REPORT.TXT"]).as_deref(),
        Some(&b"x"[..])
    );
    assert!(
        made_or_uploaded(&w, from).is_empty(),
        "{:?}",
        made_or_uploaded(&w, from)
    );
}

/// R42's gap: who holds a name is any item on the disk in that folder,
/// "ignored or not". On NTFS the device's ignored `Thumbs.db` holds the
/// name Hearth gives `x.txt` (`THUMBS.DB`, which the case-sensitive rule
/// does not ignore on Hearth): the item keeps its name here, listed
/// `name_clash`, its edit arrives in Hearth's `THUMBS.DB`, and the ignored
/// file is untouched. Once the person removes the ignored file, the item
/// takes Hearth's name.
#[test]
fn r42_clash_rename_onto_an_ignored_file() {
    let (mut w, mut e) = synced(4204, VolumeRules::WINDOWS, &[(&["x.txt"], b"x")]);
    w.fs.write(&["Thumbs.db"], b"litter");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.remote.client_move(&["x.txt"], &["THUMBS.DB"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["x.txt"]).as_deref(), Some(&b"x"[..]));
    assert_eq!(
        w.fs.read_file(&["Thumbs.db"]).as_deref(),
        Some(&b"litter"[..])
    );
    assert!(w.fs.trash.is_empty());
    assert!(
        listed_at(&e, "x.txt").contains(&ProblemKind::NameClash),
        "{:?}",
        reasons(&e)
    );
    w.fs.write(&["x.txt"], b"x2");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["THUMBS.DB"]).as_deref(),
        Some(&b"x2"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Thumbs.db"]).as_deref(),
        Some(&b"litter"[..])
    );
    // The person removes the litter: the name is free, the item takes
    // Hearth's name and nothing is listed.
    w.fs.remove(&["Thumbs.db"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["THUMBS.DB"]).as_deref(), Some(&b"x2"[..]));
    assert!(!w.fs.exists(&["x.txt"]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
}

/// R42's gap, the arrival: a new `THUMBS.DB` on Hearth beside the
/// device's ignored `Thumbs.db` waits on Hearth, listed `name_clash`
/// (3.8), and the run settles: the download is not tried again and again
/// against a name the disk holds.
#[test]
fn r42_a_new_file_onto_an_ignored_name_waits() {
    let (mut w, mut e) = synced(4205, VolumeRules::WINDOWS, &[(&["a.txt"], b"a")]);
    w.fs.write(&["Thumbs.db"], b"litter");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.remote.client_write(&["THUMBS.DB"], b"from the web");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Thumbs.db"]).as_deref(),
        Some(&b"litter"[..])
    );
    assert!(
        kinds(&e).contains(&ProblemKind::NameClash),
        "{:?}",
        reasons(&e)
    );
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r == "read"),
        "{:?}",
        &w.remote.log[from..]
    );
}
