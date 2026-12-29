//! E143, found by the long round of 2026-12-29 with a second account: a
//! share became read-only while the device had an edit on its way. Another
//! refusal had already told the device of the new rights, so the edit's own
//! refusal was one "the held rights explain": the file was listed and left
//! as it stood, with the edit at the name and Hearth's version never back.
//! The permission rows (sync.md 3.5) apply however the device learned of
//! the rights: before the write was planned, or between that and its
//! refusal.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

const READ: u32 = 1;
const ALL: u32 = 31;

/// The share `Team` with `f.txt` ("c1"), synced; then the act of the person,
/// whose write is planned, and the share is read-only before it goes.
fn refused(act: &str) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(1430, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    match act {
        "edit" => w.fs.write(&["Team", "f.txt"], b"edited here"),
        "create" => w.fs.write(&["Team", "new.txt"], b"new here"),
        _ => w.fs.remove(&["Team", "f.txt"]),
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    for _ in 0..BOUND {
        if !e.observe().expect("observable").ops.is_empty() {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    let planned = e.observe().expect("observable").ops.len();
    assert_eq!(planned, 1, "{act}: planned");
    w.remote.mount_mut("team:1").perms = READ;
    e.wait_remote(&mut w.env(), 0).expect("no store failure");
    settle(&mut w, &mut e);
    (w, e)
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    let seen = e.observe().expect("observable").problems;
    seen.into_iter().map(|p| (p.kind, p.path)).collect()
}

/// The rights come back: both sides end the same, with nothing listed.
fn rights_back(w: &mut World, e: &mut Engine<MemStore>) {
    w.remote.mount_mut("team:1").perms = ALL;
    settle(w, e);
    e.notify(Event::WatcherOverflow);
    settle(w, e);
    assert_empty(&listed(e));
    assert_converged(w, e);
}

#[test]
fn an_edit_refused_by_rights_just_learned_stands_beside_hearths_version() {
    let (mut w, mut e) = refused("edit");
    let here = w.fs.user_files();
    let at_the_name = here.get("Team/f.txt").map(Vec::as_slice);
    assert_eq!(at_the_name, Some(&b"c1"[..]), "{:?}", here.keys());
    let copies: Vec<_> = here.iter().filter(|(_, c)| *c == b"edited here").collect();
    assert_eq!(copies.len(), 1, "{:?}", here.keys());
    let copy = copies[0].0.clone();
    let told = listed(&e);
    assert!(
        told.contains(&(ProblemKind::ReadOnly, copy.clone())),
        "the copy is listed: {told:?}"
    );
    assert_eq!(w.remote.files().len(), 1, "nothing went up");
    rights_back(&mut w, &mut e);
    let there = w.remote.files();
    assert!(there.values().any(|c| c.as_slice() == b"edited here"));
    assert_eq!(there.len(), 2, "{:?}", there.keys());
}

#[test]
fn a_delete_refused_by_rights_just_learned_brings_the_file_back() {
    let (mut w, mut e) = refused("delete");
    let here = w.fs.user_files();
    let back = here.get("Team/f.txt").map(Vec::as_slice);
    assert_eq!(back, Some(&b"c1"[..]), "{:?}", here.keys());
    rights_back(&mut w, &mut e);
    assert_eq!(w.remote.files().len(), 1);
}

#[test]
fn a_new_file_refused_by_rights_just_learned_stays_and_is_listed() {
    let (mut w, mut e) = refused("create");
    let here = w.fs.user_files();
    let new = here.get("Team/new.txt").map(Vec::as_slice);
    assert_eq!(new, Some(&b"new here"[..]), "{:?}", here.keys());
    let told = listed(&e);
    assert_eq!(told, [(ProblemKind::ReadOnly, "Team/new.txt".into())]);
    rights_back(&mut w, &mut e);
    assert_eq!(w.remote.files().len(), 2);
}
