//! Scenes of the seventh review (docs/reviews/2026-12-05-core-fixes-7.md),
//! run as `crates/core/src/tests/rc13_probes.rs` (with `mod rc13_probes;`
//! in `tests.rs`) at 6f067cd. Each asserts the end the plan, the rulings
//! and the guard's written invariants (docs/core-design.md, "The guards
//! around a pass", points 1 to 6) give, and prints what it found
//! (`RC13 ...`; run with `--nocapture --test-threads=1`). A scene that
//! fails is a finding of the review; the review's text says which fail.

use super::e54_e61::{many_in_d, run_to_question};
use super::*;
use crate::config::Config;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{ProblemKind, Side};

const HOUR: i64 = 3_600_000_000_000;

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

fn changed(e: &mut Engine<MemStore>, folder: &[&str]) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(folder)));
    e.notify(Event::FolderChanged(LocalPath::root()));
}

/// The engine again on the same store with other settings.
fn with_cfg(e: Engine<MemStore>, f: impl FnOnce(&mut Config)) -> Engine<MemStore> {
    let mut cfg = World::config(VolumeRules::LINUX);
    f(&mut cfg);
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

/// Steps until idle (twice in a row, a wait between) or paused, never
/// panicking and never moving the clock past the hour.
fn run_for(w: &mut World, e: &mut Engine<MemStore>, max: usize) -> Option<PauseReason> {
    let mut idle = 0;
    for _ in 0..max {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => idle = 0,
            StepOutcome::Paused(p) => return Some(p),
            StepOutcome::Idle { wake_at } => {
                idle += 1;
                if idle > 3 {
                    return None;
                }
                e.wait_remote(&mut w.env(), 0).expect("ok");
                if let Some(t) = wake_at {
                    use crate::env::Clock;
                    let now = w.clock.now_ns();
                    if t > now && t - now <= HOUR {
                        w.clock.set(t);
                    }
                }
            }
        }
    }
    None
}

fn in_folder(w: &World, folder: &str) -> usize {
    let prefix = format!("{folder}/");
    w.fs.user_files()
        .keys()
        .filter(|p| p.starts_with(&prefix))
        .count()
}

fn on_hearth(w: &World, folder: &str) -> usize {
    let prefix = format!("{folder}/");
    w.remote
        .files()
        .keys()
        .filter(|p| p.starts_with(&prefix))
        .count()
}

fn question(p: Option<PauseReason>) -> Option<crate::observe::MassChangeView> {
    match p {
        Some(PauseReason::MassChange(v)) => Some(v),
        Some(other) => panic!("paused for {other:?}"),
        None => None,
    }
}

/// Hearth is not reached (every request lost before it arrives) until
/// the queue is cleared. (A first version refused deletes 503 alone; the
/// engine's retries used the queue up within the hours and the deletes
/// went through: scenes1.log. This form is the property's `Unreached`.)
fn deletes_refused(w: &mut World) {
    for _ in 0..200_000 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
}

// ----- Q: the quiet day against what is carried out -----

