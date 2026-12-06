//! The red seeds of the thirteenth review's property spans
//! (docs/reviews/2026-12-06-model-delta-6.md, finding 3), each as the run
//! shrank it (`tests/review13_spans/<seed>.txt`). Each failed at 808a3f1
//! and at baaa04f; both were the checkers' faults, not the stand-in's.
//! Each test's run is the stand-in's own, asserted clean.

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

/// Seed 72537 (span 72000; I7, "content c1 gone ... found it is on Hearth
/// again"). A checker fault, in the settled outcome. `d2/n2` is synced;
/// the disk denies it; Hearth is restored, so the device resyncs as after
/// a lost database (R22 part 2) and cannot read `d2/n2`: no base for it.
/// Offline, the person renames `d2` to `D2` and deletes `D2/n2`. The
/// delete is no act on Hearth's entry (the lead's ruling of 2026-12-05 on
/// an unread file), which stays and comes down. The outcome gave that
/// allowance after a lost database only, not after a restore.
#[test]
fn review13_seed_72537() {
    assert_eq!(found(include_str!("review13_spans/72537.txt")), "");
}

/// Seed 73114 (span 72000; I10, `name_clash` on NTFS). A checker fault.
/// Offline, the person moves the web's `n1` into a new folder `n2` beside
/// `n2/n3`; the disk denies `n2/n1`; online and offline again; then the
/// person swaps `n1` and `n3` inside `n2` by way of `n4`. The file now at
/// `n2/n3` is Hearth's `n1`, whose move there waits: Hearth's `n2/n3` is
/// the other file, whose move to the denied `n2/n1` is held. R4: "true
/// when another item in the same folder ... has the same name"; the
/// checker looked only in the folder of the Hearth path the item stands
/// for now (`n1`'s), not where it waits to go.
#[test]
fn review13_seed_73114() {
    assert_eq!(found(include_str!("review13_spans/73114.txt")), "");
}

/// Span 0's seed 1553 at baaa04f (I1, "a file whose content c4 Hearth
/// never received ..."). A checker fault, from finding 1's file-by-file
/// pass. Desk, offline, renames the synced folder `D2` (holding `n4`,
/// `c4`, also at Desk's `n2`) to `d20`; the web deletes `D2`; Desk takes
/// `d20` away, R56. `d20/n4` is the synced `D2/n4` moved by its person,
/// which Hearth received; the pass read "received" by the row at the
/// file's present path only.
#[test]
fn span0_seed_1553() {
    assert_eq!(found(include_str!("review13_spans/1553.txt")), "");
}

/// Span 68000's seed 69077 on 4d9f947 (I10, `e2ee_required`). A
/// stand-in fault. Under the encryption policy Phone-1's new folder `d14`
/// in home's root is refused `e2ee_required`; another device then makes
/// the file `d14`. Contract (p) refuses such a folder "while Hearth has
/// no entry of that name there": from then on the folder meets Hearth's
/// file at its name as any new folder does. The stand-in kept both ends
/// listed `e2ee_required`.
#[test]
fn span68000_seed_69077() {
    assert_eq!(found(include_str!("review13_spans/69077.txt")), "");
}
