//! E116 (the soak of 2026-12-23): the person changes something in a folder,
//! the line is cut after the change reached Hearth and before its answer
//! came, and the person removes the folder with everything in it. The feed
//! brings the change back before the operation is tried again. It was read
//! as somebody else's, which keeps a folder: the folder was made again on
//! the device, the operation then settled the change as the device's own
//! and removed it, and the folder stayed on every device, empty.

use super::*;
use crate::engine::Event;
use crate::ids::Kind;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;

fn news(e: &mut Engine<MemStore>) {
    let places: [&[&str]; 3] = [&[], &["d"], &["d", "in"]];
    for path in places {
        e.notify(Event::FolderChanged(LocalPath::from_strs(path)));
    }
}

/// `d/in/f.txt` and `k.txt` synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    synced(
        seed,
        VolumeRules::LINUX,
        &[(&["d", "in", "f.txt"], b"f"), (&["k.txt"], b"k")],
    )
}

/// Steps until `request` has been sent once more, its effect made on
/// Hearth and its answer lost, then `more` steps.
fn lose_the_answer(w: &mut World, e: &mut Engine<MemStore>, request: &str, more: usize) {
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo(request.into()));
    let from = w.remote.log.len();
    news(e);
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == request) {
        steps += 1;
        assert!(steps < BOUND, "{request} was never sent");
        let _ = step_or_wake(w, e);
    }
    for _ in 0..more {
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
}

/// The feed and the watcher tell their news and all settles.
fn rest(w: &mut World, e: &mut Engine<MemStore>) {
    news(e);
    e.notify(Event::RemoteHint);
    settle(w, e);
    assert_converged(w, e);
}

fn gone(w: &World) -> bool {
    !w.fs.exists(&["d"]) && w.remote.id_at(&["d"]).is_none()
}

/// `change` is made in `d/in`, the answer to its `request` is lost, the
/// engine goes on for `more` steps, and the person removes `d`. Whether
/// the folder is gone from both sides once all has settled.
fn removed(seed: u64, request: &str, more: usize, change: impl Fn(&mut World)) -> bool {
    let (mut w, mut e) = world(seed);
    change(&mut w);
    lose_the_answer(&mut w, &mut e, request, more);
    w.fs.remove(&["d"]);
    rest(&mut w, &mut e);
    assert!(w.fs.exists(&["k.txt"]), "nothing else goes");
    gone(&w)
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

/// Whether a folder the person removed waits in the store.
fn a_removed_folder_waits(e: &Engine<MemStore>) -> bool {
    let store = e.store();
    store
        .waiting(usize::MAX)
        .expect("ok")
        .into_iter()
        .filter_map(|n| store.node(n).expect("ok"))
        .any(|r| r.local.is_none() && r.remote.is_some_and(|x| x.kind == Kind::Folder))
}

/// The device stops while the folder waits, and a new engine goes on.
#[test]
fn e116_a_stop_while_the_folder_waits_changes_nothing() {
    let (mut w, mut e) = world(11_603);
    w.fs.write(&["d", "in", "f.txt"], b"edited");
    lose_the_answer(&mut w, &mut e, "replace_content", 0);
    w.fs.remove(&["d"]);
    news(&mut e);
    e.notify(Event::RemoteHint);
    let mut steps = 0;
    while !a_removed_folder_waits(&e) {
        steps += 1;
        assert!(steps < 500, "the folder never waited");
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(!w.fs.exists(&["d"]), "made again already");
    let store = e.into_store();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    rest(&mut w, &mut e);
    assert!(gone(&w), "came back after the stop");
}

/// What somebody else put there still keeps the folder: the wait is for
/// the device's own operation only, and ends with it.
#[test]
fn e116_somebody_elses_file_still_keeps_the_folder() {
    for more in 0..12 {
        let (mut w, mut e) = world(11_604);
        w.fs.write(&["d", "in", "f.txt"], b"edited");
        lose_the_answer(&mut w, &mut e, "replace_content", more);
        w.fs.remove(&["d"]);
        w.remote.client_write(&["d", "in", "theirs.txt"], b"theirs");
        rest(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["d", "in", "theirs.txt"]).as_deref(),
            Some(&b"theirs"[..])
        );
        assert!(!w.fs.exists(&["d", "in", "f.txt"]), "the person removed it");
    }
}

/// Somebody else saves the very file whose answer is out, at any moment
/// from the removal to the end: their content stays, on both sides, and
/// the folder with it.
#[test]
fn e116_somebody_elses_save_of_the_same_file_stays() {
    for later in 0..60 {
        let (mut w, mut e) = world(11_605);
        w.fs.write(&["d", "in", "f.txt"], b"edited");
        lose_the_answer(&mut w, &mut e, "replace_content", 0);
        w.fs.remove(&["d"]);
        news(&mut e);
        e.notify(Event::RemoteHint);
        for _ in 0..later {
            let _ = step_or_wake(&mut w, &mut e);
        }
        w.remote.client_write(&["d", "in", "f.txt"], b"theirs");
        rest(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["d", "in", "f.txt"]).as_deref(),
            Some(&b"theirs"[..]),
            "saved {later} steps after the removal"
        );
        assert_nothing_lost(&w, &[b"theirs", b"edited", b"f"]);
    }
}

