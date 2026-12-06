//! Scenes for the tenth review's findings (docs/reviews/2026-12-05-core-fixes-10.md
//! on the review's branch) beyond the reviewer's own (`rc16_probes`):
//! each fails at e14e907 or on the mutant the review found surviving.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::OpKind;

/// The tenth review's F7: E84's folder half. A new folder's creation
/// reaches Hearth, and a power cut takes the record of the answer (the
/// operation itself was durable before the request went). The folder is
/// still where it was made. At the next start the creation is settled
/// from the feed first and the folder Hearth made is adopted: no second
/// `make_folder` (which Hearth would refuse 409 `exists`).
#[test]
fn rc16_f7_a_folder_whose_answer_was_lost_is_adopted_where_it_stands() {
    let (mut w, mut e) = synced(16_114, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.mkdir_all(&["d", "new"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    for _ in 0..BOUND {
        if w.remote.id_at(&["d", "new"]).is_some() {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(w.remote.id_at(&["d", "new"]).is_some(), "Hearth made it");
    let mut store = e.into_store();
    store.lose_unsynced(0);
    assert!(
        store
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::MkdirRemote),
        "the creation is still in the journal"
    );
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let made = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "make_folder")
        .count();
    assert_eq!(made, 0, "made again: {:?}", &w.remote.log[from..]);
    assert!(w.remote.repeated.is_empty(), "{:?}", w.remote.repeated);
    assert_converged(&w, &e);
}

/// The eleventh review's F4 (m5): a new file's creation reaches Hearth
/// and its answer is lost while the engine runs on (no stop). Its next
/// try comes before the feed has brought the creation's echo (the feed's
/// reads are refused 503 three times): it waits for the feed, finds the
/// file Hearth made and adopts it. Sent again at
/// once, the create would be refused 409 `exists`.
#[test]
fn rc17_m5_a_creation_whose_answer_is_lost_waits_for_the_feed() {
    let (mut w, mut e) = synced(16_115, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("create_file".into()));
    // The feed is not read for a while after: the creation's retry comes
    // first.
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "changes".into(),
            503,
            "unavailable".into(),
        ));
    }
    w.fs.write(&["d", "new.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let sent = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    assert_eq!(sent, 1, "{:?}", &w.remote.log[from..]);
    assert!(w.remote.repeated.is_empty(), "{:?}", w.remote.repeated);
    assert!(w.remote.faults.is_empty(), "the answer was lost");
    assert_converged(&w, &e);
}

/// The eleventh review's N5: a new file's creation is refused 503 once;
/// before the retry the person renames it to `b.txt` and writes a new
/// `a.txt`. Nothing was made, and the file is no longer where its
/// creation was planned: it is planned again from where it is, as a
/// folder is. Two creations in all after the rename, one per file; sent
/// at the name it left, the old operation made a third.
#[test]
fn rc17_n5_a_file_renamed_between_two_tries_is_planned_again() {
    let (mut w, mut e) = synced(16_117, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "create_file".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut tried = false;
    for _ in 0..200 {
        e.step(&mut w.env()).expect("ok");
        tried = e
            .store()
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::UploadNew && o.attempt > 0);
        if tried {
            break;
        }
    }
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["d", "b.txt"]);
    w.fs.write(&["d", "a.txt"], b"second");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    let created = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    assert_eq!(created, 2, "{:?}", &w.remote.log[from..]);
    assert_eq!(
        w.remote.read_path(&["d", "b.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"second"[..])
    );
    assert_converged(&w, &e);
}
