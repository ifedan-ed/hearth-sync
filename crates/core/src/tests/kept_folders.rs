//! Folders Hearth keeps where they are (the contract's changelog (v),
//! 403 `kept_folder`; Notes' default folder, its notebook and
//! `Notebooks`): a delete or a move the person makes of one on the device
//! is refused by Hearth for good, whatever the rights.
//!
//! The device brings it back, as Hearth's web changes nothing on such a
//! refusal: a deleted folder is made again with everything Hearth holds
//! in it, a moved or renamed one goes back. Each is sent once and never
//! again for the same change, and nothing stays listed once the folder
//! is back: no loop, no endless errors. What is inside stays free.
//! Before, the refusal was an unknown code: listed `refused`, and the
//! folder stayed deleted or renamed on the device for good.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

const DEFAULT: &[&str] = &["Notebooks", "Notes", "Notes"];
const NOTEBOOK: &[&str] = &["Notebooks", "Notes"];
const ROOT: &[&str] = &["Notebooks"];
const PLAN: &[&str] = &["Notebooks", "Notes", "Notes", "Plan.md"];

/// A device that synced Notes' folders with a page in the default folder
/// and one in another notebook; Hearth keeps the three folders.
fn notebooks(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[
            (PLAN, b"plan"),
            (&["Notebooks", "Work", "General", "Week.md"], b"week"),
        ],
    );
    for p in [ROOT, NOTEBOOK, DEFAULT] {
        w.remote.keep(p);
    }
    settle(&mut w, &mut e);
    (w, e)
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path, p.reason))
        .collect()
}

/// How many requests of this name Hearth got since `from`.
fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn changed(e: &mut Engine<MemStore>, folder: &[&str]) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(folder)));
}

/// The default folder deleted on the device: one request, refused; the
/// folder and its page come back; nothing stays listed; and nothing
/// more is sent, also after a later rest.
#[test]
fn a_kept_folder_deleted_on_the_device_comes_back_with_what_is_in_it() {
    let (mut w, mut e) = notebooks(52_000);
    let from = w.remote.log.len();
    w.fs.remove(DEFAULT);
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(PLAN), "the page is back");
    assert_eq!(w.remote.read_path(PLAN).as_deref(), Some(&b"plan"[..]));
    assert_eq!(sent(&w, from, "delete_folder"), 1, "one delete, refused");
    assert_eq!(sent(&w, from, "delete_file"), 0, "nothing deleted inside");
    // Listed while it comes back; nothing stays listed once it is back.
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    // At rest nothing is tried again.
    let quiet = w.remote.log.len();
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, quiet, "delete_folder"), 0, "sent again");
    // Deleted again by the person: refused and back again, once more.
    w.fs.remove(DEFAULT);
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, quiet, "delete_folder"), 1);
    assert!(w.fs.exists(PLAN));
    assert_converged(&w, &e);
}

/// The whole of Notebooks deleted on the device: Hearth refuses the one
/// request, and everything comes back as Hearth has it, the notebook
/// Hearth does not keep included (nothing was deleted on Hearth).
#[test]
fn a_folder_holding_a_kept_one_deleted_on_the_device_comes_back_whole() {
    let (mut w, mut e) = notebooks(52_010);
    let before = w.remote.files();
    let from = w.remote.log.len();
    w.fs.remove(ROOT);
    changed(&mut e, &[]);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.files(), before, "Hearth changed");
    assert!(w.fs.exists(&["Notebooks", "Work", "General", "Week.md"]));
    assert!(w.fs.exists(PLAN));
    assert_eq!(sent(&w, from, "delete_folder"), 1);
    assert_eq!(sent(&w, from, "delete_file"), 0);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// The default's notebook renamed, and the default moved into another
/// notebook, on the device: each move is sent once, refused, and undone.
#[test]
fn a_kept_folder_moved_or_renamed_on_the_device_goes_back() {
    let (mut w, mut e) = notebooks(52_020);
    let from = w.remote.log.len();
    w.fs.rename(NOTEBOOK, &["Notebooks", "Mine"]);
    changed(&mut e, ROOT);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(PLAN), "renamed back");
    assert!(!w.fs.exists(&["Notebooks", "Mine"]));
    assert_eq!(sent(&w, from, "move"), 1);
    assert_converged(&w, &e);

    let from = w.remote.log.len();
    w.fs.rename(DEFAULT, &["Notebooks", "Work", "Notes"]);
    changed(&mut e, NOTEBOOK);
    changed(&mut e, &["Notebooks", "Work"]);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(PLAN), "moved back");
    assert!(!w.fs.exists(&["Notebooks", "Work", "Notes"]));
    assert_eq!(sent(&w, from, "move"), 1);
    assert_converged(&w, &e);
}

/// What is inside a kept folder is free: a page moved out and another
/// deleted go to Hearth as ever, and nothing is listed.
#[test]
fn what_is_inside_a_kept_folder_moves_and_goes_as_ever() {
    let (mut w, mut e) = notebooks(52_030);
    w.fs.write(&["Notebooks", "Notes", "Notes", "Old.md"], b"old");
    changed(&mut e, DEFAULT);
    settle(&mut w, &mut e);
    let out: &[&str] = &["Notebooks", "Work", "General", "Plan.md"];
    w.fs.rename(PLAN, out);
    w.fs.remove(&["Notebooks", "Notes", "Notes", "Old.md"]);
    changed(&mut e, DEFAULT);
    changed(&mut e, &["Notebooks", "Work", "General"]);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.read_path(out).as_deref(), Some(&b"plan"[..]));
    assert!(
        w.remote
            .read_path(&["Notebooks", "Notes", "Notes", "Old.md"])
            .is_none()
    );
    assert!(w.remote.id_at(DEFAULT).is_some());
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
