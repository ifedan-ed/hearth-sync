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
        ..Timing::PLAN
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
fn changes_the_system_could_not_keep_are_told_as_lost_and_the_watch_goes_on() {
    // The sink blocks at the first hint, as a slow host would: the
    // watcher reads no changes meanwhile, so the system's own buffer of
    // them (as large as the watcher's, 64 KiB) fills with the names made
    // here and the system drops the rest. That loss must be told
    // (`Overflow`), and a change after it hinted: the watch went on
    // (finding 4 of the review of 2026-12-15).
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("after")).unwrap();
    let (tx, rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = std::sync::Mutex::new(Some(release_rx));
    let _w = Watcher::start(
        d.path(),
        fast(),
        Box::new(move |e| {
            if let Some(r) = release_rx.lock().unwrap().take() {
                let _ = r.recv();
            }
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    std::fs::write(d.path().join("first.txt"), b"x").unwrap();
    // The first hint is due after the quiet time; then the sink blocks.
    std::thread::sleep(Duration::from_millis(400));
    for i in 0..4000 {
        let name = format!("a-name-long-enough-to-fill-the-buffer-quickly-{i:05}.txt");
        std::fs::write(d.path().join(name), b"x").unwrap();
    }
    release_tx.send(()).unwrap();
    let told = told_within(&rx, Duration::from_secs(3));
    assert!(
        told.contains(&WatchEvent::Overflow),
        "{:?}",
        &told[..told.len().min(5)]
    );
    std::fs::write(d.path().join("after").join("f.txt"), b"x").unwrap();
    let told = told_within(&rx, Duration::from_secs(2));
    assert!(
        told.contains(&WatchEvent::Folder(p(&["after"]))),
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

/// Word's save: temporary names that look like short ones come and go in a
/// folder. The folder is told, not "scan everything".
#[test]
fn words_temporary_files_are_told_by_their_folder() {
    let d = tempfile::tempdir().unwrap();
    let docs = d.path().join("docs");
    std::fs::create_dir(&docs).unwrap();
    std::fs::write(docs.join("a.docx"), b"old").unwrap();
    let (_w, rx) = start(d.path());
    std::fs::write(docs.join("~$a.docx"), b"owner").unwrap();
    std::fs::write(docs.join("~WRD0001.tmp"), b"new").unwrap();
    std::fs::rename(docs.join("a.docx"), docs.join("~WRL0002.tmp")).unwrap();
    std::fs::rename(docs.join("~WRD0001.tmp"), docs.join("a.docx")).unwrap();
    std::fs::remove_file(docs.join("~WRL0002.tmp")).unwrap();
    std::fs::remove_file(docs.join("~$a.docx")).unwrap();
    let told = told_within(&rx, Duration::from_millis(1500));
    assert!(
        told.contains(&WatchEvent::Folder(p(&["docs"]))),
        "{told:?}"
    );
    assert!(!told.contains(&WatchEvent::Overflow), "{told:?}");
}

/// An item that becomes a placeholder where it stands, and is itself again,
/// is told by its folder both times.
#[test]
fn a_placeholder_made_and_ended_is_told() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("docs")).unwrap();
    let file = d.path().join("docs").join("a.txt");
    std::fs::write(&file, b"a").unwrap();
    let (_w, rx) = start(d.path());
    for on in [true, false] {
        super::fs_tests::set_tag(&file, on);
        let told = told_within(&rx, Duration::from_millis(1500));
        assert!(
            told.contains(&WatchEvent::Folder(p(&["docs"]))),
            "{on}: {told:?}"
        );
    }
}
