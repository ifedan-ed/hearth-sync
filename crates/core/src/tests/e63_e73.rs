//! The simulator's faults E63 to E73 (sim-fix runs 11), each fixed at its
//! root, with its regressions here.
//!
//! E65 (quick seed 20511, I8): a download whose bytes arrived altered once
//! waits out the transfer backoff; when the device's clock is then set
//! back three years, that wait must not last three years. Every retry time
//! of the engine is kept on its own timeline, which moves with the
//! machine's elapsed time (`engine::timeline`), so no clock set back or
//! forward stretches a backoff.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;

/// The longest backoff (docs/sync.md 3.10: five minutes), and a second
/// over: a host that sleeps to a timer within it, as the simulator does.
const HORIZON_NS: i64 = 301 * 1_000_000_000;

/// Steps as a host does that sleeps to a near timer and stays quiet
/// otherwise; true when it settled, false when it went quiet with a
/// timer beyond the horizon (the engine waits for longer than any
/// backoff) or did not settle in `BOUND` steps.
fn run_like_a_host(w: &mut World, e: &mut Engine<MemStore>) -> Option<i64> {
    for _ in 0..BOUND {
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            StepOutcome::Paused(p) => panic!("paused: {p:?}"),
            StepOutcome::Idle { wake_at } => {
                let _ = e.wait_remote(&mut w.env(), 0).expect("ok");
                if let StepOutcome::Worked = e.step(&mut w.env()).expect("ok") {
                    continue;
                }
                match wake_at {
                    Some(t) if t - w.clock.now_ns() <= HORIZON_NS => {
                        w.clock.set(t.max(w.clock.now_ns()));
                    }
                    other => return other.map(|t| t - w.clock.now_ns()),
                }
            }
        }
    }
    panic!("did not go quiet in {BOUND} steps");
}

// ----- E65: a download altered once, then the clock set back -----

/// Hearth's newer content of a synced file arrives altered once (the
/// transfer backoff holds its next download); the clock is then set back
/// three years before the retry. The retry comes after the backoff, not
/// three years later, and the file converges; also with the clock set
/// forward three years instead, where nothing is lost by an early retry.
#[test]
fn e65_a_download_altered_once_is_tried_again_after_the_clock_goes_back() {
    let years3 = 94_608_000 * 1_000_000_000i64;
    for (seed, jump) in [(6501u64, -years3), (6502, years3)] {
        let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["f2.txt"], b"c1")]);
        w.remote.client_write(&["f2.txt"], b"c4 from another device");
        w.remote.corrupt_reads = 1;
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        let before = w.remote.log.len();
        let mut steps = 0;
        while w.remote.corrupt_reads > 0 {
            let _ = e.step(&mut w.env()).expect("ok");
            let _ = e.wait_remote(&mut w.env(), 0).expect("ok");
            steps += 1;
            assert!(steps < BOUND, "the download was read");
        }
        assert!(w.remote.log[before..].iter().any(|r| r == "read"));
        // The altered download is given up and planned again, held by the
        // transfer backoff: the engine goes idle before the clock moves.
        while let StepOutcome::Worked = e.step(&mut w.env()).expect("ok") {}
        w.clock.jump_wall(w.clock.now_ns() + jump);
        let quiet_for = run_like_a_host(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["f2.txt"]).as_deref(),
            Some(&b"c4 from another device"[..]),
            "jump {jump}: read again after the backoff (next timer {quiet_for:?} ns ahead)"
        );
        assert_converged(&w, &e);
    }
}
