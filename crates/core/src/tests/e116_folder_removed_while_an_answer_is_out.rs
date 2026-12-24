//! E116 (the soak of 2026-12-23): the person changes something in a folder,
//! the line is cut after the change reached Hearth and before its answer
//! came, and the person removes the folder with everything in it. The feed
//! brings the change back before the operation is tried again. It was read
//! as somebody else's, which keeps a folder: the folder was made again on
//! the device, the operation then settled the change as the device's own
//! and removed it, and the folder stayed on every device, empty.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::testkit::Fault;

fn news(e: &mut Engine<MemStore>) {
    let places: [&[&str]; 3] = [&[], &["d"], &["d", "in"]];
    for path in places {
        e.notify(Event::FolderChanged(LocalPath::from_strs(path)));
    }
}

/// `change` is made in `d/in`, the answer to its `request` is lost, the
/// engine goes on for `more` steps, and the person removes `d`. Whether
/// the folder is gone from both sides once all has settled.
fn removed(seed: u64, request: &str, more: usize, change: impl Fn(&mut World)) -> bool {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["d", "in", "f.txt"], b"f"), (&["k.txt"], b"k")],
    );
    change(&mut w);
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo(request.into()));
    let from = w.remote.log.len();
    news(&mut e);
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == request) {
        steps += 1;
        assert!(steps < BOUND, "{request} was never sent");
        let _ = step_or_wake(&mut w, &mut e);
    }
    for _ in 0..more {
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    w.fs.remove(&["d"]);
    news(&mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(w.fs.exists(&["k.txt"]), "nothing else goes");
    !w.fs.exists(&["d"]) && w.remote.id_at(&["d"]).is_none()
}

fn never_comes_back(seed: u64, request: &str, change: impl Fn(&mut World)) {
    let back: Vec<usize> = (0..12)
        .filter(|more| !removed(seed, request, *more, &change))
        .collect();
    assert!(
        back.is_empty(),
        "{request}: the folder came back when removed {back:?} steps after the lost answer"
    );
}

#[test]
fn e116_a_folder_removed_after_a_lost_replace_stays_removed() {
    never_comes_back(11_600, "replace_content", |w| {
        w.fs.write(&["d", "in", "f.txt"], b"edited");
    });
}

#[test]
fn e116_a_folder_removed_after_a_lost_creation_stays_removed() {
    never_comes_back(11_601, "create_file", |w| {
        w.fs.write(&["d", "in", "new.txt"], b"new");
    });
}

#[test]
fn e116_a_folder_removed_after_a_lost_mkdir_stays_removed() {
    never_comes_back(11_602, "make_folder", |w| {
        w.fs.mkdir_all(&["d", "in", "sub"]);
    });
}

/// What somebody else put there still keeps the folder: the wait is for
/// the device's own operation only, and ends with it.
#[test]
fn e116_somebody_elses_file_still_keeps_the_folder() {
    let (mut w, mut e) = synced(
        11_603,
        VolumeRules::LINUX,
        &[(&["d", "in", "f.txt"], b"f"), (&["k.txt"], b"k")],
    );
    w.fs.write(&["d", "in", "f.txt"], b"edited");
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("replace_content".into()));
    let from = w.remote.log.len();
    news(&mut e);
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == "replace_content") {
        steps += 1;
        assert!(steps < BOUND, "the edit was never sent");
        let _ = step_or_wake(&mut w, &mut e);
    }
    w.fs.remove(&["d"]);
    w.remote.client_write(&["d", "in", "theirs.txt"], b"theirs");
    news(&mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["d", "in", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert!(!w.fs.exists(&["d", "in", "f.txt"]), "the person removed it");
}
