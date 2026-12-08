//! Tests of the Linux file system on a real folder: each call, the root
//! guard, the refusals that keep the engine inside the root, the probe and
//! the watcher. They run on whatever file system the build directory is on
//! (ext4, xfs or btrfs on the build machines and CI).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use hearth_sync_core::fs::{EntryKind, Fs, FsError};
use hearth_sync_core::names::LocalPath;

use super::watch::{Timing, WatchEvent, Watcher};
use super::{LinuxFs, probe};

fn p(parts: &[&str]) -> LocalPath {
    LocalPath::from_strs(parts)
}

/// A scratch folder holding the root `root` and, beside it, `outside`.
fn scratch() -> (tempfile::TempDir, LinuxFs) {
    let dir = tempfile::tempdir().expect("a scratch folder");
    std::fs::create_dir(dir.path().join("root")).unwrap();
    std::fs::create_dir(dir.path().join("outside")).unwrap();
    let fs = LinuxFs::new(&dir.path().join("root")).unwrap();
    (dir, fs)
}

fn write(fs: &mut LinuxFs, path: &LocalPath, bytes: &[u8]) {
    fs.create(path).unwrap();
    fs.write_at(path, 0, bytes).unwrap();
}

#[test]
fn a_relative_root_is_refused() {
    assert!(LinuxFs::new(Path::new("relative/root")).is_err());
}

#[test]
fn files_are_made_written_read_and_listed() {
    let (_d, mut fs) = scratch();
    fs.mkdir(&p(&["docs"])).unwrap();
    write(&mut fs, &p(&["docs", "a.txt"]), b"hello world");
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 6, 100).unwrap(), b"world");
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 0, 5).unwrap(), b"hello");
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 50, 5).unwrap(), b"");
    let list = fs.list_dir(&p(&["docs"])).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name.0, b"a.txt");
    assert_eq!(list[0].meta.kind, EntryKind::File);
    assert_eq!(list[0].meta.size, 11);
    let st = fs.stat(&p(&["docs", "a.txt"])).unwrap().unwrap();
    assert_eq!(st.file_id, list[0].meta.file_id);
    assert_eq!(fs.stat(&p(&["docs", "none"])).unwrap(), None);
    assert_eq!(fs.stat(&p(&["docs", "a.txt", "below"])).unwrap(), None);
    assert_eq!(fs.create(&p(&["docs", "a.txt"])), Err(FsError::Exists));
    fs.truncate(&p(&["docs", "a.txt"]), 5).unwrap();
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 0, 100).unwrap(), b"hello");
    fs.sync_file(&p(&["docs", "a.txt"])).unwrap();
    fs.sync_dir(&p(&["docs"])).unwrap();
    assert!(fs.free_space().unwrap() > 0);
    assert_eq!(fs.volume().unwrap(), fs.volume().unwrap());
}

#[test]
fn rename_never_replaces_and_exchange_keeps_both() {
    let (_d, mut fs) = scratch();
    write(&mut fs, &p(&["a"]), b"old");
    write(&mut fs, &p(&["b"]), b"new");
    assert_eq!(
        fs.rename_noreplace(&p(&["a"]), &p(&["b"])),
        Err(FsError::Exists)
    );
    assert_eq!(fs.read(&p(&["b"]), 0, 10).unwrap(), b"new");
    let id_a = fs.stat(&p(&["a"])).unwrap().unwrap().file_id;
    fs.exchange(&p(&["a"]), &p(&["b"])).unwrap();
    assert_eq!(fs.read(&p(&["a"]), 0, 10).unwrap(), b"new");
    assert_eq!(fs.read(&p(&["b"]), 0, 10).unwrap(), b"old");
    assert_eq!(fs.stat(&p(&["b"])).unwrap().unwrap().file_id, id_a);
    fs.mkdir(&p(&["d"])).unwrap();
    fs.rename_noreplace(&p(&["a"]), &p(&["d", "a"])).unwrap();
    assert!(fs.rename_noreplace(&p(&["d"]), &p(&["d", "x"])).is_err());
    assert_eq!(fs.remove_empty_dir(&p(&["d"])), Err(FsError::NotEmpty));
}

