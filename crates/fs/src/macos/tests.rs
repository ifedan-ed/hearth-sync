//! What only macOS does, on a real folder (the scenes both Unix systems
//! share are `unix::tests`): names under another spelling, locked items,
//! access lists, a volume mounted inside the root and its own id, and what
//! `FSEvents` tells otherwise than inotify. They run on APFS, as every Mac
//! has it.
//!
//! The disk's two moving calls are called here themselves, as in
//! `unix::tests`.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hearth_sync_core::fs::{EntryKind, Fs, FsError};
use hearth_sync_core::names::{LocalName, LocalPath};

use super::{MacFs, WatchEvent, Watcher};
use crate::unix::tests::{Held, fast, hints, p, scratch, told_within, write};
use crate::watch::Timing;

/// Runs one of the system's own programs, which must succeed.
fn run(program: &str, args: &[&str], at: &Path) {
    let done = Command::new(program).args(args).arg(at).output().unwrap();
    assert!(done.status.success(), "{program} {args:?}: {done:?}");
}

/// APFS takes case and the Unicode forms of a name for one name: a look
/// finds the item under any of them, a listing gives the name held, and
/// nothing is made or moved onto it under another.
#[test]
fn one_name_under_every_spelling_and_the_listing_gives_the_one_held() {
    let (_d, mut fs) = scratch();
    let held = "Caf\u{e9}";
    write(&mut fs, &p(&[held]), b"x");
    write(&mut fs, &p(&["other"]), b"y");
    let id = fs.stat(&p(&[held])).unwrap().unwrap().file_id;
    for spelling in ["Cafe\u{301}", "CAF\u{c9}", "cafe\u{301}"] {
        let at = p(&[spelling]);
        assert_eq!(fs.stat(&at).unwrap().unwrap().file_id, id, "{spelling}");
        assert_eq!(fs.create(&at), Err(FsError::Exists));
        assert_eq!(fs.mkdir(&at), Err(FsError::Exists));
        let onto = fs.rename_noreplace(&p(&["other"]), &at);
        assert_eq!(onto, Err(FsError::Exists));
    }
    let mut names: Vec<Vec<u8>> = fs
        .list_dir(&LocalPath::root())
        .unwrap()
        .into_iter()
        .map(|e| e.name.0)
        .collect();
    names.sort();
    assert_eq!(names, vec![held.as_bytes().to_vec(), b"other".to_vec()]);
}

/// A name that is not text cannot be held by APFS, and is said to be so.
#[test]
fn a_name_that_is_no_text_is_refused() {
    let (_d, mut fs) = scratch();
    let odd = LocalPath(vec![LocalName(vec![b'a', 0xff, 0xfe, b'z'])]);
    assert_eq!(fs.create(&odd), Err(FsError::NameNotHoldable));
    assert_eq!(fs.mkdir(&odd), Err(FsError::NameNotHoldable));
}

/// A locked item (`uchg`, Finder's "Locked") is listed and read, and every
/// change of it is refused with nothing moved.
#[test]
fn a_locked_item_is_listed_and_every_change_refused() {
    let (d, mut fs) = scratch();
    let real = |n: &str| d.path().join("root").join(n);
    write(&mut fs, &p(&["locked"]), b"mine");
    write(&mut fs, &p(&[".1.hearthtmp"]), b"new");
    fs.mkdir(&p(&["shut"])).unwrap();
    run("chflags", &["uchg"], &real("locked"));
    run("chflags", &["uchg"], &real("shut"));
    let refused = Err(FsError::PermissionDenied);
    let (locked, temp) = (p(&["locked"]), p(&[".1.hearthtmp"]));
    assert_eq!(fs.rename_noreplace(&locked, &p(&["moved"])), refused);
    assert_eq!(fs.exchange(&temp, &locked), refused);
    assert_eq!(fs.write_at(&locked, 0, b"x"), refused);
    assert_eq!(fs.set_meta(&locked, 0, false), refused);
    assert_eq!(fs.read(&locked, 0, 10).unwrap(), b"mine");
    assert_eq!(fs.read(&temp, 0, 10).unwrap(), b"new");
    assert_eq!(fs.list_dir(&LocalPath::root()).unwrap().len(), 3);
    assert_eq!(fs.may_write_in(&p(&["shut"])), Ok(false));
    assert_eq!(fs.create(&p(&["shut", "x"])), refused);
    assert_eq!(fs.remove_empty_dir(&p(&["shut"])), refused);
    // A temporary file that was locked: its own refusal, not "no folder".
    run("chflags", &["uchg"], &real(".1.hearthtmp"));
    assert_eq!(fs.remove_temp(&temp), refused);
    for n in ["locked", "shut", ".1.hearthtmp"] {
        run("chflags", &["nouchg"], &real(n));
    }
    fs.remove_temp(&temp).unwrap();
}

