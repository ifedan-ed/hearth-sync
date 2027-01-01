//! What only Linux does, on a real folder (the scenes both Unix systems
//! share are `unix::tests`): names that are no text, a mount under `/`,
//! and the watcher's one watch for every folder.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use hearth_sync_core::fs::{EntryKind, Fs, FsError};
use hearth_sync_core::names::{LocalName, LocalPath};

use super::{LinuxFs, WatchEvent, Watcher};
use crate::unix::tests::{Held, fast, hints, p, scratch, told_within, write};
use crate::watch::Timing;

/// A name that is not UTF-8: Linux holds it, and it comes back byte for
/// byte.
#[test]
fn names_are_bytes() {
    let (_d, mut fs) = scratch();
    let odd = LocalPath(vec![LocalName(vec![b'a', 0xff, 0xfe, b'z'])]);
    write(&mut fs, &odd, b"x");
    let list = fs.list_dir(&LocalPath::root()).unwrap();
    assert!(list.iter().any(|e| e.name.0 == [b'a', 0xff, 0xfe, b'z']));
    assert_eq!(fs.read(&odd, 0, 10).unwrap(), b"x");
}

/// Found by the first end-to-end runs: a file written in a folder that
/// was renamed before the hint was told was hinted under the old path,
/// which named nothing any more.
#[test]
fn a_hint_names_the_folder_where_it_is_when_told_not_where_it_was() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(root.join("a/sub")).unwrap();
    std::fs::create_dir_all(root.join("other")).unwrap();
    let (tx, rx) = mpsc::channel();
    let timing = Timing {
        quiet: Duration::from_millis(400),
        max_delay: Duration::from_secs(2),
        root_check: Duration::from_millis(200),
        ..Timing::PLAN
    };
    let w = Watcher::start(
        &root,
        timing,
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    // A change inside, then the folder renamed and moved within the
    // quiet period.
    std::fs::write(root.join("a/sub/f"), b"x").unwrap();
    std::fs::rename(root.join("a"), root.join("z")).unwrap();
    std::fs::rename(root.join("z"), root.join("other/z")).unwrap();
    let mut told = Vec::new();
    let until = std::time::Instant::now() + Duration::from_secs(4);
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(WatchEvent::Folder(path)) => told.push(path),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(told.contains(&p(&["other", "z", "sub"])), "{told:?}");
    assert!(told.contains(&p(&["other"])), "{told:?}");
    assert!(
        !told
            .iter()
            .any(|t| t.0.first().is_some_and(|n| n.0 == b"a" || n.0 == b"z")),
        "{told:?}"
    );
    // A folder removed with a hint untold: the folder that held it is told.
    std::fs::write(root.join("other/z/sub/g"), b"x").unwrap();
    std::fs::remove_file(root.join("other/z/sub/g")).unwrap();
    std::fs::remove_file(root.join("other/z/sub/f")).unwrap();
    std::fs::remove_dir(root.join("other/z/sub")).unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["other", "z"]))));
    drop(w);
}

/// The other half of finding 3 (and note 38): a mount point inside the
/// root is special, and nothing below it is reached. `/proc` under `/` is
/// the mount every Linux system has; it is only looked at.
#[test]
fn a_mount_point_inside_the_root_is_special_and_not_entered() {
    let mut fs = LinuxFs::new(Path::new("/")).unwrap();
    let st = fs.stat(&p(&["proc"])).unwrap().unwrap();
    assert_eq!(st.kind, EntryKind::Special);
    let listed = fs.list_dir(&LocalPath::root()).unwrap();
    let proc_entry = listed.iter().find(|e| e.name.0 == b"proc").unwrap();
    assert_eq!(proc_entry.meta.kind, EntryKind::Special);
    assert_eq!(fs.list_dir(&p(&["proc"])), Err(FsError::NotAFolder));
    assert_eq!(fs.stat(&p(&["proc", "self"])).unwrap(), None);
    assert!(fs.read(&p(&["proc", "version"]), 0, 10).is_err());
}