#[test]
fn times_and_the_execute_bit_are_set() {
    let (d, mut fs) = scratch();
    write(&mut fs, &p(&["run.sh"]), b"#!/bin/sh\n");
    let t = 1_795_615_402_123_456_789;
    fs.set_meta(&p(&["run.sh"]), t, true).unwrap();
    let st = fs.stat(&p(&["run.sh"])).unwrap().unwrap();
    assert_eq!(st.mtime_ns, t);
    assert!(st.exec);
    fs.set_meta(&p(&["run.sh"]), -1_500_000_000, false).unwrap();
    let st = fs.stat(&p(&["run.sh"])).unwrap().unwrap();
    assert_eq!(st.mtime_ns, -1_500_000_000);
    assert!(!st.exec);
    // A read-only file still takes its time (a read-only share, 3.9).
    let real = d.path().join("root/run.sh");
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o444)).unwrap();
    fs.set_meta(&p(&["run.sh"]), t, false).unwrap();
    assert_eq!(fs.stat(&p(&["run.sh"])).unwrap().unwrap().mtime_ns, t);
}

#[test]
fn links_are_reported_and_never_followed() {
    let (d, mut fs) = scratch();
    let outside = d.path().join("outside");
    std::fs::write(outside.join("secret"), b"not the root's").unwrap();
    std::os::unix::fs::symlink(&outside, d.path().join("root/out")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret"), d.path().join("root/file-link")).unwrap();
    let list = fs.list_dir(&LocalPath::root()).unwrap();
    assert_eq!(list.len(), 2);
    for e in &list {
        assert!(matches!(e.meta.kind, EntryKind::Symlink(_)), "{e:?}");
    }
    // Through a link to a folder: refused, nothing made outside.
    assert_eq!(fs.create(&p(&["out", "x"])), Err(FsError::NotAFolder));
    assert_eq!(fs.list_dir(&p(&["out"])), Err(FsError::NotAFolder));
    assert!(!outside.join("x").exists());
    // At a link to a file: never read or written through.
    assert!(fs.read(&p(&["file-link"]), 0, 100).is_err());
    assert!(fs.write_at(&p(&["file-link"]), 0, b"x").is_err());
    assert!(fs.set_meta(&p(&["file-link"]), 0, true).is_err());
    assert_eq!(
        std::fs::read(outside.join("secret")).unwrap(),
        b"not the root's"
    );
}

#[test]
fn another_folder_at_the_root_is_not_the_root() {
    let (d, mut fs) = scratch();
    fs.write_marker("m1").unwrap();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("m1"));
    let root = d.path().join("root");
    std::fs::rename(&root, d.path().join("away")).unwrap();
    assert_eq!(
        fs.list_dir(&LocalPath::root()),
        Err(FsError::RootUnavailable)
    );
    assert_eq!(fs.read_marker(), Err(FsError::RootUnavailable));
    // An empty folder where the root was (an unmounted disk's mount point).
    std::fs::create_dir(&root).unwrap();
    assert_eq!(
        fs.list_dir(&LocalPath::root()),
        Err(FsError::RootUnavailable)
    );
    assert_eq!(fs.volume(), Err(FsError::RootUnavailable));
    // Writing a marker makes the folder there the root.
    fs.write_marker("m2").unwrap();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("m2"));
    assert!(fs.list_dir(&LocalPath::root()).is_ok());
}

#[test]
fn a_root_without_marker_reads_none() {
    let (_d, mut fs) = scratch();
    assert_eq!(fs.read_marker().unwrap(), None);
}

