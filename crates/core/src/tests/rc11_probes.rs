//! Scenes of the fifth review (docs/reviews/2026-12-05-core-fixes-5.md
//! on the review's branch), kept as regressions. Each asserts the end
//! the plan, the invariants and the rulings give, and prints what it
//! found (`RC11 ...`, with `--nocapture`). At 57b151c three failed:
//! `rc11_b3` (F1), `rc11_c2` (F2) and `rc11_c4` (F3); all pass since
//! their fixes. `rc11_b4` and `rc11_b8` are the tests of most of MQ12's
//! print (Hearth's content, the device's content, folder and name, the
//! look before an upload's step).

use super::e54_e61::{many_in_d, run_to_question};
use super::r52::many;
use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::observe::MassChangeView;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn refuse(w: &mut World, request: &str) {
    w.remote.faults.push_back(Fault::RefuseRequest(
        request.into(),
        403,
        "no_permission".into(),
    ));
}

fn d_changed(e: &mut Engine<MemStore>) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::FolderChanged(LocalPath::root()));
}

/// Answers every mass-change question as soon as it is asked, up to
/// `most` answers: the views answered, and whether the run then came to
/// rest (false: a further question stood after `most` answers).
fn answer_all(w: &mut World, e: &mut Engine<MemStore>, most: usize) -> (Vec<MassChangeView>, bool) {
    let mut views = Vec::new();
    loop {
        match run_to_idle(e, w, BOUND).expect("no store failure") {
            Settled::Idle { .. } => return (views, true),
            Settled::Paused(PauseReason::MassChange(v)) => {
                if views.len() == most {
                    return (views, false);
                }
                e.approve_mass_change(v.token);
                views.push(v);
            }
            other => panic!("{other:?}"),
        }
    }
}

fn counts(views: &[MassChangeView]) -> Vec<(u64, u64)> {
    views
        .iter()
        .map(|v| (v.token, v.items.iter().map(|i| i.count).sum::<u64>()))
        .collect()
}

// ----- B: the mass-change answer (R1, 32ec6d9) -----

/// Sixty files replaced and approved; before the approved changes are
/// carried out, fifty-five of them are removed. The removals are another
/// change (E59): one more question. The person answers it. That answer
/// must be taken: one answer, and the run settles. On the web's side
/// (downloads approved, then the web deletes) and on the device's
/// (uploads approved, then the person deletes).
#[test]
fn rc11_b1_the_answer_to_a_second_change_of_approved_items_is_taken() {
    for side in ["web", "device"] {
        let (mut w, mut e, names) = many_in_d(53_000, 80);
        for nm in &names[..60] {
            if side == "web" {
                w.remote.client_write(&["d", nm.as_str()], b"replaced");
            } else {
                w.fs.write(&["d", nm.as_str()], b"replaced here");
            }
        }
        d_changed(&mut e);
        e.notify(Event::RemoteHint);
        let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
        e.approve_mass_change(v.token);
        let _ = e.step(&mut w.env()).expect("ok");
        for nm in &names[..55] {
            if side == "web" {
                w.remote.client_delete(&["d", nm.as_str()]);
            } else {
                w.fs.remove(&["d", nm.as_str()]);
            }
        }
        d_changed(&mut e);
        e.notify(Event::RemoteHint);
        let (views, rested) = answer_all(&mut w, &mut e, 6);
        println!(
            "RC11 B1 {side}: questions after the removals {:?}, at rest {rested}; disk {} hearth {}",
            counts(&views),
            w.fs.user_files().len(),
            w.remote.files().len()
        );
        assert!(
            rested,
            "{side}: the question is asked again after every answer"
        );
        assert_eq!(views.len(), 1, "{side}: one question for the removals");
        assert_eq!(w.fs.user_files().len(), 25, "{side}");
        assert_converged(&w, &e);
    }
}

