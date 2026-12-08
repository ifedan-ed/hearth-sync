//! The one question before many removals (docs/sync.md 3.11;
//! docs/decisions.md, 2026-12-06, "mass removals"), as Nextcloud's client
//! asks it: a plan that would remove more than `Config::mass_change_count`
//! files pauses before the first of them; "go on" lets exactly what was
//! shown go; "keep" restores it from the other side. And outside storage
//! follows Hearth like any folder.

use super::*;
use crate::engine::{Event, PauseReason};
use crate::observe::{MassChangeView, Side};

/// The line of the question in these scenes.
const LINE: usize = 100;

/// A synced world of `n` files `f0.txt`... in home, with at most `max_ops`
/// operations in the journal.
fn many(seed: u64, n: usize, max_ops: usize) -> (World, Engine<MemStore>) {
    let mut cfg = World::config(VolumeRules::LINUX);
    assert_eq!(cfg.mass_change_count, LINE as u64, "Nextcloud's default");
    cfg.max_ops_in_flight = max_ops;
    let mut w = World::new(seed, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    for i in 0..n {
        w.remote
            .client_write(&[name(i).as_str()], format!("{i}").as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The name of file `i`.
fn name(i: usize) -> String {
    format!("f{i}.txt")
}

/// Runs until the engine asks the mass-removal question.
#[track_caller]
fn asked(w: &mut World, e: &mut Engine<MemStore>) -> MassChangeView {
    match run_to_idle(e, w, BOUND).expect("no store failure") {
        Settled::Paused(PauseReason::MassChange(v)) => v,
        other => panic!("no question: {other:?}"),
    }
}

/// The web removes `LINE + 1` of 150 files: the device pauses before its
/// first removal, and after "go on" removes exactly those.
fn removed_on_the_web(max_ops: usize) {
    let (mut w, mut e) = many(7001, 150, max_ops);
    for i in 0..=LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let v = asked(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 150, "removed before the question");
    assert_eq!(v.items.len(), 1, "{v:?}");
    assert_eq!(v.items[0].side, Side::Local);
    assert_eq!(v.items[0].count, LINE as u64 + 1, "{v:?}");
    assert_eq!(v.items[0].examples.len(), 10, "the first ten paths");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 150 - LINE - 1);
}

#[test]
fn more_than_the_line_removed_on_the_web_pauses_before_the_first_removal() {
    removed_on_the_web(1000);
}

/// The same with a journal smaller than the change: the first pass, cut
/// at the budget, counts the rest of the plan before it journals anything.
#[test]
fn a_removal_larger_than_a_pass_pauses_before_the_first_removal() {
    removed_on_the_web(10);
}

/// Exactly the line is not over it (Nextcloud: "more than").
#[test]
fn exactly_the_line_asks_nothing() {
    let (mut w, mut e) = many(7002, 150, 1000);
    for i in 0..LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 150 - LINE);
}

/// The person removes many files on the device: nothing leaves Hearth
/// before the answer.
#[test]
fn more_than_the_line_removed_on_the_device_pauses_before_hearth_loses_any() {
    let (mut w, mut e) = many(7003, 150, 1000);
    for i in 0..=LINE {
        w.fs.remove(&[name(i).as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let v = asked(&mut w, &mut e);
    assert_eq!(w.remote.files().len(), 150, "removed before the question");
    assert_eq!(v.items.len(), 1, "{v:?}");
    assert_eq!(v.items[0].side, Side::Remote);
    assert_eq!(v.items[0].count, LINE as u64 + 1);
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 150 - LINE - 1);
}

/// Both sides are one count, as one sync folder is to Nextcloud, and so
/// are the passes of one run: the web's sixty removals reach the plan
/// first and go (under the line); the person's sixty, confirmed missing
/// while the engine has not rested, are asked about with them counted.
#[test]
fn removals_on_both_sides_and_in_several_passes_of_a_run_are_counted_together() {
    let (mut w, mut e) = many(7004, 150, 1000);
    for i in 0..60 {
        w.fs.remove(&[name(i).as_str()]);
    }
    for i in 60..120 {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let v = asked(&mut w, &mut e);
    assert_eq!(
        v.removed_before + v.items.iter().map(|i| i.count).sum::<u64>(),
        120,
        "{v:?}"
    );
    assert_eq!(w.fs.user_files().len(), 30, "the web's removals went");
    assert_eq!(w.remote.files().len(), 90, "none of the person's went");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 30);
}

/// Removals with a rest between them are two runs: neither is over the
/// line, and nothing is asked.
#[test]
fn removals_of_two_runs_are_not_added_up() {
    let (mut w, mut e) = many(7015, 150, 1000);
    for i in 0..60 {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    settle(&mut w, &mut e);
    for i in 60..120 {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 30);
}

/// "Keep" after removals on the web: nothing leaves the device, and
/// Hearth has every file again.
#[test]
fn keep_puts_back_on_hearth_what_the_web_removed() {
    let (mut w, mut e) = many(7005, 150, 1000);
    for i in 0..=LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let v = asked(&mut w, &mut e);
    e.keep_mass_change(v.token).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 150);
    assert_eq!(w.remote.files().len(), 150);
}

/// "Keep" after removals on the device: nothing leaves Hearth, and the
/// device has every file again.
#[test]
fn keep_brings_back_to_the_device_what_was_removed_there() {
    let (mut w, mut e) = many(7006, 150, 1000);
    for i in 0..=LINE {
        w.fs.remove(&[name(i).as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let v = asked(&mut w, &mut e);
    e.keep_mass_change(v.token).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 150);
    assert_eq!(w.remote.files().len(), 150);
}

/// An answer speaks for what its question showed and nothing later: the
/// next removal over the line is asked about again.
#[test]
fn an_answer_does_not_cover_a_later_removal() {
    let (mut w, mut e) = many(7007, 300, 1000);
    for i in 0..=LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let v = asked(&mut w, &mut e);
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    for i in 150..=150 + LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let again = asked(&mut w, &mut e);
    assert_ne!(again.token, v.token);
    assert_eq!(w.fs.user_files().len(), 300 - LINE - 1, "removed unasked");
}

/// An answer with another token is no answer.
#[test]
fn an_answer_to_another_question_changes_nothing() {
    let (mut w, mut e) = many(7008, 150, 1000);
    for i in 0..=LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let v = asked(&mut w, &mut e);
    e.approve_mass_change(v.token.wrapping_add(1));
    e.keep_mass_change(v.token.wrapping_add(1)).expect("ok");
    let still = asked(&mut w, &mut e);
    assert_eq!(still.token, v.token);
    assert_eq!(w.fs.user_files().len(), 150);
}

/// Nothing of the question is stored: a new start plans the same removals
/// and asks again, having removed nothing.
#[test]
fn a_restart_asks_again() {
    let (mut w, mut e) = many(7009, 150, 1000);
    for i in 0..=LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let _ = asked(&mut w, &mut e);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let v = asked(&mut w, &mut e);
    assert_eq!(v.items[0].count, LINE as u64 + 1);
    assert_eq!(w.fs.user_files().len(), 150);
}

/// A folder the person stops syncing is the person's own choice, however
/// many files it holds (Nextcloud leaves selective sync out of its count).
#[test]
fn a_folder_no_longer_synced_is_not_asked_about() {
    let mut w = World::new(7010, VolumeRules::LINUX);
    let mut e =
        Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("valid settings");
    for i in 0..=LINE {
        w.remote.client_write(&["big", name(i).as_str()], b"x");
    }
    settle(&mut w, &mut e);
    let big = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.name == "big"))
        .expect("the folder")
        .node;
    e.unselect(big).expect("ok");
    settle(&mut w, &mut e);
    assert!(w.fs.user_files().is_empty());
    assert_eq!(
        w.remote.files().len(),
        LINE + 1,
        "nothing removed on Hearth"
    );
}

/// A replace is no removal: Hearth keeps the versions.
#[test]
fn replaces_are_not_counted() {
    let (mut w, mut e) = many(7011, 150, 1000);
    for i in 0..=LINE {
        w.remote.client_write(&[name(i).as_str()], b"new");
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// A folder removed on the device counts the files below it on Hearth.
#[test]
fn a_folder_removed_on_the_device_counts_its_files() {
    let mut w = World::new(7012, VolumeRules::LINUX);
    let mut e =
        Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("valid settings");
    for i in 0..=LINE {
        w.remote.client_write(&["big", name(i).as_str()], b"x");
    }
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    for i in 0..=LINE {
        w.fs.remove(&["big", name(i).as_str()]);
    }
    w.fs.remove(&["big"]);
    e.notify(Event::WatcherOverflow);
    let v = asked(&mut w, &mut e);
    assert_eq!(
        v.items.iter().map(|i| i.count).sum::<u64>(),
        LINE as u64 + 1
    );
    assert_eq!(
        w.remote.files().len(),
        LINE + 2,
        "removed before the question"
    );
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 1);
}

/// Outside storage (a mount of kind `external`, here with no versions and
/// no trash) follows Hearth like any folder: a removal and a replace made
/// there are taken as they are, and the device keeps no copy.
#[test]
fn outside_storage_follows_hearth_with_no_copy_on_the_device() {
    let (mut w, mut e) = setup(7013, VolumeRules::LINUX);
    w.remote
        .add_mount("ext:1", "external", "ext:1", "Ext", "Maintainer");
    w.remote.mount_mut("ext:1").trash = false;
    w.remote.mount_mut("ext:1").versions = false;
    w.remote.client_write(&["Ext", "a.txt"], b"a");
    w.remote.client_write(&["Ext", "b.txt"], b"old");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.client_delete(&["Ext", "a.txt"]);
    w.remote.client_write(&["Ext", "b.txt"], b"new");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["Ext", "a.txt"]));
    assert_eq!(
        w.fs.read_file(&["Ext", "b.txt"]).as_deref(),
        Some(&b"new"[..])
    );
    assert!(!w.fs.files().iter().any(|f| f.hash == Hash::of(b"old")));
}

/// An edit the device has not sent is still never taken away on outside
/// storage: a removal there meets it and the edit goes up as a new file.
#[test]
fn an_unsent_edit_on_outside_storage_survives_a_removal_there() {
    let (mut w, mut e) = setup(7014, VolumeRules::LINUX);
    w.remote
        .add_mount("ext:1", "external", "ext:1", "Ext", "Maintainer");
    w.remote.mount_mut("ext:1").trash = false;
    w.remote.mount_mut("ext:1").versions = false;
    w.remote.client_write(&["Ext", "a.txt"], b"a");
    settle(&mut w, &mut e);
    w.fs.write(&["Ext", "a.txt"], b"my edit");
    w.remote.client_delete(&["Ext", "a.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"my edit"]);
    assert!(
        w.fs.files().iter().any(|f| f.hash == Hash::of(b"my edit")),
        "the edit left the device"
    );
}

/// The bulk stage of the end-to-end run (2026-12-08): a second question
/// asked while the removals of an answered one are still being carried
/// out in passes (a journal smaller than the change), answered too, took
/// the first answer away: "go on" replaced what the person had let go
/// with what the new question showed, so the first question's removals
/// not yet journalled were asked about again, and each answer undid the
/// other (the device asked 1,206 and 250 in turn for minutes). An answer
/// adds to what earlier answers let go, and since the coordinator's
/// ruling of 2026-12-08 it carries the rest of the run: one question a
/// run, as Nextcloud's client asks.
#[test]
fn one_answer_carries_the_rest_of_the_run() {
    let (mut w, mut e) = many(7020, 400, 10);
    for i in 0..=LINE {
        w.remote.client_delete(&[name(i).as_str()]);
    }
    let first = asked(&mut w, &mut e);
    e.approve_mass_change(first.token);
    // Some of the first removals are carried out, not all (ten a pass).
    let mut steps = 0;
    while w.fs.user_files().len() > 400 - 20 {
        steps += 1;
        assert!(steps < BOUND, "the first removals never began");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(w.fs.user_files().len() > 400 - LINE - 1, "all done already");
    // The person removes more files on the device while the run goes on:
    // read before the engine rests, they are the same run's.
    for i in 200..=200 + LINE {
        w.fs.remove(&[name(i).as_str()]);
    }
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    // One question a run: the second removal, made while the first one's
    // run goes on, is carried by the same answer.
    match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
        Settled::Idle { .. } => {}
        other => panic!("asked again in the run that was let go on: {other:?}"),
    }
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 400 - 2 * (LINE + 1));
    assert_eq!(w.remote.files().len(), 400 - 2 * (LINE + 1));
}
