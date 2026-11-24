//! The seed archive (crates/sim/seeds): every saved failure replayed. A
//! failure marked fixed must pass (a regression test for ever); an open
//! one is run and reported.

use hearth_sync_sim::archive::{default_dir, load};
use hearth_sync_sim::campaign::judged;
use hearth_sync_sim::run::RunConfig;

#[test]
fn archived_failures_replay() {
    let cfg = RunConfig::default();
    let mut regressed = Vec::new();
    for a in load(&default_dir()).expect("the archive parses") {
        let r = judged(&a.scenario, &cfg, cfg!(feature = "model"));
        match (a.fixed, r.failed()) {
            (true, true) => regressed.push(format!("{}: {}", a.name, r.summary(1))),
            (false, true) => println!("open {}: {}", a.name, r.summary(1)),
            (false, false) => println!("PASSES NOW, mark it fixed: {}", a.name),
            (true, false) => {}
        }
    }
    assert!(regressed.is_empty(), "regressed:\n{}", regressed.join("\n"));
}
