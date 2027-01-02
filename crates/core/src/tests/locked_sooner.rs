//! An item Hearth refused for a lock is tried again every two minutes
//! (`Config::lock_retry_s`), and at the lock's end where Hearth named it.
//! Nothing tells a device that a lock was released, and Hearth names no lock
//! when it refuses a new file in a locked folder: on the slow timer alone
//! such a file waited for an hour.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

const SECOND: i64 = 1_000_000_000;

/// `synced`, with the time a client waits for a lock (`World::config` has a
/// longer one).
fn as_a_client(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, e) = synced(seed, VolumeRules::LINUX, files);
    let mut cfg = e.config().clone();
    cfg.lock_retry_s =
        crate::config::Config::recommended("Laptop", cfg.volume.clone()).lock_retry_s;
    assert_eq!(cfg.lock_retry_s, 120);
    w.remote.lock_period_ns = 120 * SECOND;
    let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
    in_place(&mut w, &mut e);
    (w, e)
}

/// How many items are listed for a lock.
fn locked(e: &Engine<MemStore>) -> usize {
    let o = e.observe().expect("ok");
    let of = |k| o.problems.iter().filter(|p| p.kind == k).count();
    of(ProblemKind::Locked)
}

/// Runs until nothing is left to do now, with the clock where it is, and
/// answers the requests made.
fn in_place(w: &mut World, e: &mut Engine<MemStore>) -> Vec<String> {
    let from = w.remote.log.len();
    for _ in 0..BOUND {
        if let StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
            e.wait_remote(&mut w.env(), 0).expect("ok");
            if let StepOutcome::Idle { .. } = e.step(&mut w.env()).expect("ok") {
                return w.remote.busy_requests_since(from);
            }
        }
    }
    panic!("not idle within the bound");
}

/// The requests made after `s` more seconds.
fn after(w: &mut World, e: &mut Engine<MemStore>, s: i64) -> Vec<String> {
    w.clock.advance(s * SECOND);
    in_place(w, e)
}

/// How many of `asked` send a new file.
fn creates(asked: &[String]) -> usize {
    asked.iter().filter(|r| *r == "create_file").count()
}

/// Hearth refuses every new file from now on, and names no lock.
fn refuse_new_files(w: &mut World) {
    for _ in 0..1_000 {
        w.remote.faults.push_back(Fault::RefuseWith(
            "create_file".into(),
            423,
            "locked".into(),
            Box::default(),
        ));
    }
}

fn started_again(e: Engine<MemStore>) -> Engine<MemStore> {
    let cfg = e.config().clone();
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

/// An edit of a file locked for ten minutes more: tried every two minutes,
/// never between, and sent at the first try after the lock was released.
#[test]
fn an_edit_goes_up_soon_after_the_lock_is_released() {
    let (mut w, mut e) = as_a_client(7_301, &[(&["a.txt"], b"a")]);
    let until_us = w.clock.now_ns() / 1_000 + 600_000_000;
    w.remote.lock_until(&["a.txt"], until_us);
    w.fs.write(&["a.txt"], b"edited");
    e.notify(Event::FolderChanged(LocalPath::root()));
    in_place(&mut w, &mut e);
    assert_eq!(locked(&e), 1);
    assert_empty(&after(&mut w, &mut e, 119));
    assert_eq!(after(&mut w, &mut e, 1), ["replace_content"]);
    assert_empty(&after(&mut w, &mut e, 119));
    w.remote.unlock(&["a.txt"]);
    after(&mut w, &mut e, 1);
    assert_eq!(locked(&e), 0);
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"edited"[..])
    );
    assert_empty(&w.remote.repeated);
}

/// A lock said to last half an hour more: tried after two minutes, not at
/// its end.
#[test]
fn a_lock_with_a_far_end_is_tried_after_two_minutes() {
    let (mut w, mut e) = as_a_client(7_307, &[(&["a.txt"], b"a")]);
    let until_us = w.clock.now_ns() / 1_000 + 1_800_000_000;
    w.remote.lock_until(&["a.txt"], until_us);
    w.fs.write(&["a.txt"], b"edited");
    e.notify(Event::FolderChanged(LocalPath::root()));
    in_place(&mut w, &mut e);
    assert_eq!(locked(&e), 1);
    w.remote.unlock(&["a.txt"]);
    assert_empty(&after(&mut w, &mut e, 119));
    let asked = after(&mut w, &mut e, 1);
    assert_eq!(asked.first().map(String::as_str), Some("replace_content"));
    assert_eq!(locked(&e), 0);
}

