//! The red seeds of the property spans after the twelfth review and the
//! simulator's model-only list on the model at a98d893, each as the run
//! (or the simulator) shrank it (`tests/review13_seeds/<seed>.txt`). Each
//! failed on a98d893 and on fa74156 (older than the change that found
//! it). Each test's run is the stand-in's own, asserted clean.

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

/// Seed 69578 (span 68000; I7, "content c3 gone ... found it is on Hearth
/// again"). A stand-in fault. Phone-1, offline, deletes `Team/n2`; the
/// share leaves, the web makes a folder `Team` in home, and the share
/// comes back at `Team (2)`. Phone-1 received no mounts answer while the
/// share was away: by what it was told (the lead on seeds 20645 and
/// 20837) its mount was there all along and is now at another path, a
/// move. The stand-in told it of the leave and the return at the return
/// itself, dropped the rows of its share's folder, and downloaded `n2`
/// again: the person's delete never reached Hearth. Now the device hears
/// the mount's move and sends the delete.
#[test]
fn review13_seed_69578() {
    assert_eq!(found(include_str!("review13_seeds/69578.txt")), "");
}

/// Seed 69736 (span 68000; I1, "content c2, which no person replaced or
/// deleted, on Hearth or listed on a device"). A checker fault, in the
/// settled outcome. Offline, Lap's person renames the synced copy `n2`
/// (`c2`) to `Thumbs.db`, a name outside sync, edits it to `c9` there,
/// and renames it to `n4`. The engine saw none of it and sends the entry's
/// edit and move, as it is. The outcome took the rename out of sync for
/// the delete of `c2` (R21) and, at the rename back, made `c2` live again
/// as a move it never saw, though the file it brought back held `c9`: the
/// person's edit replaced `c2`. A retired content is live again only if
/// the file renamed back in still holds it.
#[test]
fn review13_seed_69736() {
    assert_eq!(found(include_str!("review13_seeds/69736.txt")), "");
}

/// The simulator's M10 (its named scenes `names/from-hearth-to-every-volume`
/// and `world/names-as-real-disks-measured-them`): on APFS `Straße` and
/// `STRASSE`, and `ẞ` and `ss`, are one name (full case folding, as the
/// lead's measurement on real disks has it), while Hearth holds each pair
/// as two. The device holds one of each pair and lists the other
/// `name_clash`, which is true: R4's "the same name under this volume's
/// rules". The checker judged the clash by the engine's own key (simple
/// folding), which keeps `ß` apart from `ss`, and called the listing
/// untrue. Both pairs, made on the web, then the device's own spelling.
#[test]
fn review13_m10_apfs_full_folding_clash_is_true() {
    for (a, b) in [("Stra\u{df}e", "STRASSE"), ("\u{1e9e}", "ss")] {
        let text = format!(
            "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" apfs +0\n---\nweb create \"{a}\" c1\nweb create \"{b}\" c2\nsettle\n"
        );
        assert_eq!(found(&text), "", "{a} / {b}");
    }
}

/// The simulator's seed 22847 and the lead's ruling on it: Lap (FAT)
/// edits `f4.txt` offline while the web renames it to `COM¹`, a name
/// Windows reserves, and edits it. Lap keeps the file at `f4.txt`, paired
/// with Hearth's `COM¹`, and its edit becomes a conflict copy "named after
/// the DEVICE's name for the file ... the name the person knows":
/// `f4 (conflict Lap, ...).txt`. The model named it after Hearth's name.
#[test]
fn review13_seed_22847_a_conflict_copy_takes_the_devices_name() {
    let text = include_str!("review13_seeds/22847.txt");
    assert_eq!(found(text), "");
    let sc = Scenario::parse(text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let lap = &t.steps.last().expect("steps").after.devices["Lap"];
    let copies: Vec<&String> = lap
        .tree
        .entries
        .keys()
        .filter(|p| hearth_sync_model::name::parse_conflict_name(p).is_some())
        .collect();
    assert_eq!(copies.len(), 1, "{:?}", lap.tree.entries);
    assert!(copies[0].starts_with("f4 (conflict Lap, "), "{copies:?}");
    assert!(copies[0].ends_with(").txt"), "{copies:?}");
}
