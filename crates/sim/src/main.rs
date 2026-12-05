//! `hearth-sim`: the simulator's command line.
//!
//! ```text
//! hearth-sim quick                  the set for every commit
//! hearth-sim merge                  the set before a merge
//! hearth-sim nightly --first N --count M
//! hearth-sim named                  every named scenario
//! hearth-sim run FILE...            run scenario files
//! hearth-sim replay FILE            run one file, print its log
//! hearth-sim archive                replay the seed archive
//! hearth-sim determinism --count M  each seed twice, logs compared
//! hearth-sim seeds N... [--from-model] [--tail K]
//!                                   run given seeds, print findings, the
//!                                   scenario text and the last K telling
//!                                   lines of the log
//! hearth-sim hunt --count M         named scenarios, then seeds: every
//!                                   outcome, compared with a baseline
//!                                   (the mutation check: tools/mutants.py)
//! hearth-sim series A... then B...  several of the commands above, each
//!                                   with its own options, one after
//!                                   another in one process
//! ```
//!
//! Options: `--first`, `--count`, `--shrink N` (runs of the shrinker per
//! failure), `--archive DIR` (save failures there), `--commit SHA`
//! (written into saved failures), `--print-shrunk` (print each failure's
//! shrunk scenario after a set's results), `--model` (run the reference model's
//! checkers too, and take half the scenarios from its generator; needs
//! the feature `model`), `--expect FILE` (a list of expected failures:
//! the command fails on any difference from it, and only then),
//! `--write-expected FILE` (write the list this run would expect),
//! `--baseline FILE` and `--write-baseline FILE` for `hunt`. Exit status
//! 1 when anything failed that was not expected, 2 when the command line
//! is wrong. The budgets of each set are in docs/sim.md.
//!
//! Invariants: an option that is given must be well formed (a count that
//! is not a number is an error, never the default); a file that should
//! be a scenario and is not is an error, never skipped.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hearth_sync_sim::archive;
use hearth_sync_sim::campaign::{
    CampaignConfig, Source, Stats, campaign, judged, scenario, source_of,
};
use hearth_sync_sim::corpus;
use hearth_sync_sim::expected::Expected;
use hearth_sync_sim::finding::Outcome;
use hearth_sync_sim::run::RunConfig;
use hearth_sync_sim::scenario::Scenario;

/// What went wrong with a command: its message and exit status.
type Failed = (String, u8);

fn usage(msg: impl Into<String>) -> Failed {
    (msg.into(), 2)
}

/// The value after an option, if the option is given.
fn arg(args: &[String], name: &str) -> Result<Option<String>, Failed> {
    match args.iter().position(|a| a == name) {
        None => Ok(None),
        Some(i) => match args.get(i + 1) {
            Some(v) if !v.starts_with("--") => Ok(Some(v.clone())),
            _ => Err(usage(format!("{name} needs a value"))),
        },
    }
}

/// A numeric option, or its default when it is not given.
fn num(args: &[String], name: &str, default: u64) -> Result<u64, Failed> {
    match arg(args, name)? {
        None => Ok(default),
        Some(s) => s
            .parse()
            .map_err(|_| usage(format!("{name} needs a number, got {s:?}"))),
    }
}

