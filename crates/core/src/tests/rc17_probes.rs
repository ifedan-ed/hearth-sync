//! The eleventh review of the core fixes (docs/reviews/2026-12-05-core-fixes-11.md):
//! its scenes as written there. Each prints what it found; the review's
//! logs hold the runs. Scope A: point 5 across a stop (F1) with a second
//! stop in the start's sweep, and a start on the state the old order left.
//! Scope B: the R1 shapes the tenth review only read.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::ids::{MountId, NodeId};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpRow, OpState, Side};

const HOUR: i64 = 3_600_000_000_000;

/// Home's `d` with `nd` files, the share `Team` with 12, and with `club`
/// the share `Club` with 12; absolute threshold 6; synced.
fn world(seed: u64, nd: usize, club: bool) -> (World, Engine<MemStore>, crate::config::Config) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    if club {
        w.remote
            .add_mount("club:1", "share", "club:1", "Club", "bea");
    }
    for i in 0..nd {
        w.remote
            .client_write(&["d", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..12 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
        if club {
            w.remote.client_write(
                &["Club", &format!("c{i:03}.txt")],
                format!("c {i}").as_bytes(),
            );
        }
    }
    let mut e = Engine::new(store, cfg.clone()).expect("valid settings");
    settle(&mut w, &mut e);
    (w, e, cfg)
}

fn ops_of(e: &Engine<MemStore>, kind: OpKind) -> Vec<OpRow> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .filter(|o| o.kind == kind)
        .collect()
}

/// Steps without waking timers (a waiting retry stays waiting) until `f`
/// holds; whether it did.
fn step_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    mut f: impl FnMut(&World, &Engine<MemStore>) -> bool,
) -> bool {
    for _ in 0..2_000 {
        if f(w, e) {
            return true;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            _ => return f(w, e),
        }
    }
    f(w, e)
}

fn node_at(e: &Engine<MemStore>, path: &str) -> NodeId {
    e.observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().map(LocalPath::display).as_deref() == Some(path))
        .unwrap_or_else(|| panic!("no node at {path}"))
        .node
}

fn marks(e: &Engine<MemStore>, mount: &str, side: Side) -> Vec<NodeId> {
    e.store()
        .mass_counted_nodes(&MountId(mount.into()), side)
        .expect("ok")
}

fn mount_of(e: &Engine<MemStore>, n: NodeId) -> Option<MountId> {
    e.store().node(n).expect("ok").map(|r| r.mount)
}

fn refuse(w: &mut World, name: &str, k: usize) {
    for _ in 0..k {
        w.remote
            .faults
            .push_back(Fault::RefuseRequest(name.into(), 503, "unavailable".into()));
    }
}

// ----- Scope B 1: moves across three mounts with a count waiting -----

