//! Replays one scenario with the naive sync and prints what the checkers
//! say, for reading a failure by hand.
//!
//! Three explicit settings, all optional. `MODEL_REPLAY` is the path of
//! a scenario text file (docs/model.md, "The scenario format");
//! `MODEL_REPLAY_SEED` is a seed of the generator, whose scenario is
//! printed first, unshrunk. Without either the test does nothing; with
//! both it refuses to guess. `MODEL_REPLAY_TRACE=1` also prints every
//! step with what it changed.
//!
//! Invariant: this file judges nothing. It never fails for a violation
//! (the property and regression tests do that); it fails only when the
//! file cannot be read as a scenario or a setting is malformed.

mod common;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::generate::{GenConfig, generate};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{Snapshot, Trace};
use hearth_sync_model::tree::PathTree;

/// One line per entry that differs between two trees.
fn tree_changes(label: &str, before: &PathTree, after: &PathTree, out: &mut Vec<String>) {
    for (p, k) in &before.entries {
        match after.get(p) {
            None => out.push(format!("    {label} - {p:?} {k:?}")),
            Some(a) if a != k => out.push(format!("    {label} ~ {p:?} {k:?} -> {a:?}")),
            Some(_) => {}
        }
    }
    for (p, k) in &after.entries {
        if before.get(p).is_none() {
            out.push(format!("    {label} + {p:?} {k:?}"));
        }
    }
}

/// What one step changed, as lines.
fn step_changes(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    tree_changes("hearth", &before.server.tree, &after.server.tree, &mut out);
    for (name, a) in &after.devices {
        let Some(b) = before.devices.get(name) else {
            continue;
        };
        tree_changes(&format!("{name} disk"), &b.tree, &a.tree, &mut out);
        tree_changes(&format!("{name} synced"), &b.synced, &a.synced, &mut out);
        if b.listed != a.listed {
            out.push(format!("    {name} listed {:?}", a.listed));
        }
        if b.holding != a.holding {
            out.push(format!("    {name} holding {:?}", a.holding));
        }
        if b.temporary != a.temporary {
            out.push(format!("    {name} temporary {:?}", a.temporary));
        }
        if b.paused != a.paused || b.root != a.root || b.online != a.online {
            out.push(format!(
                "    {name} paused {:?} root {:?} online {}",
                a.paused, a.root, a.online
            ));
        }
    }
    out
}

fn print_trace(trace: &Trace) {
    for (i, step) in trace.steps.iter().enumerate() {
        eprintln!("{i:5} {:?}", step.event);
        for line in step_changes(trace.before(i), &step.after) {
            eprintln!("{line}");
        }
    }
}

#[test]
fn replay() {
    let sc = match (
        std::env::var("MODEL_REPLAY"),
        std::env::var("MODEL_REPLAY_SEED"),
    ) {
        (Err(_), Err(_)) => return,
        (Ok(_), Ok(_)) => panic!("set MODEL_REPLAY or MODEL_REPLAY_SEED, not both"),
        (Ok(path), Err(_)) => {
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            Scenario::parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
        }
        (Err(_), Ok(seed)) => {
            let seed = seed
                .parse()
                .unwrap_or_else(|_| panic!("MODEL_REPLAY_SEED must be a number, got {seed:?}"));
            let sc = generate(seed, &GenConfig::small());
            eprintln!("{}", sc.to_text());
            sc
        }
    };
    let trace = run(&sc, Mutant::None);
    if std::env::var("MODEL_REPLAY_TRACE").is_ok_and(|v| v == "1") {
        print_trace(&trace);
    }
    let found = check_trace(&trace, &CheckConfig::plan_defaults());
    eprintln!("{} steps, {} violations", trace.steps.len(), found.len());
    for v in &found {
        eprintln!("{v}");
    }
}
