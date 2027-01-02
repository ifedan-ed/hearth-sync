//! A file sent with no answer, which Hearth carries out only after the
//! device has read the feed and found nothing: the kill stage of
//! 2027-01-02, where a file moved and then removed came back at its old
//! place with its folder (E153). Files that only look like such a one:
//! `not_ours`.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::remote::BatchLimits;
use crate::store::Store;
use crate::testkit::Fault;

const SECOND_NS: i64 = 1_000_000_000;
const F: &[u8] = b"first";
const KEPT: [(&str, &[u8]); 2] = [("d/keep", b"keep"), ("e/keep", b"keep")];

/// One step; an engine at rest lets a second pass at most.
fn one_second_at_most(w: &mut World, e: &mut Engine<MemStore>) {
    if let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("no store failure") {
        e.wait_remote(&mut w.env(), 0).expect("ok");
        let now = w.clock.now_ns();
        let soon = now + SECOND_NS;
        w.clock.set(wake_at.map_or(soon, |t| t.min(soon)).max(now));
    }
}

/// The engine runs for so many seconds, and the world's clock with it.
fn pass(w: &mut World, e: &mut Engine<MemStore>, seconds: i64) {
    let end = w.clock.now_ns() + seconds * SECOND_NS;
    for _ in 0..200_000 {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => {}
            StepOutcome::Paused(p) => panic!("paused: {p:?}"),
            StepOutcome::Idle { wake_at } => {
                let now = w.clock.now_ns();
                if now >= end {
                    return;
                }
                e.wait_remote(&mut w.env(), 0).expect("ok");
                let soon = now + SECOND_NS;
                let next = wake_at.map_or(soon, |t| t.min(soon));
                w.clock.set(next.clamp(now, end));
            }
        }
    }
    panic!("did not rest");
}

/// The person did something: the disk is read, and a few seconds pass.
fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    pass(w, e, 8);
}

fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid")
}

/// Runs until the fault has met the write.
fn until_sent(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    for _ in 0..200 {
        if w.remote.faults.is_empty() {
            return;
        }
        step_or_wake(w, e);
    }
    panic!("it was not sent");
}

/// Two folders, synced; the home mount with a trash or without.
fn two_folders(seed: u64, trash: bool) -> (World, Engine<MemStore>) {
    let (mut w, e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["d", "keep"], b"keep"), (&["e", "keep"], b"keep")],
    );
    w.remote.mounts[0].trash = trash;
    w.remote.mounts[0].versions = trash;
    // Read with the mounts at the start.
    let mut e = restarted(e);
    settle(&mut w, &mut e);
    (w, e)
}

/// `d/f` is written and sent, and `fault` is the request's.
fn sent(seed: u64, trash: bool, fault: Fault) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = two_folders(seed, trash);
    w.fs.write(&["d", "f"], F);
    w.remote.faults.push_back(fault);
    until_sent(&mut w, &mut e);
    (w, e)
}

/// As `sent`, Hearth still at work on it; then `act`, with a stop and a
/// start or without, and the feed is read with nothing of it.
fn sent_and_then(seed: u64, trash: bool, start: bool, act: Act) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = sent(seed, trash, Fault::DoneLater);
    act(&mut w);
    if start {
        e = restarted(e);
    }
    look(&mut w, &mut e);
    (w, e)
}

fn files(more: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    KEPT.iter()
        .chain(more)
        .map(|(n, b)| ((*n).to_owned(), b.to_vec()))
        .collect()
}

fn both_hold(w: &World, more: &[(&str, &[u8])], when: &str) {
    assert_eq!(w.fs.user_files(), files(more), "{when}: the disk");
    assert_eq!(w.remote.files(), files(more), "{when}: Hearth");
}

/// What the person does.
type Act = fn(&mut World);

fn remove(w: &mut World) {
    w.fs.remove(&["d", "f"]);
}

fn no_ops(e: &Engine<MemStore>) -> bool {
    e.store().op_count().expect("ok") == 0
}

/// Removed here: what lands within the wait goes on Hearth too, soon after
/// it landed. Brought back by the person afterwards, it stays.
#[test]
fn a_removed_file_goes_and_stays_when_it_is_brought_back() {
    for start in [true, false] {
        let (mut w, mut e) = sent_and_then(1, true, start, remove);
        both_hold(&w, &[], "before it lands");
        assert_eq!(w.remote.late_writes_done(), 1);
        let id = w.remote.id_at(&["d", "f"]).expect("there");
        pass(&mut w, &mut e, 15);
        both_hold(&w, &[], "landed late");
        assert!(no_ops(&e), "it has ended");
        w.remote.client_restore(&id);
        look(&mut w, &mut e);
        both_hold(&w, &[("d/f", F)], "brought back");
    }
}