/// Finding 4 of the review of 2026-11-27: "scan everything" was told
/// before the watches were placed again, so folders changed while the
/// tree was being watched afresh were in no scan and in no hint (991 of
/// 3,000 in the review's run).
#[test]
fn finding_4_changes_right_after_an_overflow_is_told_are_hinted() {
    use std::collections::BTreeSet;
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    let n = 3000;
    for i in 0..n {
        std::fs::create_dir_all(root.join(format!("d{i}"))).unwrap();
    }
    std::fs::create_dir_all(root.join("flood")).unwrap();
    let (tx, rx) = mpsc::channel();
    // The watcher's thread is held at its first hint until the test lets
    // it go, so that the queue overflows behind it.
    let (release, held) = mpsc::channel::<()>();
    let mut first = true;
    let w = Watcher::start(
        &root,
        fast(),
        Box::new(move |e| {
            if std::mem::take(&mut first) {
                let _ = held.recv();
            }
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::write(root.join("flood/first"), b"x").unwrap();
    // The first hint is due after the quiet time; the thread then waits.
    std::thread::sleep(Duration::from_millis(700));
    // Far more events than the queue holds (16,384 by default; a larger
    // setting only makes this test pass without an overflow, which the
    // first assertion below would show).
    for i in 0..40_000 {
        std::fs::write(root.join("flood").join(format!("f{i}")), b"x").unwrap();
    }
    release.send(()).unwrap();
    assert!(
        hints(&rx, &WatchEvent::Overflow),
        "the queue did not overflow"
    );
    // What a host does on hearing it: it starts to scan. Every folder
    // changed from now on must be hinted.
    for i in 0..n {
        std::fs::write(root.join(format!("d{i}/new")), b"x").unwrap();
    }
    let mut hinted = BTreeSet::new();
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while hinted.len() < n {
        let Some(left) = until.checked_duration_since(std::time::Instant::now()) else {
            break;
        };
        match rx.recv_timeout(left) {
            Ok(WatchEvent::Folder(path)) => {
                if path.0.first().is_some_and(|c| c.0.starts_with(b"d")) {
                    hinted.insert(path);
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert_eq!(
        hinted.len(),
        n,
        "folders changed after the overflow was told"
    );
    drop(w);
}

/// What a tree held when it was first watched may be news at any depth:
/// only its top folder was hinted.
#[test]
fn every_folder_of_a_tree_that_appeared_is_hinted() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let held = Held::start(&root);
    std::fs::create_dir_all(root.join("n/m/k")).unwrap();
    let told = held.read_the_batch();
    for folder in [&["n"][..], &["n", "m"], &["n", "m", "k"]] {
        assert!(told.contains(&WatchEvent::Folder(p(folder))), "{told:?}");
    }
    drop(held.watcher);
}

/// Finding 5, a folder that cannot be watched: told once, by its path,
/// and the rest of the tree is watched all the same. A process with every
/// right (the build container's) is refused nothing by the kernel, so
/// there the telling itself is checked on the watcher's own state.
#[test]
fn finding_5_a_folder_that_cannot_be_watched_is_told_once() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(root.join("closed/inner")).unwrap();
    std::fs::create_dir_all(root.join("open")).unwrap();
    let closed = root.join("closed");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let refused = std::fs::read_dir(&closed).is_err();
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(
        &root,
        fast(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::write(root.join("open/f"), b"x").unwrap();
    let told = told_within(&rx, Duration::from_millis(600));
    assert!(told.contains(&WatchEvent::Folder(p(&["open"]))), "{told:?}");
    let unwatched = told
        .iter()
        .filter(|e| **e == WatchEvent::Unwatched(p(&["closed"])))
        .count();
    assert_eq!(unwatched, usize::from(refused), "{told:?}");
    drop(w);
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(super::watch::tests_support::unwatched_twice(&root), 1);
}
