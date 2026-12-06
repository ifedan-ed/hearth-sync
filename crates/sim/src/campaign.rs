//! Sets of runs: many scenarios from a range of seeds, each run, judged,
//! and on failure shrunk, archived and replayed once to prove the replay
//! (docs/sync.md 7.3 and 7.11).
//!
//! The sets differ only in size (the budgets in docs/sim.md): `quick` for
//! every commit, `merge` before a merge, `nightly` for the long runs with
//! the seed range recorded in the output. Scenarios alternate between the
//! simulator's own generator (world-level faults) and, with the feature
//! `model`, the reference model's generator.
//!
//! Invariants:
//!
//! - A seed's run is named `seed-<n>` and its result is its `Outcome`;
//!   a set's result is the map of those, which is what a list of expected
//!   failures is checked against (`expected::Expected`).
//! - Every run is counted as judged by the model or not (`Stats`), and
//!   every numbered fault as armed and as having happened or not, so the
//!   share of runs with two judges and of faults met is printed with
//!   every set, never guessed.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::archive;
use crate::finding::Outcome;
use crate::generate::{GenConfig, generate};
use crate::record::NoRecorder;
use crate::run::{Finding, Judge, RunConfig, RunReport, run};
use crate::scenario::Scenario;
use crate::shrink::shrink;

/// Where a scenario came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The simulator's generator.
    Sim,
    /// The reference model's generator.
    Model,
}

/// A campaign's settings.
#[derive(Clone, Debug)]
pub struct CampaignConfig {
    /// The first seed.
    pub first_seed: u64,
    /// How many scenarios.
    pub count: u64,
    /// The runner's settings.
    pub run: RunConfig,
    /// Runs of the shrinker per failure.
    pub shrink_budget: usize,
    /// Where failures are archived (none: not archived).
    pub archive: Option<PathBuf>,
    /// The commit under test, written into archived failures.
    pub commit: String,
    /// Run the reference model's checkers too (needs the feature).
    pub model_judge: bool,
    /// Take every other scenario from the model's generator (needs the
    /// feature).
    pub model_scenarios: bool,
}

/// One failure of a campaign.
#[derive(Clone, Debug)]
pub struct Failure {
    /// The seed.
    pub seed: u64,
    /// Where the scenario came from.
    pub source: Source,
    /// The first finding of the full run.
    pub finding: Finding,
    /// How the full run ended.
    pub outcome: Outcome,
    /// Ops before and after shrinking.
    pub ops: (usize, usize),
    /// The archived file, if archived.
    pub archived: Option<PathBuf>,
    /// The shrunk scenario's text.
    pub shrunk: String,
    /// Whether replaying the shrunk scenario twice gave the same log.
    pub replays_exactly: bool,
}

/// What a campaign did.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// Scenarios run.
    pub scenarios: u64,
    /// Engine steps over all runs (not counting shrinking).
    pub steps: u64,
    /// Requests over all runs.
    pub requests: u64,
    /// Crashes, power cuts and deleted databases simulated.
    pub crashes: u64,
    /// Settles carried out.
    pub settles: u64,
    /// Runs the reference model judged.
    pub model_judged: u64,
    /// Runs it was asked to judge and had no words for.
    pub model_unjudged: u64,
    /// Numbered faults armed over all runs.
    pub faults_armed: u64,
    /// Numbered faults that happened.
    pub faults_fired: u64,
    /// Runs in which a power cut took at least one batch from the state
    /// database, and such cuts over all runs.
    pub db_cut_runs: u64,
    /// See `db_cut_runs`.
    pub db_cuts_losing: u64,
    /// How each run ended, by `seed-<n>`.
    pub results: BTreeMap<String, Outcome>,
    /// The failures.
    pub failures: Vec<Failure>,
    /// Runs where one judge found something and the other did not.
    pub disagreements: Vec<String>,
}

impl Stats {
    /// Adds one run's counts.
    pub fn count(&mut self, r: &RunReport) {
        self.scenarios += 1;
        self.steps += r.steps;
        self.requests += r.requests;
        self.crashes += r.crashes;
        self.settles += r.settles;
        self.faults_armed += r.faults_armed;
        self.faults_fired += r.faults_fired;
        self.db_cut_runs += u64::from(r.db_cuts_losing > 0);
        self.db_cuts_losing += r.db_cuts_losing;
        match r.model_judged {
            Some(true) => self.model_judged += 1,
            Some(false) => self.model_unjudged += 1,
            None => {}
        }
    }
}