/// A rename and a removal, of a file and of a folder, refused with no word
/// of the lock (one below the folder): each is tried after two minutes, not
/// between, and goes through then.
#[test]
fn renames_and_removals_are_tried_every_two_minutes() {
    for (call, folder) in [
        ("move", false),
        ("move", true),
        ("delete_file", false),
        ("delete_folder", true),
    ] {
        let (mut w, mut e) = as_a_client(7_308, &[(&["d", "a.txt"], b"a"), (&["b.txt"], b"b")]);
        for _ in 0..2 {
            w.remote.faults.push_back(Fault::RefuseWith(
                call.into(),
                423,
                "locked".into(),
                Box::default(),
            ));
        }
        let path: &[&str] = if folder { &["d"] } else { &["b.txt"] };
        if call == "move" {
            w.fs.rename(path, &["new"]);
        } else {
            w.fs.remove(path);
        }
        e.notify(Event::FolderChanged(LocalPath::root()));
        in_place(&mut w, &mut e);
        // A removal is believed once the item stayed away for a while.
        for _ in 0..30 {
            if locked(&e) == 0 {
                after(&mut w, &mut e, 10);
            }
        }
        assert_eq!(locked(&e), 1, "{call} {folder}");
        let calls = |asked: &[String]| asked.iter().filter(|r| *r == call).count();
        assert_eq!(calls(&after(&mut w, &mut e, 119)), 0, "{call} {folder}");
        assert_eq!(calls(&after(&mut w, &mut e, 1)), 1, "{call} {folder}");
        assert_eq!(locked(&e), 1, "{call} {folder}");
        assert_eq!(calls(&after(&mut w, &mut e, 119)), 0, "{call} {folder}");
        assert_eq!(calls(&after(&mut w, &mut e, 1)), 1, "{call} {folder}");
        assert_eq!(locked(&e), 0, "{call} {folder}");
        assert_converged(&w, &e);
        assert_empty(&w.remote.repeated);
    }
}

/// A locked file sends its content once at most: a large one is refused at
/// the start of its upload each time, every ten minutes as it is read whole
/// for that where it goes by blocks, and one that first went with its
/// content asks with such a start from then on.
#[test]
fn the_tries_of_a_locked_file_send_no_content() {
    for (size, wait) in [(1_000_000, 120), (9 << 20, 600)] {
        let (mut w, mut e) = as_a_client(7_309, &[(&["a.bin"], b"a")]);
        w.remote.lock(&["a.bin"]);
        let edited = vec![7; size];
        w.fs.write(&["a.bin"], &edited);
        e.notify(Event::FolderChanged(LocalPath::root()));
        in_place(&mut w, &mut e);
        assert_eq!(locked(&e), 1);
        for _ in 0..3 {
            assert_empty(&after(&mut w, &mut e, wait - 1));
            assert_eq!(after(&mut w, &mut e, 1), ["upload_start"], "{size}");
        }
        w.remote.unlock(&["a.bin"]);
        after(&mut w, &mut e, wait);
        assert_eq!(locked(&e), 0, "{size}");
        assert_eq!(w.remote.read_path(&["a.bin"]), Some(edited), "{size}");
        assert_empty(&w.remote.repeated);
    }
}

/// A lock with half a minute left: tried at its end, over a restart too.
#[test]
fn a_lock_that_ends_sooner_is_tried_at_its_end() {
    for restart in [false, true] {
        let (mut w, mut e) = as_a_client(7_302, &[(&["a.txt"], b"a")]);
        let until_us = w.clock.now_ns() / 1_000 + 30_000_000;
        w.remote.lock_until(&["a.txt"], until_us);
        w.fs.write(&["a.txt"], b"edited");
        e.notify(Event::FolderChanged(LocalPath::root()));
        in_place(&mut w, &mut e);
        assert_eq!(locked(&e), 1);
        if restart {
            e = started_again(e);
            in_place(&mut w, &mut e);
        }
        w.clock.set(until_us * 1_000 - SECOND);
        assert_empty(&in_place(&mut w, &mut e));
        w.remote.unlock(&["a.txt"]);
        after(&mut w, &mut e, 1);
        assert_eq!(locked(&e), 0, "restart {restart}");
        assert_empty(&w.remote.repeated);
    }
}