fn read_expected(path: &str) -> Result<Expected, Failed> {
    let text = std::fs::read_to_string(path).map_err(|e| usage(format!("{path}: {e}")))?;
    Expected::parse(&text).map_err(|e| usage(format!("{path}: {e}")))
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
    println!(
        "{label}: the model judged {} runs and had no words for {}; numbered faults: {} armed, {} happened",
        st.model_judged, st.model_unjudged, st.faults_armed, st.faults_fired
    );
    println!(
        "{label}: power cuts that took batches from the database: {} in {} runs",
        st.db_cuts_losing, st.db_cut_runs
    );
    for f in &st.failures {
        println!(
            "FAILED seed {} ({:?}): {}\n  {}\n  shrunk {} -> {} ops, replays exactly: {}, archived: {}",
            f.seed,
            f.source,
            f.outcome,
            f.finding.line(),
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

/// Ends a set of runs: against a list of expected failures when one is
/// given (every difference is printed and fails), else any failure fails.
/// A seed set (`seeds`: the range it ran) is held to the list's lines of
/// its own seeds only (`Expected::for_seeds`), so a range may be run in
/// parts side by side, each against the whole range's list.
fn conclude(
    args: &[String],
    label: &str,
    results: &BTreeMap<String, Outcome>,
    seeds: Option<&std::ops::Range<u64>>,
) -> Result<(), Failed> {
    let list = match arg(args, "--expect")? {
        Some(path) => {
            let whole = read_expected(&path)?;
            Some(match seeds {
                Some(r) => whole.for_seeds(r),
                None => whole,
            })
        }
        None => None,
    };
    if let Some(path) = arg(args, "--write-expected")? {
        let text = list.clone().unwrap_or_default().rewrite(results);
        std::fs::write(&path, text).map_err(|e| usage(format!("{path}: {e}")))?;
        println!("{label}: wrote {path}");
    }
    let failed = results.values().filter(|o| !o.passed()).count();
    match list {
        Some(list) => {
            let diffs = list.check(results);
            for d in &diffs {
                println!("UNEXPECTED {d}");
            }
            println!(
                "{label}: {failed} of {} failed, {} listed as expected, {} differences from the list",
                results.len(),
                list.0.len(),
                diffs.len()
            );
            if diffs.is_empty() {
                Ok(())
            } else {
                Err((
                    format!("{label}: differs from its list of expected failures"),
                    1,
                ))
            }
        }
        None if failed == 0 => Ok(()),
        None => Err((format!("{label}: {failed} failed"), 1)),
    }
}

fn run_files(
    files: &[String],
    model: bool,
    verbose: bool,
    model_trace: bool,
) -> Result<(), Failed> {
    let mut failed = 0;
    let (mut steps, mut runs) = (0, 0);
    for f in files {
        // A generated named scenario (the names corpus) by its name, or a
        // file.
        let generated = hearth_sync_sim::generate::generated_named()
            .into_iter()
            .find(|(n, _)| n == f)
            .map(|(_, s)| s.to_text());
        let text = match generated {
            Some(t) => t,
            None => std::fs::read_to_string(f).map_err(|e| usage(format!("{f}: {e}")))?,
        };
        let sc = Scenario::parse(&text).map_err(|e| usage(format!("{f}: {e}")))?;
        // An archived seed (its `# status:` line, crates/sim/seeds/) is a
        // shrunk generated scenario: it runs as the archive test runs it,
        // with acts and faults that may come to nothing (the shrinker
        // keeps such an act when taking it out changes the run). Every
        // other file is a named scenario, held to all it says.
        let archived = text.lines().any(|l| l.starts_with("# status:"));
        let cfg = RunConfig {
            model_trace,
            ..if archived {
                RunConfig::generated()
            } else {
                RunConfig::named()
            }
        };
        let r = judged(&sc, &cfg, model);
        runs += 1;
        steps += r.steps;
        if verbose {
            for l in &r.log {
                println!("{l}");
            }
        }
        if r.failed() {
            failed += 1;
            println!("FAILED {f}: {}\n{}", r.outcome(), r.summary(8));
        } else {
            println!("ok {f} ({} steps)", r.steps);
        }
    }
    println!("{runs} scenario files, {steps} engine steps");
    if failed == 0 {
        Ok(())
    } else {
        Err((format!("{failed} failed"), 1))
    }
}

/// Every named scenario, against the list of expected failures.
fn named(args: &[String], model: bool) -> Result<(), Failed> {
    let cfg = RunConfig::named();
    let all = corpus::named(&corpus::default_dir()).map_err(usage)?;
    let mut st = Stats::default();
    for (name, sc) in &all {
        let r = judged(sc, &cfg, model);
        st.count(&r);
        // The two judges of the durability boundary, where they differ.
        for d in &r.disagreements {
            st.disagreements.push(format!("{name}: {d}"));
        }
        if r.failed() {
            println!("FAILED {name}: {}\n{}", r.outcome(), r.summary(3));
        }
        st.results.insert(name.clone(), r.outcome());
    }
    print_stats("named", 0, &st);
    conclude(args, "named", &st.results, None)
}

/// The scenarios the mutation check runs: every named one, then seeds.
fn hunt_set(count: u64, model: bool) -> Result<Vec<(String, Scenario, RunConfig)>, Failed> {
    let mut all: Vec<(String, Scenario, RunConfig)> = corpus::named(&corpus::default_dir())
        .map_err(usage)?
        .into_iter()
        .map(|(n, s)| (n, s, RunConfig::named()))
        .collect();
    for seed in 0..count {
        let src = source_of(seed, model);
        all.push((
            format!("seed-{seed}"),
            scenario(seed, src),
            RunConfig::generated(),
        ));
    }
    Ok(all)
}

/// The mutation check's run: the outcome of every named scenario and of
/// `count` seeds, written as a baseline (on the unmutated engine) or
/// compared with one. A mutant is caught only by a scenario whose
/// outcome differs from the baseline's: a failure the unmutated engine
/// has too proves nothing (finding 27 of the review).
fn hunt(args: &[String], model: bool) -> Result<(), Failed> {
    let count = num(args, "--count", 100)?;
    let mut results: BTreeMap<String, Outcome> = BTreeMap::new();
    for (name, sc, cfg) in hunt_set(count, model)? {
        results.insert(name, judged(&sc, &cfg, model).outcome());
    }
    if let Some(path) = arg(args, "--write-baseline")? {
        let mut text = String::new();
        for (n, o) in &results {
            let _ = writeln!(text, "{n}\t{o}");
        }
        std::fs::write(&path, text).map_err(|e| usage(format!("{path}: {e}")))?;
        let failing = results.values().filter(|o| !o.passed()).count();
        println!(
            "BASELINE {} scenarios, {failing} of them failing, written to {path}",
            results.len()
        );
        return Ok(());
    }
    let path = arg(args, "--baseline")?
        .ok_or_else(|| usage("hunt needs --baseline FILE or --write-baseline FILE"))?;
    let text = std::fs::read_to_string(&path).map_err(|e| usage(format!("{path}: {e}")))?;
    let mut baseline: BTreeMap<String, Outcome> = BTreeMap::new();
    for line in text.lines() {
        let (name, outcome) = line
            .split_once('\t')
            .ok_or_else(|| usage(format!("{path}: bad line {line:?}")))?;
        let outcome = Outcome::parse(outcome).map_err(|e| usage(format!("{path}: {e}")))?;
        baseline.insert(name.to_owned(), outcome);
    }
    if baseline.keys().ne(results.keys()) {
        return Err(usage(format!(
            "{path}: the baseline is not of this set of scenarios (other count, or scenarios added)"
        )));
    }
    let mut caught = 0;
    for (name, now) in &results {
        let was = &baseline[name];
        if was != now {
            caught += 1;
            println!("CAUGHT BY {name}: baseline {was}; now {now}");
        }
    }
    if caught == 0 {
        println!(
            "NOT CAUGHT: all {} scenarios end as on the unmutated engine",
            results.len()
        );
        Ok(())
    } else {
        Err((format!("CAUGHT by {caught} scenarios"), 1))
    }
}

fn replay_archive(args: &[String], model: bool) -> Result<(), Failed> {
    let dir = arg(args, "--archive")?.map_or_else(archive::default_dir, PathBuf::from);
    let items = archive::load(&dir).map_err(usage)?;
    let cfg = RunConfig::generated();
    let mut wrong = 0;
    for a in &items {
        let got = judged(&a.scenario, &cfg, model).outcome();
        if got == a.expected {
            println!("{}: as expected ({got})", a.name);
        } else {
            wrong += 1;
            println!("{}: expected {}, got {got}", a.name, a.expected);
        }
    }
    if wrong == 0 {
        Ok(())
    } else {
        Err((
            format!("{wrong} archived seeds do not replay as written"),
            1,
        ))
    }
}

fn seeds(args: &[String], model: bool) -> Result<(), Failed> {
    let source = if args.iter().any(|a| a == "--from-model") {
        Source::Model
    } else {
        Source::Sim
    };
    let cfg = RunConfig::generated();
    let tail = usize::try_from(num(args, "--tail", 0)?).unwrap_or(usize::MAX);
    // The seeds are the words that are neither an option nor the value
    // of `--tail`.
    let tail_at = args.iter().position(|a| a == "--tail").map(|i| i + 1);
    let seeds = args
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(i, a)| !a.starts_with("--") && Some(*i) != tail_at)
        .map(|(_, a)| a);
    let mut failed = 0;
    for a in seeds {
        let s: u64 = a.parse().map_err(|_| usage(format!("not a seed: {a:?}")))?;
        let sc = scenario(s, source);
        let r = judged(&sc, &cfg, model);
        println!(
            "== seed {s} ({source:?}): {} steps, {}\n{}",
            r.steps,
            r.outcome(),
            r.summary(8)
        );
        if r.failed() {
            failed += 1;
            println!("{}", sc.to_text());
            // The last lines of the log that say something: what led to
            // the first finding (a run stops there). A line repeated
            // (the same but for its tick, as a loop repeats a request) is
            // shown once with its count, so a loop's thousand lines do
            // not hide what came before it (review N24).
            let telling = collapse_repeats(r.log.iter().filter(|l| {
                !(l.ends_with(": worked") || l.ends_with(": quiet") || l.ends_with("idle, waited"))
            }));
            for l in telling.iter().skip(telling.len().saturating_sub(tail)) {
                println!("  | {l}");
            }
        }
    }
    if failed == 0 {
        Ok(())
    } else {
        Err((format!("{failed} failed"), 1))
    }
}

fn determinism(args: &[String], model: bool) -> Result<(), Failed> {
    let first = num(args, "--first", 0)?;
    let count = num(args, "--count", 50)?;
    let cfg = RunConfig::generated();
    let mut bad = 0;
    for seed in first..first + count {
        let sc = scenario(seed, source_of(seed, model));
        let a = judged(&sc, &cfg, model);
        let b = judged(&sc, &cfg, model);
        if a.log != b.log {
            bad += 1;
            println!("I13: seed {seed} gave two different logs");
        }
    }
    println!("determinism: {count} seeds run twice, {bad} differed");
    if bad == 0 {
        Ok(())
    } else {
        Err((format!("{bad} seeds are not deterministic"), 1))
    }
}

fn set(
    args: &[String],
    label: &'static str,
    default_count: u64,
    model: bool,
) -> Result<(), Failed> {
    let first = num(args, "--first", 0)?;
    let shrink = num(args, "--shrink", 300)?;
    let cfg = CampaignConfig {
        first_seed: first,
        count: num(args, "--count", default_count)?,
        run: RunConfig::generated(),
        shrink_budget: usize::try_from(shrink).unwrap_or(usize::MAX),
        archive: arg(args, "--archive")?.map(PathBuf::from),
        commit: arg(args, "--commit")?.unwrap_or_else(|| "unknown".into()),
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
    // The shrunk text itself, for a run whose archive folder cannot be
    // read afterwards (a set run on another machine prints all it gives).
    if args.iter().any(|a| a == "--print-shrunk") {
        for f in &st.failures {
            println!("SHRUNK seed {} ({:?}):\n{}", f.seed, f.source, f.shrunk);
        }
    }
    let pinned = pinned_counts(args, label, &st);
    conclude(
        args,
        label,
        &st.results,
        Some(&(cfg.first_seed..cfg.first_seed.saturating_add(cfg.count))),
    )
    .and(pinned)
}

/// Review N12: how many runs the model judged, and how many times the
/// judges disagreed, are held to what a set's caller pins
/// (`--model-judged-at-least <n>`, `--disagreements-at-most <n>`), so a
/// change that quietly takes runs away from the second judge, or makes
/// the judges part, fails the set. Each is checked only when given.
fn pinned_counts(args: &[String], label: &str, st: &Stats) -> Result<(), Failed> {
    let mut wrong = Vec::new();
    if let Some(n) = arg(args, "--model-judged-at-least")? {
        let n: u64 = n
            .parse()
            .map_err(|_| usage(format!("not a count: {n:?}")))?;
        if st.model_judged < n {
            wrong.push(format!(
                "the model judged {} runs, fewer than {n}",
                st.model_judged
            ));
        }
    }
    if let Some(n) = arg(args, "--disagreements-at-most")? {
        let n: usize = n
            .parse()
            .map_err(|_| usage(format!("not a count: {n:?}")))?;
        if st.disagreements.len() > n {
            wrong.push(format!(
                "the judges disagreed {} times, more than {n}",
                st.disagreements.len()
            ));
        }
    }
    if wrong.is_empty() {
        return Ok(());
    }
    for w in &wrong {
        println!("{label}: {w}");
    }
    Err((format!("{label}: {}", wrong.join("; ")), 1))
}

/// Log lines with each run of lines equal but for their tick (`t123 `)
/// written once, followed by how many times it came.
fn collapse_repeats<'a>(lines: impl Iterator<Item = &'a String>) -> Vec<String> {
    let body = |l: &str| -> String {
        match l.split_once(' ') {
            Some((t, rest)) if t.starts_with('t') && t[1..].chars().all(|c| c.is_ascii_digit()) => {
                rest.to_owned()
            }
            _ => l.to_owned(),
        }
    };
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<(String, usize)> = None;
    for l in lines {
        let b = body(l);
        match &mut last {
            Some((prev, n)) if *prev == b => *n += 1,
            _ => {
                if let Some((_, n)) = last.take()
                    && n > 1
                {
                    out.push(format!("    (the line above {n} times in a row)"));
                }
                out.push(l.clone());
                last = Some((b, 1));
            }
        }
    }
    if let Some((_, n)) = last
        && n > 1
    {
        out.push(format!("    (the line above {n} times in a row)"));
    }
    out
}

/// `series A... then B...`: each command in turn, as if given alone, with
/// a line before it that names it. Every command runs whatever the ones
/// before it found; a command line that is wrong stops the series at
/// once. Fails when any command failed, naming each. One process for a
/// whole set of runs: where every run waits its turn for a machine, a set
/// waits once.
fn series(args: &[String]) -> Result<(), Failed> {
    let mut failed = Vec::new();
    for part in args[1..].split(|a| a == "then") {
        if part.first().is_none_or(|c| c == "series") {
            return Err(usage(
                "series needs commands separated by `then`, none of them a series",
            ));
        }
        let name = part.join(" ");
        println!("== series: {name}");
        match command(part) {
            Ok(()) => println!("== passed: {name}"),
            Err((msg, 2)) => return Err(usage(format!("{name}: {msg}"))),
            Err((msg, _)) => {
                println!("{msg}\n== FAILED: {name}");
                failed.push(name);
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err((format!("series: failed: {}", failed.join("; ")), 1))
    }
}

fn command(args: &[String]) -> Result<(), Failed> {
    let cmd = args.first().map_or_default(String::as_str);
    if cmd == "series" {
        return series(args);
    }
    let model = args.iter().any(|a| a == "--model");
    if model && !cfg!(feature = "model") {
        return Err(usage("--model needs a build with the feature `model`"));
    }
    match cmd {
        "quick" => set(args, "quick", 200, model),
        "merge" => set(args, "merge", 2000, model),
        "nightly" => set(args, "nightly", 100_000, model),
        "named" => named(args, model),
        "run" | "replay" => {
            let files: Vec<String> = args[1..]
                .iter()
                .filter(|a| !a.starts_with("--"))
                .cloned()
                .collect();
            // A file, or a generated named scenario by its name (the names
            // corpus, the rulings' and the races' families): asked of the
            // generator itself, so a new family needs no change here.
            let generated: Vec<String> = hearth_sync_sim::generate::generated_named()
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            if files.is_empty()
                || files
                    .iter()
                    .any(|f| !Path::new(f).exists() && !generated.contains(f))
            {
                return Err(usage(format!(
                    "{cmd} needs scenario files, or names of generated scenarios, that exist"
                )));
            }
            // `--model-trace`: the model's trace at every step in the log
            // (shown with `replay`).
            let model_trace = args.iter().any(|a| a == "--model-trace");
            run_files(&files, model, cmd == "replay", model_trace)
        }
        "archive" => replay_archive(args, model),
        "seeds" => seeds(args, model),
        "hunt" => hunt(args, model),
        "determinism" => determinism(args, model),
        _ => Err(usage(
            "usage: hearth-sim quick|merge|nightly|named|run|replay|archive|seeds|hunt|determinism|series [options] (see docs/sim.md)",
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match command(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((msg, status)) => {
            println!("{msg}");
            ExitCode::from(status)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    /// A series runs every command and fails if one failed; a command
    /// line that is wrong, an empty part or a series inside one stops it
    /// as a wrong command line (status 2), never as a failed run.
    #[test]
    fn a_series_runs_each_command_and_refuses_a_wrong_one() {
        let one = "seeds 0";
        assert_eq!(command(&words(one)), Ok(()), "seed 0 passes alone");
        assert_eq!(command(&words(&format!("series {one} then {one}"))), Ok(()));
        for wrong in [
            "series",
            "series seeds 0 then",
            "series series seeds 0",
            "series seeds 0 then no-such-command",
            "series seeds x then seeds 0",
        ] {
            let status = command(&words(wrong)).map_err(|(_, status)| status);
            assert_eq!(status, Err(2), "{wrong}");
        }
        // The message of a wrong command line names the command it was.
        let stopped = command(&words(
            "series archive --archive /no/such/folder then seeds 0",
        ));
        assert!(
            matches!(&stopped, Err((msg, 2)) if msg.starts_with("archive --archive")),
            "{stopped:?}"
        );
    }
}