#[test]
fn removals_keep_to_their_places() {
    let (d, mut fs) = scratch();
    write(&mut fs, &p(&["keep.txt"]), b"mine");
    assert!(fs.remove_temp(&p(&["keep.txt"])).is_err());
    assert!(fs.remove_held(&p(&["keep.txt"])).is_err());
    assert!(fs.remove_held(&p(&[".hearthsync", "held"])).is_err());
    assert!(fs.stat(&p(&["keep.txt"])).unwrap().is_some());
    // Temporary files: in .hearthsync/tmp, or a .hearthtmp name.
    fs.mkdir(&p(&[".hearthsync"])).unwrap();
    fs.mkdir(&p(&[".hearthsync", "tmp"])).unwrap();
    write(&mut fs, &p(&[".hearthsync", "tmp", "7"]), b"t");
    fs.remove_temp(&p(&[".hearthsync", "tmp", "7"])).unwrap();
    write(&mut fs, &p(&[".7.hearthtmp"]), b"t");
    fs.remove_temp(&p(&[".7.hearthtmp"])).unwrap();
    // A held folder goes whole; a link inside is removed, not followed.
    let outside = d.path().join("outside");
    std::fs::write(outside.join("precious"), b"x").unwrap();
    fs.mkdir(&p(&[".hearthsync", "held"])).unwrap();
    fs.mkdir(&p(&[".hearthsync", "held", "2026-11-27"]))
        .unwrap();
    fs.mkdir(&p(&[".hearthsync", "held", "2026-11-27", "3"]))
        .unwrap();
    write(
        &mut fs,
        &p(&[".hearthsync", "held", "2026-11-27", "3", "f"]),
        b"x",
    );
    std::os::unix::fs::symlink(
        &outside,
        d.path().join("root/.hearthsync/held/2026-11-27/3/link"),
    )
    .unwrap();
    fs.remove_held(&p(&[".hearthsync", "held", "2026-11-27", "3"]))
        .unwrap();
    assert!(
        fs.stat(&p(&[".hearthsync", "held", "2026-11-27", "3"]))
            .unwrap()
            .is_none()
    );
    assert!(outside.join("precious").exists());
}

#[test]
fn the_probe_reads_this_volume_and_leaves_nothing() {
    let d = tempfile::tempdir().unwrap();
    let found = probe(d.path()).expect("the build volume can be a root");
    assert!(found.rules.max_name_bytes.is_some());
    // The build volumes keep a trailing dot and tell `a` from `A`.
    assert!(!found.rules.windows_names);
    assert!(!found.rules.case_insensitive);
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    assert!(probe(&d.path().join("missing")).is_err());
}

/// Note 24 of the review of 2026-11-27: a probe that was killed left its
/// folder at the root for ever.
#[test]
fn note_24_the_probe_removes_what_a_killed_probe_left() {
    let d = tempfile::tempdir().unwrap();
    let left = d.path().join(".4711-123.probe.hearthtmp");
    std::fs::create_dir(&left).unwrap();
    std::fs::write(left.join("a"), b"").unwrap();
    std::fs::write(left.join("b"), b"").unwrap();
    // Not a probe's: other temporary names and the person's own folders
    // are left alone.
    std::fs::create_dir(d.path().join(".7.hearthtmp")).unwrap();
    std::fs::create_dir(d.path().join("mine.probe")).unwrap();
    probe(d.path()).unwrap();
    assert!(!left.exists());
    assert!(d.path().join(".7.hearthtmp").exists());
    assert!(d.path().join("mine.probe").exists());
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
}

fn hints(rx: &mpsc::Receiver<WatchEvent>, want: &WatchEvent) -> bool {
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(e) if &e == want => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

#[test]
fn the_watcher_hints_folders_by_their_present_path() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    std::fs::create_dir_all(root.join(".hearthsync/tmp")).unwrap();
    let (tx, rx) = mpsc::channel();
    let timing = Timing {
        quiet: Duration::from_millis(50),
        max_delay: Duration::from_millis(500),
        root_check: Duration::from_millis(200),
    };
    let w = Watcher::start(
        &root,
        timing,
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::write(root.join("a/b/f"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["a", "b"]))));
    // A folder renamed: its watch reports under the new path.
    std::fs::rename(root.join("a"), root.join("c")).unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(LocalPath::root())));
    std::fs::write(root.join("c/b/g"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["c", "b"]))));
    // A new folder and what is made in it at once.
    std::fs::create_dir_all(root.join("n/m")).unwrap();
    std::fs::write(root.join("n/m/f"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["n"]))));
    // The folder made inside it is watched as well: a later change there
    // is hinted under its own path.
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(root.join("n/m/later"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["n", "m"]))));
    // The engine's own folder is never watched.
    std::fs::write(root.join(".hearthsync/tmp/1"), b"x").unwrap();
    // A folder moved out of the root: nothing more from it.
    std::fs::rename(root.join("c"), d.path().join("gone")).unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(LocalPath::root())));
    std::fs::write(d.path().join("gone/b/h"), b"x").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    while let Ok(e) = rx.try_recv() {
        assert!(
            !matches!(&e, WatchEvent::Folder(p) if p.0.first().is_some_and(|n| n.0 == b"c" || n.0 == b".hearthsync")),
            "{e:?}"
        );
    }
    drop(w);
}

