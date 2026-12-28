//! E136, the soak of 2026-12-27 (the 4 hour round): a device with some
//! thousands of changes to work off looked at every one of them again after
//! each step, and at times was busy with that alone for minutes. What is
//! counted here is how often the planner is asked, for a pile of a given
//! size: a few times for each item, never once for each pair of them.

use super::*;
use crate::engine::{Event, PauseReason};
use crate::names::LocalPath;

/// Runs to rest, and says how many nodes the planner was asked about.
fn asked(w: &mut World, e: &mut Engine<MemStore>) -> u64 {
    let before = e.nodes_planned();
    settle(w, e);
    e.nodes_planned() - before
}

fn many(seed: u64, n: usize, max_ops: usize) -> (World, Engine<MemStore>) {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = max_ops;
    let mut w = World::new(seed, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    for i in 0..n {
        let name = format!("f{i}.txt");
        w.remote.client_write(&[name.as_str()], name.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Many more removals than the journal takes, the first half let go by the
/// person, the rest found later in the same run.
#[test]
fn e136_removals_let_go_that_do_not_fit_the_journal() {
    let (mut w, mut e) = many(13_600, 1000, 50);
    for i in 500..1000 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    e.notify(Event::RemoteHint);
    let Settled::Paused(PauseReason::MassChange(v)) =
        run_to_idle(&mut e, &mut w, BOUND).expect("no store failure")
    else {
        panic!("no question");
    };
    e.approve_mass_change(v.token);
    for i in 0..500 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = asked(&mut w, &mut e);
    assert!(w.fs.user_files().is_empty());
    assert_converged(&w, &e);
    assert!(asked < 20_000, "asked {asked} times for 1000 files");
}

/// The same with fewer removals than the question asks about, and many new
/// files behind them.
#[test]
fn e136_a_few_removals_before_many_new_files() {
    let (mut w, mut e) = many(13_601, 90, 50);
    for i in 0..90 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    for i in 0..1000 {
        w.remote
            .client_write(&[format!("n{i}.txt").as_str()], b"new");
    }
    e.notify(Event::RemoteHint);
    let asked = asked(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 1000);
    assert_converged(&w, &e);
    assert!(asked < 25_000, "asked {asked} times for 1090 files");
}

/// Files that are on both sides already, each of which the plan only
/// records, behind many that are to be fetched.
#[test]
fn e136_many_records_behind_many_operations() {
    let (mut w, mut e) = many(13_602, 1, 1000);
    for i in 0..600 {
        w.remote
            .client_write(&[format!("n{i}.txt").as_str()], b"new");
    }
    for i in 0..300 {
        let (name, body) = (format!("s{i}.txt"), format!("the same {i}"));
        w.remote.client_write(&[name.as_str()], body.as_bytes());
        w.fs.write(&[name.as_str()], body.as_bytes());
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let asked = asked(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 901);
    assert_converged(&w, &e);
    assert!(asked < 18_000, "asked {asked} times for 901 files");
}

/// A folder the person stops syncing, larger than the journal: its files
/// leave the device and are never counted for the question.
#[test]
fn e136_a_large_folder_no_longer_synced() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = 50;
    let mut w = World::new(13_603, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    for i in 0..1000 {
        w.remote
            .client_write(&["big", format!("f{i}.txt").as_str()], b"x");
    }
    settle(&mut w, &mut e);
    let big = e.observe().expect("ok").nodes;
    let big = big
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.name == "big"));
    e.unselect(big.expect("the folder").node).expect("ok");
    let asked = asked(&mut w, &mut e);
    assert!(w.fs.user_files().is_empty());
    assert_eq!(w.remote.files().len(), 1000);
    // Each time the journal is filled again, what is left is not looked at.
    assert!(asked < 20_000, "asked {asked} times for 1000 files");
}

/// The journal is full of removals another program holds open, for as long
/// as it does, and there is more to do than it takes: the rest is done.
#[test]
fn e136_a_full_journal_of_steps_that_cannot_run() {
    for max in [1, 2, 4, 8] {
        let mut cfg = World::config(VolumeRules::WINDOWS);
        cfg.max_ops_in_flight = max;
        let mut w = World::new(13_604, VolumeRules::WINDOWS);
        let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
        for i in 0..12 {
            w.remote
                .client_write(&[format!("f{i}.txt").as_str()], b"old");
        }
        settle(&mut w, &mut e);
        for i in 0..12 {
            let name = format!("f{i}.txt");
            w.fs.in_use.push(LocalPath::from_strs(&[name.as_str()]));
            w.remote.client_delete(&[name.as_str()]);
            w.remote
                .client_write(&[format!("n{i}.txt").as_str()], b"new");
        }
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let new = w.fs.user_files().values().filter(|b| *b == b"new").count();
        assert_eq!(new, 12, "journal of {max}");
        w.fs.in_use.clear();
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(w.fs.user_files().len(), 12, "journal of {max}");
        assert_converged(&w, &e);
    }
}
