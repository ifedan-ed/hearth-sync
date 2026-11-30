//! The rulings of 2026-11-27, R42 to R51 (docs/sync.md 3.17), as they bind
//! the engine: each test is named after the plan's test of the ruling.
//! Rulings with nothing for the engine (R45 moot, R47, R50) are answered in
//! docs/core-design.md with the tests that show it.

use super::*;
use crate::engine::Event;
use crate::env::Clock;
use crate::names::LocalPath;
use crate::remote::{Details, Lock};
use crate::testkit::Fault;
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
    assert_empty(&w.fs.trash);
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
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::WINDOWS)).expect("ok");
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
    assert_empty(&w.fs.trash);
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

/// R44 widened (the lead's ruling of 2026-11-30): the kept folder
/// `build/` (an ignored `Thumbs.db`, Hearth deleted the folder) meets a
/// folder Hearth *moved* onto its name, `src` with `a.txt`, while the
/// person puts a file of their own, not ignored, into the kept folder.
/// The kept folder becomes Hearth's folder at that place: `a.txt` comes
/// into it, `Thumbs.db` is untouched, the device's old `src` goes, the
/// person's file follows the creation rows (equal to Hearth's: adopted;
/// different: a conflict copy, both kept), nothing is listed, and the
/// folder keeps the entry Hearth moved.
#[test]
fn r44_a_kept_folder_becomes_a_folder_hearth_moved_onto_its_name() {
    for (seed, mine) in [(4411, &b"a"[..]), (4412, &b"mine"[..])] {
        let (mut w, mut e) = synced(
            seed,
            VolumeRules::LINUX,
            &[(&["build", "old.txt"], b"o"), (&["src", "a.txt"], b"a")],
        );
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
        let src = w.remote.id_at(&["src"]).expect("synced");
        w.remote.client_move(&["src"], &["build"]);
        w.fs.write(&["build", "a.txt"], mine);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["build"])));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(kinds(&e).is_empty(), "{seed}: {:?}", reasons(&e));
        assert_eq!(
            w.fs.read_file(&["build", "Thumbs.db"]).as_deref(),
            Some(&b"thumbs"[..]),
            "the ignored file is untouched"
        );
        assert!(!w.fs.exists(&["src"]), "{seed}: the old place is gone");
        assert_eq!(
            w.remote.id_at(&["build"]),
            Some(src),
            "{seed}: Hearth's entry kept"
        );
        let copies = conflict_copies(&w);
        if mine == b"a" {
            assert!(copies.is_empty(), "{seed}: equal, adopted: {copies:?}");
        } else {
            assert_eq!(copies.len(), 1, "{seed}: different, a conflict copy");
            assert_nothing_lost(&w, &[b"a", b"mine", b"thumbs"]);
        }
        // Converged but for the ignored file, which stays on the device.
        let mut local = w.fs.user_files();
        local.remove("build/Thumbs.db");
        assert_eq!(local, w.remote.files(), "{seed}: disk and Hearth");
        let v = guarantees::i8_converged(&e.observe().expect("ok"));
        assert!(v.is_empty(), "{seed}: I8: {v:#?}");
    }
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
    assert_empty(&made_or_uploaded(&w, from));
    w.fs.remove(&["d", "b.bin"]);
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    assert_empty(&made_or_uploaded(&w, from));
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
    // While the file is held its removal is listed `in_use` at the second
    // refusal (3.10, Hearth c609e721), and its folder stays on the device
    // alone for it, listed `holds_listed`; the run settles.
    settle(&mut w, &mut e);
    let mut listed = vec![listed_at(&e, "d"), listed_at(&e, "d/held.txt")];
    listed.sort();
    assert_eq!(
        listed,
        vec![vec![ProblemKind::HoldsListed], vec![ProblemKind::InUse]],
        "{:?}",
        reasons(&e)
    );
    assert!(!w.fs.exists(&["d", "a.txt"]));
    assert_eq!(
        w.fs.read_file(&["d", "held.txt"]).as_deref(),
        Some(&b"h"[..])
    );
    assert!(w.remote.files().is_empty(), "{:?}", w.remote.files());
    // The program lets go; the slow timer's try takes the file away, and
    // the folder goes with it.
    w.fs.in_use.clear();
    let period = World::config(VolumeRules::WINDOWS).problem_retry_s;
    let t = w.clock.now_ns() + i64::try_from(period).expect("small") * 1_000_000_000 + 1;
    w.clock.set(t);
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
    assert_empty(&w.fs.trash);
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