#[test]
fn names_are_bytes_and_what_cannot_be_a_name_is_refused() {
    use hearth_sync_core::names::LocalName;
    let (_d, mut fs) = scratch();
    // Not UTF-8: Linux holds it, and it comes back byte for byte.
    let odd = LocalPath(vec![LocalName(vec![b'a', 0xff, 0xfe, b'z'])]);
    write(&mut fs, &odd, b"x");
    let list = fs.list_dir(&LocalPath::root()).unwrap();
    assert!(list.iter().any(|e| e.name.0 == [b'a', 0xff, 0xfe, b'z']));
    assert_eq!(fs.read(&odd, 0, 10).unwrap(), b"x");
    // Longer than the volume holds: said as such, never cut short.
    let long = LocalPath(vec![LocalName(vec![b'n'; 300])]);
    assert_eq!(fs.create(&long), Err(FsError::NameNotHoldable));
    assert_eq!(fs.mkdir(&long), Err(FsError::NameNotHoldable));
    // A component that is not one name never reaches the kernel.
    for bad in [&b".."[..], b".", b"", b"a/b", b"a\0b"] {
        let path = LocalPath(vec![LocalName(bad.to_vec())]);
        assert_eq!(fs.create(&path), Err(FsError::NameNotHoldable), "{bad:?}");
    }
    let up = LocalPath(vec![
        LocalName(b"..".to_vec()),
        LocalName(b"outside".to_vec()),
    ]);
    assert!(fs.list_dir(&up).is_err());
}

#[test]
fn a_folder_is_removed_only_when_empty_and_a_file_never_by_that_call() {
    let (_d, mut fs) = scratch();
    fs.mkdir(&p(&["d"])).unwrap();
    write(&mut fs, &p(&["d", "f"]), b"x");
    assert_eq!(fs.remove_empty_dir(&p(&["d"])), Err(FsError::NotEmpty));
    assert!(fs.remove_empty_dir(&p(&["d", "f"])).is_err());
    assert_eq!(fs.read(&p(&["d", "f"]), 0, 1).unwrap(), b"x");
    assert_eq!(fs.remove_empty_dir(&p(&["none"])), Err(FsError::NotFound));
}

#[test]
fn the_watcher_hints_a_tree_that_is_moved_in_whole() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(d.path().join("coming/deep/er")).unwrap();
    let (tx, rx) = mpsc::channel();
    let timing = Timing {
        quiet: Duration::from_millis(50),
        max_delay: Duration::from_millis(500),
        root_check: Duration::from_millis(200),
    };
    let w = Watcher::start(
        &root,
        timing,
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::rename(d.path().join("coming"), root.join("arrived")).unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(LocalPath::root())));
    // The folders that came with it are watched too.
    std::thread::sleep(Duration::from_millis(200));
    std::fs::write(root.join("arrived/deep/er/f"), b"x").unwrap();
    assert!(hints(
        &rx,
        &WatchEvent::Folder(p(&["arrived", "deep", "er"]))
    ));
    drop(w);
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

/// Finding 1 of the review of 2026-11-27 (I6): a root that was removed
/// and made again got the same inode number and was taken for the root,
/// so an empty folder read as "everything was deleted".
#[test]
fn finding_1_a_root_removed_and_made_again_is_not_the_root() {
    let (d, mut fs) = scratch();
    fs.write_marker("m1").unwrap();
    write(&mut fs, &p(&["keep.txt"]), b"x");
    let root = d.path().join("root");
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir(&root).unwrap();
    assert_eq!(
        fs.list_dir(&LocalPath::root()),
        Err(FsError::RootUnavailable)
    );
    assert_eq!(fs.read_marker(), Err(FsError::RootUnavailable));
    assert_eq!(fs.volume(), Err(FsError::RootUnavailable));
    assert_eq!(fs.stat(&LocalPath::root()), Err(FsError::RootUnavailable));
    assert_eq!(fs.create(&p(&["new"])), Err(FsError::RootUnavailable));
    assert_eq!(fs.free_space(), Err(FsError::RootUnavailable));
    assert!(!root.join("new").exists());
    // Again and again: nothing but the marker's writing or the host's
    // "look again" ends it.
    assert_eq!(
        fs.list_dir(&LocalPath::root()),
        Err(FsError::RootUnavailable)
    );
    // The host has the engine look again: the folder there now is read as
    // it is, with no marker, which is what the engine's guard refuses.
    fs.look_again();
    assert_eq!(fs.read_marker().unwrap(), None);
    assert_eq!(fs.list_dir(&LocalPath::root()).unwrap(), Vec::new());
}

