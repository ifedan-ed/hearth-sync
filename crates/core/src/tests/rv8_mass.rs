//! R1 after an approval: the number starts again (the simulator's seed
//! 21253, second point).

use super::*;
use crate::engine::{Event, PauseReason};
use crate::store::Store;

/// A plan that grows after its approval. 64 files in a folder; the web
/// edits 45 (under the line: replaced with no question), then 6 more:
/// the count since the last confirmation crosses, and the device asks,
/// naming 51 of 64. The person approves. Then the web edits 9 more.
/// The approval started the number again: 9 stand since it, under the
/// line, and the device does not ask again. Before, the files already
/// replaced before the question stayed in the count, and the device
/// asked a second time, naming 60.
#[test]
fn seed_21253_a_plan_that_grows_after_its_approval_is_asked_about_only_for_the_growth() {
    let names: Vec<String> = (0..64).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_960, VolumeRules::LINUX);
    for n in &names {
        w.remote.client_write(&["d12", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let edit = |w: &mut World, range: std::ops::Range<usize>| {
        for n in &names[range] {
            w.remote
                .client_write(&["d12", n.as_str()], format!("{n} edited").as_bytes());
        }
    };
    edit(&mut w, 0..45);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    edit(&mut w, 45..51);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question at 51 of 64: {r:?}");
    };
    assert_eq!(v.items.len(), 1, "{v:?}");
    assert_eq!((v.items[0].count, v.items[0].total), (51, 64), "{v:?}");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(
        e.store()
            .mass_counts()
            .expect("readable")
            .iter()
            .all(|c| c.count == 0),
        "the approval started the number again"
    );
    edit(&mut w, 51..60);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(r, Settled::Idle { .. }),
        "asked again for nine files: {r:?}"
    );
    assert_converged(&w, &e);
    let counts = e.store().mass_counts().expect("readable");
    assert!(counts.iter().all(|c| c.count == 9), "{counts:?}");
}

/// The same when the plan shrinks between the question and its answer:
/// the person deletes one of the files to be replaced, so fifty stand
/// where fifty-one were shown, and the count after the answer has
/// nothing to ask. The answer is taken all the same: the number starts
/// again, and nine more files do not bring a second question. Before,
/// the answer was dropped (it was for another count), the number ran on
/// from before it, and the device asked again, naming sixty: the
/// simulator's seed 21253 as it ran.
#[test]
fn seed_21253_an_approval_is_taken_when_the_plan_shrank_before_the_count_after_it() {
    // One of the six files that brought the question deleted, or all
    // six (then the count after the answer counts nothing new at all).
    for deleted in [1usize, 6] {
        an_approval_after_the_plan_shrank(deleted);
    }
}

fn an_approval_after_the_plan_shrank(deleted: usize) {
    let names: Vec<String> = (0..64).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_961, VolumeRules::LINUX);
    for n in &names {
        w.remote.client_write(&["d12", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    let edit = |w: &mut World, range: std::ops::Range<usize>| {
        for n in &names[range] {
            w.remote
                .client_write(&["d12", n.as_str()], format!("{n} edited").as_bytes());
        }
    };
    edit(&mut w, 0..45);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    edit(&mut w, 45..51);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question at 51 of 64: {r:?}");
    };
    assert_eq!((v.items[0].count, v.items[0].total), (51, 64), "{v:?}");
    // The person deletes the last of them, and the device sees it.
    for n in &names[51 - deleted..51] {
        w.fs.remove(&["d12", n.as_str()]);
    }
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "d12",
    ])));
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(r, Settled::Idle { .. }),
        "deleted {deleted}: {r:?}"
    );
    edit(&mut w, 51..60);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(r, Settled::Idle { .. }),
        "deleted {deleted}: asked again after the answer: {r:?}"
    );
}

/// A plan that grew before the answer was used: the answer approves the
/// items shown and nothing more; what was planned beyond them is
/// counted afresh from the answer and runs on (the fourth review, must
/// fix 2: the lead's rule). Nineteen more, under the line, go; their
/// count stays, so thirty-two more after them (new changes of files
/// approved before, which count afresh: E59) make fifty-one since the
/// answer, and that is asked about, naming fifty-one.
#[test]
fn an_approval_covers_the_items_shown_and_what_was_planned_beyond_them_counts_on() {
    let names: Vec<String> = (0..80).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_962, VolumeRules::LINUX);
    for n in &names {
        w.remote.client_write(&["d12", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    let edit = |w: &mut World, range: std::ops::Range<usize>, how: &str| {
        for n in &names[range] {
            w.remote
                .client_write(&["d12", n.as_str()], format!("{n} {how}").as_bytes());
        }
    };
    edit(&mut w, 0..51, "edited");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question: {r:?}");
    };
    assert_eq!(v.items[0].count, 51, "{v:?}");
    // More arrives before the answer is used.
    edit(&mut w, 51..70, "edited");
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    assert_eq!(
        w.fs.read_file(&["d12", "m69.txt"]).as_deref(),
        Some(&b"m69.txt edited"[..])
    );
    edit(&mut w, 0..32, "edited again");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(again)) = r else {
        panic!("R1: fifty-one since the answer and no question: {r:?}");
    };
    assert_eq!(again.items[0].count, 51, "{again:?}");
}