/// The scenario for a seed from a source.
///
/// # Panics
///
/// When the model's generator is asked for and the crate was built
/// without the feature `model`, or when this crate's reader refuses the
/// text the model's generator wrote.
#[must_use]
pub fn scenario(seed: u64, source: Source) -> Scenario {
    match source {
        Source::Sim => generate(seed, &GenConfig::small()),
        #[cfg(feature = "model")]
        Source::Model => crate::model::model_scenario(seed),
        #[cfg(not(feature = "model"))]
        Source::Model => panic!("the model's scenarios need the feature `model`"),
    }
}

/// The source of a seed in a set: every odd seed from the model's
/// generator when the set takes scenarios from it.
#[must_use]
pub fn source_of(seed: u64, model_scenarios: bool) -> Source {
    if model_scenarios && seed % 2 == 1 {
        Source::Model
    } else {
        Source::Sim
    }
}

/// Runs one scenario with the judges asked for.
///
/// # Panics
///
/// When the model's judge is asked for and the crate was built without
/// the feature `model`: a run must never lose a judge silently.
#[must_use]
pub fn judged(sc: &Scenario, cfg: &RunConfig, model_judge: bool) -> RunReport {
    #[cfg(not(feature = "model"))]
    assert!(!model_judge, "the model's judge needs the feature `model`");
    #[cfg(feature = "model")]
    if model_judge {
        return crate::model::judged_run(sc, cfg);
    }
    run(sc, cfg, &mut NoRecorder)
}

/// Runs a campaign.
pub fn campaign(cfg: &CampaignConfig, mut progress: impl FnMut(&Stats, u64)) -> Stats {
    let mut st = Stats::default();
    for i in 0..cfg.count {
        let seed = cfg.first_seed + i;
        let source = source_of(seed, cfg.model_scenarios);
        let sc = scenario(seed, source);
        let r = judged(&sc, &cfg.run, cfg.model_judge);
        st.count(&r);
        st.results.insert(format!("seed-{seed}"), r.outcome());
        note_disagreement(&mut st, seed, &r);
        if !r.findings.is_empty() {
            let failure = handle_failure(cfg, &sc, source, &r);
            st.failures.push(failure);
        }
        progress(&st, seed);
    }
    st
}

fn note_disagreement(st: &mut Stats, seed: u64, r: &RunReport) {
    use crate::run::Judge;
    for d in &r.disagreements {
        st.disagreements.push(format!("seed {seed}: {d}"));
    }
    let model = r.findings.iter().any(|f| f.judge == Judge::Model);
    let other = r
        .findings
        .iter()
        .any(|f| matches!(f.judge, Judge::Engine | Judge::World));
    if r.model_judged == Some(true) && model != other {
        let who = if model {
            "only the model"
        } else {
            "only the engine's functions or the world's judge"
        };
        st.disagreements
            .push(format!("seed {seed}: {who} found: {}", r.summary(1)));
    }
}

/// Shrinks a failure (keeping the same first guarantee and judge),
/// archives it and checks that it replays exactly.
///
/// # Panics
///
/// When `full` has no finding.
#[must_use]
pub fn handle_failure(
    cfg: &CampaignConfig,
    sc: &Scenario,
    source: Source,
    full: &RunReport,
) -> Failure {
    let first = full.findings.first().cloned().expect("a failed run");
    // The same fault: the same guarantee and judge, and for the world's
    // I7 the same loop or hang (its `path` names the request, path and
    // answer, or the busy devices: review N7), so a shrunk loop is never
    // another loop.
    let same = |r: &RunReport| {
        r.findings.first().is_some_and(|x| {
            x.guarantee == first.guarantee
                && x.judge == first.judge
                && (first.guarantee != "I7" || first.judge != Judge::World || x.path == first.path)
        })
    };
    let small = shrink(
        sc,
        |cand| same(&judged(cand, &cfg.run, cfg.model_judge)),
        cfg.shrink_budget,
    );
    let a = judged(&small, &cfg.run, cfg.model_judge);
    let b = judged(&small, &cfg.run, cfg.model_judge);
    let replays_exactly = a.log == b.log;
    let archived = cfg
        .archive
        .as_ref()
        .filter(|_| a.failed())
        .and_then(|dir| archive::save(dir, &small, &a.findings, &cfg.commit).ok());
    Failure {
        seed: sc.seed,
        source,
        finding: first,
        outcome: full.outcome(),
        ops: (sc.ops.len(), small.ops.len()),
        archived,
        shrunk: small.to_text(),
        replays_exactly,
    }
}
