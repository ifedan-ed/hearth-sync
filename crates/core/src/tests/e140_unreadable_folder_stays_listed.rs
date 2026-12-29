//! E140 (from opencloud-eu/desktop 1375): a folder the disk will not let be
//! read is listed so for as long as that is true, however often the engine
//! decides the folder again, and no longer (I10).

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    let problems = e.observe().expect("observable").problems;
    problems.into_iter().map(|p| (p.kind, p.path)).collect()
}

fn world(seed: u64) -> (World, Engine<MemStore>) {
    let files: [(&[&str], &[u8]); 2] = [(&["docs", "a.txt"], b"a"), (&["other", "c.txt"], b"c")];
    synced(seed, VolumeRules::LINUX, &files)
}

fn told(at: &str) -> Vec<(ProblemKind, String)> {
    vec![(ProblemKind::Denied, at.to_owned())]
}

/// Nothing happens but time: at every rest the folder is listed, and when
/// it can be read again it is not.
#[test]
fn a_folder_that_cannot_be_read_is_listed_at_every_rest() {
    let (mut w, mut e) = world(140);
    w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
    for turn in 0..12 {
        w.clock.advance(if turn % 3 == 0 {
            3_601_000_000_000
        } else {
            60_000_000_000
        });
        if turn % 2 == 0 {
            e.notify(Event::RemoteHint);
        }
        if turn % 4 != 3 {
            e.notify(Event::WatcherOverflow);
        }
        settle(&mut w, &mut e);
        assert_eq!(listed(&e), told("docs"), "turn {turn}");
    }
    w.fs.unlistable.clear();
    w.clock.advance(3_601_000_000_000);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// Once listed, the listing stands at every step, not only at rest.
#[test]
fn the_listing_does_not_come_and_go_between_steps() {
    let (mut w, mut e) = world(141);
    w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), told("docs"));
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    for i in 0..60 {
        let _ = step_or_wake(&mut w, &mut e);
        assert_eq!(listed(&e), told("docs"), "step {i}");
    }
}

/// Hearth renames the folder: the rename is made here, and the folder is
/// listed under its new name.
#[test]
fn a_folder_renamed_by_hearth_stays_listed() {
    let (mut w, mut e) = world(142);
    w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.remote.client_move(&["docs"], &["papers"]);
    w.fs.unlistable.push(LocalPath::from_strs(&["papers"]));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), told("papers"));
    let there = w.remote.read_path(&["papers", "a.txt"]);
    assert_eq!(there.as_deref(), Some(&b"a"[..]));
    w.fs.unlistable.clear();
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// The person deletes the folder that could not be read: it goes from
/// Hearth, and its listing with it.
#[test]
fn a_folder_that_goes_takes_its_listing_with_it() {
    let (mut w, mut e) = world(143);
    w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.unlistable.clear();
    w.fs.remove(&["docs", "a.txt"]);
    w.fs.remove(&["docs"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.clock.advance(3_601_000_000_000);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}