/// A folder's access list counts as its mode does.
#[test]
fn an_access_list_that_denies_is_read() {
    let (d, mut fs) = scratch();
    fs.mkdir(&p(&["listed"])).unwrap();
    assert_eq!(fs.may_write_in(&p(&["listed"])), Ok(true));
    let deny = "everyone deny add_file,add_subdirectory,delete_child";
    run("chmod", &["+a", deny], &d.path().join("root/listed"));
    assert_eq!(fs.may_write_in(&p(&["listed"])), Ok(false));
    let made = fs.create(&p(&["listed", "x"]));
    assert_eq!(made, Err(FsError::PermissionDenied));
}

/// A disk image, taken out again when dropped.
struct Disk<'a> {
    image: &'a Path,
    at: &'a Path,
}

impl<'a> Disk<'a> {
    /// Makes an image that holds one empty APFS volume.
    fn make(image: &Path) {
        let args = ["create", "-size", "40m", "-fs", "APFS", "-volname", "t"];
        run("hdiutil", &args, image);
    }

    fn mount(image: &'a Path, at: &'a Path) -> Disk<'a> {
        let to = at.to_str().unwrap();
        run(
            "hdiutil",
            &["attach", "-nobrowse", "-mountpoint", to],
            image,
        );
        Disk { image, at }
    }
}

impl Drop for Disk<'_> {
    fn drop(&mut self) {
        let done = Command::new("hdiutil")
            .args(["detach", "-force"])
            .arg(self.at)
            .output();
        assert!(
            done.is_ok_and(|d| d.status.success()),
            "{} stays mounted",
            self.image.display()
        );
    }
}

/// A volume mounted inside the root is special and not entered; the folder
/// under it is a folder again once it has gone.
#[test]
fn a_volume_mounted_inside_the_root_is_special_and_not_entered() {
    let (d, mut fs) = scratch();
    fs.mkdir(&p(&["disk"])).unwrap();
    write(&mut fs, &p(&["file"]), b"x");
    let (image, at) = (d.path().join("t.dmg"), d.path().join("root/disk"));
    Disk::make(&image);
    let disk = Disk::mount(&image, &at);
    std::fs::create_dir(at.join("inner")).unwrap();
    std::fs::write(at.join("theirs"), b"y").unwrap();
    let st = fs.stat(&p(&["disk"])).unwrap().unwrap();
    assert_eq!(st.kind, EntryKind::Special);
    assert_eq!(fs.list_dir(&p(&["disk"])), Err(FsError::NotAFolder));
    let below = fs.list_dir(&p(&["disk", "inner"]));
    assert_eq!(below, Err(FsError::NotAFolder));
    assert_eq!(fs.stat(&p(&["disk", "theirs"])).unwrap(), None);
    assert!(fs.read(&p(&["disk", "theirs"]), 0, 1).is_err());
    assert_eq!(fs.create(&p(&["disk", "new"])), Err(FsError::NotAFolder));
    let into = fs.rename_noreplace(&p(&["file"]), &p(&["disk", "file"]));
    assert_eq!(into, Err(FsError::NotAFolder));
    assert!(!at.join("new").exists() && !at.join("file").exists());
    drop(disk);
    let st = fs.stat(&p(&["disk"])).unwrap().unwrap();
    assert_eq!(st.kind, EntryKind::Folder);
}

/// A volume keeps its id, and the items on it theirs, when it is taken out
/// and mounted again; while it is out the root is not there, and the empty
/// folder it was mounted on is not taken for it.
#[test]
fn a_disk_that_comes_back_is_the_same_volume() {
    let d = tempfile::tempdir().unwrap();
    let (image, at) = (d.path().join("t.dmg"), d.path().join("disk"));
    std::fs::create_dir(&at).unwrap();
    Disk::make(&image);
    let disk = Disk::mount(&image, &at);
    let mut fs = MacFs::new(&at).unwrap();
    fs.write_marker("m1").unwrap();
    write(&mut fs, &p(&["a"]), b"x");
    let volume = fs.volume().unwrap();
    let before = fs.stat(&p(&["a"])).unwrap().unwrap();
    let mut here = MacFs::new(d.path()).unwrap();
    assert_ne!(here.volume().unwrap(), volume, "another volume's id");
    drop(disk);
    assert_eq!(fs.volume(), Err(FsError::RootUnavailable));
    let root = fs.list_dir(&LocalPath::root());
    assert_eq!(root, Err(FsError::RootUnavailable));
    let _disk = Disk::mount(&image, &at);
    fs.look_again();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("m1"));
    assert_eq!(fs.volume().unwrap(), volume);
    assert_eq!(fs.stat(&p(&["a"])).unwrap().unwrap(), before);
    // Let go of the folder before the disk is taken out.
    drop(fs);
}

