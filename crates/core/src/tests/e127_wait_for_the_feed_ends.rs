//! E127 (the review of E117's fix): a write whose answer was lost waits for
//! the feed before it is given up, and that wait must end. It began afresh
//! at every try of an upload, so an edit of a file somebody else had
//! removed was never sent, and a file saved again unheard was not either.
//! And two neighbours: a move into a share, and a move Hearth refuses.

use super::*;
use crate::engine::Event;
use crate::env::Clock as _;
use crate::names::LocalPath;
use crate::testkit::Fault;

const MINUTE: i64 = 60_000_000_000;

fn news(e: &mut Engine<MemStore>) {
    for path in [&[][..], &["Team"]] {
        e.notify(Event::FolderChanged(LocalPath::from_strs(path)));
    }
}

/// Home with `k.txt` and a share `Team`, synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["k.txt"], b"k");
    settle(&mut w, &mut e);
    (w, e)
}

/// Steps until `request` was sent once, with that fault.
fn sent_with(w: &mut World, e: &mut Engine<MemStore>, request: &str, fault: Fault) {
    w.remote.faults.push_back(fault);
    let from = w.remote.log.len();
    news(e);
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == request) {
        steps += 1;
        assert!(steps < BOUND, "{request} was never sent");
        let _ = step_or_wake(w, e);
    }
}

/// Whether `done` holds within half an hour, well before a full rescan.
fn soon(w: &mut World, e: &mut Engine<MemStore>, done: impl Fn(&World) -> bool) -> bool {
    let end = w.clock.now_ns() + 30 * MINUTE;
    for _ in 0..5_000 {
        if done(w) {
            return true;
        }
        if w.clock.now_ns() > end {
            return false;
        }
        let _ = step_or_wake(w, e);
        e.wait_remote(&mut w.env(), 0).expect("wait");
    }
    false
}

fn on_hearth(w: &World, name: &str) -> Option<Vec<u8>> {
    w.remote.files().get(name).cloned()
}

/// Somebody else removes the file while the edit's answer is out: the edit
/// goes up again (3.5, row B).
#[test]
fn e127_an_edit_of_a_file_removed_elsewhere_is_sent() {
    for more in 0..8 {
        let (mut w, mut e) = world(12_700);
        w.fs.write(&["k.txt"], b"edited");
        sent_with(
            &mut w,
            &mut e,
            "replace_content",
            Fault::LoseAnswerTo("replace_content".into()),
        );
        for _ in 0..more {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.remote.client_delete(&["k.txt"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
    }
}

/// The same after a stop, with the edit's request never arrived.
#[test]
fn e127_an_unsent_edit_of_a_file_removed_elsewhere_is_sent_after_a_stop() {
    let (mut w, mut e) = world(12_701);
    w.fs.write(&["k.txt"], b"edited");
    sent_with(&mut w, &mut e, "replace_content", Fault::LostBefore);
    w.remote.client_delete(&["k.txt"]);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    assert!(
        soon(&mut w, &mut e, |w| on_hearth(w, "k.txt").as_deref() == Some(&b"edited"[..])),
        "the edit was not sent"
    );
}

/// The file is saved again, and the watcher says nothing of it.
#[test]
fn e127_a_file_saved_again_unheard_is_sent() {
    let (mut w, mut e) = world(12_702);
    w.fs.write(&["k.txt"], b"edited");
    sent_with(&mut w, &mut e, "replace_content", Fault::LostBefore);
    w.fs.write(&["k.txt"], b"saved again");
    assert!(
        soon(&mut w, &mut e, |w| {
            on_hearth(w, "k.txt").as_deref() == Some(&b"saved again"[..])
        }),
        "the second save was not sent"
    );
}

/// A file moved into a share, the answer lost, then removed: two feeds
/// tell of the move, and it stays removed.
#[test]
fn e127_a_file_moved_into_a_share_and_removed_stays_removed() {
    for more in 0..12 {
        let (mut w, mut e) = world(12_703);
        w.fs.rename(&["k.txt"], &["Team", "k.txt"]);
        sent_with(
            &mut w,
            &mut e,
            "move",
            Fault::LoseAnswerTo("move".into()),
        );
        for _ in 0..more {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.remove(&["Team", "k.txt"]);
        news(&mut e);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert!(!w.fs.exists(&["Team", "k.txt"]), "came back after {more} steps");
        assert!(!w.fs.exists(&["k.txt"]), "came back after {more} steps");
    }
}
