//! Sets of runs: many scenarios from a range of seeds, each run, judged,
//! and on failure shrunk, archived and replayed once to prove the replay
//! (docs/sync.md 7.3 and 7.11).
//!
//! The sets differ only in size (the budgets in docs/sim.md): `quick` for
//! every commit, `merge` before a merge, `nightly` for the long runs with
//! the seed range recorded in the output. Scenarios alternate between the
//! simulator's own generator (world-level faults) and, with the feature
//! `model`, the reference model's generator.

use std::path::PathBuf;

use crate::archive;
use crate::generate::{GenConfig, generate};
use crate::record::NoRecorder;
use crate::run::{Finding, RunConfig, RunReport, run};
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
    /// The failures.
    pub failures: Vec<Failure>,
    /// Runs where one judge found something and the other did not.
    pub disagreements: Vec<String>,
}

/// The scenario for a seed from a source.
pub fn scenario(seed: u64, source: Source) -> Scenario {
    match source {
        Source::Sim => generate(seed, &GenConfig::small()),
        #[cfg(feature = "model")]
        Source::Model => crate::model::model_scenario(seed),
        #[cfg(not(feature = "model"))]
        Source::Model => generate(seed, &GenConfig::small()),
    }
}

/// Runs one scenario with the judges asked for.
pub fn judged(sc: &Scenario, cfg: &RunConfig, model_judge: bool) -> RunReport {
    #[cfg(feature = "model")]
    if model_judge {
        return crate::model::judged_run(sc, cfg);
    }
    let _ = model_judge;
    run(sc, cfg, &mut NoRecorder)
}

/// Runs a campaign.
pub fn campaign(cfg: &CampaignConfig, mut progress: impl FnMut(&Stats, u64)) -> Stats {
    let mut st = Stats::default();
    for i in 0..cfg.count {
        let seed = cfg.first_seed + i;
        let source = if cfg.model_scenarios && cfg!(feature = "model") && seed % 2 == 1 {
            Source::Model
        } else {
            Source::Sim
        };
        let sc = scenario(seed, source);
        let r = judged(&sc, &cfg.run, cfg.model_judge);
        st.scenarios += 1;
        st.steps += r.steps;
        st.requests += r.requests;
        st.crashes += r.crashes;
        st.settles += r.settles;
        note_disagreement(&mut st, seed, &r);
        if let Some(f) = r.findings.first().cloned() {
            let failure = handle_failure(cfg, &sc, source, f);
            st.failures.push(failure);
        }
        progress(&st, seed);
    }
    st
}

fn note_disagreement(st: &mut Stats, seed: u64, r: &RunReport) {
    use crate::run::Judge;
    let model = r.findings.iter().any(|f| f.judge == Judge::Model);
    let other = r.findings.iter().any(|f| f.judge != Judge::Model);
    if model != other
        && r.findings
            .iter()
            .any(|f| f.judge == Judge::Model || f.judge == Judge::Engine)
    {
        let who = if model {
            "only the model"
        } else {
            "only the engine's functions or the world checks"
        };
        st.disagreements
            .push(format!("seed {seed}: {who} found: {}", r.summary(1)));
    }
}

/// Shrinks a failure (keeping the same guarantee), archives it and checks
/// that it replays exactly.
pub fn handle_failure(cfg: &CampaignConfig, sc: &Scenario, source: Source, f: Finding) -> Failure {
    let g = f.guarantee.clone();
    let small = shrink(
        sc,
        |cand| {
            judged(cand, &cfg.run, cfg.model_judge)
                .findings
                .first()
                .is_some_and(|x| x.guarantee == g)
        },
        cfg.shrink_budget,
    );
    let a = judged(&small, &cfg.run, cfg.model_judge);
    let b = judged(&small, &cfg.run, cfg.model_judge);
    let replays_exactly = a.log == b.log;
    let finding = a.findings.first().cloned().unwrap_or(f);
    let archived = cfg
        .archive
        .as_ref()
        .and_then(|dir| archive::save(dir, &small, &finding, &cfg.commit).ok());
    Failure {
        seed: sc.seed,
        source,
        finding,
        ops: (sc.ops.len(), small.ops.len()),
        archived,
        shrunk: small.to_text(),
        replays_exactly,
    }
}