/// The change shown is overtaken between the question and the answer:
/// 55 replaces are shown; before the person answers, the web removes
/// those 55 files. The answer was for replaces: the removals ask (one
/// question), and its answer is taken.
#[test]
fn rc11_b2_a_change_of_kind_between_the_question_and_the_answer() {
    let (mut w, mut e, names) = many_in_d(53_010, 80);
    for nm in &names[..55] {
        w.remote.client_write(&["d", nm.as_str()], b"replaced");
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("55 of 80 ask");
    for nm in &names[..55] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!(
        "RC11 B2 after the answer for replaces: {r:?}; files on the disk {}",
        w.fs.user_files().len()
    );
    assert!(
        matches!(r, Settled::Paused(PauseReason::MassChange(_))),
        "R1: 55 removals never shown went with the answer for replaces"
    );
    assert_eq!(
        w.fs.user_files().len(),
        80,
        "nothing removed before the answer"
    );
    let (views, rested) = answer_all(&mut w, &mut e, 6);
    println!(
        "RC11 B2 questions for the removals {:?}, at rest {rested}",
        counts(&views)
    );
    assert!(rested, "the question is asked again after every answer");
    assert_eq!(views.len(), 1);
    assert_eq!(w.fs.user_files().len(), 25);
    assert_converged(&w, &e);
}

/// Steps until idle or paused without moving the clock.
fn idle_here(w: &mut World, e: &mut Engine<MemStore>) -> Option<PauseReason> {
    for _ in 0..BOUND {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => {}
            StepOutcome::Paused(p) => return Some(p),
            StepOutcome::Idle { .. } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                match e.step(&mut w.env()).expect("no store failure") {
                    StepOutcome::Worked => {}
                    StepOutcome::Paused(p) => return Some(p),
                    StepOutcome::Idle { .. } => return None,
                }
            }
        }
    }
    panic!("not idle");
}

/// A count whose quiet day ran out between two readings of the slow
/// timer: ten files are removed twenty minutes after a reading; the
/// timer reads every hour; a day and ten minutes after the ten (the
/// timer's last reading found 23 h 40 min of quiet, its next is half an
/// hour away) the web removes 51 more. The old count has ended, the new
/// one is 51: one question. The person answers at once. The answer
/// must be taken: one question, and the 51 go.
#[test]
fn rc11_b3_the_answer_to_a_question_of_a_count_that_ran_out_is_taken() {
    let (mut w, mut e) = many(53_020, 200, World::config(VolumeRules::LINUX));
    let hour = i64::try_from(e.config().problem_retry_s).expect("small") * 1_000_000_000;
    // A reading of the timer, then twenty minutes, then the ten.
    w.clock.advance(hour + hour / 2);
    assert!(idle_here(&mut w, &mut e).is_none());
    w.clock.advance(hour / 3);
    for i in 0..10 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    e.notify(Event::RemoteHint);
    assert!(idle_here(&mut w, &mut e).is_none(), "ten ask nothing");
    let counted_at = w.clock.monotonic_ns();
    // The timer's next reading, and one every hour after it.
    w.clock.advance(hour - hour / 3);
    assert!(idle_here(&mut w, &mut e).is_none());
    for _ in 0..23 {
        w.clock.advance(hour);
        assert!(idle_here(&mut w, &mut e).is_none());
    }
    w.clock.advance(hour / 2);
    let quiet = w.clock.monotonic_ns() - counted_at;
    println!("RC11 B3 quiet for {} s", quiet / 1_000_000_000);
    for i in 10..61 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    e.notify(Event::RemoteHint);
    let mut asked = Vec::new();
    for _ in 0..6 {
        match idle_here(&mut w, &mut e) {
            Some(PauseReason::MassChange(v)) => {
                asked.push((v.token, v.items.iter().map(|i| i.count).sum::<u64>()));
                e.approve_mass_change(v.token);
            }
            Some(other) => panic!("{other:?}"),
            None => break,
        }
    }
    println!(
        "RC11 B3 questions {asked:?}; files on the disk {}",
        w.fs.user_files().len()
    );
    // The timer's next reading ends the count that ran out: how many
    // more answers the removals need after it.
    let mut after_timer = 0;
    if asked.len() > 1 {
        w.clock.advance(hour / 2 + 1);
        for _ in 0..6 {
            match idle_here(&mut w, &mut e) {
                Some(PauseReason::MassChange(v)) => {
                    after_timer += 1;
                    e.approve_mass_change(v.token);
                }
                Some(other) => panic!("{other:?}"),
                None => break,
            }
        }
        println!(
            "RC11 B3 after the timer's next reading: {after_timer} more answers; files on the disk {}",
            w.fs.user_files().len()
        );
    }
    assert_eq!(
        asked.first().map(|a| a.1),
        Some(51),
        "the scene's premise: the old count had run out"
    );
    assert_eq!(asked.len(), 1, "one question, answered once: {asked:?}");
    assert_eq!(w.fs.user_files().len(), 139);
}

