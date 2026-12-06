//! The twelfth review of the model (docs/reviews/2026-12-05-model-delta-5.md),
//! finding 4: the red seeds of the new property spans 62000-63999 and
//! 64000-65999 at cd3c5bd (release, `MODEL_REQUIRE_CELLS=1`), each as the
//! run shrank it (`tests/review12_seeds/<seed>.txt`; 65625 narrowed by
//! hand, its shrink having dropped the confirmations). Each fails the same
//! at 9dd6134: older than the range. Each test's run is the stand-in's own,
//! asserted clean, and the two longest also as generated, whole; seed
//! 64928's checker side is a wrong run asserted reported.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::generate::{GenConfig, generate};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{EngineAction, Event, ListedAt, Shared, Step, Trace};
use hearth_sync_model::tree::PathTree;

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
/// folder of 53 files, which Lap holds synced, into a folder at a path
/// Lap's disk denies (`n2`, a denied file the web made a folder). By R42's
/// point 4 ("otherwise it stays where it is", as the lead's plan ruling
/// on seed 20983 has it for a folder the device cannot hold by its name)
/// the folder stays where Lap has it, listed `other_name` with Hearth's
/// place, which is listed `denied`. A stand-in fault: its hold pass took
/// the denial only by the disk's paths, so the merge's removal of the
/// whole folder stood, and Lap paused for that mass removal (at full size
/// I1 and I8 besides, with Lap paused to the end).
#[test]
fn review12_seed_64928() {
    assert_eq!(found(include_str!("review12_seeds/64928.txt")), "");
}

/// Seed 64928 as the spans generate it, whole.
#[test]
fn review12_seed_64928_whole() {
    let sc = generate(64928, &GenConfig::small());
    assert_eq!(found(&sc.to_text()), "");
}

/// Seed 64928's checker side: a device that takes away a folder it holds
/// synced, which the web moved into a folder at a path its disk denies, is
/// reported (I8, by the rule of the lead's plan ruling on seed 20983;
/// fa74156 read it only for a folder whose name the device refuses, and
/// passed the stand-in's removal). The stand-in's own run of the small
/// scene is clean and keeps the folder; the wrong run then removes it
/// with its row, and settles.
#[test]
fn review12_seed_64928_a_removal_from_a_denied_place_is_reported() {
    const SCENE: &str = "hearth-sync-scenario 2\nseed 64928\ndevice \"Lap\" apfs +0\n---\n\
        web create \"n1\" c2\nweb rename \"n1\" \"n2\"\nfault \"Lap\" deny \"n2\"\n\
        web retype \"n2\" c8\nweb mkdir \"d6\"\nweb create \"d6/n4\" c9\n\
        web create \"d6/n5\" c10\nweb rename \"d6\" \"n2/d8\"\nsettle\n";
    let mut t = run(&Scenario::parse(SCENE).expect("the scenario"), Mutant::None);
    let all = |t: &Trace| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(all(&t), "", "the stand-in's own run");
    let mut after = t.steps.last().expect("steps").after.clone();
    let lap = after.devices.get_mut("Lap").expect("Lap");
    assert_eq!(
        lap.listed
            .get(&ListedAt::Device("d6".into()))
            .map(String::as_str),
        Some("other_name:n2/d8")
    );
    let gone = |tree: &PathTree| {
        let mut tree = tree.clone();
        tree.entries
            .retain(|p, _| p != "d6" && !p.starts_with("d6/"));
        tree.ids.retain(|p, _| p != "d6" && !p.starts_with("d6/"));
        Shared::new(tree)
    };
    lap.tree = gone(&lap.tree);
    lap.synced = gone(&lap.synced);
    lap.listed
        .retain(|at, _| !matches!(at, ListedAt::Device(p) if p == "d6"));
    lap.listed
        .retain(|at, _| !matches!(at, ListedAt::Hearth(p) if p == "n2/d8"));
    t.steps.push(Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Disk("took away what goes".into()),
        },
        after.clone(),
    ));
    t.steps.push(Step::new(Event::Settled, after));
    let found = all(&t);
    assert!(
        found.contains("Hearth moved into a folder it cannot hold stays at its synced place"),
        "{found}"
    );
}

/// Seed 65625 (span 64000), narrowed by hand: the review's shrink kept
/// the runner rule alone and dropped the confirmations, so it no longer
/// was a run a person may play; this is the scene with them, as the
/// generator writes them. Lap's person removed the share's folder `Club`
/// (`mount_root_missing`), and Desk moved a home folder of sixty files,
/// which Lap holds synced, into `Club`. By the lead's ruling of 2026-12-03
/// ("what Hearth moves into it from home leaves that device by the
/// ordinary rows") the sixty files leave Lap: a mass removal, paused for
/// and confirmed. A fault of the approval's reading, shared by the
/// stand-in and the checker (`check::approved_loss`, `plan_items`,
/// `ApprovalWatch::heard_kept`): a removal was due only where Hearth no
/// longer had the entry, held another content in it, or had it under a
/// name outside sync. Hearth holding it in a mount that has left sync for
/// the device was none of these, so the stand-in counted the confirmed
/// removals afresh and paused again after every confirmation, and the
/// checker found those pauses not due (3.11); at full size also I1, I8 and
/// I10, with Lap paused to the end.
#[test]
fn review12_seed_65625() {
    assert_eq!(found(include_str!("review12_seeds/65625.txt")), "");
}

/// Seed 65625 as the spans generate it, whole.
#[test]
fn review12_seed_65625_whole() {
    let sc = generate(65625, &GenConfig::small());
    assert_eq!(found(&sc.to_text()), "");
}
