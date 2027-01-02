//! A file on Hearth with the place, the content and the time of one this
//! device sent without an answer, and which is not that one: copied there by
//! the person, put there by another device, or restored from the trash. It
//! is never removed from Hearth (the review of `kill-echo`, 2027-01-02).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::testkit::Fault;

const F: &[u8] = b"first";
const KEPT: [(&str, &[u8]); 2] = [("d/keep", b"keep"), ("e/keep", b"keep")];

fn steps(w: &mut World, e: &mut Engine<MemStore>, n: usize) {
    for _ in 0..n {
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// All is read, and the device rests for a few minutes at most: whatever it
/// waits for after a lost answer is over, and no hour has passed.
fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let end = w.clock.now_ns() + 180_000_000_000;
    let mut idle = 0;
    for _ in 0..5_000 {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => idle = 0,
            StepOutcome::Paused(p) => panic!("paused: {p:?}"),
            StepOutcome::Idle { wake_at } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                match wake_at.filter(|t| *t < end) {
                    Some(t) => w.clock.set(t.max(w.clock.now_ns())),
                    None => idle += 1,
                }
                if idle > 2 {
                    return;
                }
            }
        }
    }
    panic!("did not rest");
}

/// `d/f` is written and sent, and the answer is lost by `fault`. The file's
/// time too, in microseconds.
fn sent(seed: u64, fault: Fault, trash: bool) -> (World, Engine<MemStore>, i64) {
    use crate::fs::Fs;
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
    w.fs.write(&["d", "f"], F);
    let at = LocalPath::from_strs(&["d", "f"]);
    let time = w.fs.stat(&at).expect("ok").expect("there").mtime_ns;
    w.remote.faults.push_back(fault);
    e.notify(Event::WatcherOverflow);
    for _ in 0..200 {
        if w.remote.faults.is_empty() {
            break;
        }
        steps(&mut w, &mut e, 1);
    }
    assert!(w.remote.faults.is_empty(), "the file was not sent");
    (w, e, time.div_euclid(1000))
}

fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid")
}

/// Somebody else's file at `d/f`, with this content and time.
fn put_there(w: &mut World, time: i64) {
    w.remote.client_write(&["d", "f"], F);
    w.remote.client_write_at(&["d", "f"], F, time);
}

fn both_hold(w: &World, more: &[(&str, &[u8])], when: &str) {
    let all: BTreeMap<String, Vec<u8>> = KEPT
        .iter()
        .chain(more)
        .map(|(n, b)| ((*n).to_owned(), b.to_vec()))
        .collect();
    assert_eq!(w.fs.user_files(), all, "{when}: the disk");
    assert_eq!(w.remote.files(), all, "{when}: Hearth");
}

/// Copied back on the web after the file moved here: Hearth's copy keeps the
/// time. Whether the second request made it before the move or not.
#[test]
fn a_copy_made_on_hearth_stays() {
    for trash in [true, false] {
        for answered in [true, false] {
            let (mut w, mut e, time) = sent(1601, Fault::LostBefore, trash);
            if answered {
                look(&mut w, &mut e);
            }
            w.fs.rename(&["d", "f"], &["e", "g"]);
            look(&mut w, &mut e);
            both_hold(&w, &[("e/g", F)], "moved");
            put_there(&mut w, time);
            look(&mut w, &mut e);
            let when = format!("trash {trash}, answered {answered}");
            both_hold(&w, &[("d/f", F), ("e/g", F)], &when);
        }
    }
}

/// The request was lost and the file removed here; once that is settled,
/// another device puts the same file there with its old time.
#[test]
fn another_devices_file_stays_after_the_wait() {
    for trash in [true, false] {
        for start in [true, false] {
            let (mut w, mut e, time) = sent(1602, Fault::LostBefore, trash);
            w.fs.remove(&["d", "f"]);
            if start {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            put_there(&mut w, time);
            look(&mut w, &mut e);
            both_hold(&w, &[("d/f", F)], &format!("trash {trash}, start {start}"));
        }
    }
}

/// The same while the upload still waits to be settled.
fn within_the_wait(trash: bool, later_us: i64) {
    let (mut w, mut e, time) = sent(1603, Fault::LostBefore, trash);
    w.fs.remove(&["d", "f"]);
    put_there(&mut w, time + later_us);
    look(&mut w, &mut e);
    both_hold(&w, &[("d/f", F)], &format!("trash {trash}"));
}

/// Another time: not this device's file.
#[test]
fn a_file_of_another_time_stays_within_the_wait() {
    within_the_wait(true, 7);
}

/// Where Hearth has no trash none is removed, whatever its time.
#[test]
fn a_file_of_another_time_stays_within_the_wait_without_a_trash() {
    within_the_wait(false, 7);
}

/// As above, with the very time.
#[test]
fn a_file_of_the_same_time_stays_within_the_wait_without_a_trash() {
    within_the_wait(false, 0);
}

/// It landed, went and was brought back from Hearth's trash after the device
/// had settled: whoever brought it back wants it.
#[test]
fn a_file_restored_after_the_wait_stays() {
    let (mut w, mut e, _) = sent(1604, Fault::DoneLater, true);
    w.fs.remove(&["d", "f"]);
    look(&mut w, &mut e);
    assert_eq!(w.remote.late_writes_done(), 1);
    let id = w.remote.id_at(&["d", "f"]).expect("there");
    w.remote.client_delete(&["d", "f"]);
    w.remote.client_restore(&id);
    look(&mut w, &mut e);
    both_hold(&w, &[("d/f", F)], "restored");
}