/// MQ12 as the lead ruled it on the simulator's seed 20619: an approved
/// item whose place (the folder above it moved, too) or content changed
/// after the confirmation counts afresh. Sixty replaces are approved;
/// before they are carried out the web (a) renames the folder above
/// them, (b) replaces the same sixty again with other content, (c)
/// moves the sixty files into another folder. Each is a change the
/// person was not shown: the device asks before it replaces them.
#[test]
fn rc11_b4_an_approved_item_whose_place_or_content_changed_counts_afresh() {
    let mut went = Vec::new();
    for (case, when) in [
        ("folder above renamed", "after the answer"),
        ("content replaced again", "after the answer"),
        ("files moved to another folder", "after the answer"),
        ("folder above renamed", "before the answer"),
        ("content replaced again", "before the answer"),
        ("files moved to another folder", "before the answer"),
    ] {
        let (mut w, mut e, names) = many_in_d(53_030, 80);
        w.remote.client_mkdir(&["other"]);
        settle(&mut w, &mut e);
        for nm in &names[..60] {
            w.remote.client_write(&["d", nm.as_str()], b"replaced");
        }
        e.notify(Event::RemoteHint);
        let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
        if when == "after the answer" {
            e.approve_mass_change(v.token);
            let _ = e.step(&mut w.env()).expect("ok");
        }
        match case {
            "folder above renamed" => w.remote.client_move(&["d"], &["d2"]),
            "content replaced again" => {
                for nm in &names[..60] {
                    w.remote
                        .client_write(&["d", nm.as_str()], b"another content");
                }
            }
            _ => {
                for nm in &names[..60] {
                    w.remote
                        .client_move(&["d", nm.as_str()], &["other", nm.as_str()]);
                }
            }
        }
        e.notify(Event::RemoteHint);
        if when == "before the answer" {
            e.approve_mass_change(v.token);
        }
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let replaced =
            w.fs.user_files()
                .values()
                .filter(|b| b.as_slice() == b"replaced" || b.as_slice() == b"another content")
                .count();
        let asked = matches!(r, Settled::Paused(PauseReason::MassChange(_)));
        println!("RC11 B4 {case}, {when}: asked again {asked}; replaced on the disk {replaced}");
        if !asked {
            went.push(format!("{case}, {when}: {replaced} replaced"));
        }
    }
    assert!(
        went.is_empty(),
        "MQ12: went with the answer given for the items as they were shown: {went:?}"
    );
}

/// The engine is stopped and started on the same store.
fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok")
}

fn replaced(w: &World) -> usize {
    w.fs.user_files()
        .values()
        .filter(|b| b.as_slice() == b"replaced")
        .count()
}

