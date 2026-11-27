//! The named scenarios (crates/sim/scenarios: the Nextcloud client's test
//! classes, its known failures, the rulings' scenarios, the basics) and
//! the nasty-names corpus, each run once with every judge the build has.
//!
//! A scenario that fails because of a known, written-up fault is listed
//! in scenarios/known-failures.txt with the finding it belongs to and
//! exactly how it fails. The test fails on a failure that is not listed,
//! a listed scenario that fails otherwise, a listed one that passes, and
//! a listed name that does not exist: the list can only shrink. Each
//! scenario must also meet every numbered fault it arms
//! (`RunConfig::named`).

use std::collections::BTreeMap;

use hearth_sync_sim::campaign::judged;
use hearth_sync_sim::corpus::{EXPECTED_FILE, default_dir, named};
use hearth_sync_sim::expected::Expected;
use hearth_sync_sim::run::RunConfig;

/// The fewest scenarios this test must have run. Raise it when scenarios
/// are added; never lower it: a corpus that silently lost files would
/// otherwise pass.
const AT_LEAST: usize = 305;

#[test]
fn every_named_scenario() {
    // The list pins outcomes with the model's judge: without the feature
    // the model's findings cannot be made, so the list is not checked.
    let model = cfg!(feature = "model");
    let root = default_dir();
    let all = named(&root).expect("every scenario file parses");
    assert!(
        all.len() >= AT_LEAST,
        "only {} named scenarios were found",
        all.len()
    );
    let cfg = RunConfig::named();
    let mut results = BTreeMap::new();
    let (mut steps, mut armed, mut fired) = (0, 0, 0);
    for (name, sc) in &all {
        let r = judged(sc, &cfg, model);
        steps += r.steps;
        armed += r.faults_armed;
        fired += r.faults_fired;
        if r.failed() {
            println!("fails {name}: {}\n{}", r.outcome(), r.summary(3));
        }
        results.insert(name.clone(), r.outcome());
    }
    println!(
        "{} named scenarios, {steps} engine steps, {armed} numbered faults armed, {fired} happened",
        all.len()
    );
    if !model {
        let failing: Vec<&String> = results
            .iter()
            .filter(|(_, o)| !o.passed())
            .map(|(n, _)| n)
            .collect();
        println!("without the model's judge the list is not checked; failing: {failing:?}");
        return;
    }
    let text = std::fs::read_to_string(root.join(EXPECTED_FILE)).expect("the list is there");
    let list = Expected::parse(&text).expect("the list parses");
    let diffs = list.check(&results);
    assert!(
        diffs.is_empty(),
        "{} differences from {EXPECTED_FILE}:\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}
