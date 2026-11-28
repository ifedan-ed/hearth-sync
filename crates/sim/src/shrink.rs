//! Shrinking: a failing scenario reduced to a short one that still fails.
//!
//! Greedy and simple, so the result is easy to trust: remove runs of ops
//! (halving the run length down to one op), drop devices nobody's ops
//! name any more, drop mounts, replace names by plain ones, move fault
//! positions to the first call. Each change is kept only while the
//! scenario still fails, and only within a budget of runs. "Still fails"
//! is the caller's question: usually "fails with the same guarantee".
//!
//! Invariants:
//!
//! - The result is `sc` itself or a scenario for which `fails` returned
//!   true: shrinking never returns something that does not fail.
//! - `fails` is called at most `budget` times.
//! - Every candidate is a well-formed scenario: ops are only removed or
//!   simplified, devices and mounts only dropped when no op names them.

use crate::scenario::{Act, Expect, Fault, Op, Scenario, Side};

/// Shrinks `sc` while `fails` holds, within `budget` runs of `fails`.
pub fn shrink(sc: &Scenario, mut fails: impl FnMut(&Scenario) -> bool, budget: usize) -> Scenario {
    let mut best = sc.clone();
    let mut spent = 0;
    let mut try_it = |cand: Scenario, best: &mut Scenario, spent: &mut usize| -> bool {
        if *spent >= budget || cand == *best {
            return false;
        }
        *spent += 1;
        if fails(&cand) {
            *best = cand;
            true
        } else {
            false
        }
    };
    // Remove runs of ops, longest first.
    let mut len = best.ops.len().div_ceil(2).max(1);
    while len >= 1 && spent < budget {
        let mut i = 0;
        let mut removed = false;
        while i < best.ops.len() && spent < budget {
            let mut cand = best.clone();
            let end = (i + len).min(cand.ops.len());
            cand.ops.drain(i..end);
            if try_it(cand, &mut best, &mut spent) {
                removed = true;
            } else {
                i += len;
            }
        }
        if !removed {
            if len == 1 {
                break;
            }
            len /= 2;
        }
    }
    // Devices nobody names.
    for d in best.devices.clone() {
        if best.devices.len() > 1 && !names_device(&best, &d.name) {
            let mut cand = best.clone();
            cand.devices.retain(|x| x.name != d.name);
            try_it(cand, &mut best, &mut spent);
        }
    }
    // Mounts.
    for i in (0..best.mounts.len()).rev() {
        let mut cand = best.clone();
        cand.mounts.remove(i);
        try_it(cand, &mut best, &mut spent);
    }
    // Faults at their first position, names made plain.
    for i in 0..best.ops.len() {
        if let Some(cand) = earlier_fault(&best, i) {
            try_it(cand, &mut best, &mut spent);
        }
    }
    for i in 0..best.ops.len() {
        if let Some(cand) = plain_names(&best, i) {
            try_it(cand, &mut best, &mut spent);
        }
    }
    best
}

fn names_device(sc: &Scenario, d: &str) -> bool {
    sc.ops.iter().any(|op| match op {
        Op::Person {
            side: Side::Device(x),
            ..
        }
        | Op::Fault { device: x, .. }
        | Op::Confirm { device: x }
        | Op::Remove { device: x, .. }
        | Op::Expect(
            Expect::Device(x, ..)
            | Expect::ComputerTrash(x, ..)
            | Expect::Recovered(x, ..)
            | Expect::EngineFolderClean(x)
            | Expect::Paused(x, _)
            | Expect::Listed(x, ..)
            | Expect::ListsNothing(x)
            | Expect::Sent(x, ..)
            | Expect::SentInRound(x, ..)
            | Expect::DeviceHolds(x, _),
        ) => x == d,
        _ => false,
    })
}

fn earlier_fault(sc: &Scenario, i: usize) -> Option<Scenario> {
    let Op::Fault { device, fault } = &sc.ops[i] else {
        return None;
    };
    let one = |n: &u32| (*n > 1).then_some(1);
    let f = match fault {
        Fault::Drop(n) => Fault::Drop(one(n)?),
        Fault::Stall(n) => Fault::Stall(one(n)?),
        Fault::LoseAnswer(n) => Fault::LoseAnswer(one(n)?),
        Fault::Crash(n) => Fault::Crash(one(n)?),
        Fault::CrashDbLost(n) => Fault::CrashDbLost(one(n)?),
        Fault::PowerCut(n) => Fault::PowerCut(one(n)?),
        Fault::StoreCut(n) => Fault::StoreCut(n.checked_sub(1).filter(|_| *n > 0)?),
        Fault::KillAtRequest(n) => Fault::KillAtRequest(one(n)?),
        _ => return None,
    };
    let mut cand = sc.clone();
    cand.ops[i] = Op::Fault {
        device: device.clone(),
        fault: f,
    };
    Some(cand)
}

/// Replaces one op's path names by plain ones everywhere they occur.
fn plain_names(sc: &Scenario, i: usize) -> Option<Scenario> {
    let path = match &sc.ops[i] {
        Op::Person {
            act: Act::Create { path, .. } | Act::Mkdir { path },
            ..
        } => path.clone(),
        _ => return None,
    };
    let name = path.rsplit('/').next()?.to_owned();
    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') {
        return None;
    }
    let plain = format!("p{i}");
    let text = sc.to_text().replace(
        &crate::scenario::quote(&path),
        &crate::scenario::quote(&path.replace(&name, &plain)),
    );
    Scenario::parse(&text).ok()
}