/// A question, an answer and a stop in every order: nothing is replaced
/// before an answer is taken; a stop before the answer's pass asks
/// again; a stop at any step after it asks nothing more and replaces
/// exactly the sixty.
#[test]
fn rc11_b5_a_question_and_its_answer_across_a_restart() {
    let (mut w, mut e, names) = many_in_d(53_040, 80);
    for nm in &names[..60] {
        w.remote.client_write(&["d", nm.as_str()], b"replaced");
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("asks");
    let mut e = restart(e);
    let v2 = run_to_question(&mut w, &mut e).expect("asks again after a stop");
    assert_eq!(replaced(&w), 0);
    println!("RC11 B5 tokens {} {}", v.token, v2.token);
    e.approve_mass_change(v2.token);
    let mut e = restart(e);
    let v3 = run_to_question(&mut w, &mut e).expect("an answer lost with the stop asks again");
    assert_eq!(replaced(&w), 0);
    // A stop at every step after the answer.
    let mut stop = 0;
    loop {
        let (mut w, mut e, names) = many_in_d(53_040, 80);
        for nm in &names[..60] {
            w.remote.client_write(&["d", nm.as_str()], b"replaced");
        }
        e.notify(Event::RemoteHint);
        let v = run_to_question(&mut w, &mut e).expect("asks");
        e.approve_mass_change(v.token);
        let mut done = false;
        for _ in 0..stop {
            if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
                done = true;
                break;
            }
        }
        let mut e = restart(e);
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        if stop == 0 {
            assert!(
                matches!(r, Settled::Paused(_)),
                "stop before the pass: {r:?}"
            );
        } else {
            assert!(
                matches!(r, Settled::Idle { .. }),
                "a stop {stop} steps after the answer asked again: {r:?}"
            );
            assert_eq!(replaced(&w), 60, "stop at {stop}");
            assert_converged(&w, &e);
        }
        if done {
            break;
        }
        stop += if stop < 40 { 1 } else { 17 };
    }
    println!("RC11 B5 stops tried up to step {stop}");
    let _ = v3;
}

