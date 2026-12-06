//! I13: the same seed gives the same run, byte for byte in its log, and a
//! different seed a different one.

use hearth_sync_sim::campaign::{Source, judged, scenario};
use hearth_sync_sim::run::RunConfig;

#[test]
fn same_seed_same_log() {
    let cfg = RunConfig::generated();
    for seed in 0..12 {
        let sc = scenario(seed, Source::Sim);
        let a = judged(&sc, &cfg, false);
        let b = judged(&sc, &cfg, false);
        assert_eq!(a.log, b.log, "seed {seed} gave two different logs");
        assert!(a.steps > 0, "seed {seed} took no engine step");
    }
    let a = judged(&scenario(1, Source::Sim), &cfg, false);
    let b = judged(&scenario(2, Source::Sim), &cfg, false);
    assert_ne!(a.log, b.log);
}

#[cfg(feature = "model")]
#[test]
fn the_models_own_i13_agrees() {
    let cfg = RunConfig::generated();
    for seed in 0..6 {
        let sc = scenario(seed, Source::Model);
        let a = judged(&sc, &cfg, true);
        let b = judged(&sc, &cfg, true);
        assert!(
            hearth_sync_model::check::check_i13(&a.log, &b.log).is_none(),
            "seed {seed}"
        );
    }
}
