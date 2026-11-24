//! `hearth-sim`: the simulator's command line.
//!
//!     hearth-sim quick                  the set for every commit
//!     hearth-sim merge                  the set before a merge
//!     hearth-sim nightly --first N --count M
//!     hearth-sim run FILE...            run scenario files (the corpus)
//!     hearth-sim replay FILE            run one file, print its log
//!     hearth-sim archive                replay the seed archive
//!     hearth-sim determinism --count M  each seed twice, logs compared
//!     hearth-sim seeds N... [--from-model] run given seeds, print findings
//!                                       and the scenario text
//!     hearth-sim hunt --count M         named scenarios, then seeds, until
//!                                       the first failure (the mutation
//!                                       check: tools/mutants.py)
//!
//! Options: `--first`, `--count`, `--archive DIR` (save failures there),
//! `--commit SHA` (written into saved failures), `--model` (run the
//! reference model's checkers too, and take half the scenarios from its
//! generator; needs the feature `model`). Exit status 1 when anything
//! failed. The budgets of each set are in docs/sim.md.

use std::path::PathBuf;
use std::process::ExitCode;

use hearth_sync_sim::archive;
use hearth_sync_sim::campaign::{CampaignConfig, Stats, campaign, judged};
use hearth_sync_sim::run::RunConfig;
use hearth_sync_sim::scenario::Scenario;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn num(args: &[String], name: &str, default: u64) -> u64 {
    arg(args, name)
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn print_stats(label: &str, first: u64, st: &Stats) {
    println!(
        "{label}: seeds {first}..{} : {} scenarios, {} engine steps, {} requests, {} crashes, {} settles, {} failed",
        first + st.scenarios,
        st.scenarios,
        st.steps,
        st.requests,
        st.crashes,
        st.settles,
        st.failures.len()
    );
    for f in &st.failures {
        println!(
            "FAILED seed {} ({:?}): {} [{:?}] {}\n  shrunk {} -> {} ops, replays exactly: {}, archived: {}",
            f.seed,
            f.source,
            f.finding.guarantee,
            f.finding.judge,
            f.finding.detail,
            f.ops.0,
            f.ops.1,
            f.replays_exactly,
            f.archived
                .as_ref()
                .map_or("no".into(), |p| p.display().to_string())
        );
    }
    for d in &st.disagreements {
        println!("JUDGES DISAGREE {d}");
    }
}

fn run_files(files: &[String], cfg: &RunConfig, model: bool, verbose: bool) -> bool {
    let mut ok = true;
    let (mut steps, mut runs) = (0, 0);
    for f in files {
        // A generated named scenario (the names corpus) by its name, or a
        // file.
        let generated = hearth_sync_sim::generate::names_scenarios()
            .into_iter()
            .find(|(n, _)| n == f)
            .map(|(_, s)| s.to_text());
        let text = match generated.map_or_else(|| std::fs::read_to_string(f), Ok) {
            Ok(t) => t,
            Err(e) => {
                println!("{f}: {e}");
                ok = false;
                continue;
            }
        };
        let sc = match Scenario::parse(&text) {
            Ok(s) => s,
            Err(e) => {
                println!("{f}: {e}");
                ok = false;
                continue;
            }
        };
        let r = judged(&sc, cfg, model);
        runs += 1;
        steps += r.steps;
        if verbose {
            for l in &r.log {
                println!("{l}");
            }
        }
        if r.failed() {
            ok = false;
            println!("FAILED {f}\n{}", r.summary(5));
        } else {
            println!("ok {f} ({} steps)", r.steps);
        }
    }
    println!("{runs} scenario files, {steps} engine steps");
    ok
}

/// Runs the named scenarios, the names corpus, then generated seeds (the
/// model's and the simulator's in turn), and stops at the first failure,
/// saying after how many scenarios and by which judge it was caught.
fn hunt(count: u64, cfg: &RunConfig, model: bool) -> ExitCode {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios");
    let mut named: Vec<(String, Scenario)> = Vec::new();
    let mut stack = vec![root];
    let mut paths = Vec::new();
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "txt")
                && !p.ends_with("known-failures.txt")
            {
                paths.push(p);
            }
        }
    }
    paths.sort();
    for p in paths {
        if let Some(sc) = std::fs::read_to_string(&p)
            .ok()
            .and_then(|t| Scenario::parse(&t).ok())
        {
            named.push((p.display().to_string(), sc));
        }
    }
    named.extend(hearth_sync_sim::generate::names_scenarios());
    let seeds = (0..count).map(|seed| {
        let src = if model && seed % 2 == 1 {
            hearth_sync_sim::campaign::Source::Model
        } else {
            hearth_sync_sim::campaign::Source::Sim
        };
        (
            format!("seed {seed} ({src:?})"),
            hearth_sync_sim::campaign::scenario(seed, src),
        )
    });
    for (i, (name, sc)) in named.into_iter().chain(seeds).enumerate() {
        let r = judged(&sc, cfg, model);
        if let Some(f) = r.findings.first() {
            println!(
                "CAUGHT after {} scenarios ({name}): {} [{:?}] {}",
                i + 1,
                f.guarantee,
                f.judge,
                f.detail
            );
            let judges: std::collections::BTreeSet<String> = r
                .findings
                .iter()
                .map(|f| format!("{} [{:?}]", f.guarantee, f.judge))
                .collect();
            println!("all judges in that run: {judges:?}");
            return ExitCode::FAILURE;
        }
    }
    println!("NOT CAUGHT in {count} seeds and every named scenario");
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().cloned().unwrap_or_default();
    let model = args.iter().any(|a| a == "--model");
    let run_cfg = RunConfig::default();
    let (first, count, label) = match cmd.as_str() {
        "quick" => (
            num(&args, "--first", 0),
            num(&args, "--count", 200),
            "quick",
        ),
        "merge" => (
            num(&args, "--first", 0),
            num(&args, "--count", 2000),
            "merge",
        ),
        "nightly" => (
            num(&args, "--first", 0),
            num(&args, "--count", 100_000),
            "nightly",
        ),
        "run" | "replay" => {
            let files: Vec<String> = args[1..]
                .iter()
                .filter(|a| !a.starts_with("--"))
                .cloned()
                .collect();
            return if run_files(&files, &run_cfg, model, cmd == "replay") {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        "archive" => {
            let dir = arg(&args, "--archive")
                .map(PathBuf::from)
                .unwrap_or_else(archive::default_dir);
            let items = match archive::load(&dir) {
                Ok(i) => i,
                Err(e) => {
                    println!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let mut ok = true;
            for a in items {
                let r = judged(&a.scenario, &run_cfg, model);
                let status = match (a.fixed, r.failed()) {
                    (true, true) => {
                        ok = false;
                        "REGRESSED"
                    }
                    (true, false) => "ok (fixed)",
                    (false, true) => "still open",
                    (false, false) => "PASSES NOW: mark it fixed",
                };
                println!("{}: {status} {}", a.name, r.summary(1));
            }
            return if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        "seeds" => {
            let source = if args.iter().any(|a| a == "--from-model") {
                hearth_sync_sim::campaign::Source::Model
            } else {
                hearth_sync_sim::campaign::Source::Sim
            };
            let mut ok = true;
            for s in args[1..].iter().filter_map(|a| a.parse::<u64>().ok()) {
                let sc = hearth_sync_sim::campaign::scenario(s, source);
                let r = judged(&sc, &run_cfg, model);
                println!(
                    "== seed {s} ({source:?}): {} steps, {} findings\n{}",
                    r.steps,
                    r.findings.len(),
                    r.summary(8)
                );
                if r.failed() {
                    ok = false;
                    println!("{}", sc.to_text());
                }
            }
            return if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        "hunt" => return hunt(num(&args, "--count", 500), &run_cfg, model),
        "determinism" => {
            let first = num(&args, "--first", 0);
            let count = num(&args, "--count", 50);
            let mut bad = 0;
            for seed in first..first + count {
                let sc = hearth_sync_sim::campaign::scenario(
                    seed,
                    hearth_sync_sim::campaign::Source::Sim,
                );
                let a = judged(&sc, &run_cfg, model);
                let b = judged(&sc, &run_cfg, model);
                if a.log != b.log {
                    bad += 1;
                    println!("I13: seed {seed} gave two different logs");
                }
            }
            println!("determinism: {count} seeds run twice, {bad} differed");
            return if bad == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        _ => {
            println!(
                "usage: hearth-sim quick|merge|nightly|run|replay|archive|determinism [options] (see docs/sim.md)"
            );
            return ExitCode::FAILURE;
        }
    };
    let cfg = CampaignConfig {
        first_seed: first,
        count,
        run: run_cfg,
        shrink_budget: num(&args, "--shrink", 300) as usize,
        archive: arg(&args, "--archive").map(PathBuf::from),
        commit: arg(&args, "--commit").unwrap_or_else(|| "unknown".into()),
        model_judge: model,
        model_scenarios: model,
    };
    let st = campaign(&cfg, |st, seed| {
        if st.scenarios % 100 == 0 {
            eprintln!(
                "{label}: {} scenarios (seed {seed}), {} failed",
                st.scenarios,
                st.failures.len()
            );
        }
    });
    print_stats(label, first, &st);
    if st.failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
