//! The seed archive (crates/sim/seeds): every saved failure replayed. An
//! open one must fail exactly as its file says, a fixed one must pass;
//! anything else fails this test, an unexpected pass included, so the
//! archive cannot go stale unnoticed.
//!
//! Only with the feature `model`: an open seed's outcome is written with
//! the model's judge, and without it this test could only tell a pass
//! from a failure (review N11).
#![cfg(feature = "model")]

use hearth_sync_sim::archive::{default_dir, load};
use hearth_sync_sim::campaign::judged;
use hearth_sync_sim::run::RunConfig;

#[test]
fn archived_failures_replay_as_written() {
    let cfg = RunConfig::generated();
    let items = load(&default_dir()).expect("the archive loads");
    assert!(!items.is_empty(), "the archive holds no seed at all");
    let mut wrong = Vec::new();
    for a in &items {
        let got = judged(&a.scenario, &cfg, true).outcome();
        println!("{}: {got}", a.name);
        if got != a.expected {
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