/// The property's shrunk case at 20,000 cases, made deterministic with
/// the recommended thresholds. 200 files; the person removes 50 (not over
/// 50: no question); Hearth takes no delete for 23 hours, so the 50 are
/// carried out on Hearth only then. Two hours later the person removes 50
/// more. On Hearth 100 of the 200 files go within about two hours, with
/// no question: the count of the first 50 ran out a day after it was
/// planned, an hour after they were carried out. R1: "between two
/// confirmations, an engine that is not paused never removes or replaces
/// more than that"; "a sudden mass change arrives within minutes and is
/// still caught".
#[test]
fn rc13_q1_a_count_runs_out_while_its_removals_wait_in_the_journal() {
    let (mut w, mut e, names) = many_in_d(63_000, 200);
    deletes_refused(&mut w);
    for nm in &names[..50] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    changed(&mut e, &["d"]);
    assert!(
        question(run_for(&mut w, &mut e, 5_000)).is_none(),
        "50 do not ask"
    );
    for _ in 0..23 {
        w.clock.advance(HOUR);
        assert!(question(run_for(&mut w, &mut e, 5_000)).is_none());
    }
    let held = on_hearth(&w, "d");
    w.remote.faults.clear();
    let mut waited = 0;
    while on_hearth(&w, "d") > 150 && waited < 12 {
        w.clock.advance(HOUR / 6);
        waited += 1;
        assert!(question(run_for(&mut w, &mut e, 5_000)).is_none());
    }
    let after_first = on_hearth(&w, "d");
    // An hour later: the count's quiet day (from its plan) has run out.
    w.clock.advance(HOUR);
    assert!(question(run_for(&mut w, &mut e, 5_000)).is_none());
    for nm in &names[50..100] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    changed(&mut e, &["d"]);
    let asked = question(run_for(&mut w, &mut e, 5_000));
    println!(
        "RC13 Q1 on Hearth while unreachable: {held}; carried out {waited}0 minutes after Hearth came back: {after_first}; \
         after 50 more an hour later: {} (asked: {}); counts {:?}",
        on_hearth(&w, "d"),
        asked.is_some(),
        e.store().mass_counts()
    );
    assert_eq!(held, 200, "nothing deleted while Hearth refused");
    assert_eq!(after_first, 150);
    assert!(
        asked.is_some(),
        "R1: {} of 200 files removed on Hearth within two hours with no question",
        200 - on_hearth(&w, "d")
    );
}

/// Point 6 for the approvals: "A count ends after `mass_change_quiet_s` ...
/// with all its marks, approved ones included". 80 files; the person
/// removes 60; the device asks; the person answers. The operations
/// budget is 8, and Hearth takes no delete for three days. Three days
/// after the answer, with no counted change since, the count and its
/// approvals have ended: the 52 removals not yet journaled are counted
/// afresh and asked about (60 of 80 is over both lines).
#[test]
fn rc13_q2_an_approval_outlives_a_quiet_day_while_its_items_wait() {
    let (mut w, e, names) = many_in_d(63_010, 80);
    let mut e = with_cfg(e, |c| c.max_ops_in_flight = 8);
    for nm in &names[..60] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    changed(&mut e, &["d"]);
    let v = question(run_for(&mut w, &mut e, 5_000)).expect("sixty of eighty ask");
    deletes_refused(&mut w);
    e.approve_mass_change(v.token);
    // Adopted with one change: the review's form asked for no question
    // while Hearth was not reached and one when it came back. The approval
    // ends with its count's quiet day (the lead's ruling), so the question
    // may come as soon as that day is over, Hearth still not reached; what
    // is asked is that one comes before any of the sixty goes.
    let mut asked = question(run_for(&mut w, &mut e, 5_000));
    let mut hours = 0;
    while asked.is_none() && hours < 72 {
        w.clock.advance(HOUR);
        hours += 1;
        asked = question(run_for(&mut w, &mut e, 5_000));
    }
    let held = on_hearth(&w, "d");
    let counts = e.store().mass_counts().expect("ok");
    w.remote.faults.clear();
    for _ in 0..12 {
        if asked.is_some() || on_hearth(&w, "d") == 20 {
            break;
        }
        w.clock.advance(HOUR / 6);
        asked = question(run_for(&mut w, &mut e, 20_000));
    }
    println!(
        "RC13 Q2 asked after {hours} hours; on Hearth then: {held}; counts then {counts:?}; \
         at the end: asked {} with {} on Hearth",
        asked.is_some(),
        on_hearth(&w, "d")
    );
    assert_eq!(held, 80);
    assert!(
        asked.is_some(),
        "point 6: approvals of a count quiet for three days carried {} removals",
        80 - on_hearth(&w, "d")
    );
    assert_eq!(on_hearth(&w, "d"), 80, "asked before any of the sixty went");
}