/// Finding 1, the root only removed: the folder held is no longer linked.
#[test]
fn finding_1_a_root_that_was_removed_is_gone() {
    let (d, mut fs) = scratch();
    fs.write_marker("m1").unwrap();
    std::fs::remove_dir_all(d.path().join("root")).unwrap();
    assert_eq!(fs.read_marker(), Err(FsError::RootUnavailable));
    fs.look_again();
    assert_eq!(fs.read_marker(), Err(FsError::RootUnavailable));
}

/// The other direction of finding 1 (and note 38): the same folder moved
/// away and back is the root again without anyone's word, and after
/// "look again" too.
#[test]
fn finding_1_the_root_moved_away_and_back_is_the_root_again() {
    let (d, mut fs) = scratch();
    fs.write_marker("m1").unwrap();
    write(&mut fs, &p(&["keep.txt"]), b"x");
    let root = d.path().join("root");
    std::fs::rename(&root, d.path().join("away")).unwrap();
    assert_eq!(fs.read_marker(), Err(FsError::RootUnavailable));
    std::fs::rename(d.path().join("away"), &root).unwrap();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("m1"));
    assert_eq!(fs.read(&p(&["keep.txt"]), 0, 10).unwrap(), b"x");
    std::fs::rename(&root, d.path().join("away")).unwrap();
    fs.look_again();
    assert_eq!(fs.read_marker(), Err(FsError::RootUnavailable));
    std::fs::rename(d.path().join("away"), &root).unwrap();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("m1"));
}

/// The mount point at or above a path: the first folder, going up, whose
/// parent is on another device (or the file system's root).
fn mount_point_above(path: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::MetadataExt;
    let mut at = std::fs::canonicalize(path).unwrap();
    loop {
        let Some(parent) = at.parent().map(Path::to_path_buf) else {
            return at;
        };
        if std::fs::metadata(&parent).unwrap().dev() != std::fs::metadata(&at).unwrap().dev() {
            return at;
        }
        at = parent;
    }
}

/// Finding 3 of the review of 2026-11-27: a root that is a mount point (a
/// disk mounted as the synced folder) was reported as a special file, and
/// the engine never started on it.
#[test]
fn finding_3_a_root_that_is_a_mount_point_is_a_folder() {
    let d = tempfile::tempdir().unwrap();
    // The mount point of the volume the tests run on; only looked at.
    let mount_point = mount_point_above(d.path());
    let mut fs = LinuxFs::new(&mount_point).unwrap();
    let st = fs.stat(&LocalPath::root()).unwrap().unwrap();
    assert_eq!(st.kind, EntryKind::Folder, "{}", mount_point.display());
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

/// Note 38: special files in a listing, and a FIFO standing at a file's
/// name is never opened (the call would block for ever on it).
#[test]
fn a_fifo_is_special_and_is_not_opened() {
    let (d, mut fs) = scratch();
    let fifo = d.path().join("root/pipe");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
    let list = fs.list_dir(&LocalPath::root()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].meta.kind, EntryKind::Special);
    assert_eq!(list[0].meta.size, 0);
    assert!(fs.read(&p(&["pipe"]), 0, 10).is_err());
    assert!(fs.write_at(&p(&["pipe"]), 0, b"x").is_err());
    assert!(fs.sync_file(&p(&["pipe"])).is_err());
}

/// Note 38: `remove_temp` on a folder removes it only when empty.
#[test]
fn a_temporary_folder_is_removed_only_when_empty() {
    let (d, mut fs) = scratch();
    fs.mkdir(&p(&[".3.hearthtmp"])).unwrap();
    write(&mut fs, &p(&[".3.hearthtmp", "f"]), b"x");
    assert_eq!(
        fs.remove_temp(&p(&[".3.hearthtmp"])),
        Err(FsError::NotEmpty)
    );
    assert_eq!(fs.read(&p(&[".3.hearthtmp", "f"]), 0, 1).unwrap(), b"x");
    // The file inside is not one of the engine's names: refused.
    assert!(fs.remove_temp(&p(&[".3.hearthtmp", "f"])).is_err());
    std::fs::remove_file(d.path().join("root/.3.hearthtmp/f")).unwrap();
    fs.remove_temp(&p(&[".3.hearthtmp"])).unwrap();
    assert_eq!(fs.stat(&p(&[".3.hearthtmp"])).unwrap(), None);
    assert_eq!(
        fs.remove_temp(&p(&[".3.hearthtmp"])),
        Err(FsError::NotFound)
    );
}

