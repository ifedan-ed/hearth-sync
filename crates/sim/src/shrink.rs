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
//!   simplified, devices and mounts only dropped when no op names them (a
//!   mount by its folder or any path below it), and a name made plain is
//!   made plain in every path below it too.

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
    // Mounts no op names (review N26: a scenario that still acts on a
    // share it no longer has would act on nothing and prove nothing).
    for i in (0..best.mounts.len()).rev() {
        if names_path_under(&best, &best.mounts[i].path) {
            continue;
        }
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
        | Op::AllowMount { device: x, .. }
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
        Fault::DbCut(n) => Fault::DbCut(one(n)?),
        Fault::KillAtRequest(n) => Fault::KillAtRequest(one(n)?),
        Fault::PowerCutAtRequest(n) => Fault::PowerCutAtRequest(one(n)?),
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
    let new_path = match path.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{plain}"),
        None => plain,
    };
    // The path itself and every path below it (review N26): `"a/b"` and
    // `"a/b/...`, as the quoted text writes them.
    let (old_q, new_q) = (
        crate::scenario::quote(&path),
        crate::scenario::quote(&new_path),
    );
    let below = |q: &str| format!("{}/", &q[..q.len() - 1]);
    let text = sc
        .to_text()
        .replace(&old_q, &new_q)
        .replace(&below(&old_q), &below(&new_q));
    Scenario::parse(&text).ok()
}

/// Whether an op of `sc` names `top` or a path below it (as its quoted
/// text does: the scenario format quotes every path).
fn names_path_under(sc: &Scenario, top: &str) -> bool {
    let q = crate::scenario::quote(top);
    let below = format!("{}/", &q[..q.len() - 1]);
    let text = sc.to_text();
    let ops = text.split_once("\n---\n").map_or(text.as_str(), |(_, o)| o);
    ops.contains(&q) || ops.contains(&below)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(text: &str) -> Scenario {
        Scenario::parse(&format!("{}\n{text}", crate::scenario::HEADER_V1)).expect("parses")
    }

    /// Review N26: a mount an op still names below its folder is kept,
    /// and a name made plain is made plain in the paths below it too.
    #[test]
    fn a_named_mount_stays_and_plain_names_reach_below() {
        let s = sc(
            "seed 0\ndevice \"Lap\" ext4 +0\nmount \"Team\" trash=yes versions=no perms=31 at-start=yes\n---\n\
             web mkdir \"Team/d\u{e9}\"\nweb create \"Team/d\u{e9}/f\" c1\nsettle\n",
        );
        // Every candidate that keeps all the ops "fails": the mount would be
        // dropped if the shrinker did not see that an op names it.
        let small = shrink(&s, |c| c.ops.len() == s.ops.len(), 50);
        assert_eq!(small.mounts.len(), 1, "Team is named by the ops");
        let plain = plain_names(&s, 0).expect("a name to make plain");
        let text = plain.to_text();
        assert!(
            text.contains("\"Team/p0\"") && text.contains("\"Team/p0/f\""),
            "{text}"
        );
        assert!(!text.contains('\u{e9}'), "{text}");
    }

    /// A device whose only op is its person's `allow-mount` is named by
    /// it and kept (quick seed 30 on sim-fix after the generator made
    /// outside mounts: a candidate without the device panicked the run).
    #[test]
    fn a_device_named_by_allow_mount_alone_stays() {
        let s = Scenario::parse(
            "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\ndevice \"Work\" ext4 +0\n\
             mount \"Ext\" kind=external trash=no versions=no perms=31 at-start=yes\n---\n\
             settle\n\"Lap\" create \"a\" c1\n\"Work\" allow-mount \"Ext\"\nsettle\n",
        )
        .expect("parses");
        let small = shrink(&s, |c| c.ops.len() == s.ops.len(), 50);
        let names: Vec<&str> = small.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Lap", "Work"], "Work is named by its allow-mount");
    }
}
