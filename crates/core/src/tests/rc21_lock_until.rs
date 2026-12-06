//! The fifteenth review's F3: a lock's `until` is kept across a stop.
//! Hearth refuses the device's edit 423 `locked`, naming the lock's end ten
//! minutes on; the engine stops and starts. R46: "once more at a lock's
//! until": the started engine wakes for the lock's end and tries the edit
//! then, not only at the slow timer's next period an hour on. Before, the
//! end was kept in memory alone (`lock_ends`), and a start forgot it.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn locked(e: &Engine<MemStore>) -> bool {
    e.observe()
        .expect("ok")
        .problems
        .iter()
        .any(|p| p.kind == ProblemKind::Locked)
}

#[test]
fn rc21_f3_a_locks_until_outlives_a_stop() {
    let (mut w, mut e) = synced(2_103, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let until_us = w.clock.now_ns() / 1_000 + 600_000_000;
    w.remote.lock_until(&["a.txt"], until_us);
    w.fs.write(&["a.txt"], b"edited");
    e.notify(Event::FolderChanged(LocalPath::root()));
    // Stepped in place: a jump to a timer would pass the lock's end.
    for _ in 0..BOUND {
        if locked(&e) {
            break;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(locked(&e), "the edit was refused 423 and listed");
    // The stop, and a start.
    let cfg = e.config().clone();
    let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
    let mut woke_at = None;
    for _ in 0..BOUND {
        if let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok") {
            if e.wait_remote(&mut w.env(), 0).is_ok()
                && let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok")
            {
                woke_at = wake_at;
                break;
            }
            woke_at = wake_at;
        }
    }
    assert!(
        woke_at.is_some_and(|t| t <= until_us * 1_000),
        "the started engine wakes by the lock's end ({}), not later: {woke_at:?}",
        until_us * 1_000
    );
    // At the lock's end the edit is tried once more, and goes once the
    // lock is gone.
    w.remote.unlock(&["a.txt"]);
    let from = w.remote.log.len();
    w.clock.set(until_us * 1_000);
    for _ in 0..BOUND {
        if w.remote.log[from..].iter().any(|r| r == "replace_content") {
            break;
        }
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(
        w.remote.log[from..].iter().any(|r| r == "replace_content"),
        "tried at the lock's end: {:?}",
        &w.remote.log[from..]
    );
}