/// Note 38: free space is what the volume says this user may write.
#[test]
fn free_space_is_what_the_volume_reports() {
    let (d, mut fs) = scratch();
    let vfs = rustix::fs::statvfs(d.path().join("root")).unwrap();
    let said = vfs.f_bavail * vfs.f_frsize;
    let free = fs.free_space().unwrap();
    // Other work on the build volume moves it between the two readings.
    assert!(free.abs_diff(said) < (1 << 30), "{free} against {said}");
}

/// Notes 21 and 25 of the review of 2026-11-27: an item deeper than the
/// system's limit for one path (4,096 bytes) could not be reached though
/// every name fits, and a held tree was emptied with one open descriptor
/// for each level.
#[test]
fn note_25_a_path_longer_than_the_systems_limit_is_reached() {
    let (d, mut fs) = scratch();
    // 30 levels of 200 bytes: 6,029 bytes of path below the root.
    let mut path = LocalPath::root();
    for i in 0..30 {
        let mut name = vec![b'a' + u8::try_from(i % 26).unwrap(); 200];
        name.extend_from_slice(format!("{i}").as_bytes());
        path = path.join(&hearth_sync_core::names::LocalName(name));
        fs.mkdir(&path).unwrap();
    }
    let file = path.join(&hearth_sync_core::names::LocalName(b"deep.txt".to_vec()));
    write(&mut fs, &file, b"deep down");
    assert_eq!(fs.read(&file, 5, 100).unwrap(), b"down");
    assert_eq!(fs.stat(&file).unwrap().unwrap().size, 9);
    assert_eq!(fs.list_dir(&path).unwrap().len(), 1);
    fs.sync_file(&file).unwrap();
    fs.sync_dir(&path).unwrap();
    let moved = path.join(&hearth_sync_core::names::LocalName(b"moved.txt".to_vec()));
    fs.rename_noreplace(&file, &moved).unwrap();
    assert_eq!(fs.read(&moved, 0, 4).unwrap(), b"deep");
    // The same tree, held and then removed whole (note 21).
    fs.mkdir(&p(&[".hearthsync"])).unwrap();
    fs.mkdir(&p(&[".hearthsync", "held"])).unwrap();
    fs.mkdir(&p(&[".hearthsync", "held", "2026-11-27"]))
        .unwrap();
    let top = LocalPath(vec![path.0[0].clone()]);
    let held = p(&[".hearthsync", "held", "2026-11-27", "9"]);
    fs.rename_noreplace(&top, &held).unwrap();
    fs.remove_held(&held).unwrap();
    assert_eq!(fs.stat(&held).unwrap(), None);
    assert_eq!(
        std::fs::read_dir(d.path().join("root/.hearthsync/held/2026-11-27"))
            .unwrap()
            .count(),
        0
    );
}

/// Note 21: `remove_held` takes an entry with everything below it: wide
/// folders, folders in folders, and a day's folder as a whole.
#[test]
fn note_21_a_held_entry_goes_with_everything_below_it() {
    let (d, mut fs) = scratch();
    let day = d.path().join("root/.hearthsync/held/2026-11-27");
    for a in 0..4 {
        for b in 0..4 {
            let dir = day.join(format!("7/a{a}/b{b}"));
            std::fs::create_dir_all(&dir).unwrap();
            for f in 0..3 {
                std::fs::write(dir.join(format!("f{f}")), b"x").unwrap();
            }
        }
        std::fs::write(day.join(format!("7/a{a}/file")), b"x").unwrap();
    }
    std::fs::write(day.join("8"), b"a held file").unwrap();
    // One file.
    fs.remove_held(&p(&[".hearthsync", "held", "2026-11-27", "8"]))
        .unwrap();
    assert!(!day.join("8").exists());
    assert!(day.join("7/a0/b0/f0").exists());
    // One held folder.
    fs.remove_held(&p(&[".hearthsync", "held", "2026-11-27", "7"]))
        .unwrap();
    assert!(!day.join("7").exists());
    assert_eq!(
        fs.remove_held(&p(&[".hearthsync", "held", "2026-11-27", "7"])),
        Err(FsError::NotFound)
    );
    // The day itself, once empty or not; never the holding area.
    std::fs::write(day.join("9"), b"x").unwrap();
    fs.remove_held(&p(&[".hearthsync", "held", "2026-11-27"]))
        .unwrap();
    assert!(!day.exists());
    assert!(fs.remove_held(&p(&[".hearthsync", "held"])).is_err());
    assert!(d.path().join("root/.hearthsync/held").exists());
}