/// The person puts a file in the removed folder's place: it takes the
/// name, and is no conflict copy.
#[test]
fn e116_a_file_in_the_removed_folders_place_keeps_its_name() {
    for more in 0..12 {
        let (mut w, mut e) = world(11_606);
        w.fs.write(&["d", "in", "f.txt"], b"edited");
        lose_the_answer(&mut w, &mut e, "replace_content", more);
        w.fs.remove(&["d"]);
        w.fs.write(&["d"], b"a file now");
        rest(&mut w, &mut e);
        let names: Vec<String> = w.fs.user_files().into_keys().collect();
        assert_eq!(names, ["d", "k.txt"], "{more} steps after the lost answer");
    }
}

/// The write was refused for a lock and listed; its slow retry reaches
/// Hearth, and that answer is lost.
#[test]
fn e116_a_folder_removed_after_a_lost_retry_stays_removed() {
    for more in 0..12 {
        let (mut w, mut e) = world(11_607);
        w.fs.write(&["d", "in", "f.txt"], b"edited");
        w.remote.faults.push_back(Fault::RefuseRequest(
            "replace_content".into(),
            423,
            "locked".into(),
        ));
        news(&mut e);
        settle(&mut w, &mut e);
        let listed = e.observe().expect("ok").problems.len();
        assert_eq!(listed, 1, "listed for the lock");
        let period = i64::try_from(e.config().problem_retry_s).expect("small");
        w.clock.advance(period * 1_000_000_000 + 1);
        lose_the_answer(&mut w, &mut e, "replace_content", more);
        w.fs.remove(&["d"]);
        rest(&mut w, &mut e);
        assert!(gone(&w), "came back, {more} steps after the lost answer");
    }
}

/// A large new file's finish is answered 202, the person removes the file,
/// and the session's abort meets the join: the file is made, and the
/// abort's answer is lost; the next ones are refused for a while. The feed
/// brings the file before the operation is settled.
fn a_new_file_removed_while_its_upload_joins(seed: u64, folder_too: bool) -> World {
    use super::rulings_r20_r41::{sessions, step_to_finish};
    let (mut w, mut e) = sessions(seed);
    w.remote.client_write(&["d", "in", "f.txt"], b"f");
    settle(&mut w, &mut e);
    w.fs.write(&["d", "in", "big.bin"], b"a new file sent in chunks");
    e.notify(Event::WatcherOverflow);
    w.remote.slow_finishes = 1000;
    step_to_finish(&mut w, &mut e);
    w.fs.remove(&["d", "in", "big.bin"]);
    w.remote.slow_finishes = 0;
    w.remote.join_lands_on_abort = true;
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("upload_abort".into()));
    for _ in 0..12 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "upload_abort".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !w.remote.log.iter().any(|r| r == "upload_abort") {
        steps += 1;
        assert!(steps < BOUND, "no abort was sent");
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(
        w.remote.id_at(&["d", "in", "big.bin"]).is_some(),
        "the finish made the file"
    );
    if folder_too {
        w.fs.remove(&["d"]);
    }
    e.notify(Event::WatcherOverflow);
    rest(&mut w, &mut e);
    w
}

#[test]
fn e116_a_new_file_removed_while_its_upload_joins_stays_removed() {
    let w = a_new_file_removed_while_its_upload_joins(11_608, false);
    let asked = w.remote.log.iter().filter(|r| *r == "read").count();
    assert_eq!(asked, 1, "the removed file was fetched: {:?}", w.remote.log);
    assert!(!w.fs.exists(&["d", "in", "big.bin"]), "came back");
    assert!(w.fs.exists(&["d", "in", "f.txt"]));
}

#[test]
fn e116_a_folder_removed_while_its_new_files_upload_joins_stays_removed() {
    let w = a_new_file_removed_while_its_upload_joins(11_609, true);
    assert!(gone(&w), "came back: {:?}", w.remote.log);
}