/// A folder changed and then moved within the quiet period: the folders it
/// left and entered are told (the engine reads what it finds at a new place
/// with everything below it), and a change after the move is told by the
/// new path.
#[test]
fn a_folder_moved_before_its_hint_is_told_by_the_folders_it_left_and_entered() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(root.join("a/sub")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    let (tx, rx) = mpsc::channel();
    let timing = Timing {
        quiet: Duration::from_millis(400),
        max_delay: Duration::from_secs(2),
        ..fast()
    };
    let w = Watcher::start(
        &root,
        timing,
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::write(root.join("a/sub/f"), b"x").unwrap();
    std::fs::rename(root.join("a"), root.join("other/z")).unwrap();
    let told = told_within(&rx, Duration::from_secs(3));
    for folder in [LocalPath::root(), p(&["other"])] {
        assert!(told.contains(&WatchEvent::Folder(folder)), "{told:?}");
    }
    std::fs::write(root.join("other/z/sub/g"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["other", "z", "sub"]))));
    drop(w);
}

/// What is made in a tree that just appeared is told, at every depth: the
/// one stream covers it from the start.
#[test]
fn a_file_made_at_once_in_a_new_tree_is_hinted() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let held = Held::start(&root);
    std::fs::create_dir_all(root.join("n/m/k")).unwrap();
    std::fs::write(root.join("n/m/k/f"), b"x").unwrap();
    let told = held.read_the_batch();
    for folder in [LocalPath::root(), p(&["n", "m", "k"])] {
        assert!(told.contains(&WatchEvent::Folder(folder)), "{told:?}");
    }
    drop(held.watcher);
}

/// A watcher of `root` whose every event comes with the time it was told,
/// and whose thread is held at its first one until the sender is used.
fn timed(
    root: &Path,
) -> (
    Watcher,
    mpsc::Receiver<(Instant, WatchEvent)>,
    mpsc::Sender<()>,
) {
    std::fs::create_dir_all(root.join("held")).unwrap();
    let (tx, rx) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let mut first = true;
    let sink = Box::new(move |e| {
        let _ = tx.send((Instant::now(), e));
        if std::mem::take(&mut first) {
            let _ = held.recv();
        }
    });
    let w = Watcher::start(root, fast(), sink).unwrap();
    std::fs::write(root.join("held/first"), b"x").unwrap();
    std::thread::sleep(Duration::from_millis(700));
    (w, rx, release)
}

/// The Hearth folder moved away with the folder above it, changed there,
/// and moved back before the watcher looks: the change had a path that is
/// not watched, so everything is scanned.
#[test]
fn a_root_that_went_away_and_came_back_is_scanned() {
    let d = tempfile::tempdir().unwrap();
    let (work, away) = (d.path().join("work"), d.path().join("away"));
    std::fs::create_dir_all(work.join("root/a")).unwrap();
    let (w, rx, release) = timed(&work.join("root"));
    std::fs::rename(&work, &away).unwrap();
    std::fs::write(away.join("root/a/f"), b"x").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    std::fs::rename(&away, &work).unwrap();
    let back = Instant::now();
    std::thread::sleep(Duration::from_millis(300));
    release.send(()).unwrap();
    let mut told = Vec::new();
    while let Ok(event) = rx.recv_timeout(Duration::from_secs(5)) {
        told.push(event.1.clone());
        if event.0 > back && event.1 == WatchEvent::Overflow {
            drop(w);
            return;
        }
    }
    panic!("no scan was asked for: {told:?}");
}

/// Forty thousand files written while the watcher's thread is held, and
/// then a change in each of many folders: none is missed. A change counts
/// as told by a hint of its folder or an `Overflow` told after it was made;
/// one told before it says nothing of it.
#[test]
fn a_flood_of_changes_loses_no_folder() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    for i in 0..1000 {
        std::fs::create_dir_all(root.join(format!("d{i}"))).unwrap();
    }
    std::fs::create_dir_all(root.join("flood")).unwrap();
    let (w, rx, release) = timed(&root);
    let mut left: BTreeMap<LocalPath, Instant> = BTreeMap::new();
    for i in 0..40_000 {
        std::fs::write(root.join("flood").join(format!("f{i}")), b"x").unwrap();
    }
    left.insert(p(&["flood"]), Instant::now());
    for i in 0..1000 {
        // The second half is written while the watcher works again.
        if i == 500 {
            release.send(()).unwrap();
        }
        let folder = format!("d{i}");
        std::fs::write(root.join(&folder).join("new"), b"x").unwrap();
        left.insert(p(&[&folder]), Instant::now());
    }
    while !left.is_empty() {
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok((told, WatchEvent::Folder(f))) => {
                if left.get(&f).is_some_and(|made| *made < told) {
                    left.remove(&f);
                }
            }
            Ok((told, WatchEvent::Overflow)) => left.retain(|_, made| *made >= told),
            Ok((_, e)) => panic!("{e:?}"),
            Err(e) => panic!("{} folders never told: {e}", left.len()),
        }
    }
    drop(w);
}
