//! The seed archive (crates/sim/seeds): every saved failure replayed. An
//! open one must fail exactly as its file says, a fixed one must pass;
//! anything else fails this test, an unexpected pass included, so the
//! archive cannot go stale unnoticed.

use hearth_sync_sim::archive::{default_dir, load};
use hearth_sync_sim::campaign::judged;
use hearth_sync_sim::run::RunConfig;

#[test]
fn archived_failures_replay_as_written() {
    let cfg = RunConfig::generated();
    let items = load(&default_dir()).expect("the archive loads");
    assert!(!items.is_empty(), "the archive holds no seed at all");
    // An open seed's outcome is written with the model's judge. Without
    // the feature the model's findings cannot be made, so only this much
    // is checked: an open seed still fails, a fixed one passes.
    let model = cfg!(feature = "model");
    let mut wrong = Vec::new();
    for a in &items {
        let got = judged(&a.scenario, &cfg, model).outcome();
        println!("{}: {got}", a.name);
        let as_written = if model {
            got == a.expected
        } else {
            got.passed() == a.expected.passed()
        };
        if !as_written {
            wrong.push(format!("{}: expected {}, got {got}", a.name, a.expected));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} archived seeds do not replay as written:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
