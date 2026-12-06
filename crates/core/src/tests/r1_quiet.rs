//! R1's quiet period (Maintainer, 2026-11-28, option (b): "fewer questions"):
//! the mass-change count of a mount and side runs between confirmations,
//! and also ends after a day with no counted removal or overwrite there.
//! Quiet time is the machine's elapsed time, never a difference of wall
//! times; across a reboot only the time the machine ran counts; in doubt,
//! the count goes on.
//!
//! Each test deletes files of a mount of 100 on the web, five at a time:
//! 60 deletes in one count pass the guard's thresholds (more than 50, and
//! more than a quarter) and pause it before the 51st removal.

use super::r52::many;
use super::*;
use crate::engine::{Event, PauseReason};
use crate::env::Clock;
use crate::testkit::{Settled, run_to_idle};

/// The slow timer's period, in nanoseconds.
fn hour_ns(e: &Engine<MemStore>) -> i64 {
    i64::try_from(e.config().problem_retry_s).expect("small") * 1_000_000_000
}

/// Deletes `f{from}` .. `f{to}` on the web five at a time, the device
/// syncing after each five; the batch at which the guard paused, if it
/// did.
fn delete_in_fives(
    w: &mut World,
    e: &mut Engine<MemStore>,
    from: usize,
    to: usize,
) -> Option<usize> {
    for batch in (from..to).step_by(5) {
        for i in batch..(batch + 5).min(to) {
            w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
        }
        e.notify(Event::RemoteHint);
        if let Some(PauseReason::MassChange(_)) = idle_here(w, e) {
            return Some(batch);
        }
    }
    None
}

/// Steps until the engine is idle or paused (the pause it gave, if any),
/// without moving the clock: the runner's `settle` jumps to near timers,
/// which here would add quiet time of its own.
fn idle_here(w: &mut World, e: &mut Engine<MemStore>) -> Option<PauseReason> {
    use crate::engine::StepOutcome;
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

/// The machine runs on, quiet, for `hours` hours exactly (on its elapsed
/// time): the slow timer fires each hour.
fn quiet_hours(w: &mut World, e: &mut Engine<MemStore>, hours: u64) {
    let start = w.clock.monotonic_ns();
    let hour = hour_ns(e);
    for _ in 0..hours {
        w.clock.advance(hour);
        assert!(idle_here(w, e).is_none());
    }
    assert_eq!(
        w.clock.monotonic_ns() - start,
        hours * hour.unsigned_abs(),
        "exactly {hours} hours"
    );
}

/// The engine is stopped and started on the same store.
fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok")
}

/// 60 deletes in fives within the hour: the guard pauses before the 51st
/// removal (the count runs between confirmations, R1W).
#[test]
fn r1_sixty_deletes_within_an_hour_pause_before_the_fifty_first() {
    let (mut w, mut e) = many(1101, 100, World::config(VolumeRules::LINUX));
    let paused = delete_in_fives(&mut w, &mut e, 0, 60);
    assert_eq!(paused, Some(50), "paused with the batch that crosses fifty");
    assert_eq!(
        w.fs.user_files().len(),
        50,
        "paused before the 51st removal"
    );
}

/// 60 deletes spread over 25 hours, with one gap of a day: 30, a day and
/// more of quiet, 30 more. The gap ends the first count; the second starts
/// from zero and never reaches the thresholds: no question at all.
#[test]
fn r1_sixty_deletes_with_a_quiet_day_between_ask_nothing() {
    let (mut w, mut e) = many(1102, 100, World::config(VolumeRules::LINUX));
    assert_eq!(delete_in_fives(&mut w, &mut e, 0, 30), None);
    quiet_hours(&mut w, &mut e, 24);
    assert_eq!(delete_in_fives(&mut w, &mut e, 30, 60), None);
    assert_eq!(w.fs.user_files().len(), 40);
    assert_converged(&w, &e);
}

