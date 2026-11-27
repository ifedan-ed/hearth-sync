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
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    assert!(probe(&d.path().join("missing")).is_err());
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
