//! E92 (the simulator's seed 91527): a folder the person deleted, whose
//! delete Hearth refuses for a lock.
//!
//! Hearth refuses a folder's delete while the folder or anything below
//! it is locked (423). The lock holds the folder, not every item in it:
//! what the person deleted with the folder goes from Hearth on its own,
//! the folder stays, listed `locked`, and goes when the lock ends. Before,
//! everything in the folder waited for the folder's one request, which
//! was not coming: a file the person had deleted stayed on Hearth and
//! was listed `stuck`, a fault of the engine's where there was none.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Runs until the engine rests with no timer nearer than a minute: the
/// backoff of a failed step is waited for, the slow retry of a listed
/// item is not. (`settle` waits for every timer nearer than an hour, and
/// two listed items whose slow retries alternate always have one.)
fn rest(w: &mut World, e: &mut Engine<MemStore>) {
    use crate::engine::StepOutcome;
    use crate::env::Clock;
    for _ in 0..BOUND {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => {}
            StepOutcome::Paused(p) => panic!("paused: {p:?}"),
            StepOutcome::Idle { .. } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                match e.step(&mut w.env()).expect("no store failure") {
                    StepOutcome::Worked => {}
                    StepOutcome::Paused(p) => panic!("paused: {p:?}"),
                    StepOutcome::Idle { wake_at } => match wake_at {
                        Some(t) if t - w.clock.now_ns() < 60_000_000_000 => {
                            if t > w.clock.now_ns() {
                                w.clock.set(t);
                            }
                        }
                        _ => return,
                    },
                }
            }
        }
    }
    panic!("no rest: {:#?}", e.observe());
}

/// The lock ends; the listing's own retry and a last look follow.
fn lock_ends(w: &mut World, e: &mut Engine<MemStore>, locked: &[&[&str]]) {
    for path in locked {
        w.remote.unlock(path);
    }
    for _ in 0..3 {
        w.clock.advance(2 * 3_600_000_000_000);
        e.notify(Event::RemoteHint);
        rest(w, e);
    }
}

/// The seed's scene: the person replaces the folder `d1` (holding the
/// synced `f3.txt`) with a file of that name, and the folder's delete is
/// refused for a lock. The file they deleted leaves Hearth (into its
/// trash), the folder alone is listed, and nothing is listed `stuck`.
/// When the lock ends the folder goes and the two sides are equal.
#[test]
fn e92_a_file_below_a_retyped_folder_whose_delete_is_refused_is_not_listed_stuck() {
    let (mut w, mut e) = synced(91_527, VolumeRules::LINUX, &[(&["d1", "f3.txt"], b"c1")]);
    w.remote.lock(&["d1"]);
    w.fs.remove(&["d1", "f3.txt"]);
    w.fs.remove(&["d1"]);
    w.fs.write(&["d1"], b"c19");
    let from = w.remote.log.len();
    e.notify(Event::WatcherOverflow);
    rest(&mut w, &mut e);
    let now = listed(&e);
    assert_eq!(
        now,
        vec![(ProblemKind::Locked, "d1".to_owned())],
        "the device: {:?}\nHearth: {:?}\nasked: {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        &w.remote.log[from..]
    );
    assert!(
        w.remote.read_path(&["d1", "f3.txt"]).is_none(),
        "the deleted file left Hearth: {:?}",
        &w.remote.log[from..]
    );
    assert!(w.remote.id_at(&["d1"]).is_some(), "the locked folder stays");
    assert_nothing_lost(&w, &[b"c1", b"c19"]);
    lock_ends(&mut w, &mut e, &[&["d1"]]);
    assert_empty(&listed(&e));
    assert!(w.remote.read_path(&["d1", "f3.txt"]).is_none());
    assert_nothing_lost(&w, &[b"c1", b"c19"]);
    assert_converged(&w, &e);
}

/// The lock is on one file in the folder, as an editor's is. The folder's
/// delete is refused for it; the other file goes on its own; the locked
/// file's own delete is refused and it is listed, as the folder is. When
/// the lock ends everything the person deleted is gone from Hearth.
#[test]
fn e92_a_lock_on_one_file_holds_that_file_and_the_folder_not_the_rest() {
    let (mut w, mut e) = synced(
        91_528,
        VolumeRules::LINUX,
        &[
            (&["d1", "open.docx"], b"being edited"),
            (&["d1", "other.txt"], b"other"),
            (&["keep.txt"], b"k"),
        ],
    );
    w.remote.lock(&["d1", "open.docx"]);
    w.fs.remove(&["d1", "open.docx"]);
    w.fs.remove(&["d1", "other.txt"]);
    w.fs.remove(&["d1"]);
    let from = w.remote.log.len();
    e.notify(Event::WatcherOverflow);
    rest(&mut w, &mut e);
    let now = listed(&e);
    assert!(
        !now.iter().any(|(k, _)| *k != ProblemKind::Locked),
        "only the lock is listed: {now:?}"
    );
    assert!(
        now.iter().any(|(_, p)| p == "d1/open.docx"),
        "the locked file is listed for its lock: {now:?}"
    );
    assert!(
        w.remote.read_path(&["d1", "other.txt"]).is_none(),
        "the file that is not locked left Hearth: {:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["d1", "open.docx"]).as_deref(),
        Some(&b"being edited"[..]),
        "the locked file stays on Hearth"
    );
    // While the lock lasts each refused request is sent again only by
    // its listing's slow retry: once more each in the next period, never
    // one answering the other's failure.
    let before = w.remote.log.len();
    w.clock.advance(2 * 3_600_000_000_000);
    rest(&mut w, &mut e);
    let again = &w.remote.log[before..];
    assert!(
        again.iter().filter(|r| r.starts_with("delete")).count() <= 2,
        "{again:?}"
    );
    lock_ends(&mut w, &mut e, &[&["d1", "open.docx"]]);
    assert_empty(&listed(&e));
    assert!(w.remote.id_at(&["d1"]).is_none(), "the folder is gone");
    assert_eq!(
        w.remote.files().keys().cloned().collect::<Vec<_>>(),
        vec!["keep.txt".to_owned()]
    );
    assert_converged(&w, &e);
}
