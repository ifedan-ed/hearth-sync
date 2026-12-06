//! The mass-change guard's invariants (docs/core-design.md, "The guards
//! around a pass") at edges the review's scenes do not reach:
//!
//! - a folder removed, put back before the answer and removed again days
//!   later is asked about again;
//! - a count whose quiet day ran out counts afresh what is planned again
//!   after a start;
//! - removals that overtake approved downloads, one part way through, are
//!   asked about together, before any goes;
//! - a question never names more files than its line (E80, the
//!   simulator's seed 20607; fails at 6f067cd: f3-e80-before.log);
//! - a new file at the place of a counted file moved away is counted
//!   (the eighth review's mutant P4);
//! - a download turned back whose temp file's removal waits holds the
//!   plan (its mutant T1, which is MG8).
//!
//! The first three were written for mutants of the rewrite (MG13, MG12,
//! MG8) and pass with them as well: what each mutant changes is not
//! reached by them (docs/decisions.md says why for each); MG8 is killed by
//! the last.

use super::e54_e61::run_to_question;
use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::{OpKind, OpState};

const HOUR: i64 = 3_600_000_000_000;

/// The person removes a folder of 60 files on the device (one delete
/// on Hearth, its 60 files counted); the device asks; before the answer
/// the person puts the folder back as it was; the answer is taken and
/// nothing is removed. Three days later the person removes the folder
/// again: a removal of today, asked about. Carried by the old approval,
/// the 60 would go with no question.
#[test]
fn a_folder_put_back_before_the_answer_is_asked_about_when_removed_again() {
    let (mut w, mut e) = setup(62_100, VolumeRules::LINUX);
    for i in 0..60 {
        w.remote.client_write(
            &["big", &format!("b{i:02}.txt")],
            format!("b{i}").as_bytes(),
        );
    }
    for i in 0..20 {
        w.remote
            .client_write(&["d", &format!("o{i:02}.txt")], format!("o{i}").as_bytes());
    }
    settle(&mut w, &mut e);
    w.fs.remove(&["big"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let v = run_to_question(&mut w, &mut e).expect("60 of 80 files: R1 asks");
    for i in 0..60 {
        w.fs.write(
            &["big", &format!("b{i:02}.txt")],
            format!("b{i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["big"])));
    e.approve_mass_change(v.token);
    assert!(run_to_question(&mut w, &mut e).is_none());
    assert_eq!(w.remote.files().len(), 80, "nothing was removed");
    for _ in 0..72 {
        w.clock.advance(HOUR);
        settle(&mut w, &mut e);
    }
    w.fs.remove(&["big"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    assert!(
        run_to_question(&mut w, &mut e).is_some(),
        "60 of 80 files removed three days after an answer whose removal never took place"
    );
    assert_eq!(w.remote.files().len(), 80);
}

/// The person removes 30 of 80 files; the engine's pass is cut at
/// its budget of 5 operations, so it counts the 30 ahead (recorded with
/// the count) and journals 5; the engine stops there. A day and more
/// passes; at its start the 25 not journaled are planned again, and the
/// person removes 30 more. The count of the first 30 ran out with its
/// quiet day, so the plan's 55 or more are one new count, over the line:
/// the device asks before any of the 30 new ones goes.
#[test]
fn a_count_that_ran_out_counts_its_items_afresh_when_they_are_planned_again() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = 5;
    let mut w = World::new(62_110, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let names: Vec<String> = (0..80).map(|i| format!("f{i:02}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
    }
    let mut e = Engine::new(store, cfg.clone()).expect("ok");
    settle(&mut w, &mut e);
    for nm in &names[..30] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    // The engine stops as soon as its first pass journaled its removals,
    // before any of them is sent.
    let mut journaled = false;
    for _ in 0..2000 {
        if e.store()
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::DeleteRemote)
        {
            journaled = true;
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(journaled, "the first removals are journaled");
    assert_eq!(w.remote.files().len(), 80, "none was sent");
    assert!(
        e.store()
            .mass_counts()
            .expect("ok")
            .iter()
            .any(|c| c.count == 30),
        "the 30 were counted ahead"
    );
    w.clock.advance(25 * HOUR);
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    for nm in &names[30..60] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let asked = run_to_question(&mut w, &mut e);
    let v = asked.expect("55 or more of 80 in one count: R1 asks");
    assert!(v.items.iter().any(|i| i.count >= 55), "{v:?}");
    let left = w.remote.files();
    assert!(
        names[30..60]
            .iter()
            .all(|nm| left.contains_key(&format!("d/{nm}"))),
        "none of the 30 new removals went before the question"
    );
}

/// Sixty replaces of eighty files are approved, and their downloads
/// run in small ranges; while one is part way through, the web removes the
/// sixty. Every download is turned back at once; the one part way through
/// leaves the journal only once its temp file is cleared, and until then
/// nothing is planned: the question names all sixty.
#[test]
fn a_download_turned_back_part_way_holds_the_plan_until_it_has_left() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.range_size = 4;
    cfg.small_file_max = 8;
    let mut w = World::new(62_120, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let names: Vec<String> = (0..80).map(|i| format!("f{i:02}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
    }
    let mut e = Engine::new(store, cfg).expect("ok");
    settle(&mut w, &mut e);
    for nm in &names[..60] {
        w.remote.client_write(
            &["d", nm.as_str()],
            format!("replaced on the web {nm}").as_bytes(),
        );
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("60 replaces of 80: R1 asks");
    e.approve_mass_change(v.token);
    let mut part_way = false;
    for _ in 0..4000 {
        let ops = e.store().ops().expect("ok");
        if ops
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == OpState::Transferring)
            && !ops
                .iter()
                .any(|o| o.kind == OpKind::Download && o.state >= OpState::Swapping)
            && w.fs.user_files().len() == 80
        {
            part_way = true;
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(part_way, "a download part way through, none swapped");
    for nm in &names[..60] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e).expect("60 removals of 80: R1 asks");
    assert_eq!(
        asked.items.iter().map(|i| i.count).collect::<Vec<_>>(),
        vec![60],
        "{asked:?}"
    );
    assert_eq!(
        w.fs.user_files()
            .values()
            .filter(|c| !c.starts_with(b"replaced"))
            .count(),
        80,
        "nothing replaced or removed before the question"
    );
}

/// E80 (the simulator's seed 20607): a question never names more files
/// than its line. Offline, the person removes the folder `d8` (sixty
/// files) and the web renames it `d9`; the device asks about the delete
/// and the person answers. Online, the device hears of the rename: the
/// approved delete is no longer as shown (its place changed) and its
/// sixty files are counted afresh. Their approved marks, not yet replaced
/// (a question writes nothing), were taken for files an approval is still
/// removing and left out of the line: the device asked "60 of 1".
#[test]
fn seed_20607_a_question_never_names_more_files_than_its_line() {
    let (mut w, mut e) = setup(62_130, VolumeRules::LINUX);
    for i in 0..60 {
        w.remote
            .client_write(&["d8", &format!("m{i:02}.txt")], format!("m{i}").as_bytes());
    }
    w.remote.client_write(&["f3.txt"], b"c3");
    settle(&mut w, &mut e);
    for _ in 0..200 {
        w.remote.faults.push_back(crate::testkit::Fault::LostBefore);
    }
    w.fs.remove(&["d8"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let first = run_to_question(&mut w, &mut e).expect("60 of 61 files: R1 asks");
    w.remote.client_move(&["d8"], &["d9"]);
    e.approve_mass_change(first.token);
    w.remote.faults.clear();
    e.notify(Event::RemoteHint);
    let mut questions = vec![first];
    while let Some(v) = run_to_question(&mut w, &mut e) {
        assert!(questions.len() < 6, "asked without end: {questions:?}");
        e.approve_mass_change(v.token);
        questions.push(v);
    }
    for v in &questions {
        for i in &v.items {
            assert!(
                i.count <= i.total,
                "{} of {}: {questions:?}",
                i.count,
                i.total
            );
        }
    }
}

/// The eighth review's F5, mutant P4: a counted file only moved away is
/// still a file of its own, so a new file later at its old place is
/// another file, counted for a change of its own. The web replaces 50 of
/// 200 files (50 is not above the absolute threshold: no question), moves
/// one of them to another name, puts a new file at the old name, and
/// replaces that new file: 51 replaces against a line of 201, above both
/// thresholds, asked before it is carried out. Taken for the moved file,
/// the new file is not counted and its replace goes with no question.
#[test]
fn a_new_file_at_the_place_of_a_counted_file_moved_away_is_counted() {
    let (mut w, mut e, names) = super::e54_e61::many_in_d(62_140, 200);
    for nm in &names[..50] {
        w.remote
            .client_write(&["d", nm.as_str()], format!("web {nm}").as_bytes());
    }
    e.notify(Event::RemoteHint);
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "50 is not above 50"
    );
    let first = names[0].as_str();
    w.remote
        .client_move(&["d", first], &["d", "moved away.txt"]);
    w.remote
        .client_write(&["d", first], b"a new file at the old name");
    e.notify(Event::RemoteHint);
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "a move and a new file"
    );
    w.remote
        .client_write(&["d", first], b"the new file replaced");
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("51 of 201: R1 asks");
    assert_eq!(
        v.items.iter().map(|i| i.count).collect::<Vec<_>>(),
        vec![51],
        "{v:?}"
    );
    assert_eq!(
        w.fs.read_file(&["d", first]).as_deref(),
        Some(&b"a new file at the old name"[..]),
        "asked before the replace was carried out"
    );
}

/// The twin of the R1 property's case on the Ubuntu runner at dc9d29f
/// (`props_r1::regression_r1_a_question_never_names_more_than_its_line`):
/// the answer drops the mark of a node that is gone and whose file the
/// question showed under its node now, and no other. Here the counted
/// file moved away keeps its node, so its mark at the old place stays
/// through the answer, beside the new file at that name, which the answer
/// approves under its own node.
#[test]
fn the_answer_keeps_the_mark_of_a_counted_file_moved_away_from_a_place_shown() {
    let (mut w, mut e, names) = super::e54_e61::many_in_d(62_141, 200);
    for nm in &names[..50] {
        w.remote
            .client_write(&["d", nm.as_str()], format!("web {nm}").as_bytes());
    }
    e.notify(Event::RemoteHint);
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "50 is not above 50"
    );
    let first = names[0].as_str();
    w.remote
        .client_move(&["d", first], &["d", "moved away.txt"]);
    w.remote
        .client_write(&["d", first], b"a new file at the old name");
    e.notify(Event::RemoteHint);
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "a move and a new file"
    );
    w.remote
        .client_write(&["d", first], b"the new file replaced");
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("51 of 201: R1 asks");
    let moved = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| {
            n.local
                .as_ref()
                .is_some_and(|l| l.name.as_str() == Some("moved away.txt"))
        })
        .map(|n| n.node);
    let home = crate::ids::MountId("home".into());
    let marked = |e: &Engine<MemStore>, n| {
        e.store()
            .mass_counted(&home, crate::tree::Side::Local, n)
            .expect("ok")
            .is_some()
    };
    let moved = moved.expect("the file moved away is on the device");
    assert!(
        marked(&e, moved),
        "the file moved away is counted (its replace)"
    );
    e.approve_mass_change(v.token);
    // Until the answer is taken (its approvals written).
    for _ in 0..BOUND {
        if !e
            .store()
            .mass_approved_nodes(&home, crate::tree::Side::Local)
            .expect("ok")
            .is_empty()
        {
            break;
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    assert!(
        marked(&e, moved),
        "the mark of a file moved away, its node still here, stays through the answer"
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// The eighth review's F5, mutant T1: a download turned back part way
/// whose temp file cannot be removed yet stays in the journal, clearing
/// it, and until it has left no pass plans. As
/// `a_download_turned_back_part_way_holds_the_plan_until_it_has_left`, with
/// the first removal of a temp file failing: without the hold, the pass
/// planned before that download had left counts the other 59 removals
/// and asks about them alone.
#[test]
fn a_download_turned_back_whose_temp_file_waits_holds_the_plan() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.range_size = 4;
    cfg.small_file_max = 8;
    let mut w = World::new(62_150, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let names: Vec<String> = (0..80).map(|i| format!("f{i:02}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
    }
    let mut e = Engine::new(store, cfg).expect("ok");
    settle(&mut w, &mut e);
    for nm in &names[..60] {
        w.remote.client_write(
            &["d", nm.as_str()],
            format!("replaced on the web {nm}").as_bytes(),
        );
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("60 replaces of 80: R1 asks");
    e.approve_mass_change(v.token);
    let mut part_way = false;
    for _ in 0..4000 {
        let ops = e.store().ops().expect("ok");
        if ops
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == OpState::Transferring)
            && !ops
                .iter()
                .any(|o| o.kind == OpKind::Download && o.state >= OpState::Swapping)
            && w.fs.user_files().len() == 80
        {
            part_way = true;
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(part_way, "a download part way through, none swapped");
    w.fs.fail_call = Some(("remove_temp", crate::fs::FsError::Io("busy".into())));
    for nm in &names[..60] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e).expect("60 removals of 80: R1 asks");
    assert!(
        w.fs.fail_call.is_none(),
        "a temp file's removal failed once"
    );
    assert_eq!(
        asked.items.iter().map(|i| i.count).collect::<Vec<_>>(),
        vec![60],
        "{asked:?}"
    );
    assert_eq!(
        w.fs.user_files().len(),
        80,
        "nothing removed before the question"
    );
}
