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

/// The simulator's seed 20619 (MQ12, the lead's ruling of 2026-12-05):
/// an approval carries each item only as the question showed it. 80
/// files in `d11`; the web edits 51 and the device asks, naming 51; the
/// person approves; then, before the device acts on the answer, Hearth
/// moves `d11` into `d9`. The 51 replaces now land at other places: a
/// new decision, counted afresh, and asked about again. Before, the
/// answer carried them and all 51 were replaced at `d9/d11` with no
/// question.
#[test]
fn seed_20619_an_approval_does_not_carry_items_whose_place_changed_since_the_question() {
    let names: Vec<String> = (0..80).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_970, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d9"]);
    for n in &names {
        w.remote.client_write(&["d11", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    for n in &names[0..51] {
        w.remote
            .client_write(&["d11", n.as_str()], format!("{n} edited").as_bytes());
    }
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question: {r:?}");
    };
    assert_eq!(v.items[0].count, 51, "{v:?}");
    w.remote.client_move(&["d11"], &["d9", "d11"]);
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(again)) = r else {
        panic!("the answer carried 51 replaces to places it never showed: {r:?}");
    };
    assert_eq!(again.items[0].count, 51, "{again:?}");
    let replaced = names[0..51]
        .iter()
        .filter(|n| {
            w.fs.read_file(&["d9", "d11", n.as_str()]).as_deref()
                == Some(format!("{n} edited").as_bytes())
        })
        .count();
    assert_eq!(replaced, 0, "nothing replaced before the second question");
    // Approved as shown now, they go.
    e.approve_mass_change(again.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// Seed 20619 as it ran: the answer's pass has journaled the replaces
/// before the device hears of Hearth's move of `d11` into `d9`. The
/// steps not yet begun are planned again and counted afresh, so no
/// more than the line is replaced before the device asks again.
#[test]
fn seed_20619_replaces_journaled_by_the_answer_are_counted_afresh_when_their_folder_moves() {
    let names: Vec<String> = (0..80).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_971, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d9"]);
    for n in &names {
        w.remote.client_write(&["d11", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    for n in &names[0..51] {
        w.remote
            .client_write(&["d11", n.as_str()], format!("{n} edited").as_bytes());
    }
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question: {r:?}");
    };
    e.approve_mass_change(v.token);
    // The answer's pass: the replaces are journaled.
    for _ in 0..BOUND {
        if e.observe().expect("observable").ops.len() >= 10 {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    let edited = |w: &World| {
        names[0..51]
            .iter()
            .filter(|n| {
                [&["d11", n.as_str()][..], &["d9", "d11", n.as_str()][..]]
                    .iter()
                    .any(|p| w.fs.read_file(p).as_deref() == Some(format!("{n} edited").as_bytes()))
            })
            .count()
    };
    let before = edited(&w);
    w.remote.client_move(&["d11"], &["d9", "d11"]);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let after = edited(&w);
    assert!(
        matches!(r, Settled::Paused(PauseReason::MassChange(_))),
        "asked again: {r:?}; replaced before the move {before}, in all {after}"
    );
    assert!(
        after - before <= 50,
        "replaced after the move {}",
        after - before
    );
}

/// The lead's ruling of 2026-12-05 on seed 20619's replay: MQ12 binds
/// the device by what it has heard. Another device's move of `d11` lands
/// on Hearth after the answer; the replaces the device carries out
/// before it reads that news go under the approval, as shown, at the
/// place it knows (each still conditional on the entry's etag); those
/// after the news count afresh (the replay's 48 and 3).
#[test]
fn seed_20619_steps_before_the_news_go_under_the_approval_and_those_after_count_afresh() {
    let names: Vec<String> = (0..80).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_972, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d9"]);
    for n in &names {
        w.remote.client_write(&["d11", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    for n in &names[0..51] {
        w.remote
            .client_write(&["d11", n.as_str()], format!("{n} edited").as_bytes());
    }
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question: {r:?}");
    };
    e.approve_mass_change(v.token);
    let replaced = |w: &World| {
        names[0..51]
            .iter()
            .filter(|n| {
                [&["d11", n.as_str()][..], &["d9", "d11", n.as_str()][..]]
                    .iter()
                    .any(|p| {
                        w.fs.read_file(p).as_deref() == Some(format!("{n} edited").as_bytes())
                    })
            })
            .count()
    };
    // The answer's steps, with no news read, until twenty are replaced.
    for _ in 0..BOUND {
        if replaced(&w) >= 20 {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    w.remote.client_move(&["d11"], &["d9", "d11"]);
    // Still no news: these go under the approval too.
    for _ in 0..30 {
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    let before_news = replaced(&w);
    assert!(
        (20..51).contains(&before_news),
        "some, not all, before the news: {before_news}"
    );
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(matches!(r, Settled::Idle { .. }), "under the line: {r:?}");
    assert_eq!(replaced(&w), 51);
    // Those after the news were counted afresh, and only those.
    let count = e
        .store()
        .mass_counts()
        .expect("readable")
        .into_iter()
        .find(|c| c.side == crate::observe::Side::Local)
        .map_or(0, |c| c.count);
    assert_eq!(
        usize::try_from(count).expect("small"),
        51 - before_news,
        "counted afresh after the news: those replaced after it"
    );
}

/// R1's line is a quarter of the mount's files "at the time": after an
/// answer, the next crossing takes the mount's files then, not the
/// number the answered count was judged against (the fifth review's
/// mutant X4). 1,000 files; the web removes 60 (over 50, under a
/// quarter: no question, and the count takes the thousand), then 200
/// more: 260 of 1,000, asked, answered, gone. Then 190 of the 740 left:
/// over a quarter of the files now (25.7 %), under a fifth of the
/// thousand: asked again.
#[test]
fn after_an_answer_the_line_is_a_quarter_of_the_files_at_the_next_crossing() {
    let names: Vec<String> = (0..1000).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = setup(48_973, VolumeRules::LINUX);
    for n in &names {
        w.remote.client_write(&["d", n.as_str()], b"x");
    }
    settle(&mut w, &mut e);
    let delete = |w: &mut World, range: std::ops::Range<usize>| {
        for n in &names[range] {
            w.remote.client_delete(&["d", n.as_str()]);
        }
    };
    delete(&mut w, 0..60);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 940);
    delete(&mut w, 60..260);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question at 260 of 1000: {r:?}");
    };
    assert_eq!((v.items[0].count, v.items[0].total), (260, 1000), "{v:?}");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 740);
    delete(&mut w, 260..450);
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(again)) = r else {
        panic!(
            "R1: 190 of the 740 files at the time and no question: {r:?}; files {}; counts {:?}",
            w.fs.user_files().len(),
            e.store().mass_counts()
        );
    };
    assert_eq!(again.items[0].count, 190, "{again:?}");
}