/// A new file in a locked folder, refused with no word of the lock: tried
/// every two minutes. A start neither tries it at once nor puts it off.
#[test]
fn a_new_file_refused_with_no_word_of_the_lock_is_tried_every_two_minutes() {
    let (mut w, mut e) = as_a_client(7_303, &[(&["d", "a.txt"], b"a")]);
    refuse_new_files(&mut w);
    w.fs.write(&["d", "n.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    in_place(&mut w, &mut e);
    assert_eq!(locked(&e), 1);
    assert_eq!(creates(&after(&mut w, &mut e, 120)), 1);
    w.clock.advance(60 * SECOND);
    e = started_again(e);
    assert_eq!(creates(&in_place(&mut w, &mut e)), 0);
    assert_eq!(creates(&after(&mut w, &mut e, 59)), 0);
    w.remote.faults.clear();
    assert_eq!(creates(&after(&mut w, &mut e, 1)), 1);
    assert_eq!(locked(&e), 0);
    assert_empty(&w.remote.repeated);
}

/// A hundred new files in a locked folder: twenty are tried in two minutes,
/// each of the hundred in its turn, over a start too; once one goes through,
/// all of them go, without waiting for another turn.
#[test]
fn many_files_behind_one_lock_take_turns_and_all_go_once_one_does() {
    let (mut w, mut e) = as_a_client(7_304, &[(&["d", "a.txt"], b"a")]);
    refuse_new_files(&mut w);
    for i in 0..100 {
        w.fs.write(&["d", &format!("n{i}.txt")], format!("new {i}").as_bytes());
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    in_place(&mut w, &mut e);
    assert_eq!(locked(&e), 100);
    for turn in 0..5 {
        if turn == 3 {
            e = started_again(e);
        }
        assert_eq!(creates(&after(&mut w, &mut e, 120)), 20, "turn {turn}");
        assert_eq!(creates(&after(&mut w, &mut e, 0)), 0, "turn {turn}");
    }
    let o = e.observe().expect("ok");
    assert!(
        o.problems.iter().all(|p| p.count == 2),
        "each was tried once more"
    );
    w.remote.faults.clear();
    after(&mut w, &mut e, 120);
    // Those tried in the last turns are not due yet.
    after(&mut w, &mut e, 120);
    assert_eq!(locked(&e), 0);
    assert_converged(&w, &e);
    assert_empty(&w.remote.repeated);
}

/// Fifty edited files, all locked; then one of those not tried in the first
/// turn is released, the others stay locked. It goes up within the turns the
/// fifty take, though the client is started again before every turn.
#[test]
fn a_released_file_behind_many_locked_ones_has_its_turn_over_restarts() {
    let (mut w, mut e) = as_a_client(7_306, &[]);
    for i in 0..50 {
        w.remote.client_write(&[&format!("f{i}.txt")], b"old");
    }
    e.notify(Event::RemoteHint);
    in_place(&mut w, &mut e);
    for n in (0..50).map(|i| format!("f{i}.txt")) {
        w.remote.lock(&[&n]);
        w.fs.write(&[&n], format!("edited {n}").as_bytes());
    }
    e.notify(Event::FolderChanged(LocalPath::root()));
    in_place(&mut w, &mut e);
    assert_eq!(locked(&e), 50);
    after(&mut w, &mut e, 120);
    let o = e.observe().expect("ok");
    let waiting: Vec<_> = o.problems.iter().filter(|p| p.count == 1).collect();
    assert_eq!(waiting.len(), 30, "twenty had their turn");
    // The last of them in any order of the engine's own.
    let free = waiting.iter().max_by_key(|p| p.node).expect("one");
    w.remote.unlock(&[free.path.trim_start_matches('/')]);
    for _ in 0..2 {
        e = started_again(e);
        in_place(&mut w, &mut e);
        after(&mut w, &mut e, 120);
    }
    assert_eq!(locked(&e), 49);
    let o = e.observe().expect("ok");
    assert!(o.problems.iter().all(|p| p.count >= 2), "each had a turn");
    assert_empty(&w.remote.repeated);
}

/// The clock is set back a day, and the client started again: the listings
/// are later than now. Each of fifty has its turn in the time promised.
#[test]
fn listings_of_a_clock_set_back_have_their_turns() {
    let (mut w, mut e) = as_a_client(7_310, &[(&["d", "a.txt"], b"a")]);
    refuse_new_files(&mut w);
    for i in 0..50 {
        w.fs.write(&["d", &format!("n{i}.txt")], format!("new {i}").as_bytes());
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    in_place(&mut w, &mut e);
    assert_eq!(locked(&e), 50);
    w.clock.set(w.clock.now_ns() - 86_400 * SECOND);
    e = started_again(e);
    in_place(&mut w, &mut e);
    for _ in 0..3 {
        after(&mut w, &mut e, 120);
    }
    let o = e.observe().expect("ok");
    assert!(o.problems.iter().all(|p| p.count >= 2), "each had a turn");
}

/// A full quota keeps the slow timer's hour.
#[test]
fn a_full_quota_keeps_its_hour() {
    let (mut w, mut e) = as_a_client(7_305, &[(&["a.txt"], b"a")]);
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::RefuseWith(
            "create_file".into(),
            507,
            "quota".into(),
            Box::default(),
        ));
    }
    w.fs.write(&["n.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::root()));
    in_place(&mut w, &mut e);
    assert_eq!(creates(&after(&mut w, &mut e, 3_500)), 0);
    assert_eq!(creates(&after(&mut w, &mut e, 101)), 1);
}
