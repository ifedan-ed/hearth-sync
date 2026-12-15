//! Tests of the Windows watcher on a real NTFS folder: hints by folder,
//! a renamed folder's hints carried to its new path, the engine's folder
//! never hinted, and `Stopped` when the root is removed or moved away.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hearth_sync_core::names::LocalPath;

use super::watch::Watcher;
use crate::watch::{Timing, WatchEvent};

fn p(parts: &[&str]) -> LocalPath {
    LocalPath::from_strs(parts)
}

/// Short timings, so a test waits little.
fn fast() -> Timing {
    Timing {
        quiet: Duration::from_millis(100),
        max_delay: Duration::from_millis(500),
        root_check: Duration::from_millis(200),
    }
}

fn start(root: &Path) -> (Watcher, mpsc::Receiver<WatchEvent>) {
    let (tx, rx) = mpsc::channel();
    let w = Watcher::start(
        root,
        fast(),
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    (w, rx)
}

/// Everything told within `time`.
fn told_within(rx: &mpsc::Receiver<WatchEvent>, time: Duration) -> Vec<WatchEvent> {
    let end = Instant::now() + time;
    let mut out = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(e) => out.push(e),
            Err(_) => break,
        }
    }
    out
}

#[test]
fn a_change_is_hinted_by_its_folder() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("a").join("b")).unwrap();
    let (_w, rx) = start(d.path());
    std::fs::write(d.path().join("a").join("b").join("f.txt"), b"x").unwrap();
    std::fs::write(d.path().join("top.txt"), b"x").unwrap();
    let told = told_within(&rx, Duration::from_secs(2));
    assert!(
        told.contains(&WatchEvent::Folder(p(&["a", "b"]))),
        "{told:?}"
    );
    assert!(told.contains(&WatchEvent::Folder(p(&[]))), "{told:?}");
}

#[test]
fn the_engines_folder_is_never_hinted() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join(".hearthsync").join("tmp")).unwrap();
    let (_w, rx) = start(d.path());
    std::fs::write(d.path().join(".hearthsync").join("tmp").join("1"), b"x").unwrap();
    let told = told_within(&rx, Duration::from_secs(1));
    assert_eq!(told, []);
}

#[test]
fn a_folder_renamed_in_the_quiet_period_is_hinted_at_its_new_path() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("old").join("in")).unwrap();
    let (_w, rx) = start(d.path());
    std::fs::write(d.path().join("old").join("in").join("f"), b"x").unwrap();
    std::fs::rename(d.path().join("old"), d.path().join("new")).unwrap();
    let told = told_within(&rx, Duration::from_secs(2));
    assert!(
        told.contains(&WatchEvent::Folder(p(&["new", "in"]))),
        "{told:?}"
    );
    assert!(
        !told.contains(&WatchEvent::Folder(p(&["old", "in"]))),
        "{told:?}"
    );
}

#[test]
fn many_changes_at_once_are_hinted_or_told_as_lost() {
    // Thousands of names made faster than the watcher reads: every folder
    // is hinted, or the loss is told (`Overflow`); never silence.
    let d = tempfile::tempdir().unwrap();
    let (_w, rx) = start(d.path());
    for i in 0..5000 {
        std::fs::write(
            d.path().join(format!("file-with-a-long-name-{i:05}.txt")),
            b"x",
        )
        .unwrap();
    }
    let told = told_within(&rx, Duration::from_secs(3));
    assert!(
        told.contains(&WatchEvent::Folder(p(&[]))) || told.contains(&WatchEvent::Overflow),
        "{told:?}"
    );
}

#[test]
fn the_watcher_tells_when_its_root_is_removed() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir(&root).unwrap();
    let (_w, rx) = start(&root);
    std::fs::remove_dir(&root).unwrap();
    let told = told_within(&rx, Duration::from_secs(2));
    assert_eq!(told.last(), Some(&WatchEvent::Stopped), "{told:?}");
}

#[test]
fn the_watcher_tells_when_its_root_is_moved_away() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    std::fs::create_dir(&root).unwrap();
    let (_w, rx) = start(&root);
    std::fs::rename(&root, d.path().join("moved")).unwrap();
    let told = told_within(&rx, Duration::from_secs(2));
    assert_eq!(told.last(), Some(&WatchEvent::Stopped), "{told:?}");
}

#[test]
fn dropping_the_watcher_ends_it_quietly() {
    let d = tempfile::tempdir().unwrap();
    let (w, rx) = start(d.path());
    drop(w);
    assert_eq!(told_within(&rx, Duration::from_millis(300)), []);
}
