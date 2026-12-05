//! The twelfth review of the model (docs/reviews/2026-12-05-model-delta-5.md),
//! finding 4: the red seeds of the new property spans 62000-63999 and
//! 64000-65999 at cd3c5bd (release, `MODEL_REQUIRE_CELLS=1`), each as the
//! run shrank it (`tests/review12_seeds/<seed>.txt`). Each fails the same at
//! 9dd6134: older than the range. Ignored tests that fail at cd3c5bd: the
//! stand-in's own run of each draws findings.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::scenario::Scenario;

/// The findings of the stand-in's run of the scenario `text`, one a line.
fn found(text: &str) -> String {
    let sc = Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    check_trace(&run(&sc, Mutant::None), &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Seed 62121 (span 62000): a file the web named with the engine's own
/// temporary suffix, in a folder Lap's person moves into a new folder
/// while encryption is required. I10: "an entry on Hearth with one of the
/// engine's own names listed as `engine_name` ... not listed". Traced
/// (.work/logs/seed-steps.log): the stand-in drops the Hearth listing of
/// `d1/x.hearthtmp` at the person's move of `d1` (the move waits, its
/// target refused 403 `e2ee_required`), while Hearth still holds the
/// entry at that name: a fault of the stand-in, the checker is right.
#[test]
fn review12_seed_62121() {
    assert_eq!(found(include_str!("review12_seeds/62121.txt")), "");
}

/// Seed 63648 (span 62000): Desk denies a deep file Phone-1 made; Phone-1
/// deletes a folder above it and the web moves another. I10: a listed
/// folder (`holds_listed`) not left untouched.
#[test]
fn review12_seed_63648() {
    assert_eq!(found(include_str!("review12_seeds/63648.txt")), "");
}

/// Seed 65078 (span 64000): the web moves `d9/n2` into Desk's
/// unsynced `d9/d11`; Lap renames `d9/d11`, offline Desk deletes `d9`.
/// I7: "expected content c57 gone ... found it is on Hearth again".
/// Traced (.work/logs/seed-steps.log): Lap's move `d9/d11` -> `d14` takes
/// `n2` (moved into `d11` on the web after Desk saw it at `d9/n2`) out of
/// the folder Desk deletes; it survives at `d14/n2` on all three sides,
/// as R8 says. A false red of the I7 "gone" rule, the class of seed
/// 57715: the file reached the folder that left by a web move the
/// deleting device never saw.
#[test]
fn review12_seed_65078() {
    assert_eq!(found(include_str!("review12_seeds/65078.txt")), "");
}

/// Seed 64928 (span 64000), its runner-rule shrink: the web moves a
/// folder of 53 files into a folder at a path Lap's disk denies. Lap is
/// paused (`mass_change`) at Settled; at full size, I1 and I8.
#[test]
#[ignore = "open: classified a stand-in fault (R42 point 4: an item Hearth moved into a place the device cannot hold stays where it is; the stand-in removes it and pauses for a mass change), not yet fixed"]
fn review12_seed_64928() {
    assert_eq!(found(include_str!("review12_seeds/64928.txt")), "");
}

/// Seed 65625 (span 64000), its runner-rule shrink: Lap deletes the
/// share's folder `Club` while Desk moves a folder of 51 files into it.
/// Lap is paused (`mass_change`) at Settled; at full size, I1, I8, I10
/// and a pause the checker finds unasked (3.11).
#[test]
#[ignore = "open: classified a stand-in fault (R42 point 4: an item Hearth moved into a place the device cannot hold stays where it is; the stand-in removes it and pauses for a mass change), not yet fixed"]
fn review12_seed_65625() {
    assert_eq!(found(include_str!("review12_seeds/65625.txt")), "");
}
