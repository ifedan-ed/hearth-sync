//! The model against itself: random scenarios played by the naive sync
//! (tests/common) must satisfy every checker. A failure is shrunk and
//! printed as scenario text, ready for the seed archive.
//!
//! The number of seeds is one explicit setting: `MODEL_SEEDS` (the CI run
//! keeps the default small; longer runs set it).

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

mod common;

use std::collections::BTreeMap;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_i13, check_trace};
use hearth_sync_model::generate::{GenConfig, generate, op_histogram};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::shrink::shrink;

/// How many seeds this run tries: `MODEL_SEEDS`, else 100.
fn seeds() -> u64 {
    match std::env::var("MODEL_SEEDS") {
        Ok(v) => v
            .parse()
            .unwrap_or_else(|_| panic!("MODEL_SEEDS must be a number, got {v:?}")),
        Err(_) => 100,
    }
}

/// The first seed: `MODEL_FIRST_SEED`, else 0 (to spread long runs).
fn first_seed() -> u64 {
    match std::env::var("MODEL_FIRST_SEED") {
        Ok(v) => v
            .parse()
            .unwrap_or_else(|_| panic!("MODEL_FIRST_SEED must be a number, got {v:?}")),
        Err(_) => 0,
    }
}

/// What kind of failure a violation is: its guarantee and the first
/// words of what was expected, without the particulars (a word holding a
/// digit is a content, a count or a path). A shrunk scenario must show
/// the same kind, or shrinking wanders to another fault of the same
/// guarantee and hides the one that was found.
fn kind(v: &Violation) -> (Guarantee, String) {
    let words: Vec<&str> = v
        .expected
        .split(' ')
        .filter(|w| !w.chars().any(|c| c.is_ascii_digit()))
        .take(4)
        .collect();
    (v.guarantee, words.join(" "))
}

fn violations(sc: &Scenario) -> Vec<Violation> {
    match run_caught(sc) {
        Some(t) => check_trace(&t, &CheckConfig::plan_defaults()),
        None => Vec::new(),
    }
}

/// The run's trace, or `None` when the stand-in panicked (a fault of the
/// test code or of the model's merge, shrunk and shown like any other).
fn run_caught(sc: &Scenario) -> Option<hearth_sync_model::trace::Trace> {
    std::panic::catch_unwind(|| run(sc, Mutant::None)).ok()
}

#[test]
fn naive_sync_satisfies_every_checker() {
    let cfg = GenConfig::small();
    let mut scenarios = Vec::new();
    let mut steps = 0usize;
    let (mut settles, mut exact) = (0usize, 0usize);
    // The first failing seed of each guarantee, shrunk: one run shows
    // every kind of failure at once.
    // With MODEL_REPORT_EVERY=1, every failing seed is shrunk and shown.
    let every = std::env::var("MODEL_REPORT_EVERY").is_ok_and(|v| v == "1");
    let key = |g: Option<Guarantee>, seed: u64| (g, if every { seed } else { 0 });
    let mut failures: BTreeMap<(Option<Guarantee>, u64), String> = BTreeMap::new();
    // Every failing seed by guarantee, so one run shows how far a fault
    // reaches (`None`: the run panicked).
    let mut failing: BTreeMap<Option<Guarantee>, Vec<u64>> = BTreeMap::new();
    let mut longest = (0usize, 0u64);
    for seed in first_seed()..first_seed() + seeds() {
        let sc = generate(seed, &cfg);
        let Some(trace) = run_caught(&sc) else {
            failing.entry(None).or_default().push(seed);
            failures.entry(key(None, seed)).or_insert_with(|| {
                let small = shrink(&sc, |s| run_caught(s).is_none(), 3000);
                format!(
                    "seed {seed}: the run panicked\nshrunk scenario:\n{}",
                    small.to_text()
                )
            });
            continue;
        };
        steps += trace.steps.len();
        longest = longest.max((trace.steps.len(), seed));
        settles += trace
            .steps
            .iter()
            .filter(|s| matches!(s.event, hearth_sync_model::trace::Event::Settled))
            .count();
        exact += hearth_sync_model::outcome::exact_windows(&trace).1;
        let found = check_trace(&trace, &CheckConfig::plan_defaults());
        for g in found
            .iter()
            .map(|v| v.guarantee)
            .collect::<std::collections::BTreeSet<_>>()
        {
            failing.entry(Some(g)).or_default().push(seed);
        }
        for v in &found {
            if failures.contains_key(&key(Some(v.guarantee), seed)) {
                continue;
            }
            let g = v.guarantee;
            let wanted = kind(v);
            // A shrunk scenario must still be one a runner may play (no
            // pause left unconfirmed), or it shows another failure.
            let small = shrink(
                &sc,
                |s| {
                    let v = violations(s);
                    v.iter().any(|v| kind(v) == wanted)
                        && (g == Guarantee::Runner
                            || v.iter().all(|v| v.guarantee != Guarantee::Runner))
                },
                3000,
            );
            let again = violations(&small);
            failures.insert(
                key(Some(g), seed),
                format!(
                    "seed {seed}: {v}\nshrunk scenario:\n{}its violations:\n{}\n",
                    small.to_text(),
                    again
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
            );
        }
        scenarios.push(sc);
    }
    eprintln!(
        "{} scenarios, {steps} steps checked, {settles} settled points, {exact} of them against the exact outcome",
        scenarios.len()
    );
    eprintln!("longest run: {} steps (seed {})", longest.0, longest.1);
    for (g, seeds) in &failing {
        let what = g.map_or("panic".to_string(), |g| g.to_string());
        eprintln!("failing seeds, {what}: {seeds:?}");
    }
    for (kind, n) in op_histogram(&scenarios) {
        eprintln!("  {n:6}  {kind}");
    }
    assert!(
        failures.is_empty(),
        "\n{}",
        failures.into_values().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn same_scenario_same_log() {
    for seed in 0..20 {
        let sc = generate(seed, &GenConfig::small());
        let a = run(&sc, Mutant::None);
        let b = run(&sc, Mutant::None);
        assert_eq!(check_i13(&a.log, &b.log), None, "seed {seed}");
    }
}
