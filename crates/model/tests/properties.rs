//! The model against itself: random scenarios played by the naive sync
//! (tests/common) must satisfy every checker. A failure is shrunk and
//! printed as scenario text, ready for the seed archive.
//!
//! The number of seeds is one explicit setting: `MODEL_SEEDS` (the CI run
//! keeps the default small; longer runs set it). Three more, each
//! optional and explicit: `MODEL_FIRST_SEED` (where the span starts),
//! `MODEL_REQUIRE_CELLS=1` (every cell of the decision table, and every
//! cell of outside storage, must be reached by the span: the coverage
//! gate of sync.md 3.5 and 7.2, for the nightly size) and `MODEL_DIGESTS=<file>` (per seed, digests of the
//! scenario, of every step and of the findings, written to that file, so
//! that two runs in two processes can be compared byte for byte: I13).

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use common::{Mutant, run, run_with_cells};
use hearth_sync_model::check::{
    CheckConfig, Guarantee, Violation, check_i13, check_trace, outside_changes,
};
use hearth_sync_model::generate::{GenConfig, generate, op_histogram};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::shrink::shrink;

/// How many seeds this run tries: `MODEL_SEEDS`, else 100.
/// A seed that takes longer than this (generation, run, check and any
/// shrink together) is reported with where its time went.
const SLOW: std::time::Duration = std::time::Duration::from_secs(20);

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

/// The run's trace and the cells its merges reached, or `None` when the
/// stand-in panicked.
fn run_counted(sc: &Scenario) -> Option<(hearth_sync_model::trace::Trace, BTreeSet<String>)> {
    std::panic::catch_unwind(|| run_with_cells(sc, Mutant::None)).ok()
}

/// A digest of what `value`'s `Debug` form says, for comparing two runs
/// in two processes. `DefaultHasher::new` uses fixed keys, so the same
/// text gives the same digest in every process of one build.
fn digest(value: &impl std::fmt::Debug) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    format!("{value:?}").hash(&mut h);
    h.finish()
}

// One run over the span and its report: what was played, what failed
// and shrunk, the cells reached, the digests. Split, the report's parts
// would each need the whole run handed to them.
#[allow(clippy::too_many_lines)]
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
    let mut cells: BTreeSet<String> = BTreeSet::new();
    let mut accepted = 0usize;
    let mut digests = String::new();
    for seed in first_seed()..first_seed() + seeds() {
        let started = std::time::Instant::now();
        let sc = generate(seed, &cfg);
        let Some((trace, reached)) = run_counted(&sc) else {
            let _ = writeln!(
                digests,
                "seed {seed} scenario {:016x} panicked",
                digest(&sc.to_text())
            );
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
        cells.extend(reached);
        accepted += outside_changes(&trace).len();
        steps += trace.steps.len();
        longest = longest.max((trace.steps.len(), seed));
        settles += trace
            .steps
            .iter()
            .filter(|s| matches!(s.event, hearth_sync_model::trace::Event::Settled))
            .count();
        exact += hearth_sync_model::outcome::exact_windows(&trace).1;
        let ran = started.elapsed();
        let found = check_trace(&trace, &CheckConfig::plan_defaults());
        let checking = started.elapsed().saturating_sub(ran);
        let _ = writeln!(
            digests,
            "seed {seed} scenario {:016x} start {:016x} steps {} trace {:016x} log {:016x} findings {}",
            digest(&sc.to_text()),
            digest(&trace.start),
            trace.steps.len(),
            digest(&trace.steps),
            digest(&trace.log),
            found.len()
        );
        for v in &found {
            let _ = writeln!(digests, "  {v}");
        }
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
        // A seed that takes long is named with where its time went, so
        // that a span that does not finish can be read (a slow run, a
        // slow check or a slow shrink).
        if started.elapsed() > SLOW {
            eprintln!(
                "slow seed {seed}: {} steps; run {ran:?}, check {:?}, shrink {:?}",
                trace.steps.len(),
                checking,
                started.elapsed().saturating_sub(ran + checking)
            );
        }
        scenarios.push(sc);
    }
    eprintln!(
        "{} scenarios, {steps} steps checked, {settles} settled points, {exact} of them against the exact outcome",
        scenarios.len()
    );
    eprintln!("longest run: {} steps (seed {})", longest.0, longest.1);
    eprintln!("removals passed as the accepted risk of R52 (R54) (outside_change): {accepted}");
    // The decision table's cells and outside storage's (R56).
    let mut all = hearth_sync_model::reconcile::all_cells();
    all.extend(common::outside_cells());
    let missing: Vec<&String> = all.iter().filter(|c| !cells.contains(*c)).collect();
    eprintln!(
        "cells of the decision table reached: {} of {}; not reached: {missing:?}",
        all.iter().filter(|c| cells.contains(*c)).count(),
        all.len()
    );
    eprintln!(
        "rules reached: {:?}",
        cells
            .iter()
            .filter(|c| c.starts_with("rule:"))
            .collect::<Vec<_>>()
    );
    if let Ok(path) = std::env::var("MODEL_DIGESTS") {
        std::fs::write(&path, &digests).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    if std::env::var("MODEL_REQUIRE_CELLS").is_ok_and(|v| v == "1") {
        assert!(
            missing.is_empty(),
            "the span reaches no scenario for the cells {missing:?} (sync.md 3.5: coverage of cells is a gate)"
        );
    }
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

/// I13 within one process: a seed gives one scenario, one log, one trace
/// and one set of findings. (Across two processes: `MODEL_DIGESTS`, run
/// twice and compared, the review's note 33.)
#[test]
fn same_scenario_same_log() {
    for seed in 0..20 {
        let sc = generate(seed, &GenConfig::small());
        assert_eq!(sc.to_text(), generate(seed, &GenConfig::small()).to_text());
        let a = run(&sc, Mutant::None);
        let b = run(&sc, Mutant::None);
        assert_eq!(check_i13(&a.log, &b.log), None, "seed {seed}");
        assert_eq!(digest(&a.steps), digest(&b.steps), "seed {seed}");
        let cfg = CheckConfig::plan_defaults();
        assert_eq!(check_trace(&a, &cfg), check_trace(&b, &cfg), "seed {seed}");
    }
}