fn fast() -> Timing {
    Timing {
        quiet: Duration::from_millis(50),
        max_delay: Duration::from_millis(500),
        root_check: Duration::from_millis(200),
    }
}

/// Everything told within a time.
fn told_within(rx: &mpsc::Receiver<WatchEvent>, time: Duration) -> Vec<WatchEvent> {
    let mut got = Vec::new();
    let until = std::time::Instant::now() + time;
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(e) => got.push(e),
            Err(_) => break,
        }
    }
    got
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

/// Finding 5 of the review of 2026-11-27: when the root went away the
/// watcher ended for good and told nobody; the host went on believing it
/// had a watcher.
#[test]
fn finding_5_the_watcher_tells_when_its_root_is_moved_away() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(root.join("a")).unwrap();
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(
        &root,
        fast(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::write(root.join("a/f"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["a"]))));
    std::fs::rename(&root, d.path().join("away")).unwrap();
    assert!(hints(&rx, &WatchEvent::Stopped));
    // It is the last thing told: the thread has ended.
    std::fs::write(d.path().join("away/a/g"), b"x").unwrap();
    assert_eq!(told_within(&rx, Duration::from_millis(400)), Vec::new());
    drop(w);
    // What the host does next: a new watcher. With the root away it does
    // not start; once the root is back it does, and hints again.
    let (tx, rx) = mpsc::channel();
    let sink = move |e| {
        let _ = tx.send(e);
    };
    assert!(Watcher::start(&root, fast(), Box::new(sink.clone())).is_err());
    std::fs::rename(d.path().join("away"), &root).unwrap();
    let w = Watcher::start(&root, fast(), Box::new(sink)).unwrap();
    std::fs::write(root.join("a/h"), b"x").unwrap();
    std::fs::write(root.join("top"), b"x").unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(p(&["a"]))));
    drop(w);
}

/// Finding 5, the root removed. The kernel says nothing of it while the
/// folder is held open, so the watcher looks for itself.
#[test]
fn finding_5_the_watcher_tells_when_its_root_is_removed() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(
        &root,
        fast(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(hints(&rx, &WatchEvent::Stopped));
    drop(w);
    // An empty root, removed without one event, and a folder made again
    // in its place: the folder watched is not what the path leads to.
    std::fs::create_dir_all(&root).unwrap();
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(
        &root,
        fast(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::remove_dir(&root).unwrap();
    std::fs::create_dir(&root).unwrap();
    assert!(hints(&rx, &WatchEvent::Stopped));
    drop(w);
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

/// Notes 19 and 20 of the review of 2026-11-27: the watcher reached
/// folders by absolute paths, so a folder swapped for a link was listed
/// and watched through the link. It now reaches them beneath the root's
/// descriptor: a link to a folder is never watched or listed.
#[test]
fn note_20_the_watcher_never_watches_through_a_link() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    let outside = d.path().join("outside");
    std::fs::create_dir_all(root.join("real")).unwrap();
    std::fs::create_dir_all(outside.join("inner")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(
        &root,
        fast(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    // A link made while it runs, too.
    std::os::unix::fs::symlink(&outside, root.join("later-link")).unwrap();
    assert!(hints(&rx, &WatchEvent::Folder(LocalPath::root())));
    std::fs::write(outside.join("f"), b"x").unwrap();
    std::fs::write(outside.join("inner/f"), b"x").unwrap();
    std::fs::write(root.join("real/f"), b"x").unwrap();
    let told = told_within(&rx, Duration::from_millis(600));
    assert_eq!(told, vec![WatchEvent::Folder(p(&["real"]))]);
    drop(w);
}