/// Queues `n` refusals of the next uploads of a new file.
fn refuse_creates(w: &mut World, n: usize, status: u16, code: &str, details: &Details) {
    for _ in 0..n {
        w.remote.faults.push_back(Fault::RefuseWith(
            "create_file".into(),
            status,
            code.into(),
            Box::new(details.clone()),
        ));
    }
}

/// The requests since `from`, waits left out, after the slow period has
/// passed once more and the engine settled.
fn after_a_slow_period(w: &mut World, e: &mut Engine<MemStore>) -> Vec<String> {
    let from = w.remote.log.len();
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(w, e);
    w.remote.busy_requests_since(from)
}

/// R46 slow-retry: a file listed `refused:locked` with no `until`. At the
/// settled point three slow periods pass: three attempts, each the one
/// upload, refused 423, and nothing between them but waits. Once the lock
/// is gone the next period's attempt succeeds.
#[test]
fn r46_slow_retry() {
    let (mut w, mut e) = synced(4601, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    refuse_creates(&mut w, 4, 423, "locked", &Details::default());
    w.fs.write(&["n.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::Locked]);
    for period in 0..3 {
        let asked = after_a_slow_period(&mut w, &mut e);
        assert_eq!(asked, vec!["create_file".to_owned()], "period {period}");
        assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::Locked]);
    }
    // The attempt that succeeds is the start of ordinary work (the feed
    // brings its echo).
    let asked = after_a_slow_period(&mut w, &mut e);
    assert_eq!(asked.first().map(String::as_str), Some("create_file"));
    assert_eq!(w.remote.read_path(&["n.txt"]).as_deref(), Some(&b"new"[..]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    // Each attempt was the slow retry R46 allows, never a repeat (E23).
    assert_empty(&w.remote.repeated);
}

/// Steps the engine until it is idle and Hearth's wait says nothing is
/// new, with the clock where it is: unlike `settle`, it never jumps to a
/// timer, so a tick or a due time ahead stays ahead.
fn idle_in_place(w: &mut World, e: &mut Engine<MemStore>) {
    use crate::engine::StepOutcome;
    for _ in 0..BOUND {
        if let StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
            e.wait_remote(&mut w.env(), 0).expect("ok");
            if let StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
                return;
            }
        }
    }
    panic!("not idle within the bound");
}

/// R46, "each listed item at most once per period of the slow timer":
/// the period counts from the item's own refusal, not from the timer's
/// last tick. A file refused 423 three quarters of a period after the
/// engine started: the tick a quarter of a period later sends nothing
/// for it; a whole period after the refusal, the one upload goes. Before,
/// the tick tried every listed item, so this one went again a quarter of
/// a period after it was refused (the watch counts that as a repeat).
#[test]
fn r46_the_period_counts_from_the_items_refusal() {
    let (mut w, mut e) = synced(4604, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let period = i64::try_from(e.config().problem_retry_s).expect("small") * 1_000_000_000;
    // The engine started at the setup's time; its timer ticks a period on.
    w.clock.advance(period / 4 * 3);
    refuse_creates(&mut w, 2, 423, "locked", &Details::default());
    w.fs.write(&["n.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::root()));
    idle_in_place(&mut w, &mut e);
    assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::Locked]);
    // Half a period after the refusal the timer has ticked: no upload.
    let from = w.remote.log.len();
    w.clock.advance(period / 2);
    idle_in_place(&mut w, &mut e);
    assert_empty(&w.remote.busy_requests_since(from));
    assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::Locked]);
    // A whole period after the refusal: the one upload, refused again.
    let from = w.remote.log.len();
    w.clock.advance(period / 2 + 1);
    idle_in_place(&mut w, &mut e);
    assert_eq!(
        w.remote.busy_requests_since(from),
        vec!["create_file".to_owned()]
    );
    assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::Locked]);
    assert_empty(&w.remote.repeated);
    // A period after that one: it goes up.
    let asked = after_a_slow_period(&mut w, &mut e);
    assert_eq!(asked.first().map(String::as_str), Some("create_file"));
    assert_eq!(w.remote.read_path(&["n.txt"]).as_deref(), Some(&b"new"[..]));
    assert_empty(&w.remote.repeated);
}

