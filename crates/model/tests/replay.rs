//! Replays one scenario with the naive sync and prints what the checkers
//! say, for reading a failure by hand.
//!
//! Three explicit settings, all optional. `MODEL_REPLAY` is the path of
//! a scenario text file (docs/model.md, "The scenario format"), or of a
//! folder, whose `*.txt` files are then replayed one after the other in
//! the order of their names; `MODEL_REPLAY_SEED` is a seed of the
//! generator, whose scenario is printed first, unshrunk. Without either
//! the test does nothing; with both it refuses to guess.
//! `MODEL_REPLAY_TRACE=1` also prints every step with what it changed.
//!
//! Invariant: this file judges nothing. It never fails for a violation
//! (the property and regression tests do that); it fails only when the
//! file cannot be read as a scenario or a setting is malformed.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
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
    if before.server.kept != after.server.kept {
        out.push(format!("    hearth kept {:?}", after.server.kept));
    }
    for (name, a) in &after.devices {
        let Some(b) = before.devices.get(name) else {
            continue;
        };
        tree_changes(&format!("{name} disk"), &b.tree, &a.tree, &mut out);
        tree_changes(&format!("{name} synced"), &b.synced, &a.synced, &mut out);
        if b.listed != a.listed {
            out.push(format!("    {name} listed {:?}", a.listed));
        }
        if b.recovered != a.recovered {
            out.push(format!("    {name} recovered {:?}", a.recovered));
        }
        if b.trash != a.trash {
            out.push(format!("    {name} computer's trash {:?}", a.trash));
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

/// Reads one scenario file.
fn read(path: &std::path::Path) -> Scenario {
    let shown = path.display();
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{shown}: {e}"));
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{shown}: {e}"))
}

/// The scenarios `MODEL_REPLAY` names, each with a name to print: the
/// file itself, or every `*.txt` of the folder in the order of the names.
fn named(path: &str) -> Vec<(String, Scenario)> {
    let path = std::path::Path::new(path);
    if !path.is_dir() {
        return vec![(path.display().to_string(), read(path))];
    }
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    files
        .iter()
        .map(|file| (file.display().to_string(), read(file)))
        .collect()
}

#[test]
fn replay() {
    let scenarios = match (
        std::env::var("MODEL_REPLAY"),
        std::env::var("MODEL_REPLAY_SEED"),
    ) {
        (Err(_), Err(_)) => return,
        (Ok(_), Ok(_)) => panic!("set MODEL_REPLAY or MODEL_REPLAY_SEED, not both"),
        (Ok(path), Err(_)) => named(&path),
        (Err(_), Ok(seed)) => {
            let seed: u64 = seed
                .parse()
                .unwrap_or_else(|_| panic!("MODEL_REPLAY_SEED must be a number, got {seed:?}"));
            let sc = generate(seed, &GenConfig::small());
            eprintln!("{}", sc.to_text());
            vec![(format!("seed {seed}"), sc)]
        }
    };
    let show_steps = std::env::var("MODEL_REPLAY_TRACE").is_ok_and(|v| v == "1");
    for (name, sc) in &scenarios {
        eprintln!("== {name}");
        // A run that panics is a fault of the stand-in or of the merge:
        // said, and the next scenario is still played.
        let Ok(trace) = std::panic::catch_unwind(|| run(sc, Mutant::None)) else {
            eprintln!("the run panicked");
            continue;
        };
        if show_steps {
            print_trace(&trace);
        }
        let found = check_trace(&trace, &CheckConfig::plan_defaults());
        eprintln!("{} steps, {} violations", trace.steps.len(), found.len());
        for v in &found {
            eprintln!("{v}");
        }
    }
}