/// The time sent is the operation's own: the removal was seen, and then the
/// device was stopped and started, before it landed.
#[test]
fn a_start_after_the_removal_was_seen_still_knows_it() {
    let (mut w, mut e) = sent_and_then(2, true, false, remove);
    for _ in 0..3 {
        e = restarted(e);
        look(&mut w, &mut e);
    }
    assert_eq!(w.remote.late_writes_done(), 1);
    pass(&mut w, &mut e, 15);
    both_hold(&w, &[], "landed after three starts");
}

/// Moved: one file, at its new place, edited since or not, with a trash or
/// without.
#[test]
fn a_moved_file_is_one_file() {
    for (start, trash, edited) in [
        (true, true, true),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let (mut w, mut e) =
            sent_and_then(3, trash, start, |w| w.fs.rename(&["d", "f"], &["e", "g"]));
        if edited {
            w.fs.write(&["e", "g"], b"second");
            look(&mut w, &mut e);
        }
        assert_eq!(w.remote.late_writes_done(), 1);
        pass(&mut w, &mut e, 100);
        let now: &[u8] = if edited { b"second" } else { F };
        both_hold(&w, &[("e/g", now)], &format!("trash {trash}"));
    }
}

/// Its folder is removed with it. What lands before Hearth removes the
/// folder has that removal refused, and both go after it; what comes
/// afterwards finds no folder. Landed at every moment.
#[test]
fn its_folder_is_removed_at_any_moment() {
    let mut landed = BTreeSet::new();
    for at in 0..60 {
        let (mut w, mut e) = sent(4, true, Fault::DoneLater);
        w.fs.remove(&["d"]);
        e.notify(Event::WatcherOverflow);
        for _ in 0..at {
            step_or_wake(&mut w, &mut e);
        }
        landed.insert(w.remote.late_writes_done());
        pass(&mut w, &mut e, 120);
        let left = BTreeMap::from([("e/keep".to_owned(), b"keep".to_vec())]);
        assert_eq!(w.fs.user_files(), left, "after {at} steps: the disk");
        assert_eq!(w.remote.files(), left, "after {at} steps: Hearth");
        assert!(!w.remote.folders().contains("d"), "after {at} steps");
    }
    assert_eq!(landed, BTreeSet::from([0, 1]), "before and after");
}

