//! The named scenarios (crates/sim/scenarios: the Nextcloud client's test
//! classes, its known failures, the basics) and the nasty-names corpus,
//! each run once and judged. A scenario that fails because of a known,
//! reported engine fault is listed in scenarios/known-failures.txt with
//! the finding it belongs to (docs/sim-findings.md); everything else must
//! pass, and a listed one that passes is reported so the list shrinks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hearth_sync_sim::campaign::judged;
use hearth_sync_sim::generate::names_scenarios;
use hearth_sync_sim::run::RunConfig;
use hearth_sync_sim::scenario::Scenario;

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("the scenarios folder")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|e| e == "txt")
            && p.file_name().is_some_and(|n| n != "known-failures.txt")
        {
            out.push(p);
        }
    }
}

#[test]
fn every_named_scenario() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios");
    let known: BTreeMap<String, String> = std::fs::read_to_string(root.join("known-failures.txt"))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once(char::is_whitespace))
        .map(|(a, b)| (a.to_owned(), b.trim().to_owned()))
        .collect();
    let mut all: Vec<(String, Scenario)> = Vec::new();
    let mut paths = Vec::new();
    files(&root, &mut paths);
    for p in paths {
        let name = p
            .strip_prefix(&root)
            .expect("below the root")
            .with_extension("")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&p).expect("readable");
        let sc = Scenario::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        all.push((name, sc));
    }
    all.extend(names_scenarios());
    let cfg = RunConfig::default();
    let model = cfg!(feature = "model");
    let mut unexpected = Vec::new();
    let mut steps = 0;
    for (name, sc) in &all {
        let r = judged(sc, &cfg, model);
        steps += r.steps;
        match (r.failed(), known.get(name)) {
            (true, None) => unexpected.push(format!("{name}:\n{}", r.summary(3))),
            (true, Some(_)) => println!("known failure {name}: {}", r.summary(1)),
            (false, Some(f)) => {
                println!("PASSES NOW (remove from known-failures.txt, finding {f}): {name}")
            }
            (false, None) => {}
        }
    }
    println!("{} named scenarios, {steps} engine steps", all.len());
    assert!(
        unexpected.is_empty(),
        "{} failed:\n{}",
        unexpected.len(),
        unexpected.join("\n")
    );
}