/// Less than a day ends nothing: 30, then 23 hours of quiet, then 30 more
/// pause before the 51st removal.
#[test]
fn r1_a_gap_shorter_than_a_day_ends_nothing() {
    let (mut w, mut e) = many(1103, 100, World::config(VolumeRules::LINUX));
    assert_eq!(delete_in_fives(&mut w, &mut e, 0, 30), None);
    quiet_hours(&mut w, &mut e, 23);
    assert_eq!(delete_in_fives(&mut w, &mut e, 30, 60), Some(50));
    assert_eq!(w.fs.user_files().len(), 50);
}

/// The wall clock jumps a year forward in a gap of an hour (a person or a
/// time service sets it): the count does not end, and the guard pauses
/// before the 51st removal.
#[test]
fn r1_a_wall_clock_that_jumps_a_year_does_not_end_the_count() {
    let (mut w, mut e) = many(1104, 100, World::config(VolumeRules::LINUX));
    assert_eq!(delete_in_fives(&mut w, &mut e, 0, 30), None);
    let year_ns = 365 * 24 * hour_ns(&e);
    w.clock.jump_wall(w.clock.now_ns() + year_ns);
    quiet_hours(&mut w, &mut e, 1);
    assert_eq!(delete_in_fives(&mut w, &mut e, 30, 60), Some(50));
    assert_eq!(w.fs.user_files().len(), 50);
}

/// A process restart within the gap: the count outlives it, and the quiet
/// time before the restart counts with the time after it (same boot).
/// 12 hours, a restart, 11 more: still counting, the guard pauses; in a
/// second run 12, a restart, 12 more: the day is over, nothing is asked.
#[test]
fn r1_a_process_restart_within_the_gap() {
    for (after, pauses) in [(11, true), (12, false)] {
        let (mut w, mut e) = many(1105, 100, World::config(VolumeRules::LINUX));
        assert_eq!(delete_in_fives(&mut w, &mut e, 0, 30), None);
        quiet_hours(&mut w, &mut e, 12);
        let mut e = restart(e);
        assert!(idle_here(&mut w, &mut e).is_none());
        quiet_hours(&mut w, &mut e, after);
        let paused = delete_in_fives(&mut w, &mut e, 30, 60);
        assert_eq!(paused.is_some(), pauses, "{after} hours after the restart");
    }
}

/// A reboot within the gap: the time the machine was off never counts as
/// quiet. 10 hours, off for 20, 10 more after the boot: at most 20 hours
/// of quiet seen, the count goes on and the guard pauses. With 16 hours
/// after the boot, at least 25 hours seen (the time since the slow
/// timer's last reading before the shutdown, under an hour, is lost:
/// late, never early): nothing is asked.
#[test]
fn r1_a_reboot_within_the_gap_counts_no_time_off() {
    for (after, pauses) in [(10, true), (16, false)] {
        let (mut w, mut e) = many(1106, 100, World::config(VolumeRules::LINUX));
        assert_eq!(delete_in_fives(&mut w, &mut e, 0, 30), None);
        quiet_hours(&mut w, &mut e, 10);
        let off = 20 * hour_ns(&e);
        w.clock.reboot(off);
        let mut e = restart(e);
        assert!(idle_here(&mut w, &mut e).is_none());
        quiet_hours(&mut w, &mut e, after);
        let paused = delete_in_fives(&mut w, &mut e, 30, 60);
        assert_eq!(paused.is_some(), pauses, "{after} hours after the boot");
    }
}

/// A question that stands is never ended by quiet time: the guard pauses,
/// the person does not answer for two days (the engine restarted in
/// between), and the same plan is still asked about.
#[test]
fn r1_a_standing_question_does_not_run_out() {
    let (mut w, mut e) = many(1107, 100, World::config(VolumeRules::LINUX));
    assert_eq!(delete_in_fives(&mut w, &mut e, 0, 60), Some(50));
    let before = w.fs.user_files().len();
    w.clock.advance(48 * hour_ns(&e));
    let mut e = restart(e);
    match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
        Settled::Paused(PauseReason::MassChange(_)) => {}
        other => panic!("the question is asked again: {other:?}"),
    }
    assert_eq!(w.fs.user_files().len(), before, "nothing removed meanwhile");
}
