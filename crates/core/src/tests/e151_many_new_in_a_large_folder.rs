//! E151, the kill stage of 2027-01-02: a device stopped with many new items
//! to send was busy for minutes after its start with nothing seen to
//! happen. Every planning pass read the whole target folder once for each
//! creation that may have been sent before the stop, and every new file
//! read it again when it was planned and when it was sent. What is counted
//! here is how many node records the engine reads, which is the same on a
//! busy machine: a few for each item, not the items times the folder. Not
//! counted: asked for a name, the store still compares it with every entry
//! of the folder, inside itself and far faster.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::store::Store;
use crate::testkit::Fault;

/// A synced folder `d` of `held` files and a folder `k` of `going` files,
/// and `new` files put into `d`, each with its creation in the journal and
/// none sent. Also how many node records had been read before the new files
/// came.
fn about_to_send(
    seed: u64,
    held: usize,
    going: usize,
    new: usize,
) -> (World, Engine<MemStore>, u64) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    let files: Vec<(Vec<String>, Vec<u8>)> = (0..held)
        .map(|i| ("d", format!("f{i}.txt")))
        .chain((0..going).map(|i| ("k", format!("g{i}.txt"))))
        .map(|(dir, name)| (vec![dir.to_owned(), name.clone()], name.into_bytes()))
        .collect();
    w.remote.client_write_new_files(&files);
    settle(&mut w, &mut e);
    let before = e.store().nodes_read();
    for i in 0..new {
        let name = format!("new{i}.txt");
        w.fs.write(&["d", name.as_str()], name.as_bytes());
    }
    e.notify(Event::WatcherOverflow);
    for _ in 0..BOUND {
        if e.store().op_count().expect("readable") >= new {
            return (w, e, before);
        }
        step_or_wake(&mut w, &mut e);
    }
    panic!("the creations were not planned");
}

/// The device stops and starts again: every creation may have been sent.
fn start_again(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings")
}

/// Runs to rest: the node records read in all, and the most in one step.
fn reads(w: &mut World, e: &mut Engine<MemStore>) -> (u64, u64) {
    let before = e.store().nodes_read();
    let mut most = 0;
    for _ in 0..BOUND {
        let at = e.store().nodes_read();
        let out = e.step(&mut w.env()).expect("no store failure");
        most = most.max(e.store().nodes_read() - at);
        if matches!(out, StepOutcome::Idle { .. }) && e.store().op_count().expect("readable") == 0 {
            break;
        }
        if let StepOutcome::Idle { wake_at } = out {
            e.wait_remote(&mut w.env(), 0).expect("no store failure");
            if let Some(t) = wake_at {
                use crate::env::Clock;
                w.clock.set(t.max(w.clock.now_ns()));
            }
        }
    }
    settle(w, e);
    (e.store().nodes_read() - before, most)
}

/// The kill stage's scene: 168 creations that may have been sent, in a
/// folder of 173, and 200 files gone on both sides meanwhile, each of which
/// the plan only records, in a pass of its own.
#[test]
fn e151_a_start_with_many_creations_and_many_records() {
    let (mut w, e, _) = about_to_send(15_100, 173, 200, 168);
    let mut e = start_again(e);
    for i in 0..200 {
        let name = format!("g{i}.txt");
        w.remote.client_delete(&["k", name.as_str()]);
        w.fs.remove(&["k", name.as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let (all, most) = reads(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 173 + 168);
    assert_converged(&w, &e);
    // 27,000 here, 3,900 in one step; 8.9 million with the folder read for
    // each creation in each pass.
    assert!(all < 60_000, "{all} node records read");
    assert!(most < 10_000, "{most} node records read in one step");
}

/// The same in a larger folder, with nothing else to do. (A thousand in a
/// folder of ten thousand are counted without the engine's steps:
/// `own_echoes`.)
#[test]
fn e151_a_start_with_many_creations_in_a_large_folder() {
    let (mut w, e, _) = about_to_send(15_101, 1500, 0, 500);
    let mut e = start_again(e);
    let (all, most) = reads(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 2000);
    assert_converged(&w, &e);
    // 42,000 here; the folder times the creations is 750,000.
    assert!(all < 100_000, "{all} node records read");
    assert!(most < 20_000, "{most} node records read in one step");
}

/// Many new files in a large folder, with no stop: planned, looked for on
/// Hearth by their names and sent.
#[test]
fn e151_many_new_files_in_a_large_folder() {
    let (mut w, mut e, before) = about_to_send(15_102, 1500, 0, 500);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 2000);
    assert_converged(&w, &e);
    let all = e.store().nodes_read() - before;
    assert!(all < 100_000, "{all} node records read");
}

/// The answer to a creation is lost: what was made is found by the very name
/// sent, with its capitals and accents, and not made again.
#[test]
fn e151_an_own_creation_is_found_by_its_exact_name() {
    let (mut w, mut e) = setup(15_103, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    for request in ["create_file", "make_folder"] {
        let from = w.remote.log.len();
        w.remote
            .faults
            .push_back(Fault::LoseAnswerTo(request.into()));
        if request == "create_file" {
            w.fs.write(&["Caf\u{e9} Plan.txt"], b"text");
        } else {
            w.fs.mkdir_all(&["\u{c9}t\u{e9} Bilder"]);
        }
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let asked = w.remote.log[from..].iter().filter(|r| *r == request);
        assert_eq!(asked.count(), 1, "{:?}", &w.remote.log[from..]);
    }
    assert!(w.remote.files().contains_key("Caf\u{e9} Plan.txt"));
}