/// R46: a lock's `until` brings one more attempt at that time, before the
/// slow period; the attempt there is the one upload.
#[test]
fn r46_a_lock_is_tried_again_at_its_until() {
    let (mut w, mut e) = synced(4602, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let until_us = w.clock.now_ns() / 1_000 + 600_000_000;
    let details = Details {
        lock: Some(Lock {
            kind: "office".into(),
            by: "ada".into(),
            until_us: Some(until_us),
        }),
        ..Details::default()
    };
    refuse_creates(&mut w, 1, 423, "locked", &details);
    w.fs.write(&["n.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::root()));
    // Stepped in place: the runner's settle would jump to the lock's end.
    for _ in 0..BOUND {
        if listed_at(&e, "n.txt") == vec![ProblemKind::Locked] {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::Locked]);
    // Ten minutes on, well inside the slow period (an hour): the engine
    // wakes for the lock's end by itself, and tries the upload then.
    let mut woke_at = None;
    for _ in 0..BOUND {
        if let crate::engine::StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok") {
            woke_at = wake_at;
            break;
        }
    }
    assert_eq!(
        woke_at,
        Some(until_us * 1_000),
        "the engine wakes at the lock's end"
    );
    let from = w.remote.log.len();
    w.clock.set(until_us * 1_000);
    settle(&mut w, &mut e);
    let asked = w.remote.busy_requests_since(from);
    assert_eq!(
        asked.first().map(String::as_str),
        Some("create_file"),
        "{asked:?}"
    );
    assert_eq!(w.remote.read_path(&["n.txt"]).as_deref(), Some(&b"new"[..]));
    // The attempt at the lock's end is R46's, not a repeat (E23).
    assert_empty(&w.remote.repeated);
}

/// R46: an upload refused 503 `scan_unavailable` is listed with that
/// reason and tried again by the slow timer alone, once per period, never
/// in a backoff loop; a download goes on meanwhile.
#[test]
fn r46_scan_unavailable_is_a_slow_retry() {
    let (mut w, mut e) = synced(4603, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    refuse_creates(&mut w, 2, 503, "scan_unavailable", &Details::default());
    w.fs.write(&["n.txt"], b"new");
    w.remote.client_write(&["down.txt"], b"from the web");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed_at(&e, "n.txt"), vec![ProblemKind::ScanUnavailable]);
    assert_eq!(
        w.fs.read_file(&["down.txt"]).as_deref(),
        Some(&b"from the web"[..])
    );
    let creates = w.remote.log.iter().filter(|r| *r == "create_file").count();
    assert_eq!(creates, 1, "no backoff loop: {:?}", w.remote.log);
    assert_eq!(
        after_a_slow_period(&mut w, &mut e),
        vec!["create_file".to_owned()]
    );
    let asked = after_a_slow_period(&mut w, &mut e);
    assert_eq!(asked.first().map(String::as_str), Some("create_file"));
    assert_eq!(w.remote.read_path(&["n.txt"]).as_deref(), Some(&b"new"[..]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
}

/// Hearth's entries under a conflict copy's name, by path.
fn remote_conflict_names(w: &World) -> Vec<String> {
    w.remote
        .files()
        .into_keys()
        .filter(|k| k.contains(" (conflict "))
        .collect()
}

/// R51, seed 562: Hearth holds a folder `README` and a file `readme`; on
/// NTFS the folder is synced and the file waits for its name (3.8). The
/// person renames the folder to `readme` here. Settled: Hearth holds the
/// folder `readme` (its own entry) and the file under a conflict copy's
/// name with its content and its id; the device holds both; nothing is
/// listed and nothing was deleted.
#[test]
fn r51_seed_562_a_waiting_file_steps_aside_for_a_folder_renamed_onto_its_name() {
    let (mut w, mut e) = setup(5621, VolumeRules::WINDOWS);
    w.remote.client_write(&["README", "in.txt"], b"inside");
    w.remote.client_write(&["readme"], b"the file");
    settle(&mut w, &mut e);
    assert!(
        listed_at(&e, "readme").contains(&ProblemKind::NameClash),
        "{:?}",
        reasons(&e)
    );
    let folder = w.remote.id_at(&["README"]).expect("folder");
    let file = w.remote.id_at(&["readme"]).expect("file");
    let from = w.remote.log.len();
    w.fs.rename(&["README"], &["readme"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["readme"]), Some(folder));
    let copies: Vec<String> = w
        .remote
        .files()
        .into_iter()
        .filter(|(k, v)| k.contains(" (conflict ") && v == b"the file")
        .map(|(k, _)| k)
        .collect();
    assert_eq!(copies.len(), 1, "{:?}", w.remote.files());
    let parts: Vec<&str> = copies[0].split('/').collect();
    assert_eq!(w.remote.id_at(&parts), Some(file));
    assert_eq!(
        w.fs.read_file(&["readme", "in.txt"]).as_deref(),
        Some(&b"inside"[..])
    );
    assert_eq!(w.fs.read_file(&parts).as_deref(), Some(&b"the file"[..]));
    assert!(kinds(&e).is_empty(), "{:?}", reasons(&e));
    let asked = w.remote.busy_requests_since(from);
    assert!(!asked.iter().any(|r| r.starts_with("delete")), "{asked:?}");
    assert_converged(&w, &e);
}

/// R51 waiting-near-miss: the person renames the folder to `Readme`
/// instead, a name only this volume holds equal to the file's: Hearth's
/// folder becomes `Readme`, the file stays `readme` and listed
/// `name_clash`, and no rename of the file was sent.
#[test]
fn r51_waiting_near_miss() {
    let (mut w, mut e) = setup(5622, VolumeRules::WINDOWS);
    w.remote.client_write(&["README", "in.txt"], b"inside");
    w.remote.client_write(&["readme"], b"the file");
    settle(&mut w, &mut e);
    let folder = w.remote.id_at(&["README"]).expect("folder");
    let file = w.remote.id_at(&["readme"]).expect("file");
    let from = w.remote.log.len();
    w.fs.rename(&["README"], &["Readme"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["Readme"]), Some(folder));
    assert_eq!(w.remote.id_at(&["readme"]), Some(file));
    assert!(
        listed_at(&e, "readme").contains(&ProblemKind::NameClash),
        "{:?}",
        reasons(&e)
    );
    let moves = w
        .remote
        .busy_requests_since(from)
        .into_iter()
        .filter(|r| r == "move")
        .count();
    assert_eq!(moves, 1, "{:?}", w.remote.busy_requests_since(from));
    assert_empty(&remote_conflict_names(&w));
}

/// R51 waiting-folder-shared: Hearth holds a private folder `Taxes` and
/// a folder `taxes` (shared with another person), which waits on NTFS.
/// The person renames `Taxes` to `taxes` here. Two entries of Hearth's
/// are never made one: both exist with their ids, the private one under
/// a conflict copy's name, nothing of it in `taxes`, no delete sent.
#[test]
fn r51_waiting_folder_shared() {
    let (mut w, mut e) = setup(5623, VolumeRules::WINDOWS);
    w.remote.client_write(&["Taxes", "mine.txt"], b"private");
    w.remote.client_write(&["taxes", "shared.txt"], b"shared");
    settle(&mut w, &mut e);
    let private = w.remote.id_at(&["Taxes"]).expect("private");
    let shared = w.remote.id_at(&["taxes"]).expect("shared");
    let from = w.remote.log.len();
    w.fs.rename(&["Taxes"], &["taxes"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["taxes"]), Some(shared));
    assert_eq!(
        w.remote
            .files()
            .keys()
            .filter(|k| k.starts_with("taxes/"))
            .cloned()
            .collect::<Vec<_>>(),
        vec!["taxes/shared.txt".to_owned()]
    );
    let copies = remote_conflict_names(&w);
    assert_eq!(copies.len(), 1, "{:?}", w.remote.files());
    let folder_of_copy: Vec<&str> = copies[0].split('/').take(1).collect();
    assert!(copies[0].ends_with("/mine.txt"), "{copies:?}");
    assert_eq!(w.remote.id_at(&folder_of_copy), Some(private));
    let asked = w.remote.busy_requests_since(from);
    assert!(!asked.iter().any(|r| r.starts_with("delete")), "{asked:?}");
}

/// E41 from the simulator (seed e41-a-name-clash-of-the-device-renames-
/// hearths-item), by the lead's ruling (R42 and I10 win over 3.5): with no
/// base, a folder `KK` made on a case-insensitive device and a file `kk`
/// made on the web are two names on Hearth, which compares exactly, and
/// one on the device. Hearth's file is never renamed to a conflict copy's
/// name (that is for names equal on Hearth itself): it stays untouched,
/// listed `name_clash` here; the device's folder goes up under its own
/// name. The same for two files of different contents.
#[test]
fn e41_a_clash_only_under_the_volumes_rules_never_renames_hearths_item() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for device_folder in [true, false] {
            let tag = format!("{rules:?}, folder {device_folder}");
            let (mut w, mut e) = setup(4101, rules);
            if device_folder {
                w.fs.write(&["KK", "in.txt"], b"inside");
            } else {
                w.fs.write(&["KK"], b"the device's file");
            }
            w.remote.client_write(&["kk"], b"the web's file");
            let kk = w.remote.id_at(&["kk"]).expect("there");
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            assert_eq!(w.remote.id_at(&["kk"]), Some(kk), "{tag}: untouched");
            assert_eq!(
                w.remote.read_path(&["kk"]).as_deref(),
                Some(&b"the web's file"[..]),
                "{tag}"
            );
            assert!(
                !w.remote.files().keys().any(|k| k.contains(" (conflict ")),
                "{tag}: {:?}",
                w.remote.files()
            );
            assert!(w.remote.id_at(&["KK"]).is_some(), "{tag}: KK went up");
            assert_eq!(listed_at(&e, "kk"), vec![ProblemKind::NameClash], "{tag}");
            assert!(
                !kinds(&e).contains(&ProblemKind::Stuck),
                "{tag}: {:?}",
                kinds(&e)
            );
        }
    }
}

/// E41's seed (e41-a-name-clash-of-the-device-renames-hearths-item), by
/// the lead's ruling (a): a `name_clash` lasts only while its reason holds.
/// On macOS's rules the device's `K\u{212a}` (the Kelvin sign) and the
/// web's `kk` are one name only there: the device's file goes up as `KK`,
/// a new entry, and Hearth's `kk` stays untouched, listed. Then the person
/// deletes their file and makes a folder `kk`: the clash ended, and what
/// is left is an ordinary creation conflict at one exact name, a folder
/// here against a file on Hearth with no base. By 3.5 and R11 the file
/// steps aside on Hearth as a conflict copy, the folder goes up as `kk`,
/// and `KK` is deleted on Hearth as its person deleted it. Nothing of the
/// device's file is ever written into Hearth's `kk`.
#[test]
fn e41_a_clash_under_the_volumes_rules_ends_when_the_devices_item_goes() {
    let (mut w, mut e) = setup(4102, VolumeRules::MACOS);
    settle(&mut w, &mut e);
    w.fs.write(&["K\u{212a}"], b"the device's file");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    w.remote.client_write(&["kk"], b"the web's file");
    let kk = w.remote.id_at(&["kk"]).expect("there");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed_at(&e, "kk"), vec![ProblemKind::NameClash]);
    assert_eq!(
        w.remote.read_path(&["KK"]).as_deref(),
        Some(&b"the device's file"[..]),
        "a new entry under its own name"
    );
    assert_eq!(
        w.remote.read_path(&["kk"]).as_deref(),
        Some(&b"the web's file"[..]),
        "untouched while listed"
    );

    w.fs.remove(&["kk"]);
    w.fs.mkdir_all(&["kk"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(kinds(&e).is_empty(), "{:?}", kinds(&e));
    assert_converged(&w, &e);
    assert!(
        w.remote.id_at(&["kk"]).is_some_and(|id| id != kk) && w.remote.read_path(&["kk"]).is_none(),
        "the device's folder went up as kk, a new entry"
    );
    assert_eq!(
        w.remote.read_path(&["KK"]),
        None,
        "deleted as its person did"
    );
    let copies: Vec<_> = w
        .remote
        .files()
        .into_iter()
        .filter(|(k, _)| k.contains(" (conflict "))
        .collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(
        copies[0].1, b"the web's file",
        "Hearth's file stepped aside whole"
    );
    assert_eq!(
        w.remote.id_at(&[copies[0].0.as_str()]),
        Some(kk),
        "by a rename of its own entry (R11)"
    );
}