/// Point 6 on the clock: a count of 45 removals (under 50) carried out;
/// then the wall clock jumps three days ahead (a), the machine is off for
/// three days and boots (b), or 25 hours of elapsed time pass (c,
/// control). Then 10 more removals. (a) and (b) are not a quiet day of
/// the machine's running time: the count goes on, 55 of 80, and asks.
/// (c) is: the count ended, 10 do not ask.
#[test]
fn rc13_q3_the_quiet_day_is_running_time_alone() {
    let mut bad = Vec::new();
    for case in ["wall jump", "reboot", "elapsed (control)"] {
        let (mut w, mut e, names) = many_in_d(63_020, 80);
        for nm in &names[..45] {
            w.remote.client_delete(&["d", nm.as_str()]);
        }
        e.notify(Event::RemoteHint);
        assert!(run_to_question(&mut w, &mut e).is_none());
        assert_eq!(in_folder(&w, "d"), 35);
        match case {
            "wall jump" => {
                use crate::env::Clock;
                w.clock.jump_wall(w.clock.now_ns() + 72 * HOUR);
            }
            "reboot" => {
                w.clock.reboot(72 * HOUR);
                e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
            }
            _ => w.clock.advance(25 * HOUR),
        }
        let _ = run_for(&mut w, &mut e, 5_000);
        for nm in &names[45..55] {
            w.remote.client_delete(&["d", nm.as_str()]);
        }
        e.notify(Event::RemoteHint);
        let asked = run_to_question(&mut w, &mut e);
        println!(
            "RC13 Q3 {case}: asked {} ({:?}); files on the disk {}",
            asked.is_some(),
            asked.as_ref().map(|v| v
                .items
                .iter()
                .map(|i| (i.count, i.total))
                .collect::<Vec<_>>()),
            in_folder(&w, "d")
        );
        let want = case != "elapsed (control)";
        if asked.is_some() != want {
            bad.push(format!("{case}: asked {}", asked.is_some()));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

// ----- M: mounts -----

/// Three mounts, both sides at once. Home's `d`, the shares `Team` and
/// `Lab`, 200 files each. In each the web removes 45 and the person
/// removes 45 others: under the absolute line on every mount and side, no
/// question. Then the web removes 10 more of Lab: Lab's local count is
/// 55, over 50, and over a quarter of the 110 files Lab keeps (with the 45
/// it took, a line of 155): the device asks before the first of the ten.
#[test]
fn rc13_m1_three_mounts_both_sides_at_once() {
    let (mut w, mut e) = setup(63_100, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.add_mount("lab:1", "share", "lab:1", "Lab", "ada");
    for f in ["d", "Team", "Lab"] {
        for i in 0..200 {
            w.remote
                .client_write(&[f, &format!("f{i:03}.txt")], format!("{f} {i}").as_bytes());
        }
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for f in ["d", "Team", "Lab"] {
        for i in 0..45 {
            w.remote.client_delete(&[f, &format!("f{i:03}.txt")]);
        }
        for i in 100..145 {
            w.fs.remove(&[f, &format!("f{i:03}.txt")]);
        }
        changed(&mut e, &[f]);
    }
    e.notify(Event::RemoteHint);
    let first = run_to_question(&mut w, &mut e);
    let after_first: Vec<_> = ["d", "Team", "Lab"]
        .iter()
        .map(|f| (in_folder(&w, f), on_hearth(&w, f)))
        .collect();
    for i in 45..55 {
        w.remote.client_delete(&["Lab", &format!("f{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let second = run_to_question(&mut w, &mut e);
    println!(
        "RC13 M1 first: asked {:?}; (disk, Hearth) per mount {after_first:?}; ten more of Lab: asked {:?}; Lab on the disk {}",
        first.as_ref().map(|v| &v.items),
        second.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.mount.clone(), i.side, i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "Lab")
    );
    assert!(first.is_none());
    assert_eq!(after_first, vec![(110, 110); 3]);
    let v = second.expect("R1: 55 of Lab's 110 asks");
    assert!(
        v.items
            .iter()
            .any(|i| i.mount.0 == "lab:1" && i.side == Side::Local && i.count == 55)
    );
    assert_eq!(
        in_folder(&w, "Lab"),
        110,
        "nothing of the ten removed before the question"
    );
}

/// A move between mounts and a removal, seen by the device at once. Home's
/// `d` has 80 files, the share `Team` 400. The web moves 60 of d's files
/// into Team and removes them there before the device reads the feed. On
/// the device 60 of d's 80 files go: home's synced tree held them, and
/// 60 of 80 is over both lines. Counted as Team's (60 of 460), they would
/// go with no question.
#[test]
fn rc13_m2_moved_into_another_mount_and_removed_there_before_the_device_looked() {
    let (mut w, mut e) = setup(63_110, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..80 {
        w.remote
            .client_write(&["d", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..400 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for i in 0..60 {
        let name = format!("h{i:03}.txt");
        w.remote.client_move(&["d", &name], &["Team", &name]);
        w.remote.client_delete(&["Team", &name]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC13 M2 asked {:?}; d on the disk {}",
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.mount.clone(), i.side, i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "d")
    );
    assert!(
        asked.is_some(),
        "R1: {} of d's 80 files removed with no question",
        80 - in_folder(&w, "d")
    );
    assert_eq!(in_folder(&w, "d"), 80);
}

/// A share leaves and comes back in the middle of a count. Team has 100
/// files; the web removes 45 (under 50, carried out); the share leaves
/// and returns; the web removes 10 more. Since the last answer 55 of the
/// share's files went: over 50 and over a quarter of what it holds.
#[test]
fn rc13_m3_a_share_leaves_and_returns_mid_count() {
    let (mut w, mut e) = setup(63_120, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..100 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    settle(&mut w, &mut e);
    for i in 0..45 {
        w.remote.client_delete(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    assert!(run_to_question(&mut w, &mut e).is_none());
    let at = w
        .remote
        .mounts
        .iter()
        .position(|m| m.path == "Team")
        .expect("the share");
    let away = w.remote.mounts.remove(at);
    e.notify(Event::RemoteHint);
    let gone = question(run_for(&mut w, &mut e, 5_000));
    let while_away = in_folder(&w, "Team");
    w.remote.mounts.push(away);
    e.notify(Event::RemoteHint);
    let back = question(run_for(&mut w, &mut e, 5_000));
    let counts_back = e.store().mass_counts().expect("ok");
    for i in 45..55 {
        w.remote.client_delete(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC13 M3 asked while away {:?}, at the return {:?}; Team on the disk while away {while_away}; \
         counts at the return {counts_back:?}; ten more: asked {:?}; Team on the disk {}",
        gone.map(|v| v.items),
        back.map(|v| v.items),
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "Team")
    );
    assert!(
        asked.is_some(),
        "R1: 55 of the share's 100 files with no question"
    );
}

// ----- K: kinds of change -----

/// Retyped items: the web replaces 60 of 80 files by folders of the same
/// names. 60 removals of files on the device: asked before the first.
#[test]
fn rc13_k1_files_retyped_to_folders_on_the_web() {
    let (mut w, mut e, names) = many_in_d(63_200, 80);
    for nm in &names[..60] {
        w.remote.client_delete(&["d", nm.as_str()]);
        w.remote.client_mkdir(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC13 K1 asked {:?}; files on the disk {}",
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "d")
    );
    assert!(asked.is_some());
    assert_eq!(in_folder(&w, "d"), 80);
}

/// Conflict copies are no removal: the person edits 60 of 80 files and the
/// web replaces the same 60. Every version is kept (as conflict copies),
/// nothing is counted, no question.
#[test]
fn rc13_k2_conflict_copies_are_not_counted() {
    let (mut w, mut e, names) = many_in_d(63_210, 80);
    for nm in &names[..60] {
        w.fs.write(&["d", nm.as_str()], format!("dev {nm}").as_bytes());
        w.remote
            .client_write(&["d", nm.as_str()], format!("web {nm}").as_bytes());
    }
    changed(&mut e, &["d"]);
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!("RC13 K2 asked {:?}", asked.as_ref().map(|v| &v.items));
    assert!(asked.is_none());
    settle(&mut w, &mut e);
    let disk = w.fs.user_files();
    for nm in &names[..60] {
        for c in [format!("dev {nm}"), format!("web {nm}")] {
            assert!(disk.values().any(|v| v == c.as_bytes()), "{c} kept");
        }
    }
}

/// A folder with 300 files removed by the person as one folder, in a
/// mount of 1,000 files: one delete of the folder on Hearth, counted as
/// its 300 files, asked before it is sent. Answered: sent once. Then the
/// variant where, after the answer and before the delete is sent, the
/// person puts 100 of the files back: those stay on both sides.
#[test]
fn rc13_k3_a_folder_of_hundreds_removed_as_one() {
    let mut bad = Vec::new();
    for put_back in [false, true] {
        let (mut w, mut e) = setup(63_220, VolumeRules::LINUX);
        for i in 0..700 {
            w.remote
                .client_write(&["d", &format!("f{i:03}.txt")], format!("f {i}").as_bytes());
        }
        for i in 0..300 {
            w.remote.client_write(
                &["d", "big", &format!("b{i:03}.txt")],
                format!("b {i}").as_bytes(),
            );
        }
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let before = w.remote.log.len();
        w.fs.remove(&["d", "big"]);
        changed(&mut e, &["d"]);
        let v = question(run_for(&mut w, &mut e, 5_000));
        let sent_before = sent(&w, before, "delete_folder") + sent(&w, before, "delete_file");
        let Some(v) = v else {
            bad.push(format!("put back {put_back}: no question"));
            continue;
        };
        if put_back {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "delete_folder".into(),
                503,
                "unavailable".into(),
            ));
        }
        e.approve_mass_change(v.token);
        let _ = run_for(&mut w, &mut e, 50);
        if put_back {
            for i in 0..100 {
                w.fs.write(
                    &["d", "big", &format!("b{i:03}.txt")],
                    format!("b {i}").as_bytes(),
                );
            }
            changed(&mut e, &["d", "big"]);
        }
        let again = question(run_for(&mut w, &mut e, 20_000));
        if let Some(v2) = &again {
            e.approve_mass_change(v2.token);
            let _ = run_for(&mut w, &mut e, 20_000);
        }
        println!(
            "RC13 K3 put back {put_back}: asked {:?}; deletes before the answer {sent_before}; asked again {:?}; \
             big on Hearth {}, on the disk {}",
            v.items
                .iter()
                .map(|i| (i.side, i.count, i.total))
                .collect::<Vec<_>>(),
            again.as_ref().map(|v| v
                .items
                .iter()
                .map(|i| (i.side, i.count, i.total))
                .collect::<Vec<_>>()),
            on_hearth(&w, "d/big"),
            in_folder(&w, "d/big")
        );
        if sent_before != 0 {
            bad.push(format!(
                "put back {put_back}: {sent_before} deletes before the answer"
            ));
        }
        let want = if put_back { 100 } else { 0 };
        if on_hearth(&w, "d/big") != want || in_folder(&w, "d/big") != want {
            bad.push(format!(
                "put back {put_back}: Hearth {} disk {}",
                on_hearth(&w, "d/big"),
                in_folder(&w, "d/big")
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

// ----- S: stops after an answer -----

/// A stop at every step after the answer (a power cut of the disk with
/// it). 60 of 80 removed on the web, asked, answered. Whatever the step
/// of the stop: no more than the 60 go, and once the answer is in the
/// store (an approved item there), it is not asked again.
#[test]
fn rc13_s1_a_stop_at_every_step_after_the_answer() {
    let fresh = || {
        let (mut w, mut e, names) = many_in_d(63_300, 80);
        for nm in &names[..60] {
            w.remote.client_delete(&["d", nm.as_str()]);
        }
        e.notify(Event::RemoteHint);
        let v = run_to_question(&mut w, &mut e).expect("asks");
        e.approve_mass_change(v.token);
        (w, e)
    };
    let (mut w, mut e) = fresh();
    let mut total = 0;
    while e.step(&mut w.env()).expect("ok") == StepOutcome::Worked {
        total += 1;
    }
    let mut bad = Vec::new();
    let mut asked_after_lost_answer = 0;
    for k in 0..=total {
        let (mut w, mut e) = fresh();
        for _ in 0..k {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        let committed = e.store().mounts().expect("ok").iter().any(|m| {
            !e.store()
                .mass_approved_nodes(&m.id, Side::Local)
                .expect("ok")
                .is_empty()
        });
        let store = e.into_store();
        w.fs.power_cut();
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        let again = run_to_question(&mut w, &mut e);
        if let Some(v) = again {
            if committed {
                bad.push(format!(
                    "stop after step {k}: asked again with the answer stored: {:?}",
                    v.items
                ));
            } else {
                asked_after_lost_answer += 1;
            }
            e.approve_mass_change(v.token);
            let _ = run_to_question(&mut w, &mut e);
        }
        if in_folder(&w, "d") != 20 {
            bad.push(format!(
                "stop after step {k}: {} on the disk",
                in_folder(&w, "d")
            ));
        }
    }
    println!(
        "RC13 S1 steps {total}; asked again where the answer was not yet stored: {asked_after_lost_answer}; bad {bad:?}"
    );
    assert!(bad.is_empty(), "{bad:?}");
}

// ----- N: the rulings N5, N6 -----

/// N5 by its own text: a single move's first refusal against the rights
/// held gets a read of the mounts and a second try; another move is
/// another change, with its own first try. A circle's note is of its
/// kind alone. The person swaps x and y; Hearth refuses once; the device
/// reads the mounts. Before it sends the circle again the person swaps y
/// and f as well (now a circle of three, another change). Hearth refuses
/// that circle once (a passing refusal). Ruled: its first refusal, a read
/// and a second try, which Hearth takes. Read as the note of the first
/// circle, it is undone at once by R18.
#[test]
fn rc13_n5_another_circle_after_a_first_refusal_has_its_own_first_try() {
    let (mut w, mut e) = setup(63_400, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"F");
    w.remote.client_write(&["Team", "x.txt"], b"X");
    w.remote.client_write(&["Team", "y.txt"], b"Y");
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "x.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "y.txt"], &["Team", "x.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "y.txt"]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "move".into(),
        403,
        "no_permission".into(),
    ));
    let from = w.remote.log.len();
    changed(&mut e, &["Team"]);
    // Up to the read of the mounts after the first refusal.
    for _ in 0..BOUND {
        if sent(&w, from, "mounts") >= 1 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    // The person turns the swap into a circle of three: y.txt (holding Y's
    // content... X) goes to f.txt and f.txt to y.txt.
    w.fs.rename(&["Team", "y.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "f.txt"], &["Team", "y.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "f.txt"]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "move".into(),
        403,
        "no_permission".into(),
    ));
    changed(&mut e, &["Team"]);
    settle(&mut w, &mut e);
    let disk = w.fs.user_files();
    println!(
        "RC13 N5 mounts reads {}, moves {}; disk {:?}; Hearth {:?}; listed {:?}",
        sent(&w, from, "mounts"),
        sent(&w, from, "move"),
        disk,
        w.remote.files(),
        listed(&e)
    );
    // The person's names stand on the device (x: Y, y: F, f: X).
    assert_eq!(disk.get("Team/x.txt").map(Vec::as_slice), Some(&b"Y"[..]));
    assert_eq!(disk.get("Team/y.txt").map(Vec::as_slice), Some(&b"F"[..]));
    assert_eq!(disk.get("Team/f.txt").map(Vec::as_slice), Some(&b"X"[..]));
}

/// N6 after the ruling: the moved file stays at g.txt (Hearth's f.txt
/// entry), the person's new f.txt stays untouched. Then the web edits
/// Hearth's f.txt. The review asked whether the new content reaches the
/// moved file; the lead's ruling of 2026-12-05 (the seventh review's N5):
/// it does not, by I10 (what cannot sync is left untouched where it is,
/// listed), and the listing stays while it holds. Adopted with that end:
/// the person's new f.txt is not overwritten, not moved aside, not
/// uploaded; g.txt keeps its content and stays listed `read_only_move`.
#[test]
fn rc13_n6_the_web_edits_the_entry_while_the_persons_new_file_holds_its_name() {
    let (mut w, mut e) = setup(63_410, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.fs.write(&["Team", "f.txt"], b"new at the old name");
    for _ in 0..400 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "move".into(),
            403,
            "no_permission".into(),
        ));
    }
    changed(&mut e, &["Team"]);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote
        .client_write(&["Team", "f.txt"], b"c2 from the web");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    for _ in 0..24 {
        w.clock.advance(HOUR);
        settle(&mut w, &mut e);
    }
    let disk = w.fs.user_files();
    println!(
        "RC13 N6 disk {disk:?}; Hearth {:?}; sent {:?}; listed {:?}",
        w.remote.files(),
        w.remote.log[from..]
            .iter()
            .filter(|r| *r != "wait" && *r != "changes" && *r != "ack")
            .collect::<Vec<_>>(),
        listed(&e)
    );
    assert_eq!(
        disk.get("Team/f.txt").map(Vec::as_slice),
        Some(&b"new at the old name"[..])
    );
    assert!(!disk.keys().any(|k| k.contains(" (conflict ")), "{disk:?}");
    for kind in ["create_file", "upload_start", "replace_content"] {
        assert_eq!(sent(&w, from, kind), 0, "{kind}");
    }
    assert_eq!(
        disk.get("Team/g.txt").map(Vec::as_slice),
        Some(&b"c1"[..]),
        "the listed item is left untouched (I10)"
    );
    assert!(
        listed(&e).contains(&(ProblemKind::ReadOnly, "Team/g.txt".into())),
        "the listing stays while it holds: {:?}",
        listed(&e)
    );
}

// ----- L: the lead's two simulator findings on 6f067cd -----

/// The lead's (1): files a plan moves out of a mount are "to stay" when
/// the device hears of the move and of removals in one read. Home's `d`
/// has 1,000 files; the web removes 51 (over 50, under a quarter: no
/// question, carried out). Then, in one read, the web moves 800 into the
/// share and removes 140 of the 149 left in d. Ruled: a heard move out
/// is not "to stay" at once; the line is (149 + the 51 the count took) /
/// 4 = 50, and 191 is over it: asked before the first of the 140.
#[test]
fn rc13_l1_moves_out_and_removals_heard_in_one_read() {
    let (mut w, mut e) = setup(63_500, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "keep.txt"], b"keep");
    for i in 0..1000 {
        w.remote
            .client_write(&["d", &format!("f{i:04}.txt")], format!("f {i}").as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for i in 0..51 {
        w.remote.client_delete(&["d", &format!("f{i:04}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let first = run_to_question(&mut w, &mut e);
    let after_first = in_folder(&w, "d");
    for i in 51..851 {
        let name = format!("f{i:04}.txt");
        w.remote.client_move(&["d", &name], &["Team", &name]);
    }
    for i in 851..991 {
        w.remote.client_delete(&["d", &format!("f{i:04}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC13 L1 first: asked {:?}, d on the disk {after_first}; moves and removals in one read: asked {:?}; \
         d on the disk {}, Team {}",
        first.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()),
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.mount.clone(), i.side, i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "d"),
        in_folder(&w, "Team")
    );
    assert!(first.is_none(), "51 of 1,000 is under a quarter");
    assert!(
        asked.is_some(),
        "R1 (the lead's ruling): {} of d's 149 files removed with no question",
        149 - (in_folder(&w, "d"))
    );
}

/// The lead's (2), seed 20607: a count larger than its mount. The share
/// has 5 files; the web removes all 5 and puts them back from its trash,
/// thirteen times over, the device following each time. R1 counts
/// files: five files, never over 50, never a question. Counted by node,
/// each return a new node, the count reaches 51 and the device asks
/// about "51" files of a mount of 5.
#[test]
fn rc13_l2_a_count_larger_than_its_mount() {
    let (mut w, mut e) = setup(63_510, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..5 {
        w.remote
            .client_write(&["Team", &format!("t{i}.txt")], format!("t {i}").as_bytes());
    }
    settle(&mut w, &mut e);
    let mut asked = None;
    let mut rounds = 0;
    for _ in 0..13 {
        rounds += 1;
        let ids: Vec<_> = (0..5)
            .filter_map(|i| w.remote.id_at(&["Team", &format!("t{i}.txt")]))
            .collect();
        for i in 0..5 {
            w.remote.client_delete(&["Team", &format!("t{i}.txt")]);
        }
        e.notify(Event::RemoteHint);
        asked = run_to_question(&mut w, &mut e);
        if asked.is_some() {
            break;
        }
        for id in &ids {
            w.remote.client_restore(id);
        }
        e.notify(Event::RemoteHint);
        asked = run_to_question(&mut w, &mut e);
        if asked.is_some() {
            break;
        }
    }
    println!(
        "RC13 L2 rounds {rounds}: asked {:?}; counts {:?}",
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.mount.clone(), i.side, i.count, i.total))
            .collect::<Vec<_>>()),
        e.store().mass_counts()
    );
    assert!(
        asked.is_none(),
        "R1 counts files: five files of a mount of five asked about"
    );
}