/// Two mounts. Home's question (55 replaces) stands when 55 replaces
/// arrive in a share: the answer is for home alone, the share's are
/// asked about before any is replaced; an old token answers nothing.
#[test]
fn rc11_b6_an_answer_for_one_mount_approves_nothing_of_another() {
    let (mut w, mut e) = setup(53_050, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    let names: Vec<String> = (0..80).map(|i| format!("f{i:03}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
        w.remote.client_write(&["Team", nm.as_str()], nm.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for nm in &names[..55] {
        w.remote.client_write(&["d", nm.as_str()], b"replaced");
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("home asks");
    assert_eq!(v.items.len(), 1);
    for nm in &names[..55] {
        w.remote.client_write(&["Team", nm.as_str()], b"replaced");
    }
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let v2 = run_to_question(&mut w, &mut e).expect("the share's replaces ask");
    let in_team =
        w.fs.user_files()
            .iter()
            .filter(|(p, b)| p.starts_with("Team/") && b.as_slice() == b"replaced")
            .count();
    println!(
        "RC11 B6 second question {:?}; replaced in the share before its answer {in_team}",
        v2.items
    );
    assert_eq!(
        in_team, 0,
        "R1: the share's files replaced before its question"
    );
    assert!(
        v2.items.iter().all(|i| i.mount.as_str() == "team:1"),
        "{v2:?}"
    );
    e.approve_mass_change(v.token);
    assert!(
        matches!(
            e.step(&mut w.env()).expect("ok"),
            StepOutcome::Paused(PauseReason::MassChange(_))
        ),
        "an old token answered the new question"
    );
    e.approve_mass_change(v2.token);
    settle(&mut w, &mut e);
    assert_eq!(replaced(&w), 110);
    assert_converged(&w, &e);
}

/// The answer covers what was shown and no more: 51 shown; before the
/// answer the web replaces 50 others. After the answer the 51 go and
/// the 50 (under the line) go; one more replace is the 51st since the
/// confirmation and asks.
#[test]
fn rc11_b7_what_arrives_while_the_question_stands_is_counted_after_the_answer() {
    let (mut w, mut e, names) = many_in_d(53_060, 200);
    for nm in &names[..51] {
        w.remote.client_write(&["d", nm.as_str()], b"replaced");
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("asks");
    for nm in &names[100..150] {
        w.remote.client_write(&["d", nm.as_str()], b"replaced");
    }
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_eq!(replaced(&w), 101);
    w.remote
        .client_write(&["d", names[199].as_str()], b"replaced");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!("RC11 B7 the 51st since the confirmation: {r:?}");
    assert!(
        matches!(r, Settled::Paused(PauseReason::MassChange(_))),
        "R1: 51 replaced since the confirmation that no question showed"
    );
    assert_eq!(replaced(&w), 101);
}

/// MQ12 on the device's side: sixty edits made here are shown and
/// approved (sixty replaces on Hearth); before they are sent the person
/// (a) edits the sixty again, (b) moves them into another folder, (c)
/// renames them. Each is a change of content or place after the
/// confirmation: counted afresh, asked about before more than the line
/// has been replaced on Hearth.
#[test]
fn rc11_b8_an_approved_upload_whose_content_or_place_changed_here_counts_afresh() {
    let mut went = Vec::new();
    for case in ["edited again", "moved to another folder", "renamed"] {
        let (mut w, mut e, names) = many_in_d(53_070, 80);
        w.remote.client_mkdir(&["other"]);
        settle(&mut w, &mut e);
        for nm in &names[..60] {
            w.fs.write(&["d", nm.as_str()], b"edited here");
        }
        d_changed(&mut e);
        let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
        assert!(
            v.items
                .iter()
                .all(|i| i.side == crate::observe::Side::Remote),
            "{v:?}"
        );
        e.approve_mass_change(v.token);
        let _ = e.step(&mut w.env()).expect("ok");
        for nm in &names[..60] {
            match case {
                "edited again" => w.fs.write(&["d", nm.as_str()], b"edited here once more"),
                "moved to another folder" => {
                    if w.fs.exists(&["d", nm.as_str()]) {
                        w.fs.rename(&["d", nm.as_str()], &["other", nm.as_str()]);
                    }
                }
                _ => {
                    let to = format!("r-{nm}");
                    w.fs.rename(&["d", nm.as_str()], &["d", to.as_str()]);
                }
            }
        }
        d_changed(&mut e);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["other"])));
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let on_hearth = w
            .remote
            .files()
            .values()
            .filter(|b| b.starts_with(b"edited here"))
            .count();
        let asked = matches!(r, Settled::Paused(PauseReason::MassChange(_)));
        println!("RC11 B8 {case}: asked again {asked}; replaced on Hearth {on_hearth}");
        if !asked || on_hearth > 50 {
            went.push(format!(
                "{case}: asked {asked}, {on_hearth} replaced on Hearth"
            ));
        }
    }
    assert!(
        went.is_empty(),
        "MQ12: went with the answer given for the items as they were shown: {went:?}"
    );
}

// ----- C: a move refused 403 (R18, R46; 92e1ce7) -----

/// A device that synced the share `Team` (every right) with `f.txt`.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    w.remote.client_write(&["home.txt"], b"h");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The person moves a file out of a share into home. (a) Hearth refuses
/// once though the rights are there: one read of the mounts, sent
/// again, taken. (b) The share lost the right to delete, unknown to
/// the device: one move, one read, undone (R18). (c) As (b), and the
/// person has made a new file at the old name meanwhile: nothing is
/// overwritten, both contents are kept, the move is listed, and three
/// hours bring no further request.
#[test]
fn rc11_c1_a_move_out_of_a_share_refused_for_rights() {
    for case in ["refused once", "rights gone", "rights gone, old name taken"] {
        let (mut w, mut e) = share(53_100);
        w.fs.rename(&["Team", "f.txt"], &["moved.txt"]);
        match case {
            "refused once" => refuse(&mut w, "move"),
            _ => w.remote.mount_mut("team:1").perms = 1,
        }
        if case == "rights gone, old name taken" {
            w.fs.write(&["Team", "f.txt"], b"new at the old name");
        }
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::FolderChanged(LocalPath::root()));
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            let _ = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        }
        println!(
            "RC11 C1 {case}: {r:?}; moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert!(matches!(r, Settled::Idle { .. }), "{case}: {r:?}");
        assert_nothing_lost(&w, &[b"c1", b"h"]);
        match case {
            "refused once" => {
                assert_eq!(sent(&w, from, "move"), 2, "{case}");
                assert_eq!(sent(&w, from, "mounts"), 1, "{case}");
                assert_eq!(
                    w.remote.read_path(&["moved.txt"]).as_deref(),
                    Some(&b"c1"[..])
                );
                assert_empty(&listed(&e));
                assert_converged(&w, &e);
            }
            "rights gone" => {
                assert_eq!(sent(&w, from, "move"), 1, "{case}");
                assert!(sent(&w, from, "mounts") <= 2, "{case}");
                assert!(w.fs.exists(&["Team", "f.txt"]), "{case}: undone (R18)");
                assert!(!w.fs.exists(&["moved.txt"]), "{case}");
                assert_eq!(
                    w.remote.read_path(&["Team", "f.txt"]).as_deref(),
                    Some(&b"c1"[..])
                );
                assert!(
                    w.remote.read_path(&["moved.txt"]).is_none(),
                    "{case}: nothing of the share entered home"
                );
                assert_empty(&listed(&e));
            }
            _ => {
                assert_eq!(sent(&w, from, "move"), 1, "{case}");
                assert_nothing_lost(&w, &[b"new at the old name"]);
                assert_eq!(
                    w.remote.read_path(&["Team", "f.txt"]).as_deref(),
                    Some(&b"c1"[..])
                );
                assert!(
                    w.remote.read_path(&["moved.txt"]).is_none(),
                    "{case}: nothing of the share entered home"
                );
                assert!(!listed(&e).is_empty(), "{case}: apart and nothing listed");
            }
        }
    }
}

/// What the note of a first refusal leaves behind when the change it
/// was for goes away before it is sent again. The person renames (or
/// edits) a file; Hearth refuses once, the mounts are read and confirm
/// the rights; before the second try the person puts the file back as
/// it was. Days later the person makes the same kind of change, and
/// Hearth refuses once again (rights taken and given back). That is a
/// FIRST refusal since the rights were confirmed: one read of the
/// mounts, sent again, taken (the lead's ruling on R18 and R46).
#[test]
fn rc11_c2_a_refusal_noted_for_a_change_that_went_away() {
    let mut bad = Vec::new();
    for case in ["rename", "edit"] {
        let (mut w, mut e) = share(53_110);
        let request = if case == "rename" {
            "move"
        } else {
            "replace_content"
        };
        if case == "rename" {
            w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        } else {
            w.fs.write(&["Team", "f.txt"], b"edit one");
        }
        refuse(&mut w, request);
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        for _ in 0..BOUND {
            if sent(&w, from, "mounts") > 0 {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(sent(&w, from, request), 1, "{case}: refused once");
        assert_eq!(sent(&w, from, "mounts"), 1, "{case}: the mounts read");
        // The person puts it back before the second try.
        if case == "rename" {
            w.fs.rename(&["Team", "g.txt"], &["Team", "f.txt"]);
        } else {
            w.fs.write(&["Team", "f.txt"], b"c1");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        let second = sent(&w, from, request);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        // Days later.
        for _ in 0..48 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        if case == "rename" {
            w.fs.rename(&["Team", "f.txt"], &["Team", "h.txt"]);
        } else {
            w.fs.write(&["Team", "f.txt"], b"edit two");
        }
        refuse(&mut w, request);
        let from2 = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        let on_hearth = if case == "rename" {
            w.remote.read_path(&["Team", "h.txt"]).is_some()
        } else {
            w.remote.read_path(&["Team", "f.txt"]).as_deref() == Some(&b"edit two"[..])
        };
        println!(
            "RC11 C2 {case}: sent in the first round {second}; days later: {request} {} mounts {}; on Hearth {on_hearth}; disk {:?}; listed {:?}",
            sent(&w, from2, request),
            sent(&w, from2, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        if !(on_hearth && listed(&e).is_empty() && sent(&w, from2, "mounts") == 1) {
            bad.push(format!(
                "{case}: on Hearth {on_hearth}, mounts read {}, listed {:?}, disk {:?}",
                sent(&w, from2, "mounts"),
                listed(&e),
                w.fs.user_files().keys().collect::<Vec<_>>()
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a first refusal judged as a second: {bad:?}"
    );
}

/// What `refused_moves` leaves behind. (a) A move out of a share that
/// lost its rights cannot be undone (the old name is taken): listed.
/// Then the share gives every right again and the device hears of it:
/// the move is sent, nothing stays listed. (b) A rename refused twice
/// against the rights held is to be undone (R18); the person renames
/// the file back by hand before the engine does. Days later the person
/// renames it again and Hearth refuses nothing: the rename is sent.
#[test]
// The review's three cases are told as one scene, each a block.
#[allow(clippy::too_many_lines)]
fn rc11_c4_a_move_once_refused_is_sent_when_nothing_refuses_it_any_more() {
    let mut bad = Vec::new();
    // (a)
    {
        let (mut w, mut e) = share(53_130);
        w.fs.rename(&["Team", "f.txt"], &["moved.txt"]);
        w.remote.mount_mut("team:1").perms = 1;
        w.fs.write(&["Team", "f.txt"], b"new at the old name");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        println!("RC11 C4a listed while read-only: {:?}", listed(&e));
        assert_ne!(listed(&e), [], "listed while read-only");
        w.remote.mount_mut("team:1").perms = 31;
        let from = w.remote.log.len();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        println!(
            "RC11 C4a rights back: moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert!(sent(&w, from, "mounts") >= 1, "the device read the mounts");
        assert_nothing_lost(&w, &[b"c1", b"new at the old name"]);
        if !(listed(&e).is_empty()
            && w.remote.read_path(&["moved.txt"]).as_deref() == Some(&b"c1"[..]))
        {
            bad.push(format!(
                "(a) rights back, still listed {:?}, hearth {:?}",
                listed(&e),
                w.remote.files().keys().collect::<Vec<_>>()
            ));
        }
    }
    // (b)
    {
        let (mut w, mut e) = share(53_131);
        w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        refuse(&mut w, "move");
        refuse(&mut w, "move");
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        for _ in 0..BOUND {
            if sent(&w, from, "move") == 2 {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(sent(&w, from, "move"), 2, "refused twice");
        if w.fs.exists(&["Team", "g.txt"]) {
            w.fs.rename(&["Team", "g.txt"], &["Team", "f.txt"]);
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        for _ in 0..48 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        w.fs.rename(&["Team", "f.txt"], &["Team", "h.txt"]);
        let from2 = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        println!(
            "RC11 C4b days later, nothing refused: moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from2, "move"),
            sent(&w, from2, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        if w.remote.read_path(&["Team", "h.txt"]).is_none() {
            bad.push(format!(
                "(b) the rename was undone with {} requests, disk {:?}",
                sent(&w, from2, "move"),
                w.fs.user_files().keys().collect::<Vec<_>>()
            ));
        }
    }
    // (c) As (a), but the device hears that the share lost its rights
    // after the move was planned and before its step (the refusal the
    // rights held explain). The old name is taken: listed. Then the
    // rights come back.
    {
        let (mut w, mut e) = share(53_132);
        w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        let planned = |e: &Engine<MemStore>| {
            e.observe()
                .expect("observable")
                .ops
                .iter()
                .any(|o| o.kind == crate::tree::OpKind::MoveRemote)
        };
        for _ in 0..BOUND {
            if planned(&e) {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert!(planned(&e), "the rename is planned");
        w.remote.mount_mut("team:1").perms = 1;
        w.fs.write(&["Team", "f.txt"], b"new at the old name");
        let from = w.remote.log.len();
        e.wait_remote(&mut w.env(), 0).expect("no store failure");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        println!(
            "RC11 C4c read-only: moves {} mounts {}; disk {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        w.remote.mount_mut("team:1").perms = 31;
        let from = w.remote.log.len();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        println!(
            "RC11 C4c rights back: moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert_nothing_lost(&w, &[b"c1", b"new at the old name"]);
        if !(listed(&e).is_empty()
            && w.remote.read_path(&["Team", "g.txt"]).as_deref() == Some(&b"c1"[..]))
        {
            bad.push(format!(
                "(c) rights back, listed {:?}, hearth {:?}",
                listed(&e),
                w.remote.files().keys().collect::<Vec<_>>()
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a refusal of the past decides a move of today: {bad:?}"
    );
}

/// A stop at every step of the round "rename refused once, mounts read,
/// sent again", and of "refused twice, undone": each ends with the two
/// sides equal, nothing listed, the content kept, and at most three
/// moves sent in all.
#[test]
fn rc11_c3_a_stop_at_every_step_of_a_refused_rename() {
    for refusals in [1usize, 2] {
        let mut k = 0;
        loop {
            let (mut w, mut e) = share(53_120);
            w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
            for _ in 0..refusals {
                refuse(&mut w, "move");
            }
            let from = w.remote.log.len();
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
            let mut done = false;
            for _ in 0..k {
                if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
                    done = true;
                    break;
                }
            }
            let mut e = restart(e);
            settle(&mut w, &mut e);
            for _ in 0..2 {
                w.clock.advance(3_600_000_000_000);
                settle(&mut w, &mut e);
            }
            assert_nothing_lost(&w, &[b"c1", b"h"]);
            assert_converged(&w, &e);
            assert_empty(&listed(&e));
            assert!(
                sent(&w, from, "move") <= 3,
                "{refusals} refusals, stop at {k}: {} moves",
                sent(&w, from, "move")
            );
            assert!(
                w.fs.exists(&["Team", "g.txt"]) != w.fs.exists(&["Team", "f.txt"]),
                "{refusals} refusals, stop at {k}: {:?}",
                w.fs.user_files().keys().collect::<Vec<_>>()
            );
            if done {
                break;
            }
            k += 1;
        }
        println!("RC11 C3 {refusals} refusals: stops at steps 0..={k}");
    }
}

// ----- D: the name clash of a file brought back (R42; 92e1ce7) -----

/// The fourth review's A3 world (`Team` holds `f4.txt`; the person
/// deletes `Team (2)/f4.txt`, which the web moves into `Team` under a
/// name the volume cannot hold): listed `name_clash`. Then the holder
/// of the name goes (the web deletes it, or renames it; or the share
/// gives every right and the person deletes it here). The clash must
/// end: the file comes back under the name it had (or, with the right
/// to delete, the person's first delete goes to Hearth), and no clash
/// stays listed.
#[test]
fn rc11_d1_the_clash_of_a_file_brought_back_ends_when_the_holder_goes() {
    for how in ["deleted on the web", "renamed on the web", "deleted here"] {
        let (mut w, mut e) = setup(53_200, VolumeRules::WINDOWS);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote
            .add_mount("team:2", "share", "team:2", "Team (2)", "bob");
        w.remote.client_write(&["Team", "f4.txt"], b"other");
        w.remote.client_write(&["Team (2)", "f4.txt"], b"c2");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.remote.mount_mut("team:1").perms = 5;
        w.remote.mount_mut("team:1").trash = false;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.remove(&["Team (2)", "f4.txt"]);
        w.remote
            .client_move(&["Team (2)", "f4.txt"], &["Team", "time 10:30"]);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        println!("RC11 D1 {how}: clash {:?}", listed(&e));
        assert_eq!(
            listed(&e),
            [(ProblemKind::NameClash, "Team/time 10:30".to_owned())],
            "{how}"
        );
        match how {
            "deleted on the web" => w.remote.client_delete(&["Team", "f4.txt"]),
            "renamed on the web" => w
                .remote
                .client_move(&["Team", "f4.txt"], &["Team", "g4.txt"]),
            _ => {
                w.remote.mount_mut("team:1").perms = 31;
                e.notify(Event::RemoteHint);
                settle(&mut w, &mut e);
                w.fs.remove(&["Team", "f4.txt"]);
            }
        }
        e.notify(Event::RemoteHint);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        for _ in 0..2 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        println!(
            "RC11 D1 {how}: after: disk {:?}; hearth {:?}; listed {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert!(
            listed(&e)
                .iter()
                .all(|(k, _)| *k != ProblemKind::NameClash && *k != ProblemKind::Stuck),
            "{how}: the clash stays though the name is free: {:?}",
            listed(&e)
        );
        if how == "deleted here" {
            // With the right to delete given, the person's two deletes
            // (of the file, at the start, and of the holder) both go to
            // Hearth: nothing is left on either side, nothing listed.
            assert_empty(&listed(&e));
            assert_converged(&w, &e);
        } else {
            assert_nothing_lost(&w, &[b"c2"]);
            assert_eq!(
                w.fs.read_file(&["Team", "f4.txt"]).as_deref(),
                Some(&b"c2"[..]),
                "{how}: the file is not back under the name it had"
            );
        }
    }
}