/// Five of home's `d` edited on the device; their uploads, counted in
/// home's count (5, under the threshold), are refused 503 and wait.
/// Hearth moves `d` into `Team`: heard, they leave home's count, are
/// counted in Team's (5) and refused again. Hearth then moves `Team/d`
/// into `Club`: heard, they must leave Team's count and be counted in
/// Club's. The person edits two of Club's own files. Club's count is then
/// 7 of a line of 20: over the threshold and the quarter, so the engine
/// asks before the last of the seven is carried out (R1, the lead's
/// rulings: a counted change belongs to the mount it is carried out in;
/// each file is counted once).
#[test]
// One scene in one place, as the review wrote it: three mounts and two moves.
#[allow(clippy::too_many_lines)]
fn rc17_b1_moves_across_three_mounts_with_a_count_waiting() {
    let (mut w, mut e, _) = world(17_001, 8, true);
    let nodes: Vec<NodeId> = (0..5)
        .map(|i| node_at(&e, &format!("d/h{i:03}.txt")))
        .collect();
    refuse(&mut w, "replace_content", 5);
    for i in 0..5 {
        w.fs.write(
            &["d", &format!("h{i:03}.txt")],
            format!("dev {i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    #[allow(clippy::items_after_statements)] // Read here, beside the scene's steps that use it.
    fn five_wait(e: &Engine<MemStore>) -> bool {
        let ups = ops_of(e, OpKind::Upload);
        ups.len() == 5
            && ups
                .iter()
                .all(|o| o.state == OpState::Planned && o.attempt > 0)
    }
    assert!(
        step_until(&mut w, &mut e, |_, e| five_wait(e)),
        "home's five wait"
    );
    println!("RC17 B1 home: marks {:?}", marks(&e, "home", Side::Remote));
    // Team.
    refuse(&mut w, "replace_content", 5);
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    let team = MountId("team:1".into());
    let in_team = |_: &World, e: &Engine<MemStore>| {
        nodes
            .iter()
            .all(|n| mount_of(e, *n).as_ref() == Some(&team))
    };
    assert!(
        step_until(&mut w, &mut e, in_team),
        "the move to Team heard"
    );
    // The uploads' turn: woken once, turned back, counted in Team, refused.
    w.clock.advance(HOUR);
    e.notify(Event::RemoteHint);
    let turned = step_until(&mut w, &mut e, |_, e| {
        marks(e, "team:1", Side::Remote).len() == 5 && five_wait(e)
    });
    println!(
        "RC17 B1 team: turned={turned} home marks {:?} team marks {:?} counts {:?} ops {:?}",
        marks(&e, "home", Side::Remote),
        marks(&e, "team:1", Side::Remote),
        e.store().mass_counts(),
        ops_of(&e, OpKind::Upload)
            .iter()
            .map(|o| (o.node, o.attempt))
            .collect::<Vec<_>>()
    );
    // Club.
    w.remote.client_move(&["Team", "d"], &["Club", "d"]);
    e.notify(Event::RemoteHint);
    let club = MountId("club:1".into());
    let in_club = |_: &World, e: &Engine<MemStore>| {
        nodes
            .iter()
            .all(|n| mount_of(e, *n).as_ref() == Some(&club))
    };
    assert!(
        step_until(&mut w, &mut e, in_club),
        "the move to Club heard"
    );
    let up_before = ops_of(&e, OpKind::Upload).len();
    println!("RC17 B1 club heard: uploads still journaled {up_before}");
    w.remote.faults.clear();
    for i in 0..2 {
        w.fs.write(
            &["Club", &format!("c{i:03}.txt")],
            format!("dev c {i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    let carried: usize = (0..5)
        .filter(|i| {
            w.remote
                .read_path(&["Club", "d", &format!("h{i:03}.txt")])
                .is_some_and(|c| c.starts_with(b"dev"))
        })
        .count();
    let club_own: usize = (0..2)
        .filter(|i| {
            w.remote
                .read_path(&["Club", &format!("c{i:03}.txt")])
                .is_some_and(|c| c.starts_with(b"dev"))
        })
        .count();
    println!(
        "RC17 B1 question={:?} carried d={carried} club own={club_own} home {:?} team {:?} club {:?} counts {:?}",
        v.as_ref().map(|v| &v.items),
        marks(&e, "home", Side::Remote),
        marks(&e, "team:1", Side::Remote),
        marks(&e, "club:1", Side::Remote),
        e.store().mass_counts()
    );
    assert!(v.is_some(), "Club's seventh change asks");
    assert!(
        carried + club_own <= 6,
        "more than the line went before the question"
    );
    assert!(
        marks(&e, "home", Side::Remote).is_empty() && marks(&e, "team:1", Side::Remote).is_empty(),
        "a file counted in a mount it was not carried out in"
    );
}

/// The return trip (the g3 shape): `d/h000.txt` edited and uploaded in
/// home (home's count holds it, carried out). Hearth moves `d` into Team;
/// the person edits the file again there; its upload, counted in Team's
/// count, is refused and waits. Hearth moves `d` back into home. The
/// change is carried out in home, where the file is already counted:
/// by the ruling it leaves Team's count. Then six of Team's own files
/// are edited: six is the threshold, no question is due.
#[test]
fn rc17_b1b_a_change_counted_in_team_carried_out_back_in_home() {
    let (mut w, mut e, _) = world(17_002, 8, false);
    let node = node_at(&e, "d/h000.txt");
    w.fs.write(&["d", "h000.txt"], b"dev 1");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "d", "h000.txt"]));
    refuse(&mut w, "replace_content", 1);
    w.fs.write(&["Team", "d", "h000.txt"], b"dev 2");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "d"])));
    let waiting = |_: &World, e: &Engine<MemStore>| {
        ops_of(e, OpKind::Upload)
            .iter()
            .any(|o| o.node == node && o.attempt > 0 && o.state == OpState::Planned)
    };
    assert!(step_until(&mut w, &mut e, waiting), "the upload waits");
    println!(
        "RC17 B1b waiting: home {:?} team {:?}",
        marks(&e, "home", Side::Remote),
        marks(&e, "team:1", Side::Remote)
    );
    w.remote.client_move(&["Team", "d"], &["d"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let team_marks = marks(&e, "team:1", Side::Remote);
    println!(
        "RC17 B1b after: hearth d/h000 {:?} home {:?} team {team_marks:?} counts {:?}",
        w.remote.read_path(&["d", "h000.txt"]),
        marks(&e, "home", Side::Remote),
        e.store().mass_counts()
    );
    for i in 0..6 {
        w.fs.write(
            &["Team", &format!("t{i:03}.txt")],
            format!("dev t {i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    println!(
        "RC17 B1b six of Team's own: question {:?}",
        v.as_ref().map(|v| &v.items)
    );
    assert!(
        !team_marks.contains(&node),
        "Team's count holds a change carried out in home"
    );
    assert!(v.is_none(), "six of Team's own files asked");
}

// ----- Scope B 2: a mount leaving while its count waits -----

/// Five of Team's files removed on the device; the removals, counted in
/// Team's count, are refused 503 and wait in the journal. Team leaves
/// (the mounts answer no longer lists it). Then it comes back, and the
/// person removes two more of its files. Between two answers no more than
/// the line (six) may go from Team without a question, and nothing is
/// removed from Hearth through a mount the device does not have.
#[test]
fn rc17_b2_a_mount_leaving_while_its_count_waits() {
    let (mut w, mut e, _) = world(17_003, 2, false);
    refuse(&mut w, "delete_file", 100);
    for i in 0..5 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let waiting = |e: &Engine<MemStore>| {
        let d = ops_of(e, OpKind::DeleteRemote);
        d.len() == 5
            && d.iter()
                .all(|o| o.attempt > 0 && o.state == OpState::Planned)
    };
    // A missing file waits out its quiet period before its removal is
    // planned: timers are woken here.
    let mut ok = false;
    for _ in 0..5_000 {
        if waiting(&e) {
            ok = true;
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(ok, "five removals wait: {:?}", e.store().ops());
    w.remote.faults.clear();
    println!("RC17 B2 waiting: counts {:?}", e.store().mass_counts());
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    let out = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    let on_hearth = |w: &World| {
        (0..12)
            .filter(|i| {
                w.remote
                    .read_path(&["Team", &format!("t{i:03}.txt")])
                    .is_some()
            })
            .count()
    };
    let obs = e.observe().expect("ok");
    println!(
        "RC17 B2 left: {out:?} hearth Team files {} device Team exists {} ops {:?} counts {:?} problems {:?}",
        on_hearth(&w),
        w.fs.exists(&["Team"]),
        obs.ops.iter().map(|o| (o.kind, o.node)).collect::<Vec<_>>(),
        e.store().mass_counts(),
        obs.problems
            .iter()
            .map(|p| (p.kind, p.path.clone()))
            .collect::<Vec<_>>()
    );
    let c = check_consistency(e.store()).expect("ok");
    assert!(c.is_empty(), "I11 after the mount left: {c:?}");
    // The fake Hearth reads no path through a mount it does not list:
    // what was removed while it was gone is read once it is back.
    let lingering: Vec<_> = e
        .store()
        .mass_counts()
        .expect("ok")
        .into_iter()
        .filter(|r| r.mount == MountId("team:1".into()))
        .collect();
    // Back.
    w.remote.mount_mut("team:1").listed = true;
    e.notify(Event::RemoteHint);
    let back = super::e54_e61::run_to_question(&mut w, &mut e);
    println!(
        "RC17 B2 back: question {:?} hearth Team files {} device files {:?}",
        back.as_ref().map(|v| &v.items),
        on_hearth(&w),
        w.fs.user_files()
            .keys()
            .filter(|k| k.starts_with("Team"))
            .collect::<Vec<_>>()
    );
    let removed_while_gone = 12 - on_hearth(&w);
    let mut asked_for_two = None;
    if back.is_none() {
        for i in 5..7 {
            w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        let v = super::e54_e61::run_to_question(&mut w, &mut e);
        println!(
            "RC17 B2 two more: question {:?} hearth Team files {} counts {:?}",
            v.as_ref().map(|v| &v.items),
            on_hearth(&w),
            e.store().mass_counts()
        );
        asked_for_two = Some(v.is_some());
    }
    println!("RC17 B2 lingering counts of the departed mount: {lingering:?}");
    assert_eq!(
        removed_while_gone, 0,
        "removed through a mount the device left"
    );
    assert!(back.is_none(), "asked at the return with nothing changed");
    assert_eq!(
        asked_for_two,
        Some(false),
        "two removals asked about: the departed mount's count came back with it"
    );
}

// ----- Scope B 3: a quiet day crossing an answer -----

/// Seven of home's twenty files removed on the device: the engine asks.
/// The question stands two days (no reading, R1 point 6), then the
/// person approves. Hearth is not reached for thirty hours: the approved
/// removals wait in the journal. Approvals held in the journal do not
/// keep a count alive (the seventh review's F2 and q2 in
/// docs/decisions.md): a day after the answer the approval ends and the
/// question comes again, before any of the seven goes. Answered again,
/// they go; then, within the hour, seven more: the answered count started
/// from nothing, so the engine asks again.
#[test]
// One scene in one place, as the review wrote it; `w`, `e`, `v` as the
// tests use them throughout.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
fn rc17_b3_a_quiet_day_crossing_an_answer() {
    let (mut w, mut e, _) = world(17_004, 20, false);
    for i in 0..7 {
        w.fs.remove(&["d", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e).expect("seven of twenty ask");
    w.clock.advance(48 * HOUR);
    let v2 = super::e54_e61::run_to_question(&mut w, &mut e).expect("the question stands");
    assert_eq!(v.token, v2.token, "the same question after two days");
    e.approve_mass_change(v2.token);
    let start = w.clock.now_ns();
    let mut questions = 0;
    let mut steps = 0;
    let mut last_j = usize::MAX;
    while w.clock.now_ns() < start + 30 * HOUR && steps < 200_000 {
        steps += 1;
        let j = ops_of(&e, OpKind::DeleteRemote).len();
        if j != last_j {
            println!(
                "RC17 B3 at {}m: removals in the journal {j} (attempts {:?}) counts {:?}",
                (w.clock.now_ns() - start) / (HOUR / 60),
                ops_of(&e, OpKind::DeleteRemote)
                    .iter()
                    .map(|o| o.attempt)
                    .collect::<Vec<_>>(),
                e.store().mass_counts()
            );
            last_j = j;
        }
        // Not reached for the whole thirty hours: the faults kept topped up.
        while w.remote.faults.len() < 50 {
            w.remote.faults.push_back(Fault::LostBefore);
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            StepOutcome::Idle { wake_at: Some(t) } if t > w.clock.now_ns() => w.clock.set(t),
            StepOutcome::Idle { .. } => w.clock.advance(HOUR),
            StepOutcome::Paused(PauseReason::MassChange(_)) => {
                questions += 1;
                println!(
                    "RC17 B3 asked again at {}h after the answer, journal then {}",
                    (w.clock.now_ns() - start) / HOUR,
                    ops_of(&e, OpKind::DeleteRemote).len()
                );
                break;
            }
            StepOutcome::Paused(p) => panic!("{p:?}"),
        }
    }
    let gone_at_30h = (0..7)
        .filter(|i| {
            w.remote
                .read_path(&["d", &format!("h{i:03}.txt")])
                .is_none()
        })
        .count();
    println!(
        "RC17 B3 thirty hours unreached: steps {steps} questions {questions} removed {gone_at_30h} faults left {} journal {:?} counts {:?}",
        w.remote.faults.len(),
        ops_of(&e, OpKind::DeleteRemote).len(),
        e.store().mass_counts()
    );
    w.remote.faults.clear();
    let again = super::e54_e61::run_to_question(&mut w, &mut e);
    let gone = (0..7)
        .filter(|i| {
            w.remote
                .read_path(&["d", &format!("h{i:03}.txt")])
                .is_none()
        })
        .count();
    println!(
        "RC17 B3 reached: question {:?} removed {gone}",
        again.as_ref().map(|v| &v.items)
    );
    // The seventh review's F2 and q2 (docs/decisions.md): approvals held
    // in the journal do not keep the count alive; the question may come
    // again while Hearth is not reached, before any of them goes.
    assert!(again.is_some(), "the approval outlived its quiet day");
    assert_eq!(gone, 0, "an approved removal went after its approval ended");
    e.approve_mass_change(again.expect("asked").token);
    settle(&mut w, &mut e);
    let gone = (0..7)
        .filter(|i| {
            w.remote
                .read_path(&["d", &format!("h{i:03}.txt")])
                .is_none()
        })
        .count();
    println!("RC17 B3 answered again: removed {gone}");
    assert_eq!(gone, 7);
    for i in 7..14 {
        w.fs.remove(&["d", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let next = super::e54_e61::run_to_question(&mut w, &mut e);
    let gone2 = (7..14)
        .filter(|i| {
            w.remote
                .read_path(&["d", &format!("h{i:03}.txt")])
                .is_none()
        })
        .count();
    println!(
        "RC17 B3 seven more: question {:?} removed {gone2}",
        next.as_ref().map(|v| &v.items)
    );
    assert!(next.is_some(), "seven more within the hour ask");
    assert!(gone2 <= 6);
}

/// The ruling's other half: five of home's twenty removed (counted, under
/// the threshold, no question); Hearth is not reached for thirty hours,
/// so they wait in the journal and the count never runs out. Reached
/// again, two more removals make seven of one count: the engine asks
/// before the seventh goes.
#[test]
fn rc17_b3b_a_count_waiting_in_the_journal_outlives_a_quiet_day() {
    let (mut w, mut e, _) = world(17_006, 20, false);
    for i in 0..5 {
        w.fs.remove(&["d", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let start = w.clock.now_ns();
    let mut steps = 0;
    let mut most = 0;
    while w.clock.now_ns() < start + 30 * HOUR && steps < 200_000 {
        steps += 1;
        while w.remote.faults.len() < 50 {
            w.remote.faults.push_back(Fault::LostBefore);
        }
        most = most.max(ops_of(&e, OpKind::DeleteRemote).len());
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            StepOutcome::Idle { wake_at: Some(t) } if t > w.clock.now_ns() => w.clock.set(t),
            StepOutcome::Idle { .. } => w.clock.advance(HOUR),
            StepOutcome::Paused(p) => panic!("{p:?}"),
        }
    }
    let gone = |w: &World| {
        (0..7)
            .filter(|i| {
                w.remote
                    .read_path(&["d", &format!("h{i:03}.txt")])
                    .is_none()
            })
            .count()
    };
    println!(
        "RC17 B3b thirty hours: most in the journal {most}, removed {}, counts {:?}",
        gone(&w),
        e.store().mass_counts()
    );
    assert_eq!(most, 5, "the five waited in the journal");
    w.remote.faults.clear();
    for i in 5..7 {
        w.fs.remove(&["d", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    println!(
        "RC17 B3b reached, two more: question {:?} removed {}",
        v.as_ref().map(|v| &v.items),
        gone(&w)
    );
    assert!(v.is_some(), "the count ran out while its removals waited");
    assert!(gone(&w) <= 6);
}

// ----- Scope B 4: a restart between a heard move and its carrying out -----

/// The R1 world of the tenth review: Team's count at six (no question),
/// `d/h000.txt`'s upload counted in home and waiting; Hearth moves `d`
/// into Team. After the move is heard, the engine is stopped after `k`
/// more steps, for every `k` until `d` is moved on the device and the
/// upload has left the journal: the next start must ask (Team's seventh)
/// before the upload is carried out.
#[test]
fn rc17_b4_a_restart_between_a_heard_move_and_its_carrying_out() {
    let mut slipped = Vec::new();
    for k in 0..200 {
        let (mut w, mut e, cfg) = world(17_005, 2, false);
        for i in 0..6 {
            w.fs.write(
                &["Team", &format!("t{i:03}.txt")],
                format!("dev t {i}").as_bytes(),
            );
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        assert!(super::e54_e61::run_to_question(&mut w, &mut e).is_none());
        let node = node_at(&e, "d/h000.txt");
        refuse(&mut w, "replace_content", 1);
        w.fs.write(&["d", "h000.txt"], b"dev h 0");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let waiting = |_: &World, e: &Engine<MemStore>| {
            ops_of(e, OpKind::Upload)
                .iter()
                .any(|o| o.node == node && o.attempt > 0)
        };
        assert!(step_until(&mut w, &mut e, waiting));
        w.remote.client_move(&["d"], &["Team", "d"]);
        e.notify(Event::RemoteHint);
        let team = MountId("team:1".into());
        assert!(step_until(&mut w, &mut e, |_, e| mount_of(e, node)
            .as_ref()
            == Some(&team)));
        let mut asked_before = false;
        for _ in 0..k {
            match e.step(&mut w.env()).expect("ok") {
                StepOutcome::Idle { wake_at: Some(t) } if t > w.clock.now_ns() => w.clock.set(t),
                StepOutcome::Paused(_) => {
                    asked_before = true;
                    break;
                }
                _ => {}
            }
        }
        let moved = w.fs.exists(&["Team", "d"]);
        let journaled = ops_of(&e, OpKind::Upload).iter().any(|o| o.node == node);
        let uploaded = |w: &World| {
            w.remote.read_path(&["Team", "d", "h000.txt"]).as_deref() == Some(&b"dev h 0"[..])
        };
        let done_before = uploaded(&w);
        let mut e = Engine::new(e.into_store(), cfg.clone()).expect("ok");
        let v = super::e54_e61::run_to_question(&mut w, &mut e);
        println!(
            "RC17 B4 k={k}: moved on device {moved} journaled {journaled} asked before {asked_before} uploaded before {done_before} question after {} uploaded {}",
            v.is_some(),
            uploaded(&w)
        );
        if !asked_before && v.is_none() && uploaded(&w) {
            slipped.push(k);
        }
        if asked_before || done_before || (moved && !journaled) {
            break;
        }
    }
    assert!(
        slipped.is_empty(),
        "carried out with no question after a restart at {slipped:?}"
    );
}

// ----- Scope A, F1: point 5 across a stop -----

/// Home's `d` with 8 files, Team with 12 (the tenth review's F1 world).
fn approved_then_moved(w: &mut World, e: &mut Engine<MemStore>) -> Vec<NodeId> {
    for i in 0..7 {
        w.fs.write(
            &["d", &format!("h{i:03}.txt")],
            format!("dev h {i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let v = super::e54_e61::run_to_question(w, e).expect("seven of eight ask");
    refuse(w, "replace_content", 7);
    e.approve_mass_change(v.token);
    let waiting = |_: &World, e: &Engine<MemStore>| {
        let ups = ops_of(e, OpKind::Upload);
        ups.len() == 7
            && ups
                .iter()
                .all(|o| o.state == OpState::Planned && o.attempt > 0)
    };
    assert!(step_until(w, e, waiting), "the approved uploads wait");
    let nodes: Vec<NodeId> = ops_of(e, OpKind::Upload).iter().map(|o| o.node).collect();
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    let team = MountId("team:1".into());
    assert!(step_until(w, e, |_, e| nodes.iter().all(|n| mount_of(
        e, *n
    )
    .as_ref()
        == Some(&team))));
    assert_eq!(
        ops_of(e, OpKind::Upload).len(),
        7,
        "none ran before the move was heard"
    );
    nodes
}

fn edits_in_team(w: &World) -> usize {
    (0..7)
        .filter(|i| {
            w.remote
                .read_path(&["Team", "d", &format!("h{i:03}.txt")])
                .is_some_and(|c| c.starts_with(b"dev"))
        })
        .count()
}

/// Steps until a store failure (true), a question, or no upload left.
fn run_until_crash(w: &mut World, e: &mut Engine<MemStore>) -> bool {
    for _ in 0..2_000 {
        if ops_of(e, OpKind::Upload).is_empty() {
            return false;
        }
        match e.step(&mut w.env()) {
            Err(_) => return true,
            Ok(StepOutcome::Paused(_)) => return false,
            Ok(StepOutcome::Idle { wake_at: Some(t) }) => {
                if t > w.clock.now_ns() {
                    w.clock.set(t);
                }
            }
            Ok(_) => {}
        }
    }
    false
}

/// F1 with a second stop: a stop at write `cut1` of the turn-back, then
/// a stop at write `cut2` of the next start (its sweep,
/// `start_recover`), then a clean start. The question must still come
/// before any of the seven is carried out in Team.
#[test]
fn rc17_f1_a_second_stop_inside_the_start_sweep() {
    let mut slipped = Vec::new();
    let mut runs = 0;
    for cut1 in 0..400 {
        let mut any_crash_1 = false;
        for cut2 in 0..60 {
            let (mut w, mut e, cfg) = world(16_101, 8, false);
            approved_then_moved(&mut w, &mut e);
            e.store_mut().fail_writes_after(Some(cut1));
            if !run_until_crash(&mut w, &mut e) {
                break;
            }
            any_crash_1 = true;
            let mut store = e.into_store();
            store.fail_writes_after(Some(cut2));
            let crashed2 = match Engine::new(store, cfg.clone()) {
                Ok(mut e2) => {
                    let c = run_until_crash(&mut w, &mut e2);
                    store = e2.into_store();
                    c
                }
                Err(err) => panic!("start refused: {err:?}"),
            };
            store.fail_writes_after(None);
            let mut e3 = Engine::new(store, cfg.clone()).expect("ok");
            let before = edits_in_team(&w);
            let asked = super::e54_e61::run_to_question(&mut w, &mut e3).is_some();
            let carried = edits_in_team(&w);
            runs += 1;
            if !asked || before > 0 {
                slipped.push((cut1, cut2, asked, before, carried));
            }
            if !crashed2 {
                break;
            }
        }
        if !any_crash_1 {
            println!("RC17 F1x sweep ends at cut1={cut1}");
            break;
        }
    }
    println!("RC17 F1x runs {runs} slipped {slipped:?}");
    assert!(
        slipped.is_empty(),
        "(cut1, cut2, asked, carried before the question, after): {slipped:?}"
    );
}

// ----- Scope A, F3: a creation retried by the same operation -----

/// Steps for `minutes` of the clock, waking at each timer; the number of
/// requests named `name` sent (the tenth review's `requests_in`).
fn requests_in(w: &mut World, e: &mut Engine<MemStore>, name: &str, minutes: i64) -> usize {
    let from = w.remote.log.len();
    let end = w.clock.now_ns() + minutes * 60_000_000_000;
    for _ in 0..20_000 {
        if w.clock.now_ns() >= end {
            break;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Idle { wake_at } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                let t = wake_at
                    .unwrap_or(end)
                    .min(end)
                    .max(w.clock.now_ns() + 1_000_000_000);
                w.clock.set(t);
            }
            StepOutcome::Paused(PauseReason::MassChange(_)) => break,
            _ => {}
        }
    }
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// F3's folder half: a new folder against an hour of 503s to every
/// `make_folder`, beside an edit against an hour of 503s to every
/// `replace_content`.
#[test]
fn rc17_f3_a_folder_creation_refused_503_keeps_its_backoff() {
    let mut sent = Vec::new();
    for request in ["make_folder", "replace_content"] {
        let (mut w, mut e) = setup(17_030, VolumeRules::LINUX);
        w.remote.client_write(&["d", "old.txt"], b"old");
        settle(&mut w, &mut e);
        refuse(&mut w, request, 2_000);
        if request == "make_folder" {
            w.fs.mkdir_all(&["d", "new"]);
        } else {
            w.fs.write(&["d", "old.txt"], b"device");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let n = requests_in(&mut w, &mut e, request, 60);
        println!("RC17 F3 {request}: {n} sent in an hour of 503s");
        sent.push(n);
    }
    assert!(sent[0] <= sent[1] * 2, "{sent:?}");
}

/// F3 with the file renamed between two tries: `d/a.txt` is new, its
/// creation refused 503 once; before the retry the person renames it to
/// `b.txt` and writes a new `a.txt`. The retry sends the old operation
/// (same content, unchecked place). Both must end on Hearth as on the
/// device, nothing lost, nothing listed.
#[test]
fn rc17_f3_a_file_renamed_between_two_tries_of_its_creation() {
    let (mut w, mut e) = synced(17_031, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
    refuse(&mut w, "create_file", 1);
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let tried = step_until(&mut w, &mut e, |_, e| {
        ops_of(e, OpKind::UploadNew).iter().any(|o| o.attempt > 0)
    });
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["d", "b.txt"]);
    w.fs.write(&["d", "a.txt"], b"second");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    println!(
        "RC17 F3r requests after the rename {:?} hearth a {:?} b {:?} problems {:?}",
        w.remote.log[from..]
            .iter()
            .filter(|r| !matches!(r.as_str(), "changes" | "wait" | "ack" | "hello" | "mounts"))
            .collect::<Vec<_>>(),
        w.remote.read_path(&["d", "a.txt"]),
        w.remote.read_path(&["d", "b.txt"]),
        e.observe().expect("ok").problems
    );
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["d", "b.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"second"[..])
    );
}

/// F3's folder half with the folder renamed between two tries: never
/// made at the place it left.
#[test]
fn rc17_f3_a_folder_renamed_between_two_tries_of_its_creation() {
    let (mut w, mut e) = synced(17_032, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
    refuse(&mut w, "make_folder", 1);
    w.fs.mkdir_all(&["d", "n"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let tried = step_until(&mut w, &mut e, |_, e| {
        ops_of(e, OpKind::MkdirRemote).iter().any(|o| o.attempt > 0)
    });
    assert!(tried, "the creation was refused once");
    w.fs.rename(&["d", "n"], &["d", "m"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut seen_n = false;
    for _ in 0..BOUND {
        if w.remote.id_at(&["d", "n"]).is_some() {
            seen_n = true;
        }
        if let StepOutcome::Idle { wake_at: None } = step_or_wake(&mut w, &mut e) {
            break;
        }
    }
    settle(&mut w, &mut e);
    println!(
        "RC17 F3f made at the old place {seen_n}; hearth m {:?}",
        w.remote.id_at(&["d", "m"])
    );
    assert_converged(&w, &e);
    assert!(!seen_n, "made at the place it left");
}

/// F3's settle waits for the feed (`feed_read_since_asked`) before it
/// sends a creation again: the creation's answer is lost (it was made on
/// Hearth), the process goes on, and the retry must adopt what was made,
/// never send a second creation. For a file and for a folder.
#[test]
fn rc17_f3_a_lost_answer_is_adopted_not_sent_again() {
    for (request, folder) in [("create_file", false), ("make_folder", true)] {
        let (mut w, mut e) = synced(17_033, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
        w.remote.faults.push_back(Fault::LostAfter);
        // `LostAfter` takes the next request whatever it is: stepped to the
        // creation first.
        w.remote.faults.clear();
        if folder {
            w.fs.mkdir_all(&["d", "n"]);
        } else {
            w.fs.write(&["d", "n"], b"new");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let kind = if folder {
            OpKind::MkdirRemote
        } else {
            OpKind::UploadNew
        };
        let mut armed = false;
        for _ in 0..2_000 {
            if !armed && !ops_of(&e, kind).is_empty() {
                w.remote.faults.push_back(Fault::LostAfter);
                armed = true;
            }
            if armed && w.remote.faults.is_empty() {
                break;
            }
            if let StepOutcome::Idle { wake_at: None } = e.step(&mut w.env()).expect("ok") {
                break;
            }
        }
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        let again = w.remote.log[from..]
            .iter()
            .filter(|r| *r == request)
            .count();
        println!(
            "RC17 F3l {request}: armed {armed}, sent again {again}, repeated {:?}, log {:?}",
            w.remote.repeated,
            w.remote.log[from..]
                .iter()
                .filter(|r| !matches!(r.as_str(), "changes" | "wait" | "ack" | "hello" | "mounts"))
                .collect::<Vec<_>>()
        );
        assert!(armed);
        assert_converged(&w, &e);
        assert_eq!(again, 0, "{request} sent again after its answer was lost");
    }
}