/// The power is cut after any step, and the disk loses what was not flushed
/// but for the first batches: the operation was durable before the request
/// went out, with the time sent, so the start waits for it whatever else is
/// lost. Landed before the cut or after the start.
#[test]
fn a_power_cut_at_any_step_brings_nothing_back() {
    let acts: [(&str, Act); 3] = [
        ("removed", remove),
        ("moved", |w| w.fs.rename(&["d", "f"], &["e", "g"])),
        ("folder removed", |w| w.fs.remove(&["d"])),
    ];
    let (mut all, mut lost, mut wrong) = (0, 0, Vec::new());
    for (what, act) in acts {
        let keep_d = what != "folder removed";
        let mut end = BTreeMap::from([("e/keep".to_owned(), b"keep".to_vec())]);
        if keep_d {
            end.insert("d/keep".into(), b"keep".to_vec());
        }
        if what == "moved" {
            end.insert("e/g".into(), F.to_vec());
        }
        for steps in 0..60 {
            for keep in 0..3 {
                for before in [false, true] {
                    let (mut w, mut e) = sent(16, true, Fault::DoneLater);
                    act(&mut w);
                    e.notify(Event::WatcherOverflow);
                    e.notify(Event::RemoteHint);
                    for _ in 0..steps {
                        one_second_at_most(&mut w, &mut e);
                    }
                    if before {
                        w.remote.late_writes_done();
                        one_second_at_most(&mut w, &mut e);
                        one_second_at_most(&mut w, &mut e);
                    }
                    let mut store = e.into_store();
                    lost += usize::from(store.lose_unsynced(keep) > 0);
                    w.fs.power_cut();
                    let mut e =
                        Engine::new(store, World::config(VolumeRules::LINUX)).expect("valid");
                    look(&mut w, &mut e);
                    w.remote.late_writes_done();
                    pass(&mut w, &mut e, 100);
                    all += 1;
                    if w.fs.user_files() != end || w.remote.files() != end {
                        wrong.push(format!(
                            "{what}, {steps} steps, {keep} batches kept, landed before {before}: \
                             here {:?}, Hearth {:?}",
                            w.fs.user_files().keys().collect::<Vec<_>>(),
                            w.remote.files().keys().collect::<Vec<_>>()
                        ));
                    }
                }
            }
        }
    }
    println!(
        "CUTS {all}, {lost} of them lost a batch, {} wrong",
        wrong.len()
    );
    assert!(lost > 0, "no cut lost anything");
    assert!(
        wrong.is_empty(),
        "{} of {all}:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}

/// Landed while the upload sleeps, 28 seconds after the removal: the feed
/// wakes it, and what landed goes at once, not at the end of the wait.
#[test]
fn what_lands_while_it_sleeps_wakes_it() {
    for (name, left) in [("f", &KEPT[..]), ("keep", &KEPT[1..])] {
        for start in [true, false] {
            let (mut w, mut e) = two_folders(17, true);
            w.fs.write(&["d", name], F);
            w.remote.faults.push_back(Fault::DoneLater);
            until_sent(&mut w, &mut e);
            w.fs.remove(&["d", name]);
            if start {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            pass(&mut w, &mut e, 20);
            let now = w.clock.now_ns();
            let asleep = e.store().ops().expect("ok");
            let due = asleep.first().and_then(|o| o.next_try_ns);
            assert!(
                due.is_some_and(|t| t > now + 20 * SECOND_NS),
                "d/{name}, start {start}: it sleeps"
            );
            assert_eq!(w.remote.late_writes_done(), 1);
            pass(&mut w, &mut e, 5);
            let left: BTreeMap<String, Vec<u8>> = left
                .iter()
                .map(|(n, b)| ((*n).to_owned(), b.to_vec()))
                .collect();
            assert_eq!(w.remote.files(), left, "d/{name}, start {start}: Hearth");
            assert_eq!(w.fs.user_files(), left, "d/{name}, start {start}: the disk");
            assert!(no_ops(&e), "d/{name}, start {start}: it has ended");
        }
    }
}

/// After the wait nothing is known of it any more: it comes down.
#[test]
fn what_lands_after_the_wait_comes_down() {
    let (mut w, mut e) = sent_and_then(5, true, true, remove);
    pass(&mut w, &mut e, 120);
    assert!(no_ops(&e), "the wait has ended");
    assert_eq!(w.remote.late_writes_done(), 1);
    look(&mut w, &mut e);
    both_hold(&w, &[("d/f", F)], "landed after the wait");
}

/// The same file put there by another device within the wait, with the very
/// time: nothing tells it from the one sent. It goes, into Hearth's trash.
#[test]
fn the_same_file_within_the_wait_ends_in_the_trash() {
    use crate::fs::Fs;
    let (mut w, mut e) = two_folders(6, true);
    w.fs.write(&["d", "f"], F);
    let at = LocalPath::from_strs(&["d", "f"]);
    let time = w.fs.stat(&at).expect("ok").expect("there").mtime_ns;
    w.remote.faults.push_back(Fault::LostBefore);
    until_sent(&mut w, &mut e);
    remove(&mut w);
    look(&mut w, &mut e);
    w.remote.client_write(&["d", "f"], b"");
    w.remote
        .client_write_at(&["d", "f"], F, time.div_euclid(1000));
    pass(&mut w, &mut e, 20);
    both_hold(&w, &[], "taken for the one sent");
    assert!(w.remote.keeps(&Hash::of(F)), "it can be brought back");
}

/// Storage that is not Hearth's own may change a file's time: nothing is
/// removed there, whatever it says of a trash.
#[test]
fn on_storage_not_hearths_own_it_comes_down() {
    for kind in ["external", "remote", "team"] {
        let (mut w, mut e) = setup(7, VolumeRules::LINUX);
        w.remote.add_mount("m:1", kind, "other:1", "Box", "ada");
        w.remote.client_write(&["Box", "keep"], b"keep");
        settle(&mut w, &mut e);
        w.fs.write(&["Box", "f"], F);
        w.remote.faults.push_back(Fault::DoneLater);
        until_sent(&mut w, &mut e);
        w.fs.remove(&["Box", "f"]);
        look(&mut w, &mut e);
        assert_eq!(w.remote.late_writes_done(), 1, "{kind}");
        pass(&mut w, &mut e, 20);
        let there = w.remote.files().contains_key("Box/f");
        assert_eq!(there, kind != "team", "{kind}: Hearth");
        assert_eq!(w.fs.user_files(), w.remote.files(), "{kind}");
    }
}

/// New content of a file there was, removed here since: the version that
/// landed goes too where there is a trash, and else comes back.
#[test]
fn new_content_that_landed_late() {
    for trash in [true, false] {
        for start in [true, false] {
            let (mut w, mut e) = two_folders(8, trash);
            w.fs.write(&["d", "keep"], F);
            w.remote.faults.push_back(Fault::DoneLater);
            until_sent(&mut w, &mut e);
            w.fs.remove(&["d", "keep"]);
            if start {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            assert_eq!(w.remote.late_writes_done(), 1);
            pass(&mut w, &mut e, 100);
            let there = w.remote.files().contains_key("d/keep");
            assert_eq!(there, !trash, "trash {trash}, start {start}: Hearth");
            assert_eq!(w.fs.user_files(), w.remote.files(), "trash {trash}");
        }
    }
}

/// A folder is known by its name alone. One that somebody else made there,
/// taken for the one sent and removed after it, goes only while it is empty:
/// what they put into it stays, and the folder with it.
#[test]
fn somebody_elses_folder_keeps_what_is_in_it() {
    for (seed, when) in [(9, "before"), (10, "between"), (11, "nothing")] {
        let (mut w, mut e) = two_folders(seed, true);
        w.fs.mkdir_all(&["d", "new"]);
        w.remote.faults.push_back(Fault::LostBefore);
        until_sent(&mut w, &mut e);
        w.fs.remove(&["d", "new"]);
        w.remote.client_mkdir(&["d", "new"]);
        if when == "before" {
            w.remote.client_write(&["d", "new", "x"], b"theirs");
        }
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        if when == "between" {
            // Just before the folder's removal reaches Hearth.
            w.remote.before = Some(("delete_folder".into(), |r| {
                r.client_write(&["d", "new", "x"], b"theirs");
            }));
        }
        pass(&mut w, &mut e, 120);
        if when == "nothing" {
            assert!(!w.remote.folders().contains("d/new"), "empty: it goes");
            both_hold(&w, &[], when);
        } else {
            both_hold(&w, &[("d/new/x", b"theirs")], when);
        }
    }
}

/// A request that never left the device makes nobody wait, and a file still
/// as it was sent is sent again at once.
#[test]
fn no_wait_without_need() {
    let (mut w, mut e) = sent(12, true, Fault::NotSent);
    remove(&mut w);
    look(&mut w, &mut e);
    pass(&mut w, &mut e, 20);
    assert!(no_ops(&e), "never sent");
    both_hold(&w, &[], "never sent");

    let (mut w, e) = sent(13, true, Fault::LostBefore);
    let mut e = restarted(e);
    look(&mut w, &mut e);
    assert!(no_ops(&e), "sent again");
    both_hold(&w, &[("d/f", F)], "sent again");
}

/// While one waits, Hearth is asked nothing for it: an engine at rest sends
/// its wait alone.
#[test]
fn the_wait_asks_nothing_of_hearth() {
    let (mut w, mut e) = sent_and_then(14, true, true, remove);
    pass(&mut w, &mut e, 10);
    assert!(!no_ops(&e), "it waits");
    let before = w.remote.log.len();
    pass(&mut w, &mut e, 30);
    let asked: BTreeSet<&str> = w.remote.log[before..].iter().map(String::as_str).collect();
    assert!(
        asked.iter().all(|a| *a == "wait"),
        "asked meanwhile: {asked:?}"
    );
}

/// A full journal of uploads cut off by a stop, and all their files removed:
/// what else there is to do goes on beside them, and the journal stays
/// within twice its budget.
#[test]
fn a_thousand_that_wait_hold_nothing_up() {
    let (mut w, mut e) = two_folders(15, true);
    let budget = World::config(VolumeRules::LINUX).max_ops_in_flight;
    w.remote.limits.batch = Some(BatchLimits {
        files_max: 100,
        bytes_max: 1 << 20,
    });
    for i in 0..budget + 200 {
        w.fs.write(&["d", &format!("n{i:04}")], format!("new {i}").as_bytes());
    }
    e.notify(Event::WatcherOverflow);
    for _ in 0..200_000 {
        if e.store().op_count().expect("ok") == budget {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert_eq!(e.store().op_count(), Ok(budget), "a full journal");
    for i in 0..budget + 200 {
        w.fs.remove(&["d", &format!("n{i:04}")]);
    }
    let mut e = restarted(e);
    look(&mut w, &mut e);
    let waiting = e.store().op_count().expect("ok");
    assert!(waiting > budget / 2, "{waiting} wait");
    for i in 0..50 {
        w.fs.write(&["e", &format!("m{i}")], format!("more {i}").as_bytes());
    }
    look(&mut w, &mut e);
    let up = w.remote.files();
    let gone_up = up.keys().filter(|f| f.starts_with("e/m")).count();
    assert_eq!(gone_up, 50, "sent while {waiting} wait");
    assert!(e.store().op_count().expect("ok") <= 2 * budget);
    pass(&mut w, &mut e, 120);
    assert!(no_ops(&e), "the wait has ended");
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_eq!(w.fs.user_files().len(), 52);
}
