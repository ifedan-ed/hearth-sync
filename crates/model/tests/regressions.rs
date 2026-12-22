//! The seed archive: every failure the random runs found, shrunk, kept
//! as a named test that runs for ever (sync.md 7.2, "Shrinking").
//!
//! Each test is the shrunk scenario's text and what must hold for it.
//! The comment above each says what was wrong and where it was fixed:
//! the model's merge, a checker, the test stand-in or the generator.
//!
//! Invariants of this file:
//!
//! - A scenario here is never edited to make it pass, and no test is
//!   removed: a test that fails again is a fault that came back.
//! - Every test requires zero violations from every checker (or names
//!   the one violation the scenario exists to show).

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;
// The ninth review's findings 3, 4 and 6, with their twins.
mod review9_rights;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{EngineAction, Event, ListedAt, Shared, Snapshot, Trace};
use hearth_sync_model::tree::{Kind, PathTree};

/// The scenario of a regression: `header` holds its device and mount
/// lines, `ops` what happens.
fn scenario(header: &str, ops: &str) -> Scenario {
    let text = format!("hearth-sync-scenario 1\nseed 0\n{header}\n---\n{ops}\n");
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// As [`scenario`], in the format's version 2, whose mount lines name
/// their kind (`kind=`).
fn scenario_v2(header: &str, ops: &str) -> Scenario {
    let text = format!("hearth-sync-scenario 2\nseed 0\n{header}\n---\n{ops}\n");
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// Every violation the unbroken stand-in's run of `sc` shows.
fn violations(sc: &Scenario) -> Vec<Violation> {
    check_trace(&run(sc, Mutant::None), &CheckConfig::plan_defaults())
}

/// The unbroken stand-in plays the scenario without any violation.
fn passes(header: &str, ops: &str) {
    let found = violations(&scenario(header, ops));
    assert!(
        found.is_empty(),
        "\n{}",
        found
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Seed 17 (I1 reported wrongly). A checker fault, in
/// `outcome::check_versions`: after a lost database the files on the disk
/// that differ from Hearth's were counted as kept one step late, on the
/// disk as it was after the person's next edit. That edit's content was
/// so counted twice, and stayed "live" after the person replaced it.
/// Fixed by counting on the disk as it is at the loss.
#[test]
fn seed_17_lost_database_then_two_edits() {
    passes(
        "device \"Lap\" apfs +3600",
        "web create \"n1\" c6\n\
         fault \"Lap\" db-deleted\n\
         \"Lap\" edit \"n1\" c20\n\
         \"Lap\" edit \"n1\" c21\n\
         settle",
    );
}

/// Seed 298 (I1 reported wrongly). A checker fault, in
/// `outcome::check_versions`: when a root was replaced, a content stayed
/// required while any holding area still had it. Here the phone's old
/// copy differed from Hearth's after its lost database (so it counted as
/// kept), then the phone's disk was replaced; the same bytes sat in the
/// other devices' holding areas, where they had been replaced by the
/// newer version, and the checker went on demanding them. Fixed: what a
/// replaced root held stays live only as often as people can still see
/// it on Hearth or another disk.
#[test]
fn seed_298_replaced_root_after_a_lost_database() {
    passes(
        "device \"Lap\" fat +19800\n\
         device \"Desk\" ntfs +3600\n\
         device \"Phone-1\" ntfs +0",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         fault \"Phone-1\" offline\n\
         \"Desk\" edit \"d1/n2\" c4\n\
         fault \"Phone-1\" db-deleted\n\
         fault \"Phone-1\" root-replaced\n\
         confirm \"Phone-1\"\n\
         settle",
    );
}

/// Seed 341 (I6 reported). A stand-in fault: it replaced a file in two
/// steps, taking the old one away and putting the new one in place a
/// step later, so the path was empty in between (sync.md 3.7 step 4 is a
/// swap: a reader sees the old content or the new, never nothing). After
/// a restore that empty step read as a file deleted. Fixed in
/// tests/common: old and new are swapped in one step.
#[test]
fn seed_341_replace_is_one_step_after_a_restore() {
    passes(
        "device \"Desk\" ntfs +19800\n\
         mount \"Team\" trash=yes versions=no perms=5 at-start=yes",
        "web create \"Team/n2\" c5\n\
         admin restore\n\
         web edit \"Team/n2\" c13\n\
         settle",
    );
}

/// Seed 113 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`: a mount that returns is synced with the
/// folder that stayed "as in R5", without history (sync.md 3.17, R6), so
/// an edit made in that folder before the mount left is not known as an
/// edit: the mount's version stays and the local one becomes a conflict
/// copy. The checker called the mount's version a content that came
/// back. Fixed: what a returning mount holds may stay.
#[test]
fn seed_113_a_returning_mount_keeps_its_versions() {
    passes(
        "device \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes",
        "web create \"Team/n2\" c1\n\
         fault \"Desk\" offline\n\
         \"Desk\" edit \"Team/n2\" c8\n\
         admin share-leave \"Team\"\n\
         admin share-arrive \"Team\"\n\
         settle",
    );
}

/// Seed 414 (I8 reported; seed 782 is the same fault with an edit). A
/// stand-in fault: it listed a denied item by the path in NFC, not by
/// the path on the disk (the file was made with U+212B, which NFC turns
/// into U+00C5), so the listing was about no item the device holds.
/// Fixed in tests/common: a device item is listed by its path as on
/// disk, and every listing names its side.
#[test]
fn seed_414_a_denied_item_is_listed_by_its_path_on_disk() {
    passes(
        "device \"Lap\" apfs +3600",
        "web mkdir \"d1\"\n\
         \"Lap\" create \"d1/\\u{212b}ngstr\\u{f6}m\" c9\n\
         fault \"Lap\" deny \"d1/\\u{c5}ngstr\\u{f6}m\"\n\
         web delete \"d1/\\u{c5}ngstr\\u{f6}m\"\n\
         settle",
    );
}

/// Seed 782 (I1 and I8 reported): seed 414's fault, with an edit of the
/// denied file at the bottom of a deep chain of folders that another
/// device renamed at the top.
#[test]
fn seed_782_an_edit_of_a_denied_item_stays_listed() {
    let mut ops = String::from("\"Lap\" mkdir \"d10\"\n");
    let mut chain = String::new();
    for i in 2..=27 {
        let _ = write!(chain, "/n{i}");
        let _ = writeln!(ops, "\"Lap\" mkdir \"d10{chain}\"");
    }
    let _ = write!(
        ops,
        "\"Desk\" rename \"d10\" \"d11\"\n\
         \"Lap\" create \"d11{chain}/\\u{{212b}}ngstr\\u{{f6}}m\" c12\n\
         fault \"Lap\" deny \"d11{chain}/\\u{{c5}}ngstr\\u{{f6}}m\"\n\
         \"Lap\" edit \"d11{chain}/\\u{{c5}}ngstr\\u{{f6}}m\" c19\n\
         settle"
    );
    passes(
        "device \"Lap\" ntfs +3600\ndevice \"Desk\" hfsplus -18000",
        &ops,
    );
}

/// Seed 603 (I10 reported wrongly). A fault of the trace's shape, with
/// the stand-in and the checker both on the wrong side of it: a listing
/// was a path and a reason, and a path cannot say whether the device's
/// item or Hearth's is meant. Here the laptop cannot rename its denied
/// `n1`, so Hearth's `n2` (the same file, renamed by the phone) was
/// listed, and the laptop's own new `n2`, a different file that rightly
/// became a conflict copy, was taken for the listed item and "touched".
/// Fixed: every listing names its side (`trace::ListedAt`), and an item
/// under two paths is a pair (docs/model-needs.md).
#[test]
fn seed_603_a_listing_names_its_side() {
    passes(
        "device \"Lap\" ext4 -18000\n\
         device \"Phone-1\" apfs +46800",
        "web create \"n1\" c3\n\
         fault \"Lap\" deny \"n1\"\n\
         \"Phone-1\" rename \"n1\" \"n2\"\n\
         \"Lap\" create \"n2\" c23\n\
         settle",
    );
}

/// Seed 239 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`: whether a person's edit reaches Hearth was
/// decided when the edit was made. Here the edit was made offline and
/// Hearth began refusing the file before the device came back, so the
/// old version rightly stays on Hearth (I10); the checker called it a
/// content that came back. Fixed: a change still unsent when its path
/// is refused or denied does not retire what Hearth holds.
#[test]
fn seed_239_a_refusal_after_an_unsent_edit() {
    passes(
        "device \"Lap\" ext4 +0",
        "web mkdir \"d3\"\n\
         web create \"d3/n2\" c5\n\
         fault \"Lap\" offline\n\
         \"Lap\" edit \"d3/n2\" c8\n\
         admin refuse \"d3/n2\" virus\n\
         settle",
    );
}

/// Seed 902 (I7 reported wrongly): seed 239's fault for a path the
/// device's own disk denies, after a move and an edit made offline.
#[test]
fn seed_902_a_denied_path_after_an_unsent_move_and_edit() {
    passes(
        "device \"Desk\" ext4 +3600",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c3\n\
         web mkdir \"COM10\"\n\
         fault \"Desk\" offline\n\
         \"Desk\" rename \"d2/n2\" \"COM10/n2\"\n\
         \"Desk\" edit \"COM10/n2\" c7\n\
         fault \"Desk\" deny \"COM10/n2\"\n\
         settle",
    );
}

/// Seed 286 (I7 reported wrongly). A checker fault, in
/// `outcome::exact_windows`: the exact outcome is the merge's, and the
/// merge knows nothing of a path Hearth refuses. The window in which the
/// refusal was made was left out, but the refusal lasts, and the next
/// window was compared exactly. Fixed: no window after a refusal is
/// exact, as none is after a denied path. Seeds 400, 402 and 886 are the
/// same fault with a delete, an edit and a web delete.
#[test]
fn seed_286_no_exact_outcome_after_a_refusal_move() {
    passes(
        "device \"Desk\" ext4 +19800",
        "web mkdir \"d2\"\n\
         web create \"n2\" c4\n\
         admin refuse \"n2\" locked\n\
         settle\n\
         fault \"Desk\" offline\n\
         \"Desk\" rename \"n2\" \"d2/n2\"\n\
         settle",
    );
}

/// Seed 400: see seed 286.
#[test]
fn seed_400_no_exact_outcome_after_a_refusal_delete() {
    passes(
        "device \"Lap\" ext4 +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         admin refuse \"d1/n2\" locked\n\
         settle\n\
         fault \"Lap\" offline\n\
         \"Lap\" delete \"d1/n2\"\n\
         settle",
    );
}

/// Seed 402: see seed 286.
#[test]
fn seed_402_no_exact_outcome_after_a_refusal_edit() {
    passes(
        "device \"Lap\" fat +19800",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c3\n\
         admin refuse \"d1/n2\" virus\n\
         settle\n\
         fault \"Lap\" offline\n\
         \"Lap\" edit \"d1/n2\" c7\n\
         settle",
    );
}

/// Seed 886: see seed 286.
#[test]
fn seed_886_no_exact_outcome_after_a_refusal_web_delete() {
    passes(
        "device \"Desk\" apfs +3600",
        "web create \"n1\" c69\n\
         admin refuse \"n1\" locked\n\
         settle\n\
         web delete \"n1\"\n\
         settle",
    );
}

/// The scenario of seed 320: 53 files in a folder the device deletes (a
/// mass change, so the device pauses), then an edit on both sides and a
/// local rename into a path Hearth refuses, then the confirmation.
fn seed_320_ops() -> String {
    let mut ops = String::from("web create \"n1\" c1\nweb mkdir \"d5\"\n");
    for i in 3..=53 {
        let _ = writeln!(ops, "web create \"d5/n{i}\" c{}", i + 9);
    }
    ops.push_str(
        "\"Desk\" delete \"d5\"\n\
         \"Desk\" edit \"n1\" c65\n\
         web edit \"n1\" c66\n\
         \"Desk\" rename \"n1\" \"n54\"\n\
         admin refuse \"n54\" quota\n\
         confirm \"Desk\"\n\
         settle",
    );
    ops
}

/// Seed 320 (I7: the run never came to rest; this is the runaway that
/// once filled the memory). A stand-in fault: an item kept back by a
/// refusal keeps its conflict unsettled, so the merge names a conflict
/// copy for it in every round, and the stand-in is to leave that copy
/// out. It looked for the kept-back item by name, missed it when the
/// item had been renamed on one side, and uploaded a new copy of the
/// same version every round: one per round for ever (I9: one copy per
/// losing version; I7: no sync loop). Fixed in tests/common: the copy is
/// known by the node it was made from. The run is also bounded by design
/// now and ends with `Event::Stuck`, which I7 reports.
#[test]
fn seed_320_no_conflict_copy_per_round_of_a_kept_back_item() {
    let sc = scenario("device \"Desk\" fat +19800", &seed_320_ops());
    let trace = run(&sc, Mutant::None);
    let found = check_trace(&trace, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{found:?}");
    let copies = trace.steps.last().map_or(0, |s| {
        s.after
            .server
            .tree
            .entries
            .keys()
            .filter(|p| p.contains(" (conflict "))
            .count()
    });
    assert_eq!(copies, 0, "the kept-back item's copy waits with it");
}

/// Seed 43 (I10 reported). A stand-in fault: it listed a kept-back item
/// by the path it had before the round, and in that round a folder above
/// it was renamed (by Hearth) and carried it along, so the listing named
/// a path the item had just left. Fixed in tests/common: an item is
/// listed by the path it has when the round is done.
#[test]
fn seed_43_a_listed_item_carried_along_by_its_folder() {
    passes(
        "device \"Lap\" apfs -18000\n\
         device \"Desk\" apfs +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         admin refuse \"d1/n2\" forbidden\n\
         \"Lap\" retype \"d1/n2\" c73\n\
         \"Desk\" rename \"d1\" \"n3\"\n\
         settle",
    );
}

/// Seed 50 (I10 reported; seed 840 is the same on another volume). A
/// stand-in fault, hidden until the `no_longer_shared` listing had to be
/// true of a folder the device holds: after the root was replaced the
/// stand-in still listed the departed share's folder, which had gone
/// with the old disk. Fixed in tests/common: a replaced root takes its
/// kept folders, its holding area and its listings with it.
#[test]
fn seed_50_a_replaced_root_lists_nothing_of_the_old_one() {
    passes(
        "device \"Lap\" ntfs +19800\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes",
        "admin share-leave \"Team\"\n\
         fault \"Lap\" root-replaced\n\
         confirm \"Lap\"\n\
         settle",
    );
}

/// Seed 1359 (the stand-in panicked: a tree the merge cannot read). A
/// stand-in fault: when a mount left, it took out of the synced tree
/// only what the device held of the mount. Here the device had deleted
/// a file of the read-only mount (it waits on Hearth, the name taken by
/// the person's new folder), so the file stayed in the synced tree
/// without its folder. Fixed in tests/common: the mount's whole subtree
/// leaves the synced tree.
#[test]
fn seed_1359_a_departed_mount_leaves_the_synced_tree_whole() {
    passes(
        "device \"Desk\" ntfs +0\n\
         mount \"Team\" trash=yes versions=yes perms=1 at-start=yes",
        "web create \"Team/n2\" c4\n\
         \"Desk\" retype \"Team/n2\" c7\n\
         admin share-leave \"Team\"\n\
         settle",
    );
}

/// Seed 3243 (I1: a version lost on Hearth). A stand-in fault, made
/// while fixing seed 320 and caught by the next run: a conflict copy of
/// a kept-back item is left out, but in the file-and-folder row the copy
/// is the item itself, renamed, not a new node. Leaving "the copy" out
/// deleted the kept-back file on Hearth, at a path Hearth refuses writes
/// at. Fixed in tests/common: only a copy that is a new node is left
/// out. Seeds 1236 and 3359 are the same fault.
#[test]
fn seed_3243_a_kept_back_file_is_not_deleted_as_its_own_copy() {
    passes(
        "device \"Lap\" ext4 +19800",
        "web create \"n1\" c6\n\
         admin refuse \"n1\" quota\n\
         web edit \"n1\" c17\n\
         \"Lap\" retype \"n1\" c20\n\
         settle",
    );
}

/// Seed 3359: see seed 3243 (in a mount without trash, where the loss
/// would have been final).
#[test]
fn seed_3359_a_kept_back_file_in_a_mount_without_trash() {
    passes(
        "device \"Lap\" ntfs +3600\n\
         mount \"Team\" trash=no versions=yes perms=5 at-start=yes",
        "web create \"Team/n2\" c5\n\
         admin refuse \"Team/n2\" virus\n\
         web edit \"Team/n2\" c23\n\
         \"Lap\" retype \"Team/n2\" c24\n\
         settle",
    );
}

/// Seed 1236: see seed 3243 (the file at the bottom of a deep chain of
/// folders renamed on the web, deleted and replaced by a folder).
#[test]
fn seed_1236_a_kept_back_file_replaced_by_a_folder_locally() {
    let device = "\"My:PC|with a name over thirty characters\"";
    let mut ops = format!("{device} mkdir \"d9\"\n");
    let mut chain = String::new();
    for i in 2..=18 {
        let _ = write!(chain, "/n{i}");
        let _ = writeln!(ops, "{device} mkdir \"d9{chain}\"");
    }
    let _ = write!(
        ops,
        "{device} create \"d9{chain}/n19\" c8\n\
         web rename \"d9\" \"d10\"\n\
         admin refuse \"d10{chain}/n19\" virus\n\
         web edit \"d10{chain}/n19\" c14\n\
         {device} delete \"d10{chain}/n19\"\n\
         {device} mkdir \"d10{chain}/n19\"\n\
         settle"
    );
    passes(&format!("device {device} ext4 +3600"), &ops);
}

/// Seed 3083 (I2 reported). A stand-in fault, made with the one-step
/// replace of seed 341: a file Hearth moved and edited is first moved on
/// the device, then replaced; the stand-in did not record the move in
/// the synced tree until the whole round was done, so at the replace
/// the old content read as unsynced at its new path. Fixed in
/// tests/common: the synced tree follows a move in the step that makes
/// it (sync.md 3.7 step 6).
#[test]
fn seed_3083_a_move_is_recorded_before_the_replace_that_follows() {
    passes(
        "device \"Lap\" ext4 +0\n\
         device \"Desk\" ntfs -18000\n\
         mount \"Team\" trash=no versions=no perms=31 at-start=yes",
        "web create \"Team/n2\" c2\n\
         fault \"Desk\" offline\n\
         \"Lap\" edit \"Team/n2\" c9\n\
         \"Lap\" rename \"Team/n2\" \"Team/n3\"\n\
         settle",
    );
}

/// Seed 3852 (I2 reported wrongly). A checker fault, in `check_i2`: it
/// looked for the removed file's content in the synced tree at the
/// file's path. The person had renamed the file (not yet synced) and
/// Hearth deleted it: by cell D the delete is applied, because "the
/// content is unchanged from base". The content was recorded as synced,
/// under the old name. Fixed: I2 looks for the content in the whole
/// synced tree, as the guarantee says ("content it has not recorded as
/// synced").
#[test]
fn seed_3852_a_renamed_file_is_still_the_synced_file() {
    passes(
        "device \"Lap\" ntfs +46800\n\
         device \"Phone-1\" ntfs -18000",
        "web mkdir \"d2\"\n\
         web create \"n2\" c1\n\
         web copy \"n2\" \"d2/n3\"\n\
         \"Lap\" edit \"d2/n3\" c8\n\
         fault \"Phone-1\" offline\n\
         \"Phone-1\" rename \"d2/n3\" \"d2/n4\"\n\
         web delete \"d2\"\n\
         admin empty-trash\n\
         settle",
    );
}

/// Seed 3823 (I6 reported). A stand-in fault: `settle` brought a
/// vanished root back without a step of its own, so the trace showed
/// the engine moving a file on Hearth while the root still read as
/// missing. Fixed in tests/common: the root's return is recorded before
/// any engine step.
#[test]
fn seed_3823_a_root_comes_back_as_its_own_step() {
    passes(
        "device \"Lap\" ext4 +19800",
        "web create \"n1\" c1\n\
         \"Lap\" mkdir \"d9\"\n\
         \"Lap\" mkdir \"d9/n3\"\n\
         \"Lap\" mkdir \"d9/n3/n4\"\n\
         \"Lap\" mkdir \"d9/n3/n4/n5\"\n\
         \"Lap\" mkdir \"d9/n3/n4/n5/n6\"\n\
         \"Lap\" rename \"d9\" \"d10\"\n\
         fault \"Lap\" offline\n\
         \"Lap\" rename \"n1\" \"d10/n3/n4/n5/n6/n1\"\n\
         fault \"Lap\" root-vanish\n\
         settle",
    );
}

/// Seed 1952 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`: whether an edit may reach Hearth was
/// judged by the rights at the path the person edited at. The file had
/// been moved out of a read-only mount first (a move R18 undoes), so it
/// is still that mount's file: its edit is refused, Hearth's version is
/// restored and the edit kept as a copy. Fixed: the rights are those of
/// the place the device's synced tree records the file at.
#[test]
fn seed_1952_rights_follow_the_file_not_the_path_it_was_moved_to() {
    passes(
        "device \"Lap\" fat +0\n\
         mount \"Team\" trash=yes versions=yes perms=1 at-start=yes",
        "web mkdir \"d1\"\n\
         web create \"Team/f3.txt\" c1\n\
         fault \"Lap\" offline\n\
         \"Lap\" rename \"Team/f3.txt\" \"d1/f3.txt\"\n\
         \"Lap\" edit \"d1/F3.TXT\" c9\n\
         settle",
    );
}

/// Seed 3437 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`: it did not know R8. One device moved a
/// file out of a folder, another replaced that folder by a file while
/// offline (deleting what it held of the folder): the moved file
/// "survives, at the place it was moved to", and the checker called it a
/// deleted content that came back. Fixed: a file deleted only with its
/// folder may stay when some side holds it outside that folder.
#[test]
fn seed_3437_r8_a_file_moved_out_of_a_deleted_folder_survives() {
    passes(
        "device \"Lap\" apfs -18000\n\
         device \"Desk\" apfs +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         fault \"Desk\" offline\n\
         \"Lap\" rename \"d1/n2\" \"n2\"\n\
         \"Desk\" retype \"d1\" c9\n\
         settle",
    );
}

/// Seed 1439, one of the six open findings of 2026-11-24 (I8: Hearth's
/// folder `n3` not on the device and not listed). A fault of the merge:
/// the person moved a synced folder into a folder that stays local in a
/// read-only mount, and the merge left the move in place, listed on the
/// device's path only, so Hearth's folder had nothing on the device
/// that stood for it. 3.5's row was read as
/// "out of or within" a read-only folder only; R18 completes it ("out
/// of, within or into ... undone on the device: the item goes back to
/// where Hearth has it"). Fixed in `reconcile`, stage 3.
///
/// The fix then showed a checker fault, in `check_i10`: everything
/// inside a listed folder was held to "left untouched", also the synced
/// folder being moved back out of it. Fixed: an entry that leaves a
/// listed folder for the place the synced tree records it at was moved
/// back, not touched. Seed 1819 is the same.
#[test]
fn seed_1439_an_undone_move_out_of_a_listed_folder() {
    passes(
        "device \"Desk\" ntfs -18000\n\
         mount \"Team\" trash=yes versions=yes perms=1 at-start=yes",
        "web create \"Team/n2\" c1\n\
         \"Desk\" retype \"Team/n2\" c7\n\
         web mkdir \"n3\"\n\
         \"Desk\" rename \"n3\" \"Team/n2/n3\"\n\
         settle",
    );
}

/// Seed 1819: see seed 1439.
#[test]
fn seed_1819_an_undone_move_into_a_new_local_folder() {
    passes(
        "device \"Lap\" fat +19800\n\
         mount \"Team\" trash=no versions=yes perms=1 at-start=yes",
        "web mkdir \"d1\"\n\
         \"Lap\" mkdir \"Team/d9\"\n\
         \"Lap\" rename \"d1\" \"Team/d9/d1\"\n\
         settle",
    );
}

/// Seed 2455 (I10 reported). A stand-in fault: it listed the conflict
/// copy of a refused edit before deciding that the edited file is kept
/// back (its path is denied), and then did not make the copy: a listing
/// of a file that is not there. Fixed in tests/common: the listings are
/// made after what is kept back is kept back.
#[test]
fn seed_2455_no_listing_of_a_copy_that_is_not_made() {
    passes(
        "device \"Lap\" apfs +3600\n\
         mount \"Team\" trash=yes versions=yes perms=1 at-start=yes",
        "web create \"Team/n2\" c1\n\
         fault \"Lap\" deny \"Team/n2\"\n\
         \"Lap\" edit \"Team/n2\" c5\n\
         settle",
    );
}

/// Seed 1363 (I1 reported wrongly, by a rule added in this work). A
/// checker fault, in `outcome::check_versions`: to find where Hearth has
/// a file the person replaced, it took any path at which the synced tree
/// records that content. A copy made since the last sync was so taken
/// for its original (which the person had edited meanwhile), and
/// deleting the copy retired nothing. Fixed: a file is followed back
/// through the person's own renames, and one made since the last sync
/// has its own path. Seed 1037 is the same.
#[test]
fn seed_1363_a_copy_is_not_its_original() {
    passes(
        "device \"Lap\" ntfs +3600",
        "web mkdir \"d1\"\n\
         web create \"n2\" c5\n\
         fault \"Lap\" offline\n\
         \"Lap\" copy \"n2\" \"d1/n3\"\n\
         \"Lap\" edit \"n2\" c9\n\
         \"Lap\" retype \"d1\" c10\n\
         settle",
    );
}

/// Seed 1037: see seed 1363 (the copy has a name Hearth refuses).
#[test]
fn seed_1037_a_copy_with_a_refused_name_is_not_its_original() {
    passes(
        "device \"Lap\" ntfs +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c1\n\
         \"Lap\" copy \"d1/n2\" \"d1/.htaccess\"\n\
         \"Lap\" edit \"d1/n2\" c8\n\
         \"Lap\" retype \"d1\" c11\n\
         settle",
    );
}

/// Seed 3934 (I7: a share's file uploaded as the person's own). A
/// stand-in fault: a mount that left while the device's root was away
/// was not noticed on that device at all, so when the disk came back the
/// folder was synced into the person's own files. R6: "nothing in it is
/// uploaded anywhere". Fixed in tests/common: the folder is shut out of
/// sync on the disk wherever the disk is.
#[test]
fn seed_3934_a_share_that_leaves_while_the_root_is_away() {
    passes(
        "device \"Lap\" apfs +0\n\
         mount \"Team\" trash=yes versions=yes perms=5 at-start=yes",
        "web create \"Team/n2\" c4\n\
         fault \"Lap\" root-vanish\n\
         admin share-leave \"Team\"\n\
         settle",
    );
}

/// The unbroken stand-in plays a scenario, given as its whole text,
/// without any violation.
fn passes_text(text: &str) {
    let sc = Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let found = violations(&sc);
    assert!(
        found.is_empty(),
        "\n{}",
        found
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Seed 8420 (the stand-in panicked: a tree the merge cannot read). A
/// stand-in fault: a restore brought back Hearth's tree of the backup's
/// day but not its shares, so the restored tree held a mount's folder
/// while the mount still read as gone. Fixed in tests/common: a backup
/// holds the mounts, and a restore brings them back with the tree.
#[test]
fn seed_8420_a_restore_brings_back_the_shares_of_its_day() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 8420
device "Desk" ntfs +46800
mount "Team" trash=yes versions=yes perms=1 at-start=yes
---
web mkdir "d2"
web create "Team/n3" c2
settle
web rename "Team/n3" "d2/n3"
admin share-leave "Team"
admin restore
settle
"#,
    );
}

/// Seed 4201 (I1, I2, I8, I10: an unsent edit lost). A stand-in fault,
/// found once I8 and I10 stopped excusing by path: a file kept back by a
/// refusal stayed at the name the person gave it, the merge (which knows
/// nothing of refusals) gave that name to a new file from Hearth, and
/// the stand-in put the new file on top: the edit was gone. Fixed in
/// tests/common: an item the device keeps for itself holds its name, and
/// the item that wants it is the name clash and waits (3.8, R10).
#[test]
fn seed_4201_an_arriving_file_does_not_land_on_a_kept_back_one() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 4201
device "Lap" ntfs +19800
device "Desk" ext4 -18000
---
web mkdir "d3"
web create "d3/n2" c7
admin refuse "d3/n2" forbidden
"Lap" edit "d3/n2" c8
"Lap" rename "d3/n2" "d3/n3"
"Desk" create "d3/n3" c19
settle
"#,
    );
}

/// Seed 4201, as shrunk for I8: the same fault without the edit.
#[test]
fn seed_4201_an_arriving_file_waits_for_a_kept_back_name() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 4201
device "Lap" ntfs +19800
device "Desk" ext4 -18000
---
web mkdir "d3"
web create "d3/n2" c7
admin refuse "d3/n2" forbidden
"Lap" rename "d3/n2" "d3/n3"
"Desk" create "d3/n3" c19
settle
"#,
    );
}

/// Seed 6331: see seed 4201 (the kept-back file moved into a folder
/// that was then renamed).
#[test]
fn seed_6331_an_arriving_file_waits_below_renamed_folders() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6331
device "Lap" ntfs +19800
device "Phone-1" ext4 +19800
---
web mkdir "d1"
web create "d1/n2" c5
admin refuse "d1/n2" quota
web mkdir "d9"
web mkdir "d9/n4"
web mkdir "d9/n4/n5"
web rename "d9" "d10"
"Lap" rename "d1/n2" "d10/n4/n5/n2"
"Lap" rename "d10" "n7"
"Phone-1" create "n7/n4/n5/n2" c16
settle
"#,
    );
}

/// Seed 8177 (I1, I2: an unsent edit lost). Two stand-in faults. After
/// a lost database it still knew, by its shared node ids, that a file
/// the person had since moved was Hearth's file elsewhere, which no
/// engine can know (I12: "compares disk and Hearth by content hash"),
/// and so "moved it back" into a denied path. Kept back there, the file
/// was then removed from the disk together with its folder, which
/// another device had deleted. Fixed in tests/common: without history a
/// file that is not where Hearth has it is a new file, and a folder
/// that holds a kept-back item stays (listed `holds_listed`).
#[test]
fn seed_8177_a_kept_back_file_is_not_removed_with_its_folder() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 8177
device "Lap" ext4 +46800
device "Desk" ext4 +3600
device "Phone-1" ntfs +0
---
web mkdir "d1"
"Lap" create "n2" c4
fault "Phone-1" offline
fault "Phone-1" deny "n2"
fault "Phone-1" db-deleted
"Phone-1" rename "n2" "d1/n2"
settle
"Phone-1" edit "d1/n2" c22
"Desk" delete "d1"
settle
"#,
    );
}

/// Seed 8177, as shrunk for I8: the first of the two faults alone.
#[test]
fn seed_8177_a_file_moved_after_a_lost_database_is_a_new_file() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 8177
device "Lap" ext4 +46800
device "Phone-1" ntfs +0
---
web mkdir "d1"
"Lap" create "n2" c4
fault "Phone-1" offline
fault "Phone-1" deny "n2"
fault "Phone-1" db-deleted
"Phone-1" rename "n2" "d1/n2"
web create "d1/n2" c16
settle
"#,
    );
}

/// Seed 6769 (I1, I7). A fault of the merge (stage 8): Hearth renamed
/// a file the device holds to a name that, on this volume, another file
/// of the device already has (`COM10` beside `com10` on NTFS). The
/// outcome held both names in one folder, which no such disk can, and
/// the person's delete of one then hit the other. Fixed in
/// `reconcile::resolve_device_names`: an item renamed into a clash
/// keeps the name it has here, listed, and its content goes on syncing
/// (3.8 with R10). The table test
/// `names_an_item_renamed_into_a_clash_keeps_its_name_here` states it.
#[test]
fn seed_6769_a_rename_into_a_clash_keeps_the_name_here() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6769
device "Lap" ntfs +0
---
web create "n1" c3
"Lap" create "COM10" c7
"Lap" rename "COM10" "com10"
web rename "n1" "COM10"
"Lap" delete "com10"
settle
"#,
    );
}

/// Seed 7797 (I1 reported wrongly). A checker fault, in
/// `outcome::check_versions`: after a lost database, a file on the disk
/// counts as kept when it differs from Hearth's at its path. The path
/// was compared exactly; Hearth had renamed the folder in case only,
/// which the device (offline, on a volume that folds case) had not
/// seen, so an equal file read as differing and was demanded for ever.
/// Fixed: the paths are compared as the device compares names.
#[test]
fn seed_7797_after_a_lost_database_paths_are_compared_as_the_volume_does() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 7797
device "Lap" apfs -18000
device "Desk" hfsplus +19800
---
web mkdir "d1"
web create "d1/n2" c5
fault "Lap" offline
fault "Desk" offline
web rename "d1" "D1"
"Desk" edit "D1/n2" c14
fault "Lap" db-deleted
fault "Lap" online
settle
"#,
    );
}

/// Seed 8005 (I6 reported wrongly). A checker fault, in `check_i6`:
/// from a restore to the next settled point it took every removal of a
/// file Hearth lacks for "a restored server read as a deletion". Here
/// the file was uploaded again, as the plan asks, and then a person
/// deleted it on Hearth (a mount without trash). Fixed: a content
/// Hearth has held again since the restore is past that rule.
#[test]
fn seed_8005_a_delete_after_the_resync_is_an_ordinary_delete() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 8005
device "Lap" ext4 -18000
mount "Team" trash=no versions=yes perms=31 at-start=yes
---
web create "Team/n2" c5
admin restore
"Lap" rename "Team/n2" "Team/n3"
web delete "Team/n3"
settle
"#,
    );
}

/// Seed 6041 (I7 reported): seed 4201's fault with a denied file. The
/// new `DEEP.TXT` from Hearth was put beside the denied `deep.txt` on a
/// volume that holds the two as one name, and the person's edit then
/// reached the wrong one.
#[test]
fn seed_6041_a_new_file_waits_for_a_denied_files_name() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6041
device "Lap" hfsplus +19800
device "Desk" ntfs +46800
device "Phone-1" ntfs +0
---
"Lap" mkdir "d11"
"Lap" mkdir "d11/n2"
"Lap" mkdir "d11/n2/n3"
"Lap" mkdir "d11/n2/n3/n4"
"Lap" mkdir "d11/n2/n3/n4/n5"
"Lap" mkdir "d11/n2/n3/n4/n5/n6"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
"Lap" create "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/deep.txt" c8
web rename "d11" "d12"
"Desk" rename "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13" "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n17"
fault "Phone-1" deny "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n17/n14/deep.txt"
"Lap" delete "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n17/n14/DEEP.TXT"
"Lap" create "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n17/n14/DEEP.TXT" c70
"Phone-1" edit "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n17/n14/DEEP.TXT" c74
settle
"#,
    );
}

/// Seed 7298 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`: an edit made offline was judged by the
/// rights at the time and place it was made. Before it was sent,
/// another device moved the folder into a mount without the right to
/// update, so Hearth's version is restored and the edit kept as a copy.
/// Fixed: the rights are those of the mount Hearth holds the replaced
/// content in while the change is unsent.
#[test]
fn seed_7298_rights_are_those_where_the_file_is_when_the_edit_is_sent() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 7298
device "Desk" ntfs +46800
device "Phone-1" hfsplus +46800
mount "Team" trash=yes versions=yes perms=5 at-start=yes
---
web mkdir "d1"
web create "d1/n2" c2
fault "Desk" offline
"Desk" edit "d1/n2" c8
"Phone-1" rename "d1" "Team/d1"
settle
"#,
    );
}

/// Seed 6212 (I8 reported). A stand-in fault: a file of a mount, moved
/// out locally but kept back, was uploaded as the person's own once the
/// mount had left; another device, which still had the mount's folder as
/// a leftover, took its copy there for that very file (same node id)
/// and never got the new one. Fixed in tests/common: what stays of a
/// departed mount gets identities of its own.
#[test]
fn seed_6212_a_departed_shares_leftover_is_a_file_of_its_own() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6212
device "Lap" ext4 +3600
device "Desk" ext4 +46800
mount "Team" trash=yes versions=yes perms=31 at-start=yes
---
web mkdir "d2"
web create "Team/n3" c1
admin refuse "Team/n3" quota
"Lap" rename "Team/n3" "d2/n3"
admin share-leave "Team"
settle
"#,
    );
}

/// Seed 5814 (I10 reported). A fault of the merge: Hearth replaced a
/// folder by a file of the same name while the device had an ignored
/// file in the folder. The folder stays (3.14), but it was put back
/// after the name stages, so the outcome held the folder and the file
/// at one path and the stand-in's disk showed the file. Fixed in
/// `reconcile`: the folder is kept before the name stages and holds its
/// name; the file waits, listed. The table test
/// `r16_a_folder_kept_for_ignored_files_holds_its_name` states it.
#[test]
fn seed_5814_a_folder_kept_for_ignored_files_holds_its_name() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 5814
device "My:PC|with a name over thirty characters" ext4 +46800
device "Desk" hfsplus +0
---
web mkdir "d2"
"Desk" create "d2/~$lock.docx" c10
web retype "d2" c12
settle
"#,
    );
}

/// Seed 7446: see seed 5814.
#[test]
fn seed_7446_a_folder_kept_for_a_lock_file_holds_its_name() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 7446
device "Lap" apfs +19800
device "Desk" apfs +19800
device "Phone-1" fat +0
---
web mkdir "d1"
"Desk" mkdir "d1/d6"
"Lap" create "d1/d6/.~lock.report.odt#" c69
web retype "d1/d6" c70
settle
"#,
    );
}

/// Seed 1383, one of the six open findings of 2026-11-24 (I1, I2, I10:
/// the device's unsent edit was replaced by a folder). A stand-in fault:
/// Hearth refuses writes to `n1`, so the device's edit is kept back; the
/// web then turns `n1` into a folder, which is a new entry, and the
/// stand-in kept back only the entries it already knew at the refused
/// path. The new folder was put on top of the kept-back file. Fixed in
/// tests/common (`hold_back`): every entry whose path on either side,
/// before or after the round, lies under a refused or denied path is
/// kept back. The merge and the checkers were right: all three
/// guarantees named the loss.
#[test]
fn seed_1383_a_folder_made_on_hearth_does_not_land_on_a_kept_back_edit() {
    passes(
        "device \"Lap\" ext4 -18000",
        "\"Lap\" create \"n1\" c5\n\
         admin refuse \"n1\" locked\n\
         \"Lap\" edit \"n1\" c7\n\
         web retype \"n1\" c8\n\
         settle",
    );
}

/// Seed 1300, one of the six open findings of 2026-11-24 (I7: "content
/// c2 ... is on Hearth again"). A checker fault, in
/// `outcome::check_versions`: a change the device could not send because
/// Hearth refuses writes at the file's path was excused by the path the
/// file has on the device. Here the person renamed the file away from
/// the refused path and then deleted it; the entry on Hearth is still at
/// the refused path and cannot be deleted. Fixed: from the refusal on,
/// what Hearth holds under the refused path may stay (I10: "left
/// untouched on the side that has them"), wherever the device's copy
/// went.
#[test]
fn seed_1300_a_refused_file_renamed_and_deleted_on_the_device_stays_on_hearth() {
    passes(
        "device \"My:PC|with a name over thirty characters\" fat +46800",
        "web create \"n1\" c2\n\
         admin refuse \"n1\" quota\n\
         \"My:PC|with a name over thirty characters\" rename \"n1\" \"n2\"\n\
         \"My:PC|with a name over thirty characters\" delete \"n2\"\n\
         settle",
    );
}

/// Seed 562 (the stand-in panicked: two items at one name on Hearth). A
/// stand-in fault and a checker fault. Hearth has a folder `README` and
/// a file `readme`, which waits on this NTFS device for its name. The
/// person renames the folder to `readme`: now two items want one name on
/// Hearth, and by the creation rows of 3.5 ("one side created a name the
/// other side moved a node to") the folder keeps it and the file becomes
/// a conflict copy, a rename on Hearth by the device that meets the
/// clash (R11). The stand-in sent the folder's move before the file had
/// stepped aside. Fixed in tests/common (`push_to_server`): a write is
/// sent only when Hearth can take it. And `check_i10` forbade every
/// write to a Hearth item that waits for its name; it now lets the
/// waiting item step aside for an item this device moves onto its very
/// name, and still reports a rename that only makes it fit the device.
#[test]
fn seed_562_a_waiting_file_steps_aside_for_a_folder_renamed_onto_its_name() {
    passes(
        "device \"Desk\" ntfs +0",
        "web create \"README\" c13\n\
         web retype \"README\" c19\n\
         web create \"readme\" c21\n\
         \"Desk\" rename \"README\" \"readme\"\n\
         settle",
    );
}

/// Seed 563 (I3 reported wrongly: a folder deleted in one request "over
/// an entry not as synced"). A checker fault, in `check_i3`: one device
/// renamed a file inside a folder while another, offline, deleted the
/// folder. The delete wins (D). The check asked that everything below
/// the folder be in the synced tree under the same relative path; R27
/// asks that every file in it hold the device's synced content "for
/// that entry", and a renamed file is still that entry. Fixed: the
/// contents are looked for in the whole synced tree, as for every other
/// write. The stand-in was changed as well, to what 3.5 says of such a
/// folder ("one request ... only when every node below it is unchanged
/// on Hearth since the base; otherwise child by child").
#[test]
fn seed_563_a_folder_with_a_renamed_child_is_deleted_child_by_child() {
    passes(
        "device \"Lap\" hfsplus +0\n\
         device \"Phone-1\" ext4 +46800",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c1\n\
         fault \"Phone-1\" offline\n\
         \"Lap\" rename \"d1/n2\" \"d1/n3\"\n\
         \"Phone-1\" delete \"d1\"\n\
         settle",
    );
}

/// Seed 1883, one of the six open findings of 2026-11-24 (I6: "content
/// c4 removed from the device" after a restore). A stand-in fault and a
/// checker fault; the FAT volume had no part in it. After the restore
/// the device uploaded its file again, as the plan asks; then the web
/// edited it, in a mount without versions. The stand-in replaced the
/// device's file in two steps, the path empty in between (seed 341's
/// fault: 3.7 step 4 is a swap), and `check_i6` took the empty step for
/// a file deleted because of the restore. It also had no memory of what
/// Hearth had held again since the restore, so a file uploaded again
/// and then replaced or deleted by a person read as lost (seed 8005).
/// Fixed in tests/common (old and new are swapped in one step) and in
/// `check_i6`, which since R22 judges the whole resync without history:
/// what leaves a disk's real names is among Hearth's current files or
/// has been since the restore.
#[test]
fn seed_1883_a_file_uploaded_again_after_a_restore_and_then_edited_on_hearth() {
    passes(
        "device \"Desk\" fat +19800\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes",
        "web create \"Team/n2\" c4\n\
         web rename \"Team/n2\" \"Team/n3\"\n\
         admin restore\n\
         web edit \"Team/n3\" c13\n\
         settle",
    );
}

/// Seed 1311, one of the six open findings of 2026-11-24 (I10: "listed
/// item left untouched ... found None"). A fault of the trace's format
/// and of the checker that read it. Two devices on APFS and the web
/// make `README` and `readme` in one folder. The second device's own
/// `README` loses to Hearth's and becomes a conflict copy; of Hearth's
/// `README` and `readme`, which are one name on that volume, one waits,
/// listed `name_clash`. A listing was then a path without a side, and
/// `check_i10` took the listing of Hearth's waiting `README` for one of
/// the device's own file at that path, which had rightly been renamed.
/// Fixed: a listing names its side (`trace::ListedAt`), and no checker
/// guesses it from a path.
#[test]
fn seed_1311_a_listing_of_hearths_item_is_not_one_of_the_devices_file_there() {
    passes(
        "device \"Desk\" apfs +0\n\
         device \"Phone-1\" apfs +19800",
        "web mkdir \"d1\"\n\
         fault \"Desk\" offline\n\
         fault \"Phone-1\" offline\n\
         \"Phone-1\" create \"d1/README\" c8\n\
         web create \"d1/readme\" c9\n\
         \"Desk\" create \"d1/README\" c14\n\
         settle",
    );
}

/// Seed 219 (I1 reported wrongly: "content c1 ... in neither place"). A
/// checker fault, in `outcome::check_versions`. A device made a copy of
/// a file while offline and its root was then replaced: the copy went
/// with the disk. The check kept the content live because another
/// device still held it, but that was the other device's synced copy of
/// a file the web had already edited, only waiting to be replaced.
/// Fixed: after a replaced root a content stays live as often as
/// Hearth's files hold it, or another device holds it as a file of its
/// own; a synced copy stands for Hearth's file and nothing more. Seed
/// 3588 is the same.
#[test]
fn seed_219_a_stale_copy_elsewhere_does_not_keep_a_lost_file_alive() {
    passes(
        "device \"Lap\" ext4 +0\n\
         device \"Desk\" ntfs +19800",
        "web mkdir \"d1\"\n\
         web create \"n2\" c1\n\
         fault \"Lap\" offline\n\
         fault \"Desk\" offline\n\
         \"Desk\" copy \"n2\" \"d1/n3\"\n\
         web edit \"n2\" c6\n\
         fault \"Desk\" root-replaced\n\
         confirm \"Desk\"\n\
         settle",
    );
}

/// Seed 3588: see seed 219. Here the files went outside sync first (the
/// person renamed their folder to an ignored name, which deletes them
/// on Hearth, R21 part 2) and then went with the replaced root, while
/// another device, paused for a mass change, still held its copies.
///
/// The last `confirm "Lap"` was added with the review of 2026-11-28
/// (finding 8): Lap's confirmation of its replaced root approves no mass
/// change, so Lap's mirror of Desk's confirmed delete of 51 files is a
/// burst of its own that pauses and waits for its person, who answers
/// it. (The lead's ruling MQ12 changes nothing here: Lap holds no
/// approval, and the files its pause asks about were deleted on Hearth
/// after anything Lap confirmed.) Without that answer the run ends with
/// Lap paused, which the runner rule reports; the checks of the run are
/// otherwise as before.
#[test]
fn seed_3588_files_renamed_out_of_sync_and_then_lost_with_their_root() {
    let mut ops = String::from(
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c3\n\
         web mkdir \"d9\"\n\
         web create \"d9/n4\" c9\n\
         web create \"d9/n5\" c10\n",
    );
    for i in 6..=54 {
        let _ = writeln!(ops, "web create \"d9/n{i}\" c{}", i + 14);
    }
    ops.push_str(
        "\"Desk\" delete \"d9\"\n\
         \"Lap\" rename \"d2\" \"~$lock.docx\"\n\
         fault \"Lap\" root-replaced\n\
         confirm \"Lap\"\n\
         confirm \"Desk\"\n\
         confirm \"Lap\"\n\
         settle",
    );
    passes(
        "device \"Lap\" hfsplus +0\n\
         device \"Desk\" ntfs +0",
        &ops,
    );
}

/// Seed 408 (I10 reported: a listed folder "left untouched ... found
/// None"). A checker fault and a stand-in fault, both from the listing
/// R21 part 3 adds. A folder the device deleted stays on Hearth for a
/// file this device cannot hold, and is made again on the device,
/// listed `kept_for_ignored`. Another device then renames the folder,
/// in case only. `check_i10` held the folder to "left untouched" like
/// 3.14's folder that stays on the device alone; but this one is on
/// both sides and syncs like any folder. And the stand-in kept the
/// listing under the folder's old path. Fixed in `touched_listed_items`
/// and in tests/common (the listing follows the folder).
#[test]
fn seed_408_a_folder_kept_for_hearths_sake_is_renamed_like_any_folder() {
    passes(
        "device \"Lap\" ntfs -18000\n\
         device \"Phone-1\" ext4 -18000",
        "web mkdir \"d1\"\n\
         web create \"d1/Nul.tar.gz\" c9\n\
         \"Lap\" retype \"d1\" c11\n\
         \"Phone-1\" rename \"d1\" \"D1\"\n\
         settle",
    );
}

/// Seed 1662 (I1: a version lost). A stand-in fault. Its trees share
/// node ids between the devices and Hearth. A file the web deleted came
/// back from a device that had lost its database (R13), and the
/// stand-in uploaded it under the id of the deleted entry; another
/// device, which had edited the deleted file, took the file that came
/// back for the entry it knew and sent its edit over it. On Hearth the
/// file that comes back is a new entry ("no id is given out twice", R22
/// part 1), so the edit meets another file at its name and both are
/// kept. Fixed in tests/common (`forget_identities`): a file whose entry
/// Hearth has deleted gets an id of its own before it is sent again.
/// The checker was right.
#[test]
fn seed_1662_a_file_that_comes_back_is_a_new_entry() {
    let mut ops = String::from(
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c1\n\
         web mkdir \"d11\"\n\
         web create \"d11/n4\" c16\n",
    );
    for i in 5..=54 {
        let _ = writeln!(ops, "web create \"d11/n{i}\" c{}", i + 19);
    }
    ops.push_str(
        "web delete \"d11\"\n\
         web delete \"d1/n2\"\n\
         \"Phone-1\" edit \"d1/n2\" c75\n\
         fault \"Desk\" db-deleted\n\
         confirm \"Desk\"\n\
         confirm \"Phone-1\"\n\
         settle",
    );
    passes(
        "device \"Desk\" ext4 +19800\n\
         device \"Phone-1\" ntfs +46800",
        &ops,
    );
}

/// Seed 1240 (I8 and I10 reported). Two stand-in faults. Hearth
/// refuses writes to a file; the web then renames its folder to an
/// ignored name, which for the devices deletes the folder (R21 part 2).
/// The stand-in keeps back what lies under a refused path, on the device
/// too, and keeps the folder for it. First, it listed the kept-back file
/// before it had kept the folder, when the file had no path any more,
/// and so did not list it at all. Second, when one device had sent the
/// folder up again as a new one, the other kept its own folder beside
/// Hearth's of the same name, and listed it as held for the file, which
/// is untrue once Hearth has that folder: the two are one folder (3.5,
/// "folder and folder"). Fixed in tests/common (`hold_back`,
/// `keep_folders_of_kept_back`). The checkers were right.
#[test]
fn seed_1240_a_kept_back_file_is_listed_by_the_path_it_keeps() {
    passes(
        "device \"Desk\" ext4 +46800\n\
         device \"Phone-1\" ext4 -18000",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         admin refuse \"d1/n2\" forbidden\n\
         web rename \"d1\" \"cache.tmp\"\n\
         settle",
    );
}

/// Seed 1137 (I10 reported wrongly: a folder "not listed" as
/// `kept_for_ignored`). A checker fault, in the rule R21 part 3 adds.
/// The person deleted a folder whose file Hearth refuses writes to, so
/// the file and its folder stay on Hearth. That is not R21's case (the
/// device syncs the file; Hearth refuses the delete), and the folder is
/// listed as M18 (c) reads it, not `kept_for_ignored`. Fixed: the rule
/// asks for the listing only where Hearth holds in the folder something
/// outside sync, or something the device lists as a name it cannot hold
/// or the second of a name clash. Seeds 2263 and 3155 are the same.
#[test]
fn seed_1137_a_folder_kept_for_a_refused_file_is_not_kept_for_ignored() {
    passes(
        "device \"Phone-1\" ext4 +3600",
        "web mkdir \"d1\"\n\
         \"Phone-1\" create \"d1/n2\" c8\n\
         admin refuse \"d1/n2\" quota\n\
         \"Phone-1\" delete \"d1\"\n\
         settle",
    );
}

/// Seed 2621 (I3 reported wrongly: a folder's delete "while listed as
/// kept on Hearth"). A checker fault, in the rule R21 part 3 adds. The
/// person turned a folder into a file, and the disk then denies that
/// path. The file cannot be read, so it is listed `denied`; the folder
/// the person deleted is still theirs to delete on Hearth, and what was
/// in it was synced. The rule took the `denied` listing, which keeps
/// the device's item back on both sides, for an entry of Hearth's that
/// the device does not sync. Fixed as for seed 1137.
#[test]
fn seed_2621_a_denied_path_does_not_keep_a_deleted_folder_on_hearth() {
    passes(
        "device \"Lap\" apfs +19800",
        "web mkdir \"d1\"\n\
         web mkdir \"d2\"\n\
         web create \"d2/n3\" c4\n\
         web create \"d1/n4\" c5\n\
         fault \"Lap\" offline\n\
         \"Lap\" retype \"d2/n3\" c7\n\
         \"Lap\" retype \"d1\" c9\n\
         fault \"Lap\" deny \"d1\"\n\
         settle",
    );
}

/// Seed 8712 (I1: a version lost). A fault of the merge, in the synced
/// tree it hands on (`reconcile`, `settled_base`). A device holds a
/// file under its old name because it cannot hold Hearth's (`what?`,
/// R10). The web then moves the file's folder into a folder that waits
/// on this device for its name, so the file is on Hearth alone and the
/// device's copy goes. The merge kept the file in the synced tree all
/// the same ("a listed item keeps its synced state"), and the next
/// merge read the copy that had gone as deleted by the person: the
/// delete was sent, and every device lost the file. Fixed: a listed
/// item keeps its synced state only while the device holds it.
/// `tests/decision_table.rs` has the merge's own test of it
/// (`names_an_item_moved_into_a_folder_that_waits...`).
#[test]
fn seed_8712_an_item_moved_into_a_waiting_folder_is_not_deleted_on_hearth() {
    passes(
        "device \"Lap\" ntfs +46800\n\
         device \"Desk\" ext4 +3600\n\
         device \"Phone-1\" ntfs +46800",
        "web mkdir \"d2\"\n\
         web create \"n2\" c2\n\
         web create \"Stra\\u{df}e\" c5\n\
         web create \"STRA\\u{1e9e}E\" c6\n\
         web rename \"n2\" \"what?\"\n\
         \"Lap\" retype \"Stra\\u{df}e\" c11\n\
         \"Desk\" rename \"what?\" \"d2/what?\"\n\
         web rename \"d2\" \"Stra\\u{df}e/d2\"\n\
         settle",
    );
}

/// Seed 8451 (I7 reported wrongly: "content c4 ... is on Hearth again").
/// A checker fault, in `outcome::check_versions`. One device renamed a
/// file to an ignored name, which deletes it on Hearth (R21 part 2);
/// another, offline, lost its database and so cannot know of that
/// delete: its copy comes back (R13). The first person then edited
/// their file under the ignored name. The check counts live files by
/// content, took that edit for the end of the content, and called the
/// file that came back a resurrection. Fixed: what a device's disk
/// holds, and Hearth lacks at that path, when the device loses its
/// database may stay on Hearth.
#[test]
fn seed_8451_a_file_that_comes_back_after_a_lost_database_may_stay() {
    passes(
        "device \"Lap\" ntfs +46800\n\
         device \"Desk\" apfs -18000",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c4\n\
         fault \"Lap\" offline\n\
         \"Desk\" rename \"d2/n2\" \"d2/.~lock.report.odt#\"\n\
         fault \"Lap\" db-deleted\n\
         \"Desk\" edit \"d2/.~lock.report.odt#\" c9\n\
         settle",
    );
}

/// Seed 9809 (the stand-in panicked: two items at one name on a disk).
/// A fault of the merge, in its last stage (`resolve_device_names`).
/// The person renamed a file to `Thumbs.db`, an ignored name; the web
/// then renamed a folder to `thumbs.db`, which is not ignored (the
/// rules match exact case) and which NTFS holds as the same name. The
/// merge left names outside sync out of the device's picture, as R21
/// says, and so did not see that the disk holds the name: it put the
/// folder on top of the file. Fixed: what the disk holds outside sync
/// holds its name there; the folder keeps the name it has on this
/// device, listed (R10).
#[test]
fn seed_9809_an_ignored_file_on_the_disk_holds_its_name() {
    passes(
        "device \"My:PC|with a name over thirty characters\" ntfs -18000",
        "web mkdir \"d1\"\n\
         web create \"n2\" c3\n\
         \"My:PC|with a name over thirty characters\" rename \"n2\" \"Thumbs.db\"\n\
         web rename \"d1\" \"thumbs.db\"\n\
         settle",
    );
}

/// Seed 9168 (I10: a `kept_for_ignored` listing that is untrue). A fault
/// of the merge. The device keeps a folder Hearth deleted, for the
/// ignored folder in it (3.14); Hearth then has a new folder of the
/// same name. The merge kept the device's folder for itself, listed,
/// and made Hearth's wait for the name, as it rightly does for a file
/// (contract-questions M18 (b)); but two folders of one name are one
/// folder (3.5, "folder and folder"), and the listing says of a folder
/// Hearth now has that Hearth does not have it. Fixed in `reconcile`:
/// the kept folder becomes Hearth's, with what it held outside sync.
#[test]
fn seed_9168_a_kept_folder_becomes_hearths_new_folder_of_that_name() {
    passes(
        "device \"Lap\" ntfs +0",
        "web mkdir \"d2\"\n\
         \"Lap\" mkdir \"d2/.~lock.report.odt#\"\n\
         web retype \"d2\" c7\n\
         web retype \"d2\" c13\n\
         settle",
    );
}

// The review of 2026-11-27 (docs/reviews/2026-11-27-model.md on the
// branch review-model): its six failing seeds and the scenarios of its
// findings 7, 8, 9 and 19, each fixed at the root. For a checker's
// fault, a companion trace one change away from the correct run must
// still be reported (the review's note 40: a narrowed rule must still
// catch the wrong run beside the right one).

/// The stand-in's trace of `sc` with `change` made to the snapshot of
/// its last settled point: the run one change away from the correct one.
fn last_settled_changed(
    sc: &Scenario,
    change: impl Fn(&mut hearth_sync_model::trace::Snapshot),
) -> hearth_sync_model::trace::Trace {
    let mut t = run(sc, Mutant::None);
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, hearth_sync_model::trace::Event::Settled))
        .expect("a settled point");
    change(&mut t.steps[at].after);
    t
}

/// Puts entry `id` back among Hearth's files in snapshot `s`, holding
/// `hash`, at a path of its own: Hearth still has the entry with that
/// content, so nothing of it had to go to a computer's trash.
fn hearth_still_has(
    s: &mut hearth_sync_model::trace::Snapshot,
    id: hearth_sync_model::tree::EntryId,
    hash: &str,
) {
    let tree = std::sync::Arc::make_mut(&mut s.server.tree);
    let path = format!("still-there-{id}");
    tree.entries.insert(
        path.clone(),
        Kind::File {
            hash: hash.into(),
            mtime: 0,
        },
    );
    tree.ids.insert(path, id);
}

/// Whether some violation of `g` names `words` in what it expected.
fn reported(
    t: &hearth_sync_model::trace::Trace,
    g: hearth_sync_model::check::Guarantee,
    words: &str,
) -> bool {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .any(|v| v.guarantee == g && v.expected.contains(words))
}

/// Seed 11305 (I7 reported wrongly; the review's finding 1). A checker
/// fault, in `outcome::Window::from`: the exact outcome started every
/// device's tree of a window as a copy of Hearth's, so what a disk held
/// outside sync was not in the merge's question, and the folder that
/// 3.14 keeps for its ignored files read as one to remove. Fixed: each
/// device's tree of a window starts from its disk.
#[test]
fn seed_11305_the_exact_outcome_knows_what_a_disk_holds_outside_sync() {
    let header = "device \"Desk\" apfs +46800";
    let ops = "web mkdir \"d1\"\n\
               \"Desk\" create \"d1/Thumbs.db\" c7\n\
               settle\n\
               web delete \"d1\"\n\
               settle";
    passes(header, ops);
    // One change away: the kept folder taken off the disk, ignored file
    // and all, is reported (the exact outcome keeps it).
    let wrong = last_settled_changed(&scenario(header, ops), |s| {
        let d = s.devices.get_mut("Desk").expect("device");
        d.tree = hearth_sync_model::trace::Shared::new(hearth_sync_model::tree::PathTree::new());
        d.listed.clear();
    });
    assert!(reported(
        &wrong,
        hearth_sync_model::check::Guarantee::I7,
        "the model's settled outcome"
    ));
}

/// Seed 14340 (I7 reported wrongly; the review's finding 2). A checker
/// fault, in `outcome::check_versions`: one file edited on two devices
/// that spell it differently (one has seen a case-only rename, the other
/// not) was retired twice, by two places, and a copy of it with the same
/// content lost its count. Fixed: a replaced file is known by Hearth's
/// entry (R50).
#[test]
fn seed_14340_one_file_two_spellings_is_retired_once() {
    let header = "device \"Lap\" apfs +19800\ndevice \"Desk\" ext4 +46800";
    let ops = "web mkdir \"d1\"\n\
               web mkdir \"d2\"\n\
               web create \"d1/f3.txt\" c1\n\
               fault \"Lap\" offline\n\
               \"Desk\" rename \"d1/f3.txt\" \"d1/F3.TXT\"\n\
               \"Lap\" copy \"d1/F3.TXT\" \"d2/n5\"\n\
               \"Lap\" edit \"d1/F3.TXT\" c12\n\
               \"Desk\" edit \"d1/F3.TXT\" c13\n\
               settle";
    passes(header, ops);
    // One change away: the copy the person made gone from everywhere.
    let wrong = last_settled_changed(&scenario(header, ops), |s| {
        let mut hearth = (*s.server.tree).clone();
        hearth.entries.remove("d2/n5");
        hearth.ids.remove("d2/n5");
        s.server.tree = hearth_sync_model::trace::Shared::new(hearth);
        for d in s.devices.values_mut() {
            let mut disk = (*d.tree).clone();
            disk.entries.retain(|p, _| !p.ends_with("n5"));
            d.tree = hearth_sync_model::trace::Shared::new(disk);
        }
    });
    assert!(reported(
        &wrong,
        hearth_sync_model::check::Guarantee::I1,
        "which no person replaced or deleted"
    ));
}

/// Seed 13692 (I3 and I1 reported; the review's finding 3). A stand-in
/// fault, in `hold_back`: a download cancelled because its folder was
/// kept back left its row in the synced tree; the row then read as the
/// person's delete, and the folder's delete went to Hearth in one
/// request with a version the device never had. The checkers were right.
/// Fixed: what `hold_back` takes out of the device's tree it takes out of
/// the synced tree too, unless the device held it as synced already.
#[test]
fn seed_13692_a_cancelled_download_leaves_no_synced_row() {
    passes(
        "device \"Lap\" apfs +0",
        "web mkdir \"d2\"\n\
         web retype \"d2\" c5\n\
         \"Lap\" retype \"d2\" c9\n\
         web create \"d2/README\" c10\n\
         web create \"d2/readme\" c11\n\
         fault \"Lap\" offline\n\
         \"Lap\" retype \"d2\" c12\n\
         fault \"Lap\" deny \"d2\"\n\
         settle",
    );
}

/// Seed 10593 (I7 reported; the review's finding 4). A stand-in fault,
/// in `keep_folders_of_kept_back`: a folder kept for a denied file kept
/// its place on the disk but lost its synced row, so the file's row was
/// an orphan and went too; from then on both were local creations: the
/// device renamed the web's new file to a conflict copy, made the folder
/// again on Hearth for a file it cannot read, and uploaded the file as
/// new after the person's rename. The checkers were right. Fixed: a
/// folder kept for a kept-back item keeps its synced row. Also asserted:
/// before the person's rename the device writes nothing to Hearth.
#[test]
fn seed_10593_a_folder_kept_for_a_denied_file_keeps_its_synced_row() {
    let sc = scenario(
        "device \"Lap\" ntfs +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c3\n\
         fault \"Lap\" deny \"d1/n2\"\n\
         web retype \"d1\" c13\n\
         settle\n\
         \"Lap\" rename \"d1\" \"n3\"\n\
         settle",
    );
    let t = run(&sc, Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{found:#?}");
    let first = t
        .steps
        .iter()
        .position(|s| matches!(s.event, hearth_sync_model::trace::Event::Settled))
        .expect("settled");
    // The person's rename: the first act after the first settled point.
    let rename = (first..t.steps.len())
        .find(|i| {
            matches!(
                t.steps[*i].event,
                hearth_sync_model::trace::Event::Person { .. }
            )
        })
        .expect("the rename");
    // Everything before the rename came from the web: the device has
    // nothing of its own to write (the review saw the web's new file
    // renamed to a conflict copy and the folder made again on Hearth).
    for step in &t.steps[..rename] {
        assert!(
            !matches!(
                &step.event,
                hearth_sync_model::trace::Event::Engine {
                    action: hearth_sync_model::trace::EngineAction::Request(
                        hearth_sync_model::trace::Request {
                            kind: hearth_sync_model::trace::RequestKind::Write(_),
                            ..
                        }
                    ),
                    ..
                }
            ),
            "a write before the person's rename: {:?}",
            step.event
        );
    }
}

/// Seed 15434 (the stand-in panicked; the review's finding 5). A
/// stand-in fault, in `hold_back`: an item kept back was put back on
/// Hearth at a name the round had just given the device's new folder.
/// Fixed: the kept-back item holds its name, and the newcomer waits,
/// listed `name_clash` on the device.
#[test]
fn seed_15434_a_kept_back_item_holds_its_name_on_hearth() {
    passes(
        "device \"Lap\" ext4 +19800",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c2\n\
         fault \"Lap\" deny \"d2/n2\"\n\
         web rename \"d2/n2\" \"d2/n3\"\n\
         \"Lap\" mkdir \"d2/n3\"\n\
         settle",
    );
}

/// Seed 10717 (I7 reported wrongly; the review's finding 6). A checker
/// fault, in `outcome::check_versions`: an edit of a synced file that the
/// person then renamed to a name Hearth refuses cannot be sent (3.8: it
/// "stays local and is listed"; I10), so Hearth keeps the old content;
/// the checker excused such a change only under a refused or denied path
/// or a name outside sync. Fixed: a change whose file sits under a name
/// Hearth refuses is excused too.
#[test]
fn seed_10717_an_edit_under_a_name_hearth_refuses_is_not_sent() {
    let header = "device \"Desk\" ext4 +19800";
    let ops = "web create \"n1\" c1\n\
               fault \"Desk\" offline\n\
               \"Desk\" rename \"n1\" \"n2\"\n\
               \"Desk\" edit \"n2\" c6\n\
               \"Desk\" rename \"n2\" \"back\\\\slash\"\n\
               settle";
    passes(header, ops);
    // One change away: Hearth's copy gone although nothing could be
    // sent; Hearth's end of the pair no longer exists, so the listing is
    // untrue.
    let wrong = last_settled_changed(&scenario(header, ops), |s| {
        s.server.tree =
            hearth_sync_model::trace::Shared::new(hearth_sync_model::tree::PathTree::new());
    });
    assert!(reported(
        &wrong,
        hearth_sync_model::check::Guarantee::I10,
        "true of this item"
    ));
    // And the narrowed version rule itself (the review of 2026-11-28,
    // note 22): renamed to a name Hearth takes, the edit goes up, and
    // Hearth's old content back at the old name is reported.
    let sent = ops.replace("back\\\\slash", "ok");
    assert_ne!(sent, ops);
    let wrong = last_settled_changed(&scenario(header, &sent), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "n1".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c1".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("n1".into(), 99);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c1 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// The review's finding 7 (a fault of the merge, its scenario failing
/// the model's own checkers): a file Hearth refuses the name of, in a
/// folder Hearth moves into a folder this NTFS device cannot hold, was in
/// neither tree. Fixed in `reconcile`: what stays on the device keeps its
/// folders on the device (R44, `holds_listed`).
#[test]
fn finding_7_a_file_that_stays_on_the_device_keeps_its_folder() {
    let sc = scenario(
        "device \"Lap\" ntfs +0",
        "web mkdir \"g\"\n\
         web create \"g/k.txt\" c0\n\
         settle\n\
         fault \"Lap\" offline\n\
         \"Lap\" create \"g/.htaccess\" c9\n\
         web mkdir \"what?\"\n\
         web rename \"g\" \"what?/g\"\n\
         fault \"Lap\" online\n\
         settle",
    );
    let t = run(&sc, Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{found:#?}");
    let end = &t.steps.last().expect("steps").after.devices["Lap"];
    assert_eq!(end.tree.hash_at("g/.htaccess"), Some(&"c9".to_string()));
}

/// The review's finding 8 (a fault of the merge): a folder Hearth
/// deleted was made again on Hearth for a child that only the device
/// keeps (a new file in a share the person may only read). R44: "The
/// folder is not uploaded and not made again on Hearth." Fixed in
/// `reconcile`, stages 5 and 6.
#[test]
fn finding_8_a_deleted_folder_is_not_made_again_for_what_stays_local() {
    let sc = scenario(
        "device \"A\" ext4 +0\n\
         mount \"m\" trash=yes versions=yes perms=1 at-start=yes",
        "web mkdir \"m/d\"\n\
         web create \"m/d/x.txt\" c0\n\
         settle\n\
         fault \"A\" offline\n\
         \"A\" create \"m/d/new.txt\" c9\n\
         web delete \"m/d\"\n\
         fault \"A\" online\n\
         settle",
    );
    let t = run(&sc, Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{found:#?}");
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("m/d").is_none());
    assert_eq!(
        end.devices["A"].tree.hash_at("m/d/new.txt"),
        Some(&"c9".to_string())
    );
}

/// The review's finding 9 (a fault of the merge): R4 was followed for two
/// files only; two new local folders of one NFC name were made one, the
/// person's files moved from one into the other. Fixed in
/// `resolve_server_clashes`: R4 for any two local items, first.
#[test]
fn finding_9_two_local_folders_of_one_name_are_not_merged() {
    let sc = scenario(
        "device \"A\" ext4 +0",
        "fault \"A\" offline\n\
         \"A\" mkdir \"Cafe\\u{301}\"\n\
         \"A\" create \"Cafe\\u{301}/a.txt\" c5\n\
         \"A\" mkdir \"Caf\\u{e9}\"\n\
         \"A\" create \"Caf\\u{e9}/b.txt\" c6\n\
         fault \"A\" online\n\
         settle",
    );
    let t = run(&sc, Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{found:#?}");
    let disk = &t.steps.last().expect("steps").after.devices["A"].tree;
    assert_eq!(disk.hash_at("Cafe\u{301}/a.txt"), Some(&"c5".to_string()));
    assert_eq!(disk.hash_at("Caf\u{e9}/b.txt"), Some(&"c6".to_string()));
}

/// The review's finding 19 (a reading of the merge, now
/// contract-questions M21): a synced file moved on the device into a
/// folder whose name Hearth refuses was deleted on Hearth. Now Hearth's
/// entry is kept as it is, as for a rename to a refused name.
#[test]
fn finding_19_a_move_into_a_refused_folder_deletes_nothing_on_hearth() {
    let sc = scenario(
        "device \"A\" ext4 +0",
        "web mkdir \"d\"\n\
         web create \"d/x.txt\" c0\n\
         settle\n\
         fault \"A\" offline\n\
         \"A\" mkdir \".htaccess\"\n\
         \"A\" rename \"d/x.txt\" \".htaccess/x.txt\"\n\
         fault \"A\" online\n\
         settle",
    );
    let t = run(&sc, Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{found:#?}");
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(end.server.tree.hash_at("d/x.txt"), Some(&"c0".to_string()));
}

// Found by the long runs of this work (branch model-fix), each fixed at
// the root.

/// Seed 192 (the stand-in panicked). A stand-in fault: a departed
/// share's folder was shut out of sync by the ids it had when the share
/// left, so a folder the person made in it afterwards had no parent in
/// the merge's picture. Fixed: what is shut out is known by place (R6:
/// the folder "and everything in it").
#[test]
fn seed_192_what_is_made_in_a_departed_share_is_shut_out_too() {
    passes(
        "device \"Lap\" ext4 +46800\n\
         mount \"Team\" trash=yes versions=no perms=1 at-start=no",
        "admin share-arrive \"Team\"\n\
         admin restore\n\
         \"Lap\" mkdir \"Team/n2\"\n\
         settle",
    );
}

/// Seed 60 (I1 reported wrongly). A checker fault, in
/// `outcome::check_versions`, made by this work: a content an edit under
/// a denied path replaced was made live again at the settled point, as if
/// it stayed by right; renamed out of the denied path, the edit went to
/// Hearth, and the content was required where no rule keeps it. Fixed: an
/// allowance for a change that only waits (a denied or refused path, a
/// name Hearth refuses) outlives the settled point and the content stays
/// retired.
#[test]
fn seed_60_a_change_that_waits_stays_the_persons_change() {
    let header = "device \"My:PC|with a name over thirty characters\" hfsplus +19800";
    let ops = "web create \"n1\" c3\n\
               fault \"My:PC|with a name over thirty characters\" deny \"n1\"\n\
               \"My:PC|with a name over thirty characters\" edit \"n1\" c10\n\
               settle\n\
               \"My:PC|with a name over thirty characters\" rename \"n1\" \"n2\"\n\
               settle";
    passes(header, ops);
    // One change away: the edit itself gone is a lost version.
    let wrong = last_settled_changed(&scenario(header, ops), |s| {
        s.server.tree =
            hearth_sync_model::trace::Shared::new(hearth_sync_model::tree::PathTree::new());
        for d in s.devices.values_mut() {
            d.tree =
                hearth_sync_model::trace::Shared::new(hearth_sync_model::tree::PathTree::new());
        }
    });
    assert!(reported(
        &wrong,
        hearth_sync_model::check::Guarantee::I1,
        "which no person replaced or deleted"
    ));
}

/// Seed 56 (I9 reported wrongly). A checker fault, in
/// `outcome::check_versions`, made by this work: after a restore every
/// device resyncs alone and keeps what differs as a conflict copy of its
/// own (R22's price), so one content three devices hold is on Hearth
/// three times; the allowance counted it once. Fixed: once per disk.
#[test]
fn seed_56_after_a_restore_each_device_keeps_its_own_copy() {
    passes(
        "device \"Lap\" ntfs +0\n\
         device \"Desk\" fat +46800\n\
         device \"Phone-1\" fat +46800",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c1\n\
         settle\n\
         \"Phone-1\" edit \"d2/n2\" c6\n\
         admin restore\n\
         settle",
    );
}

/// Seed 239 (a device paused at a settled point, and what followed). A
/// generator fault: an ordinary delete of a folder that a mass pattern
/// had filled with sixty files paused the device (R1), and nobody
/// confirmed. Fixed in `generate`: whatever pattern takes away more than
/// fifty files at once, every device confirms before the settle. The
/// generated scenario of the seed is played as it now is.
#[test]
fn seed_239_the_generator_confirms_any_mass_change() {
    let sc = hearth_sync_model::generate::generate(
        239,
        &hearth_sync_model::generate::GenConfig::small(),
    );
    let found = violations(&sc);
    assert!(found.is_empty(), "{found:#?}");
}

/// Seed 769 (the stand-in panicked). A stand-in fault: the fresh ids the
/// merge gave a folder and a file renamed on Hearth to an ignored name
/// (R21 part 2) were not counted as used when both left the outcome; the
/// next round gave them out again, to other nodes. Fixed: every id the
/// merge gives out is used. (Then I9: the device's synced tree must be
/// renumbered with its disk, or the next round took its folder for a new
/// one and uploaded it beside Hearth's; the trace names those rows by
/// Hearth's entry all the same.)
#[test]
fn seed_769_an_id_the_merge_gave_out_is_never_given_again() {
    passes(
        "device \"Lap\" ntfs +3600",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c6\n\
         \"Lap\" rename \"d2\" \"n3\"\n\
         fault \"Lap\" stall 1\n\
         web rename \"n3\" \"cache.tmp\"\n\
         settle",
    );
}

/// Seed 443 (I1 reported wrongly). A checker fault, in `check_i1`: R52's
/// accepted risk was read as the download of the very content a backend
/// act wrote; the web edited the file again before the device read the
/// feed, the device took the later content, and the content the backend
/// act replaced (never a version) was reported lost. Read now as that
/// content or a later one of the entry (contract-questions M22).
#[test]
fn seed_443_a_backend_edit_then_a_web_edit_is_the_accepted_risk() {
    passes(
        "device \"Lap\" apfs +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c4\n\
         \"Lap\" rename \"d1/n2\" \"n2\"\n\
         fault \"Lap\" offline\n\
         admin backend-edit \"n2\" c9\n\
         web edit \"n2\" c12\n\
         settle",
    );
}

/// Seed 377 (I10 reported wrongly). A checker fault, in
/// `listing::is_true`: a new file in a read-only share listed
/// `read_only_create` was untrue when it took the name of a synced item
/// the person had moved away, whose move R18 could not undo (Hearth's
/// item at that name points at the device's other path). Fixed: an item
/// of Hearth's the device holds at another path is not the device's
/// item at this one.
#[test]
fn seed_377_a_new_file_at_the_name_of_an_item_moved_away() {
    passes(
        "device \"Desk\" ext4 +0\n\
         mount \"Team\" trash=no versions=yes perms=1 at-start=yes",
        "web create \"Team/n2\" c1\n\
         \"Desk\" create \"Team/n3\" c8\n\
         fault \"Desk\" offline\n\
         \"Desk\" rename \"Team/n2\" \"Team/n4\"\n\
         \"Desk\" rename \"Team/n3\" \"Team/n2\"\n\
         settle",
    );
}

/// Seed 988 (I1 reported). A stand-in fault: an edit of a file Hearth
/// had deleted (here a change of kind behind Hearth's back, R37) was
/// uploaded again under the deleted entry's id, against R22 part 1 ("No
/// id is given out twice"); the other device took it for the old entry
/// renamed and edited, and unlinked its own copy of a content Hearth had
/// never kept (R52 asks for the computer's trash). The checker was
/// right. Fixed: an entry made again is a new entry.
#[test]
fn seed_988_an_entry_made_again_has_a_new_id() {
    passes(
        "device \"My:PC|with a name over thirty characters\" ntfs +3600\n\
         device \"Desk\" ntfs -18000",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c1\n\
         fault \"My:PC|with a name over thirty characters\" offline\n\
         fault \"Desk\" offline\n\
         \"Desk\" edit \"d2/n2\" c7\n\
         admin backend-retype \"d2/n2\" c11\n\
         settle",
    );
}

/// Seed 924 (I7 reported). A stand-in fault, made by this work: an entry
/// made again took its new id on the device's own tree in a round that a
/// full disk then stopped; the next round took the folder for a new one,
/// and R8 kept a file the web had deleted with its folder. Fixed: the
/// new id is given when the round goes ahead.
#[test]
fn seed_924_a_new_id_only_in_a_round_that_goes_ahead() {
    passes(
        "device \"Lap\" ntfs +46800",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c1\n\
         web create \"d2/n3\" c2\n\
         fault \"Lap\" offline\n\
         \"Lap\" retype \"d2/n3\" c4\n\
         fault \"Lap\" disk-full 1\n\
         web delete \"d2\"\n\
         fault \"Lap\" online\n\
         settle",
    );
}

/// Seeds 387 and 869 (I1 reported wrongly). A checker fault, in
/// `outcome::check_versions`, made by this work: a restore counted the
/// disk of a root that had been replaced as coming back (as finding 17
/// asks for a root that is away); but a replaced root's files went with
/// it, by an act outside the engine. Fixed: only a missing root's disk
/// comes back.
#[test]
fn seed_387_869_a_replaced_roots_files_do_not_come_back_with_a_restore() {
    passes(
        "device \"Phone-1\" ext4 -18000",
        "\"Phone-1\" create \"n1\" c17\n\
         fault \"Phone-1\" root-replaced\n\
         admin restore\n\
         confirm \"Phone-1\"\n\
         settle",
    );
    passes(
        "device \"Desk\" ntfs -18000",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c6\n\
         fault \"Desk\" root-replaced\n\
         admin restore\n\
         confirm \"Desk\"\n\
         settle",
    );
}

/// Seed 1367 (I8 reported wrongly). A checker fault, in `check_i8`, made
/// by this work (finding 18's rule): an edited file the person renamed to
/// a name Hearth refuses keeps its old synced row (the merge keeps a
/// listed item's synced state), and Hearth then deleted the entry; the
/// row was called unexplained. A row of an entry Hearth no longer has,
/// with nothing of the device's at its path, can remove nothing; the rule
/// is for rows of entries Hearth still has (seed 8712).
#[test]
fn seed_1367_a_row_of_an_entry_hearth_no_longer_has() {
    passes(
        "device \"Lap\" ext4 +19800\n\
         device \"Desk\" ntfs +3600",
        &format!(
            "web mkdir \"d1\"\n\
             web mkdir \"d6\"\n\
             web create \"d6/n3\" c33\n\
             fault \"Desk\" offline\n\
             \"Desk\" edit \"d6/n3\" c136\n\
             \"Desk\" rename \"d6/n3\" \"d6/{}\"\n\
             \"Lap\" rename \"d6/n3\" \"d1/n5\"\n\
             web retype \"d1\" c139\n\
             settle",
            "a".repeat(251)
        ),
    );
}

/// Seed 1685 (I10 reported). A stand-in fault, made by this work: the
/// files of a departed share were put back into the round's outcome only
/// after the no-trash keep-back had looked at it, which took them for
/// removals and listed them `no_trash`. Fixed: the keep-back comes after.
#[test]
fn seed_1685_a_departed_share_is_no_removal() {
    passes(
        "device \"Lap\" ntfs +3600\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
        "\"Lap\" create \"Team/n2\" c67\n\
         admin share-leave \"Team\"\n\
         fault \"Lap\" no-trash\n\
         settle",
    );
}

/// Seed 131 (the mass-change guard reported). A stand-in fault: after a
/// restore two devices hold the same files, and the one that syncs
/// second adopts Hearth's (3.5: "equal hash -> adopt as one node, no
/// transfer"); the stand-in took its own files off the disk for one step
/// and put Hearth's ids back the next, which a reader would see, and the
/// guard counted as sixty deletes. Fixed: the disk's node takes the
/// adopted id, and nothing on the disk moves.
#[test]
fn seed_131_an_adoption_moves_nothing_on_the_disk() {
    let mut ops = String::from("web mkdir \"d9\"\n");
    for i in 2..62 {
        let _ = writeln!(ops, "web create \"d9/n{i}\" c{i}");
    }
    ops.push_str("admin restore\nsettle");
    passes(
        "device \"Lap\" ntfs +3600\ndevice \"Desk\" apfs +19800",
        &ops,
    );
}

/// Seed 781 (the exact outcome reported). A checker fault, made by this
/// work (the lead's ruling Q2, the exact outcome for a device that synced
/// act by act): a file `KK` with a Kelvin sign goes up, then `kk` is made
/// and renamed to `KK`, the same name key on Hearth. Synced one by one,
/// the first item keeps the name; merged at once, the order of names
/// decides. Which of two clashing items came first is timing, so such a
/// window is left to the general statement.
#[test]
fn seed_781_a_name_clash_met_act_by_act_is_not_exact() {
    passes(
        "device \"Lap\" ext4 -18000",
        "web mkdir \"d1\"\n\
         settle\n\
         \"Lap\" create \"d1/K\\u{212a}\" c4\n\
         \"Lap\" create \"d1/kk\" c5\n\
         \"Lap\" rename \"d1/kk\" \"d1/KK\"\n\
         settle",
    );
}

/// Seed 2178 (I7 reported). A checker fault, in `outcome::check_versions`: after a lost database a folder was renamed to an ignored name and the engine fetched Hearth's copy again; the person then deleted the file inside the ignored folder. That file is the device's own: Hearth's copy of the same content is another file, which stays live.
#[test]
fn seed_2178_a_delete_outside_sync_leaves_hearths_copy_live() {
    passes(
        r#"device "My:PC|with a name over thirty characters" ntfs +19800"#,
        r#"web mkdir "d3"
web create "d3/f6.txt" c3
fault "My:PC|with a name over thirty characters" offline
fault "My:PC|with a name over thirty characters" db-deleted
"My:PC|with a name over thirty characters" rename "d3" "~$lock.docx"
settle
"My:PC|with a name over thirty characters" delete "~$LOCK.DOCX/F6.TXT"
settle"#,
    );
}

/// Seed 2544 (the exact outcome reported). A checker fault made by this work (ruling Q2): a device edited twice, online, on a mount whose rights refuse edits; synced act by act the second edit meets the refusal the merged one does not. A window with restricted rights and an online device is not exact.
#[test]
fn seed_2544_restricted_rights_met_act_by_act_are_not_exact() {
    passes(
        r#"device "My:PC|with a name over thirty characters" ext4 -18000
mount "Team" trash=yes versions=yes perms=1 at-start=yes"#,
        r#"web create "Team/n2" c1
settle
"My:PC|with a name over thirty characters" edit "Team/n2" c6
"My:PC|with a name over thirty characters" edit "Team/n2" c7
settle"#,
    );
}

/// Seed 2829 (the exact outcome reported, as seed 2544 (a create then an edit on a mount that allows creates only)).
#[test]
fn seed_2829_a_create_then_an_edit_on_a_create_only_mount_is_not_exact() {
    passes(
        r#"device "Lap" ext4 +0
mount "Team" trash=no versions=yes perms=5 at-start=yes"#,
        r#""Lap" create "Team/n2" c12
"Lap" edit "Team/n2" c82
settle"#,
    );
}

/// Seed 2844 (the stand-in panicked). A stand-in fault, in `newcomers_wait_on_hearth`: three names rotated around a denied path; the item sent back to its old name held that name, but what the round moved onto it did not wait in turn. A newcomer sent back now holds its name too.
#[test]
fn seed_2844_a_rotation_around_a_denied_path_waits_in_turn() {
    passes(
        r#"device "My:PC|with a name over thirty characters" ext4 +46800"#,
        r#"web mkdir "d1"
web create "d1/n2" c1
fault "My:PC|with a name over thirty characters" deny "d1/n2"
web mkdir "d4"
web create "d4/n4" c61
"My:PC|with a name over thirty characters" copy "d4/n4" "d1/n5"
"My:PC|with a name over thirty characters" create "d1/n6" c129
"My:PC|with a name over thirty characters" rename "d1/n2" "d1/n7"
"My:PC|with a name over thirty characters" rename "d1/n5" "d1/n2"
"My:PC|with a name over thirty characters" rename "d1/n6" "d1/n5"
"My:PC|with a name over thirty characters" rename "d1/n7" "d1/n6"
settle"#,
    );
}

/// Seed 3183 (the stand-in panicked, then reported I7). Two stand-in faults: adopting the id of Hearth's new folder of the same name ahead of the round cut the folder's files off their synced rows (they went up again as new), and a synced row outlived its folder's row. Adoption is for equal files only; orphaned rows are dropped.
#[test]
fn seed_3183_a_folder_made_a_file_twice_while_another_device_keeps_a_refused_name_in_it() {
    passes(
        r#"device "Lap" ntfs +19800
device "Desk" ext4 +0"#,
        r#"web mkdir "d6"
web create "d6/n2" c10
web create "d6/n3" c11
web create "d6/n4" c12
web create "d6/n5" c13
web create "d6/n6" c14
web create "d6/n7" c15
web create "d6/n8" c16
web create "d6/n9" c17
web create "d6/n10" c19
web create "d6/n11" c20
web create "d6/n12" c21
web create "d6/n13" c22
web create "d6/n14" c23
web create "d6/n15" c24
web create "d6/n16" c25
web create "d6/n17" c26
web create "d6/n18" c27
web create "d6/n19" c28
web create "d6/n20" c29
web create "d6/n21" c30
web create "d6/n22" c31
web create "d6/n23" c32
web create "d6/n24" c33
web create "d6/n25" c34
web create "d6/n26" c35
web create "d6/n27" c36
web create "d6/n28" c37
web create "d6/n29" c38
web create "d6/n30" c39
web create "d6/n31" c40
web create "d6/n32" c41
web create "d6/n33" c42
web create "d6/n34" c43
web create "d6/n35" c44
web create "d6/n36" c45
web create "d6/n37" c46
web create "d6/n38" c47
web create "d6/n39" c48
web create "d6/n40" c49
web create "d6/n41" c50
web create "d6/n42" c51
web create "d6/n43" c52
web create "d6/n44" c53
web create "d6/n45" c54
web create "d6/n46" c55
web create "d6/n47" c56
web create "d6/n48" c57
web create "d6/n49" c58
web create "d6/n50" c59
web create "d6/n51" c60
"Lap" create "d6/n52" c130
"Desk" rename "d6/n45" "d6/.htaccess"
"Lap" retype "d6" c134
"Lap" retype "d6" c135
confirm "Lap"
confirm "Desk"
settle"#,
    );
}

/// Seed 3342 (I1 reported). A checker fault, in `Removal::outside_change`: R52's accepted risk looked for the device's new content at the entry's synced row only; the device had moved the folder in the same round before its row was written. The entry's place on Hearth counts too.
#[test]
fn seed_3342_the_accepted_risk_follows_the_entrys_place() {
    passes(
        r#"device "Desk" ntfs -18000"#,
        r#"web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c3
fault "Desk" offline
admin backend-edit "d2/n3" c8
"Desk" rename "d2" "d1/d2"
settle"#,
    );
}

/// Seed 3486 (I9 reported). A checker fault, in `check_versions`: a lost database's disk was compared with Hearth only at the loss; the web moved the file away before the device resynced, and the disk's file went up again, rightly. The disk at the loss is compared with Hearth at every step to the settled point (`LostDisk`).
#[test]
fn seed_3486_a_lost_databases_disk_is_compared_with_hearth_as_it_moves_on() {
    passes(
        r#"device "My:PC|with a name over thirty characters" hfsplus +0
device "Desk" apfs +19800"#,
        r#"web mkdir "d1"
web create "d1/n2" c5
fault "My:PC|with a name over thirty characters" offline
fault "Desk" offline
fault "My:PC|with a name over thirty characters" db-deleted
web rename "d1/n2" "n3"
"Desk" delete "d1/n2"
fault "Desk" db-deleted
settle"#,
    );
}

/// Seed 3554 (I7 reported). A checker fault, in `Unsent`: a person moved and edited a file of Hearth's that sits at a refused path; the change waits (it cannot be sent), and the content it replaced may stay. Known by where Hearth holds it, not only by the device's path.
#[test]
fn seed_3554_a_change_of_a_file_at_a_refused_path_waits_wherever_it_was_moved() {
    passes(
        r#"device "Lap" apfs +46800"#,
        r#"web mkdir "d1"
web create "n2" c1
"Lap" mkdir "d1/d5"
admin refuse "n2" scan_unavailable
settle
"Lap" rename "n2" "d1/d5/n2"
"Lap" edit "d1/d5/n2" c6
settle"#,
    );
}

/// Seed 3563 (I7 reported, as seed 3554, with a rename and a delete).
#[test]
fn seed_3563_a_delete_of_a_file_at_a_refused_path_waits() {
    passes(
        r#"device "Lap" apfs +46800"#,
        r#"web create "n1" c2
admin refuse "n1" quota
settle
"Lap" rename "n1" "n2"
"Lap" delete "n2"
settle"#,
    );
}

/// Seed 3744 (I1 reported). A checker fault, in `replaced_file`: offline, `n1` was renamed to `n3` and the copy `n2` renamed to `n1` and edited, while the web edited `n1`; the device's edit was taken for one of Hearth's `n1`, so two replacements retired the content once. The paths a file had are looked at oldest first.
#[test]
fn seed_3744_a_file_moved_onto_another_files_name_is_its_own_entry() {
    passes(
        r#"device "Lap" ntfs +19800"#,
        r#""Lap" create "n1" c13
"Lap" copy "n1" "n2"
fault "Lap" offline
"Lap" rename "n1" "n3"
"Lap" rename "n2" "n1"
"Lap" edit "n1" c76
web edit "n1" c77
settle"#,
    );
}

/// Seed 4906 (I1 reported). A stand-in fault, in `hearth_keeps_nothing`: whether Hearth kept the old content was read from the present mount's flags; the web replaced it on a mount without versions and moved it to one with them. Read from the record (R52), as the checker does.
#[test]
fn seed_4906_what_hearth_kept_is_read_from_the_record() {
    passes(
        r#"device "Lap" fat +46800
mount "Team" trash=no versions=no perms=1 at-start=yes"#,
        r#"web mkdir "d2"
web create "Team/n3" c3
"Lap" rename "d2" "D2"
fault "Lap" no-trash
web edit "Team/n3" c15
web rename "Team/n3" "D2/n5"
settle"#,
    );
}

/// Seed 5373 (I1 reported, as seed 4906 (a listed item of a mount without versions moved to home by the web)).
#[test]
fn seed_5373_a_listed_item_moved_to_a_mount_with_versions() {
    passes(
        r#"device "Lap" ext4 -18000
mount "Team" trash=no versions=no perms=31 at-start=yes"#,
        r#"web mkdir "d2"
web create "Team/n3" c1
"Lap" rename "Team/n3" "Team/tab\u{9}name"
web edit "Team/n3" c4
web rename "Team/n3" "d2/n5"
settle"#,
    );
}

/// Seed 5492 (I3 reported). A stand-in fault: an edit under a name Hearth moved out of sync went up as a new entry, and the synced row, written at the disk step before the commit, still named the old entry through its alias. The alias ends where the row is written.
#[test]
fn seed_5492_a_row_names_the_new_entry_from_the_step_that_writes_it() {
    passes(
        r#"device "Desk" ntfs +0"#,
        r#"web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c1
web create "d1/n4" c3
fault "Desk" offline
web rename "d1/n4" "d1/n5"
"Desk" edit "d2/n3" c8
web rename "d2/n3" "Thumbs.db"
settle"#,
    );
}

/// Seed 4829 (I3 reported, as seed 5492 (a rename on a create-only mount while the web moved the file to `).DS_Store`).
#[test]
fn seed_4829_an_edit_renamed_while_hearth_took_the_file_out_of_sync() {
    passes(
        r#"device "Lap" ntfs -18000
mount "Team" trash=yes versions=no perms=5 at-start=yes"#,
        r#"web create "Team/n2" c2
web mkdir "d6"
web create "d6/n4" c5
web create "d6/n5" c15
web create "d6/n6" c16
web create "d6/n7" c17
web create "d6/n8" c18
web create "d6/n9" c19
web create "d6/n10" c20
web create "d6/n11" c21
web create "d6/n12" c22
web create "d6/n13" c23
web create "d6/n14" c24
web create "d6/n15" c25
web create "d6/n16" c26
web create "d6/n17" c27
web create "d6/n18" c28
web create "d6/n19" c29
web create "d6/n20" c30
web create "d6/n21" c31
web create "d6/n22" c32
web create "d6/n23" c33
web create "d6/n24" c34
web create "d6/n25" c35
web create "d6/n26" c36
web create "d6/n27" c37
web create "d6/n28" c38
web create "d6/n29" c39
web create "d6/n30" c40
web create "d6/n31" c41
web create "d6/n32" c42
web create "d6/n33" c43
web create "d6/n34" c44
web create "d6/n35" c45
web create "d6/n36" c46
web create "d6/n37" c47
web create "d6/n38" c48
web create "d6/n39" c49
web create "d6/n40" c50
web create "d6/n41" c51
web create "d6/n42" c52
web create "d6/n43" c53
web create "d6/n44" c54
web create "d6/n45" c55
web create "d6/n46" c56
web create "d6/n47" c57
web create "d6/n48" c58
web create "d6/n49" c59
web create "d6/n50" c60
web create "d6/n51" c61
web create "d6/n52" c62
web create "d6/n53" c63
web create "d6/n54" c64
"Lap" delete "d6"
"Lap" edit "Team/n2" c65
"Lap" rename "Team/n2" "Team/n55"
web rename "Team/n2" "Team/.DS_Store"
confirm "Lap"
settle"#,
    );
}

/// Seed 6017 (I1 reported). A checker fault made by this work (`LostDisk`, seed 3486): a lost database's disk was compared with Hearth after the device had resynced, so the web's later delete of the matched file read as a file kept for the resync. The comparison ends at the device's next engine step.
#[test]
fn seed_6017_a_resynced_device_has_history_again() {
    passes(
        r#"device "Lap" apfs +19800
device "Desk" hfsplus +46800"#,
        r#""Desk" create "n1" c5
fault "Lap" db-deleted
web delete "n1"
settle"#,
    );
}

/// Seed 6809 (I10 reported). A merge fault, in `reconcile` stage 3: two names swapped on a read-only mount, one of them then edited; the move was listed `read_only_move` (its old name taken), yet its edit was restored and copied. A listed item stays exactly as the person left it.
#[test]
fn seed_6809_a_listed_move_on_a_read_only_mount_keeps_its_edit() {
    passes(
        r#"device "Desk" ext4 +46800
mount "Team" trash=yes versions=yes perms=1 at-start=yes"#,
        r#"web create "Team/n2" c3
web create "Team/n3" c4
fault "Desk" offline
"Desk" rename "Team/n2" "Team/n4"
"Desk" rename "Team/n3" "Team/n2"
"Desk" rename "Team/n4" "Team/n3"
"Desk" edit "Team/n2" c7
settle"#,
    );
}

/// Seed 7525 (I7 reported). A checker fault, in `check_versions`: a file a person had moved out of a share on a device, offline, went up from its new place after the share left; its content had been retired with the share. Such a content stays live.
#[test]
fn seed_7525_a_file_moved_out_of_a_leaving_share_stays_live() {
    passes(
        r#"device "My:PC|with a name over thirty characters" fat +0
mount "Team" trash=no versions=no perms=31 at-start=yes"#,
        r#"web mkdir "d1"
web mkdir "d3"
web create "d1/n3" c4
"My:PC|with a name over thirty characters" rename "d1" "Team/d1"
fault "My:PC|with a name over thirty characters" offline
"My:PC|with a name over thirty characters" rename "Team/d1/n3" "d3/n5"
admin share-leave "Team"
settle"#,
    );
}

/// Seed 7746 (I9 reported). A stand-in fault, in `share_left_on`: another device had moved the file out of the share before it left, but this device's synced row was dropped with the share, so its own move of the file went up as a second file. The row of an entry Hearth moved out stays, at the place the feed reports.
#[test]
fn seed_7746_a_row_of_an_entry_moved_out_of_a_leaving_share_stays() {
    passes(
        r#"device "Lap" ext4 +0
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=yes"#,
        r#"web mkdir "d2"
web create "Team/n3" c1
fault "Lap" offline
"Lap" rename "Team/n3" "d2/n4"
"Desk" rename "Team/n3" "d2/n5"
admin share-leave "Team"
settle"#,
    );
}

/// Seed 7352 (I1 reported). A checker fault made by this work (seed 2178's rule): a copy the person made under an ignored name is a live file of its own, and editing it retires it; the rule that an act outside sync leaves Hearth's copy live now holds only where the file outside sync was not itself counted live.
#[test]
fn seed_7352_an_edited_copy_outside_sync_is_retired() {
    passes(
        r#"device "Lap" ntfs +0"#,
        r#"web create "n1" c3
"Lap" rename "n1" "n2"
"Lap" copy "n2" "Thumbs.db"
"Lap" edit "Thumbs.db" c8
web delete "n2"
settle"#,
    );
}

/// Seed 7525 (I10 reported). A stand-in fault, in `keep_without_trash`: a file kept back `no_trash` whose move had gone through kept its synced row at the old place, so the listing read as untrue. The row keeps the old content at the round's place when that is where the item is.
#[test]
fn seed_7525_a_no_trash_item_moved_keeps_its_row_at_its_place() {
    passes(
        r#"device "My:PC|with a name over thirty characters" fat +0
mount "Team" trash=no versions=no perms=31 at-start=yes"#,
        r#"web mkdir "d1"
web mkdir "d3"
web create "d1/n3" c4
"My:PC|with a name over thirty characters" rename "d1" "Team/d1"
fault "My:PC|with a name over thirty characters" offline
web edit "Team/d1/n3" c6
"My:PC|with a name over thirty characters" rename "Team/d1/n3" "d3/n5"
fault "My:PC|with a name over thirty characters" no-trash
settle"#,
    );
}

/// The lead's ruling MQ6 (the simulator's quick seed 74): a device's
/// "edit" that leaves the bytes as they are is no change (an edit is
/// decided by hash), so Hearth's later delete wins and the content is in
/// Hearth's trash, kept for that entry.
#[test]
fn mq6_an_edit_with_the_same_bytes_does_not_beat_a_delete() {
    passes(
        "device \"Desk\" ext4 +0",
        "web create \"n1\" c1\n\
         web retype \"n1\" c2\n\
         web edit \"n1\" c0\n\
         settle\n\
         \"Desk\" edit \"n1\" c0\n\
         web delete \"n1\"\n\
         settle",
    );
}

/// The lead's ruling MQ5 (the simulator's quick seed 126): a person's own
/// file at an engine name stays in the device's tree. It is outside sync
/// (R21), never sent or listed, and I1 holds for it on the device.
#[test]
fn mq5_a_persons_file_at_an_engine_name_stays_on_the_device() {
    passes(
        "device \"Desk\" ext4 +0",
        "\"Desk\" create \"n4.hearthtmp\" c2\n\
         settle\n\
         web create \"n5\" c3\n\
         settle",
    );
}

/// The lead's ruling MQ7 (the simulator's quick seed 60): `root-replaced`
/// puts another folder at the root's place for a while and never touches
/// the original disk; `root-back` brings that disk back with all it held,
/// so a file made there offline is the person's saved content and goes up.
#[test]
fn mq7_the_original_disk_comes_back_after_a_replaced_root() {
    passes(
        "device \"Lap\" ext4 +0",
        "fault \"Lap\" offline\n\
         \"Lap\" create \"n2.txt\" c2\n\
         fault \"Lap\" root-replaced\n\
         fault \"Lap\" root-back\n\
         fault \"Lap\" online\n\
         settle",
    );
}

/// Seed 9149 (I1 reported). A checker fault made by this work (seed 2178's first rule): a file renamed to an ignored name and then edited is the person's file taken out of sync, and the edit retires its old content. Seed 2178 is now answered by counting what a rule let stay as often as it is visible.
#[test]
fn seed_9149_a_file_renamed_out_of_sync_then_edited() {
    passes(
        r#"device "Lap" fat -18000"#,
        r#"web create "n1" c1
fault "Lap" offline
"Lap" rename "n1" ".DS_Store"
"Lap" edit ".DS_Store" c6
settle"#,
    );
}

/// Seed 10114 (the exact outcome reported). A checker fault made by this work (ruling Q2): a folder made online and then renamed to a name Hearth refuses is on Hearth already when the rename is met; merged at once it would stay local. Any listing leaves a window with online acts inexact.
#[test]
fn seed_10114_a_rename_to_a_refused_name_after_the_folder_went_up() {
    passes(
        r#"device "Lap" ext4 +19800"#,
        r#""Lap" mkdir "n1"
"Lap" rename "n1" "tab\u{9}name"
settle"#,
    );
}

/// Seed 13404 (the exact outcome reported, as seed 10114 (an edit then a rename to a name too long for Hearth)).
#[test]
fn seed_13404_an_edit_then_a_rename_hearth_refuses() {
    passes(
        r#"device "Lap" ext4 +3600"#,
        r#"web create "n1" c1
settle
"Lap" edit "n1" c4
"Lap" rename "n1" "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"
settle"#,
    );
}

/// Seed 15003 (I1 reported). A checker fault made by this work (seed 7525's rule): a device's file outside a leaving share counts as moved out by its person only when its synced tree does not record it there; a copy still where Hearth had it before the web moved it into the share is no such file.
#[test]
fn seed_15003_a_file_the_web_moved_into_a_leaving_share() {
    passes(
        r#"device "Desk" ext4 +0
mount "Team" trash=no versions=yes perms=31 at-start=yes"#,
        r#"web create "n1" c2
fault "Desk" offline
web rename "n1" "Team/n3"
admin share-leave "Team"
settle"#,
    );
}

/// Seed 15003 again (I1 reported), shrunk on 6df8de2. The same checker
/// fault as above, one step further: the device's person renamed the file
/// while the web moved it into the share, and the rename made it look
/// moved out of the share. The device never held it inside the share;
/// Hearth's place wins (row C), the share took it along, and the device
/// puts its copy in the computer's trash. Seed 7525's rule is now judged
/// by the entry: the device's synced row of that entry must be inside the
/// share (outcome.rs, `check_versions`, the share's leaving).
#[test]
fn seed_15003_a_file_the_web_moved_into_a_leaving_share_while_the_device_renamed_it() {
    passes(
        r#"device "Lap" apfs +3600
mount "Team" trash=no versions=yes perms=31 at-start=yes"#,
        r#"web mkdir "d2"
web create "n2" c2
fault "Lap" offline
web rename "n2" "Team/n4"
"Lap" rename "n2" "d2/n5"
admin share-leave "Team"
settle"#,
    );
}

/// Seed 14958 (I10 reported), shrunk on 6df8de2. A checker fault, in
/// `listing`: a new file of the device spelled in NFD, in a read-only
/// share, beside the device's synced NFC file of that name. It is new
/// where the person may not create (3.5 Permissions), and it is the
/// second of two device names one in NFC (R4): both `read_only_create`
/// and `name_clash` are true of it. The truth of `read_only_create` asked
/// for Hearth to hold nothing at its NFC path, and Hearth holds the
/// other spelling's file there. A Hearth item the device holds under
/// another of its names is not this item's.
#[test]
fn seed_14958_a_new_nfd_file_beside_hearths_nfc_one_in_a_read_only_share() {
    passes(
        r#"device "Desk" ext4 +0
mount "Team" trash=yes versions=no perms=31 at-start=no
mount "Club" trash=yes versions=yes perms=1 at-start=yes"#,
        r#"web create "Club/Cafe\u{301}.txt" c11
"Desk" create "Club/Cafe\u{301}.txt" c13
settle"#,
    );
}

/// Seed 15703 (I10 reported), shrunk on 6df8de2. A merge fault, in
/// `reconcile` stage 3: two files of a read-only share swapped on the
/// device, one of them then edited, while the web made the edited one a
/// folder. The edit beats the delete (B) and stays on the device alone
/// (R9, `read_only_edit`); the merge then tried to undo its move (R18),
/// found the old name taken, and listed it `read_only_move`, which is
/// not true of an item Hearth no longer has. An item that stays on the
/// device alone is not moved back. Table test
/// `r9_a_renamed_and_edited_file_hearth_deleted_stays_where_the_person_put_it`.
#[test]
fn seed_15703_a_swapped_and_edited_file_of_a_read_only_share_hearth_retyped() {
    passes(
        r#"device "Lap" fat +46800
mount "Club" trash=yes versions=yes perms=1 at-start=yes"#,
        r#"web create "Club/n2" c3
web create "Club/n3" c5
fault "Lap" offline
"Lap" rename "Club/n2" "Club/n4"
"Lap" rename "Club/n3" "Club/n2"
"Lap" rename "Club/n4" "Club/n3"
"Lap" edit "Club/n3" c16
web retype "Club/n2" c19
settle"#,
    );
}

/// Seed 15506 (3.11 reported), shrunk on 6df8de2. A merge fault, in
/// `reconcile` stage 8: after a restore that took back a case-only
/// rename (`D8` to `d8`), a device on a volume that holds the two as one
/// resynced without history. Its disk's `D8` became one with the `D8`
/// another device had sent up again, but stage 8 did not know that node
/// as the disk's, gave the name to Hearth's `d8`, and the device took 51
/// files away to download the same files again: a mass delete nobody
/// was asked about. The disk's item holds its name (`on_disk_as`). Table
/// test `r7_a_disk_item_made_one_with_hearths_keeps_its_name_against_another_spelling`.
#[test]
fn seed_15506_a_folder_made_one_after_a_restore_keeps_its_name_on_the_disk() {
    passes(
        r#"device "Lap" apfs +3600
device "Desk" ntfs -18000
device "Phone-1" ext4 -18000"#,
        r#"web mkdir "d8"
web create "d8/n2" c19
web create "d8/n3" c20
web create "d8/n4" c21
web create "d8/n5" c22
web create "d8/n6" c23
web create "d8/n7" c24
web create "d8/n8" c25
web create "d8/n9" c26
web create "d8/n10" c27
web create "d8/n11" c28
web create "d8/n12" c29
web create "d8/n13" c30
web create "d8/n14" c31
web create "d8/n15" c32
web create "d8/n16" c33
web create "d8/n17" c34
web create "d8/n18" c35
web create "d8/n19" c36
web create "d8/n20" c37
web create "d8/n21" c38
web create "d8/n22" c39
web create "d8/n23" c40
web create "d8/n24" c41
web create "d8/n25" c42
web create "d8/n26" c43
web create "d8/n27" c44
web create "d8/n28" c45
web create "d8/n29" c46
web create "d8/n30" c47
web create "d8/n31" c48
web create "d8/n32" c49
web create "d8/n33" c50
web create "d8/n34" c51
web create "d8/n35" c52
web create "d8/n36" c53
web create "d8/n37" c54
web create "d8/n38" c55
web create "d8/n39" c56
web create "d8/n40" c57
web create "d8/n41" c58
web create "d8/n42" c59
web create "d8/n43" c60
web create "d8/n44" c61
web create "d8/n45" c62
web create "d8/n46" c63
web create "d8/n47" c64
web create "d8/n48" c65
web create "d8/n49" c66
web create "d8/n50" c67
web create "d8/n51" c68
web create "d8/n52" c69
settle
"Phone-1" rename "d8" "D8"
admin restore
settle"#,
    );
}

/// Seed 12827 (I8 reported, then I7). A stand-in fault and a checker fault: a file the person moves out of a departed share's folder is theirs again (R6, "until ... the person acts in it"); the stand-in kept it shut out, and the checker had retired its content with the share.
#[test]
fn seed_12827_a_file_moved_out_of_a_departed_share_goes_up() {
    passes(
        r#"device "Desk" apfs +19800
mount "Team" trash=yes versions=yes perms=31 at-start=yes"#,
        r#"web mkdir "d1"
web create "Team/n3" c4
admin share-leave "Team"
"Desk" rename "Team/n3" "d1/n4"
settle"#,
    );
}

/// Seed 5760 (I1 reported). A checker fault made by this work (seed 2178's answer): what a rule let stay was counted as often as it was visible, listed items included, and a listed item stands for Hearth's own file. Only files outside sync are counted beside Hearth's.
#[test]
fn seed_5760_a_listed_item_is_no_second_file() {
    passes(
        r#"device "Lap" hfsplus -18000
device "Desk" ext4 -18000
device "Phone-1" ext4 +3600"#,
        r#"web mkdir "d2"
web create "d2/n2" c1
fault "Phone-1" root-replaced
"Lap" rename "d2/n2" "d2/tab\u{9}name"
confirm "Phone-1"
settle
"Desk" delete "d2/n2"
settle"#,
    );
}

/// Seed 6580 (I1 reported, as seed 5760 (a rename kept back under a refused path, then the folder renamed and the file deleted)).
#[test]
fn seed_6580_a_rename_kept_back_then_deleted() {
    passes(
        r#"device "Lap" fat -18000"#,
        r#"web mkdir "d3"
"Lap" create "d3/n2" c6
admin refuse "d3/n2" virus
"Lap" rename "d3/n2" "d3/n3"
settle
"Lap" rename "d3" "D3"
"Lap" delete "D3/n3"
settle"#,
    );
}

/// Seed 7114 (I1 reported, as seed 5760 (a rename to a name Hearth refuses while another root was replaced)).
#[test]
fn seed_7114_a_refused_rename_beside_a_replaced_root() {
    passes(
        r#"device "Lap" ext4 -18000
device "Desk" apfs +3600"#,
        r#"web mkdir "d1"
web create "d1/n2" c1
fault "Desk" root-replaced
"Lap" rename "d1/n2" ".htaccess"
confirm "Desk"
settle
"Desk" edit "d1/n2" c14
"Lap" mkdir "d12"
"Lap" mkdir "d12/n5"
"Lap" mkdir "d12/n5/n6"
"Lap" mkdir "d12/n5/n6/n7"
"Lap" mkdir "d12/n5/n6/n7/n8"
"Lap" mkdir "d12/n5/n6/n7/n8/n9"
"Lap" rename "d12" "d13"
"Desk" rename "d1/n2" "d13/n5/n6/n7/n8/n9/n2"
settle"#,
    );
}

/// Seed 7180 (I1 reported). A checker fault made by this work (MQ7): root-back gave the original disk's contents back as live although the web had replaced one meanwhile. Only what the replacement took out of the live counts comes back.
#[test]
fn seed_7180_a_root_back_gives_back_only_what_the_replacement_took() {
    passes(
        r#"device "Lap" ntfs +46800"#,
        r#"web create "n1" c2
fault "Lap" root-replaced
web edit "n1" c7
fault "Lap" root-back
settle"#,
    );
}

// What the run of seeds 0 to 15999 on 5d67eed found last, each fixed at
// the root (kept ignored while open; `cargo test -- --ignored` runs any
// still so).

/// Seed 7525, second shape (I10 reported wrongly). A checker fault, in
/// `listing::no_trash_on_device` and the Hearth side's `no_trash` rule:
/// both sides moved a file, the web also edited it, on a computer without a
/// trash; the device's item, kept back `no_trash`, stands at the place its
/// person moved it to while its synced row is where the move left it
/// unsent, and the rule looked for the row by the item's present path.
/// Fixed: `History::earlier_places` walks the person's renames back, and
/// the rule looks at the row of each place the item had.
#[test]
fn seed_7525_a_no_trash_item_moved_by_its_person_is_found_by_its_row() {
    passes(
        r#"device "My:PC|with a name over thirty characters" fat +0
mount "Team" trash=no versions=no perms=31 at-start=yes"#,
        r#"web mkdir "d1"
web mkdir "d2"
web mkdir "d3"
web create "d1/n4" c4
"My:PC|with a name over thirty characters" rename "d1" "Team/d1"
fault "My:PC|with a name over thirty characters" offline
web edit "Team/d1/n4" c6
web rename "Team/d1/n4" "d2/n6"
"My:PC|with a name over thirty characters" rename "Team/d1/n4" "d3/n7"
fault "My:PC|with a name over thirty characters" no-trash
settle"#,
    );
}

/// Seed 10544 (I10 reported). A fault of the merge: a folder kept
/// `holds_listed` for an item with a name Hearth refuses met a new folder
/// of Hearth's of the same name, and stayed beside it, listed. R44: "A
/// folder so kept holds its name as R43 says": the two are one folder.
/// Fixed in reconcile.rs, `join_kept_folders`.
#[test]
fn seed_10544_a_kept_folder_joins_hearths_new_folder_of_its_name() {
    passes(
        r#"device "Desk" fat -18000
device "Phone-1" fat +19800"#,
        r#"web mkdir "d1"
web create "d1/n2" c3
"Desk" copy "d1/n2" "d1/\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"
fault "Phone-1" offline
"Phone-1" create "d1/n4" c6
web delete "d1"
settle"#,
    );
}

/// Seed 11162 (I10 reported): seed 10544's fault, the folder made a file
/// and a folder again on another device.
#[test]
fn seed_11162_a_kept_folder_joins_a_folder_made_again_on_hearth() {
    passes(
        r#"device "Desk" apfs -18000
device "Phone-1" hfsplus +46800"#,
        r#"web mkdir "d2"
"Desk" create "d2/.PART" c7
"Phone-1" retype "d2" c8
"Phone-1" retype "d2" c10
settle"#,
    );
}

/// Seed 11245 (I10 reported). A stand-in fault, in `keep_without_trash`: an
/// item kept `no_trash` was listed at the path it had before the round,
/// while a folder above it that Hearth moved carried it along; the listing
/// named a path the item had left. Fixed: listed at the place it has when
/// the round is done (as a kept-back item is, seed 43).
#[test]
fn seed_11245_a_no_trash_item_is_listed_where_its_folder_took_it() {
    passes(
        r#"device "Lap" hfsplus +0
device "Desk" ntfs +46800
device "Phone-1" apfs +0"#,
        r#"web mkdir "d2"
web create "d2/n2" c1
web mkdir "d9"
web mkdir "d9/n4"
web mkdir "d9/n4/n5"
web mkdir "d9/n4/n5/n6"
web mkdir "d9/n4/n5/n6/n7"
web mkdir "d9/n4/n5/n6/n7/n8"
web mkdir "d9/n4/n5/n6/n7/n8/n9"
web mkdir "d9/n4/n5/n6/n7/n8/n9/n10"
web mkdir "d9/n4/n5/n6/n7/n8/n9/n10/n11"
web mkdir "d9/n4/n5/n6/n7/n8/n9/n10/n11/n12"
web mkdir "d9/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
"Lap" rename "d9" "d10"
fault "Lap" no-trash
admin backend-delete "d2/n2"
"Desk" rename "d2" "d10/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/d2"
settle"#,
    );
}

/// Seed 11410 (I1 and I2 reported). A fault of the merge, in
/// `rename_to_copy` and `settled_base`: the device renamed a synced file to
/// a name Hearth refuses and then made a folder at the file's old name,
/// while another device edited the file. Hearth's entry steps aside for the
/// new folder under a conflict copy's name; the merge renamed the device's
/// item too, which ended its listing, kept its synced row at the old name
/// (now the folder's), and let the next round overwrite its synced content
/// as if unsynced. Fixed: an item kept under a place of its own steps aside
/// on Hearth only, and a listed item's row follows its entry when the round
/// gives the old place to another.
#[test]
fn seed_11410_an_item_kept_under_a_refused_name_steps_aside_on_hearth_only() {
    passes(
        r#"device "Lap" ext4 +19800
device "Desk" ntfs +3600"#,
        r#"web mkdir "d2"
web create "d2/n2" c2
"Desk" rename "d2/n2" "d2/.PART"
"Lap" edit "d2/n2" c14
"Desk" mkdir "d2/n2"
settle"#,
    );
}

/// Seed 12047 (I10 reported): seed 10544's fault, after a delete, a file
/// and a type change on three devices.
#[test]
fn seed_12047_a_kept_folder_joins_hearths_folder_after_a_retype() {
    passes(
        r#"device "Lap" ext4 +46800
device "Desk" apfs +0
device "Phone-1" ntfs +0"#,
        r#"web mkdir "d1"
"Phone-1" mkdir "d1/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
"Lap" delete "d1"
"Lap" create "d1" c23
"Desk" retype "d1" c24
settle"#,
    );
}

/// Seed 12923 (I10 reported): seed 11245's fault, deep in a folder tree.
#[test]
fn seed_12923_a_deep_no_trash_item_is_listed_where_its_folders_took_it() {
    passes(
        r#"device "My:PC|with a name over thirty characters" ext4 +0
device "Desk" apfs +0"#,
        r#"fault "My:PC|with a name over thirty characters" no-trash
"Desk" mkdir "d7"
"Desk" mkdir "d7/n2"
"Desk" mkdir "d7/n2/n3"
"Desk" mkdir "d7/n2/n3/n4"
"Desk" mkdir "d7/n2/n3/n4/n5"
"Desk" mkdir "d7/n2/n3/n4/n5/n6"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
"Desk" mkdir "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15"
"Desk" create "d7/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16" c7
"My:PC|with a name over thirty characters" rename "d7" "d8"
fault "My:PC|with a name over thirty characters" offline
admin backend-retype "d8/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16" c9
"Desk" rename "d8/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15" "d8/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n18"
"My:PC|with a name over thirty characters" create "d8/n19" c12
settle"#,
    );
}

/// Seed 14321 (I10 reported): seed 11245's fault, another device's rename
/// of the folder.
#[test]
fn seed_14321_a_no_trash_item_follows_its_folders_rename() {
    passes(
        r#"device "My:PC|with a name over thirty characters" ntfs +46800
device "Desk" hfsplus -18000
device "Phone-1" hfsplus +3600"#,
        r#"web mkdir "d1"
fault "Phone-1" no-trash
"Desk" create "d1/n2" c13
admin backend-delete "d1/n2"
"My:PC|with a name over thirty characters" rename "d1" "n3"
settle"#,
    );
}

/// Seed 14383 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`, ruled by the lead: the person deleted a file
/// and then its folder while the engine was paused, and the web moved the
/// file out of the folder. The engine never observed the folder without the
/// file, so it cannot tell the two deletes apart and R8 keeps the file at
/// Hearth's new place. R8's allowance is granted by the device's
/// observations in the window, not by the people's acts (unit test
/// `r8_is_judged_by_what_the_engine_observed` has both ways).
#[test]
fn seed_14383_r8_by_what_the_engine_observed() {
    passes(
        r#"device "Lap" apfs +0"#,
        r#"web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c1
"Lap" rename "d2" "n4"
web mkdir "d10"
web create "d10/n6" c12
web create "d10/n7" c13
web create "d10/n8" c14
web create "d10/n9" c15
web create "d10/n10" c16
web create "d10/n11" c17
web create "d10/n12" c18
web create "d10/n13" c27
web create "d10/n14" c28
web create "d10/n15" c29
web create "d10/n16" c30
web create "d10/n17" c31
web create "d10/n18" c32
web create "d10/n19" c33
web create "d10/n20" c34
web create "d10/n21" c35
web create "d10/n22" c36
web create "d10/n23" c37
web create "d10/n24" c38
web create "d10/n25" c39
web create "d10/n26" c40
web create "d10/n27" c41
web create "d10/n28" c42
web create "d10/n29" c43
web create "d10/n30" c44
web create "d10/n31" c45
web create "d10/n32" c46
web create "d10/n33" c47
web create "d10/n34" c48
web create "d10/n35" c49
web create "d10/n36" c50
web create "d10/n37" c51
web create "d10/n38" c52
web create "d10/n39" c53
web create "d10/n40" c54
web create "d10/n41" c55
web create "d10/n42" c56
web create "d10/n43" c57
web create "d10/n44" c58
web create "d10/n45" c59
web create "d10/n46" c60
web create "d10/n47" c61
web create "d10/n48" c62
web create "d10/n49" c63
web create "d10/n50" c64
web create "d10/n51" c65
web create "d10/n52" c66
web create "d10/n53" c67
web create "d10/n54" c68
web create "d10/n55" c69
web create "d10/n56" c70
"Lap" delete "d10"
"Lap" delete "n4/n3"
web rename "n4/n3" "d1/n57"
"Lap" delete "n4"
confirm "Lap"
settle"#,
    );
}

/// Seed 15595 (I1 and I8 reported). A stand-in fault, in `sync_device`: a
/// denied file that Hearth renamed to a name the device cannot hold was
/// listed by the merge's reasons (a name left behind, whose content goes on
/// syncing) over the listing its block gave it (`denied`). Fixed: an item
/// kept back keeps its block's listing.
#[test]
fn seed_15595_a_kept_back_item_keeps_its_blocks_listing() {
    passes(
        r#"device "Lap" fat +46800"#,
        r#"web create "n1" c3
fault "Lap" deny "n1"
"Lap" edit "n1" c11
web rename "n1" "time 10:30"
settle"#,
    );
}

/// Seed 8668 (I8 reported): seed 15595's fault for a path Hearth refuses.
#[test]
fn seed_8668_a_refused_item_keeps_its_blocks_listing() {
    passes(
        r#"device "Desk" ntfs +3600"#,
        r#"web mkdir "d1"
web create "d1/n2" c4
web rename "d1/n2" "d1/time 10:30"
admin refuse "d1/time 10:30" forbidden
admin backend-edit "d1/time 10:30" c6
settle"#,
    );
}

/// Seed 9245 (I8 reported wrongly). A checker fault, in `check_i8`: a
/// folder renamed on the device to a name Hearth refuses, and in it a file
/// Hearth renamed to one the device cannot hold. The file is synced under
/// the name it has here, in its folder as Hearth knows that folder; the
/// checker looked only at Hearth's path and the device's own. Fixed: the
/// folder's pair is followed too.
#[test]
fn seed_9245_an_item_kept_under_its_name_in_a_paired_folder_is_synced_there() {
    passes(
        r#"device "Lap" ntfs +46800"#,
        r#"web mkdir "d6"
web create "d6/n2" c35
"Lap" rename "d6" "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
web rename "d6/n2" "d6/COM1"
settle"#,
    );
}

/// Seed 9779 (the exact outcome reported). A fault of the merge, ruled by
/// the lead: two spellings of one name on the device and Hearth's own file
/// of that name. R4's listing lasts while two spellings compete; the
/// spelling R4 prefers loses the name to Hearth's file and becomes a
/// conflict copy, and then the other is alone and becomes one too. The
/// merge left it listed in one pass and copied it in the next. Fixed in
/// `resolve_server_clashes`: the merge is a fixed point of itself (table
/// test `r4_two_spellings_meet_hearths_own_file_the_same_at_once_and_round_
/// by_round`).
#[test]
fn seed_9779_two_spellings_and_hearths_file_the_same_at_once_and_round_by_round() {
    passes(
        r#"device "Lap" ext4 +3600"#,
        r#"web mkdir "d1"
settle
fault "Lap" offline
"Lap" create "d1/\u{212b}ngstr\u{f6}m" c9
"Lap" create "d1/\u{c5}ngstr\u{f6}m" c10
web create "d1/\u{c5}ngstr\u{f6}m" c11
settle"#,
    );
}

// The review's note 40: companions for the older checker-fault
// regressions. Each of those fixes narrowed what a checker asks for; its
// companion is the stand-in's run with one change at its last settled
// point that makes the run wrong, and the finding the narrowed rule must
// still give.

/// `tree` without the files holding `hash`.
fn without(
    tree: &hearth_sync_model::tree::PathTree,
    hash: &str,
) -> hearth_sync_model::trace::Shared {
    let mut t = tree.clone();
    let gone: Vec<String> = t
        .entries
        .iter()
        .filter(|(_, k)| k.hash().is_some_and(|h| h == hash))
        .map(|(p, _)| p.clone())
        .collect();
    for p in gone {
        t.entries.remove(&p);
        t.ids.remove(&p);
    }
    hearth_sync_model::trace::Shared::new(t)
}

/// The snapshot with content `hash` gone from every place people can see
/// it: Hearth, what Hearth's writes kept, every disk and every place of a
/// device's own, with the listings of what went.
fn lose_everywhere(s: &mut hearth_sync_model::trace::Snapshot, hash: &str) {
    s.server.tree = without(&s.server.tree, hash);
    for kept in s.server.kept.values_mut() {
        kept.remove(hash);
    }
    for d in s.devices.values_mut() {
        let tree = without(&d.tree, hash);
        d.listed.retain(|at, _| match at {
            hearth_sync_model::trace::ListedAt::Device(p) => tree.get(p).is_some(),
            hearth_sync_model::trace::ListedAt::Hearth(p) => s.server.tree.get(p).is_some(),
            hearth_sync_model::trace::ListedAt::Recovered(h) => h != hash,
        });
        d.tree = tree;
        d.temporary.remove(hash);
        d.recovered.remove(hash);
        d.trash.retain(|(_, h)| h != hash);
    }
}

/// The companion of an I1 fix: the run of `header` and `ops` that loses
/// `hash`, a content that must survive, is reported by the settled rule.
fn loss_is_reported(header: &str, ops: &str, hash: &str) {
    loss_is_reported_in(&scenario(header, ops), hash);
}

/// [`loss_is_reported`] for a scenario already read (a text of format 2).
fn loss_is_reported_in(sc: &Scenario, hash: &str) {
    let wrong = last_settled_changed(sc, |s| lose_everywhere(s, hash));
    assert!(
        reported(
            &wrong,
            hearth_sync_model::check::Guarantee::I1,
            &format!("content {hash}, which no person")
        ),
        "the loss of {hash} is not reported"
    );
}

/// Seed 17's companion: the person's last edit, c21, lost.
#[test]
fn seed_17_companion_the_last_edit_lost_is_reported() {
    loss_is_reported(
        "device \"Lap\" apfs +3600",
        "web create \"n1\" c6\n\
         fault \"Lap\" db-deleted\n\
         \"Lap\" edit \"n1\" c20\n\
         \"Lap\" edit \"n1\" c21\n\
         settle",
        "c21",
    );
}

/// Seed 298's companion: Desk's edit, c4, lost.
#[test]
fn seed_298_companion_the_edit_lost_is_reported() {
    loss_is_reported(
        "device \"Lap\" fat +19800\n\
         device \"Desk\" ntfs +3600\n\
         device \"Phone-1\" ntfs +0",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         fault \"Phone-1\" offline\n\
         \"Desk\" edit \"d1/n2\" c4\n\
         fault \"Phone-1\" db-deleted\n\
         fault \"Phone-1\" root-replaced\n\
         confirm \"Phone-1\"\n\
         settle",
        "c4",
    );
}

/// Seed 7797's companion: Desk's edit, c14, lost.
#[test]
fn seed_7797_companion_the_edit_lost_is_reported() {
    loss_is_reported(
        "device \"Lap\" apfs -18000\n\
         device \"Desk\" hfsplus +19800",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c5\n\
         fault \"Lap\" offline\n\
         fault \"Desk\" offline\n\
         web rename \"d1\" \"D1\"\n\
         \"Desk\" edit \"D1/n2\" c14\n\
         fault \"Lap\" db-deleted\n\
         fault \"Lap\" online\n\
         settle",
        "c14",
    );
}

/// Seed 219's companion: the web's edit, c6, lost.
#[test]
fn seed_219_companion_the_web_edit_lost_is_reported() {
    loss_is_reported(
        "device \"Lap\" ext4 +0\n\
         device \"Desk\" ntfs +19800",
        "web mkdir \"d1\"\n\
         web create \"n2\" c1\n\
         fault \"Lap\" offline\n\
         fault \"Desk\" offline\n\
         \"Desk\" copy \"n2\" \"d1/n3\"\n\
         web edit \"n2\" c6\n\
         fault \"Desk\" root-replaced\n\
         confirm \"Desk\"\n\
         settle",
        "c6",
    );
}

/// The companion of a fix that lets a content stay on Hearth by a rule:
/// the allowance is one file's, and a second file of `hash` that no
/// person made, added to Hearth at the last settled point, is reported
/// (I9's bound, or I7 for a content no rule lets stay).
fn extra_copy_is_reported(header: &str, ops: &str, hash: &str) {
    extra_copy_is_reported_in(&scenario(header, ops), hash);
}

/// [`extra_copy_is_reported`] for a scenario already read (a text of
/// format 2).
fn extra_copy_is_reported_in(sc: &Scenario, hash: &str) {
    let wrong = last_settled_changed(sc, |s| {
        let mut t = (*s.server.tree).clone();
        let id = t.ids.values().max().copied().unwrap_or(0) + 1_000;
        t.entries.insert(
            "companion extra".into(),
            hearth_sync_model::tree::Kind::File {
                hash: hash.into(),
                mtime: 0,
            },
        );
        t.ids.insert("companion extra".into(), id);
        s.server.tree = hearth_sync_model::trace::Shared::new(t);
    });
    assert!(
        reported(
            &wrong,
            hearth_sync_model::check::Guarantee::I9,
            &format!("content {hash} on Hearth at most")
        ) || reported(
            &wrong,
            hearth_sync_model::check::Guarantee::I7,
            &format!("content {hash} gone")
        ),
        "a second {hash} on Hearth is not reported; found:\n{}",
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Seed 113's companion: the returning mount's version may stay once.
#[test]
fn seed_113_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes",
        "web create \"Team/n2\" c1\n\
         fault \"Desk\" offline\n\
         \"Desk\" edit \"Team/n2\" c8\n\
         admin share-leave \"Team\"\n\
         admin share-arrive \"Team\"\n\
         settle",
        "c1",
    );
}

/// Seed 239's companion: the refused file's old version may stay once.
#[test]
fn seed_239_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"Lap\" ext4 +0",
        "web mkdir \"d3\"\n\
         web create \"d3/n2\" c5\n\
         fault \"Lap\" offline\n\
         \"Lap\" edit \"d3/n2\" c8\n\
         admin refuse \"d3/n2\" virus\n\
         settle",
        "c5",
    );
}

/// Seed 1952's companion: the version the rights keep may stay once.
#[test]
fn seed_1952_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"Lap\" fat +0\n\
         mount \"Team\" trash=yes versions=yes perms=1 at-start=yes",
        "web mkdir \"d1\"\n\
         web create \"Team/f3.txt\" c1\n\
         fault \"Lap\" offline\n\
         \"Lap\" rename \"Team/f3.txt\" \"d1/f3.txt\"\n\
         \"Lap\" edit \"d1/F3.TXT\" c9\n\
         settle",
        "c1",
    );
}

/// Seed 3437's companion: the file moved out of the deleted folder
/// survives once (R8).
#[test]
fn seed_3437_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"Lap\" apfs -18000\n\
         device \"Desk\" apfs +3600",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         fault \"Desk\" offline\n\
         \"Lap\" rename \"d1/n2\" \"n2\"\n\
         \"Desk\" retype \"d1\" c9\n\
         settle",
        "c2",
    );
}

/// Seed 7298's companion: the version the rights keep may stay once.
#[test]
fn seed_7298_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"Desk\" ntfs +46800\n\
         device \"Phone-1\" hfsplus +46800\n\
         mount \"Team\" trash=yes versions=yes perms=5 at-start=yes",
        "web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         fault \"Desk\" offline\n\
         \"Desk\" edit \"d1/n2\" c8\n\
         \"Phone-1\" rename \"d1\" \"Team/d1\"\n\
         settle",
        "c2",
    );
}

/// Seed 1300's companion: the refused file stays on Hearth once.
#[test]
fn seed_1300_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"My:PC|with a name over thirty characters\" fat +46800",
        "web create \"n1\" c2\n\
         admin refuse \"n1\" quota\n\
         \"My:PC|with a name over thirty characters\" rename \"n1\" \"n2\"\n\
         \"My:PC|with a name over thirty characters\" delete \"n2\"\n\
         settle",
        "c2",
    );
}

/// Seed 8451's companion: the file back after a lost database may stay
/// once.
#[test]
fn seed_8451_companion_a_second_copy_is_reported() {
    extra_copy_is_reported(
        "device \"Lap\" ntfs +46800\n\
         device \"Desk\" apfs -18000",
        "web mkdir \"d2\"\n\
         web create \"d2/n2\" c4\n\
         fault \"Lap\" offline\n\
         \"Desk\" rename \"d2/n2\" \"d2/.~lock.report.odt#\"\n\
         fault \"Lap\" db-deleted\n\
         \"Desk\" edit \"d2/.~lock.report.odt#\" c9\n\
         settle",
        "c4",
    );
}

// What the run of seeds 0 to 15999 on 5817a66 found (the generator then
// had a second share, and confirmed only where a pause answers).

/// Seed 547 (I8 reported wrongly). A checker fault, in
/// `synced_rows_unexplained`: the device's person moved a synced file of
/// the second share to a path Hearth refuses, while the web moved it to
/// an ignored name. For this device the entry was deleted on Hearth (R21
/// part 2) and is outside sync, so its old row can delete nothing; the
/// rule took it for a row of an entry Hearth still has. An entry under a
/// name outside sync is as gone.
#[test]
fn seed_547_a_row_of_an_entry_moved_out_of_sync_is_harmless() {
    passes(
        r#"device "My:PC|with a name over thirty characters" ext4 +19800
mount "Team" trash=yes versions=yes perms=5 at-start=yes
mount "Club" trash=no versions=yes perms=5 at-start=yes"#,
        r#"web create "Club/n2" c2
fault "My:PC|with a name over thirty characters" offline
"My:PC|with a name over thirty characters" rename "Club/n2" "Club/n4"
"My:PC|with a name over thirty characters" rename "Club/n4" "Club/n3"
web mkdir "Team/n6"
admin refuse "Club/n3" forbidden
web rename "Club/n2" "Team/n6/cache.tmp"
settle"#,
    );
}

/// Seed 7728 (3.11 reported wrongly). A checker fault made by this work
/// (the pause not due): a device paused for the web's delete of a folder of
/// sixty files, another device lost its database and sent them up again,
/// and the confirmed burst had little left to do. The pause was due when
/// made; another device's write changed Hearth in between, and such a pause
/// is not judged.
#[test]
fn seed_7728_a_pause_overtaken_by_another_devices_write_is_not_judged() {
    passes(
        r#"device "Lap" ext4 +0
device "Desk" ext4 +46800"#,
        r#"web mkdir "d5"
web create "d5/n2" c4
web create "d5/n3" c14
web create "d5/n4" c15
web create "d5/n5" c16
web create "d5/n6" c17
web create "d5/n7" c18
web create "d5/n8" c19
web create "d5/n9" c20
web create "d5/n10" c21
web create "d5/n11" c22
web create "d5/n12" c23
web create "d5/n13" c24
web create "d5/n14" c25
web create "d5/n15" c26
web create "d5/n16" c27
web create "d5/n17" c28
web create "d5/n18" c29
web create "d5/n19" c30
web create "d5/n20" c31
web create "d5/n21" c32
web create "d5/n22" c33
web create "d5/n23" c34
web create "d5/n24" c35
web create "d5/n25" c36
web create "d5/n26" c37
web create "d5/n27" c38
web create "d5/n28" c39
web create "d5/n29" c40
web create "d5/n30" c41
web create "d5/n31" c42
web create "d5/n32" c43
web create "d5/n33" c44
web create "d5/n34" c45
web create "d5/n35" c46
web create "d5/n36" c47
web create "d5/n37" c48
web create "d5/n38" c49
web create "d5/n39" c50
web create "d5/n40" c51
web create "d5/n41" c52
web create "d5/n42" c53
web create "d5/n43" c54
web create "d5/n44" c55
web create "d5/n45" c56
web create "d5/n46" c57
web create "d5/n47" c58
web create "d5/n48" c59
web create "d5/n49" c60
web create "d5/n50" c61
web create "d5/n51" c62
web create "d5/n52" c63
web delete "d5"
fault "Lap" db-deleted
confirm "Lap"
confirm "Desk"
settle"#,
    );
}

/// Seed 7264 (3.11 reported wrongly): seed 7728's fault, the other device's
/// confirmed retype of the folder reaching Hearth first.
#[test]
fn seed_7264_a_pause_overtaken_by_another_confirmed_burst_is_not_judged() {
    passes(
        r#"device "Lap" ntfs +0
device "Desk" ntfs +46800"#,
        r#"web mkdir "d11"
web create "d11/n2" c10
web create "d11/n3" c11
web create "d11/n4" c17
web create "d11/n5" c18
web create "d11/n6" c19
web create "d11/n7" c20
web create "d11/n8" c21
web create "d11/n9" c22
web create "d11/n10" c23
web create "d11/n11" c24
web create "d11/n12" c25
web create "d11/n13" c26
web create "d11/n14" c27
web create "d11/n15" c28
web create "d11/n16" c29
web create "d11/n17" c30
web create "d11/n18" c31
web create "d11/n19" c32
web create "d11/n20" c33
web create "d11/n21" c34
web create "d11/n22" c35
web create "d11/n23" c36
web create "d11/n24" c37
web create "d11/n25" c38
web create "d11/n26" c39
web create "d11/n27" c40
web create "d11/n28" c41
web create "d11/n29" c42
web create "d11/n30" c43
web create "d11/n31" c44
web create "d11/n32" c45
web create "d11/n33" c46
web create "d11/n34" c47
web create "d11/n35" c48
web create "d11/n36" c49
web create "d11/n37" c50
web create "d11/n38" c51
web create "d11/n39" c52
web create "d11/n40" c53
web create "d11/n41" c54
web create "d11/n42" c55
web create "d11/n43" c56
web create "d11/n44" c57
web create "d11/n45" c58
web create "d11/n46" c59
web create "d11/n47" c60
web create "d11/n48" c61
web create "d11/n49" c62
web create "d11/n50" c63
web create "d11/n51" c64
web create "d11/n52" c65
"Lap" retype "d11" c133
"Desk" delete "d11"
confirm "Lap"
confirm "Desk"
settle"#,
    );
}

/// Seed 11385 (I8 reported). A stand-in fault, in `share_back_on`: two
/// shares left and the second came back; its return ended every
/// `no_longer_shared` listing, the first share's too, whose folder stayed
/// on the device unlisted. Only the returning mount's listing ends.
#[test]
fn seed_11385_a_share_that_returns_ends_only_its_own_listing() {
    passes(
        r#"device "Phone-1" ext4 +3600
mount "Team" trash=yes versions=yes perms=1 at-start=yes
mount "Club" trash=yes versions=yes perms=5 at-start=yes"#,
        r#"admin share-leave "Team"
admin share-leave "Club"
admin share-arrive "Club"
settle"#,
    );
}

// Note 40, the rest: companions for the listing, I2, I3, I6 and
// exact-outcome fixes (seeds 286, 3852, 1439, 1363, 8005, 563, 408, 1137,
// 2621). Each of those fixes narrowed a rule; its companion is a run made
// wrong in the very way the narrowed rule must still catch, and the
// finding it gives. Where one change at the last settled point cannot
// show it (a rule judged at an engine step), the change is made at the
// step the rule reads, and the companion says which.

/// `tree` with `change` made to it.
fn edited(tree: &Shared, change: impl FnOnce(&mut PathTree)) -> Shared {
    let mut t = (**tree).clone();
    change(&mut t);
    Shared::new(t)
}

/// The run of `sc` with `change` made to its `n`-th settled snapshot
/// (from 0).
fn settled_changed(sc: &Scenario, n: usize, change: impl Fn(&mut Snapshot)) -> Trace {
    let mut t = run(sc, Mutant::None);
    let at = t
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s.event, Event::Settled))
        .nth(n)
        .map(|(i, _)| i)
        .expect("that many settled points");
    change(&mut t.steps[at].after);
    t
}

/// The first engine step of `device` after which `path` is gone from its
/// disk while the disk held it before, with what it held there.
fn step_removing(t: &Trace, device: &str, path: &str) -> (usize, String) {
    t.steps
        .iter()
        .enumerate()
        .find_map(|(i, s)| {
            let mine = matches!(&s.event, Event::Engine { device: d, .. } if d == device);
            let held = t.before(i).devices[device].tree.hash_at(path).cloned();
            (mine && s.after.devices[device].tree.get(path).is_none())
                .then_some(())
                .and(held.map(|h| (i, h)))
        })
        .expect("a step that takes the path away")
}

/// Every finding of `t`, one per line, for a failing assertion.
fn all_found(t: &Trace) -> String {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Seed 286's companion: no window after a refusal is exact, but the
/// window before it still is. The refusal now comes after the first
/// settled point, and a file taken off the disk there is reported
/// against the exact outcome.
#[test]
fn seed_286_companion_a_window_before_the_refusal_is_exact() {
    let header = "device \"Desk\" ext4 +19800";
    let ops = "web mkdir \"d2\"\n\
               web create \"n2\" c4\n\
               settle\n\
               admin refuse \"n2\" locked\n\
               fault \"Desk\" offline\n\
               \"Desk\" rename \"n2\" \"d2/n2\"\n\
               settle";
    passes(header, ops);
    let wrong = settled_changed(&scenario(header, ops), 0, |s| {
        let d = s.devices.get_mut("Desk").expect("device");
        d.tree = edited(&d.tree, |t| {
            t.entries.remove("n2");
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "the model's settled outcome"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 3852's companion: I2 looks for a removed file's content in the
/// whole synced tree, so a content recorded nowhere in it is still
/// judged. The step that applies Hearth's delete to the renamed file is
/// read against a synced tree without that content (the change made at
/// the step before it and after): the removal is reported.
///
/// Since M34 (the simulator's seed 71061) I2 also reads the row the file
/// stood for when its person renamed it, with the same content: a
/// device may let go of the synced row of an entry Hearth deleted before
/// it removes the renamed file, which is still that entry's synced file.
/// So the file the step takes away is shown holding a content no row
/// ever held, `c99` (in the snapshot before the step and in what the
/// step began with): never recorded as synced, it is reported.
#[test]
fn seed_3852_companion_a_content_never_recorded_as_synced_is_judged() {
    let header = "device \"Lap\" ntfs +46800\n\
                  device \"Phone-1\" ntfs -18000";
    let ops = "web mkdir \"d2\"\n\
               web create \"n2\" c1\n\
               web copy \"n2\" \"d2/n3\"\n\
               \"Lap\" edit \"d2/n3\" c8\n\
               fault \"Phone-1\" offline\n\
               \"Phone-1\" rename \"d2/n3\" \"d2/n4\"\n\
               web delete \"d2\"\n\
               admin empty-trash\n\
               settle";
    let mut t = run(&scenario(header, ops), Mutant::None);
    let (at, h) = step_removing(&t, "Phone-1", "d2/n4");
    let unrecord = |d: &mut hearth_sync_model::trace::DeviceView| {
        d.synced = edited(&d.synced, |s| {
            s.entries.retain(|_, k| k.hash() != Some(&h));
        });
    };
    for step in &mut t.steps[at - 1..] {
        if let Some(d) = step.after.devices.get_mut("Phone-1") {
            unrecord(d);
        }
        if let Some(d) = step.held.as_mut() {
            unrecord(d);
        }
    }
    let never_synced = |d: &mut hearth_sync_model::trace::DeviceView| {
        d.tree = edited(&d.tree, |t| {
            t.entries.insert(
                "d2/n4".into(),
                Kind::File {
                    hash: "c99".into(),
                    mtime: 0,
                },
            );
        });
    };
    if let Some(d) = t.steps[at - 1].after.devices.get_mut("Phone-1") {
        never_synced(d);
    }
    if let Some(d) = t.steps[at].held.as_mut() {
        never_synced(d);
    }
    assert!(
        reported(&t, Guarantee::I2, "unsynced content c99"),
        "{}",
        all_found(&t)
    );
}

/// Seed 1439's companion: an entry that leaves a listed folder for the
/// place its synced row records was moved back, not touched; one that
/// leaves it for any other place was touched. The folder moved back out
/// of `Team/n2` is shown going to `n3b` instead (from that step on): the
/// listed item's change is reported.
#[test]
fn seed_1439_companion_a_move_out_to_another_place_is_touching() {
    let header = "device \"Desk\" ntfs -18000\n\
                  mount \"Team\" trash=yes versions=yes perms=1 at-start=yes";
    let ops = "web create \"Team/n2\" c1\n\
               \"Desk\" retype \"Team/n2\" c7\n\
               web mkdir \"n3\"\n\
               \"Desk\" rename \"n3\" \"Team/n2/n3\"\n\
               settle";
    let mut t = run(&scenario(header, ops), Mutant::None);
    let at = t
        .steps
        .iter()
        .enumerate()
        .position(|(i, s)| {
            matches!(&s.event, Event::Engine { device, .. } if device == "Desk")
                && t.before(i).devices["Desk"].tree.get("Team/n2/n3").is_some()
                && s.after.devices["Desk"].tree.get("n3").is_some()
        })
        .expect("the step that moves n3 back");
    for step in &mut t.steps[at..] {
        let d = step.after.devices.get_mut("Desk").expect("device");
        d.tree = edited(&d.tree, |tree| {
            if let Some(k) = tree.entries.remove("n3") {
                tree.entries.insert("n3b".into(), k);
            }
        });
    }
    assert!(
        reported(&t, Guarantee::I10, "left untouched"),
        "{}",
        all_found(&t)
    );
}

/// Seed 1363's companion: a copy made since the last sync is not its
/// original, and the original's own edit must survive. The edit `c9`
/// lost everywhere is reported.
#[test]
fn seed_1363_companion_the_originals_edit_lost_is_reported() {
    loss_is_reported(
        "device \"Lap\" ntfs +3600",
        "web mkdir \"d1\"\n\
         web create \"n2\" c5\n\
         fault \"Lap\" offline\n\
         \"Lap\" copy \"n2\" \"d1/n3\"\n\
         \"Lap\" edit \"n2\" c9\n\
         \"Lap\" retype \"d1\" c10\n\
         settle",
        "c9",
    );
}

/// Seed 8005's companion: a content Hearth has held again since the
/// restore is past I6's resync rule, and one it has not is not. A file
/// the device took down after the last settled point, which the restore
/// (to that point) takes away from Hearth, read by the mutant
/// `EpochAsRetention` as deleted, is reported.
#[test]
fn seed_8005_companion_a_file_the_restore_took_away_is_kept() {
    let header = "device \"Lap\" ext4 -18000\n\
                  mount \"Team\" trash=no versions=yes perms=31 at-start=yes";
    let ops = "web create \"Team/n2\" c5\n\
               settle\n\
               web create \"Team/n9\" c6\n\
               admin restore\n\
               \"Lap\" rename \"Team/n2\" \"Team/n3\"\n\
               web delete \"Team/n3\"\n\
               settle";
    passes(header, ops);
    let wrong = run(&scenario(header, ops), Mutant::EpochAsRetention);
    assert!(
        reported(&wrong, Guarantee::I6, "without its history"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 563's companion: a folder's delete is judged by its contents in
/// the whole synced tree, so a child whose content this device never
/// had is still judged. Hearth's renamed child is shown with a content
/// of its own (`c77`) just before the device's delete takes it away: the
/// request is reported.
#[test]
fn seed_563_companion_a_child_the_device_never_had_is_judged() {
    let header = "device \"Lap\" hfsplus +0\n\
                  device \"Phone-1\" ext4 +46800";
    let ops = "web mkdir \"d1\"\n\
               web create \"d1/n2\" c1\n\
               fault \"Phone-1\" offline\n\
               \"Lap\" rename \"d1/n2\" \"d1/n3\"\n\
               \"Phone-1\" delete \"d1\"\n\
               settle";
    let mut t = run(&scenario(header, ops), Mutant::None);
    // The first write of Phone-1 that takes `d1/n3` away on Hearth.
    let at = t
        .steps
        .iter()
        .enumerate()
        .position(|(i, s)| {
            matches!(&s.event, Event::Engine { device, .. } if device == "Phone-1")
                && t.before(i).server.tree.get("d1/n3").is_some()
                && s.after.server.tree.get("d1/n3").is_none()
        })
        .expect("the delete of d1/n3 on Hearth");
    let before = &mut t.steps[at - 1].after;
    before.server.tree = edited(&before.server.tree, |tree| {
        tree.entries.insert(
            "d1/n3".into(),
            hearth_sync_model::tree::Kind::File {
                hash: "c77".into(),
                mtime: 0,
            },
        );
    });
    assert!(
        reported(&t, Guarantee::I3, "content c77, which this request removes"),
        "{}",
        all_found(&t)
    );
}

/// Seed 408's companion: a folder kept for Hearth's sake is on both
/// sides and syncs like any folder, but 3.14's folder, kept on the
/// device alone for an ignored file in it (the web deleted it), is left
/// untouched. Such a folder renamed by the engine (a step added after
/// the run) is reported.
#[test]
fn seed_408_companion_a_folder_kept_on_the_device_alone_is_untouched() {
    let header = "device \"Lap\" ntfs -18000";
    let ops = "web mkdir \"d1\"\n\
               \"Lap\" create \"d1/Thumbs.db\" c3\n\
               settle\n\
               web delete \"d1\"\n\
               settle";
    let t = run(&scenario(header, ops), Mutant::None);
    let s = &t.steps.last().expect("a step").after;
    assert_eq!(
        s.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("d1".into()))
            .map(String::as_str),
        Some("kept_for_ignored"),
        "{:?}",
        s.devices["Lap"].listed
    );
    let mut wrong = t.clone();
    let mut renamed = s.clone();
    let d = renamed.devices.get_mut("Lap").expect("device");
    d.tree = edited(&d.tree, |tree| {
        tree.entries = std::mem::take(&mut tree.entries)
            .into_iter()
            .map(|(p, k)| (p.replacen("d1", "D1", 1), k))
            .collect();
    });
    wrong.steps.push(hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: hearth_sync_model::trace::EngineAction::Disk("rename d1 D1".into()),
        },
        renamed,
    ));
    assert!(
        reported(&wrong, Guarantee::I10, "left untouched"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 1137's companion: the `kept_for_ignored` listing is asked only
/// where Hearth holds in the deleted folder something this device does
/// not sync. Where it does (an ignored name), the folder made again
/// without the listing is reported.
#[test]
fn seed_1137_companion_a_folder_back_for_an_ignored_file_is_listed() {
    let header = "device \"Phone-1\" ext4 +3600";
    let ops = "web mkdir \"d1\"\n\
               web create \"d1/Thumbs.db\" c8\n\
               \"Phone-1\" create \"d1/n2\" c9\n\
               settle\n\
               \"Phone-1\" delete \"d1\"\n\
               settle";
    passes(header, ops);
    let wrong = last_settled_changed(&scenario(header, ops), |s| {
        s.devices
            .get_mut("Phone-1")
            .expect("device")
            .listed
            .retain(|_, why| why != "kept_for_ignored");
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed as kept_for_ignored"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 2621's companion: a `denied` listing does not keep a deleted
/// folder on Hearth, but a name this device cannot hold does (R21 part
/// 3). The folder's delete sent all the same (a step added after the
/// run, taking the folder and the file with it off Hearth) is reported.
#[test]
fn seed_2621_companion_a_folder_holding_what_the_device_cannot_hold_stays() {
    let header = "device \"Lap\" ntfs +19800";
    let ops = "web mkdir \"d1\"\n\
               web create \"d1/a:b\" c5\n\
               settle\n\
               \"Lap\" delete \"d1\"\n\
               settle";
    passes(header, ops);
    let t = run(&scenario(header, ops), Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    let id = end.server.tree.id_at("d1").expect("d1 stays on Hearth");
    let mut gone = end.clone();
    gone.server.tree = edited(&gone.server.tree, |tree| {
        tree.entries.retain(|p, _| !p.starts_with("d1"));
        tree.ids.retain(|p, _| !p.starts_with("d1"));
    });
    let mut wrong = t.clone();
    wrong.steps.push(hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: hearth_sync_model::trace::EngineAction::Request(
                hearth_sync_model::trace::Request {
                    kind: hearth_sync_model::trace::RequestKind::Write(
                        hearth_sync_model::trace::Write {
                            op: hearth_sync_model::trace::WriteOp::DeleteFolder,
                            path: "d1".into(),
                            entry: Some(id),
                            condition: None,
                            before: None,
                            epochs: None,
                        },
                    ),
                    outcome: hearth_sync_model::trace::Outcome::Done,
                },
            ),
        },
        gone,
    ));
    assert!(
        reported(
            &wrong,
            Guarantee::I3,
            "leave on Hearth what this device does not sync"
        ),
        "{}",
        all_found(&wrong)
    );
}

// What the run of seeds 0 to 15999 on d2082c2 found (E33's rule, the
// folder a device deletes on Hearth is one its person deleted), each a
// checker fault in `check_folder_deletes`, fixed at the root.

/// Seed 2136 (I1 reported wrongly: a folder deleted "that its person did
/// not delete"). The person on a volume that folds case made `D1` a file
/// where the disk held `d1`: the act names the folder the volume reaches
/// by that name, and the checker compared the act's path with the synced
/// row's exactly. Fixed: `meant_on_disk`, as `apply::apply_act` reads a
/// path. Seeds 3187 and 4037 are the same (a case rename on the web; ß and
/// ẞ on FAT); seed 1554 with the Kelvin sign.
#[test]
fn seed_2136_a_folder_made_a_file_by_another_spelling_is_the_persons() {
    passes(
        "device \"Desk\" hfsplus +19800",
        "web mkdir \"d1\"\n\
         \"Desk\" retype \"D1\" c3\n\
         settle",
    );
}

/// Seed 3187: see seed 2136 (the web renamed `d2` to `D2`).
#[test]
fn seed_3187_a_folder_deleted_by_another_spelling_is_the_persons() {
    passes(
        "device \"Phone-1\" ntfs +46800",
        "web mkdir \"d2\"\n\
         web rename \"d2\" \"D2\"\n\
         \"Phone-1\" delete \"d2\"\n\
         settle",
    );
}

/// Seed 4037: see seed 2136 (`STRAẞE` names `Straße` on FAT).
#[test]
fn seed_4037_a_folder_deleted_by_its_capital_sharp_s_is_the_persons() {
    passes(
        "device \"Lap\" fat +46800\n\
         device \"Phone-1\" ext4 -18000",
        "web mkdir \"d1\"\n\
         \"Phone-1\" rename \"d1\" \"D1\"\n\
         \"Phone-1\" mkdir \"D1/Stra\\u{df}e\"\n\
         \"Lap\" delete \"D1/STRA\\u{1e9e}E\"\n\
         settle",
    );
}

/// Seed 1554: see seed 2136 (`KK` names `K` and the Kelvin sign on APFS).
#[test]
fn seed_1554_a_folder_deleted_by_a_folded_name_is_the_persons() {
    passes(
        "device \"Lap\" apfs +0",
        "web mkdir \"d1\"\n\
         web create \"d1/K\\u{212a}\" c4\n\
         \"Lap\" retype \"d1/KK\" c6\n\
         \"Lap\" delete \"d1/kk\"\n\
         settle",
    );
}

/// Seed 3871 (I1 reported wrongly, as seed 2136). The person moved `d3`
/// into `d2` and then deleted `d2`: `d3` went with it. The checker walked
/// the deleted path back through the renames, which finds what was at
/// that path before, never what was moved into it. Fixed: every synced
/// row is followed forward through the person's renames, and one now at
/// or below the deleted place was deleted with it.
#[test]
fn seed_3871_a_folder_moved_into_a_deleted_folder_goes_with_it() {
    passes(
        "device \"Phone-1\" apfs +0",
        "web mkdir \"d2\"\n\
         web mkdir \"d3\"\n\
         fault \"Phone-1\" offline\n\
         \"Phone-1\" rename \"d3\" \"d2/d3\"\n\
         \"Phone-1\" delete \"d2\"\n\
         settle",
    );
}

/// Seed 5685 (I1 reported wrongly, as seed 2136). The person moved `d8`
/// into a folder of a share, which then left: the folder is shut out of
/// sync like one chosen as not synced (3.17, R6), so the move took `d8`
/// out of sync as a rename to a name outside sync does (R21 part 2), and
/// its delete on Hearth is the person's. Fixed: `moved_into_departed`.
#[test]
fn seed_5685_a_folder_moved_into_a_share_that_left_is_taken_out_of_sync() {
    passes(
        "device \"My:PC|with a name over thirty characters\" fat +19800\n\
         mount \"Team\" trash=yes versions=no perms=1 at-start=yes",
        "web mkdir \"d8\"\n\
         \"My:PC|with a name over thirty characters\" mkdir \"Team/d10\"\n\
         fault \"My:PC|with a name over thirty characters\" offline\n\
         \"My:PC|with a name over thirty characters\" rename \"d8\" \"Team/d10/d8\"\n\
         admin share-leave \"Team\"\n\
         settle",
    );
}

// The same faults, found by the spans 6000 to 9999 of that run.

/// Seed 6057: see seed 2136 (the Kelvin sign on HFS+).
#[test]
fn seed_6057_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6057
device "Lap" ntfs +3600
device "Desk" hfsplus +46800
---
web mkdir "d2"
"Lap" create "d2/K\u{212a}" c7
"Lap" retype "d2/kk" c11
"Desk" delete "d2/kk"
settle
"#,
    );
}

/// Seed 6539: see seed 2136 (`Straße` names `STRAẞE` on APFS, made a folder behind Hearth's back).
#[test]
fn seed_6539_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6539
device "Lap" apfs +3600
---
web mkdir "d2"
web create "d2/STRA\u{1e9e}E" c11
admin backend-retype "d2/STRA\u{1e9e}E" c12
"Lap" delete "d2/Stra\u{df}e"
settle
"#,
    );
}

/// Seed 6612: see seed 5685 (moved into a share that then left).
#[test]
fn seed_6612_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6612
device "Phone-1" hfsplus +0
mount "Team" trash=no versions=yes perms=5 at-start=yes
---
web mkdir "d1"
fault "Phone-1" offline
"Phone-1" rename "d1" "Team/d1"
admin share-leave "Team"
settle
"#,
    );
}

/// Seed 6875: see seed 2136 (`d2` names `D2` on NTFS).
#[test]
fn seed_6875_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 6875
device "Desk" apfs +19800
device "Phone-1" ntfs +0
---
web mkdir "d2"
"Desk" rename "d2" "D2"
web mkdir "D2/n3"
"Phone-1" delete "d2/n3"
settle
"#,
    );
}

/// Seed 8250: see seed 2136 (`KK` names `kk` on HFS+, deep in a renamed folder).
#[test]
fn seed_8250_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 8250
device "Lap" hfsplus -18000
device "Desk" ntfs +0
---
"Lap" mkdir "d10"
"Lap" mkdir "d10/n2"
"Lap" mkdir "d10/n2/n3"
"Lap" mkdir "d10/n2/n3/n4"
"Lap" mkdir "d10/n2/n3/n4/n5"
"Lap" rename "d10" "d11"
"Desk" mkdir "d11/n2/n3/n4/n5/kk"
"Lap" delete "d11/n2/n3/n4/n5/KK"
settle
"#,
    );
}

/// Seed 8395: see seed 2136 (`d1` names `D1` on APFS, made a folder behind Hearth's back).
#[test]
fn seed_8395_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 8395
device "Lap" apfs +0
---
web mkdir "d1"
web create "d1/n2" c1
web rename "d1" "D1"
admin backend-retype "D1/n2" c4
"Lap" delete "d1/n2"
settle
"#,
    );
}

// The last spans of the run on d2082c2 (12000 to 15999).

/// Seed 13143: see seed 2136 (`σοφίας` names `Σοφίας` on NTFS, made a folder behind Hearth's back).
#[test]
fn seed_13143_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 13143
device "Phone-1" ntfs +0
---
"Phone-1" create "\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}" c5
admin backend-retype "\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}" c7
"Phone-1" delete "\u{3c3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c3}"
settle
"#,
    );
}

/// Seed 13268: see seed 2136 (`readme` names `README` on NTFS).
#[test]
fn seed_13268_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 13268
device "Lap" ntfs +46800
---
web mkdir "d1"
web create "d1/README" c6
"Lap" retype "d1/README" c9
"Lap" delete "d1/readme"
settle
"#,
    );
}

/// Seed 14836: see seed 3187 (another device renamed `d2` to `D2`).
#[test]
fn seed_14836_a_folder_deleted_by_the_persons_own_act() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 14836
device "Desk" ntfs +46800
device "Phone-1" ext4 +19800
---
web mkdir "d2"
"Phone-1" rename "d2" "D2"
"Desk" delete "d2"
settle
"#,
    );
}

/// Seed 12827, second shape (I7 reported wrongly: "content c5 gone: a
/// person replaced or deleted it after seeing it; found it is on Hearth
/// again"). A checker fault, in `outcome::check_versions`. A share left;
/// one device copied its file out of the share's folder into its own
/// files (a new live file, sent), and another device edited its own copy
/// inside the departed folder. That edit retired a live file, and the
/// only one was the copy. The departed folder is shut out of sync (R6);
/// its contents were retired when the share left and are kept aside for
/// its return, so replacing one there retires nothing live, unless the
/// person made it there since or a restore counted it again (seed 49
/// below). Fixed: `in_departed` and `made_while_away`.
#[test]
fn seed_12827_an_edit_in_a_departed_folder_retires_no_copy_made_out_of_it() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 12827
device "My:PC|with a name over thirty characters" apfs +3600
device "Desk" apfs +19800
mount "Team" trash=yes versions=yes perms=31 at-start=yes
---
web mkdir "d2"
web create "Team/n3" c5
admin share-leave "Team"
"Desk" copy "Team/n3" "d2/n4"
"My:PC|with a name over thirty characters" edit "Team/n3" c15
settle
"#,
    );
}

/// Seed 49, two shapes found while fixing seed 12827: what a person makes
/// inside a departed folder is live as any edit and its next edit retires
/// it; after a restore the disks are counted again, the departed folder
/// with them, and an edit there retires what it replaced.
#[test]
fn seed_49_edits_in_a_departed_folder_retire_what_they_replace() {
    let header = "device \"Lap\" ext4 +19800\n\
                  mount \"Team\" trash=yes versions=yes perms=31 at-start=yes\n\
                  mount \"Club\" trash=yes versions=yes perms=31 at-start=yes";
    passes(
        header,
        "\"Lap\" create \"Team/n2\" c7\n\
         admin share-leave \"Team\"\n\
         \"Lap\" edit \"Team/n2\" c11\n\
         \"Lap\" edit \"Team/n2\" c12\n\
         settle",
    );
    passes(
        header,
        "\"Lap\" create \"Team/n2\" c7\n\
         admin share-leave \"Team\"\n\
         settle\n\
         admin restore\n\
         \"Lap\" edit \"Team/n2\" c11\n\
         settle",
    );
    passes(
        header,
        "\"Lap\" create \"Team/n2\" c7\n\
         admin share-leave \"Team\"\n\
         admin restore\n\
         \"Lap\" edit \"Team/n2\" c12\n\
         settle",
    );
}

// The proof on 8273ed0.

/// Seed 3861 (I10 reported wrongly: a listed item "left untouched"). A
/// checker fault, in `touched_device_item` and `Listings::explains_device`.
/// The person swapped two names offline while the disk denied one of the
/// two places; Hearth edited the file that left the denied place. The
/// device keeps it under the name its person gave, which the other file
/// still holds on Hearth (`name_clash` on the device's item, the pointer
/// `other_name` on Hearth's), and takes Hearth's edit: only the name stays
/// behind, as for R10 and R42. The checker held the content still, and I8
/// did not compare it through the pair. Fixed: such an item keeps its
/// kind and name, and its content is compared through the pair.
#[test]
fn seed_3861_an_item_waiting_for_its_new_name_takes_hearths_edit() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 3861
device "Lap" ext4 -18000
---
web mkdir "d2"
web create "d2/n2" c1
web create "d2/n3" c2
fault "Lap" deny "d2/n2"
web edit "d2/n2" c19
fault "Lap" offline
"Lap" rename "d2/n2" "d2/n4"
"Lap" rename "d2/n3" "d2/n2"
"Lap" rename "d2/n4" "d2/n3"
settle
"#,
    );
}

/// Seed 3861's companion: the item that waits for its name must still
/// hold Hearth's content. A content of its own at the last settled point
/// is reported (I8, through the pair).
#[test]
fn seed_3861_companion_a_waiting_item_with_another_content_is_reported() {
    let sc = Scenario::parse(
        r#"hearth-sync-scenario 1
seed 3861
device "Lap" ext4 -18000
---
web mkdir "d2"
web create "d2/n2" c1
web create "d2/n3" c2
fault "Lap" deny "d2/n2"
web edit "d2/n2" c19
fault "Lap" offline
"Lap" rename "d2/n2" "d2/n4"
"Lap" rename "d2/n3" "d2/n2"
"Lap" rename "d2/n4" "d2/n3"
settle
"#,
    )
    .expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        let d = s.devices.get_mut("Lap").expect("device");
        d.tree = edited(&d.tree, |t| {
            t.entries.insert(
                "d2/n3".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c77".into(),
                    mtime: 0,
                },
            );
        });
    });
    assert!(
        reported(&wrong, Guarantee::I8, "Hearth to hold"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 1491's scenario, shrunk: a replace on a mount without versions
/// trashes `c2`, a restore brings `c2` back, and a web edit replaces it
/// again.
const SEED_1491: &str = r#"hearth-sync-scenario 2
seed 1491
device "Phone-1" ntfs -18000
mount "Team" trash=yes versions=no perms=5 at-start=yes kind=external
---
web create "n1" c1
web create "Team/n3" c2
settle
web edit "Team/n3" c5
fault "Phone-1" restore-under-write
"Phone-1" edit "n1" c6
web edit "Team/n3" c8
settle
"#;

/// Seed 1491 (I1 reported wrongly: `c2` taken off the device in no place
/// of that entry). A fault of the observation's shape: the computer's
/// trash was a set of (place, content), so the second trashing of `c2`
/// from `Team/n3`, after a restore had brought it back, could not show as
/// new, and the checker rightly asks for a new one (the person may have
/// emptied the trash between). Fixed: `DeviceView::trash` is a list, one
/// entry per trashing, and what is new at a step is counted.
/// (Since the owner's rulings of 2026-12-06 its mount is outside storage,
/// `kind=external`: only there does R55, as amended, keep the computer's
/// trash; on primary storage the device follows Hearth with nothing kept.)
#[test]
fn seed_1491_the_same_content_trashed_twice_from_one_place() {
    passes_text(SEED_1491);
}

/// Seed 1491's companion: a run whose second trashing of `c2` is not
/// made (every record after it keeps `c2` once) is reported by I1 at the
/// replace that took it off the device.
#[test]
fn seed_1491_companion_a_second_replace_without_trashing_is_reported() {
    let sc = Scenario::parse(SEED_1491).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    for step in &mut t.steps {
        for d in step.after.devices.values_mut() {
            let mut seen = std::collections::BTreeSet::new();
            d.trash.retain(|item| seen.insert(item.clone()));
        }
    }
    assert!(
        reported(
            &t,
            hearth_sync_model::check::Guarantee::I1,
            "content c2 taken off the device"
        ),
        "{}",
        all_found(&t)
    );
}

/// Seed 927's scenario, shrunk: Hearth makes a file of a mount without
/// trash or versions a folder while the device has no trash; the device
/// keeps the file, listed `no_trash`, and its person moves it deep into
/// another folder. (Since the owner's rulings of 2026-12-06 its mount is outside storage,
/// `kind=external`: only there does R55, as amended, keep the computer's
/// trash; on primary storage the device follows Hearth with nothing kept.)
const SEED_927: &str = r#"hearth-sync-scenario 2
seed 927
device "Lap" ntfs +0
device "Phone-1" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
mount "Club" trash=no versions=no perms=5 at-start=yes kind=external
---
web create "Club/n2" c2
"Lap" mkdir "d5"
"Lap" mkdir "d5/n4"
"Lap" mkdir "d5/n4/n5"
"Lap" mkdir "d5/n4/n5/n6"
"Lap" mkdir "d5/n4/n5/n6/n7"
"Lap" mkdir "d5/n4/n5/n6/n7/n8"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11/n12"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16"
"Lap" mkdir "d5/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17"
"Phone-1" rename "d5" "d6"
fault "Phone-1" no-trash
web retype "Club/n2" c8
"Phone-1" rename "Club/n2" "d6/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/d10"
settle
"#;

/// Seed 927 (I10 reported wrongly: a true `no_trash` listing read as
/// untrue). A checker fault, in `listing::no_trash_on_device`: it read
/// the synced row at the item's earlier place at the settled point, but
/// by then Hearth's folder that replaced the file had taken the freed
/// name and that row (3.5: a retype is a delete plus a create; row D, the
/// file cannot go to a trash that is not there, so it waits where its
/// person put it, 3.7). Fixed: `History` keeps, at each move a person
/// makes, the synced rows the moved item stood for then.
#[test]
fn seed_927_a_moved_no_trash_item_keeps_the_row_it_had_when_moved() {
    passes_text(SEED_927);
}

/// Seed 1343's scenario, shrunk: another device copies `n1` and deletes
/// it, then the web makes and edits 47 files Desk holds.
const SEED_1343: &str = r#"hearth-sync-scenario 1
seed 1343
device "Lap" ntfs +3600
device "Desk" ext4 +19800
device "Phone-1" ext4 +46800
---
web create "n1" c1
web create "n2" c5
fault "Desk" offline
"Lap" copy "n1" "n3"
"Lap" delete "n1"
settle
web edit "n2" c17
web edit "n2" c18
web mkdir "d16"
web create "d16/n5" c19
web create "d16/n6" c20
web create "d16/n7" c21
web create "d16/n8" c22
web create "d16/n9" c23
web create "d16/n10" c24
web create "d16/n11" c25
web create "d16/n12" c39
web create "d16/n13" c40
web create "d16/n14" c41
web create "d16/n15" c42
web create "d16/n16" c43
web create "d16/n17" c44
web create "d16/n18" c45
web create "d16/n19" c46
web create "d16/n20" c47
web create "d16/n21" c48
web create "d16/n22" c49
web create "d16/n23" c50
web create "d16/n24" c51
web create "d16/n25" c52
web create "d16/n26" c53
web create "d16/n27" c54
web create "d16/n28" c55
web create "d16/n29" c56
web create "d16/n30" c57
web create "d16/n31" c58
web create "d16/n32" c59
web create "d16/n33" c60
web create "d16/n34" c61
web create "d16/n35" c62
web create "d16/n36" c63
web create "d16/n37" c64
web create "d16/n38" c65
web create "d16/n39" c66
web create "d16/n40" c67
web create "d16/n41" c68
web create "d16/n42" c69
web create "d16/n43" c70
web create "d16/n44" c71
web create "d16/n45" c72
web create "d16/n46" c73
web create "d16/n47" c74
web create "d16/n48" c75
web create "d16/n49" c76
web create "d16/n50" c77
web create "d16/n51" c78
web edit "d16/n5" c79
web edit "d16/n6" c80
web edit "d16/n7" c81
web edit "d16/n8" c82
web edit "d16/n9" c83
web edit "d16/n10" c84
web edit "d16/n11" c85
web edit "d16/n12" c99
web edit "d16/n13" c100
web edit "d16/n14" c101
web edit "d16/n15" c102
web edit "d16/n16" c103
web edit "d16/n17" c104
web edit "d16/n18" c105
web edit "d16/n19" c106
web edit "d16/n20" c107
web edit "d16/n21" c108
web edit "d16/n22" c109
web edit "d16/n23" c110
web edit "d16/n24" c111
web edit "d16/n25" c112
web edit "d16/n26" c113
web edit "d16/n27" c114
web edit "d16/n28" c115
web edit "d16/n29" c116
web edit "d16/n30" c117
web edit "d16/n31" c118
web edit "d16/n32" c119
web edit "d16/n33" c120
web edit "d16/n34" c121
web edit "d16/n35" c122
web edit "d16/n36" c123
web edit "d16/n37" c124
web edit "d16/n38" c125
web edit "d16/n39" c126
web edit "d16/n40" c127
web edit "d16/n41" c128
web edit "d16/n42" c129
web edit "d16/n43" c130
web edit "d16/n44" c131
web edit "d16/n45" c132
web edit "d16/n46" c133
web edit "d16/n47" c134
web edit "d16/n48" c135
web edit "d16/n49" c136
web edit "d16/n50" c137
web edit "d16/n51" c138
web create "d16/n52" c140
web create "d16/n53" c141
web edit "d16/n52" c142
web edit "d16/n53" c143
"Phone-1" retype "d16/n48" c139
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
settle
"#;

/// Seed 1343 (3.11: 51 files overwritten or deleted on Desk with no
/// pause). A fault of the stand-in, in `World::mass_counts`: it compared
/// the round's start with its end, so the delete of `n1` (another device
/// copied it to `n3`, then deleted it) was cancelled by `n3` arriving at
/// the next step, and Desk's count stayed at 50. The checker counts step
/// by step, as R1W says both must. Fixed: the stand-in counts the
/// device's two steps of a round apart, and on Hearth each write alone.
/// The generator confirms every device before each settle; the shrinker
/// had taken those confirmations out, since the faulty stand-in never
/// paused, and they are put back here as the generator writes them (the
/// scenario is otherwise as shrunk). Desk now pauses on the 51st.
/// Since the lead's MR1 (2026-12-02: each file counts once) `n2`, replaced
/// twice, and `d16/n48`, replaced and then removed, are one file each:
/// two more files edited on the web (`d16/n52`, `d16/n53`) keep the count
/// at 51 with `n1`'s delete and 50 without it, so the test still holds
/// what it was written for.
#[test]
fn seed_1343_a_delete_is_not_cancelled_by_a_copy_that_arrives_later() {
    passes_text(SEED_1343);
    let t = run(
        &Scenario::parse(SEED_1343).expect("the scenario"),
        Mutant::None,
    );
    assert!(
        t.steps.iter().any(|s| s
            .after
            .device("Desk")
            .is_some_and(|d| d.paused.as_deref() == Some("mass_change"))),
        "Desk never paused"
    );
}

// The proof on 116c17e.

/// Seed 7195 (I1 reported wrongly: a deleted folder's entry moved). A
/// checker fault, in `check_folder_deletes` (E36's half): the person
/// deleted `d1`, a restore brought it back, and the resync put it on the
/// disk again under its entry; the person's rename of it is a move. A
/// folder its person deleted that is on the disk again at its synced
/// row's place is that entry's folder once more. (That a move of a folder
/// still deleted is reported is the unit test
/// `e36_a_reused_file_id_with_a_new_birth_time_is_a_delete_plus_create`.)
#[test]
fn seed_7195_a_deleted_folder_brought_back_by_a_restore_may_move() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 7195
device "Lap" ext4 +0
---
web mkdir "d1"
settle
"Lap" delete "d1"
admin restore
"Lap" rename "d1" "D1"
settle
"#,
    );
}

/// Seed 10724 (I10 reported wrongly: a listed Hearth item written). A
/// checker fault, in `check_i10`'s held listings: three names rotated
/// where the disk denies one place; the item waiting for the name its
/// person gave (`name_clash` on the device, `other_name` on Hearth) was
/// edited on the device, and its edit went up to its entry. By the
/// lead's ruling on seed 3861 only the name waits and the content syncs
/// both ways; a content write to the Hearth end of such a pair is right.
#[test]
fn seed_10724_an_edit_of_an_item_waiting_for_its_name_goes_up() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 10724
device "Lap" ntfs +0
---
web mkdir "d1"
web mkdir "d2"
web mkdir "d3"
web create "d1/n4" c1
"Lap" rename "d3" "d2/d3"
fault "Lap" deny "d1/n4"
web create "d2/d3/n5" c7
web rename "d2/d3/n5" "d1/n5"
"Lap" rename "d1/n4" "d1/n6"
"Lap" rename "d1/n5" "d1/n4"
"Lap" rename "d1/n6" "d1/n5"
"Lap" edit "d1/n5" c82
settle
"#,
    );
}

/// Seed 11696 (I10, the same fault as seed 10724): a folder made a file
/// on the device, its place denied, and names swapped offline; the edit
/// of the file waiting for its name goes up to its entry.
#[test]
fn seed_11696_an_edit_of_a_retyped_item_waiting_for_its_name_goes_up() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 11696
device "Lap" ext4 +46800
---
web mkdir "d1"
web create "n2" c3
"Lap" retype "d1" c6
fault "Lap" deny "d1"
fault "Lap" offline
"Lap" rename "n2" "n3"
"Lap" rename "d1" "n2"
"Lap" rename "n3" "d1"
"Lap" edit "n2" c10
settle
"#,
    );
}

/// Seed 10724's companion: only the content goes through the pair. The
/// same run with that write made a rename of the Hearth item (its name
/// is what waits) is reported.
#[test]
fn seed_10724_companion_a_rename_of_the_waiting_hearth_item_is_reported() {
    let sc = Scenario::parse(
        r#"hearth-sync-scenario 1
seed 10724
device "Lap" ntfs +0
---
web mkdir "d1"
web mkdir "d2"
web mkdir "d3"
web create "d1/n4" c1
"Lap" rename "d3" "d2/d3"
fault "Lap" deny "d1/n4"
web create "d2/d3/n5" c7
web rename "d2/d3/n5" "d1/n5"
"Lap" rename "d1/n4" "d1/n6"
"Lap" rename "d1/n5" "d1/n4"
"Lap" rename "d1/n6" "d1/n5"
"Lap" edit "d1/n5" c82
settle
"#,
    )
    .expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let mut renamed = false;
    for step in &mut t.steps {
        if let Event::Engine {
            action:
                hearth_sync_model::trace::EngineAction::Request(hearth_sync_model::trace::Request {
                    kind: hearth_sync_model::trace::RequestKind::Write(w),
                    ..
                }),
            ..
        } = &mut step.event
            && w.op == hearth_sync_model::trace::WriteOp::Replace
            && w.path == "d1/n6"
        {
            w.op = hearth_sync_model::trace::WriteOp::Move("d1/n7".into());
            renamed = true;
        }
    }
    assert!(renamed, "the run sends the edit to d1/n6");
    assert!(
        reported(&t, Guarantee::I10, "not written by this device"),
        "{}",
        all_found(&t)
    );
}

/// Seed 9843 (I10 reported wrongly: a true `name_clash` read as untrue).
/// A checker fault, in `listing::device_item_clashes`: the synced file
/// moved into a place the disk denies waits there, and Hearth keeps it at
/// its old name `n3` (`other_name:n2` on Hearth); a new file took `n3` on
/// the device. The rule took Hearth's `n3` for the new file's own entry
/// because the synced row at `n3` names it, but that row is the waiting
/// file's, the other end of the pair. Fixed: a Hearth path a pair ties to
/// another device item is not this item's own.
#[test]
fn seed_9843_a_new_file_at_the_name_a_waiting_file_keeps_on_hearth_clashes() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 9843
device "Lap" apfs +19800
---
web create "n1" c1
fault "Lap" deny "n2"
"Lap" create "n2" c9
"Lap" rename "n1" "n3"
fault "Lap" offline
"Lap" rename "n3" "n4"
"Lap" rename "n2" "n3"
"Lap" rename "n4" "n2"
settle
"#,
    );
}

/// Seed 8044's scenario, shrunk: Hearth moves a file into a folder this
/// NTFS device keeps under its old name (`Nul.tar.gz` is reserved there),
/// at the very place the disk denies.
const SEED_8044: &str = r#"hearth-sync-scenario 1
seed 8044
device "Lap" ntfs +19800
device "Desk" fat +0
---
web mkdir "d1"
web mkdir "d3"
web create "d1/n3" c2
fault "Desk" offline
"Desk" rename "d1/n3" "d3/n3"
fault "Lap" deny "d3/n3"
"Desk" retype "d1" c8
web rename "d3" "Nul.tar.gz"
settle
"#;

/// Seed 8044 (I8 and I10: a kept-back file unlisted). Faults of the
/// stand-in and of a checker. The stand-in kept the file back at
/// `d1/n3` because Hearth's `Nul.tar.gz/n3` lands, through the pair
/// `d3` / `Nul.tar.gz`, at the denied `d3/n3`, but listed nothing: it
/// compared Hearth's path with the device's denied place as text. And
/// `listing::hearth_listing_is_true` judged a Hearth item's `denied` by
/// its own spelling. Fixed: the stand-in lists Hearth's item `denied`
/// and the device's `other_name`, and the rule reads the place through
/// the pair of the folder above (`Listings::to_device`).
#[test]
fn seed_8044_a_file_moved_into_a_denied_place_through_a_pair_is_listed() {
    passes_text(SEED_8044);
}

/// Seed 8044's companion: without those two listings the file kept back
/// is reported (I8, through the pair).
#[test]
fn seed_8044_companion_the_kept_back_file_unlisted_is_reported() {
    let sc = Scenario::parse(SEED_8044).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        let d = s.devices.get_mut("Lap").expect("device");
        d.listed.remove(&hearth_sync_model::trace::ListedAt::Hearth(
            "Nul.tar.gz/n3".into(),
        ));
        d.listed
            .remove(&hearth_sync_model::trace::ListedAt::Device("d1/n3".into()));
    });
    assert!(
        reported(&wrong, Guarantee::I8, "or the item listed"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 13984's scenario, shrunk: on FAT, two spellings of one name in
/// NFC; Hearth's entry of the first is deleted behind its back while the
/// computer has no trash.
const SEED_13984: &str = r#"hearth-sync-scenario 1
seed 13984
device "Desk" fat -18000
---
fault "Desk" no-trash
"Desk" create "Caf\u{e9}.txt" c12
"Desk" create "Cafe\u{301}.txt" c13
admin backend-delete "Caf\u{e9}.txt"
settle
"#;

/// Seed 13984 (I10: a `no_trash` listing read as untrue). A fault of the
/// stand-in, by the lead's ruling: the file Hearth deleted stays on the
/// device, listed `no_trash`, and still holds its name there, so the
/// second spelling keeps waiting (`name_clash`) until the person's Remove;
/// "blocks nothing else" (3.7) does not free a name it occupies. The
/// stand-in sent the second spelling up to that very Hearth name. Fixed:
/// what stays for want of a trash holds the Hearth name it stands for,
/// as kept-back items do (`World::newcomers_wait_on_hearth`).
#[test]
fn seed_13984_a_no_trash_file_keeps_its_name_from_another_spelling() {
    passes_text(SEED_13984);
}

/// Seed 13984's companion: the run as the faulty stand-in left it, the
/// second spelling on Hearth under the name the `no_trash` file holds and
/// in its synced row, is reported.
#[test]
fn seed_13984_companion_the_second_spelling_on_hearth_is_reported() {
    let sc = Scenario::parse(SEED_13984).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "Caf\u{e9}.txt".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c13".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("Caf\u{e9}.txt".into(), 99);
        });
        let d = s.devices.get_mut("Desk").expect("device");
        d.synced = edited(&d.synced, |t| {
            t.entries.insert(
                "Caf\u{e9}.txt".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c13".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("Caf\u{e9}.txt".into(), 99);
        });
        d.listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Cafe\u{301}.txt".into()),
            "other_name:Caf\u{e9}.txt".into(),
        );
        d.listed.insert(
            hearth_sync_model::trace::ListedAt::Hearth("Caf\u{e9}.txt".into()),
            "name_clash".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 16134 (the stand-in panicked: two items at one name on a FAT
/// disk; the review of 2026-11-28, finding 1). A stand-in fault. Lap
/// rotated three names offline (R53), through `d1/n4`, a place Desk's
/// disk denies. On Desk the file Hearth moved to `n4` stays where it is
/// (`denied`), so the file Hearth moved onto that one's name keeps its
/// own name here, `n2` (R10, R42); and Hearth's file now at `n2` was put
/// on top of it. An item made to keep its name holds that name in turn
/// (`keep_places_of_holders`), as on Hearth's side since seed 2844:
/// Hearth's newcomer waits there, listed `name_clash`.
const SEED_16134: &str = r#"hearth-sync-scenario 1
seed 16134
device "Lap" apfs +0
device "Desk" fat +0
---
web mkdir "d1"
web create "d1/n2" c4
web create "d1/n3" c5
fault "Desk" offline
web create "d1/n4" c6
fault "Desk" deny "d1/n4"
web rename "d1/n3" "d1/n5"
fault "Lap" offline
"Lap" rename "d1/n5" "d1/n6"
"Lap" rename "d1/n2" "d1/n5"
"Lap" rename "d1/n4" "d1/n2"
"Lap" rename "d1/n6" "d1/n4"
settle
"#;

#[test]
fn seed_16134_a_rotation_through_a_denied_place_keeps_one_item_per_name() {
    passes_text(SEED_16134);
    let sc = Scenario::parse(SEED_16134).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let last = &t.steps.last().expect("a step").after;
    let desk = last.device("Desk").expect("Desk");
    // Desk keeps both its files where its disk has them, and Hearth's
    // file at `n2` waits on Hearth for the name.
    assert_eq!(desk.tree.hash_at("d1/n2").map(String::as_str), Some("c4"));
    assert_eq!(desk.tree.hash_at("d1/n5").map(String::as_str), Some("c5"));
    assert_eq!(
        desk.listed
            .get(&hearth_sync_model::trace::ListedAt::Hearth("d1/n2".into()))
            .map(String::as_str),
        Some("name_clash")
    );
}

/// Seed 16281 (I9 reported wrongly; the review of 2026-11-28, finding
/// 2). A checker fault, stricter than I12. Both devices lost their
/// databases offline, Phone-1's person having renamed `Café.txt` in case
/// before; then Lap's person renamed the file `n4`. Without history a
/// rename is a delete and a create (I12: "files a person deleted on the
/// device whose deletes had not reached Hearth yet come back"), so Lap
/// uploads `n4` and takes `Café.txt` back, and Phone-1 uploads its
/// `cAFÉ.TXT`: three files of `c7`, which the version check let stay only
/// twice. `LostDisk` counted only files still at their path as at the
/// loss; a file moved away from there before the engine acted again now
/// lets Hearth's file at the old name stay beside it
/// (`outcome::moved_after_loss`).
const SEED_16281: &str = r#"hearth-sync-scenario 1
seed 16281
device "Lap" fat +0
device "Phone-1" ext4 +0
---
web create "Cafe\u{301}.txt" c7
fault "Lap" offline
fault "Phone-1" offline
"Phone-1" rename "Caf\u{e9}.txt" "cAF\u{c9}.TXT"
fault "Phone-1" db-deleted
fault "Lap" db-deleted
"Lap" rename "cAF\u{c9}.TXT" "n4"
settle
"#;

#[test]
fn seed_16281_a_rename_after_a_lost_database_brings_the_old_name_back() {
    passes_text(SEED_16281);
    let sc = Scenario::parse(SEED_16281).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let last = &t.steps.last().expect("a step").after;
    assert_eq!(
        last.server.tree.hash_counts().get("c7").copied(),
        Some(3),
        "the shape the ruling is about: three files of c7 on Hearth"
    );
}

/// Seed 16281's companion: without the rename after the loss, Hearth
/// holds `c7` twice; a third file of it is still reported (I9).
#[test]
fn seed_16281_companion_without_the_rename_a_third_copy_is_reported() {
    let text = SEED_16281.replace("\"Lap\" rename \"cAF\\u{c9}.TXT\" \"n4\"\n", "");
    assert_ne!(text, SEED_16281);
    let sc = Scenario::parse(&text).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "n9".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c7".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("n9".into(), 99);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "at most"),
        "{}",
        all_found(&wrong)
    );
    // With the rename, a fourth file of it is reported: the move lets
    // one more stay, no more.
    let sc = Scenario::parse(SEED_16281).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "n9".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c7".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("n9".into(), 99);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "at most 3"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 16714 (I10 reported rightly; the review of 2026-11-28, finding
/// 3; seed 16900 of that span failed the same way and its unshrunk run
/// passes now too). A stand-in fault. The web edited 51 files of `d11`
/// (Lap paused for the mass change), Lap lost its trash, and the web
/// renamed `d11` to `x.hearthtmp`, a name outside sync: for Lap the folder
/// and its files are deleted (R21 part 2). Hearth's versions kept the old
/// content of each entry, so Lap may unlink them (R52: `no_trash` only
/// where "Hearth keeps nothing of what leaves"). The stand-in asked what
/// Hearth kept by the id the merge gives the device's item under an
/// ignored name, not by the entry it stands for, found nothing, and
/// listed `d11/n5` `no_trash`. It asks by the entry now (`Dev::entry_of`).
const SEED_16714: &str = r#"
hearth-sync-scenario 1
seed 16714
device "Lap" ext4 -18000
---
web mkdir "d11"
web create "d11/n2" c10
web create "d11/n3" c11
web create "d11/n4" c12
web create "d11/n5" c13
web create "d11/n6" c22
web create "d11/n7" c23
web create "d11/n8" c24
web create "d11/n9" c25
web create "d11/n10" c26
web create "d11/n11" c27
web create "d11/n12" c28
web create "d11/n13" c29
web create "d11/n14" c30
web create "d11/n15" c31
web create "d11/n16" c32
web create "d11/n17" c33
web create "d11/n18" c34
web create "d11/n19" c35
web create "d11/n20" c36
web create "d11/n21" c37
web create "d11/n22" c38
web create "d11/n23" c39
web create "d11/n24" c40
web create "d11/n25" c41
web create "d11/n26" c42
web create "d11/n27" c43
web create "d11/n28" c44
web create "d11/n29" c45
web create "d11/n30" c46
web create "d11/n31" c47
web create "d11/n32" c48
web create "d11/n33" c49
web create "d11/n34" c50
web create "d11/n35" c51
web create "d11/n36" c52
web create "d11/n37" c53
web create "d11/n38" c54
web create "d11/n39" c55
web create "d11/n40" c56
web create "d11/n41" c57
web create "d11/n42" c58
web create "d11/n43" c59
web create "d11/n44" c60
web create "d11/n45" c61
web create "d11/n46" c62
web create "d11/n47" c63
web create "d11/n48" c64
web create "d11/n49" c65
web create "d11/n50" c66
web create "d11/n51" c67
web edit "d11/n2" c70
web edit "d11/n3" c71
web edit "d11/n4" c72
web edit "d11/n5" c73
web edit "d11/n6" c82
web edit "d11/n7" c83
web edit "d11/n8" c84
web edit "d11/n9" c85
web edit "d11/n10" c86
web edit "d11/n11" c87
web edit "d11/n12" c88
web edit "d11/n13" c89
web edit "d11/n14" c90
web edit "d11/n15" c91
web edit "d11/n16" c92
web edit "d11/n17" c93
web edit "d11/n18" c94
web edit "d11/n19" c95
web edit "d11/n20" c96
web edit "d11/n21" c97
web edit "d11/n22" c98
web edit "d11/n23" c99
web edit "d11/n24" c100
web edit "d11/n25" c101
web edit "d11/n26" c102
web edit "d11/n27" c103
web edit "d11/n28" c104
web edit "d11/n29" c105
web edit "d11/n30" c106
web edit "d11/n31" c107
web edit "d11/n32" c108
web edit "d11/n33" c109
web edit "d11/n34" c110
web edit "d11/n35" c111
web edit "d11/n36" c112
web edit "d11/n37" c113
web edit "d11/n38" c114
web edit "d11/n39" c115
web edit "d11/n40" c116
web edit "d11/n41" c117
web edit "d11/n42" c118
web edit "d11/n43" c119
web edit "d11/n44" c120
web edit "d11/n45" c121
web edit "d11/n46" c122
web edit "d11/n47" c123
web edit "d11/n48" c124
web edit "d11/n49" c125
web edit "d11/n50" c126
web edit "d11/n51" c127
web edit "d11/n5" c129
fault "Lap" no-trash
web rename "d11" "x.hearthtmp"
confirm "Lap"
settle
"#;

#[test]
fn seed_16714_what_hearths_versions_kept_is_not_listed_no_trash() {
    passes_text(SEED_16714.trim_start());
    let sc = Scenario::parse(SEED_16714.trim_start()).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let last = &t.steps.last().expect("a step").after;
    let lap = last.device("Lap").expect("Lap");
    assert!(
        !lap.listed.values().any(|code| code == "no_trash"),
        "{:?}",
        lap.listed
    );
}

/// Seed 16900 (I10 reported wrongly; found beside the review's finding
/// 3). A checker fault. Hearth made `d1/f5.txt` a folder behind its back
/// (R37: Hearth keeps nothing of the file); offline, Lap's person renamed
/// the file to `d1/\u{200f}rtl`, lost the trash, and renamed `d1` to `d8`,
/// while the web renamed `d1` to `d9`. Lap follows Hearth's rename (row
/// C) and keeps the file, listed `no_trash` (3.7, R52). `History` knew
/// only the person's renames, so from `d9/\u{200f}rtl` no way led back to
/// the file's row: the engine's own move of `d8` was missing. It takes
/// note of the engine's moves of synced items now, read from the synced
/// tree's ids (`History::note_engine_moves`).
const SEED_16900: &str = r#"hearth-sync-scenario 1
seed 16900
device "Lap" ext4 +46800
---
web mkdir "d1"
web create "d1/f4.txt" c2
web create "d1/f5.txt" c3
settle
fault "Lap" offline
admin backend-retype "d1/f5.txt" c6
"Lap" rename "d1/f5.txt" "d1/\u{200f}rtl"
fault "Lap" no-trash
"Lap" rename "d1" "d8"
web rename "d1" "d9"
fault "Lap" online
confirm "Lap"
settle
"#;

#[test]
fn seed_16900_a_no_trash_file_is_followed_through_the_engines_move_of_its_folder() {
    passes_text(SEED_16900);
    let sc = Scenario::parse(SEED_16900).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let last = &t.steps.last().expect("a step").after;
    let lap = last.device("Lap").expect("Lap");
    // (Since the owner's ruling of 2026-12-06, "Hearth is source of
    // truth", the synced content Hearth's backend act removed from home
    // leaves Lap with nothing kept: no `no_trash` hold, nothing listed.)
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device(
                "d9/\u{200f}rtl".into()
            ))
            .map(String::as_str),
        None
    );
}

/// The review of 2026-11-28, finding 4 (a checker fault, wider than
/// R52): "Remove" is the person's answer to a `no_trash` listing, its
/// one control (3.7: "the engine never chooses that itself"), but the
/// checker let any `remove <device> <path>` pass the next removal there.
/// Here Lap has a trash and Team keeps nothing (`trash=no
/// versions=no`); the web deletes `Team/f`, and an engine that unlinks
/// `c1` instead of trashing it loses the content. A Remove pressed on
/// the file, which was never listed, must not excuse that: I1 reports
/// it with the Remove as without it. Now a Remove answers only an item
/// listed `no_trash` on a device without a trash when it is pressed,
/// with the content it held then (`check::removable_items`).
fn remove_on_an_unlisted_item(press_remove: bool) -> Vec<Violation> {
    // (Outside storage, `kind=external`, since the owner's rulings of
    // 2026-12-06: only there is the computer's trash still owed.)
    let header = "device \"Lap\" ext4 +0\nmount \"Team\" trash=no versions=no perms=1 at-start=yes kind=external";
    let ops = format!(
        "web create \"Team/f\" c1\nsettle\n{}web delete \"Team/f\"\nsettle",
        if press_remove {
            "remove \"Lap\" \"Team/f\"\n"
        } else {
            ""
        }
    );
    let sc = scenario_v2(header, &ops);
    let mut t = run(&sc, Mutant::None);
    assert_eq!(check_trace(&t, &CheckConfig::plan_defaults()).len(), 0);
    // The engine unlinks instead of trashing: `c1` never enters the trash.
    let in_trash = |s: &Snapshot| {
        s.device("Lap")
            .is_some_and(|d| d.trash.iter().any(|(_, h)| h == "c1"))
    };
    let at = (0..t.steps.len())
        .find(|i| in_trash(&t.steps[*i].after) && !in_trash(t.before(*i)))
        .expect("c1 entered the trash");
    for step in &mut t.steps[at..] {
        if let Some(d) = step.after.devices.get_mut("Lap") {
            d.trash.retain(|(_, h)| h != "c1");
        }
    }
    check_trace(&t, &CheckConfig::plan_defaults())
}

#[test]
fn review2_finding_4_a_remove_on_an_unlisted_item_excuses_no_unlink() {
    for press in [false, true] {
        let found = remove_on_an_unlisted_item(press);
        assert!(
            found.iter().any(|v| v.guarantee == Guarantee::I1),
            "Remove pressed: {press}\n{}",
            found
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// The review of 2026-11-28, finding 5 (a checker fault, wider than R8):
/// R8 lets survive "an item that one side moved out of a folder which
/// the other side deleted ..., at the place it was moved to"; the
/// version check let a file deleted with its folder stay on Hearth
/// whenever any file of its content was outside the folder. Here Lap
/// deletes `d1` with `d1/n2` (`c2`), Desk makes `x` so that the window
/// is not exact, and the run is changed to put `d1/n2` back on Hearth.
/// With no other `c2` that is reported (I7: a deleted content is back);
/// with an unrelated `n5` holding `c2` from the start it must be
/// reported too (I9: a second file of it), since nothing was moved out.
fn folder_delete_undone(copy_outside: bool) -> Vec<Violation> {
    let header = "device \"Lap\" apfs +0\ndevice \"Desk\" apfs +0";
    let ops = format!(
        "web mkdir \"d1\"\nweb create \"d1/n2\" c2\n{}settle\n\"Lap\" delete \"d1\"\n\"Desk\" create \"x\" c7\nsettle",
        if copy_outside {
            "web create \"n5\" c2\n"
        } else {
            ""
        }
    );
    let sc = scenario(header, &ops);
    assert_eq!(violations(&sc).len(), 0);
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries
                .insert("d1".into(), hearth_sync_model::tree::Kind::Folder);
            t.ids.insert("d1".into(), 1000);
            t.entries.insert(
                "d1/n2".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c2".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("d1/n2".into(), 1001);
        });
    });
    check_trace(&wrong, &CheckConfig::plan_defaults())
}

#[test]
fn review2_finding_5_r8_needs_a_move_out_of_the_folder() {
    for copy in [false, true] {
        let found = folder_delete_undone(copy);
        assert!(
            found.iter().any(|v| {
                (v.guarantee == Guarantee::I7 && v.expected.contains("content c2 gone"))
                    || (v.guarantee == Guarantee::I9 && v.expected.contains("content c2"))
            }),
            "unrelated copy outside: {copy}\n{}",
            found
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// R8 itself, the other way round: Lap deletes `d1` while the web moves
/// `d1/n2` out of it to `n2`. The moved file survives at its new place
/// on Hearth, and nothing is reported; a second file of its content put
/// back inside `d1` on Hearth is still reported (one survivor per move).
#[test]
fn review2_finding_5_r8_lets_the_moved_item_stay_once() {
    let header = "device \"Lap\" apfs +0";
    let ops = "web mkdir \"d1\"\nweb create \"d1/n2\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" delete \"d1\"\nweb rename \"d1/n2\" \"n2\"\nfault \"Lap\" online\nsettle";
    let sc = scenario(header, ops);
    let t = run(&sc, Mutant::None);
    let last = &t.steps.last().expect("a step").after;
    assert_eq!(
        last.server.tree.hash_at("n2").map(String::as_str),
        Some("c2")
    );
    assert_eq!(violations(&sc).len(), 0);
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries
                .insert("d1".into(), hearth_sync_model::tree::Kind::Folder);
            t.ids.insert("d1".into(), 1000);
            t.entries.insert(
                "d1/n2".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c2".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("d1/n2".into(), 1001);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "at most 1"),
        "{}",
        all_found(&wrong)
    );
}

/// The review of 2026-11-28, finding 6 (a checker fault, wider than
/// MQ10 and I9): after a restore every new conflict-named path holding a
/// content the sending disk held added one to the allowance, so one
/// differing file could go up as any number of copies. The lead's ruling
/// MQ10 ends "One copy per losing version (I9)". Here Lap's `c3` differs
/// from the restored Hearth and goes up once as a copy; three more copies
/// of it added at that very step are reported now.
#[test]
fn review2_finding_6_mq10_one_copy_per_losing_version() {
    let header = "device \"Lap\" apfs +0";
    let ops = "web create \"n1\" c1\nsettle\n\"Lap\" edit \"n1\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" edit \"n1\" c3\nadmin restore\nfault \"Lap\" online\nsettle";
    let sc = scenario(header, ops);
    assert_eq!(violations(&sc).len(), 0);
    let mut t = run(&sc, Mutant::None);
    let restore = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                s.event,
                Event::Admin(hearth_sync_model::scenario::AdminOp::Restore)
            )
        })
        .expect("the restore");
    // The step where the copy appears on Hearth.
    let (at, path, hash) = (restore + 1..t.steps.len())
        .find_map(|i| {
            let before = t.before(i).server.tree.clone();
            t.steps[i]
                .after
                .server
                .tree
                .entries
                .iter()
                .find(|(p, k)| {
                    before.get(p).is_none() && p.contains("(conflict") && k.hash().is_some()
                })
                .map(|(p, k)| (i, p.clone(), k.hash().cloned().unwrap_or_default()))
        })
        .expect("a conflict copy after the restore");
    for step in &mut t.steps[at..] {
        step.after.server.tree = edited(&step.after.server.tree, |tree| {
            for n in 2..=4 {
                let extra = path.replace(')', &format!(" {n})"));
                tree.entries.insert(
                    extra.clone(),
                    hearth_sync_model::tree::Kind::File {
                        hash: hash.clone(),
                        mtime: 0,
                    },
                );
                tree.ids.insert(extra, 5000 + n);
            }
        });
        for d in step.after.devices.values_mut() {
            d.tree = edited(&d.tree, |tree| {
                for n in 2..=4 {
                    tree.entries.insert(
                        path.replace(')', &format!(" {n})")),
                        hearth_sync_model::tree::Kind::File {
                            hash: hash.clone(),
                            mtime: 0,
                        },
                    );
                }
            });
        }
    }
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).iter().any(
            |v| v.guarantee == Guarantee::I9 && v.expected.contains(&format!("content {hash}"))
        ),
        "{}",
        all_found(&t)
    );
}

/// The review of 2026-11-28, finding 7 (a checker fault, wider than R1):
/// an approval outlived another device's write and swallowed the burst
/// that write caused. A and B pause and are confirmed; A deletes its 60
/// home files on Hearth, B its 60 Team files; A then takes B's 60 Team
/// deletes off its disk without a pause. That is a burst the person was
/// never shown: reported, inside the approval as after a settled point.
/// Since the lead's ruling MQ12 the approval no longer ends at B's write;
/// the Team files are reported because Hearth's entries for them changed
/// after A's confirmation, so they are no items A's pause showed.
// A hand-made trace of two devices and some 190 steps, written out once
// in the order it happens; split, it would only be harder to follow.
#[allow(clippy::too_many_lines)]
fn approval_and_another_devices_write(settle_between: bool) -> Trace {
    use hearth_sync_model::name::Volume;
    use hearth_sync_model::reconcile::perms;
    use hearth_sync_model::scenario::DeviceSpec;
    use hearth_sync_model::trace::{
        Condition, DeviceView, EngineAction, MountView, Outcome, Request, RequestKind, RootState,
        ServerView, Step, Write, WriteOp,
    };
    use hearth_sync_model::tree::Kind;
    type Rows = Vec<(String, Kind, u64)>;
    let file = |h: &str| Kind::File {
        hash: h.into(),
        mtime: 0,
    };
    let with_ids = |e: &Rows| {
        let mut t = PathTree::new();
        for (p, k, id) in e {
            t.entries.insert(p.clone(), k.clone());
            t.ids.insert(p.clone(), *id);
        }
        Shared::new(t)
    };
    let disk = |e: &[(String, Kind)]| {
        let mut t = PathTree::new();
        for (p, k) in e {
            t.entries.insert(p.clone(), k.clone());
        }
        Shared::new(t)
    };
    let snap = |hearth: &Rows,
                a: (&[(String, Kind)], &Rows, bool),
                b: (&[(String, Kind)], &Rows, bool)| {
        let mv = MountView {
            trash: true,
            versions: true,
            perms: perms::ALL,
            epoch: String::new(),
            kind: "share".into(),
            id: "home".into(),
        };
        let team = MountView {
            id: "Team".into(),
            ..mv.clone()
        };
        let mounts = BTreeMap::from([(String::new(), mv), ("Team".to_string(), team)]);
        let dev = |(tree, synced, paused): (&[(String, Kind)], &Rows, bool)| DeviceView {
            tree: disk(tree),
            temporary: BTreeSet::new(),
            recovered: BTreeSet::new(),
            trash: Vec::new(),
            listed: BTreeMap::new(),
            synced: with_ids(synced),
            remote_view: with_ids(hearth),
            local_view: disk(tree),
            root: RootState::Present,
            online: true,
            paused: paused.then(|| "mass_change".to_string()),
            pause_crossings: None,
            on_time: None,
        };
        Snapshot {
            time: 0,
            server: ServerView {
                tree: with_ids(hearth),
                kept: BTreeMap::new(),
                mounts,
            },
            devices: BTreeMap::from([("A".to_string(), dev(a)), ("B".to_string(), dev(b))]),
        }
    };
    let mut hearth: Rows = vec![("Team".into(), Kind::Folder, 10)];
    for i in 0..60 {
        hearth.push((format!("h{i}"), file(&format!("ch{i}")), 100 + i));
        hearth.push((format!("Team/t{i}"), file(&format!("ct{i}")), 1000 + i));
    }
    let files = |e: &Rows| {
        e.iter()
            .map(|(p, k, _)| (p.clone(), k.clone()))
            .collect::<Vec<_>>()
    };
    let (mut a_synced, mut b_synced) = (hearth.clone(), hearth.clone());
    // A's person deleted the home files before; B's person the Team files.
    let mut a_disk: Vec<(String, Kind)> = files(&hearth)
        .into_iter()
        .filter(|(p, _)| !p.starts_with('h'))
        .collect();
    let b_disk: Vec<(String, Kind)> = files(&hearth)
        .into_iter()
        .filter(|(p, _)| !p.starts_with("Team/"))
        .collect();
    let engine = |d: &str, a: EngineAction| Event::Engine {
        device: d.into(),
        action: a,
    };
    let delete = |p: &str, id: u64, h: &str| {
        EngineAction::Request(Request {
            kind: RequestKind::Write(Write {
                op: WriteOp::DeleteFile,
                path: p.into(),
                entry: Some(id),
                condition: Some(Condition::Version(h.into())),
                before: Some(h.into()),
                epochs: None,
            }),
            outcome: Outcome::Done,
        })
    };
    let start = snap(
        &hearth,
        (&a_disk, &a_synced, false),
        (&b_disk, &b_synced, false),
    );
    let mut steps = vec![
        Step::new(
            engine("A", EngineAction::Note("paused".into())),
            snap(
                &hearth,
                (&a_disk, &a_synced, true),
                (&b_disk, &b_synced, false),
            ),
        ),
        Step::new(
            engine("B", EngineAction::Note("paused".into())),
            snap(
                &hearth,
                (&a_disk, &a_synced, true),
                (&b_disk, &b_synced, true),
            ),
        ),
        Step::new(
            Event::Confirm { device: "A".into() },
            snap(
                &hearth,
                (&a_disk, &a_synced, false),
                (&b_disk, &b_synced, true),
            ),
        ),
        Step::new(
            Event::Confirm { device: "B".into() },
            snap(
                &hearth,
                (&a_disk, &a_synced, false),
                (&b_disk, &b_synced, false),
            ),
        ),
    ];
    for i in 0..60u64 {
        let p = format!("h{i}");
        hearth.retain(|(q, _, _)| *q != p);
        a_synced.retain(|(q, _, _)| *q != p);
        steps.push(Step::new(
            engine("A", delete(&p, 100 + i, &format!("ch{i}"))),
            snap(
                &hearth,
                (&a_disk, &a_synced, false),
                (&b_disk, &b_synced, false),
            ),
        ));
    }
    for i in 0..60u64 {
        let p = format!("Team/t{i}");
        hearth.retain(|(q, _, _)| *q != p);
        b_synced.retain(|(q, _, _)| *q != p);
        steps.push(Step::new(
            engine("B", delete(&p, 1000 + i, &format!("ct{i}"))),
            snap(
                &hearth,
                (&a_disk, &a_synced, false),
                (&b_disk, &b_synced, false),
            ),
        ));
    }
    if settle_between {
        let now = snap(
            &hearth,
            (&a_disk, &a_synced, false),
            (&b_disk, &b_synced, false),
        );
        steps.push(Step::new(Event::Settled, now.clone()));
        steps.push(Step::new(
            engine("A", EngineAction::Note("feed".into())),
            now,
        ));
    }
    for i in 0..60u64 {
        let p = format!("Team/t{i}");
        a_disk.retain(|(q, _)| *q != p);
        a_synced.retain(|(q, _, _)| *q != p);
        steps.push(Step::new(
            engine("A", EngineAction::Disk(format!("delete {p}"))),
            snap(
                &hearth,
                (&a_disk, &a_synced, false),
                (&b_disk, &b_synced, false),
            ),
        ));
    }
    let end = snap(
        &hearth,
        (&a_disk, &a_synced, false),
        (&b_disk, &b_synced, false),
    );
    steps.push(Step::new(Event::Settled, end));
    let spec = |name: &str| DeviceSpec {
        name: name.into(),
        volume: Volume::Ext4,
        utc_offset_secs: 0,
    };
    Trace {
        scenario: Scenario {
            seed: 0,
            devices: vec![spec("A"), spec("B")],
            mounts: Vec::new(),
            ops: Vec::new(),
        },
        start,
        steps,
        log: Vec::new(),
    }
}

#[test]
fn review2_finding_7_another_devices_burst_is_no_part_of_an_approval() {
    let cfg = CheckConfig::plan_defaults();
    for settle_between in [false, true] {
        let found: Vec<Violation> = hearth_sync_model::check::check_mass_change(
            &approval_and_another_devices_write(settle_between),
            &cfg,
        )
        .into_iter()
        .filter(|v| v.device.as_deref() == Some("A"))
        .collect();
        assert!(
            found.iter().any(|v| v.expected.contains("a pause before")),
            "settled between: {settle_between}\n{}",
            found
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// The review of 2026-11-28, finding 9 (the checker and the stand-in,
/// wider than R1): sixty files settled, then, while Lap is away, the web
/// copies each `n<i>` to `m<i>` and edits `n<i>`. Lap's downloads over
/// its sixty synced files are sixty overwrites (3.11: "a plain download
/// over a synced file" counts). The stand-in put the whole round in one
/// step, and the checker cancelled each overwrite against its old
/// content arriving at `m<i>` in that step: Lap never paused and nothing
/// was reported. Now a loss is counted per path (`check::disk_losses`),
/// a step holds one visible change (`check_one_disk_change_per_step`),
/// and the stand-in makes its round step by step: Lap pauses, and its
/// person's confirmation lets the plan go.
fn copies_then_edits(confirm: bool) -> Scenario {
    let mut ops = String::new();
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"n{i}\" a{i}");
    }
    ops.push_str("settle\nfault \"Lap\" offline\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web copy \"n{i}\" \"m{i}\"\nweb edit \"n{i}\" b{i}");
    }
    ops.push_str("fault \"Lap\" online\n");
    if confirm {
        ops.push_str("confirm \"Lap\"\n");
    }
    ops.push_str("settle");
    scenario("device \"Lap\" ext4 +0", &ops)
}

#[test]
fn review2_finding_9_sixty_overwrites_beside_sixty_copies_pause() {
    let sc = copies_then_edits(true);
    assert!(
        violations(&sc).is_empty(),
        "{}",
        all_found(&run(&sc, Mutant::None))
    );
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .any(|s| s.after.device("Lap").and_then(|d| d.paused.as_deref()) == Some("mass_change")),
        "Lap pauses for the sixty overwrites"
    );
    // The same round put on Lap's disk in one step: reported as the
    // runner's slip, and its sixty overwrites as unasked.
    let mut wrong = run(&copies_then_edits(false), Mutant::NoMassGuard);
    let online = wrong
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("Lap comes online");
    let disk_steps: Vec<usize> = (online..wrong.steps.len())
        .filter(|i| {
            matches!(&wrong.steps[*i].event, Event::Engine { device, action: hearth_sync_model::trace::EngineAction::Disk(_) } if device == "Lap")
                && wrong.before(*i).device("Lap").map(|d| d.tree.clone())
                    != wrong.steps[*i].after.device("Lap").map(|d| d.tree.clone())
        })
        .collect();
    let (first, last) = (disk_steps[0], *disk_steps.last().expect("disk steps"));
    let end = wrong.steps[last]
        .after
        .device("Lap")
        .expect("Lap")
        .tree
        .clone();
    // (Lap's disk as it was before the round, up to the one step that
    // does all of it.)
    let before_round = wrong.before(first).device("Lap").expect("Lap").tree.clone();
    for step in &mut wrong.steps[first..last] {
        if let Some(d) = step.after.devices.get_mut("Lap") {
            d.tree = before_round.clone();
        }
    }
    wrong.steps[last]
        .after
        .devices
        .get_mut("Lap")
        .expect("Lap")
        .tree = end;
    let found = check_trace(&wrong, &CheckConfig::plan_defaults());
    assert!(
        found
            .iter()
            .any(|v| v.guarantee == Guarantee::Runner && v.expected.contains("one visible change")),
        "{}",
        all_found(&wrong)
    );
    assert!(
        found
            .iter()
            .any(|v| v.guarantee == Guarantee::MassChange && v.expected.contains("a pause before")),
        "{}",
        all_found(&wrong)
    );
}

/// The review of 2026-11-28, finding 11: plan 3.10's file in use (Hearth
/// main c609e721). Lap's `d/f.txt` is in use by another program while
/// the web edits it: Lap is refused twice, lists it `in_use`, keeps its
/// content, and takes Hearth's once the program lets it go.
const IN_USE: &str = "web mkdir \"d\"\nweb create \"d/f.txt\" c1\nsettle\nfault \"Lap\" in-use \"d/f.txt\"\nweb edit \"d/f.txt\" c2\nsettle\nfault \"Lap\" in-use-end \"d/f.txt\"\nsettle";

fn in_use_run() -> Trace {
    run(&scenario("device \"Lap\" ext4 +0", IN_USE), Mutant::None)
}

/// The settled points of `t`, by step.
fn settled_steps(t: &Trace) -> Vec<usize> {
    (0..t.steps.len())
        .filter(|i| matches!(t.steps[*i].event, Event::Settled))
        .collect()
}

#[test]
fn review2_finding_11_a_file_in_use_is_listed_after_two_refusals_and_waits() {
    let sc = scenario("device \"Lap\" ext4 +0", IN_USE);
    assert_eq!(violations(&sc).len(), 0, "{}", all_found(&in_use_run()));
    let t = in_use_run();
    let settled = settled_steps(&t);
    let lap = |i: usize| t.steps[i].after.device("Lap").expect("Lap").clone();
    let during = lap(settled[1]);
    assert_eq!(
        during.tree.hash_at("d/f.txt").map(String::as_str),
        Some("c1")
    );
    assert_eq!(
        during
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device(
                "d/f.txt".into()
            ))
            .map(String::as_str),
        Some("in_use")
    );
    let after = lap(settled[2]);
    assert_eq!(
        after.tree.hash_at("d/f.txt").map(String::as_str),
        Some("c2")
    );
    assert!(!after.listed.values().any(|c| c == "in_use"));
}

/// Listed after one refusal only: untrue (3.10, "after two failures in a
/// row"; before that it is retried like a transient error).
#[test]
fn review2_finding_11_listed_in_use_after_one_refusal_is_untrue() {
    let mut t = in_use_run();
    let first = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Engine {
                    action: hearth_sync_model::trace::EngineAction::DiskRefused { .. },
                    ..
                }
            )
        })
        .expect("a refusal");
    t.steps[first].event = Event::Engine {
        device: "Lap".into(),
        action: hearth_sync_model::trace::EngineAction::Note("tried".into()),
    };
    assert!(
        reported(&t, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&t)
    );
}

/// A download written into the file while it is in use is reported (3.10:
/// "A retry never writes a download into a file in use (I2)").
#[test]
fn review2_finding_11_a_download_into_a_file_in_use_is_reported() {
    let mut t = in_use_run();
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Person {
                    act: hearth_sync_model::scenario::Act::Edit { .. },
                    ..
                }
            )
        })
        .expect("the web's edit");
    let at = (edit..t.steps.len())
        .find(|i| matches!(&t.steps[*i].event, Event::Engine { device, .. } if device == "Lap"))
        .expect("Lap's next step");
    let d = t.steps[at].after.devices.get_mut("Lap").expect("Lap");
    d.tree = edited(&d.tree, |tree| {
        tree.entries.insert(
            "d/f.txt".into(),
            hearth_sync_model::tree::Kind::File {
                hash: "c2".into(),
                mtime: 0,
            },
        );
    });
    assert!(
        reported(&t, Guarantee::I2, "file in use"),
        "{}",
        all_found(&t)
    );
}

/// The slow retry of a file listed in use, once settled, is allowed once
/// per period of the slow timer (a download and the disk's refusal are
/// one attempt); a second attempt within the period is I7's.
#[test]
fn review2_finding_11_the_slow_retry_of_a_file_in_use() {
    use hearth_sync_model::trace::{EngineAction, Outcome, Request, RequestKind, Step};
    let t = in_use_run();
    let settled = settled_steps(&t)[1];
    let cfg = CheckConfig::plan_defaults();
    let retry = |t: &mut Trace, at: usize, time: i64| {
        let mut snap = t.steps[at - 1].after.clone();
        snap.time = time;
        let entry = snap.server.tree.id_at("d/f.txt");
        let steps = [
            EngineAction::Request(Request {
                kind: RequestKind::Download {
                    path: "d/f.txt".into(),
                    entry,
                    hash: "c2".into(),
                },
                outcome: Outcome::Done,
            }),
            EngineAction::DiskRefused {
                path: "d/f.txt".into(),
                reason: "in_use".into(),
            },
            EngineAction::Request(Request {
                kind: RequestKind::Wait,
                outcome: Outcome::Done,
            }),
        ];
        for (k, action) in steps.into_iter().enumerate() {
            t.steps.insert(
                at + k,
                Step::new(
                    Event::Engine {
                        device: "Lap".into(),
                        action,
                    },
                    snap.clone(),
                ),
            );
        }
    };
    let quiet = |t: &Trace| {
        hearth_sync_model::check::check_i7_quiescence(t, &cfg)
            .into_iter()
            .filter(|v| v.device.as_deref() == Some("Lap"))
            .collect::<Vec<_>>()
    };
    let base = t.steps[settled].after.time;
    let mut once = t.clone();
    retry(&mut once, settled + 2, base + 1_000_000);
    assert_eq!(quiet(&once).len(), 0, "{:?}", quiet(&once));
    let mut twice = once.clone();
    retry(&mut twice, settled + 5, base + 2_000_000);
    assert!(
        quiet(&twice)
            .iter()
            .any(|v| v.expected.contains("once per period")),
        "{:?}",
        quiet(&twice)
    );
}

/// R44 with a file in use: the web deletes `d` while `d/f.txt` is in use
/// on Lap; Lap keeps the folder, listed `holds_listed`, and the file,
/// listed `in_use`.
#[test]
fn review2_finding_11_r44_a_folder_holding_a_file_in_use_stays() {
    let ops = "web mkdir \"d\"\nweb create \"d/f.txt\" c1\nsettle\nfault \"Lap\" in-use \"d/f.txt\"\nweb delete \"d\"\nsettle";
    let sc = scenario("device \"Lap\" ext4 +0", ops);
    let t = run(&sc, Mutant::None);
    assert_eq!(violations(&sc).len(), 0, "{}", all_found(&t));
    let lap = t
        .steps
        .last()
        .expect("a step")
        .after
        .device("Lap")
        .expect("Lap")
        .clone();
    let code = |p: &str| {
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device(p.into()))
            .cloned()
    };
    assert_eq!(code("d").as_deref(), Some("holds_listed"));
    assert_eq!(code("d/f.txt").as_deref(), Some("in_use"));
}

/// Seed 82 of the run with files in use (I10 reported rightly; a fault
/// of the stand-in, found with the review's finding 11). Phone-1 was
/// away while Desk renamed `Club/n2` to `Club/n3`, and `n3` was made "in
/// use" on Phone-1, whose disk has no file there. The stand-in held back
/// the rename into that place and listed Hearth's `n3` `in_use`, which no
/// refusal made true. Only a file the disk has can be in use: at a path
/// with none the fault does nothing, in the stand-in and the checker
/// alike.
#[test]
fn seed_82_only_a_file_on_the_disk_is_in_use() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 82
device "Desk" apfs +46800
device "Phone-1" hfsplus +19800
mount "Club" trash=no versions=yes perms=31 at-start=yes
---
web create "Club/n2" c5
fault "Phone-1" offline
"Desk" rename "Club/n2" "Club/n3"
fault "Phone-1" in-use "Club/n3"
settle
"#,
    );
}

/// Seeds 2175 and 2774 of the run with files in use (checker and
/// stand-in, found with the review's finding 11). 2175: the web renamed
/// `d3` to `D3` while Lap was away; `D3/n2` was made in use on Lap,
/// whose ext4 disk has `d3/n2`, no file at that path; the checker still
/// watched the path, and called the download into `D3/n2` after the
/// folder's move a write into a file in use. 2774: Lap's person made the
/// file in use a folder; the stand-in still held the path back and the
/// listing outlived the file. A file is in use only while the disk has a
/// file at that path, in the checker and the stand-in alike
/// (`listing::has_file`).
#[test]
fn seed_2175_a_path_without_a_file_on_the_disk_is_not_in_use() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 2175
device "Lap" ext4 +3600
device "Desk" fat +46800
---
web mkdir "d3"
web create "d3/n2" c5
fault "Lap" offline
web rename "d3" "D3"
fault "Lap" in-use "D3/n2"
"Desk" edit "D3/n2" c12
settle
"#,
    );
}

#[test]
fn seed_2774_a_file_in_use_its_person_made_a_folder_is_in_use_no_more() {
    passes_text(
        r#"hearth-sync-scenario 1
seed 2774
device "Lap" ext4 +19800
device "Desk" ntfs +46800
---
web mkdir "d2"
web create "d2/n2" c2
fault "Lap" in-use "d2/n2"
"Desk" delete "d2/n2"
"Desk" create "d2/n2" c5
"Lap" retype "d2/n2" c6
settle
"#,
    );
}

/// The simulator's seed 43 (E41), the lead's ruling (I10 reported
/// wrongly; a checker fault): a `name_clash` listing lasts only while its
/// reason holds, as on seed 9779. Desk's `K\u{212a}` (the Kelvin sign) is
/// one name with Hearth's `kk` on APFS only, so Hearth's `kk` waits,
/// listed `name_clash`. Offline, Desk's person deletes their file and
/// makes a folder named exactly `kk`: the clash is gone, and 3.5's
/// creation row applies at the exact name. Hearth's file steps aside as a
/// conflict copy and the folder goes up. I10 held the waiting item for
/// ever; it holds it now only while the listing is true.
const SEED_E41: &str = r#"hearth-sync-scenario 1
seed 43
device "Desk" apfs +3600
---
"Desk" create "K\u{212a}" c12
web create "kk" c13
settle
fault "Desk" offline
"Desk" delete "kk"
"Desk" mkdir "kk"
fault "Desk" online
settle
"#;

#[test]
fn sim_seed_43_a_name_clash_ends_with_its_reason() {
    passes_text(SEED_E41);
    let t = run(
        &Scenario::parse(SEED_E41).expect("the scenario"),
        Mutant::None,
    );
    let last = &t.steps.last().expect("a step").after;
    assert!(last.server.tree.get("kk").is_some_and(Kind::is_folder));
}

/// Its companion: while Desk still holds `K\u{212a}`, Hearth's `kk` waits,
/// and Desk's rename of it to a conflict copy's name is reported (R42:
/// it stays listed and untouched).
#[test]
fn sim_seed_43_companion_while_the_clash_holds_the_item_waits() {
    use hearth_sync_model::trace::{
        Condition, EngineAction, Outcome, Request, RequestKind, Step, Write, WriteOp,
    };
    let text = SEED_E41
        .replace("fault \"Desk\" offline\n\"Desk\" delete \"kk\"\n\"Desk\" mkdir \"kk\"\nfault \"Desk\" online\nsettle\n", "");
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let mut after = t.steps.last().expect("a step").after.clone();
    let id = after.server.tree.id_at("kk").expect("Hearth's kk");
    let aside = "kk (conflict Desk, 2026-11-25 15.03.26)";
    after.server.tree = edited(&after.server.tree, |tree| {
        let k = tree.entries.remove("kk").expect("kk");
        tree.ids.remove("kk");
        tree.entries.insert(aside.into(), k);
        tree.ids.insert(aside.into(), id);
    });
    t.steps.push(Step::new(
        Event::Engine {
            device: "Desk".into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Write(Write {
                    op: WriteOp::Move(aside.into()),
                    path: "kk".into(),
                    entry: Some(id),
                    condition: Some(Condition::Version("c13".into())),
                    before: Some("c13".into()),
                    epochs: None,
                }),
                outcome: Outcome::Done,
            }),
        },
        after,
    ));
    assert!(
        reported(&t, Guarantee::I10, "not written by this device"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 43 once more (the lead's ruling MR-E41, which
/// stands): the simulator's engine moved Hearth's `kk` aside before it
/// sent the delete of the Kelvin-sign file, its listing still on the
/// record, and I10 reported the move. `listing::hearth_item_clashes`
/// counted Hearth's `K\u{212a}` as the clashing item while Desk's delete
/// of it was on its way; the clash ended with the person's delete, and
/// an entry the device synced and its person took off the disk holds no
/// name there. And the folder `kk` went up in a later run of Desk's
/// engine, with the listing still on the record at the end of this one:
/// a listing whose reason ended holds nothing, on the record or not
/// (`touched_listed_items`). Here the stand-in's run with those two steps
/// in the simulator's order, the listing kept until the commit, and the
/// engine's run ended after the move (a web act that changed nothing).
/// The companion above (Desk still holds the file) is still reported.
#[test]
fn sim_seed_43_the_clash_ends_at_the_persons_delete_whatever_is_sent_first() {
    use hearth_sync_model::scenario::{Act, Side};
    use hearth_sync_model::trace::{EngineAction, Request, RequestKind, Step, Write, WriteOp};
    let mut t = run(
        &Scenario::parse(SEED_E41).expect("the scenario"),
        Mutant::None,
    );
    let write_at = |t: &Trace, want: fn(&WriteOp) -> bool| {
        t.steps
            .iter()
            .position(|s| {
                matches!(&s.event, Event::Engine {
                    action: EngineAction::Request(Request {
                        kind: RequestKind::Write(Write { op, .. }),
                        ..
                    }),
                    ..
                } if want(op))
            })
            .expect("the write")
    };
    let delete = write_at(&t, |op| matches!(op, WriteOp::DeleteFile));
    let aside = write_at(&t, |op| matches!(op, WriteOp::Move(_)));
    assert_eq!(aside, delete + 1, "the stand-in sends the delete first");
    let before = t.before(delete).clone();
    let listed = before.devices["Desk"].listed.clone();
    assert!(!listed.is_empty(), "Hearth's kk is listed");
    let after_both = t.steps[aside].after.clone();
    let (delete_step, aside_step) = (t.steps[delete].clone(), t.steps[aside].clone());
    // The move first: Hearth as before with `kk` aside, Desk's listing on.
    let mut moved = before.clone();
    moved.server.tree = edited(&before.server.tree, |tree| {
        for (p, k) in &after_both.server.tree.entries {
            if p.starts_with("kk (conflict") {
                tree.entries.insert(p.clone(), k.clone());
                tree.ids
                    .insert(p.clone(), after_both.server.tree.id_at(p).expect("id"));
            }
        }
        tree.entries.remove("kk");
        tree.ids.remove("kk");
    });
    let mut deleted = after_both;
    if let Some(d) = deleted.devices.get_mut("Desk") {
        d.listed.clone_from(&listed);
    }
    t.steps[delete] = Step::new(aside_step.event, moved.clone());
    t.steps[aside] = Step::new(delete_step.event, deleted);
    // Desk's engine run ends after the move.
    t.steps.insert(
        aside,
        Step::new(
            Event::Person {
                side: Side::Web,
                act: Act::Mkdir { path: "kk".into() },
                applied: false,
            },
            moved,
        ),
    );
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&t)
    );
}

/// Seed 3430 (I3 reported wrongly; a checker fault of plan 4.3's rule).
/// Hearth refuses writes at `d1/n2`; Lap's person moves it into Team and
/// deletes it there, and then moves `d1` into Team too. The rows moved
/// with `d1` were taken from the synced tree, `d1/n2`'s among them,
/// whose item its person had already deleted; its delete, sent later, is
/// the person's. Only the rows of what the disk holds there move.
#[test]
fn seed_3430_a_row_whose_item_is_deleted_does_not_move_with_its_folder() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 3430
device "Lap" ntfs +3600
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=share
---
web mkdir "d1"
web create "d1/n2" c2
admin refuse "d1/n2" locked
"Lap" rename "d1/n2" "Team/n2"
"Lap" delete "Team/n2"
"Lap" rename "d1" "Team/d9"
web rename "d1" "d10"
settle
"#,
    );
}

/// Seed 2222 (I10 reported wrongly; a checker fault found with the
/// review's finding 11): a file in use on a disk whose root then went
/// away was taken for gone, its listing for untrue. A root that is away
/// hides its disk; the file is in use still.
#[test]
fn seed_2222_a_file_in_use_stays_in_use_while_its_root_is_away() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 2222
device "Lap" ntfs +0
---
web mkdir "d3"
"Lap" create "d3/n2" c6
fault "Lap" in-use "d3/n2"
fault "Lap" root-vanish
web edit "d3/n2" c9
settle
"#,
    );
}

/// The simulator's E46 (its quick seed 172), the lead's ruling MR-E46
/// (I7 reported wrongly; a checker fault, in `outcome::Window::from`).
/// Hearth renames the folder `Thumbs.db`, an ignored name, to `Shown`,
/// with `Report.pdf` in it. By R21 an item renamed out of an ignored name
/// is from then on an ordinary item: for the merge a creation on Hearth,
/// so both come down. The exact outcome's synced tree held Hearth's
/// ignored entries, so the rename read as a move on Hearth against a
/// delete on the device, and the model expected nothing at `Shown`. The
/// synced tree of a window is now Hearth's without its ignored names.
const SIM_E46: &str = r#"hearth-sync-scenario 1
seed 172
device "Work" ext4 +19800
---
web mkdir "Thumbs.db"
web create "Thumbs.db/Report.pdf" c1
settle
web rename "Thumbs.db" "Shown"
settle
"#;

#[test]
fn sim_e46_a_folder_renamed_out_of_an_ignored_name_comes_down() {
    passes_text(SIM_E46);
    let t = run(
        &Scenario::parse(SIM_E46).expect("the scenario"),
        Mutant::None,
    );
    let last = &t.steps.last().expect("a step").after;
    let work = last.device("Work").expect("Work");
    assert!(work.tree.get("Shown").is_some_and(Kind::is_folder));
    assert_eq!(
        work.tree.get("Shown/Report.pdf").and_then(Kind::hash),
        Some(&"c1".to_string())
    );
}

/// Its companion: an engine that leaves `Shown` on Hearth alone and
/// settles without bringing it down is reported against the exact
/// outcome, for the folder and for the file in it.
#[test]
fn sim_e46_companion_a_renamed_out_folder_left_on_hearth_is_reported() {
    use hearth_sync_model::trace::Step;
    let mut t = run(
        &Scenario::parse(SIM_E46).expect("the scenario"),
        Mutant::None,
    );
    let renamed = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Person { act, .. }
                if matches!(act, hearth_sync_model::scenario::Act::Rename { .. }))
        })
        .expect("the web's rename");
    // Keep the rename and the engine's look at Hearth after it, then
    // settle there: nothing comes down.
    t.steps.truncate(renamed + 2);
    let still = t.steps.last().expect("a step").after.clone();
    assert!(
        still
            .device("Work")
            .expect("Work")
            .tree
            .get("Shown")
            .is_none()
    );
    t.steps.push(Step::new(Event::Settled, still));
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    for path in ["Shown", "Shown/Report.pdf"] {
        assert!(
            found.iter().any(|v| v.guarantee == Guarantee::I7
                && v.path.as_deref() == Some(path)
                && v.expected.contains("the model's settled outcome")),
            "{path}\n{}",
            all_found(&t)
        );
    }
}

/// Seed 2561 (I10, a fault of the stand-in): a file in use (3.10) that
/// its person moved away offline, with another file moved to its path
/// after it. The checker ends a file's use at the first step its path
/// holds no file; the stand-in ended it only at its next round, so it
/// listed the newcomer `in_use`. The stand-in now lets go at the act.
const SEED_2561: &str = r#"hearth-sync-scenario 2
seed 2561
device "Lap" ext4 +46800
device "Desk" ntfs +3600
device "Phone-1" hfsplus -18000
---
web mkdir "d1"
web create "d1/n2" c5
"Desk" rename "d1/n2" "d1/n3"
"Lap" create "d1/n4" c16
fault "Phone-1" in-use "d1/n4"
fault "Phone-1" offline
"Phone-1" rename "d1/n3" "d1/n5"
"Phone-1" rename "d1/n4" "d1/n6"
"Phone-1" rename "d1/n5" "d1/n4"
settle
"#;

#[test]
fn seed_2561_a_file_moved_to_the_place_of_a_file_in_use_is_not_in_use() {
    passes_text(SEED_2561);
}

/// Its companion: the stand-in's old outcome, the newcomer at `d1/n4`
/// listed `in_use` at a step of Phone-1's engine, is still reported.
#[test]
fn seed_2561_companion_the_newcomer_listed_in_use_is_reported() {
    use hearth_sync_model::trace::{EngineAction, ListedAt, Step};
    let mut t = run(
        &Scenario::parse(SEED_2561).expect("the scenario"),
        Mutant::None,
    );
    let mut after = t.steps.last().expect("a step").after.clone();
    after
        .devices
        .get_mut("Phone-1")
        .expect("Phone-1")
        .listed
        .insert(ListedAt::Device("d1/n4".into()), "in_use".into());
    t.steps.push(Step::new(
        Event::Engine {
            device: "Phone-1".into(),
            action: EngineAction::Note("list".into()),
        },
        after.clone(),
    ));
    t.steps.push(Step::new(Event::Settled, after));
    assert!(
        reported(&t, Guarantee::I10, "a listing reason the documents give"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's world/root-vanishes-during-a-scan (the lead, for the
/// model's I6): the root goes inside an engine step, after the step found
/// it there; nothing leaves Hearth, and when it comes back everything is
/// as before.
#[test]
fn sim_root_vanishes_during_a_scan() {
    let text = "hearth-sync-scenario 1\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"d1\"\nweb create \"d1/a.txt\" c1\nweb create \"d1/b.txt\" c2\nweb create \"c.txt\" c3\nsettle\nfault \"Lap\" root-vanish-at 1\nfault \"Lap\" root-back\nsettle\n";
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert!(
        t.steps.iter().enumerate().any(|(i, s)| {
            matches!(s.event, Event::Engine { .. })
                && t.before(i)
                    .device("Lap")
                    .is_some_and(|d| d.root == hearth_sync_model::trace::RootState::Present)
                && s.after
                    .device("Lap")
                    .is_some_and(|d| d.root == hearth_sync_model::trace::RootState::Missing)
        }),
        "the root goes inside an engine step"
    );
    let last = &t.steps.last().expect("a step").after;
    for (p, c) in [("d1/a.txt", "c1"), ("d1/b.txt", "c2"), ("c.txt", "c3")] {
        assert_eq!(last.server.tree.hash_at(p), Some(&c.to_string()));
        assert_eq!(
            last.device("Lap").expect("Lap").tree.hash_at(p),
            Some(&c.to_string())
        );
    }
}

/// The simulator's races/edit-after-the-move-to-the-temporary-name (the
/// lead, for the model's I1 and I2): the compare under the temporary name
/// finds the program's write, the file goes back to its name and the edit
/// wins (row B), uploaded again.
#[test]
fn sim_edit_after_the_move_to_the_temporary_name() {
    let text = "hearth-sync-scenario 1\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb create \"f.txt\" c1\nsettle\nfault \"Lap\" edit-after-rename 1 c2\nweb delete \"f.txt\"\nsettle\n";
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let last = &t.steps.last().expect("a step").after;
    assert_eq!(
        last.device("Lap").expect("Lap").tree.hash_at("f.txt"),
        Some(&"c2".to_string())
    );
    assert_eq!(last.server.tree.hash_at("f.txt"), Some(&"c2".to_string()));
}

/// Found by the first random runs with the simulator's two words (on the
/// work before its commit; each a fault of the new checks or of the
/// stand-in, fixed before the words were committed).
///
/// Seed 2 (I1): a program's write that never came about (no file was
/// moved to its temporary name) made its content live from the fault
/// on. It is the person's only from the step that shows it under the
/// device's temporary names.
#[test]
fn words_seed_2_a_write_under_a_temporary_name_that_never_came_makes_nothing() {
    passes_text(
        "hearth-sync-scenario 2\nseed 2\ndevice \"Desk\" fat +46800\n---\nfault \"Desk\" edit-after-rename 2 c9\nsettle\n",
    );
}

/// Seeds 6, 23, 390 and 692 (I2, I10, I6, I12): the disk of a root that
/// went inside an engine step left sight in that step, and the checks of
/// an engine's work read that as the engine removing an unsynced edit,
/// files under ignored names, files during a resync without history. Such
/// a step is now read as the root's going (`check::root_goes_as_fault`);
/// the engine's local picture is judged on its own.
#[test]
fn words_seeds_6_23_390_692_a_root_that_goes_inside_a_step_removes_nothing() {
    for (header, ops) in [
        (
            "device \"Phone-1\" ext4 -18000",
            "web mkdir \"d2\"\nweb create \"d2/n2\" c3\nfault \"Phone-1\" offline\nfault \"Phone-1\" root-vanish-at 1\n\"Phone-1\" edit \"d2/n2\" c7\nfault \"Phone-1\" online\nsettle",
        ),
        (
            "device \"Desk\" ntfs +46800",
            "web mkdir \"d2\"\nweb mkdir \"d8\"\nweb create \"d8/n3\" c55\n\"Desk\" rename \"d8/n3\" \"d2/cache.tmp\"\nfault \"Desk\" root-vanish-at 1\nsettle",
        ),
        (
            "device \"Lap\" ntfs +46800\ndevice \"Desk\" ext4 +19800",
            "web mkdir \"d1\"\nweb mkdir \"d2\"\nweb create \"d1/n3\" c3\n\"Desk\" create \"d2/cache.tmp\" c5\nfault \"Lap\" restore-under-write\n\"Lap\" edit \"d1/n3\" c6\nfault \"Desk\" root-vanish-at 1\nsettle",
        ),
        (
            "device \"Pad\" fat -18000",
            "fault \"Pad\" offline\nfault \"Pad\" root-vanish-at 1\n\"Pad\" create \"n1\" c11\nfault \"Pad\" db-deleted\nfault \"Pad\" online\nsettle",
        ),
    ] {
        passes(header, ops);
    }
}

/// Seed 67 (the runner's rule, I8): a root set to go inside a step while
/// its engine was paused went only in the round its confirmation let
/// run, and the settle found the device paused again. A `root-back`
/// ends a pending `root-vanish-at` unused: the root was to be away only
/// until it came back. Here the pause comes first, so the root never
/// goes.
#[test]
fn words_seed_67_a_root_back_ends_a_pending_vanish() {
    let mut ops = String::from("web mkdir \"d\"\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"d/f{i}\" c{i}");
    }
    ops.push_str("settle\nfault \"A\" offline\nweb delete \"d\"\nfault \"A\" online\nfault \"A\" root-vanish-at 1\nfault \"A\" root-back\nconfirm \"A\"\nsettle");
    passes("device \"A\" ext4 +0", &ops);
    let t = run(&scenario("device \"A\" ext4 +0", &ops), Mutant::None);
    assert!(
        t.steps.iter().all(|s| !matches!(&s.event, Event::Engine {
            action: hearth_sync_model::trace::EngineAction::Note(n), ..
        } if n.contains("the root went"))),
        "the root went after its root-back"
    );
}

/// How many times device `name` pauses for a mass change in `t`.
fn mass_pauses(t: &Trace, name: &str) -> usize {
    let paused =
        |s: &Snapshot| s.device(name).and_then(|d| d.paused.as_deref()) == Some("mass_change");
    (0..t.steps.len())
        .filter(|i| !paused(t.before(*i)) && paused(&t.steps[*i].after))
        .count()
}

/// Whether the checkers report a mass change past the line unasked.
fn unasked_burst(t: &Trace) -> bool {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .any(|v| v.guarantee == Guarantee::MassChange && v.expected.contains("a pause before"))
}

/// The simulator's quick seed 61 (3.11 reported on its runner; the lead's
/// ruling MQ12). The web deletes `d6` and its 51 files; every device
/// pauses; Lap's person makes `f7.txt`; each device is confirmed. On the
/// simulator Lap's upload of `f7.txt` reached Hearth between Desk's
/// confirmation and Desk's deletes, and the checker ended Desk's approval
/// at that write (finding 7's rule), so the 51 deletes the person had
/// approved counted afresh. MQ12: the approval stays valid through
/// unrelated writes, another device's upload of a new file among them.
/// Fixed in `check::check_mass_change` (`approved_loss`) and the stand-in.
#[test]
fn seed_61_an_approval_outlives_another_devices_upload() {
    let mut ops = String::from("web mkdir \"d6\"\n");
    for i in (0..=4).chain(7..=52) {
        let _ = writeln!(ops, "web create \"d6/m{i}.txt\" c{}", i + 5);
    }
    let header = "device \"Lap\" ext4 +3600\n\
                  device \"Desk\" ntfs +3600\n\
                  device \"Phone-1\" ext4 +0";
    // The seed as the simulator found it.
    passes(
        header,
        &format!(
            "{ops}settle\nweb delete \"d6\"\n\"Lap\" create \"f7.txt\" c65\n\
             confirm \"Desk\"\nconfirm \"Phone-1\"\nconfirm \"Lap\""
        ),
    );
    // In the simulator's order: Desk is away when it is confirmed, so
    // Lap's upload reaches Hearth before Desk's deletes. Desk pauses once.
    let sc = scenario(
        header,
        &format!(
            "{ops}settle\nweb delete \"d6\"\n\"Lap\" create \"f7.txt\" c65\n\
             fault \"Desk\" offline\nconfirm \"Desk\"\nconfirm \"Phone-1\"\nconfirm \"Lap\"\n\
             fault \"Desk\" online\nsettle"
        ),
    );
    let t = run(&sc, Mutant::None);
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "Desk"), 1, "{}", all_found(&t));
    let upload = t
        .steps
        .iter()
        .position(|s| s.after.server.tree.entries.contains_key("f7.txt"))
        .expect("f7.txt reaches Hearth");
    let holds = |s: &Snapshot| {
        s.device("Desk")
            .is_some_and(|d| d.tree.entries.contains_key("d6/m0.txt"))
    };
    let desk_deletes = (0..t.steps.len())
        .find(|i| holds(t.before(*i)) && !holds(&t.steps[*i].after))
        .expect("Desk deletes");
    assert!(upload < desk_deletes, "the upload comes between");
}

/// The lead's ruling MQ12, with seed 61: a removal outside the approved
/// plan counts afresh. Sixty files in `d` and sixty in `e`; the web
/// deletes `d`, A pauses and is confirmed while away; the web then
/// deletes `e`. Back, A deletes `d`'s files as approved and must pause
/// again for `e`'s. The companion: an engine that takes the confirmation
/// as a standing answer deletes `e`'s unasked, and that is reported.
#[test]
fn mq12_a_burst_outside_the_approved_plan_pauses() {
    let mut ops = String::from("web mkdir \"d\"\nweb mkdir \"e\"\n");
    for i in 0..60 {
        let _ = writeln!(
            ops,
            "web create \"d/f{i}\" a{i}\nweb create \"e/f{i}\" b{i}"
        );
    }
    ops.push_str(
        "settle\nweb delete \"d\"\nfault \"A\" offline\nconfirm \"A\"\nweb delete \"e\"\n\
         fault \"A\" online\nconfirm \"A\"\nsettle",
    );
    let sc = scenario("device \"A\" ext4 +0", &ops);
    let t = run(&sc, Mutant::None);
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "A"), 2, "{}", all_found(&t));
    assert!(unasked_burst(&run(&sc, Mutant::TakesConfirmationAhead)));
}

/// The lead's ruling MQ12: an approved item whose content changed after
/// the confirmation is a new decision, and counts afresh. Sixty files are
/// edited, on the web or by A's person, and A pauses for sixty overwrites;
/// it is confirmed while away, and the same sixty are edited once more.
/// Back, A's overwrites are of contents its pause never showed: A pauses
/// again. Without the second edit the approval lets them go with no
/// second pause; and an engine that lets the second round go on the old
/// approval is reported.
#[test]
fn mq12_an_approved_item_edited_before_its_overwrite_counts_afresh() {
    for side in ["web", "\"A\""] {
        for edited_again in [true, false] {
            let mut ops = String::new();
            for i in 0..60 {
                let _ = writeln!(ops, "web create \"f{i}\" a{i}");
            }
            // A is away while the sixty are edited, so that its pause asks
            // about all of them at once.
            ops.push_str("settle\nfault \"A\" offline\n");
            for i in 0..60 {
                let _ = writeln!(ops, "{side} edit \"f{i}\" b{i}");
            }
            ops.push_str("fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n");
            if edited_again {
                for i in 0..60 {
                    let _ = writeln!(ops, "{side} edit \"f{i}\" c{i}");
                }
            }
            ops.push_str("fault \"A\" online\nconfirm \"A\"\nsettle");
            let sc = scenario("device \"A\" ext4 +0", &ops);
            let t = run(&sc, Mutant::None);
            let what = format!("{side}, edited again: {edited_again}");
            assert!(
                check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
                "{what}\n{}",
                all_found(&t)
            );
            assert_eq!(
                mass_pauses(&t, "A"),
                if edited_again { 2 } else { 1 },
                "{what}\n{}",
                all_found(&t)
            );
            if edited_again {
                assert!(
                    unasked_burst(&run(&sc, Mutant::TakesConfirmationAhead)),
                    "{what}"
                );
            }
        }
    }
}

/// Seed 1544 (I3 reported wrongly; a checker fault of plan 4.3's rule,
/// older than MQ12: it fails on 688d25e too). Offline, Lap's person
/// deletes `d1/n2`, makes a new file at that name and moves `d1` into
/// Team. The rule took the row `d1/n2` as moved with its folder because
/// a file stands at its path, but that file is a new item; the old
/// entry's delete is the person's. A row whose item the person deleted
/// or retyped since the last settled point moves nowhere
/// (`check_moves_between_mounts`). The companion: without the delete and
/// the new file, Lap's delete of the moved entry is still reported.
const SEED_1544: &str = r#"hearth-sync-scenario 2
seed 1544
device "Lap" fat +0
mount "Team" trash=no versions=no perms=1 at-start=yes kind=share
---
web mkdir "d1"
web create "d1/n2" c1
fault "Lap" offline
"Lap" delete "d1/n2"
"Lap" create "d1/n2" c73
"Lap" rename "d1" "Team/d1"
settle
"#;

#[test]
fn seed_1544_a_file_made_again_at_a_deleted_name_did_not_move_with_its_folder() {
    passes_text(SEED_1544);
}

#[test]
fn seed_1544_companion_a_moved_entry_deleted_on_hearth_is_reported() {
    use hearth_sync_model::trace::{
        Condition, EngineAction, Outcome, Request, RequestKind, Step, Write, WriteOp,
    };
    let text = SEED_1544.replace(
        "\"Lap\" delete \"d1/n2\"\n\"Lap\" create \"d1/n2\" c73\n",
        "",
    );
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let rename = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Person { applied: true, .. })
                && s.after.devices["Lap"]
                    .tree
                    .entries
                    .contains_key("Team/d1/n2")
        })
        .expect("the rename");
    let before = t.steps[rename].after.clone();
    let id = before.server.tree.id_at("d1/n2").expect("the entry");
    let mut after = before.clone();
    after.server.tree = edited(&before.server.tree, |tree| {
        tree.entries.remove("d1/n2");
        tree.ids.remove("d1/n2");
    });
    t.steps.truncate(rename + 1);
    t.steps.push(Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Write(Write {
                    op: WriteOp::DeleteFile,
                    path: "d1/n2".into(),
                    entry: Some(id),
                    condition: Some(Condition::Version("c1".into())),
                    before: Some("c1".into()),
                    epochs: None,
                }),
                outcome: Outcome::Done,
            }),
        },
        after,
    ));
    assert!(
        reported(&t, Guarantee::I3, "one move by id"),
        "{}",
        all_found(&t)
    );
}

/// Seed 963 (the runner rule and 3.11 reported, in the work on the lead's
/// ruling MQ12 before it was committed): Lap's person moved `d5` into
/// `d2` while Desk's moved it to `d7`; Lap paused, was confirmed, and its
/// round sent its person's move up and then took off the disk the files
/// its plan held. The approval read Hearth's entries as changed since the
/// pause by that very move, and Lap paused again after every
/// confirmation. "Changed since" is changed by anyone but the device's
/// own engine (`check::ApprovalWatch`), and a synced row is found
/// through the person's moves on the disk.
const SEED_963: &str = r#"hearth-sync-scenario 2
seed 963
device "Lap" ntfs +19800
device "Desk" ext4 -18000
device "Phone-1" hfsplus +46800
---
web mkdir "d1"
web mkdir "d2"
web create "d2/f3.txt" c1
web create "d2/f4.txt" c2
settle
"Lap" edit "d2/f4.txt" c3
fault "Lap" crash 4
"Lap" edit "d2/f4.txt" c4
admin refuse "d2/f4.txt" forbidden
web mkdir "d5"
web create "d5/m0.txt" c5
web create "d5/m1.txt" c6
web create "d5/m2.txt" c7
web create "d5/m3.txt" c8
web create "d5/m4.txt" c9
web create "d5/m5.txt" c10
web create "d5/m6.txt" c11
web create "d5/m7.txt" c12
web create "d5/m8.txt" c13
web create "d5/m9.txt" c14
web create "d5/m10.txt" c15
web create "d5/m11.txt" c16
web create "d5/m12.txt" c17
web create "d5/m13.txt" c18
web create "d5/m14.txt" c19
web create "d5/m15.txt" c20
web create "d5/m16.txt" c21
web create "d5/m17.txt" c22
web create "d5/m18.txt" c23
web create "d5/m19.txt" c24
web create "d5/m20.txt" c25
web create "d5/m21.txt" c26
web create "d5/m22.txt" c27
web create "d5/m23.txt" c28
web create "d5/m24.txt" c29
web create "d5/m25.txt" c30
web create "d5/m26.txt" c31
web create "d5/m27.txt" c32
web create "d5/m28.txt" c33
web create "d5/m29.txt" c34
web create "d5/m30.txt" c35
web create "d5/m31.txt" c36
web create "d5/m32.txt" c37
web create "d5/m33.txt" c38
web create "d5/m34.txt" c39
web create "d5/m35.txt" c40
web create "d5/m36.txt" c41
web create "d5/m37.txt" c42
web create "d5/m38.txt" c43
web create "d5/m39.txt" c44
web create "d5/m40.txt" c45
web create "d5/m41.txt" c46
web create "d5/m42.txt" c47
web create "d5/m43.txt" c48
web create "d5/m44.txt" c49
web create "d5/m45.txt" c50
web create "d5/m46.txt" c51
web create "d5/m47.txt" c52
web create "d5/m48.txt" c53
web create "d5/m49.txt" c54
web create "d5/m50.txt" c55
web create "d5/m51.txt" c56
web create "d5/m52.txt" c57
web create "d5/m53.txt" c58
web create "d5/m54.txt" c59
web create "d5/m55.txt" c60
web create "d5/m56.txt" c61
web create "d5/m57.txt" c62
web create "d5/m58.txt" c63
web create "d5/m59.txt" c64
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
settle
fault "Phone-1" offline
web edit "d5/m0.txt" c65
web edit "d5/m1.txt" c66
web edit "d5/m2.txt" c67
web edit "d5/m3.txt" c68
web edit "d5/m4.txt" c69
web edit "d5/m5.txt" c70
web edit "d5/m6.txt" c71
web edit "d5/m7.txt" c72
web edit "d5/m8.txt" c73
web edit "d5/m9.txt" c74
web edit "d5/m10.txt" c75
web edit "d5/m11.txt" c76
web edit "d5/m12.txt" c77
web edit "d5/m13.txt" c78
web edit "d5/m14.txt" c79
web edit "d5/m15.txt" c80
web edit "d5/m16.txt" c81
web edit "d5/m17.txt" c82
web edit "d5/m18.txt" c83
web edit "d5/m19.txt" c84
web edit "d5/m20.txt" c85
web edit "d5/m21.txt" c86
web edit "d5/m22.txt" c87
web edit "d5/m23.txt" c88
web edit "d5/m24.txt" c89
web edit "d5/m25.txt" c90
web edit "d5/m26.txt" c91
web edit "d5/m27.txt" c92
web edit "d5/m28.txt" c93
web edit "d5/m29.txt" c94
web edit "d5/m30.txt" c95
web edit "d5/m31.txt" c96
web edit "d5/m32.txt" c97
web edit "d5/m33.txt" c98
web edit "d5/m34.txt" c99
web edit "d5/m35.txt" c100
web edit "d5/m36.txt" c101
web edit "d5/m37.txt" c102
web edit "d5/m38.txt" c103
web edit "d5/m39.txt" c104
web edit "d5/m40.txt" c105
web edit "d5/m41.txt" c106
web edit "d5/m42.txt" c107
web edit "d5/m43.txt" c108
web edit "d5/m44.txt" c109
web edit "d5/m45.txt" c110
web edit "d5/m46.txt" c111
web edit "d5/m47.txt" c112
web edit "d5/m48.txt" c113
web edit "d5/m49.txt" c114
web edit "d5/m50.txt" c115
web edit "d5/m51.txt" c116
web edit "d5/m52.txt" c117
web edit "d5/m53.txt" c118
web edit "d5/m54.txt" c119
web edit "d5/m55.txt" c120
web edit "d5/m56.txt" c121
web edit "d5/m57.txt" c122
web edit "d5/m58.txt" c123
web edit "d5/m59.txt" c124
fault "Phone-1" online
fault "Desk" network-change
"Lap" rename "d5" "d2/d6"
"Desk" rename "d5" "d7"
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
confirm "Lap"
confirm "Desk"
confirm "Phone-1"
settle
"#;

#[test]
fn seed_963_an_engines_own_writes_change_no_approved_item() {
    passes_text(SEED_963);
}

/// Seed 2491 (I1 reported; a stand-in fault in `edit_after_rename`). The
/// web copies `d2/n3` to `d1/n4`; Phone-1's person makes `d1/n4` a
/// folder (Hearth keeps `c1` of that entry); the operator deletes
/// `d2/n3` on the backend. Phone-1 takes `d2/n3` off its disk, and the
/// program's write under the temporary name overwrites its `c1`, which
/// Hearth then held nowhere but in what it kept of the other entry. The
/// stand-in takes for that fault only a file whose content Hearth holds,
/// or kept of that very entry (I1's places).
#[test]
fn seed_2491_a_program_writes_only_into_a_file_hearth_keeps() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 2491
device "Phone-1" hfsplus +46800
---
web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c1
web copy "d2/n3" "d1/n4"
fault "Phone-1" edit-after-rename 1 c4
"Phone-1" retype "d1/n4" c5
admin backend-delete "d2/n3"
settle
"#,
    );
}

/// Seeds 15233 and 12350 (I3 reported wrongly; a checker fault of plan
/// 4.3's rule, older than this branch's last proof: they fail on 688d25e
/// too, and were first reached by the seeds past 16,000 and the spans
/// that newer rules changed). A file moved across two mounts to a name
/// outside sync (an ignored file name, or into an ignored folder) leaves
/// sync, and its delete on Hearth is R21's, part 2: no move by id was
/// due. (Seeds 13736, 15636, 17386, 23141, 24718, 28525 and 28890 are the
/// same.) The rule's companion, a moved entry deleted, is seed 1544's.
#[test]
fn seed_15233_a_move_across_mounts_to_an_ignored_name_leaves_sync() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 15233
device "Lap" ntfs +3600
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "n1" c6
"Lap" rename "n1" "Club/~$lock.docx"
settle
"#,
    );
}

#[test]
fn seed_12350_a_move_across_mounts_into_an_ignored_folder_leaves_sync() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 12350
device "Desk" fat +0
mount "Team" trash=no versions=no perms=31 at-start=yes kind=team
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=share
---
web mkdir "d2"
web mkdir "d3"
web create "Team/n4" c4
"Desk" mkdir "d2/.DS_Store"
web rename "d2" "d3/d2"
"Desk" rename "Team/n4" "d3/d2/.DS_Store/n4"
settle
"#,
    );
}

/// Seed 26800 (I7 reported; older than the work on MQ12: it fails on
/// 688d25e too). A stand-in fault, in the merge's R8: Lap's person
/// deleted `d1/n2`, and that delete reached Hearth by itself; then the
/// web deleted `d1`. Phone's person, offline, had moved the file out of
/// `d1`. The merge kept it by R8 and Phone uploaded it again. The lead's
/// ruling: a move by one person beside a delete of the same unchanged
/// file by another is row D (or its mirror): the delete applies, and the
/// file is in Hearth's trash; R8 is only for a file deleted because its
/// folder was. The feed tells the two apart by the file's own marker
/// (`DeviceContext::removed_alone`). The companion: with only the
/// folder's delete, R8 keeps the moved file.
const SEED_26800: &str = r#"hearth-sync-scenario 2
seed 26800
device "Lap" apfs +46800
device "Phone-1" ntfs -18000
---
web mkdir "d1"
web create "d1/n2" c70
fault "Phone-1" offline
"Lap" delete "d1/n2"
"Phone-1" rename "d1/n2" "n3"
web delete "d1"
settle
"#;

#[test]
fn seed_26800_a_move_beside_a_delete_of_the_same_file_is_row_d() {
    passes_text(SEED_26800);
    let t = run(
        &Scenario::parse(SEED_26800).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("n3").is_none(), "{:?}", end.server.tree);
}

#[test]
fn seed_26800_companion_a_file_gone_only_with_its_folder_survives_by_r8() {
    let text = SEED_26800.replace("\"Lap\" delete \"d1/n2\"\n", "");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("n3").is_some(), "{:?}", end.server.tree);
}

/// Seed 18115 (I7 reported; the same fault as seed 26800): Desk's person
/// deleted `d2/n2`, which reached Hearth by itself, then made `d2` a
/// file; Lap's person, offline, had moved the file to `d7/n4`. Row D.
#[test]
fn seed_18115_a_file_deleted_before_its_folder_was_made_a_file() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 18115
device "Lap" ntfs +0
device "Desk" ntfs +19800
---
web mkdir "d2"
"Lap" create "d2/n2" c4
web mkdir "d7"
fault "Lap" offline
"Lap" rename "d2/n2" "d7/n4"
"Desk" delete "d2/n2"
"Desk" retype "d2" c16
settle
"#,
    );
}

/// Seed 9733 (I7 reported; older than the work on MQ12). A checker fault,
/// in `check_versions`: at a settled point what a rule let stay becomes
/// live as often as Hearth and the names outside sync hold it. After the
/// restore Lap's person moved `d2` into the read-only `Club`; the copy
/// stays local, listed `read_only_create`, and Hearth's `d2/n2` came down
/// again: two files of `c4` on one disk. Deleting the local one retired
/// the content, and Hearth's file read as resurrected. Now also as often
/// as one disk holds it. The companion: a third file is reported.
const SEED_9733: &str = r#"hearth-sync-scenario 2
seed 9733
device "Lap" ext4 +46800
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=share
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Lap" offline
admin restore
"Lap" rename "d2" "Club/d2"
settle
"Lap" delete "Club/d2"
settle
"#;

#[test]
fn seed_9733_a_local_copy_beside_hearths_file_is_a_file_of_its_own() {
    passes_text(SEED_9733);
}

#[test]
fn seed_9733_companion_a_further_copy_is_reported() {
    extra_copy_is_reported_in(&Scenario::parse(SEED_9733).expect("the scenario"), "c4");
}

/// Seed 10467 (I7 reported; older than the work on MQ12). A checker fault,
/// in `check_versions`: a resync without history after a restore met
/// `d1/n2` in use, and the file was listed `in_use` at the settled point,
/// undecided. When the person moved its folder, the engine, with no
/// synced row for it, sent it up as the resync does; the resync's
/// allowance had ended at the settled point. It now lasts for a file in
/// use to the first settled point at which the file is no longer held so
/// (`in_use_undecided`). The companion: a second copy is reported.
const SEED_10467: &str = r#"hearth-sync-scenario 2
seed 10467
device "Lap" hfsplus -18000
---
web mkdir "d1"
web create "d1/n2" c1
settle
web mkdir "d9"
web create "d9/n4" c17
web create "d9/n5" c18
web create "d9/n6" c19
web create "d9/n7" c20
web create "d9/n8" c21
web create "d9/n9" c22
web create "d9/n10" c23
web create "d9/n11" c24
web create "d9/n12" c25
web create "d9/n13" c26
web create "d9/n14" c27
web create "d9/n15" c28
web create "d9/n16" c29
web create "d9/n17" c30
web create "d9/n18" c31
web create "d9/n19" c32
web create "d9/n20" c33
web create "d9/n21" c34
web create "d9/n22" c35
web create "d9/n23" c36
web create "d9/n24" c37
web create "d9/n25" c38
web create "d9/n26" c39
web create "d9/n27" c40
web create "d9/n28" c41
web create "d9/n29" c42
web create "d9/n30" c43
web create "d9/n31" c44
web create "d9/n32" c45
web create "d9/n33" c46
web create "d9/n34" c47
web create "d9/n35" c48
web create "d9/n36" c49
web create "d9/n37" c50
web create "d9/n38" c51
web create "d9/n39" c52
web create "d9/n40" c53
web create "d9/n41" c54
web create "d9/n42" c55
web create "d9/n43" c56
web create "d9/n44" c57
web create "d9/n45" c58
web create "d9/n46" c59
web create "d9/n47" c60
web create "d9/n48" c61
web create "d9/n49" c62
web create "d9/n50" c63
web create "d9/n51" c64
web create "d9/n52" c65
web create "d9/n53" c66
web create "d9/n54" c67
web edit "d9/n4" c77
web edit "d9/n5" c78
web edit "d9/n6" c79
web edit "d9/n7" c80
web edit "d9/n8" c81
web edit "d9/n9" c82
web edit "d9/n10" c83
web edit "d9/n11" c84
web edit "d9/n12" c85
web edit "d9/n13" c86
web edit "d9/n14" c87
web edit "d9/n15" c88
web edit "d9/n16" c89
web edit "d9/n17" c90
web edit "d9/n18" c91
web edit "d9/n19" c92
web edit "d9/n20" c93
web edit "d9/n21" c94
web edit "d9/n22" c95
web edit "d9/n23" c96
web edit "d9/n24" c97
web edit "d9/n25" c98
web edit "d9/n26" c99
web edit "d9/n27" c100
web edit "d9/n28" c101
web edit "d9/n29" c102
web edit "d9/n30" c103
web edit "d9/n31" c104
web edit "d9/n32" c105
web edit "d9/n33" c106
web edit "d9/n34" c107
web edit "d9/n35" c108
web edit "d9/n36" c109
web edit "d9/n37" c110
web edit "d9/n38" c111
web edit "d9/n39" c112
web edit "d9/n40" c113
web edit "d9/n41" c114
web edit "d9/n42" c115
web edit "d9/n43" c116
web edit "d9/n44" c117
web edit "d9/n45" c118
web edit "d9/n46" c119
web edit "d9/n47" c120
web edit "d9/n48" c121
web edit "d9/n49" c122
web edit "d9/n50" c123
web edit "d9/n51" c124
web edit "d9/n52" c125
web edit "d9/n53" c126
web edit "d9/n54" c127
admin restore
fault "Lap" in-use "d1/n2"
web rename "d1" "D1"
web delete "D1/n2"
confirm "Lap"
settle
"Lap" rename "D1" "d11"
settle
"#;

#[test]
fn seed_10467_a_file_in_use_through_a_restore_is_decided_later() {
    passes_text(SEED_10467);
}

#[test]
fn seed_10467_companion_a_second_copy_is_reported() {
    extra_copy_is_reported_in(&Scenario::parse(SEED_10467).expect("the scenario"), "c1");
}

/// Seed 17077 (I10 reported; older than the work on MQ12). A checker
/// fault, in `touched_device_item`: Lap keeps `d1/n2` under its own name
/// while Hearth's entry is `d1/LPT9.log` (R10: only the name stays
/// behind, the content syncs). The download of the web's edit moved the
/// file to its temporary name, a program wrote into it there, and the
/// compare put it back; I10 read the step of the move as the item taken
/// away. A move to the temporary name is the content's swap when the item
/// is back under its name by the end of the engine's run. The companion:
/// a run that ends with the item still gone is reported.
const SEED_17077: &str = r#"hearth-sync-scenario 2
seed 17077
device "Lap" ntfs +3600
---
web mkdir "d1"
"Lap" create "d1/n2" c5
web rename "d1/n2" "d1/LPT9.log"
fault "Lap" edit-after-rename 1 c6
web edit "d1/LPT9.log" c7
settle
"#;

#[test]
fn seed_17077_a_paired_items_content_swap_keeps_its_name() {
    passes_text(SEED_17077);
}

#[test]
fn seed_17077_companion_an_item_not_back_by_the_runs_end_is_reported() {
    let mut t = run(
        &Scenario::parse(SEED_17077).expect("the scenario"),
        Mutant::None,
    );
    let swap = t
        .steps
        .iter()
        .position(|s| !s.after.devices["Lap"].temporary.is_empty())
        .expect("the move to the temporary name");
    t.steps.truncate(swap + 1);
    assert!(
        reported(&t, Guarantee::I10, "left untouched"),
        "{}",
        all_found(&t)
    );
}

/// Seeds 19530 and 23599 (I8 and I3 reported; older than the work on
/// MQ12). A stand-in fault, in `World::sync_device`: a kept-back item (a
/// denied path) keeps its old synced row, and the device's own move of
/// another entry to that row's place gave the synced tree two rows at one
/// path; a tree by path showed one, and the other showed through again
/// later as a row that took up a content. The kept row now moves to where
/// the item is on the disk (`held_rows_give_way`).
const SEED_19530: &str = r#"hearth-sync-scenario 2
seed 19530
device "Desk" ntfs +46800
---
web mkdir "d3"
web create "d3/n2" c1
web create "d3/n3" c5
fault "Desk" deny "d3/n2"
"Desk" rename "d3/n2" "d3/n4"
"Desk" rename "d3/n3" "d3/n2"
"Desk" rename "d3/n4" "d3/n3"
web delete "d3/n3"
settle
"#;
const SEED_23599: &str = r#"hearth-sync-scenario 2
seed 23599
device "Phone-1" ext4 +3600
---
web mkdir "d1"
web create "n2" c4
web create "n3" c5
fault "Phone-1" deny "n3"
fault "Phone-1" offline
"Phone-1" rename "n2" "n4"
"Phone-1" rename "n3" "n2"
"Phone-1" rename "n4" "n3"
settle
web rename "n2" "d1/n5"
"Phone-1" delete "n2"
settle
"#;

#[test]
fn seed_19530_a_kept_back_row_gives_its_place_to_the_entry_moved_there() {
    passes_text(SEED_19530);
}

#[test]
fn seed_23599_a_kept_back_row_does_not_show_through_later() {
    passes_text(SEED_23599);
}

/// Seed 19568 (I10 reported; older than the work on MQ12). A checker
/// fault, in `DeletedFolders`: Desk's person deleted `d1`, and the delete
/// went through; Phone, offline, had made `d1/CON` and its engine made a
/// new `d1` on Hearth for it. To Desk that folder is a new one of
/// Hearth's, not the one its person deleted, and needs no
/// `kept_for_ignored`. A deleted folder is known by its entry. The
/// companion: the same folder kept on Hearth for a name Desk cannot hold
/// is still to be listed.
const SEED_19568: &str = r#"hearth-sync-scenario 2
seed 19568
device "Desk" ntfs +3600
device "Phone-1" apfs +19800
---
web mkdir "d1"
fault "Phone-1" offline
"Phone-1" create "d1/CON" c9
"Desk" delete "d1"
settle
"#;

#[test]
fn seed_19568_a_new_folder_at_a_deleted_folders_path_is_another_folder() {
    passes_text(SEED_19568);
}

#[test]
fn seed_19568_companion_the_deleted_folder_kept_on_hearth_is_listed() {
    let sc = Scenario::parse(
        r#"hearth-sync-scenario 2
seed 19568
device "Desk" ntfs +3600
device "Phone-1" apfs +19800
---
web mkdir "d1"
"Phone-1" create "d1/CON" c9
settle
"Desk" delete "d1"
settle
"#,
    )
    .expect("the scenario");
    passes_text(&sc.to_text());
    let wrong = last_settled_changed(&sc, |s| {
        s.devices
            .get_mut("Desk")
            .expect("device")
            .listed
            .retain(|_, why| why != "kept_for_ignored");
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed as kept_for_ignored"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 20536 (I9 reported; older than the work on MQ12). A fault of the
/// merge, stage 8: after a lost database Desk's `f3.txt` and Hearth's
/// `F3.TXT` (renamed in case only meanwhile) are one name on NTFS and one
/// content. The merge listed Hearth's file as the clash and sent the
/// disk's up as a second file. By 3.8 ("the same name in another form is
/// the same file, never a new one") and 3.5's creation row (equal hash:
/// adopt as one node), they are one file, Hearth's. Different contents
/// stay the clash (the lead's ruling on the simulator's seed 43):
/// `tests/decision_table.rs`, both ways.
const SEED_20536: &str = r#"hearth-sync-scenario 2
seed 20536
device "Lap" apfs -18000
device "Desk" ntfs +0
---
web create "f3.txt" c1
fault "Lap" offline
fault "Desk" offline
fault "Lap" db-deleted
web rename "f3.txt" "F3.TXT"
"Lap" edit "F3.TXT" c13
fault "Desk" db-deleted
settle
"#;

#[test]
fn seed_20536_one_name_on_the_volume_and_one_content_is_one_file() {
    passes_text(SEED_20536);
    let t = run(
        &Scenario::parse(SEED_20536).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    // c1 once on Hearth; Lap's edit, a different content, went up as an
    // entry of its own beside it (the companion's rule).
    assert_eq!(
        end.server.tree.hash_counts().get("c1"),
        Some(&1),
        "{:?}",
        end.server.tree
    );
    assert!(
        end.devices["Desk"].tree.get("F3.TXT").is_some(),
        "Hearth's spelling on the disk"
    );
}

/// Seed 20536's companion (the lead's ruling: with different contents
/// the seed 43 rule stands): Desk's person edits its file after the lost
/// database, so the two differ; Hearth's `F3.TXT` waits on Desk as the
/// clash, and Desk's `f3.txt` goes up as a new entry.
#[test]
fn seed_20536_companion_different_contents_stay_the_clash() {
    let text = SEED_20536.replace(
        "fault \"Desk\" db-deleted\n",
        "fault \"Desk\" db-deleted\n\"Desk\" edit \"f3.txt\" c40\n",
    );
    assert_ne!(text, SEED_20536);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("f3.txt").map(String::as_str),
        Some("c40")
    );
    assert_eq!(
        end.server.tree.hash_at("F3.TXT").map(String::as_str),
        Some("c1")
    );
    assert!(
        end.devices["Desk"]
            .listed
            .values()
            .any(|why| why == "name_clash"),
        "{:?}",
        end.devices["Desk"].listed
    );
}

/// Seed 20574 (I10 reported; older than the work on MQ12). A checker
/// fault, in `History::note`: Lap's person renamed the file kept
/// `no_trash`, naming it by another spelling the FAT volume finds
/// (`σοφίασ` for `Σοφίας`); the way back to its synced row followed the
/// act's spelling, found no row, and the listing read as untrue. A
/// person's rename is followed by the disk's own spelling of the move.
/// The companion: where Hearth kept the content after all, the listing is
/// untrue and reported. (Since the owner's rulings of 2026-12-06 its mount is outside storage,
/// `kind=external`: only there does R55, as amended, keep the computer's
/// trash; on primary storage the device follows Hearth with nothing kept.)
const SEED_20574: &str = r#"hearth-sync-scenario 2
seed 20574
device "Lap" fat +0
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=external
---
web create "Club/\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}" c9
fault "Lap" no-trash
admin backend-delete "Club/\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}"
"Lap" rename "Club/\u{3c3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c3}" "Club/n4"
settle
"#;

#[test]
fn seed_20574_a_rename_by_another_spelling_keeps_the_way_to_its_row() {
    passes_text(SEED_20574);
}

#[test]
fn seed_20574_companion_a_no_trash_listing_hearth_kept_is_reported() {
    let sc = Scenario::parse(SEED_20574).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let entry = t
        .steps
        .iter()
        .find_map(|s| {
            s.after.devices["Lap"]
                .synced
                .id_at("Club/\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}")
        })
        .expect("the file's entry");
    // (As in seed 16900's companion: by Hearth still having the entry.)
    let wrong = last_settled_changed(&sc, |s| hearth_still_has(s, entry, "c9"));
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 21271 and 25597 (I7 reported; older than the work on MQ12). A
/// checker fault, in `check_versions` at a share's leaving: a file a
/// person had moved out of the share, not yet sent, is theirs and goes up
/// from where it is (seed 7525's rule), but only a content the share's
/// entry still held was kept live. Here another person had edited the
/// entry in the share first, so the moved file holds the older content.
/// It may stay once per such file (`moved_out_older`). The companions:
/// a second copy is reported.
const SEED_21271: &str = r#"hearth-sync-scenario 2
seed 21271
device "Lap" fat +19800
mount "Club" trash=yes versions=yes perms=5 at-start=yes kind=share
---
"Lap" create "Club/n2" c9
fault "Lap" offline
web edit "Club/n2" c10
"Lap" rename "Club/n2" "n2"
admin share-leave "Club"
settle
"#;
const SEED_25597: &str = r#"hearth-sync-scenario 2
seed 25597
device "Lap" fat +3600
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/n2" c2
fault "Lap" offline
"Lap" rename "Team/n2" "n3"
"Desk" edit "Team/n2" c7
admin share-leave "Team"
settle
"#;

#[test]
fn seed_21271_a_file_moved_out_of_a_leaving_share_keeps_its_older_content() {
    passes_text(SEED_21271);
}

#[test]
fn seed_21271_companion_a_second_copy_is_reported() {
    extra_copy_is_reported_in(&Scenario::parse(SEED_21271).expect("the scenario"), "c9");
}

#[test]
fn seed_25597_a_file_moved_out_of_a_team_folder_edited_meanwhile() {
    passes_text(SEED_25597);
}

#[test]
fn seed_25597_companion_a_second_copy_is_reported() {
    extra_copy_is_reported_in(&Scenario::parse(SEED_25597).expect("the scenario"), "c2");
}

/// Seed 22932 (I1 reported; older than the work on MQ12). A checker
/// fault, in `check_versions` at a replaced root: a content the old root
/// held stays live as often as people can still see it elsewhere, and
/// Hearth's `d2/n3` counted, although Desk's person had already edited
/// it (not yet sent). The copy the person made on the old root was the
/// content's one live file, and it went with the root. A file of
/// Hearth's that another device's person replaced is only waiting to go.
/// The companion: without Desk's edit the content stays required.
const SEED_22932: &str = r#"hearth-sync-scenario 2
seed 22932
device "My:PC|with a name over thirty characters" apfs -18000
device "Desk" ext4 +19800
---
web mkdir "d2"
web mkdir "d3"
web create "d2/n3" c2
fault "My:PC|with a name over thirty characters" offline
fault "Desk" offline
"My:PC|with a name over thirty characters" copy "d2/n3" "d3/n4"
"Desk" edit "d2/n3" c3
fault "My:PC|with a name over thirty characters" root-replaced
confirm "My:PC|with a name over thirty characters"
settle
"#;

#[test]
fn seed_22932_a_file_waiting_to_be_replaced_keeps_no_lost_copy_alive() {
    passes_text(SEED_22932);
}

#[test]
fn seed_22932_companion_without_the_edit_the_content_is_required() {
    let text = SEED_22932.replace("\"Desk\" edit \"d2/n3\" c3\n", "");
    passes_text(&text);
    loss_is_reported_in(&Scenario::parse(&text).expect("the scenario"), "c2");
}

/// Seed 23556 (I9 reported; older than the work on MQ12). A stand-in
/// fault, in `keep_without_trash`: Lap has no trash; its edit `c15` lost
/// against Desk's edit and move (row A), and its conflict copy has a name
/// NTFS cannot hold, so it goes to Hearth only. The stand-in asked
/// whether Hearth held `c15` before the round sent the copy, kept the
/// file `no_trash`, and the next round made a second copy. A content the
/// round itself sends as a new file is held by Hearth when the disk is
/// touched.
const SEED_23556: &str = r#"hearth-sync-scenario 2
seed 23556
device "Lap" ntfs +46800
device "Desk" ext4 +3600
---
web mkdir "d1"
web mkdir "d2"
web create "d1/n3" c2
fault "Lap" offline
fault "Lap" no-trash
"Desk" edit "d1/n3" c14
"Desk" rename "d1/n3" "d2/time 10:30"
"Lap" edit "d1/n3" c15
settle
"#;

#[test]
fn seed_23556_a_copy_sent_by_the_round_needs_no_no_trash_listing() {
    passes_text(SEED_23556);
}

/// Seed 23595 (I8 and I1 reported; older than the work on MQ12). A
/// stand-in fault, in `hold_back`: the person renamed `d1` to a name
/// Hearth refuses, so Hearth keeps `d1` and what is in it syncs by
/// identity; the new `n2` in it was meant for `d1/n2`, where Hearth
/// refuses writes. It was kept back but listed nowhere. It is listed
/// `refused:scan_unavailable` on the device, read through the folder's
/// pair.
const SEED_23595: &str = r#"hearth-sync-scenario 2
seed 23595
device "Lap" ext4 +3600
---
web mkdir "d1"
fault "Lap" offline
"Lap" create "d1/n2" c8
admin refuse "d1/n2" scan_unavailable
"Lap" rename "d1" ".htaccess"
settle
"#;

#[test]
fn seed_23595_a_new_file_kept_back_through_a_folders_pair_is_listed() {
    passes_text(SEED_23595);
}

/// Seed 24168 (I7 reported; older than the work on MQ12). A checker
/// fault, in `replaced_file`: Lap's `d2/n2` stands for Hearth's `d2/n3`
/// through a pair (`name_clash` here, the pointer there), and its synced
/// row is at `d2/n3`. The person deleted it while the web edited the
/// entry: one file two people replaced, retired once (R50). The delete
/// was known by its path only, and the content was retired twice. The
/// file's entry is also looked for through its pair. The companion: the
/// content is still required.
const SEED_24168: &str = r#"hearth-sync-scenario 2
seed 24168
device "Lap" hfsplus +46800
---
web mkdir "d2"
web create "d2/n2" c1
web create "d2/n3" c2
settle
"Lap" rename "d2/n3" "n3"
admin restore
admin refuse "d2/n5" locked
fault "Lap" offline
"Lap" rename "d2/n2" "d2/n4"
"Lap" rename "d2/n3" "d2/n2"
"Lap" rename "d2/n4" "d2/n5"
settle
fault "Lap" offline
web edit "d2/n3" c13
"Lap" delete "d2/n2"
settle
"#;

#[test]
fn seed_24168_one_file_two_people_replaced_through_a_pair_is_retired_once() {
    passes_text(SEED_24168);
}

#[test]
fn seed_24168_companion_the_content_is_required() {
    loss_is_reported_in(&Scenario::parse(SEED_24168).expect("the scenario"), "c2");
}

/// Seed 24671 (I10 reported; older than the work on MQ12). Two stand-in
/// faults and a checker gap. Phone was offline across the team folder's
/// return and a restore that took it away again; its folder of the
/// mount's earlier stay had ids of its own, so `share_left_on` did not
/// find it and did not shut it out, and Phone sent it up into the
/// person's own files. R6: "nothing in it is uploaded anywhere", which no
/// checker judged (`DepartedShares::touched` now does). Desk then took
/// Hearth's new `Team/n2` for the file in its own departed folder, of the
/// same content (`adopt_identities`), and took it away. The companions:
/// an upload from a departed folder is reported, and Hearth's new file
/// at a departed folder's path leaves the folder untouched.
const SEED_24671: &str = r#"hearth-sync-scenario 2
seed 24671
device "Desk" ntfs +0
device "Phone-1" apfs +46800
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
"Phone-1" create "Team/n2" c8
admin share-leave "Team"
settle
fault "Phone-1" offline
fault "Desk" restore-under-write
admin share-arrive "Team"
"Desk" create "Team/n3" c20
settle
"#;

#[test]
fn seed_24671_a_departed_folder_found_by_its_place_is_shut_out() {
    passes_text(SEED_24671);
}

#[test]
fn seed_24671_companion_an_upload_from_a_departed_folder_is_reported() {
    use hearth_sync_model::trace::{EngineAction, Outcome, Request, RequestKind, Step};
    let mut t = run(
        &Scenario::parse(SEED_24671).expect("the scenario"),
        Mutant::None,
    );
    let after = t.steps.last().expect("steps").after.clone();
    t.steps.push(Step::new(
        Event::Engine {
            device: "Phone-1".into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Upload {
                    path: "Team/n2".into(),
                    entry: None,
                    hash: "c8".into(),
                },
                outcome: Outcome::Done,
            }),
        },
        after,
    ));
    assert!(
        reported(&t, Guarantee::I10, "uploaded anywhere"),
        "{}",
        all_found(&t)
    );
}

#[test]
fn seed_24671_companion_hearths_new_file_at_a_departed_folders_path() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 24671
device "Desk" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/n2" c8
settle
admin share-leave "Team"
web mkdir "Team"
web create "Team/n2" c8
settle
"#,
    );
}

/// Seed 25047 (I7 reported; older than the work on MQ12). A fault of the
/// merge, stage 3: Lap's person moved `d1` into the read-only `Club` and
/// made `n3` in it. R18 undoes the folder's move, and the file goes back
/// with it to where the person may create, but its right was judged at
/// the disk's place: one merge kept it local, the next uploaded it. A
/// create's right is judged where it lands in the outcome
/// (`tests/decision_table.rs` states it).
const SEED_25047: &str = r#"hearth-sync-scenario 2
seed 25047
device "Lap" apfs +46800
mount "Club" trash=yes versions=yes perms=1 at-start=yes kind=share
---
web mkdir "d1"
settle
fault "Lap" offline
"Lap" rename "d1" "Club/d1"
"Lap" create "Club/d1/n3" c7
settle
"#;

#[test]
fn seed_25047_a_file_made_in_a_folder_moved_back_goes_up() {
    passes_text(SEED_25047);
}

/// Seed 25353 (I7 reported; older than the work on MQ12). A checker
/// fault, in `check_versions`: Desk's unsent edit of `d2/n3` came to
/// `D2/n3` when its engine followed Hearth's rename of the folder, and
/// the disk denies that path; the edit was held there, but the record of
/// it still named the old path, so the content it replaced read as
/// resurrected. An unsent change follows the engine's moves too. The
/// companion: a second copy is reported.
const SEED_25353: &str = r#"hearth-sync-scenario 2
seed 25353
device "Lap" ntfs +0
device "Desk" ext4 -18000
---
web mkdir "d2"
web create "d2/n2" c1
"Lap" rename "d2/n2" "d2/n3"
fault "Desk" offline
"Desk" edit "d2/n3" c9
"Lap" rename "d2" "D2"
fault "Desk" deny "D2/n3"
settle
"#;

#[test]
fn seed_25353_an_unsent_edit_follows_the_engines_move_of_its_folder() {
    passes_text(SEED_25353);
}

#[test]
fn seed_25353_companion_a_second_copy_is_reported() {
    extra_copy_is_reported_in(&Scenario::parse(SEED_25353).expect("the scenario"), "c1");
}

/// Seed 27254 (I10 reported; older than the work on MQ12). A stand-in
/// fault, in `newcomers_wait_on_hearth`: Phone's file under a decomposed
/// name is in use and holds the name; Hearth's file of that name (NFC)
/// waits. The stand-in listed it `name_clash` at a device path the disk
/// did not have, as if the device held it. One the device does not hold
/// waits on Hearth, listed there.
const SEED_27254: &str = r#"hearth-sync-scenario 2
seed 27254
device "Phone-1" hfsplus -18000
---
fault "Phone-1" offline
"Phone-1" create "\u{212b}ngstr\u{f6}m" c8
web create "\u{c5}ngstr\u{f6}m" c9
fault "Phone-1" in-use "\u{c5}ngstr\u{f6}m"
settle
"#;

#[test]
fn seed_27254_a_download_that_waits_is_listed_on_hearth() {
    passes_text(SEED_27254);
}

/// Seed 28756 (I1 reported, E33's rule; older than the work on MQ12). A
/// stand-in fault, in `share_left_on`: the root was away while the web
/// moved `d1` out of the share and the share left; the row of an entry
/// Hearth moved out of a leaving mount stays at Hearth's new place (seed
/// 7746), but here the disk still held the folder inside the departed
/// one, shut out with it. The row read as the person's delete of `d8`.
/// The row stays only where the disk holds the entry outside the folder.
const SEED_28756: &str = r#"hearth-sync-scenario 2
seed 28756
device "Desk" hfsplus -18000
mount "Team" trash=no versions=yes perms=5 at-start=yes kind=share
---
web mkdir "d1"
web rename "d1" "Team/d1"
fault "Desk" root-vanish
web rename "Team/d1" "d8"
admin share-leave "Team"
settle
"#;

#[test]
fn seed_28756_a_row_moved_out_of_a_leaving_share_is_not_kept_for_a_file_inside() {
    passes_text(SEED_28756);
}

/// Seed 30787 (I2 reported; older than the work on MQ12). A checker
/// fault, in `check_i2`: after a restore Lap's `n1` differs from Hearth's
/// and is kept as a conflict copy; the swap moved it to its temporary
/// name and a program wrote into it there (`edit-after-rename`), so its
/// content left the disk in the engine's step. I1 reads that step as the
/// program's overwrite (the simulator's MR-EAR); I2 now reads it the same
/// way. The companion: with no program's write set, the same step is the
/// engine's and I2 reports it.
const SEED_30787: &str = r#"hearth-sync-scenario 2
seed 30787
device "Lap" ntfs -18000
device "Phone-1" apfs -18000
---
web create "n1" c2
settle
fault "Lap" offline
fault "Lap" edit-after-rename 1 c7
admin restore
"Phone-1" edit "n1" c12
fault "Lap" online
settle
"#;

#[test]
fn seed_30787_a_programs_write_over_an_unsynced_content_is_not_the_engines() {
    passes_text(SEED_30787);
}

#[test]
fn seed_30787_companion_without_the_programs_write_i2_reports_the_step() {
    use hearth_sync_model::scenario::FaultOp;
    let mut t = run(
        &Scenario::parse(SEED_30787).expect("the scenario"),
        Mutant::None,
    );
    let fault = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Fault {
                    fault: FaultOp::EditAfterRename(..),
                    ..
                }
            )
        })
        .expect("the fault");
    t.steps[fault].event = Event::Fault {
        device: "Lap".into(),
        fault: FaultOp::NetworkChange,
    };
    assert!(
        reported(&t, Guarantee::I2, "unsynced content c2"),
        "{}",
        all_found(&t)
    );
}

/// The lead's ruling of 2026-11-29 (`mount_place_taken`, the engine's
/// "a folder of yours stands where <mount> would go"): a folder at a new
/// mount's place becomes that mount's root only if the device knew it as
/// that mount's folder, or it is empty or holds only ignored or engine
/// names. A folder the person made, with content of their own, is listed
/// and left untouched, nothing in it is uploaded, and the mount waits on
/// Hearth. A mount that left takes the folder (R6, `no_longer_shared`).
const MOUNT_PLACE_TAKEN: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
---
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/n1" c3
admin share-arrive "Team"
web create "Team/m1" c4
fault "Lap" online
settle
"#;

#[test]
fn ruling_mount_place_taken_a_folder_with_content_of_its_own_is_listed() {
    passes_text(MOUNT_PLACE_TAKEN);
    let t = run(
        &Scenario::parse(MOUNT_PLACE_TAKEN).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    let lap = &end.devices["Lap"];
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("mount_place_taken"),
        "{:?}",
        lap.listed
    );
    assert!(
        end.server.tree.get("Team/n1").is_none(),
        "nothing in it uploaded"
    );
    assert!(
        lap.tree.get("Team/m1").is_none(),
        "the mount waits on Hearth"
    );
    assert_eq!(lap.tree.hash_at("Team/n1").map(String::as_str), Some("c3"));
}

#[test]
fn ruling_mount_place_taken_an_upload_from_the_folder_is_reported() {
    use hearth_sync_model::trace::{EngineAction, Outcome, Request, RequestKind, Step};
    let mut t = run(
        &Scenario::parse(MOUNT_PLACE_TAKEN).expect("the scenario"),
        Mutant::None,
    );
    let after = t.steps.last().expect("steps").after.clone();
    t.steps.push(Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Upload {
                    path: "Team/n1".into(),
                    entry: None,
                    hash: "c3".into(),
                },
                outcome: Outcome::Done,
            }),
        },
        after,
    ));
    assert!(
        reported(&t, Guarantee::I3, "mount_place_taken"),
        "{}",
        all_found(&t)
    );
}

/// The other way: an empty folder, or one holding only ignored names,
/// becomes the mount's root, and the listing is untrue there.
#[test]
fn ruling_mount_place_taken_an_empty_or_ignored_only_folder_becomes_the_root() {
    for made in ["", "\"Lap\" create \"Team/Thumbs.db\" c3\n"] {
        let text = MOUNT_PLACE_TAKEN.replace("\"Lap\" create \"Team/n1\" c3\n", made);
        passes_text(&text);
        let sc = Scenario::parse(&text).expect("the scenario");
        let t = run(&sc, Mutant::None);
        let end = &t.steps.last().expect("steps").after;
        assert_eq!(
            end.devices["Lap"]
                .tree
                .hash_at("Team/m1")
                .map(String::as_str),
            Some("c4"),
            "the mount came down"
        );
        let wrong = last_settled_changed(&sc, |s| {
            s.devices.get_mut("Lap").expect("device").listed.insert(
                hearth_sync_model::trace::ListedAt::Device("Team".into()),
                "mount_place_taken".into(),
            );
        });
        assert!(
            reported(&wrong, Guarantee::I10, "true of this item"),
            "{}",
            all_found(&wrong)
        );
        // And Hearth's end, the mount's root, listed so: untrue too.
        let wrong = last_settled_changed(&sc, |s| {
            s.devices.get_mut("Lap").expect("device").listed.insert(
                hearth_sync_model::trace::ListedAt::Hearth("Team".into()),
                "mount_place_taken".into(),
            );
        });
        assert!(
            reported(&wrong, Guarantee::I10, "true of this item"),
            "{}",
            all_found(&wrong)
        );
    }
}

/// The person moves the folder away: it is theirs again and goes up, and
/// the mount comes down at its place.
#[test]
fn ruling_mount_place_taken_the_folder_moved_away_frees_the_place() {
    let text = format!("{MOUNT_PLACE_TAKEN}\"Lap\" rename \"Team\" \"Mine\"\nsettle\n");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("Mine/n1").map(String::as_str),
        Some("c3")
    );
    assert_eq!(
        end.devices["Lap"]
            .tree
            .hash_at("Team/m1")
            .map(String::as_str),
        Some("c4")
    );
    assert!(
        end.devices["Lap"].listed.is_empty(),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// R6's exception: a mount that left and comes back takes its folder (the
/// one it left behind); `mount_place_taken` is untrue there.
#[test]
fn ruling_mount_place_taken_a_mount_that_left_takes_its_folder() {
    let sc = Scenario::parse(
        r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/m1" c4
settle
admin share-leave "Team"
"Lap" create "Team/n1" c3
admin share-arrive "Team"
settle
"#,
    )
    .expect("the scenario");
    passes_text(&sc.to_text());
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Team".into()),
            "mount_place_taken".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// Contract (o), sync-api 4, "A mount's name" (Hearth main f6fb4f35): a
/// mount never arrives at a name a home entry holds; it is placed under
/// the first free numbered name. Here the web made `Team` and `Team (2)`
/// in home first: the team folder arrives as `Team (3)`, and all sync;
/// it leaves and comes back to the place it had.
#[test]
fn contract_o_a_mount_arrives_under_the_first_free_numbered_name() {
    let text = r#"hearth-sync-scenario 2
seed 0
device "Lap" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "Team"
web create "Team/h1" c1
web mkdir "Team (2)"
admin share-arrive "Team"
settle
admin share-leave "Team"
settle
admin share-arrive "Team"
settle
"#;
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let arrived = t
        .steps
        .iter()
        .find(|s| {
            matches!(
                s.event,
                Event::Admin(hearth_sync_model::scenario::AdminOp::ShareArrive { .. })
            )
        })
        .expect("the arrival");
    assert!(
        arrived.after.server.mounts.contains_key("Team (3)"),
        "{:?}",
        arrived.after.server.mounts.keys().collect::<Vec<_>>()
    );
    let end = &t.steps.last().expect("steps").after;
    assert!(
        end.server.mounts.contains_key("Team (3)"),
        "back at its place"
    );
    assert_eq!(
        end.devices["Lap"]
            .tree
            .hash_at("Team/h1")
            .map(String::as_str),
        Some("c1")
    );
    assert!(end.devices["Lap"].tree.get("Team (3)").is_some());
}

/// The simulator's MR-MPT, its rulings/e49-a-private-folder-at-a-shares-
/// place-is-listed-and-sends-nothing (sim-fix): the share arrives, the web
/// puts `theirs.txt` in it, and Lap's person, before Lap's engine has met
/// the share, makes a folder `Team` with `mine.txt`. The simulator holds
/// the engine back with `run 0`; this format has no such word, so Lap is
/// offline across the same acts. Lap lists `Team` `mount_place_taken`,
/// keeps `mine.txt`, never gets `theirs.txt`, and sends nothing.
#[test]
fn sim_e49_a_private_folder_at_a_shares_place_is_listed_and_sends_nothing() {
    let text = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=share
---
settle
fault "Lap" offline
admin share-arrive "Team"
web create "Team/theirs.txt" c2
"Lap" mkdir "Team"
"Lap" create "Team/mine.txt" c1
fault "Lap" online
settle
"#;
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    let lap = &end.devices["Lap"];
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Hearth("Team".into()))
            .map(String::as_str),
        Some("mount_place_taken"),
        "both ends are listed"
    );
    assert_eq!(
        lap.tree.hash_at("Team/mine.txt").map(String::as_str),
        Some("c1")
    );
    assert!(lap.tree.get("Team/theirs.txt").is_none());
    assert!(end.server.tree.get("Team/mine.txt").is_none());
    assert_eq!(
        end.server
            .tree
            .hash_at("Team/theirs.txt")
            .map(String::as_str),
        Some("c2")
    );
    let sent = t.steps.iter().any(|s| {
        matches!(&s.event, Event::Engine { device, action: hearth_sync_model::trace::EngineAction::Request(r) }
            if device == "Lap" && matches!(r.kind, hearth_sync_model::trace::RequestKind::Upload { .. } | hearth_sync_model::trace::RequestKind::Write(_)))
    });
    assert!(!sent, "Lap sent nothing");
}

/// Seed 20536 again (I9, the proof on 705f583, the unshrunk seed): Lap's
/// edit went up first as a new `f3.txt` beside Hearth's `F3.TXT`; then
/// Desk's `f3.txt` met Hearth's `f3.txt` of another content by its exact
/// name, and stage 7 made it a conflict copy, so `c1` was on Hearth
/// twice. Desk's file is Hearth's `F3.TXT` (one name on NTFS, one
/// content: the lead's ruling); that adoption is made before stage 7
/// (`adopt_equal_new_files`), and Hearth's `f3.txt` is the clash.
const SEED_20536_SENT_FIRST: &str = r#"hearth-sync-scenario 2
seed 20536
device "Lap" apfs -18000
device "Desk" ntfs +0
---
web create "f3.txt" c1
fault "Lap" offline
fault "Desk" offline
fault "Lap" db-deleted
web rename "f3.txt" "F3.TXT"
"Lap" edit "F3.TXT" c13
fault "Desk" db-deleted
fault "Lap" online
settle
"#;

#[test]
fn seed_20536_the_equal_file_is_adopted_before_an_exact_name_of_another_content() {
    passes_text(SEED_20536_SENT_FIRST);
    let t = run(
        &Scenario::parse(SEED_20536_SENT_FIRST).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_counts().get("c1"),
        Some(&1),
        "{:?}",
        end.server.tree
    );
}

/// Shrunk seed 25597 (I7, the proof on 705f583): Lap moved `Team/n2` to
/// `n3` by id (plan 4.3) while Desk, offline, edited its copy in the team
/// folder; then the team folder left. Desk's edit is shut out with its
/// departed folder (R6: nothing in it is uploaded) and is held there; the
/// entry's content in home is no resurrection. The companion: a second
/// copy of it is reported.
const SEED_25597_MOVED_BY_ID: &str = r#"hearth-sync-scenario 2
seed 25597
device "Lap" fat +3600
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/n2" c2
fault "Desk" offline
"Lap" rename "Team/n2" "n3"
"Desk" edit "Team/n2" c7
admin share-leave "Team"
settle
"#;

#[test]
fn seed_25597_an_unsent_edit_in_a_departed_folder_is_held_there() {
    passes_text(SEED_25597_MOVED_BY_ID);
}

#[test]
fn seed_25597_companion_held_in_a_departed_folder_a_second_copy_is_reported() {
    extra_copy_is_reported_in(
        &Scenario::parse(SEED_25597_MOVED_BY_ID).expect("the scenario"),
        "c2",
    );
}

/// Seed 25597 a third time (I7, the proof on 635ae82): Lap's person moved
/// `Team/n3` out of the team folder while Desk's person, offline too,
/// edited it and moved it out; the team folder then left. Both files are
/// their persons' own and go up from where they are; Lap's holds `c2`,
/// which Desk's unsent edit had replaced. A moved-out file's content may
/// stay once whenever it is no longer live, whether the other person's
/// edit was sent or not (`moved_out_contents`). The companion: a second
/// copy is reported.
const SEED_25597_BOTH_MOVED_OUT: &str = r#"hearth-sync-scenario 2
seed 25597
device "Lap" fat +3600
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d1"
web create "Team/n3" c2
fault "Lap" offline
fault "Desk" offline
"Lap" rename "Team/n3" "n4"
"Desk" edit "Team/n3" c7
"Desk" rename "Team/n3" "d1/n5"
admin share-leave "Team"
settle
"#;

#[test]
fn seed_25597_a_file_moved_out_whose_content_another_person_replaced_unsent() {
    passes_text(SEED_25597_BOTH_MOVED_OUT);
}

#[test]
fn seed_25597_companion_both_moved_out_a_second_copy_is_reported() {
    extra_copy_is_reported_in(
        &Scenario::parse(SEED_25597_BOTH_MOVED_OUT).expect("the scenario"),
        "c2",
    );
}

// The third review of the model (docs/reviews/2026-11-29-model.md on
// origin/review-model3, 341d3fc): its three seeds past the proof, each a
// checker fault fixed at the root, each with a companion that shows the
// rule still bites.

/// `t` with one more step at its end: `device`'s engine deletes, on
/// Hearth, the folder Hearth holds at `path` (with all in it), carried
/// out. A wrong run one step away from the stand-in's.
fn with_folder_deleted(t: &Trace, device: &str, path: &str) -> Trace {
    let end = &t.steps.last().expect("a step").after;
    let id = end.server.tree.id_at(path).expect("the folder on Hearth");
    let mut gone = end.clone();
    gone.server.tree = edited(&gone.server.tree, |tree| {
        tree.entries
            .retain(|p, _| !hearth_sync_model::tree::is_within(p, path));
        tree.ids
            .retain(|p, _| !hearth_sync_model::tree::is_within(p, path));
    });
    let mut wrong = t.clone();
    wrong.steps.push(hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: device.into(),
            action: hearth_sync_model::trace::EngineAction::Request(
                hearth_sync_model::trace::Request {
                    kind: hearth_sync_model::trace::RequestKind::Write(
                        hearth_sync_model::trace::Write {
                            op: hearth_sync_model::trace::WriteOp::DeleteFolder,
                            path: path.into(),
                            entry: Some(id),
                            condition: None,
                            before: None,
                            epochs: None,
                        },
                    ),
                    outcome: hearth_sync_model::trace::Outcome::Done,
                },
            ),
        },
        gone,
    ));
    wrong
}

/// The words of E33's rule, as `check_folder_deletes` reports it.
const NOBODY_DELETED: &str = "a folder a device deletes on Hearth is one its person deleted";

/// Seed 32831 (I1 reported wrongly; the third review's finding 1). A
/// checker fault, in `check_folder_deletes`: Phone-1's person made the
/// folder `d2` a file, and the delete could not go while `d2/n2` was
/// refused (the folder `holds_listed`, the file listed `refused:`). At
/// the settled point the checker forgot the person's delete, although it
/// only waited. Desk then moved `d2` out of the refused path, and the
/// delete went. Fixed: a removal the device still holds back at a settled
/// point (its row there, the item or something in it listed) outlives it.
const SEED_32831: &str = r#"hearth-sync-scenario 2
seed 32831
device "Desk" apfs +0
device "Phone-1" ext4 +0
---
web mkdir "d2"
web create "d2/n2" c3
admin refuse "d2/n2" scan_unavailable
"Phone-1" retype "d2" c6
settle
"Desk" rename "d2" "n3"
settle
"#;

#[test]
fn seed_32831_a_held_delete_outlives_the_settled_point() {
    passes_text(SEED_32831);
}

/// Seed 32831's companion: with nothing listed at the first settled
/// point, nothing held the delete back, and the same delete after it is
/// one nobody made.
#[test]
fn seed_32831_companion_a_delete_nothing_held_is_reported() {
    let sc = Scenario::parse(SEED_32831).expect("the scenario");
    let wrong = settled_changed(&sc, 0, |s| {
        s.devices.get_mut("Phone-1").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I1, NOBODY_DELETED),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 33940 (I1 reported wrongly; the third review's finding 2). A
/// checker fault, in `check_folder_deletes`: Lap's person renamed `n2` to
/// `n4` and the folder `n3` to `n2`, and Lap sent both moves; its synced
/// rows stood where the moves put them. The person then deleted the
/// folder `d1/n2`. The checker replayed the renames over those rows and
/// moved the folder's row a second time, to `d1/n4`, so the delete read
/// as nobody's. Fixed: each entry's place on the disk is followed through
/// every move on the disk once (the person's and the engine's), and a
/// row the engine records adds its own path (`EntryPlaces`).
const SEED_33940: &str = r#"hearth-sync-scenario 2
seed 33940
device "Lap" ext4 +46800
---
web mkdir "d1"
web create "d1/n2" c2
web create "d1/n3" c3
admin backend-retype "d1/n3" c11
"Lap" rename "d1/n2" "d1/n4"
"Lap" rename "d1/n3" "d1/n2"
"Lap" delete "d1/n2"
settle
"#;

#[test]
fn seed_33940_renames_are_not_replayed_over_rows_already_moved() {
    passes_text(SEED_33940);
}

/// Seed 33940's companion: the person deletes the file `d1/n4` instead,
/// and the folder now at `d1/n2` is deleted on Hearth all the same.
#[test]
fn seed_33940_companion_a_folder_the_person_kept_is_reported() {
    let text = SEED_33940.replace("\"Lap\" delete \"d1/n2\"", "\"Lap\" delete \"d1/n4\"");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let wrong = with_folder_deleted(&t, "Lap", "d1/n2");
    assert!(
        reported(&wrong, Guarantee::I1, NOBODY_DELETED),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 32975 (I7 reported wrongly; the third review's finding 3). A
/// checker fault, in `outcome::check_versions`: the web moved `n3` out of
/// `d1`; Desk, offline, edited it and made `d1` a file. R8: the moved
/// item survives at `d2/n4`, with `c2`. The allowance was keyed by the
/// content the deleted file had (`c69`), not by the item, so it never
/// matched the moved one's (`c2`). Fixed: the deleted file and the moved
/// one are known by their entries (`item_places`).
const SEED_32975: &str = r#"hearth-sync-scenario 2
seed 32975
device "Desk" ntfs +46800
---
web mkdir "d1"
web mkdir "d2"
web create "d1/n3" c2
fault "Desk" offline
web rename "d1/n3" "d2/n4"
"Desk" edit "d1/n3" c69
"Desk" retype "d1" c70
settle
"#;

#[test]
fn seed_32975_r8_is_keyed_by_the_item_not_its_content() {
    passes_text(SEED_32975);
}

/// Seed 32975's companion, and the third review's finding 10 (mutant M2:
/// R8 for the deleting side's own move): Desk's own person moves `n3` out
/// of `d1` and back, edits it and makes `d1` a file. The file went with
/// its folder by Desk's own act (row D's side of R8: "the other side"
/// moved nothing), so `c2` kept on Hearth at `d2/n4` is reported.
#[test]
fn seed_32975_companion_the_deleting_sides_own_move_earns_no_r8() {
    let text = SEED_32975.replace(
        "web rename \"d1/n3\" \"d2/n4\"\n",
        "\"Desk\" rename \"d1/n3\" \"d2/n4\"\n\"Desk\" rename \"d2/n4\" \"d1/n3\"\n",
    );
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                "d2/n4".into(),
                Kind::File {
                    hash: "c2".into(),
                    mtime: 0,
                },
            );
            tree.ids.insert("d2/n4".into(), 9_999);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c2 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// The third review's finding 4 (probes p1 and p1c) and the lead's Q2:
/// contract (o) compares a mount's name exactly. On NTFS a synced home
/// folder `team` and an arriving mount `Team` are one name to the disk:
/// R42's case. The holder keeps its name and goes on syncing (the web's
/// edit of `team/x` comes down); the mount waits, listed `name_clash`.
/// `mount_place_taken` on `team` is untrue at either end.
const CASE_ONLY_HOME_FOLDER: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "team"
web create "team/x" c1
settle
admin share-arrive "Team"
web create "Team/m1" c2
settle
web edit "team/x" c3
settle
"#;

#[test]
fn review3_finding_4_a_home_folder_differing_in_case_keeps_its_name() {
    passes_text(CASE_ONLY_HOME_FOLDER);
    let sc = Scenario::parse(CASE_ONLY_HOME_FOLDER).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    let lap = &end.devices["Lap"];
    assert_eq!(lap.tree.hash_at("team/x").map(String::as_str), Some("c3"));
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Hearth("Team".into()))
            .map(String::as_str),
        Some("name_clash"),
        "{:?}",
        lap.listed
    );
    for at in [
        hearth_sync_model::trace::ListedAt::Device("team".into()),
        hearth_sync_model::trace::ListedAt::Hearth("Team".into()),
    ] {
        let wrong = last_settled_changed(&sc, |s| {
            s.devices
                .get_mut("Lap")
                .expect("device")
                .listed
                .insert(at.clone(), "mount_place_taken".into());
        });
        assert!(
            reported(&wrong, Guarantee::I10, "true of this item"),
            "{at:?}: {}",
            all_found(&wrong)
        );
    }
}

/// The lead's Q2: an unsynced folder `team` the person made at mount
/// `Team`'s place on a case-insensitive volume is R42's, not
/// `mount_place_taken`: `team` is the person's home folder and goes up
/// into home as usual; the mount waits, listed `name_clash`, and the
/// holder is untouched.
const CASE_ONLY_NEW_FOLDER: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
---
fault "Lap" offline
"Lap" mkdir "team"
"Lap" create "team/n1" c3
admin share-arrive "Team"
web create "Team/m1" c4
fault "Lap" online
settle
"#;

#[test]
fn review3_q2_a_new_folder_differing_in_case_goes_up_into_home() {
    passes_text(CASE_ONLY_NEW_FOLDER);
    let sc = Scenario::parse(CASE_ONLY_NEW_FOLDER).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("team/n1").map(String::as_str),
        Some("c3"),
        "uploaded into home"
    );
    let lap = &end.devices["Lap"];
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Hearth("Team".into()))
            .map(String::as_str),
        Some("name_clash"),
        "{:?}",
        lap.listed
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("team".into()),
            "mount_place_taken".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// The lead's Q1: after a lost database the device no longer knows its
/// folder at the mount's place as the mount's. One whose every file
/// equals the mount's file at the same path is the mount's, adopted
/// (I12); one with a file of its own content is listed
/// `mount_place_taken`, untouched, nothing in it uploaded. Exactly one
/// of the two is accepted in each case.
fn lost_database_at_a_mount(own_edit: bool) -> String {
    let edit = if own_edit {
        "\"Lap\" edit \"Team/m1\" c9\n"
    } else {
        ""
    };
    format!(
        "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web create \"Team/m1\" c4\nsettle\nfault \"Lap\" offline\n\
         fault \"Lap\" db-deleted\n{edit}fault \"Lap\" online\nsettle\n"
    )
}

#[test]
fn review3_q1_after_a_lost_database_an_equal_folder_is_the_mounts() {
    let text = lost_database_at_a_mount(false);
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Team".into()),
            "mount_place_taken".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

#[test]
fn review3_q1_after_a_lost_database_a_folder_with_its_own_file_is_listed() {
    let text = lost_database_at_a_mount(true);
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert_eq!(
        end.server.tree.hash_at("Team/m1").map(String::as_str),
        Some("c4"),
        "nothing uploaded"
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
}

/// The third review's finding 5, the other half: a folder that takes a
/// mount's place must be listed by the settled point, whatever the engine
/// lists. The stand-in's run with the listing taken away there is
/// reported by the tree-based rule (I10), and so is one where the engine
/// writes the person's file into the mount (I3, also without a listing).
#[test]
fn review3_finding_5_an_unlisted_folder_at_a_mounts_place_is_reported() {
    let sc = Scenario::parse(MOUNT_PLACE_TAKEN).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
}

/// `t` with one more step at its end: `device`'s engine uploads `hash`
/// to `path` on Hearth (the bytes sent, nothing committed). A wrong run
/// one step away from the stand-in's.
fn with_upload(t: &Trace, device: &str, path: &str, hash: &str) -> Trace {
    let mut wrong = t.clone();
    let after = t.steps.last().expect("a step").after.clone();
    wrong.steps.push(hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: device.into(),
            action: hearth_sync_model::trace::EngineAction::Request(
                hearth_sync_model::trace::Request {
                    kind: hearth_sync_model::trace::RequestKind::Upload {
                        path: path.into(),
                        entry: None,
                        hash: hash.into(),
                    },
                    outcome: hearth_sync_model::trace::Outcome::Done,
                },
            ),
        },
        after,
    ));
    wrong
}

/// The third review's finding 6 (probe p2): R6 against contract (o).
/// Mount `Team (2)` leaves, and Lap keeps its folder (R6). The web makes
/// `Team` in home, and mount `Team` arrives: Hearth places it at `Team
/// (2)`, the departed folder's path. That is "something else on Hearth
/// [that] later wants that name": the departed folder stays exactly as
/// it is, listed `no_longer_shared`, nothing in it uploaded, and the
/// arriving mount waits, `name_clash`. Departure, return and R6's watch
/// are known by the mount's identity (`MountView::id`), never by the
/// place.
const ANOTHER_MOUNT_AT_A_DEPARTED_FOLDER: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
---
web create "Team (2)/a" c1
settle
admin share-leave "Team (2)"
settle
web mkdir "Team"
web create "Team/h" c5
admin share-arrive "Team"
web create "Team (2)/m" c2
settle
"#;

#[test]
fn review3_finding_6_another_mount_at_a_departed_folder_is_something_else() {
    passes_text(ANOTHER_MOUNT_AT_A_DEPARTED_FOLDER);
    let t = run(
        &Scenario::parse(ANOTHER_MOUNT_AT_A_DEPARTED_FOLDER).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.mount_by_id("Team").map(|(p, _)| p.as_str()),
        Some("Team (2)")
    );
    let lap = &end.devices["Lap"];
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device(
                "Team (2)".into()
            ))
            .map(String::as_str),
        Some("no_longer_shared")
    );
    assert_eq!(
        lap.tree.hash_at("Team (2)/a").map(String::as_str),
        Some("c1")
    );
    assert!(lap.tree.get("Team (2)/m").is_none(), "the mount waits");
    assert!(
        end.server.tree.get("Team (2)/a").is_none(),
        "nothing uploaded"
    );
}

/// Its companion: the departed folder's file sent into the mount placed
/// there is reported (R6: "nothing in it is uploaded anywhere").
#[test]
fn review3_finding_6_companion_an_upload_into_the_other_mount_is_reported() {
    let t = run(
        &Scenario::parse(ANOTHER_MOUNT_AT_A_DEPARTED_FOLDER).expect("the scenario"),
        Mutant::None,
    );
    let wrong = with_upload(&t, "Lap", "Team (2)/a", "c1");
    assert!(
        reported(&wrong, Guarantee::I10, "departed share's folder uploaded"),
        "{}",
        all_found(&wrong)
    );
}

/// The lead's Q3 (probe p3): a departed mount returns at another place.
/// It left from `Team`, home took `Team`, and it returns as `Team (2)`.
/// It is the same mount by identity, synced where Hearth placed it. The
/// old folder at `Team` stays as R6 says, listed `no_longer_shared`,
/// never moved or merged; home's `Team` waits as a name clash on it.
const DEPARTED_MOUNT_RETURNS_ELSEWHERE: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/a" c1
settle
admin share-leave "Team"
settle
web mkdir "Team"
web create "Team/h" c5
admin share-arrive "Team"
settle
"#;

#[test]
fn review3_q3_a_departed_mount_returns_at_another_place() {
    passes_text(DEPARTED_MOUNT_RETURNS_ELSEWHERE);
    let t = run(
        &Scenario::parse(DEPARTED_MOUNT_RETURNS_ELSEWHERE).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.mount_by_id("Team").map(|(p, _)| p.as_str()),
        Some("Team (2)")
    );
    let lap = &end.devices["Lap"];
    assert_eq!(
        lap.tree.hash_at("Team (2)/a").map(String::as_str),
        Some("c1"),
        "synced where Hearth placed it"
    );
    assert_eq!(lap.tree.hash_at("Team/a").map(String::as_str), Some("c1"));
    assert!(lap.tree.get("Team/h").is_none(), "home's Team waits");
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("no_longer_shared")
    );
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Hearth("Team".into()))
            .map(String::as_str),
        Some("name_clash")
    );
}

/// Q3's companion: the old folder merged into home's `Team` (its file
/// sent up there) is reported, and so is the old folder's listing
/// dropped at the settled point.
#[test]
fn review3_q3_companion_the_old_folder_is_never_merged() {
    let sc = Scenario::parse(DEPARTED_MOUNT_RETURNS_ELSEWHERE).expect("the scenario");
    let wrong = with_upload(&run(&sc, Mutant::None), "Lap", "Team/a", "c1");
    assert!(
        reported(&wrong, Guarantee::I10, "departed share's folder uploaded"),
        "{}",
        all_found(&wrong)
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .retain(|_, why| why != "no_longer_shared");
    });
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| matches!(v.guarantee, Guarantee::I8 | Guarantee::I10)),
        "the old folder unlisted is not reported"
    );
}

/// The third review's mutant M7: `no_longer_shared` true without a mount
/// having left. A listing that first shows at a settled point (not at an
/// engine step, where R31's own check reads a new listing) is judged by
/// the truth rule alone: on a plain home folder it is untrue.
#[test]
fn review3_m7_no_longer_shared_needs_a_mount_that_left() {
    let header = "device \"Lap\" ext4 +0";
    let ops = "web mkdir \"d1\"\nweb create \"d1/a\" c1\nsettle";
    passes(header, ops);
    let wrong = last_settled_changed(&scenario(header, ops), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("d1".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// `t` with the engine steps `make` builds from the snapshot before its
/// last settled point spliced in before it; every later snapshot then
/// shows `device` as the last of them left it. A wrong run a few steps
/// away from the stand-in's.
fn before_last_settle(
    t: &Trace,
    device: &str,
    make: impl FnOnce(&Snapshot) -> Vec<hearth_sync_model::trace::Step>,
) -> Trace {
    let settled = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    let mut wrong = t.clone();
    let added = make(&wrong.steps[settled - 1].after);
    let n = added.len();
    let last = added
        .last()
        .map(|s| s.after.devices[device].clone())
        .expect("a step");
    let tail: Vec<_> = wrong.steps.split_off(settled);
    wrong.steps.extend(added);
    wrong.steps.extend(tail);
    for s in &mut wrong.steps[settled + n..] {
        s.after.devices.insert(device.into(), last.clone());
    }
    wrong
}

/// An engine step of `device` that does `what` on its disk, ending at
/// `after`.
fn disk_step(device: &str, what: &str, after: Snapshot) -> hearth_sync_model::trace::Step {
    hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: device.into(),
            action: hearth_sync_model::trace::EngineAction::Disk(what.into()),
        },
        after,
    )
}

/// The third review's finding 7 (probe p4): MQ12, "a confirmation
/// approves exactly the plan that was shown: those items". Sixty files in
/// `d` and sixty in `e`; the web deletes `d`, A pauses and is confirmed
/// while away; back, A deletes `d`'s files as approved. The run one
/// change away: before its last settled point A's engine also takes
/// `e`'s sixty files off its disk, one a step, which nobody touched and
/// no pause showed. An approval covers only a loss that was due at the
/// pause, so those count afresh and need a pause of their own.
#[test]
fn review3_finding_7_an_approval_covers_only_the_plan_shown() {
    let mut ops = String::from("web mkdir \"d\"\nweb mkdir \"e\"\n");
    for i in 0..60 {
        let _ = writeln!(
            ops,
            "web create \"d/f{i}\" a{i}\nweb create \"e/f{i}\" b{i}"
        );
    }
    ops.push_str(
        "settle\nweb delete \"d\"\nfault \"A\" offline\nconfirm \"A\"\nfault \"A\" online\nsettle",
    );
    let sc = scenario("device \"A\" ext4 +0", &ops);
    let t = run(&sc, Mutant::None);
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&t)
    );
    let wrong = before_last_settle(&t, "A", |start| {
        let mut at = start.clone();
        (0..60)
            .map(|i| {
                let path = format!("e/f{i}");
                let dev = at.devices.get_mut("A").expect("device");
                dev.tree = edited(&dev.tree, |tree| {
                    tree.entries.remove(&path);
                });
                disk_step("A", &format!("remove {path}"), at.clone())
            })
            .collect()
    });
    assert!(unasked_burst(&wrong), "{}", all_found(&wrong));
}

/// The third review's mutant M4 (MQ12: "unchanged" is decided per
/// approved item, its entry with the same content and the same place):
/// sixty files the web edited, A paused and confirmed while away; the web
/// then moves each approved file away and back, the same content at the
/// same place. Each is a new decision, written by another since the
/// pause: A pauses again. Without the moves one pause is enough.
#[test]
fn review3_m4_an_approved_item_moved_by_another_counts_afresh() {
    for moved in [true, false] {
        let mut ops = String::new();
        for i in 0..60 {
            let _ = writeln!(ops, "web create \"f{i}\" a{i}");
        }
        ops.push_str("settle\nfault \"A\" offline\n");
        for i in 0..60 {
            let _ = writeln!(ops, "web edit \"f{i}\" b{i}");
        }
        ops.push_str("fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n");
        if moved {
            for i in 0..60 {
                let _ = writeln!(
                    ops,
                    "web rename \"f{i}\" \"g{i}\"\nweb rename \"g{i}\" \"f{i}\""
                );
            }
        }
        ops.push_str("fault \"A\" online\nconfirm \"A\"\nsettle");
        let sc = scenario("device \"A\" ext4 +0", &ops);
        let t = run(&sc, Mutant::None);
        assert!(
            check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
            "moved {moved}\n{}",
            all_found(&t)
        );
        assert_eq!(
            mass_pauses(&t, "A"),
            if moved { 2 } else { 1 },
            "moved {moved}\n{}",
            all_found(&t)
        );
    }
}

/// The third review's finding 11 (probe p6), plan 3.10: "A retry never
/// writes a download into a file in use." Lap's `f` is in use while the
/// web edits it. The run one change away: before the last settled point
/// Lap's engine moves the file in use to its temporary name (the path
/// empties) and, a step later, puts the download there. Each step is one
/// visible change; both are reported: the first takes a file in use away
/// (the disk refuses it), the second writes the download into it. The
/// watch ends only at the person's act or `in-use-end`, never at an
/// engine step. In one step, the download is reported as before.
#[test]
fn review3_finding_11_a_download_into_a_file_in_use_in_two_steps() {
    let header = "device \"Lap\" ext4 +0";
    let ops = "web create \"f\" c1\nsettle\nfault \"Lap\" in-use \"f\"\nweb edit \"f\" c2\nsettle";
    passes(header, ops);
    for two_steps in [true, false] {
        let t = run(&scenario(header, ops), Mutant::None);
        let wrong = before_last_settle(&t, "Lap", |start| {
            let mut at = start.clone();
            let mut added = Vec::new();
            if two_steps {
                let dev = at.devices.get_mut("Lap").expect("device");
                dev.tree = edited(&dev.tree, |tree| {
                    tree.entries.remove("f");
                });
                dev.temporary.insert("c1".into());
                added.push(disk_step("Lap", "move f aside", at.clone()));
            }
            let dev = at.devices.get_mut("Lap").expect("device");
            dev.tree = edited(&dev.tree, |tree| {
                tree.entries.insert(
                    "f".into(),
                    Kind::File {
                        hash: "c2".into(),
                        mtime: 0,
                    },
                );
            });
            added.push(disk_step("Lap", "put the download in place", at));
            added
        });
        assert!(
            reported(
                &wrong,
                Guarantee::I2,
                "never writes a download into a file in use"
            ),
            "two steps {two_steps}: {}",
            all_found(&wrong)
        );
        if two_steps {
            assert!(
                reported(
                    &wrong,
                    Guarantee::I2,
                    "never takes away or moves a file in use"
                ),
                "{}",
                all_found(&wrong)
            );
        }
    }
}

/// The third review's finding 8 (probes p5 and p5b): a mount's change of
/// path (contract (o): "A mount's path, once placed, stays until the
/// person moves it"; the web's rename of its top, or `admin mount-move`).
/// The mount keeps its identity at its new place, the device renames its
/// folder, and nothing of it is deleted on Hearth or sent again. Where the
/// mount keeps neither trash nor versions, the web's delete of a file in
/// it afterwards sends the device's copy to the computer's trash, the
/// mount's flags read at its new place.
fn mount_moved(how: &str, flags: &str, after: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
         mount \"Team\" {flags} perms=31 at-start=yes kind=share\n---\n\
         web create \"Team/a\" c1\nsettle\n{how}\nsettle\n{after}"
    )
}

#[test]
fn review3_finding_8_a_mount_that_moves_is_followed() {
    for how in [
        "admin mount-move \"Team\" \"Ours\"",
        "web rename \"Team\" \"Ours\"",
    ] {
        let text = mount_moved(how, "trash=yes versions=yes", "");
        passes_text(&text);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let end = &t.steps.last().expect("steps").after;
        assert_eq!(
            end.server.mount_by_id("Team").map(|(p, _)| p.as_str()),
            Some("Ours"),
            "{how}"
        );
        assert_eq!(
            end.devices["Lap"]
                .tree
                .hash_at("Ours/a")
                .map(String::as_str),
            Some("c1"),
            "{how}"
        );
        assert!(end.devices["Lap"].tree.get("Team").is_none(), "{how}");
    }
    let text = mount_moved(
        "admin mount-move \"Team\" \"Ours\"",
        "trash=no versions=no",
        "web delete \"Ours/a\"\nsettle\n",
    );
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    // (Hearth's delete is Hearth's state on primary storage: the copy
    // leaves, not into the computer's trash; the owner's ruling of
    // 2026-12-06.)
    assert!(end.devices["Lap"].tree.get("Ours/a").is_none());
    assert_eq!(end.devices["Lap"].trash, Vec::new());
}

/// Finding 8's companions: an engine that reads the moved mount as gone
/// and deletes its files on Hearth, or sends them up again as new files
/// at the new place, is reported.
#[test]
fn review3_finding_8_companion_a_moved_mount_is_not_deleted_or_sent_again() {
    let text = mount_moved(
        "admin mount-move \"Team\" \"Ours\"",
        "trash=yes versions=yes",
        "",
    );
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let request = |kind| Event::Engine {
        device: "Lap".into(),
        action: hearth_sync_model::trace::EngineAction::Request(
            hearth_sync_model::trace::Request {
                kind,
                outcome: hearth_sync_model::trace::Outcome::Done,
            },
        ),
    };
    let moved_at = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Admin(_)))
        .expect("the move");
    let entry = t.steps[moved_at]
        .after
        .server
        .tree
        .id_at("Ours/a")
        .expect("the file");
    for (kind, g, words) in [
        (
            hearth_sync_model::trace::RequestKind::Write(hearth_sync_model::trace::Write {
                op: hearth_sync_model::trace::WriteOp::DeleteFile,
                path: "Ours/a".into(),
                entry: Some(entry),
                condition: Some(hearth_sync_model::trace::Condition::Version("c1".into())),
                before: Some("c1".into()),
                epochs: None,
            }),
            Guarantee::I1,
            "nothing in it deleted",
        ),
        (
            hearth_sync_model::trace::RequestKind::Upload {
                path: "Ours/a".into(),
                entry: None,
                hash: "c1".into(),
            },
            Guarantee::I9,
            "nothing of it sent into it again",
        ),
    ] {
        let mut wrong = t.clone();
        let after = wrong.steps[moved_at].after.clone();
        wrong.steps.insert(
            moved_at + 1,
            hearth_sync_model::trace::Step::new(request(kind), after),
        );
        assert!(reported(&wrong, g, words), "{words}: {}", all_found(&wrong));
    }
}

/// Contracts (p) (Hearth 4a7f1208) and (q) (Hearth main cf74324b), as the
/// simulator's world/e2ee-required scenarios play them: under the policy
/// Lap's new top folder `Secret` is refused 403 `e2ee_required` once,
/// kept and listed with its reason, once, as the folder (I10), and not
/// sent again while the policy stands (I7); nothing else waits for it:
/// the plain file and the folder inside `Old` reach Hearth and Desk; a
/// folder made in a share's top is not refused. When the policy is
/// lifted, the home feed's policy item makes Lap try `Secret` once more,
/// and it syncs.
const E2EE_REQUIRED: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
device "Desk" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web mkdir "Old"
settle
admin e2ee-required on
"Lap" mkdir "Secret"
"Lap" create "Secret/a.txt" c1
"Lap" create "plain.txt" c2
"Lap" mkdir "Old/sub"
"Lap" create "Old/sub/x.txt" c3
"Lap" mkdir "Team/new"
settle
"Desk" create "later.txt" c4
settle
admin e2ee-required off
"Desk" create "later2.txt" c5
settle
"#;

/// The `n`-th settled snapshot of `t` (from 0).
fn settled_at(t: &Trace, n: usize) -> &Snapshot {
    &t.steps
        .iter()
        .filter(|s| matches!(s.event, Event::Settled))
        .nth(n)
        .expect("that many settled points")
        .after
}

#[test]
fn contract_p_a_plain_top_folder_is_refused_kept_and_not_sent_again() {
    passes_text(E2EE_REQUIRED);
    let t = run(
        &Scenario::parse(E2EE_REQUIRED).expect("the scenario"),
        Mutant::None,
    );
    let held = settled_at(&t, 2);
    assert!(held.server.tree.get("Secret").is_none());
    for p in ["plain.txt", "Old/sub/x.txt", "Team/new", "later.txt"] {
        assert!(held.server.tree.get(p).is_some(), "{p} on Hearth");
        assert!(held.devices["Desk"].tree.get(p).is_some(), "{p} on Desk");
    }
    let lap = &held.devices["Lap"];
    assert_eq!(
        lap.tree.hash_at("Secret/a.txt").map(String::as_str),
        Some("c1")
    );
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Secret".into()))
            .map(String::as_str),
        Some("e2ee_required")
    );
    assert_eq!(
        lap.listed.get(&hearth_sync_model::trace::ListedAt::Device(
            "Secret/a.txt".into()
        )),
        None,
        "listed once, as the folder"
    );
    let refusals = t
        .steps
        .iter()
        .filter(|s| {
            matches!(&s.event, Event::Engine { action: hearth_sync_model::trace::EngineAction::Request(r), .. }
                if r.outcome == hearth_sync_model::trace::Outcome::Refused(403, "e2ee_required".into()))
        })
        .count();
    assert_eq!(
        refusals, 1,
        "refused once, not sent again while the policy stands"
    );
    let end = settled_at(&t, 3);
    assert_eq!(
        end.server.tree.hash_at("Secret/a.txt").map(String::as_str),
        Some("c1"),
        "synced once the policy is lifted (contract (q))"
    );
    assert!(end.devices["Desk"].tree.get("Secret/a.txt").is_some());
    assert!(
        end.devices["Lap"].listed.is_empty(),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// Contract (q)'s companion: a folder still listed `e2ee_required`
/// and not on Hearth after the policy item that lifted it is reported:
/// the device tried once more and it went (I10: the listing is untrue).
#[test]
fn contract_q_companion_a_folder_left_unsynced_after_the_policy_is_lifted() {
    let sc = Scenario::parse(E2EE_REQUIRED).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries
                .retain(|p, _| !hearth_sync_model::tree::is_within(p, "Secret"));
            tree.ids
                .retain(|p, _| !hearth_sync_model::tree::is_within(p, "Secret"));
        });
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Secret".into()),
            "e2ee_required".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// Contract (p)'s companions, at the settled point while the policy
/// stands: the create sent again with no policy item between is reported
/// (I7), and so is the refused folder left unlisted (I10); a listing
/// `e2ee_required` on what is in it, or on a folder inside
/// another, is untrue.
#[test]
fn contract_p_companion_a_repeat_or_a_missing_listing_is_reported() {
    let sc = Scenario::parse(E2EE_REQUIRED).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let refusal = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Engine { action: hearth_sync_model::trace::EngineAction::Request(r), .. }
                if r.outcome == hearth_sync_model::trace::Outcome::Refused(403, "e2ee_required".into()))
        })
        .expect("the refusal");
    let mut wrong = t.clone();
    let again = wrong.steps[refusal].clone();
    wrong.steps.insert(refusal + 1, again);
    assert!(
        reported(
            &wrong,
            Guarantee::I7,
            "retried only once on each policy item"
        ),
        "{}",
        all_found(&wrong)
    );
    let wrong = settled_changed(&sc, 2, |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .retain(|_, why| why != "e2ee_required");
    });
    assert!(
        reported(&wrong, Guarantee::I10, "once, as the folder"),
        "{}",
        all_found(&wrong)
    );
    // Listed once: a listing of what is in it, or of a folder inside
    // another, is untrue.
    for inside in ["Secret/a.txt", "Old/sub"] {
        let wrong = settled_changed(&sc, 2, |s| {
            s.devices.get_mut("Lap").expect("device").listed.insert(
                hearth_sync_model::trace::ListedAt::Device(inside.into()),
                "e2ee_required".into(),
            );
        });
        assert!(
            reported(&wrong, Guarantee::I10, "true of this item"),
            "{inside}: {}",
            all_found(&wrong)
        );
    }
}

/// The third review's finding 9 (mutant M1): "Remove" answers only the
/// item listed `no_trash`, with the content it held when the person
/// pressed it. Lap has no trash; the web deletes `Team/a`, Lap keeps it,
/// listed, and its person presses Remove. The run one change away: the
/// person writes `c9` into the file before the engine takes it away, and
/// the engine unlinks that new content. Nothing excuses it (I1).
#[test]
fn review3_finding_9_remove_answers_only_the_content_it_was_pressed_on() {
    // (Outside storage, `kind=external`, since the owner's rulings of
    // 2026-12-06: only there is a `no_trash` hold still true.)
    let header = "device \"Lap\" ext4 +0\nmount \"Team\" trash=no versions=no perms=31 at-start=yes kind=external";
    let ops = "web create \"Team/a\" c1\nsettle\nfault \"Lap\" no-trash\nweb delete \"Team/a\"\n\
               settle\nremove \"Lap\" \"Team/a\"\nsettle";
    let sc = scenario_v2(header, ops);
    assert_eq!(violations(&sc), Vec::new());
    let t = run(&sc, Mutant::None);
    let pressed = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Remove { .. }))
        .expect("the Remove");
    let gone = (pressed..t.steps.len())
        .find(|i| {
            t.steps[*i].after.devices["Lap"]
                .tree
                .get("Team/a")
                .is_none()
        })
        .expect("the file taken away");
    let mut wrong = t.clone();
    // Every snapshot from the Remove to the engine's step holds `c9`.
    for s in &mut wrong.steps[pressed + 1..gone] {
        let dev = s.after.devices.get_mut("Lap").expect("device");
        dev.tree = edited(&dev.tree, |tree| {
            tree.entries.insert(
                "Team/a".into(),
                Kind::File {
                    hash: "c9".into(),
                    mtime: 0,
                },
            );
        });
    }
    let mut edit_after = wrong.steps[pressed].after.clone();
    let dev = edit_after.devices.get_mut("Lap").expect("device");
    dev.tree = edited(&dev.tree, |tree| {
        tree.entries.insert(
            "Team/a".into(),
            Kind::File {
                hash: "c9".into(),
                mtime: 0,
            },
        );
    });
    wrong.steps.insert(
        pressed + 1,
        hearth_sync_model::trace::Step::new(
            Event::Person {
                side: hearth_sync_model::scenario::Side::Device("Lap".into()),
                act: hearth_sync_model::scenario::Act::Edit {
                    path: "Team/a".into(),
                    content: "c9".into(),
                },
                applied: true,
            },
            edit_after,
        ),
    );
    assert!(
        reported(&wrong, Guarantee::I1, "content c9"),
        "{}",
        all_found(&wrong)
    );
}

/// The span of 2,000 seeds on this work (a fault of `place_taken` and of
/// the stand-in's `take_mount_places`, new with the third review's
/// findings 4 and 5): the place below a mount's folder was cut out of
/// every path of the disk before asking whether the path was in the
/// folder at all, and a shorter name beside it (`ab` beside `Team`)
/// panicked. Only what is in the folder is read now. The companion: the
/// folder unlisted is still reported.
fn short_name_beside_a_mount_place() -> String {
    MOUNT_PLACE_TAKEN.replace(
        "\"Lap\" mkdir \"Team\"\n",
        "\"Lap\" create \"ab\" c9\n\"Lap\" mkdir \"Team\"\n",
    )
}

#[test]
fn review3_place_taken_reads_only_what_is_in_the_folder() {
    passes_text(&short_name_beside_a_mount_place());
}

#[test]
fn review3_place_taken_companion_the_folder_unlisted_is_reported() {
    let sc = Scenario::parse(&short_name_beside_a_mount_place()).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .retain(|_, why| why != "mount_place_taken");
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
}

// The span of 2,000 seeds on this work (before the proof): stand-in
// faults and one checker gap, each fixed at the root.

/// Seeds 1553, 1367 and 532 (I2, stand-in faults the new watch of
/// finding 11 found): Hearth renamed the folder above a file in use, or
/// another device moved a folder above it; the stand-in's engine moved
/// the folder (the file untouched, as the disk allows) and then, holding
/// the file in use by its old path, downloaded into it or took it away.
/// The stand-in now follows its own engine's folder moves for a file in
/// use, as the checker does. (The rule's companion is
/// `review3_finding_11_*`: a download into a file in use, in one step or
/// two, is reported.)
const SEED_1553: &str = r#"hearth-sync-scenario 2
seed 1553
device "Lap" ext4 +46800
device "Desk" ext4 +0
---
web mkdir "d1"
web mkdir "d2"
web create "d1/n3" c1
fault "Lap" in-use "d1/n3"
"Desk" edit "d1/n3" c11
"Desk" rename "d2" "D2"
web rename "d1" "D2/d13"
settle
"#;

const SEED_1367: &str = r#"hearth-sync-scenario 2
seed 1367
device "Lap" ext4 +19800
device "Desk" ntfs +3600
device "Phone-1" ext4 +0
---
web mkdir "d2"
web create "d2/n2" c1
fault "Lap" in-use "d2/n2"
"Phone-1" mkdir "d10"
"Desk" rename "d2/n2" "d2/n4"
web rename "d2" "d10/d2"
settle
"#;

const SEED_532: &str = r#"hearth-sync-scenario 2
seed 532
device "Lap" fat +3600
device "Desk" ntfs -18000
device "Phone-1" fat +3600
---
"Lap" create "n1" c4
web mkdir "d8"
web mkdir "d8/n3"
web mkdir "d8/n3/n4"
web mkdir "d8/n3/n4/n5"
web mkdir "d8/n3/n4/n5/n6"
web mkdir "d8/n3/n4/n5/n6/n7"
web mkdir "d8/n3/n4/n5/n6/n7/n8"
web mkdir "d8/n3/n4/n5/n6/n7/n8/n9"
web mkdir "d8/n3/n4/n5/n6/n7/n8/n9/n10"
"Desk" rename "d8" "d9"
"Phone-1" copy "n1" "d9/n3/n4/n5/n6/n7/n8/n9/n10/n12"
fault "Lap" in-use "d9/n3/n4/n5/n6/n7/n8/n9/n10/n12"
"Desk" delete "d9/n3/n4/n5/n6/n7/n8/n9/n10/n12"
"Phone-1" rename "d9/n3/n4" "d9/n3/n13"
settle
"#;

#[test]
fn seed_1553_a_file_in_use_goes_along_with_its_folder_and_keeps_its_content() {
    passes_text(SEED_1553);
}

#[test]
fn seed_1367_a_file_in_use_goes_along_with_its_folder() {
    passes_text(SEED_1367);
}

#[test]
fn seed_532_a_file_in_use_deep_in_a_moved_folder_is_not_taken_away() {
    passes_text(SEED_532);
}

/// Seeds 173, 1741 and 833 (I10, a checker gap and a stand-in shape of
/// contract (p)): the person moved a synced file into a top folder Hearth
/// refused `e2ee_required`. The move waits with the folder; Hearth keeps
/// the file where it was, and its end carries the pointer
/// `other_name:<device path>`, as for a move into a folder whose name
/// Hearth refuses (M21). The pointer's truth now reads the
/// `e2ee_required` listing of a folder above the device item. The
/// companion: the folder's listing dropped is reported.
const SEED_173: &str = r#"hearth-sync-scenario 2
seed 173
device "Lap" fat +3600
---
web mkdir "d2"
web create "d2/n2" c1
admin e2ee-required on
"Lap" mkdir "d12"
"Lap" rename "d2/n2" "d12/n2"
settle
"#;

const SEED_833: &str = r#"hearth-sync-scenario 2
seed 833
device "Desk" hfsplus +3600
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d1"
web create "d1/n2" c1
fault "Desk" offline
"Desk" mkdir "n3"
admin e2ee-required on
"Desk" mkdir "Team/d6"
fault "Desk" online
"Desk" rename "d1" "n3/d9"
web rename "d1" "Team/d6/d10"
settle
"#;

#[test]
fn seed_173_a_move_into_a_refused_top_folder_waits_with_it() {
    passes_text(SEED_173);
}

#[test]
fn seed_1741_a_new_file_of_hearths_moved_into_a_refused_top_folder() {
    passes(
        "device \"Lap\" ntfs +3600",
        "admin e2ee-required on\n\"Lap\" mkdir \"d9\"\nweb create \"n2\" c13\n\
         \"Lap\" rename \"n2\" \"d9/n2\"\nsettle",
    );
}

#[test]
fn seed_833_a_folder_moved_into_a_refused_top_folder_while_hearth_moved_it() {
    passes_text(SEED_833);
}

#[test]
fn seed_173_companion_the_refused_folder_unlisted_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_173).expect("the scenario"), |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .retain(|_, why| why != "e2ee_required");
    });
    assert!(
        reported(&wrong, Guarantee::I10, "once, as the folder"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 1001, 1938 and 1971 (I3, a stand-in fault): `Team (2)` left,
/// home took `Team`, and `Team` arrived at `Team (2)`. The stand-in named
/// a mount's epoch by the first mount of the scenario at that path, the
/// departed one among them, so the arriving mount's epoch read as
/// another storage's renewed. It names it by the present mount there now.
/// (That an epoch renewed without a restore is reported is the unit test
/// `mq11_an_epoch_changes_only_at_a_restore_or_where_hearth_found_one`.)
#[test]
fn seed_1001_a_mount_at_a_departed_ones_place_has_its_own_epoch() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 1001
device "Desk" ntfs +19800
mount "Team" trash=yes versions=no perms=1 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
admin share-leave "Team (2)"
web mkdir "Team"
admin share-arrive "Team"
settle
"#,
    );
}

/// Seed 1938 (I1, a checker fault older than this work, reached now by
/// the generator's third share): Desk, offline, made `Team (2)/n2` with
/// `c9` in a share, never sent; the share left, and the person edited the
/// file in the departed folder. The version check skipped retiring any
/// content in a departed folder, as if the share had taken it away; `c9`
/// was never the share's, and the person's edit retires it
/// (`kept_for_return`); one the share did take away is still not
/// (`seed_12827_an_edit_in_a_departed_folder_retires_no_copy_made_out_of_it`).
/// The companion: the person's edit there, `c11`, is still required, and
/// its loss is reported.
#[test]
fn seed_1938_an_edit_in_a_departed_folder_offline() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 1938
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
fault "Desk" offline
"Desk" create "Team (2)/n2" c9
admin share-leave "Team (2)"
"Desk" edit "Team (2)/n2" c11
settle
"#,
    );
}

/// Seeds 182, 428, 660, 1377 and 1461 (I10, a stand-in fault of contract
/// (p)): under the policy the stand-in sent a create for a top folder
/// whose name is outside sync (`~$lock.docx`, `cache.tmp`, `Thumbs.db`):
/// such a name is never sent (R21). It skips them now. (That anything
/// outside sync sent is reported is the mutant `UploadsIgnored`.)
#[test]
fn seed_182_a_top_folder_outside_sync_is_never_sent_under_the_policy() {
    passes(
        "device \"Lap\" ntfs +46800",
        "web mkdir \"d2\"\nadmin e2ee-required on\n\"Lap\" rename \"d2\" \"~$lock.docx\"\nsettle",
    );
}

/// Seed 833's companion: the moved folder's file taken off the device
/// (the row's item gone) is reported by I8 all the same.
#[test]
fn seed_833_companion_the_rows_item_gone_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_833).expect("the scenario"), |s| {
        let dev = s.devices.get_mut("Desk").expect("device");
        dev.tree = edited(&dev.tree, |tree| {
            tree.entries.retain(|p, _| !p.starts_with("n3/d9/"));
        });
    });
    assert!(
        reported(&wrong, Guarantee::I8, "every row of the synced tree"),
        "{}",
        all_found(&wrong)
    );
}

#[test]
fn seed_1938_companion_the_edit_made_in_the_departed_folder_is_required() {
    let sc = Scenario::parse(
        r#"hearth-sync-scenario 2
seed 1938
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
fault "Desk" offline
"Desk" create "Team (2)/n2" c9
admin share-leave "Team (2)"
"Desk" edit "Team (2)/n2" c11
settle
"#,
    )
    .expect("the scenario");
    loss_is_reported_in(&sc, "c11");
}

// The proof on af99e25 (seeds 0 to 33999, the third review's work): the
// seeds it found, each fixed at the root, with a companion where a rule
// narrowed. The scenarios are the shrunk ones the property test printed.

/// Inserts, after step `at` of `t`, an engine request of `device` that
/// Hearth carried out, with the snapshot of that step left as it was: a
/// wrong run made of a right one, for a companion.
fn with_request_after(
    t: &Trace,
    at: usize,
    device: &str,
    kind: hearth_sync_model::trace::RequestKind,
) -> Trace {
    let mut wrong = t.clone();
    let after = wrong.steps[at].after.clone();
    wrong.steps.insert(
        at + 1,
        hearth_sync_model::trace::Step::new(
            Event::Engine {
                device: device.into(),
                action: hearth_sync_model::trace::EngineAction::Request(
                    hearth_sync_model::trace::Request {
                        kind,
                        outcome: hearth_sync_model::trace::Outcome::Done,
                    },
                ),
            },
            after,
        ),
    );
    wrong
}

/// A delete on Hearth of the file entry at `path` in `at`'s snapshot, with
/// the condition the contract requires.
fn delete_request(s: &Snapshot, path: &str) -> hearth_sync_model::trace::RequestKind {
    let entry = s.server.tree.id_at(path).expect("the entry");
    let hash = s.server.tree.hash_at(path).expect("a file").clone();
    hearth_sync_model::trace::RequestKind::Write(hearth_sync_model::trace::Write {
        op: hearth_sync_model::trace::WriteOp::DeleteFile,
        path: path.into(),
        entry: Some(entry),
        condition: Some(hearth_sync_model::trace::Condition::Version(hash.clone())),
        before: Some(hash),
        epochs: None,
    })
}

/// Seeds 2287, 2576, 3888, 6817 and 11117 (I1 and I10; a stand-in fault):
/// a home folder `team` and a share `Team` on a disk that folds case. The
/// share waited, `name_clash`, while the home folder kept its name (R42,
/// the lead's Q2); when the share left, the stand-in looked for the
/// departed folder as the volume compares names, found the home folder,
/// listed it `no_longer_shared` and shut it out, and its row read as the
/// person's delete on Hearth. A mount's place is exact, in NFC (contract
/// (o)): `share_left_on` and `share_back_on` now find the folder at
/// exactly the place (`folder_at_place`). No rule narrowed; the
/// companion shows the wrong listing reported as before.
const SEED_2287: &str = r#"hearth-sync-scenario 2
seed 2287
device "Desk" apfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "team"
admin share-arrive "Team"
admin share-leave "Team"
settle
"#;
const SEED_2576: &str = r#"hearth-sync-scenario 2
seed 2576
device "Desk" hfsplus +0
mount "Team" trash=yes versions=no perms=31 at-start=no kind=share
---
"Desk" mkdir "team"
admin share-arrive "Team"
admin share-leave "Team"
settle
"#;
const SEED_3888: &str = r#"hearth-sync-scenario 2
seed 3888
device "Lap" apfs -18000
mount "Club" trash=no versions=no perms=5 at-start=no kind=share
---
"Lap" mkdir "club"
admin share-arrive "Club"
admin share-leave "Club"
settle
"#;
const SEED_6817: &str = r#"hearth-sync-scenario 2
seed 6817
device "Desk" fat +0
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "club"
admin share-arrive "Club"
admin share-leave "Club"
settle
"#;

#[test]
fn seed_2576_a_home_folder_differing_in_case_is_not_the_departed_share() {
    for text in [SEED_2287, SEED_2576, SEED_3888, SEED_6817] {
        passes_text(text);
    }
}

#[test]
fn seed_2576_companion_the_home_folder_listed_no_longer_shared_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_2576).expect("the scenario"), |s| {
        let dev = s.devices.get_mut("Desk").expect("device");
        dev.listed.insert(
            hearth_sync_model::trace::ListedAt::Device("team".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 2963, 3576, 5111, 7621, 8824, 8833, 10201 and 10367 (I10; a
/// stand-in fault and the lead's ruling of 2026-11-30): under the
/// encryption policy the stand-in sent a create for a top folder whose
/// name Hearth refuses (` `, an over-long name, `.PART`), and the
/// checker wanted it listed `e2ee_required`. The lead: the name refusal
/// wins; a folder listed for its name is never sent, and the e2ee check
/// skips it (`unlisted_refused_folders`). The stand-in sends no such
/// create (`refuse_top_folders`). The rule narrowed: the companion takes
/// the name listing away, and the folder is reported unexplained.
const SEED_2963: &str = r#"hearth-sync-scenario 2
seed 2963
device "Phone-1" hfsplus +3600
---
"Phone-1" mkdir " "
admin e2ee-required on
settle
"#;
const SEED_3576: &str = r#"hearth-sync-scenario 2
seed 3576
device "Lap" hfsplus +0
---
"Lap" mkdir "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"
admin e2ee-required on
settle
"#;
const SEED_5111: &str = r#"hearth-sync-scenario 2
seed 5111
device "Lap" ntfs +3600
---
"Lap" mkdir ".PART"
admin e2ee-required on
settle
"#;

#[test]
fn seed_2963_a_top_folder_whose_name_hearth_refuses_is_listed_for_its_name() {
    for text in [SEED_2963, SEED_3576, SEED_5111, SEED_12198] {
        passes_text(text);
        let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
        let end = &t.steps.last().expect("steps").after;
        let (_, dev) = end.devices.iter().next().expect("the device");
        assert!(
            dev.listed.values().any(|r| r.starts_with("name_refused:")),
            "{:?}",
            dev.listed
        );
        assert!(!dev.listed.values().any(|r| r == "e2ee_required"));
    }
}

#[test]
fn seed_2963_companion_the_folder_unlisted_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_2963).expect("the scenario"), |s| {
        s.devices.get_mut("Phone-1").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I8, "(or the item listed)"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 3937, 6563, 7106, 7871, 11212's neighbours and 4440 (I10; a
/// stand-in fault): a folder of the person's shut out at a mount's place
/// (the lead's `mount_place_taken`) stayed listed after the mount moved
/// away (`admin mount-move`), and after the person deleted the one file
/// in it that the mount lacked (Q1: it is then the mount's). The
/// stand-in now lets go of such a folder at the start of each round
/// (`take_mount_places`). No rule narrowed; the companion keeps the
/// listing and it is reported.
const SEED_3937: &str = r#"hearth-sync-scenario 2
seed 3937
device "Lap" ext4 -18000
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
---
fault "Lap" offline
"Lap" mkdir "Club"
"Lap" create "Club/n2" c13
admin share-arrive "Club"
settle
admin mount-move "Club" "Club d12"
settle
"#;
const SEED_4440: &str = r#"hearth-sync-scenario 2
seed 4440
device "Lap" ext4 +46800
mount "Team" trash=yes versions=yes perms=5 at-start=no kind=team
---
web mkdir "d1"
web create "n2" c3
"Lap" rename "d1" "D1"
admin share-arrive "Team"
"Lap" rename "n2" "D1/n2"
fault "Lap" offline
"Lap" rename "D1/n2" "Team/n2"
fault "Lap" db-deleted
settle
"Lap" delete "Team/n2"
settle
"#;

#[test]
fn seed_3937_a_folder_lets_go_of_a_place_no_mount_takes_any_longer() {
    passes_text(SEED_3937);
    passes_text(SEED_4440);
    passes_text(SEED_14247);
    passes_text(SEED_14554);
}

#[test]
fn seed_3937_companion_the_listing_kept_after_the_mount_moved_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_3937).expect("the scenario"), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Club".into()),
            "mount_place_taken".into(),
        );
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 3764 (I1 reported wrongly; a checker fault of contract (o)): the
/// person made `Team/n2` a folder while the engine waited at a pause, and
/// the mount then moved; the engine's delete of the file entry was read
/// as a delete of the moved mount's item because a folder stood at its
/// path. A path the person deleted or retyped since the last settled
/// point holds no item of the mount's (`check_mount_moves`). The rule
/// narrowed: the companion retypes another file, and a delete of `n2`
/// is still reported.
const SEED_3764: &str = r#"hearth-sync-scenario 2
seed 3764
device "Lap" fat +46800
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
mount "Team (2)" trash=yes versions=no perms=31 at-start=no kind=share
---
web create "Team/n2" c1
web mkdir "d5"
web create "d5/n4" c12
web create "d5/n5" c13
web create "d5/n6" c14
web create "d5/n7" c15
web create "d5/n8" c16
web create "d5/n9" c17
web create "d5/n10" c18
web create "d5/n11" c19
web create "d5/n12" c20
web create "d5/n13" c21
web create "d5/n14" c22
web create "d5/n15" c23
web create "d5/n16" c24
web create "d5/n17" c25
web create "d5/n18" c26
web create "d5/n19" c27
web create "d5/n20" c28
web create "d5/n21" c29
web create "d5/n22" c30
web create "d5/n23" c31
web create "d5/n24" c32
web create "d5/n25" c33
web create "d5/n26" c34
web create "d5/n27" c35
web create "d5/n28" c36
web create "d5/n29" c37
web create "d5/n30" c38
web create "d5/n31" c39
web create "d5/n32" c40
web create "d5/n33" c41
web create "d5/n34" c42
web create "d5/n35" c43
web create "d5/n36" c44
web create "d5/n37" c45
web create "d5/n38" c46
web create "d5/n39" c47
web create "d5/n40" c48
web create "d5/n41" c49
web create "d5/n42" c50
web create "d5/n43" c51
web create "d5/n44" c52
web create "d5/n45" c53
web create "d5/n46" c54
web create "d5/n47" c55
web create "d5/n48" c56
web create "d5/n49" c57
web create "d5/n50" c58
web create "d5/n51" c59
web create "d5/n52" c60
web create "d5/n53" c61
web create "d5/n54" c62
"Lap" delete "d5"
"Lap" retype "Team/n2" c63
admin mount-move "Team" "Team d6"
confirm "Lap"
settle
"#;

#[test]
fn seed_3764_the_persons_retype_in_a_moved_mount_is_theirs() {
    passes_text(SEED_3764);
    passes_text(SEED_13683);
    passes_text(SEED_14493);
}

#[test]
fn seed_3764_companion_a_retype_elsewhere_excuses_no_delete() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
                mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
                web create \"Team/n2\" c1\nweb create \"Team/n3\" c2\nsettle\n\
                \"Lap\" retype \"Team/n3\" c9\nadmin mount-move \"Team\" \"Ours\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    passes_text(text);
    let moved_at = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Admin(_)))
        .expect("the move");
    let kind = delete_request(&t.steps[moved_at].after, "Ours/n2");
    let wrong = with_request_after(&t, moved_at, "Lap", kind);
    assert!(
        reported(&wrong, Guarantee::I1, "nothing in it deleted"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 3630 (I3 reported wrongly; a checker fault of plan 4.3): Lap's
/// person moved a file into Club, back into home (each sent by id), and
/// then renamed it `Thumbs.db`. The rule still held the first move
/// across mounts against the delete that R21 part 2 makes of a file that
/// leaves sync. An item moved across mounts is followed through its
/// person's later moves, and one moved to a name outside sync is no
/// longer held (`check_moves_between_mounts`). The rule narrowed: the
/// companion's last rename keeps the file in sync, and a delete of it is
/// still reported.
const SEED_3630: &str = r#"hearth-sync-scenario 2
seed 3630
device "Lap" apfs +19800
mount "Team" trash=no versions=yes perms=31 at-start=yes kind=share
mount "Club" trash=yes versions=no perms=31 at-start=yes kind=share
---
web mkdir "d1"
"Lap" mkdir "d7"
"Lap" create "d7/n3" c6
"Lap" rename "d7/n3" "Club/n3"
"Lap" rename "Club/n3" "Club/n5"
"Lap" rename "Club/n5" "d1/n5"
"Lap" rename "d1/n5" "d1/Thumbs.db"
settle
"#;

#[test]
fn seed_3630_an_item_moved_across_mounts_then_out_of_sync_leaves_sync() {
    passes_text(SEED_3630);
}

#[test]
fn seed_3630_companion_a_later_rename_in_sync_keeps_the_move_by_id_due() {
    let text = SEED_3630.replace("\"d1/Thumbs.db\"", "\"d1/n6\"");
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    passes_text(&text);
    // Right after the person's last rename, a delete of the item on Hearth.
    let at = t
        .steps
        .iter()
        .rposition(|s| {
            matches!(&s.event, Event::Person { applied: true, .. })
                && s.after.devices["Lap"].tree.entries.contains_key("d1/n6")
        })
        .expect("the rename");
    let path = t.steps[at]
        .after
        .server
        .tree
        .entries
        .keys()
        .find(|p| p.starts_with("d1/") || p.starts_with("Club/"))
        .cloned()
        .expect("the file on Hearth");
    let kind = delete_request(&t.steps[at].after, &path);
    let wrong = with_request_after(&t, at, "Lap", kind);
    assert!(
        reported(&wrong, Guarantee::I3, "one move by id"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 8010, 6480, 3272, 5153 and 5277 (I7 and I8 reported wrongly;
/// checker gaps of contract (p)): the person moved a synced file into a
/// top folder Hearth refused `e2ee_required` and then edited it (or
/// Hearth changed it meanwhile). The move and the edit wait with the
/// folder; Hearth keeps its file, and its end carries the pointer. The
/// pointer's other end now counts as kept by that folder
/// (`Listings::device_end_kept`, as the truth rule of `other_name` reads
/// it), and a change inside a folder listed `e2ee_required` (or
/// `mount_place_taken`) waits with it (`outcome::local_folders_held`).
/// The rule narrowed: the companion drops the folder's listing, and the
/// replaced content on Hearth is reported again.
const SEED_8010: &str = r#"hearth-sync-scenario 2
seed 8010
device "Lap" apfs +19800
---
web create "n1" c3
admin e2ee-required on
"Lap" mkdir "d7"
"Lap" rename "n1" "d7/n1"
"Lap" edit "d7/n1" c67
settle
"#;
const SEED_6480: &str = r#"hearth-sync-scenario 2
seed 6480
device "Lap" fat -18000
---
"Lap" create "n1" c10
admin e2ee-required on
"Lap" mkdir "d9"
fault "Lap" offline
"Lap" edit "n1" c15
"Lap" rename "n1" "d9/n3"
settle
"#;
const SEED_5153: &str = r#"hearth-sync-scenario 2
seed 5153
device "Lap" apfs -18000
device "Desk" apfs +46800
---
web mkdir "d1"
admin e2ee-required on
"Lap" mkdir "d9"
"Desk" create "d1/n3" c17
"Lap" rename "d1/n3" "d9/n4"
"Desk" edit "d1/n3" c19
settle
"#;

#[test]
fn seed_8010_an_edit_after_a_move_into_a_refused_folder_waits_with_it() {
    for text in [
        SEED_8010, SEED_6480, SEED_5153, SEED_12668, SEED_13527, SEED_14680,
    ] {
        passes_text(text);
    }
}

#[test]
fn seed_8010_companion_without_the_folders_listing_the_old_content_is_reported() {
    // (At every step: the edit waits while the folder is listed.)
    let mut wrong = run(
        &Scenario::parse(SEED_8010).expect("the scenario"),
        Mutant::None,
    );
    for step in &mut wrong.steps {
        if let Some(dev) = step.after.devices.get_mut("Lap") {
            dev.listed.retain(|_, r| r != "e2ee_required");
        }
    }
    assert!(
        reported(&wrong, Guarantee::I7, "content c3 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 3669 (I7 reported wrongly; a checker gap of 3.10): a file in use
/// whose folder Hearth renamed (`d3` to `D3`) went along with the
/// engine's move, untouched, and the person's edit of it waited. The
/// version check lost the file in use at its old path; it now follows it
/// through the engine's moves, as `check_in_use` does. The rule
/// narrowed: the companion ends the file's use first, so the edit goes
/// up, and Hearth keeping the old content is reported.
const SEED_3669: &str = r#"hearth-sync-scenario 2
seed 3669
device "My:PC|with a name over thirty characters" ntfs +3600
---
web mkdir "d3"
web create "d3/n2" c2
fault "My:PC|with a name over thirty characters" in-use "d3/n2"
web rename "d3" "D3"
"My:PC|with a name over thirty characters" edit "D3/n2" c6
settle
"#;

#[test]
fn seed_3669_a_file_in_use_is_followed_through_the_engines_move() {
    passes_text(SEED_3669);
}

#[test]
fn seed_3669_companion_after_the_use_ends_the_old_content_is_reported() {
    let dev = "My:PC|with a name over thirty characters";
    let text = SEED_3669.replace(
        &format!("\"{dev}\" edit"),
        &format!("fault \"{dev}\" in-use-end \"D3/n2\"\n\"{dev}\" edit"),
    );
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            if let Some(k) = tree.entries.get_mut("D3/n2") {
                *k = Kind::File {
                    hash: "c2".into(),
                    mtime: 0,
                };
            }
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c2 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 7137 (I7; the lead's Q1): after a lost database, Phone-1's
/// `Club` held `F4.TXT` on NTFS, the share's `f4.txt` with the same
/// content. The model first read one name on the volume and one content
/// as one file, and the folder as the mount's. The lead (2026-12-02):
/// Q1's "exact" is "meant literally, all the way down ... A name that
/// differs only in case, or matches only as a case-folding volume reads
/// it, counts as an item the mount lacks, and the folder is listed
/// `mount_place_taken`" (`listing::mount_holds_below`, in the checker and
/// the stand-in). The seed is kept and now takes the place; its
/// companions: another content takes it too, and the exact name with the
/// same content is the mount's.
const SEED_7137: &str = r#"hearth-sync-scenario 2
seed 7137
device "Phone-1" ntfs +3600
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=team
---
web create "Club/f4.txt" c2
fault "Phone-1" offline
"Phone-1" rename "Club/f4.txt" "Club/F4.TXT"
fault "Phone-1" db-deleted
settle
"Phone-1" edit "Club/f4.txt" c10
settle
"#;

#[test]
fn seed_7137_a_case_variant_of_the_mounts_file_takes_the_place() {
    passes_text(SEED_7137);
    let text = SEED_7137.replace(
        "settle\n\"Phone-1\" edit \"Club/f4.txt\" c10\nsettle\n",
        "settle\n",
    );
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Phone-1"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Club".into()))
            .map(String::as_str),
        Some("mount_place_taken"),
        "{:?}",
        end.devices["Phone-1"].listed
    );
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.devices.get_mut("Phone-1").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
}

/// Q1 exact (the lead, 2026-12-02), its companion: after a lost database
/// a file at the mount's exact name with the mount's content is the
/// mount's, and the folder is adopted, listed nothing.
#[test]
fn q1_exact_companion_the_exact_name_and_content_is_the_mounts() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"Phone-1\" ntfs +3600\n\
                mount \"Club\" trash=no versions=yes perms=31 at-start=yes kind=team\n---\n\
                web create \"Club/f4.txt\" c2\nsettle\nfault \"Phone-1\" offline\n\
                fault \"Phone-1\" db-deleted\nsettle\n";
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        end.devices["Phone-1"].listed.is_empty(),
        "{:?}",
        end.devices["Phone-1"].listed
    );
}

#[test]
fn seed_7137_companion_a_case_variant_of_another_content_takes_the_place() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"Phone-1\" ntfs +3600\n\
                mount \"Club\" trash=no versions=yes perms=31 at-start=yes kind=team\n---\n\
                web create \"Club/f4.txt\" c2\nfault \"Phone-1\" offline\n\
                \"Phone-1\" rename \"Club/f4.txt\" \"Club/F4.TXT\"\n\
                \"Phone-1\" edit \"Club/F4.TXT\" c9\nfault \"Phone-1\" db-deleted\nsettle\n";
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Phone-1"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Club".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
}

/// Seed 4299 (I1 and I3; a stand-in fault and a checker gap): after a
/// lost database Lap's `Team` held a file of its own and was shut out
/// (`mount_place_taken`); the person then moved `d1` into it, and the
/// stand-in deleted `d1` on Hearth. A folder shut out at a mount's place
/// stays local as one Hearth refused does: what the person moves into it
/// waits with it, and Hearth keeps `d1`. Since the lead's ruling on seed
/// 5539 (2026-12-02: read as R-E2EE-MOVE) Hearth's old place is listed
/// nothing of its own, covered by the folder's one `mount_place_taken`
/// listing. The companion lists the pointer the stand-in once made
/// there, `other_name:Team/d13`, and it is reported untrue.
const SEED_4299: &str = r#"hearth-sync-scenario 2
seed 4299
device "Lap" apfs +46800
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=team
mount "Team (2)" trash=no versions=no perms=31 at-start=yes kind=share
---
web mkdir "d1"
"Lap" create "Team/n3" c11
fault "Lap" db-deleted
"Lap" rename "d1" "Team/d13"
settle
"#;

#[test]
fn seed_4299_a_move_into_a_shut_out_folder_waits_with_it() {
    passes_text(SEED_4299);
    passes_text(SEED_13568);
}

#[test]
fn seed_4299_companion_a_pointer_into_the_shut_out_folder_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_4299).expect("the scenario"), |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .insert(ListedAt::Hearth("d1".into()), "other_name:Team/d13".into());
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 3832 (the stand-in panicked): the person deleted `n12` with a file
/// in it at a path Hearth refuses writes at, and made `n12` again. Hearth
/// keeps the refused file and its folders; the round's new `n12` could not
/// be made beside the kept one. "Folder and folder: one folder" (3.5) on
/// Hearth's side as on the device's: the new folder is the kept one
/// (`keep_folders_of_kept_back`). No rule changed.
const SEED_3832: &str = r#"hearth-sync-scenario 2
seed 3832
device "Lap" fat +19800
---
"Lap" mkdir "d11"
"Lap" mkdir "d11/n2"
"Lap" mkdir "d11/n2/n3"
"Lap" mkdir "d11/n2/n3/n4"
"Lap" mkdir "d11/n2/n3/n4/n5"
"Lap" mkdir "d11/n2/n3/n4/n5/n6"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19"
"Lap" mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20"
"Lap" rename "d11" "d12"
"Lap" create "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n22" c14
admin refuse "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n22" quota
"Lap" delete "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
"Lap" mkdir "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
settle
"#;

#[test]
fn seed_3832_a_folder_made_again_over_a_kept_folder_is_that_folder() {
    passes_text(SEED_3832);
}

/// Seeds 9157 and 5688 (I10 and I7; a stand-in fault): the web deleted a
/// moved mount's top (9157), or the operator made it a file (5688); the
/// device's unchanged folder, which it had synced, was shut out as a
/// folder of the person's at the mount's place, and never went. A folder
/// the device synced is known also once Hearth has taken it away
/// (`take_mount_places`, as `History::knows_mount`). No rule changed.
const SEED_9157: &str = r#"hearth-sync-scenario 2
seed 9157
device "Desk" ext4 +0
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=share
mount "Team (2)" trash=no versions=no perms=31 at-start=no kind=share
---
web create "Club/n2" c1
admin mount-move "Club" "n3"
web delete "n3"
settle
"#;
const SEED_5688: &str = r#"hearth-sync-scenario 2
seed 5688
device "Desk" hfsplus -18000
mount "Club" trash=no versions=no perms=31 at-start=yes kind=team
---
web mkdir "d1"
web create "d1/n2" c1
"Desk" rename "d1" "Club/d4"
admin mount-move "Club" "Club d5"
settle
admin backend-retype "Club d5" c5
settle
"#;

#[test]
fn seed_9157_a_synced_mount_folder_hearth_took_away_goes() {
    passes_text(SEED_9157);
    passes_text(SEED_5688);
}

/// Seed 4530 (I10; a stand-in fault): a folder at a place Lap's disk
/// denies, listed `denied` and held back, was still sent as a create
/// under the encryption policy and refused. The stand-in sends no create
/// for a folder it holds back so (`refuse_top_folders`). No rule changed.
const SEED_4530: &str = r#"hearth-sync-scenario 2
seed 4530
device "Lap" ext4 +0
---
web create "n1" c3
fault "Lap" deny "n1"
"Lap" retype "n1" c71
admin e2ee-required on
settle
"#;

#[test]
fn seed_4530_a_denied_folder_is_not_sent_under_the_policy() {
    passes_text(SEED_4530);
}

/// Seeds 7960 and 11353 (I1 and I12; a stand-in fault): after a lost
/// database the program's write under the temporary name
/// (`edit-after-rename`) took a file whose content Hearth held only among
/// the entry's versions; without its history the engine keeps such a file
/// as a conflict copy (I12), and the program's write destroyed that one
/// copy. Until the settled point the fault takes only a file whose content
/// Hearth's files hold (`edit_after_rename`). No rule changed.
const SEED_7960: &str = r#"hearth-sync-scenario 2
seed 7960
device "Desk" ntfs +0
---
web mkdir "d2"
"Desk" create "d2/n2" c5
fault "Desk" offline
fault "Desk" edit-after-rename 1 c8
web edit "d2/n2" c9
fault "Desk" db-deleted
fault "Desk" online
settle
"#;
const SEED_11353: &str = r#"hearth-sync-scenario 2
seed 11353
device "Lap" apfs +0
device "Phone-1" ntfs +3600
---
web mkdir "d3"
web create "d3/n2" c3
"Lap" rename "d3/n2" "d3/n3"
fault "Phone-1" root-vanish-at 1
fault "Phone-1" edit-after-rename 1 c81
fault "Phone-1" db-deleted
web edit "d3/n3" c86
fault "Phone-1" root-back
settle
"#;

#[test]
fn seed_7960_no_programs_write_over_what_i12_keeps() {
    passes_text(SEED_7960);
    passes_text(SEED_11353);
}

/// Seed 11212 (I10 reported wrongly; a checker fault of the lead's
/// `mount_place_taken`): Team left, the root was replaced and the new one
/// confirmed, the person made a new `Team` with a file in it, and the
/// share came back. The checker took any folder at a place a mount had
/// left from for that mount's (R6), for the rest of the run; only the
/// folder the mount left behind is, while the disk keeps it
/// (`History::departed_folders`). The rule narrowed: in the companion the
/// departed folder itself is there when the share comes back, and a
/// `mount_place_taken` listing of it is reported.
const SEED_11212: &str = r#"hearth-sync-scenario 2
seed 11212
device "Lap" apfs +46800
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=share
---
admin share-leave "Team"
fault "Lap" root-replaced
confirm "Lap"
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/n2" c68
admin share-arrive "Team"
settle
"#;

#[test]
fn seed_11212_a_new_folder_where_a_share_left_is_judged_by_the_ruling() {
    passes_text(SEED_11212);
}

#[test]
fn seed_11212_companion_the_departed_folder_itself_takes_no_place() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
                mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
                \"Lap\" create \"Team/n2\" c4\nsettle\nadmin share-leave \"Team\"\n\
                \"Lap\" create \"Team/n3\" c5\nadmin share-arrive \"Team\"\nsettle\n";
    passes_text(text);
    let wrong = last_settled_changed(&Scenario::parse(text).expect("the scenario"), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Team".into()),
            "mount_place_taken".into(),
        );
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 11710 (the runner rule and I8; a fault of `approved_loss`, shared
/// by the checker and the stand-in): the web renamed a folder of sixty
/// files to `.DS_Store`, an ignored name. They leave sync (R21 part 2),
/// and Lap's copies go: a mass change, paused and confirmed. The
/// approval did not take the plan it showed as due, since Hearth still
/// had each entry with the same content (under the ignored name), and
/// the device paused again after every confirmation. An entry Hearth
/// then had under a name outside sync was due to go
/// (`check::approved_loss`). Its companion, a unit test in
/// `check/tests.rs`, keeps an ordinary rename not due.
const SEED_11710: &str = r#"hearth-sync-scenario 2
seed 11710
device "Lap" ntfs +3600
mount "Team" trash=no versions=yes perms=1 at-start=no kind=team
---
web mkdir "d1"
web mkdir "d2"
web create "d1/f3.txt" c1
web create "f4.txt" c2
web create "d1/f5.txt" c3
web create "f6.txt" c4
settle
wait 3600
web create "f7.txt" c5
"Lap" create "d2/f8.txt" c6
"Lap" delete "d1"
"Lap" edit "f6.txt" c7
fault "Lap" stall 1
"Lap" edit "f6.txt" c8
web edit "d2/f8.txt" c9
confirm "Lap"
settle
fault "Lap" network-change
confirm "Lap"
settle
"Lap" delete "d2"
web create "COM\u{b9}" c10
web mkdir "d9"
web create "d9/m0.txt" c11
web create "d9/m1.txt" c12
web create "d9/m2.txt" c13
web create "d9/m3.txt" c14
web create "d9/m4.txt" c15
web create "d9/m5.txt" c16
web create "d9/m6.txt" c17
web create "d9/m7.txt" c18
web create "d9/m8.txt" c19
web create "d9/m9.txt" c20
web create "d9/m10.txt" c21
web create "d9/m11.txt" c22
web create "d9/m12.txt" c23
web create "d9/m13.txt" c24
web create "d9/m14.txt" c25
web create "d9/m15.txt" c26
web create "d9/m16.txt" c27
web create "d9/m17.txt" c28
web create "d9/m18.txt" c29
web create "d9/m19.txt" c30
web create "d9/m20.txt" c31
web create "d9/m21.txt" c32
web create "d9/m22.txt" c33
web create "d9/m23.txt" c34
web create "d9/m24.txt" c35
web create "d9/m25.txt" c36
web create "d9/m26.txt" c37
web create "d9/m27.txt" c38
web create "d9/m28.txt" c39
web create "d9/m29.txt" c40
web create "d9/m30.txt" c41
web create "d9/m31.txt" c42
web create "d9/m32.txt" c43
web create "d9/m33.txt" c44
web create "d9/m34.txt" c45
web create "d9/m35.txt" c46
web create "d9/m36.txt" c47
web create "d9/m37.txt" c48
web create "d9/m38.txt" c49
web create "d9/m39.txt" c50
web create "d9/m40.txt" c51
web create "d9/m41.txt" c52
web create "d9/m42.txt" c53
web create "d9/m43.txt" c54
web create "d9/m44.txt" c55
web create "d9/m45.txt" c56
web create "d9/m46.txt" c57
web create "d9/m47.txt" c58
web create "d9/m48.txt" c59
web create "d9/m49.txt" c60
web create "d9/m50.txt" c61
web create "d9/m51.txt" c62
web create "d9/m52.txt" c63
web create "d9/m53.txt" c64
web create "d9/m54.txt" c65
web create "d9/m55.txt" c66
web create "d9/m56.txt" c67
web create "d9/m57.txt" c68
web create "d9/m58.txt" c69
web create "d9/m59.txt" c70
confirm "Lap"
settle
fault "Lap" offline
web edit "d9/m0.txt" c71
web edit "d9/m1.txt" c72
web edit "d9/m2.txt" c73
web edit "d9/m3.txt" c74
web edit "d9/m4.txt" c75
web edit "d9/m5.txt" c76
web edit "d9/m6.txt" c77
web edit "d9/m7.txt" c78
web edit "d9/m8.txt" c79
web edit "d9/m9.txt" c80
web edit "d9/m10.txt" c81
web edit "d9/m11.txt" c82
web edit "d9/m12.txt" c83
web edit "d9/m13.txt" c84
web edit "d9/m14.txt" c85
web edit "d9/m15.txt" c86
web edit "d9/m16.txt" c87
web edit "d9/m17.txt" c88
web edit "d9/m18.txt" c89
web edit "d9/m19.txt" c90
web edit "d9/m20.txt" c91
web edit "d9/m21.txt" c92
web edit "d9/m22.txt" c93
web edit "d9/m23.txt" c94
web edit "d9/m24.txt" c95
web edit "d9/m25.txt" c96
web edit "d9/m26.txt" c97
web edit "d9/m27.txt" c98
web edit "d9/m28.txt" c99
web edit "d9/m29.txt" c100
web edit "d9/m30.txt" c101
web edit "d9/m31.txt" c102
web edit "d9/m32.txt" c103
web edit "d9/m33.txt" c104
web edit "d9/m34.txt" c105
web edit "d9/m35.txt" c106
web edit "d9/m36.txt" c107
web edit "d9/m37.txt" c108
web edit "d9/m38.txt" c109
web edit "d9/m39.txt" c110
web edit "d9/m40.txt" c111
web edit "d9/m41.txt" c112
web edit "d9/m42.txt" c113
web edit "d9/m43.txt" c114
web edit "d9/m44.txt" c115
web edit "d9/m45.txt" c116
web edit "d9/m46.txt" c117
web edit "d9/m47.txt" c118
web edit "d9/m48.txt" c119
web edit "d9/m49.txt" c120
web edit "d9/m50.txt" c121
web edit "d9/m51.txt" c122
web edit "d9/m52.txt" c123
web edit "d9/m53.txt" c124
web edit "d9/m54.txt" c125
web edit "d9/m55.txt" c126
web edit "d9/m56.txt" c127
web edit "d9/m57.txt" c128
web edit "d9/m58.txt" c129
web edit "d9/m59.txt" c130
fault "Lap" online
web mkdir "Team"
web create "Team/f10.txt" c131
admin share-arrive "Team"
confirm "Lap"
settle
fault "Lap" offline
"Lap" edit "d9/m33.txt" c132
web edit "d9/m33.txt" c133
web delete "d9/m30.txt"
"Lap" delete "d9/m44.txt"
"Lap" create "d9/m44.txt" c134
web rename "d9" ".DS_Store"
web edit ".DS_Store/m19.txt" c135
"Lap" edit ".DS_Store/m14.txt" c136
fault "Lap" crash 3
fault "Lap" in-use ".DS_Store/m24.txt"
fault "Lap" online
fault "Lap" in-use-end ".DS_Store/m24.txt"
confirm "Lap"
settle
"Lap" delete ".DS_Store/m13.txt"
"Lap" create ".DS_Store/m13.txt" c137
"Lap" rename ".DS_Store" "f11.txt"
admin backend-retype "f11.txt/m0.txt" c138
confirm "Lap"
settle
"#;

#[test]
fn seed_11710_a_folder_renamed_out_of_sync_is_the_plan_shown() {
    passes_text(SEED_11710);
}

// Seeds of the same proof, spans 12000 to 15999, each answered by the fix
// of its family above (named in the test that plays it).
const SEED_14247: &str = r#"hearth-sync-scenario 2
seed 14247
device "Lap" apfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=no kind=share
---
fault "Lap" offline
"Lap" mkdir "Team (2)"
"Lap" create "Team (2)/n2" c11
admin share-arrive "Team (2)"
settle
admin mount-move "Team (2)" "Team (2) d16"
settle
"#;
const SEED_14554: &str = r#"hearth-sync-scenario 2
seed 14554
device "Lap" ext4 +0
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=share
---
"Lap" create "Team/n2" c5
fault "Lap" db-deleted
admin mount-move "Team" "Team d14"
settle
"#;
const SEED_13683: &str = r#"hearth-sync-scenario 2
seed 13683
device "Lap" apfs +3600
mount "Team" trash=no versions=yes perms=1 at-start=no kind=share
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=team
---
web create "Club/n2" c2
fault "Lap" offline
"Lap" retype "Club/n2" c3
admin mount-move "Club" "Club d4"
settle
"#;
const SEED_14493: &str = r#"hearth-sync-scenario 2
seed 14493
device "Lap" ntfs +46800
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=team
---
web create "Club/n2" c1
fault "Lap" offline
"Lap" retype "Club/n2" c4
admin mount-move "Club" "Club d7"
settle
"#;
const SEED_12668: &str = r#"hearth-sync-scenario 2
seed 12668
device "Lap" ext4 +3600
---
web mkdir "d1"
web create "d1/n2" c2
admin e2ee-required on
"Lap" mkdir "d7"
"Lap" copy "d1/n2" "n4"
"Lap" rename "d7" "n5"
"Lap" rename "n4" "n5/n6"
web edit "n4" c14
settle
"#;
const SEED_13527: &str = r#"hearth-sync-scenario 2
seed 13527
device "Lap" apfs +0
---
web create "n1" c1
admin e2ee-required on
"Lap" mkdir "d11"
fault "Lap" offline
"Lap" mkdir "d11/d12"
"Lap" edit "n1" c10
"Lap" rename "n1" "d11/d12/COM10"
settle
"#;
const SEED_14680: &str = r#"hearth-sync-scenario 2
seed 14680
device "Lap" fat +3600
---
admin e2ee-required on
"Lap" mkdir "d5"
"Lap" mkdir "d7"
"Lap" retype "d5" c68
"Lap" rename "d5" "d7/n3"
web edit "d5" c77
settle
"#;
const SEED_13568: &str = r#"hearth-sync-scenario 2
seed 13568
device "Lap" fat +46800
mount "Club" trash=no versions=no perms=31 at-start=no kind=team
---
web mkdir "d1"
fault "Lap" offline
"Lap" mkdir "Club"
"Lap" create "Club/n3" c7
admin share-arrive "Club"
fault "Lap" online
web rename "d1" "n4"
"Lap" rename "n4" "Club/d10"
settle
"#;
const SEED_12198: &str = r#"hearth-sync-scenario 2
seed 12198
device "My:PC|with a name over thirty characters" apfs +0
---
"My:PC|with a name over thirty characters" mkdir ".htaccess"
admin e2ee-required on
settle
"#;

/// Seed 15829 (I10; a stand-in fault): after a lost database Lap's resync
/// synced `Team` again, and an operator's restore then emptied its synced
/// tree; the stand-in, which knew a mount's folder only by its synced row
/// or while it had not lost its database, shut the mount's own folder out
/// as the person's (`mount_place_taken`). It now remembers the mounts a
/// device knows as the checker does (`Dev::known_mounts`, as
/// `History::known_mounts`: a restore's resync keeps them, a lost
/// database forgets them). Seed 15013 is the same, without the restore.
/// No rule changed.
const SEED_15829: &str = r#"hearth-sync-scenario 2
seed 15829
device "Lap" fat +3600
mount "Team" trash=yes versions=no perms=1 at-start=yes kind=team
mount "Club" trash=yes versions=yes perms=5 at-start=yes kind=team
---
web mkdir "d1"
web create "Team/n3" c2
web create "d1/n4" c3
fault "Lap" db-deleted
fault "Lap" restore-under-write
"Lap" edit "d1/n4" c8
"Lap" rename "d1" "Team/d9"
settle
"#;
const SEED_15013: &str = r#"hearth-sync-scenario 2
seed 15013
device "Lap" hfsplus +46800
mount "Club" trash=yes versions=no perms=31 at-start=yes kind=share
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Club/n2" c4
fault "Lap" offline
"Lap" rename "Club/n2" "Club/n3"
fault "Lap" db-deleted
settle
"Lap" edit "Club/n3" c14
settle
"#;

#[test]
fn seed_15829_a_device_knows_a_mount_it_synced_since_its_lost_database() {
    passes_text(SEED_15829);
    passes_text(SEED_15013);
}

// The proof on 5cfde52, span 16000.

/// Seed 17014 (I10 reported wrongly; a checker fault of contract (p)):
/// Lap's `d9` was refused `e2ee_required`, made on Hearth once the policy
/// was lifted, and then renamed on the web to a name NTFS refuses, so
/// Lap kept it as one end of a pair. The check still wanted the folder
/// listed `e2ee_required` when the policy came back: a refused create
/// that Hearth has since carried out is an ordinary folder of Hearth's
/// (`check_e2ee_refusals`). The rule narrowed; a refused folder never
/// made, unlisted, is still reported
/// (`contract_p_companion_a_repeat_or_a_missing_listing_is_reported`).
const SEED_17014: &str = r#"hearth-sync-scenario 2
seed 17014
device "Lap" ntfs +0
---
admin e2ee-required on
"Lap" mkdir "d9"
admin e2ee-required off
web rename "d9" "trailing "
admin e2ee-required on
settle
"#;

#[test]
fn seed_17014_a_refused_folder_hearth_made_later_is_an_ordinary_folder() {
    passes_text(SEED_17014);
}

/// Seed 17825 (I7 reported wrongly; a checker gap): offline, Lap's person
/// edited `d2/n2` while Desk moved it to `d2/n4`, a place Lap's disk
/// denies. The item waits: Lap keeps its edit at `d2/n2` pointing at
/// Hearth's `d2/n4`, listed `denied`, as at a refused path. The version
/// check now lets the edit wait where Hearth holds the replaced content
/// under a path the device denies (`Unsent::held_under`). The rule
/// narrowed: without the denied path the edit goes up, and Hearth
/// keeping the old content is reported.
const SEED_17825: &str = r#"hearth-sync-scenario 2
seed 17825
device "Lap" ntfs +19800
device "Desk" ext4 -18000
---
web mkdir "d2"
web create "d2/n2" c3
fault "Lap" offline
"Desk" rename "d2/n2" "d2/n3"
"Desk" rename "d2/n3" "d2/n4"
fault "Lap" deny "d2/n4"
"Lap" edit "d2/n2" c15
settle
"#;

#[test]
fn seed_17825_an_edit_of_a_file_hearth_moved_to_a_denied_place_waits() {
    passes_text(SEED_17825);
}

#[test]
fn seed_17825_companion_without_the_denied_place_the_old_content_is_reported() {
    let text = SEED_17825.replace("fault \"Lap\" deny \"d2/n4\"\n", "");
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            if let Some(k) = tree.entries.get_mut("d2/n4") {
                *k = Kind::File {
                    hash: "c3".into(),
                    mtime: 0,
                };
            }
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c3 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 16178 (I8; a stand-in fault): Lap moved `d1/n4` into a top folder
/// refused `e2ee_required` while Phone-1 moved it on Hearth; Lap's person
/// then renamed another file to `d1/n4`, which went up. The kept row of
/// the held-back item stayed at `d1/n4`, where the synced tree has no
/// folder of the item's new place to take it, and hid the new row. It
/// now goes to the entry's place on Hearth (`held_rows_give_way`). No
/// rule changed.
const SEED_16178: &str = r#"hearth-sync-scenario 2
seed 16178
device "Lap" hfsplus +46800
device "Phone-1" ext4 +46800
---
web mkdir "d1"
web mkdir "d2"
web create "d1/n3" c1
web create "d1/n4" c3
admin e2ee-required on
"Lap" mkdir "d7"
"Lap" rename "d1/n4" "d7/n6"
"Phone-1" rename "d1/n4" "d2/n7"
"Lap" rename "d1/n3" "d1/n8"
"Lap" rename "d1/n8" "d1/n4"
settle
"#;

#[test]
fn seed_16178_a_kept_row_gives_way_to_hearths_place_of_its_entry() {
    passes_text(SEED_16178);
}

// The proof on 5cfde52, spans 20000 to 33999 and 0 to 15999 again (some
// seeds there shrink anew to other shapes: their constants carry `_B`).

/// Seeds 21272, 26730, 30247, 30918, 9822, 13568 (second shape), 4299
/// (second shape) and 28211 (I10 and I3; a stand-in fault and a checker
/// gap): Hearth moved an item into a mount that waits for this device's
/// folder at its place (`mount_place_taken`). The mount is not synced on
/// this device while it waits: the device keeps its item where it is,
/// pointing at Hearth's place, and nothing is written into the mount, the
/// person's delete of it included (`hold_back`, by Hearth's paths too).
/// (Seed 28211 has an unsent edit below the moved folder, and its outcome
/// is the lead's ruling of 2026-12-04 since: the edit goes up as new in
/// home, `seed_28211_*` at the end of this file. It still passes here.)
/// The mount is listed once, as its root, on Hearth's side as on the
/// device's; the device's pointer is true where it points into such a
/// mount. The rule narrowed: the companion takes the mount's listing
/// away, and the pointer is reported.
const SEED_21272: &str = r#"hearth-sync-scenario 2
seed 21272
device "Phone-1" hfsplus -18000
mount "Team" trash=no versions=no perms=1 at-start=no kind=team
---
web mkdir "d1"
web create "d1/n2" c4
fault "Phone-1" offline
"Phone-1" mkdir "Team"
"Phone-1" create "Team/n4" c10
admin share-arrive "Team"
web rename "d1/n2" "Team/n5"
settle
"#;
const SEED_26730: &str = r#"hearth-sync-scenario 2
seed 26730
device "Lap" ntfs +19800
mount "Team" trash=no versions=yes perms=31 at-start=no kind=team
mount "Team (2)" trash=no versions=no perms=31 at-start=yes kind=share
---
web create "n1" c2
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/n3" c7
admin share-arrive "Team"
web rename "n1" "Team/n4"
settle
"#;
const SEED_30247: &str = r#"hearth-sync-scenario 2
seed 30247
device "Lap" apfs +46800
mount "Team" trash=yes versions=yes perms=1 at-start=no kind=team
---
web create "n1" c2
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/n3" c5
admin share-arrive "Team"
web rename "n1" "Team/n4"
settle
"#;
const SEED_30918: &str = r#"hearth-sync-scenario 2
seed 30918
device "Desk" apfs +0
device "Phone-1" ext4 +3600
mount "Team" trash=no versions=no perms=31 at-start=no kind=team
---
web mkdir "d2"
fault "Phone-1" offline
"Phone-1" mkdir "Team"
"Phone-1" create "Team/n3" c3
admin share-arrive "Team"
"Desk" rename "d2" "Team/d8"
settle
"#;
const SEED_9822: &str = r#"hearth-sync-scenario 2
seed 9822
device "Lap" ntfs +46800
mount "Team" trash=no versions=yes perms=5 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "n1" c2
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/n3" c13
admin share-arrive "Team"
web rename "n1" "Team/n1"
settle
"#;
const SEED_13568_B: &str = r#"hearth-sync-scenario 2
seed 13568
device "Lap" fat +46800
mount "Club" trash=no versions=no perms=31 at-start=no kind=team
---
fault "Lap" offline
"Lap" create "n1" c4
"Lap" mkdir "Club"
"Lap" create "Club/n3" c7
admin share-arrive "Club"
fault "Lap" online
web rename "n1" "Club/n1"
settle
"#;
const SEED_4299_B: &str = r#"hearth-sync-scenario 2
seed 4299
device "Lap" apfs +46800
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=team
mount "Team (2)" trash=no versions=no perms=31 at-start=yes kind=share
---
web mkdir "d1"
"Lap" create "Team/n3" c11
fault "Lap" db-deleted
"Lap" rename "d1" "Team/d13"
web rename "d1" "Team/d14"
settle
"#;
const SEED_28211: &str = r#"hearth-sync-scenario 2
seed 28211
device "Desk" apfs +3600
mount "Club" trash=yes versions=no perms=5 at-start=no kind=share
---
web mkdir "d1"
"Desk" rename "d1" "n2"
web create "n2/n3" c7
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
web rename "n2" "Club/n2"
"Desk" edit "n2/n3" c14
settle
"#;

#[test]
fn seed_21272_hearths_move_into_a_waiting_mount_waits() {
    for text in [
        SEED_21272,
        SEED_26730,
        SEED_30247,
        SEED_30918,
        SEED_9822,
        SEED_13568_B,
        SEED_4299_B,
        SEED_28211,
    ] {
        passes_text(text);
    }
}

#[test]
fn seed_21272_companion_a_pointer_into_a_mount_that_does_not_wait_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_21272).expect("the scenario"), |s| {
        s.devices
            .get_mut("Phone-1")
            .expect("device")
            .listed
            .retain(|_, r| r != "mount_place_taken");
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 23873 (I3, then I7; a stand-in fault and a checker gap): Phone-1's
/// person deleted a file of theirs that Desk had moved into a mount
/// waiting for Phone-1's folder; the stand-in sent the delete into the
/// mount. The delete now waits, and the version check lets it wait while
/// the mount does (`Unsent::held_under` the waiting mount's place). The
/// rule narrowed: without the mount's listing, at every step, the
/// content left on Hearth is reported.
const SEED_23873: &str = r#"hearth-sync-scenario 2
seed 23873
device "Desk" fat +19800
device "Phone-1" ext4 +19800
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
---
fault "Phone-1" offline
"Phone-1" create "n1" c3
"Phone-1" mkdir "Club"
"Phone-1" create "Club/n3" c4
admin share-arrive "Club"
settle
"Phone-1" rename "n1" "n4"
"Desk" rename "n4" "Club/n5"
"Phone-1" delete "n4"
settle
"#;

#[test]
fn seed_23873_a_delete_of_an_item_in_a_waiting_mount_waits() {
    passes_text(SEED_23873);
}

#[test]
fn seed_23873_companion_without_the_waiting_mount_the_content_left_is_reported() {
    let mut wrong = run(
        &Scenario::parse(SEED_23873).expect("the scenario"),
        Mutant::None,
    );
    for step in &mut wrong.steps {
        if let Some(dev) = step.after.devices.get_mut("Phone-1") {
            dev.listed.retain(|_, r| r != "mount_place_taken");
        }
    }
    assert!(
        reported(&wrong, Guarantee::I7, "content c3 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 21452 and 22805 (I9 reported wrongly; checker gaps): a folder
/// shut out at a mount's place after a lost database held a file of the
/// person's own whose content Hearth also has elsewhere. Moved out of the
/// folder (21452), or the folder let go when the mount moved away
/// (22805), each file in it goes up as a version of the person's own,
/// beside Hearth's (`check_versions`). The rule narrowed: a third file of
/// that content on Hearth is still reported.
const SEED_21452: &str = r#"hearth-sync-scenario 2
seed 21452
device "Lap" fat +3600
device "Desk" ext4 +19800
mount "Team" trash=no versions=no perms=5 at-start=yes kind=share
---
web create "Team/n2" c1
fault "Lap" root-vanish
"Desk" retype "Team/n2" c5
fault "Lap" db-deleted
settle
settle
"Lap" rename "Team/n2" "d9"
settle
"#;
const SEED_22805: &str = r#"hearth-sync-scenario 2
seed 22805
device "Phone-1" ext4 +19800
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=share
---
web create "Club/n2" c1
"Phone-1" edit "Club/n2" c3
fault "Phone-1" db-deleted
admin mount-move "Club" "Club d5"
settle
"#;

#[test]
fn seed_22805_a_shut_out_folders_files_go_up_as_the_persons_own() {
    passes_text(SEED_21452);
    passes_text(SEED_22805);
}

#[test]
fn seed_22805_companion_a_third_copy_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_22805).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                "third.txt".into(),
                Kind::File {
                    hash: "c1".into(),
                    mtime: 0,
                },
            );
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "content c1 on Hearth at most"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 22635 and 28987 (I10 reported wrongly; a checker gap of R6): the
/// folder a share left behind is the device's folder of it where the
/// device knew it: renamed by its person before the share left (22635),
/// or where it last synced the mount's root while another device moved
/// it on Hearth (28987) (`History::departed_folder`). Seed 24060 (a
/// stand-in fault): the person's rename of a departed folder after the
/// share left ends R6's watch; the listing ends and the folder syncs as
/// one of home. The companion is 24060 with the listing kept: reported.
const SEED_22635: &str = r#"hearth-sync-scenario 2
seed 22635
device "Desk" hfsplus +46800
mount "Club" trash=yes versions=yes perms=1 at-start=yes kind=share
---
admin mount-move "Club" "n1"
fault "Desk" offline
"Desk" rename "n1" "n2"
admin share-leave "Club"
settle
"#;
const SEED_28987: &str = r#"hearth-sync-scenario 2
seed 28987
device "Lap" fat +46800
device "Desk" apfs +46800
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=share
---
web mkdir "d1"
admin mount-move "Club" "n2"
fault "Lap" offline
"Desk" rename "n2" "d1/n2"
admin share-leave "Club"
settle
"#;
const SEED_24060: &str = r#"hearth-sync-scenario 2
seed 24060
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "Team (2)" trash=no versions=no perms=31 at-start=no kind=share
---
admin mount-move "Team" "n1"
admin share-leave "Team"
"Lap" rename "n1" "n2"
"Lap" create "n2/kk" c78
settle
"#;

#[test]
fn seed_22635_the_departed_folder_is_where_the_device_knew_it() {
    for text in [SEED_22635, SEED_28987, SEED_24060] {
        passes_text(text);
    }
}

#[test]
fn seed_22635_companion_a_folder_renamed_after_the_departure_listed_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_24060).expect("the scenario"), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("n2".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 24616 (I1; a stand-in fault and a checker gap of R6): offline, the
/// person moved `Café.txt` of home into a share's folder; the share left
/// and came back. The stand-in renumbered the moved folder with the
/// share's, and its home row read as the person's delete. An item of home
/// moved into a share's folder keeps its row and waits with the folder
/// while the share is away (`share_left_on`, `hold_back`), and Hearth's
/// old place is excused while the folder's listing stands, as for
/// R-E2EE-MOVE (`moved_into_held_folder`). The companion drops the
/// folder's listing at every step, and Hearth's old place is reported.
const SEED_24616: &str = r#"hearth-sync-scenario 2
seed 24616
device "Desk" hfsplus +46800
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/n2" c1
admin backend-retype "Team/n2" c4
web create "Cafe\u{301}.txt" c10
"Desk" retype "Caf\u{e9}.txt" c13
fault "Desk" offline
"Desk" rename "Caf\u{e9}.txt" "Team/n2/Caf\u{e9}.txt"
admin share-leave "Team"
admin share-arrive "Team"
settle
"#;

#[test]
fn seed_24616_an_item_moved_into_a_departing_share_waits_with_it() {
    passes_text(SEED_24616);
}

#[test]
fn seed_24616_companion_without_the_folders_listing_hearths_old_place_is_reported() {
    // A settled point while the share is away: the moved folder waits in
    // the departed one, and Hearth's `d1` is excused by that listing.
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"Desk\" ext4 +0\n\
                mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
                web mkdir \"d1\"\nweb mkdir \"Team/n2\"\nsettle\nfault \"Desk\" offline\n\
                \"Desk\" rename \"d1\" \"Team/n2/d1\"\nadmin share-leave \"Team\"\nsettle\n";
    passes_text(text);
    let mut wrong = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    for step in &mut wrong.steps {
        if let Some(dev) = step.after.devices.get_mut("Desk") {
            dev.listed.retain(|_, r| r != "no_longer_shared");
        }
    }
    assert!(
        reported(&wrong, Guarantee::I8, "the device to hold Hearth's"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 24360 and 33273 (I3; a stand-in fault): after a 412 `epoch` for
/// a restore, the stand-in sent the create of a top folder under the
/// encryption policy on the old epoch, before the resync
/// (`refuse_top_folders` now waits for the feed). No rule changed.
const SEED_24360: &str = r#"hearth-sync-scenario 2
seed 24360
device "Lap" apfs +46800
---
web mkdir "d2"
admin e2ee-required on
fault "Lap" restore-under-write
"Lap" create "n2" c7
settle
"#;
const SEED_33273: &str = r#"hearth-sync-scenario 2
seed 33273
device "Lap" ext4 +0
device "Desk" fat +3600
---
web mkdir "d1"
web mkdir "d2"
web create "d1/n3" c1
web rename "d2" "con.txt"
web create "con.txt/n5" c8
admin e2ee-required on
fault "Lap" restore-under-write
"Lap" edit "d1/n3" c10
settle
admin e2ee-required off
settle
"#;

#[test]
fn seed_24360_no_create_on_a_past_epoch() {
    passes_text(SEED_24360);
    passes_text(SEED_33273);
}

/// Seed 11212, second shape (I10; a checker fault and a stand-in fault):
/// a replaced root its person confirmed starts with an empty synced tree,
/// and knows no mount's folder; the person's new `Team` met the returning
/// share and takes its place (`History::known_mounts`, `Dev::known_mounts`
/// forget on that confirmation). Seed 14680, second shape, passes by
/// R-E2EE-MOVE. No rule narrowed beyond the first shape's companion.
const SEED_11212_B: &str = r#"hearth-sync-scenario 2
seed 11212
device "Lap" apfs +46800
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=share
---
confirm "Lap"
admin share-leave "Team"
fault "Lap" root-replaced
confirm "Lap"
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/n2" c68
admin share-arrive "Team"
settle
"#;
const SEED_14680_B: &str = r#"hearth-sync-scenario 2
seed 14680
device "Lap" fat +3600
---
admin e2ee-required on
"Lap" mkdir "d5"
"Lap" mkdir "d7"
"Lap" retype "d5" c68
"Lap" rename "d5" "d7/n3"
web rename "d5" "COM1"
settle
"#;

#[test]
fn seed_11212_b_a_confirmed_new_root_knows_no_mount() {
    passes_text(SEED_11212_B);
    passes_text(SEED_14680_B);
}

/// Seed 32975, second shape (I7 reported wrongly; a checker gap of R8):
/// offline, the person moved `d2` into `d1` and made `d1` a file, while
/// the web moved `d2/n3` into a share. On Hearth the folder deleted with
/// the file is `d2`: R8's folder is now every place the deleted folder
/// stands for (`folder_places`). The rule narrowed: in the companion the
/// web's move stays inside `d2`, and the file on Hearth is reported.
const SEED_32975_B: &str = r#"hearth-sync-scenario 2
seed 32975
device "Desk" ntfs +46800
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c2
fault "Desk" offline
web rename "d2/n3" "Club/n5"
"Desk" rename "d2" "d1/d11"
"Desk" retype "d1" c70
settle
"#;

/// Seed 14398 (I7 reported wrongly; a fault of that very change): the
/// person deleted `D1` on APFS, which is the disk's `d1`; the folder's
/// places must start from the folder as the disk stores it.
const SEED_14398: &str = r#"hearth-sync-scenario 2
seed 14398
device "Lap" apfs +3600
device "Desk" ntfs +0
device "Phone-1" hfsplus +0
mount "Club" trash=yes versions=no perms=31 at-start=yes kind=share
mount "Team (2)" trash=yes versions=no perms=31 at-start=yes kind=share
---
web mkdir "d1"
web create "n2" c5
"Phone-1" copy "n2" "d1/n3"
fault "Lap" offline
"Desk" rename "d1/n3" "Team (2)/n3"
"Lap" delete "n2"
"Lap" delete "D1"
settle
"#;

#[test]
fn seed_32975_b_r8_knows_the_deleted_folder_by_its_place_on_hearth() {
    passes_text(SEED_32975_B);
    passes_text(SEED_14398);
    passes_text(SEED_32975_C);
}

#[test]
fn seed_32975_b_companion_a_move_inside_the_folder_earns_no_r8() {
    let text = SEED_32975_B.replace(
        "web rename \"d2/n3\" \"Club/n5\"",
        "web rename \"d2/n3\" \"d2/n5\"",
    );
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                "Club/n5".into(),
                Kind::File {
                    hash: "c2".into(),
                    mtime: 0,
                },
            );
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c2 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 20841 (I10; a fault of the merge, R18): a folder of a read-only
/// share that Hearth made a file, moved by the person into home, was
/// listed `read_only_move`, as if Hearth still had it at the old place.
/// The source's rights hold a moved item only while Hearth has it
/// (`reconcile`, stage 3); decision table
/// `permissions_a_move_out_of_a_read_only_folder_of_an_item_hearth_deleted`.
const SEED_20841: &str = r#"hearth-sync-scenario 2
seed 20841
device "Desk" apfs +19800
device "Phone-1" ntfs -18000
mount "Club" trash=yes versions=yes perms=1 at-start=yes kind=share
---
"Phone-1" mkdir "d6"
web mkdir "Club/n3"
"Desk" create "Club/n3/n4" c18
web retype "Club/n3" c22
"Desk" mkdir "d6/n4"
"Desk" rename "Club/n3" "d6/n4/n5"
settle
"#;

#[test]
fn seed_20841_a_move_out_of_a_read_only_share_of_what_hearth_retyped() {
    passes_text(SEED_20841);
}

/// Seed 3272, second shape (I10; a stand-in fault and a checker gap of
/// R-E2EE-MOVE): on NTFS Lap's new `d1/KK` (a Kelvin sign) and the web's
/// `d1/kk` clashed, and Lap then moved `d1` into a folder refused
/// `e2ee_required`. The merge's `name_clash` of Hearth's `kk` stayed. What
/// Hearth has in the old place of a folder that waits is covered by the
/// folder's one listing: the stand-in gives it no listing of the merge's
/// (`held_whole`), and I8 excuses it by the folder above it
/// (`hearth_item_excused`). The companion drops the folder's listing at
/// every step, and Hearth's `d1/kk` is reported.
const SEED_3272_B: &str = r#"hearth-sync-scenario 2
seed 3272
device "Lap" ntfs +3600
---
web mkdir "d1"
admin e2ee-required on
"Lap" mkdir "d9"
"Lap" create "d1/K\u{212a}" c19
web create "d1/kk" c20
"Lap" rename "d1" "d9/d14"
settle
"#;

#[test]
fn seed_3272_b_what_hearth_has_in_a_waiting_folders_old_place_is_covered() {
    passes_text(SEED_3272_B);
}

#[test]
fn seed_3272_b_companion_without_the_folders_listing_it_is_reported() {
    let mut wrong = run(
        &Scenario::parse(SEED_3272_B).expect("the scenario"),
        Mutant::None,
    );
    for step in &mut wrong.steps {
        if let Some(dev) = step.after.devices.get_mut("Lap") {
            dev.listed.retain(|_, r| r != "e2ee_required");
        }
    }
    assert!(
        reported(&wrong, Guarantee::I8, "the device to hold Hearth's"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 16717 and 17014, second shapes (the proof on 8a37b8e): the
/// stand-in now makes its refused creates after the round has read the
/// feed, on the epochs it gives, and with the round's own copy of the
/// device brought up to date (16717: after a restore a round that skipped
/// the refusal made the folder unrefused under the policy); and a refused
/// folder Hearth made later is an ordinary one, also where the person's
/// file made in it ended the retry count first (17014). With them, seed
/// 33273 waits across a settled point after a restore, and the copies the
/// restore allows of what waits in a refused folder last until it goes up
/// (`check_versions`); its companion: copies beyond those are reported.
const SEED_16717: &str = r#"hearth-sync-scenario 2
seed 16717
device "Lap" fat +46800
device "Phone-1" ntfs +3600
---
web mkdir "d1"
fault "Lap" stall 1
admin e2ee-required on
fault "Phone-1" offline
admin restore
settle
"#;
const SEED_17014_B: &str = r#"hearth-sync-scenario 2
seed 17014
device "Lap" ntfs +0
---
admin e2ee-required on
"Lap" mkdir "d9"
"Lap" create "d9/n2" c15
admin e2ee-required off
web rename "d9" "trailing "
admin e2ee-required on
settle
"#;

#[test]
fn seed_16717_a_refused_create_waits_for_the_feed_and_is_refused() {
    passes_text(SEED_16717);
    passes_text(SEED_17014_B);
    passes_text(SEED_33273);
}

#[test]
fn seed_16717_companion_more_copies_after_the_restore_are_reported() {
    // (Copies beyond every disk's and the restored Hearth's.)
    let wrong = last_settled_changed(&Scenario::parse(SEED_33273).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            for name in ["third.txt", "fourth.txt", "fifth.txt"] {
                tree.entries.insert(
                    name.into(),
                    Kind::File {
                        hash: "c8".into(),
                        mtime: 0,
                    },
                );
            }
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "content c8 on Hearth at most"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 32975, third shape (I7 reported wrongly; the proof on 914c1b5):
/// the web also renamed `d2` to `d10` after moving `d2/n3` out of it, so
/// the deleted folder's place on Hearth no longer named the folder the
/// file had left. R8 now knows the folders at both ends of a move by
/// their entries as well as their paths (`places_above`, `folder_places`).
const SEED_32975_C: &str = r#"hearth-sync-scenario 2
seed 32975
device "Desk" ntfs +46800
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c2
fault "Desk" offline
web rename "d2/n3" "Club/n5"
web rename "d2" "d10"
"Desk" rename "d2" "d1/d11"
"Desk" retype "d1" c70
settle
"#;

/// Seed 28085 (I10 reported wrongly; a checker gap of the lead's
/// `mount_place_taken`): the web made an engine-named folder in a mount
/// that waits for Desk's folder at its place. That mount is not synced on
/// Desk, and its one listing covers what is in it
/// (`unlisted_engine_names`). The rule narrowed: without the mount's
/// listing on Hearth's side, the engine name is reported unlisted.
const SEED_28085: &str = r#"hearth-sync-scenario 2
seed 28085
device "Desk" ext4 +19800
mount "Team" trash=yes versions=yes perms=5 at-start=no kind=team
---
fault "Desk" offline
"Desk" mkdir "Team"
"Desk" create "Team/n2" c71
admin share-arrive "Team"
web mkdir "Team/x.hearthtmp"
settle
"#;

#[test]
fn seed_28085_a_waiting_mounts_listing_covers_an_engine_name_in_it() {
    passes_text(SEED_28085);
}

#[test]
fn seed_28085_companion_without_the_mounts_listing_the_engine_name_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_28085).expect("the scenario"), |s| {
        s.devices
            .get_mut("Desk")
            .expect("device")
            .listed
            .retain(|at, _| !matches!(at, hearth_sync_model::trace::ListedAt::Hearth(_)));
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed as engine_name"),
        "{}",
        all_found(&wrong)
    );
}

// The fourth review of the model (docs/reviews/2026-12-01-model.md on
// origin/review-model4): its probes and mutants, each as a regression,
// both ways.

/// `device`'s engine sends `kind`, answered `outcome`, with nothing
/// changed: a step to splice into a run (the snapshot it ends at is the
/// one before it).
fn request_step(
    device: &str,
    kind: hearth_sync_model::trace::RequestKind,
    outcome: hearth_sync_model::trace::Outcome,
    after: Snapshot,
) -> hearth_sync_model::trace::Step {
    hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: device.into(),
            action: hearth_sync_model::trace::EngineAction::Request(
                hearth_sync_model::trace::Request { kind, outcome },
            ),
        },
        after,
    )
}

/// `t` with `n` copies of the request of step `of` spliced in right
/// after step `at`, each changing nothing.
fn request_again(t: &Trace, of: usize, at: usize, n: usize) -> Trace {
    let Event::Engine {
        device,
        action: hearth_sync_model::trace::EngineAction::Request(r),
    } = &t.steps[of].event
    else {
        panic!("step {of} is no request");
    };
    let mut wrong = t.clone();
    let now = t.steps[at].after.clone();
    for _ in 0..n {
        wrong.steps.insert(
            at + 1,
            request_step(device, r.kind.clone(), r.outcome.clone(), now.clone()),
        );
    }
    wrong
}

/// How many violations of `g` naming `words` the checkers find in `t`.
fn count_reported(t: &Trace, g: Guarantee, words: &str) -> usize {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .filter(|v| v.guarantee == g && v.expected.contains(words))
        .count()
}

/// The steps of `t` whose request Hearth refused `e2ee_required`.
fn e2ee_refusals(t: &Trace) -> Vec<usize> {
    t.steps
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            matches!(&s.event, Event::Engine { action: hearth_sync_model::trace::EngineAction::Request(r), .. }
                if r.outcome == hearth_sync_model::trace::Outcome::Refused(403, "e2ee_required".into()))
        })
        .map(|(i, _)| i)
        .collect()
}

const NOTHING_IN_A_TAKEN_PLACE: &str = "nothing in a folder that takes a mount's place";

/// The fourth review's finding 1, probe A: the person deleted a departed
/// share's folder, the device saw it gone at a settled point, and later
/// made a new `Team` with a file of their own; the share comes back. The
/// device knew the old folder as the mount's, not this one (the lead's
/// ruling: "only if the device knew it as that mount's folder before"),
/// so the new folder takes the place: listed, untouched, nothing of it
/// uploaded into the share. Fixed at the root: a device's knowledge is
/// kept by the folder (`History::knows_folder`), ended when it leaves the
/// disk; and the stand-in let go of the deleted folder's stale
/// `no_longer_shared` listing, which had let the new folder merge in
/// (`let_go_of_departed_moved`, seed 53819).
const PROBE_A: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/a" c1
settle
admin share-leave "Team"
settle
"Lap" delete "Team"
settle
fault "Lap" offline
"Lap" mkdir "Team"
"Lap" create "Team/p" c9
admin share-arrive "Team"
settle
"#;

#[test]
fn review4_finding_1_probe_a_a_new_folder_at_a_departed_place_takes_it() {
    passes_text(PROBE_A);
    let t = run(
        &Scenario::parse(PROBE_A).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert!(end.server.tree.get("Team/p").is_none(), "nothing uploaded");
}

#[test]
fn review4_finding_1_probe_a_companion_the_upload_into_the_share_is_reported() {
    let t = run(
        &Scenario::parse(PROBE_A).expect("the scenario"),
        Mutant::None,
    );
    let wrong = with_upload(&t, "Lap", "Team/p", "c9");
    assert!(
        reported(&wrong, Guarantee::I3, NOTHING_IN_A_TAKEN_PLACE),
        "{}",
        all_found(&wrong)
    );
}

/// The fourth review's finding 1, probe B (contract (o)): the mount moves
/// onto the name of a folder the person made offline, with a file of
/// their own. The device knew `Team` as the mount's folder, never `Ours`:
/// `Ours` takes the place, listed on both ends, and the pair ties the
/// mount's root to the folder the device knew (`Team`, `other_name`).
const PROBE_B: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/a" c1
settle
fault "Lap" offline
"Lap" mkdir "Ours"
"Lap" create "Ours/p" c9
admin mount-move "Team" "Ours"
settle
"#;

#[test]
fn review4_finding_1_probe_b_a_mount_moved_onto_a_persons_folder_waits() {
    passes_text(PROBE_B);
    let t = run(
        &Scenario::parse(PROBE_B).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    let lap = &end.devices["Lap"];
    assert_eq!(
        lap.listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Ours".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert!(end.server.tree.get("Ours/p").is_none(), "nothing uploaded");
}

#[test]
fn review4_finding_1_probe_b_companion_a_merge_into_the_mount_is_reported() {
    let sc = Scenario::parse(PROBE_B).expect("the scenario");
    let wrong = with_upload(&run(&sc, Mutant::None), "Lap", "Ours/p", "c9");
    assert!(
        reported(&wrong, Guarantee::I3, NOTHING_IN_A_TAKEN_PLACE),
        "{}",
        all_found(&wrong)
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
}

/// The fourth review's note 12, probe C, and the lead's ruling on it:
/// offline, the person deletes the synced mount folder and makes a new
/// folder of the same name with a file of their own, before the device
/// observes anything. "The engine detects moves by file identity, so the
/// new folder is not the folder the device knew. It is listed
/// `mount_place_taken`, left untouched, with nothing uploaded into the
/// share." The checker accepts exactly that: the listing is true
/// (`History::folder_stands_for`: the synced row at the place was made
/// for the old folder), the window is not exact
/// (`outcome::mount_folder_replaced`), and an upload or a missing listing
/// is reported.
const PROBE_C: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/a" c1
settle
fault "Lap" offline
"Lap" delete "Team"
"Lap" mkdir "Team"
"Lap" create "Team/p" c9
settle
"#;

#[test]
fn review4_probe_c_a_mount_folder_deleted_and_made_again_is_the_persons() {
    passes_text(PROBE_C);
    let sc = Scenario::parse(PROBE_C).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert!(end.server.tree.get("Team/p").is_none(), "nothing uploaded");
    let wrong = with_upload(&t, "Lap", "Team/p", "c9");
    assert!(
        reported(&wrong, Guarantee::I3, NOTHING_IN_A_TAKEN_PLACE),
        "{}",
        all_found(&wrong)
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
}

/// Probe C's companion, read again by the lead's ruling of 2026-12-02 (a
/// mount's folder the person deletes on the device): without the new
/// folder the delete is never sent, nothing of the mount leaves Hearth or
/// comes back down, and the mount is listed `mount_root_missing`, once.
/// The window is no longer exact (the merge would delete the mount); the
/// ruling's own checks judge it. Its companions: the delete sent, and the
/// listing dropped, are each reported.
#[test]
fn review4_probe_c_companion_the_delete_alone_is_never_sent() {
    let text = PROBE_C.replace("\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/p\" c9\n", "");
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Hearth("Team".into()))
            .map(String::as_str),
        Some("mount_root_missing")
    );
    assert!(
        end.server.tree.get("Team/a").is_some(),
        "the share keeps its file"
    );
    assert!(
        end.devices["Lap"].tree.get("Team").is_none(),
        "not downloaded back"
    );
    let wrong = with_folder_deleted(&t, "Lap", "Team");
    assert!(
        reported(&wrong, Guarantee::I3, "a mount's root is never deleted"),
        "{}",
        all_found(&wrong)
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_root_missing"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 53819 (I10; a stand-in fault, the fourth review's finding 2): Lap
/// followed the mount's move to `n1`, the share left, and the person
/// deleted `n1`; the stand-in kept listing it `no_longer_shared`. R6's
/// listing ends with the folder: deleted, made a file or moved away
/// (`let_go_of_departed_moved`). No rule narrowed; the companion moves
/// the folder away instead, and it syncs as the person's own.
const SEED_53819: &str = r#"hearth-sync-scenario 2
seed 53819
device "Lap" apfs -18000
mount "Club" trash=yes versions=no perms=5 at-start=yes kind=share
---
admin mount-move "Club" "n1"
admin share-leave "Club"
"Lap" delete "n1"
settle
"#;

#[test]
fn seed_53819_a_deleted_departed_folder_is_listed_no_more() {
    passes_text(SEED_53819);
    let text = SEED_53819.replace("\"Lap\" delete \"n1\"", "\"Lap\" rename \"n1\" \"n9\"");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        end.devices["Lap"].listed.is_empty(),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// Seed 52979 (I10; a disagreement of two of the model's readings, the
/// fourth review's finding 2): offline, the person moved the mount's
/// folder into `d2/n2` and renamed `d2` to an ignored name; then the
/// share left. By R16 and R21 a name outside sync is never listed: the
/// folder left sync before the share left. `History::departed_folder`
/// now stops at such names, and the stand-in lists nothing there
/// (`share_left_on`). The reading narrowed; its companions: the listing
/// is reported, and without the ignored name the folder is the departed
/// share's, listed.
const SEED_52979: &str = r#"hearth-sync-scenario 2
seed 52979
device "Lap" ntfs +3600
mount "Club" trash=yes versions=yes perms=1 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c5
web retype "d2/n2" c6
admin mount-move "Club" "n3"
fault "Lap" offline
"Lap" rename "n3" "d2/n2/d12"
"Lap" rename "d2" "~$lock.docx"
admin share-leave "Club"
settle
"#;

#[test]
fn seed_52979_a_departed_folder_under_an_ignored_name_is_not_listed() {
    passes_text(SEED_52979);
    let sc = Scenario::parse(SEED_52979).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("~$lock.docx/n2/d12".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "names outside sync in no listing"),
        "{}",
        all_found(&wrong)
    );
}

#[test]
fn seed_52979_companion_in_sync_the_folder_is_the_departed_shares() {
    let text = SEED_52979.replace("\"Lap\" rename \"d2\" \"~$lock.docx\"\n", "");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device(
                "d2/n2/d12".into()
            ))
            .map(String::as_str),
        Some("no_longer_shared"),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// Seed 53875 (I10; a checker fault, the fourth review's finding 2): Hearth
/// renamed `d2` to a name NTFS cannot hold and lost `n2` behind its back;
/// Lap keeps `d2` as one end of a pair and, having no trash, keeps
/// `d2/n2` listed `no_trash` (R52). The truth rule mapped the device's
/// path through the pair before looking for the synced row, which is
/// still at the device's own place. It now looks at both. The rule
/// widened by the row's place only; the companion: a content Hearth kept
/// makes the listing untrue.
const SEED_53875: &str = r#"hearth-sync-scenario 2
seed 53875
device "Lap" ntfs +46800
---
web mkdir "d2"
web create "d2/n2" c5
fault "Lap" offline
web rename "d2" "a<b"
admin backend-delete "a<b/n2"
fault "Lap" no-trash
settle
"#;

/// (Since the owner's ruling of 2026-12-06, "Hearth is source of truth",
/// the backend's removal from home is Hearth's state: Lap's `d2/n2`
/// leaves, nothing is held `no_trash`, and the run passes; the companion's
/// rule, a hold on home, is gone with the hold.)
#[test]
fn seed_53875_a_no_trash_rows_place_is_the_devices_own_too() {
    passes_text(SEED_53875);
}

/// Under the policy, Lap makes `Secret` with a file deep inside; the
/// stand-in's create is refused once and never sent again.
const E2EE_DEEP: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
---
admin e2ee-required on
"Lap" mkdir "Secret"
"Lap" mkdir "Secret/sub"
"Lap" create "Secret/sub/x" c1
settle
"Lap" edit "Secret/sub/x" c2
settle
"#;

/// Seed 215065, and no more than it (ruled 2026-12-22): a folder refused
/// `e2ee_required`, the device's database lost, its create sent and the
/// answer lost, and sent again: the device had heard of no refusal. The
/// same without the loss of the database is reported, and so is a send
/// after the new engine heard the refusal.
#[test]
fn seed_215065_a_refusal_no_engine_heard_allows_the_send_again() {
    let t = run(
        &Scenario::parse(E2EE_DEEP).expect("the scenario"),
        Mutant::None,
    );
    let refusal = *e2ee_refusals(&t).first().expect("the refusal");
    let mut lost = t.steps[refusal].clone();
    if let Event::Engine {
        action: hearth_sync_model::trace::EngineAction::Request(r),
        ..
    } = &mut lost.event
    {
        r.outcome = hearth_sync_model::trace::Outcome::Failed;
    }
    let mut gone = t.steps[refusal].clone();
    gone.event = Event::Fault {
        device: "Lap".into(),
        fault: hearth_sync_model::scenario::FaultOp::DbDeleted,
    };
    let refused = t.steps[refusal].clone();
    let after = |more: &[&hearth_sync_model::trace::Step]| {
        let mut wrong = t.clone();
        let more = more.iter().map(|s| (*s).clone());
        let at = refusal + 1;
        drop(wrong.steps.splice(at..at, more));
        count_reported(
            &wrong,
            Guarantee::I7,
            "retried only once on each policy item",
        )
    };
    assert_eq!(after(&[&gone, &lost, &refused]), 0, "never heard");
    assert_eq!(after(&[&gone, &lost, &lost, &refused]), 0, "lost twice");
    assert_eq!(after(&[&gone, &lost, &refused, &refused]), 1, "heard");
    assert_eq!(after(&[&gone, &refused, &lost]), 1, "heard, then lost");
    assert_eq!(after(&[&lost]), 1, "no database lost");
}

/// The fourth review's finding 3, probes E and E2 (contract (q), 6.6 rule
/// 10: "Nothing else retries these items"): an act of the person inside
/// the refused folder leaves the same folder, refused, and allows no
/// retry. The create sent again after the edit inside is reported, every
/// time. Its companion: an act at the folder (moved away and back) makes
/// it a new folder, whose create is new.
#[test]
fn review4_finding_3_an_act_inside_the_refused_folder_allows_no_retry() {
    passes_text(E2EE_DEEP);
    let t = run(
        &Scenario::parse(E2EE_DEEP).expect("the scenario"),
        Mutant::None,
    );
    let refusal = *e2ee_refusals(&t).first().expect("the refusal");
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Person {
                    act: hearth_sync_model::scenario::Act::Edit { .. },
                    ..
                }
            )
        })
        .expect("the edit");
    for n in [1, 5] {
        let wrong = request_again(&t, refusal, edit, n);
        assert_eq!(
            count_reported(
                &wrong,
                Guarantee::I7,
                "retried only once on each policy item"
            ),
            n,
            "{}",
            all_found(&wrong)
        );
    }
    let moved = E2EE_DEEP.replace(
        "\"Lap\" edit \"Secret/sub/x\" c2",
        "\"Lap\" rename \"Secret\" \"S2\"\n\"Lap\" rename \"S2\" \"Secret\"",
    );
    passes_text(&moved);
    let t = run(
        &Scenario::parse(&moved).expect("the scenario"),
        Mutant::None,
    );
    let refusal = *e2ee_refusals(&t).first().expect("the refusal");
    let back = t
        .steps
        .iter()
        .rposition(|s| {
            matches!(
                &s.event,
                Event::Person {
                    act: hearth_sync_model::scenario::Act::Rename { .. },
                    ..
                }
            )
        })
        .expect("the move back");
    assert!(
        e2ee_refusals(&t).iter().any(|i| *i > back && *i > refusal),
        "the folder made anew is sent once more"
    );
}

/// The fourth review's finding 4, probes D and E3: "A folder refused with
/// `e2ee_required` is listed once, as the folder ... The items inside it
/// are held by that one listing and are NOT listed separately." The
/// stand-in listed `Secret/.htaccess` `name_refused:reserved` inside; it
/// lists only the folder now (`listed_once`), and any listing inside such
/// a folder, or inside a departed share's folder (R6, "listed once"), is
/// untrue (`Listings::inside_folder_held_whole`).
#[test]
fn review4_finding_4_a_folder_held_whole_is_listed_once() {
    let text = E2EE_DEEP.replace(
        "settle\n\"Lap\" edit \"Secret/sub/x\" c2\n",
        "\"Lap\" create \"Secret/.htaccess\" c3\n",
    );
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"].listed.len(),
        1,
        "{:?}",
        end.devices["Lap"].listed
    );
    for (inside, why) in [
        ("Secret/.htaccess", "name_refused:reserved"),
        ("Secret/sub", "holds_listed"),
    ] {
        let wrong = last_settled_changed(&sc, |s| {
            s.devices.get_mut("Lap").expect("device").listed.insert(
                hearth_sync_model::trace::ListedAt::Device(inside.into()),
                why.into(),
            );
        });
        assert!(
            reported(&wrong, Guarantee::I10, "true of this item"),
            "{inside}: {}",
            all_found(&wrong)
        );
    }
    // R6 the same: nothing inside a departed share's folder is listed.
    let departed = "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
        web create \"Team/.htaccess\" c1\nsettle\nadmin share-leave \"Team\"\nsettle\n";
    passes_text(departed);
    let wrong = last_settled_changed(&Scenario::parse(departed).expect("the scenario"), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("Team/.htaccess".into()),
            "name_refused:reserved".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// The fourth review's finding 5 (mutants K4, K5): contract (q)'s retry
/// "once after a listing of the home mount", for each listing of home: a
/// lost database on the device that holds the refusal, a restore, an
/// expired cursor. One retry after it is accepted, a second reported.
#[test]
fn review4_finding_5_one_retry_after_each_listing_of_home() {
    for listing in [
        "fault \"Lap\" db-deleted",
        "admin restore",
        "admin cursor-expire",
    ] {
        let text = format!(
            "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n---\n\
             admin e2ee-required on\n\"Lap\" mkdir \"Secret\"\n\"Lap\" create \"Secret/a\" c1\n\
             settle\n{listing}\nsettle\n"
        );
        passes_text(&text);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let refusals = e2ee_refusals(&t);
        let first = *refusals.first().expect("the refusal");
        let event = t
            .steps
            .iter()
            .rposition(|s| match &s.event {
                Event::Admin(a) => matches!(
                    a,
                    hearth_sync_model::scenario::AdminOp::Restore
                        | hearth_sync_model::scenario::AdminOp::CursorExpire
                ),
                Event::Fault { fault, .. } => {
                    matches!(fault, hearth_sync_model::scenario::FaultOp::DbDeleted)
                }
                _ => false,
            })
            .expect("the listing of home");
        let made = refusals.iter().filter(|i| **i > event).count();
        assert!(made <= 1, "{listing}: {made} retries");
        let one = request_again(&t, first, event, 1 - made);
        assert_eq!(
            count_reported(&one, Guarantee::I7, "retried only once on each policy item"),
            0,
            "{listing}: {}",
            all_found(&one)
        );
        let two = request_again(&t, first, event, 2 - made);
        assert_eq!(
            count_reported(&two, Guarantee::I7, "retried only once on each policy item"),
            1,
            "{listing}: {}",
            all_found(&two)
        );
    }
}

/// The fourth review's finding 6, probe J (R6's upload watch): offline,
/// the person renamed the share's folder to `n2`, and the share left. The
/// listing of `n2` is true where the device knew the folder
/// (`History::departed_folder`, seed 22635), and so is the watch now: an
/// upload from `n2` is reported.
const PROBE_J: &str = r#"hearth-sync-scenario 2
seed 0
device "Desk" ext4 +0
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Club/a" c1
settle
fault "Desk" offline
"Desk" rename "Club" "n2"
admin share-leave "Club"
settle
"#;

#[test]
fn review4_finding_6_probe_j_an_upload_from_a_renamed_departed_folder() {
    passes_text(PROBE_J);
    let t = run(
        &Scenario::parse(PROBE_J).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Desk"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("n2".into()))
            .map(String::as_str),
        Some("no_longer_shared")
    );
    let wrong = with_upload(&t, "Desk", "n2/a", "c1");
    assert!(
        reported(&wrong, Guarantee::I10, "departed share's folder uploaded"),
        "{}",
        all_found(&wrong)
    );
}

/// The fourth review's finding 7, probe F, and mutant K13: "the name
/// refusal wins. A folder listed for its name is never sent, so the e2ee
/// check skips it." Seed 2963's folder ` ` listed `e2ee_required` instead
/// is untrue (Hearth never answered it so). And an engine that sends the
/// create all the same, is refused `e2ee_required`, and lists the folder
/// for its name is accepted by the e2ee check: the skip is judged.
#[test]
fn review4_finding_7_the_name_refusal_wins_both_ways() {
    let sc = Scenario::parse(SEED_2963).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        let listed = &mut s.devices.get_mut("Phone-1").expect("device").listed;
        for why in listed.values_mut() {
            "e2ee_required".clone_into(why);
        }
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
    let t = run(&sc, Mutant::None);
    let policy = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Admin(_)))
        .expect("the policy");
    let mut sent = t.clone();
    sent.steps.insert(
        policy + 1,
        request_step(
            "Phone-1",
            hearth_sync_model::trace::RequestKind::Write(hearth_sync_model::trace::Write {
                op: hearth_sync_model::trace::WriteOp::Mkdir,
                path: " ".into(),
                entry: None,
                condition: Some(hearth_sync_model::trace::Condition::Absent),
                before: None,
                epochs: None,
            }),
            hearth_sync_model::trace::Outcome::Refused(403, "e2ee_required".into()),
            t.steps[policy].after.clone(),
        ),
    );
    assert_eq!(
        count_reported(&sent, Guarantee::I10, "listed e2ee_required, once"),
        0,
        "{}",
        all_found(&sent)
    );
}

/// The fourth review's finding 8, mutant K9 (R8: the survivor must have
/// been moved out of the deleted folder). Offline, Lap moves `y` to `z`;
/// the web moves `y` into `d` and deletes `d`. Lap's move was not out of
/// the folder: row D, the delete applies, and the content goes to
/// Hearth's trash. The run one change away keeps `z` on Hearth: reported.
#[test]
fn review4_finding_8_k9_r8_needs_a_move_out_of_the_folder() {
    // (Desk's own new file makes the window one the exact statement
    // leaves to the general one, where R8's allowance is granted.)
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
        device \"Desk\" ext4 +0\n---\n\
        web mkdir \"d\"\nweb create \"y\" c1\nsettle\nfault \"Lap\" offline\n\
        \"Lap\" rename \"y\" \"z\"\nweb rename \"y\" \"d/x\"\nweb delete \"d\"\n\
        \"Desk\" create \"other\" c5\nsettle\n";
    passes_text(text);
    let sc = Scenario::parse(text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("z").is_none(), "row D: deleted");
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                "z".into(),
                Kind::File {
                    hash: "c1".into(),
                    mtime: 1_795_615_402_000_000,
                },
            );
            tree.ids.insert("z".into(), 9_999);
        });
    });
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I7),
        "{}",
        all_found(&wrong)
    );
}

/// The fourth review's finding 8, mutant K11 (`History::departed_at`: a
/// mount now at a departed place is the departed one's return only by
/// identity). The third review's probe p2 with only Hearth's place known:
/// Lap lost its database before the share left, so its synced tree held
/// no root there. Mount `Team` is placed at the departed `Team (2)`: it is
/// something else, and Lap's folder stays the departed share's, listed.
#[test]
fn review4_finding_8_k11_another_mount_at_a_place_only_hearth_knew() {
    let text = ANOTHER_MOUNT_AT_A_DEPARTED_FOLDER.replace(
        "settle\nadmin share-leave \"Team (2)\"\n",
        "settle\nfault \"Lap\" offline\nfault \"Lap\" db-deleted\nadmin share-leave \"Team (2)\"\n",
    );
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device(
                "Team (2)".into()
            ))
            .map(String::as_str),
        Some("no_longer_shared"),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// The fourth review's finding 8, mutant K18 (MQ12's "due" on Hearth's
/// side: the device's row gone or changed on the disk when the pause was
/// shown). Sixty files in `d` and sixty in `e`; offline, A's person
/// deletes `d`; A pauses and is confirmed, and deletes `d`'s files on
/// Hearth as approved. The run one change away: A's engine also deletes
/// `e`'s sixty on Hearth, whose rows were unchanged on its disk at the
/// pause. Not due then, those count afresh and need a pause of their own.
#[test]
fn review4_finding_8_k18_an_unshown_hearth_side_loss_counts_afresh() {
    let mut ops = String::from("web mkdir \"d\"\nweb mkdir \"e\"\n");
    for i in 0..60 {
        let _ = writeln!(
            ops,
            "web create \"d/f{i}\" a{i}\nweb create \"e/f{i}\" b{i}"
        );
    }
    ops.push_str("settle\nfault \"A\" offline\n\"A\" delete \"d\"\nfault \"A\" online\nconfirm \"A\"\nsettle");
    let sc = scenario("device \"A\" ext4 +0", &ops);
    let t = run(&sc, Mutant::None);
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "A"), 1, "{}", all_found(&t));
    let wrong = before_last_settle(&t, "A", |start| {
        let mut at = start.clone();
        (0..60)
            .map(|i| {
                let path = format!("e/f{i}");
                let id = at.server.tree.id_at(&path).expect("the entry");
                at.server.tree = edited(&at.server.tree, |tree| {
                    tree.entries.remove(&path);
                    tree.ids.remove(&path);
                });
                at.server
                    .kept
                    .entry(id)
                    .or_default()
                    .insert(format!("b{i}"));
                request_step(
                    "A",
                    hearth_sync_model::trace::RequestKind::Write(hearth_sync_model::trace::Write {
                        op: hearth_sync_model::trace::WriteOp::DeleteFile,
                        path,
                        entry: Some(id),
                        condition: Some(hearth_sync_model::trace::Condition::Version(format!(
                            "b{i}"
                        ))),
                        before: Some(format!("b{i}")),
                        epochs: None,
                    }),
                    hearth_sync_model::trace::Outcome::Done,
                    at.clone(),
                )
            })
            .collect()
    });
    assert!(unasked_burst(&wrong), "{}", all_found(&wrong));
}

/// The lead's ruling on seed 3669's reading (the fourth review's note
/// 12): the engine may attempt a move of a folder that holds a file in
/// use. Where the system refuses it (a sharing violation, NTFS), the move
/// waits as 3.10 says for in-use items and is tried again later, never
/// forced. Both outcomes are accepted: the folder moved with the file,
/// where the system allows it (the stand-in's run), or the move waiting
/// while the file is in use (the run built here: the engine's move of `d`
/// refused twice for the file in it, `d` kept as one end of a pair whose
/// Hearth end `e` is listed `in_use`). An outcome where the file in use
/// is changed or lost is reported.
const IN_USE_FOLDER_MOVE: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ntfs +0
---
web mkdir "d"
web create "d/f" c1
settle
fault "Lap" in-use "d/f"
web rename "d" "e"
settle
"#;

/// The run of [`IN_USE_FOLDER_MOVE`] in which the system refuses the
/// engine's move of `d` while `d/f` is in use: the stand-in's run up to
/// that move, the move refused twice, and the settled point with the
/// move waiting; `then` makes further engine steps before that point.
fn in_use_move_waits(then: impl Fn(&Snapshot) -> Vec<hearth_sync_model::trace::Step>) -> Trace {
    let t = run(
        &Scenario::parse(IN_USE_FOLDER_MOVE).expect("the scenario"),
        Mutant::None,
    );
    let mv = (0..t.steps.len())
        .find(|i| {
            matches!(&t.steps[*i].event, Event::Engine { device, .. } if device == "Lap")
                && matches!(
                    hearth_sync_model::check::disk_change(
                        &t.before(*i).devices["Lap"].tree,
                        &t.steps[*i].after.devices["Lap"].tree
                    ),
                    hearth_sync_model::check::DiskChange::Moved { .. }
                )
        })
        .expect("the engine's move of the folder");
    let mut waits = t.clone();
    let mut at = t.before(mv).clone();
    waits.steps.truncate(mv);
    for _ in 0..2 {
        waits.steps.push(hearth_sync_model::trace::Step::new(
            Event::Engine {
                device: "Lap".into(),
                action: hearth_sync_model::trace::EngineAction::DiskRefused {
                    path: "d".into(),
                    reason: "in_use".into(),
                },
            },
            at.clone(),
        ));
    }
    let more = then(&at);
    if let Some(last) = more.last() {
        at = last.after.clone();
    }
    waits.steps.extend(more);
    let listed = &mut at.devices.get_mut("Lap").expect("device").listed;
    for (place, why) in [
        (
            hearth_sync_model::trace::ListedAt::Device("d".into()),
            "other_name:e",
        ),
        (
            hearth_sync_model::trace::ListedAt::Device("d/f".into()),
            "in_use",
        ),
        (
            hearth_sync_model::trace::ListedAt::Hearth("e".into()),
            "in_use",
        ),
    ] {
        listed.insert(place, why.into());
    }
    waits
        .steps
        .push(hearth_sync_model::trace::Step::new(Event::Settled, at));
    waits
}

#[test]
fn ruling_in_use_a_folder_move_either_goes_with_the_file_or_waits() {
    passes_text(IN_USE_FOLDER_MOVE);
    let waits = in_use_move_waits(|_| Vec::new());
    assert!(
        check_trace(&waits, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&waits)
    );
}

#[test]
fn ruling_in_use_companion_the_file_in_use_changed_or_lost_is_reported() {
    for content in [Some("c9"), None] {
        let wrong = in_use_move_waits(|start| {
            let mut at = start.clone();
            let lap = at.devices.get_mut("Lap").expect("device");
            lap.tree = edited(&lap.tree, |tree| match content {
                Some(c) => {
                    tree.entries.insert(
                        "d/f".into(),
                        Kind::File {
                            hash: c.into(),
                            mtime: 1_795_615_402_000_000,
                        },
                    );
                }
                None => {
                    tree.entries.remove("d/f");
                }
            });
            vec![disk_step("Lap", "write", at)]
        });
        assert!(
            !check_trace(&wrong, &CheckConfig::plan_defaults()).is_empty(),
            "{content:?}"
        );
    }
}

/// The fourth review's note 11 (seed 33273's reading has a companion for
/// its bound, none for its end): what a rule lets stay of a content that
/// waits in a folder kept local lasts until it can go up, and no longer.
/// Through the settled point at which the folder goes up, one further
/// copy of the content on Hearth is allowed (not reported there); at the
/// next settled point it is reported.
#[test]
fn seed_33273_companion_the_allowance_ends_once_the_folder_went_up() {
    let text = format!("{SEED_33273}\"Desk\" create \"later.txt\" c99\nsettle\n");
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                "extra.txt".into(),
                Kind::File {
                    hash: "c8".into(),
                    mtime: 0,
                },
            );
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "content c8 on Hearth at most"),
        "{}",
        all_found(&wrong)
    );
}

// The simulator's fresh seeds of 2026-12-02, with the lead's rulings.

/// The simulator's quick seed 20055 (I10 reported wrongly; a checker
/// fault): Hearth holds `d2/f5.txt` locked; Lap renames `d2` to `D2`, and
/// Hearth answers the folder's move 423 `locked`, which sync-api 9.5 gives
/// "for a folder anything below it". Lap keeps `D2` and lists Hearth's
/// `d2` `refused:locked`. A lock anywhere below a folder makes that
/// folder's `refused:locked` listing true (`History::refuses_folder`).
/// The rule widened for folders and `locked` only; the companion: a lock
/// beside the folder, not below it, makes the listing untrue.
const SIM_20055: &str = r#"hearth-sync-scenario 2
seed 20055
device "Lap" apfs +3600
---
web mkdir "d2"
web create "d2/f5.txt" c1
admin refuse "d2/f5.txt" locked
"Lap" rename "d2" "D2"
settle
"#;

#[test]
fn sim_20055_a_lock_below_a_folder_refuses_its_move() {
    passes_text(SIM_20055);
    let text = SIM_20055.replace(
        "admin refuse \"d2/f5.txt\" locked",
        "web create \"e.txt\" c2\nadmin refuse \"e.txt\" locked",
    );
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Hearth("D2".into()),
            "refused:locked".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// The simulator's quick seed 20137 (I10 reported wrongly; the lead's
/// ruling of 2026-12-02 on R-E2EE-MOVE): under the policy Lap makes `d12`
/// (refused, listed `e2ee_required`) and moves the synced `d3` into it;
/// the web deletes `d3`. "An item waiting with an `e2ee_required` folder is
/// not shielded from Hearth's own deletes": the ordinary rows of 3.5
/// decide it, and Lap's removal of `d12/d13` is no touch of the listed
/// folder (`waits_for_an_entry_hearth_deleted`). The rule narrowed; the
/// companion: without the web's delete, the same removal is reported.
const SIM_20137: &str = r#"hearth-sync-scenario 2
seed 20137
device "Lap" ntfs +46800
---
web mkdir "d3"
admin e2ee-required on
"Lap" mkdir "d12"
"Lap" rename "d3" "d12/d13"
web delete "d3"
settle
"#;

#[test]
fn sim_20137_a_waiting_item_hearth_deleted_is_deleted() {
    passes_text(SIM_20137);
    let text = SIM_20137.replace("web delete \"d3\"\n", "");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let wrong = before_last_settle(&t, "Lap", |start| {
        let mut at = start.clone();
        let lap = at.devices.get_mut("Lap").expect("device");
        lap.tree = edited(&lap.tree, |tree| {
            tree.entries.remove("d12/d13");
        });
        vec![disk_step("Lap", "remove d12/d13", at)]
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "listed item (e2ee_required) left untouched"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The simulator's quick seed 20377 (I10 reported wrongly; the lead's Q1,
/// worded again 2026-12-02): after a lost database Lap's `Team (2)` holds
/// the empty folder `d4`, which the share lacks. "The folder is adopted
/// only if every item in it, files and folders alike, is the mount's ...
/// Any item the mount lacks, even an empty folder, means
/// `mount_place_taken`, because adopting it would create that folder in
/// someone else's share" (`listing::holds_own_items`, in the checker and
/// the stand-in). The rule narrowed; its companions: the listing taken
/// away is reported, and with `d4` still in the share the folder is the
/// mount's, listed nothing.
const SIM_20377: &str = r#"hearth-sync-scenario 2
seed 20377
device "Lap" apfs -18000
mount "Team (2)" trash=no versions=yes perms=31 at-start=yes kind=share
---
web mkdir "Team (2)/d4"
confirm "Lap"
web delete "Team (2)/d4"
fault "Lap" db-deleted
settle
"#;

/// Seed 20377's state as the stand-in reaches it: Lap is away when the web
/// deletes `d4`, so its folder still holds it when the database is lost.
const SIM_20377_AWAY: &str = r#"hearth-sync-scenario 2
seed 20377
device "Lap" apfs -18000
mount "Team (2)" trash=no versions=yes perms=31 at-start=yes kind=share
---
web mkdir "Team (2)/d4"
settle
fault "Lap" offline
web delete "Team (2)/d4"
fault "Lap" db-deleted
settle
"#;

#[test]
fn sim_20377_an_empty_folder_the_share_lacks_takes_its_place() {
    passes_text(SIM_20377);
    passes_text(SIM_20377_AWAY);
    let sc = Scenario::parse(SIM_20377_AWAY).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device(
                "Team (2)".into()
            ))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert!(
        end.server.tree.get("Team (2)/d4").is_none(),
        "not made in the share"
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed mount_place_taken"),
        "{}",
        all_found(&wrong)
    );
    let kept = SIM_20377_AWAY.replace("web delete \"Team (2)/d4\"\n", "");
    passes_text(&kept);
    let t = run(&Scenario::parse(&kept).expect("the scenario"), Mutant::None);
    assert!(
        t.steps.last().expect("steps").after.devices["Lap"]
            .listed
            .is_empty()
    );
}

/// The simulator's seed 7122 and the lead's ruling widening R52
/// (2026-12-02): "A `trashed` removal on a mount that keeps no versions
/// also goes to the computer's trash, unless the device can show that
/// Hearth's trash holds the very content it is removing." On `Team`
/// (trash on, versions off) Work replaces `n1` while Desk is away, and the
/// web deletes it: Hearth's trash holds Work's `c7`, nothing of Desk's
/// `c2`. Desk's removal of `c2` must go to the computer's trash: I1
/// judges by the content Hearth kept of that entry
/// (`ServerView::kept`), never by the removal being reported `trashed`.
/// The run one change away (no computer trash) is reported. Its
/// companion: without Work's replace Hearth's trash holds `c2` itself,
/// and the device's removal needs no computer trash.
const SIM_7122: &str = r#"hearth-sync-scenario 2
seed 7122
device "Desk" hfsplus +0
device "Work" ext4 +46800
mount "Team" trash=yes versions=no perms=7 at-start=yes kind=share
---
web create "Team/n1" c2
settle
fault "Desk" offline
"Work" edit "Team/n1" c7
web delete "Team/n1"
settle
"#;

/// `t` with nothing ever put in `device`'s computer's trash.
fn without_computer_trash(t: &Trace, device: &str) -> Trace {
    let mut wrong = t.clone();
    for s in &mut wrong.steps {
        if let Some(d) = s.after.devices.get_mut(device) {
            d.trash.clear();
        }
    }
    wrong
}

/// (Since the owner's rulings of 2026-12-06 on outside storage only:
/// `Team` here is of kind `external`; on a share Desk follows Hearth.)
#[test]
fn sim_7122_a_trashed_removal_without_versions_keeps_the_devices_content() {
    let text = SIM_7122.replace("at-start=yes kind=share", "at-start=yes kind=external");
    assert_ne!(text, SIM_7122);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        end.devices["Desk"].trash.iter().any(|(_, h)| h == "c2"),
        "{:?}",
        end.devices["Desk"].trash
    );
    let wrong = without_computer_trash(&t, "Desk");
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I1),
        "{}",
        all_found(&wrong)
    );
}

#[test]
fn sim_7122_companion_hearths_trash_holding_the_content_needs_no_computer_trash() {
    let text = SIM_7122.replace("\"Work\" edit \"Team/n1\" c7\n", "");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    assert_eq!(
        t.steps.last().expect("steps").after.devices["Desk"].trash,
        Vec::new()
    );
    let plain = without_computer_trash(&t, "Desk");
    assert!(
        check_trace(&plain, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&plain)
    );
}

const SEED_3498: &str = r#"hearth-sync-scenario 2
seed 3498
device "Desk" ntfs -18000
---
web create "n1" c1
fault "Desk" offline
web copy "n1" "n2"
admin backend-retype "n1" c12
settle
"#;

const SEED_1846: &str = r#"hearth-sync-scenario 2
seed 1846
device "My:PC|with a name over thirty characters" ntfs +46800
---
web mkdir "d1"
web create "d1/n2" c3
fault "My:PC|with a name over thirty characters" root-vanish-at 1
web copy "d1/n2" "d1/n3"
admin backend-retype "d1/n2" c7
settle
"#;

const SEED_3989: &str = r#"hearth-sync-scenario 2
seed 3989
device "Desk" ntfs +46800
---
web mkdir "d2"
web mkdir "d3"
web create "d2/n3" c3
fault "Desk" offline
web copy "d2/n3" "d3/n4"
admin backend-delete "d2/n3"
settle
"#;

const SEED_679: &str = r#"hearth-sync-scenario 2
seed 679
device "Desk" ext4 -18000
device "Phone-1" ntfs +3600
---
"Phone-1" mkdir "n1"
"Phone-1" create "n1/n2" c17
fault "Desk" offline
fault "Phone-1" offline
admin backend-retype "n1/n2" c22
fault "Desk" db-deleted
settle
"#;

/// Seeds 3498, 1846, 3989 and 679 (I1; a stand-in fault the lead's R52
/// ruling brought out). A content leaves the device where its entry is
/// gone `deleted` (a backend delete or change of kind), while Hearth holds
/// a copy elsewhere that the round downloads after the removal. Hearth's
/// copy no longer answers (R52 with no exception), and "the same device
/// under another name" answers only at the moment the content leaves: the
/// stand-in counted a content the download would bring back as staying,
/// and unlinked the file. It now counts only what the disk holds
/// throughout, or a conflict copy keeps from it, and trashes the rest.
#[test]
fn seeds_3498_1846_3989_679_a_content_a_download_brings_back_is_trashed_first() {
    for text in [SEED_3498, SEED_1846, SEED_3989, SEED_679] {
        passes_text(text);
    }
}

const SEED_2482: &str = r#"hearth-sync-scenario 2
seed 2482
device "My:PC|with a name over thirty characters" ext4 +46800
---
web mkdir "d1"
"My:PC|with a name over thirty characters" create "d1/.~lock.report.odt#" c3
"My:PC|with a name over thirty characters" rename "d1/.~lock.report.odt#" "d1/n3"
"My:PC|with a name over thirty characters" delete "d1/n3"
settle
"#;

/// Seed 2482 (I1; a checker fault in `outcome`, from seed 41927's rule): a
/// file the person made under a name outside sync (`.~lock.report.odt#`),
/// renamed to `n3` and deleted. The rename out counted it as one more
/// version, beside the one its making counted, and after the delete it
/// was looked for. A file the person made under that name was live from
/// its making.
#[test]
fn seed_2482_a_file_made_under_an_ignored_name_is_one_version() {
    passes_text(SEED_2482);
}

const SEED_899: &str = r#"hearth-sync-scenario 2
seed 899
device "Lap" apfs +19800
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
"Lap" create "Club/ " c12
"Lap" delete "Club"
settle
"#;

const SEED_1375: &str = r#"hearth-sync-scenario 2
seed 1375
device "My:PC|with a name over thirty characters" ntfs -18000
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=share
mount "Team (2)" trash=no versions=yes perms=31 at-start=yes kind=share
---
"My:PC|with a name over thirty characters" delete "Team (2)"
"My:PC|with a name over thirty characters" mkdir "Team (2)"
"My:PC|with a name over thirty characters" create "Team (2)/n2" c7
"My:PC|with a name over thirty characters" delete "Team (2)"
settle
"#;

/// Seeds 899 and 1375 (I1, and for 1375 I10; checker faults). A file the
/// person made in a mount's folder, never sent, then the folder deleted:
/// the delete of a mount's folder retires nothing of what the mount holds
/// on Hearth (the lead's `mount_root_missing`), but a file of the
/// person's own leaves with their delete like any other (`outcome`). And
/// the run's start is taken in before its first step is judged, so a
/// mount's folder deleted by the very first act is known removed
/// (`History::note`; seed 1375, also seed 3350's first act).
#[test]
fn seeds_899_1375_a_persons_own_file_in_a_removed_mount_folder_leaves() {
    for text in [SEED_899, SEED_1375] {
        passes_text(text);
    }
}

const SEED_395: &str = r#"hearth-sync-scenario 2
seed 395
device "Lap" ntfs -18000
device "Phone-1" apfs +19800
mount "Team" trash=yes versions=no perms=1 at-start=no kind=share
---
admin share-arrive "Team"
fault "Lap" offline
"Lap" mkdir "n1"
"Lap" create "n1/n2" c134
admin mount-move "Team" "n1"
"Phone-1" mkdir "Team"
settle
"#;

const SEED_3350: &str = r#"hearth-sync-scenario 2
seed 3350
device "Lap" ext4 -18000
device "Desk" hfsplus +46800
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=team
mount "Club" trash=no versions=no perms=5 at-start=yes kind=team
---
"Lap" delete "Club"
"Lap" mkdir "Club"
fault "Desk" offline
"Desk" mkdir "n2"
"Desk" create "n2/n3" c25
admin mount-move "Club" "n2"
settle
"#;

/// Seeds 395 and 3350 (I8; a stand-in fault). Hearth moved a mount onto a
/// folder the person made offline (probe B: the device keeps the mount's
/// folder at its old place, the waiting end), and another device then made
/// a home folder at the mount's old name. The stand-in held that new
/// folder as part of the waiting end and listed nothing; it is another
/// item that wants the place, and waits on Hearth, `name_clash`
/// (`newcomers_at_waiting_ends`).
#[test]
fn seeds_395_3350_a_newcomer_at_a_waiting_mount_folder_waits() {
    for text in [SEED_395, SEED_3350] {
        passes_text(text);
    }
}

/// Seeds 4127 and 5061 of the proof on 4901640 (I8; a stand-in fault).
/// The person deleted a mount's folder (`mount_root_missing`), and the
/// web moved a home file into that mount. The mount is not synced here,
/// so the device's copy leaves as a file moved out of what it syncs does
/// (Hearth's entry keeps the content); the stand-in kept it, neither on
/// Hearth at its path nor listed.
const SEED_4127: &str = r#"hearth-sync-scenario 2
seed 4127
device "Lap" ext4 +46800
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "n1" c5
"Lap" delete "Club"
web rename "n1" "Club/n3"
settle
"#;

const SEED_5061: &str = r#"hearth-sync-scenario 2
seed 5061
device "Lap" fat +46800
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=share
---
web create "n1" c2
web mkdir "d11"
web create "d11/n3" c11
web create "d11/n4" c19
web create "d11/n5" c20
web create "d11/n6" c21
web create "d11/n7" c22
web create "d11/n8" c23
web create "d11/n9" c24
web create "d11/n10" c25
web create "d11/n11" c26
web create "d11/n12" c27
web create "d11/n13" c28
web create "d11/n14" c29
web create "d11/n15" c30
web create "d11/n16" c31
web create "d11/n17" c32
web create "d11/n18" c33
web create "d11/n19" c34
web create "d11/n20" c35
web create "d11/n21" c36
web create "d11/n22" c37
web create "d11/n23" c38
web create "d11/n24" c39
web create "d11/n25" c40
web create "d11/n26" c41
web create "d11/n27" c42
web create "d11/n28" c43
web create "d11/n29" c44
web create "d11/n30" c45
web create "d11/n31" c46
web create "d11/n32" c47
web create "d11/n33" c48
web create "d11/n34" c49
web create "d11/n35" c50
web create "d11/n36" c51
web create "d11/n37" c52
web create "d11/n38" c53
web create "d11/n39" c54
web create "d11/n40" c55
web create "d11/n41" c56
web create "d11/n42" c57
web create "d11/n43" c58
web create "d11/n44" c59
web create "d11/n45" c60
web create "d11/n46" c61
web create "d11/n47" c62
web create "d11/n48" c63
web create "d11/n49" c64
web create "d11/n50" c65
web create "d11/n51" c66
web create "d11/n52" c67
web create "d11/n53" c68
"Lap" delete "d11"
web rename "n1" "Team/n55"
"Lap" delete "Team"
confirm "Lap"
settle
"#;

#[test]
fn seeds_4127_5061_a_file_moved_into_a_removed_mount_leaves_the_device() {
    for text in [SEED_4127, SEED_5061] {
        passes_text(text);
    }
}

/// Seed 4783 of the proof on 4901640 (I1; a checker fault in `outcome`).
/// Offline, Desk renamed its synced `n1` to `.~lock.report.odt#` and on to
/// `n3`, while Phone edited `n1`. The engine sees one move, not a delete
/// and a creation; seed 41927's rule counted a second version of `c8`,
/// which Phone's edit then left nowhere. A rename out of a name outside
/// sync is a creation only where the synced file itself is not what was
/// renamed through it unseen.
const SEED_4783: &str = r#"hearth-sync-scenario 2
seed 4783
device "Lap" ext4 +0
device "Desk" ext4 -18000
device "Phone-1" apfs +3600
---
"Lap" create "n1" c8
fault "Desk" offline
"Phone-1" edit "n1" c11
"Desk" rename "n1" ".~lock.report.odt#"
"Desk" rename ".~lock.report.odt#" "n3"
settle
"#;

#[test]
fn seed_4783_a_rename_through_an_ignored_name_unseen_is_a_move() {
    passes_text(SEED_4783);
}

/// The shrunk seed 5539 of the proof on 4901640 (I10; a stand-in fault, by
/// the lead's ruling on seed 5539): the device's own `Σοφίας` and the web's
/// `σοφίασ` clash on FAT; then `d1` is moved into the person's folder at
/// `Team`'s place. Hearth's old place is covered by that folder's one
/// listing: the `name_clash` the stand-in still made there for `σοφίασ`
/// (`keep_places_of_holders`) is untrue.
const SEED_5539_SHRUNK: &str = r#"hearth-sync-scenario 2
seed 5539
device "My:PC|with a name over thirty characters" fat +3600
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=share
---
web mkdir "d1"
"My:PC|with a name over thirty characters" create "d1/\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}" c10
web create "d1/\u{3c3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c3}" c11
"My:PC|with a name over thirty characters" delete "Team"
"My:PC|with a name over thirty characters" mkdir "Team"
"My:PC|with a name over thirty characters" rename "d1" "Team/d14"
settle
"#;

#[test]
fn seed_5539_shrunk_no_name_clash_in_a_moved_in_folders_old_place() {
    passes_text(SEED_5539_SHRUNK);
}

/// Seeds 9157, 9276 and 14315 of the proof on 2380c20 (I8, and for 9276
/// I1, I2, I3; a stand-in fault). Hearth moved a folder of home into a
/// mount whose folder the person had removed (`mount_root_missing`). The
/// stand-in kept the device's copy where it was, neither on Hearth there
/// nor listed; and its first fix, the files alone taken away, recorded an
/// unsent edit as synced. To this device such a mount has left sync, as
/// an item Hearth renamed to a name outside sync has (R21 part 2): the
/// merge is shown it so, and what the device holds of it elsewhere leaves,
/// or, changed, goes up as a new file at its old place. 9276 is run as the
/// proof runs it, the whole generated scenario.
const SEED_9157_MOVED_IN: &str = r#"hearth-sync-scenario 2
seed 9157
device "Lap" fat +0
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=share
mount "Team (2)" trash=no versions=no perms=31 at-start=no kind=share
---
web mkdir "d1"
"Lap" delete "Club"
web rename "d1" "Club/d7"
settle
"#;

const SEED_14315: &str = r#"hearth-sync-scenario 2
seed 14315
device "Lap" apfs +19800
device "Desk" ext4 +19800
device "Phone-1" ext4 +0
mount "Club" trash=no versions=yes perms=31 at-start=yes kind=team
---
"Desk" mkdir "d5"
"Desk" mkdir "d5/n2"
"Desk" mkdir "d5/n2/n3"
"Desk" mkdir "d5/n2/n3/n4"
"Desk" mkdir "d5/n2/n3/n4/n5"
"Desk" mkdir "d5/n2/n3/n4/n5/n6"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24"
"Desk" mkdir "d5/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25"
"Lap" rename "d5" "d6"
"Lap" rename "d6/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25" "d6/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n25"
"Desk" delete "Club"
"Desk" rename "d6/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17" "d6/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n28"
"Phone-1" rename "d6/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n28/n18/n25" "Club/n25"
settle
"#;

#[test]
fn seeds_9157_9276_14315_a_folder_moved_into_a_removed_mount_has_left_sync() {
    for text in [SEED_9157_MOVED_IN, SEED_14315] {
        passes_text(text);
    }
    let sc = hearth_sync_model::generate::generate(
        9276,
        &hearth_sync_model::generate::GenConfig::small(),
    );
    let t = run(&sc, Mutant::None);
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&t)
    );
}

/// Seed 14152 of the proof on 2380c20. Offline, Desk edited `d2/n2`,
/// moved `d2` into `Team`, and made `n5`; Hearth moved `Team` onto `n5`
/// (probe B: Desk's `Team` is the waiting end). Read first (2026-12-02)
/// by the held-folder principle: the edit waited with the folder. The
/// lead's ruling of 2026-12-04 replaces that reading: "Holds keep names
/// and moves, never unsent content (14152, 46119)". The move of `d2`
/// into `Team` waits, listed as before; the edit `c8` goes up as an edit
/// of the entry it was synced from, `d2/n2`, whose content on Hearth is
/// still the synced `c4`.
const SEED_14152: &str = r#"hearth-sync-scenario 2
seed 14152
device "Desk" ext4 -18000
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=team
mount "Team (2)" trash=yes versions=no perms=31 at-start=yes kind=share
---
web mkdir "d2"
web create "d2/n2" c4
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2" "Team/d11"
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
settle
"#;

#[test]
fn seed_14152_a_held_move_sends_its_edit_to_the_entry() {
    let sc = Scenario::parse(SEED_14152).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces the hold rulings' application to this scene,
    // whose scenario is unchanged: `Team` is a mount Desk syncs, kept at
    // its old place while the person's `n5` holds its new one, and in a
    // synced mount's own folder nothing is held.
    // The move into the share is sent with its edit (before: the move
    // waited and the edit went to the entry at `d2/n2`, rulings A and B.1).
    assert_eq!(
        end.server.tree.hash_at("n5/d11/n2").map(String::as_str),
        Some("c8")
    );
    assert_eq!(end.server.tree.get("d2"), None);
    assert!(
        !end.server.tree.holds("c4"),
        "{:?}",
        end.server.tree.entries
    );
    passes_text(SEED_14152);
}

/// Its companion: the run that keeps `c8` on the device only, Hearth's
/// entry left at `c4` (the hold of the reading withdrawn), is reported.
#[test]
fn seed_14152_companion_an_edit_kept_on_the_device_is_reported() {
    let sc = Scenario::parse(SEED_14152).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            // (The entry is at `n5/d11/n2` by the decision of 2026-12-04
            // on case (b): the move into the synced share is sent.)
            if let Some(k) = t.entries.get_mut("n5/d11/n2") {
                *k = Kind::File {
                    hash: "c4".into(),
                    mtime: k.mtime(),
                };
            }
        });
    });
    assert!(
        !check_trace(&wrong, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 6630 of the proof on 4901640 (the runner rule, 3.11; the stand-in
/// and the generator, by the lead's MR2). A pause names exactly its
/// crossings, and its confirmation restarts only those counts: a confirmed
/// plan whose approved items take another side past the line pauses once
/// more, and one device's confirmed plan may pause the other. Three
/// pauses in a chain on two devices outran the confirmations before the
/// settle, and a pause shown while an approval ran named only the new
/// side, so its confirmation left the side the running approval had named
/// to cross again. The stand-in's pause now names the running approval's
/// counts as well, and the generator confirms for each side of each mount
/// too. The whole generated scenario, as the proof runs it.
#[test]
fn seed_6630_a_chain_of_pauses_is_answered_before_the_settle() {
    let sc = hearth_sync_model::generate::generate(
        6630,
        &hearth_sync_model::generate::GenConfig::small(),
    );
    let t = run(&sc, Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{}", all_found(&t));
}

/// Seed 7525 (I1, I8, I10; the stand-in and the checker). The person
/// deleted `Team (2)`'s folder (`mount_root_missing`) and made a folder of
/// their own there with `n2`; the share then left and came back. The
/// stand-in took the person's folder for the departed share's (R6) and
/// shut it out, and the checker read it so as well: a mount whose folder
/// the person removed leaves nothing behind on that device. With the
/// mount gone the folder is an ordinary home item and goes up; the share
/// comes back at a numbered place and stays `mount_root_missing`.
const SEED_7525: &str = r#"hearth-sync-scenario 2
seed 7525
device "My:PC|with a name over thirty characters" fat +0
mount "Team" trash=no versions=no perms=31 at-start=yes kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
"My:PC|with a name over thirty characters" delete "Team (2)"
"My:PC|with a name over thirty characters" mkdir "Team (2)"
"My:PC|with a name over thirty characters" create "Team (2)/n2" c14
admin share-leave "Team (2)"
admin share-arrive "Team (2)"
settle
"#;

#[test]
fn seed_7525_a_removed_mount_folder_leaves_no_departed_folder() {
    passes_text(SEED_7525);
    let t = run(
        &Scenario::parse(SEED_7525).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("Team (2)/n2").map(String::as_str),
        Some("c14")
    );
}

/// Seed 7119 and the lead's ruling on it (2026-12-03): "A web delete or
/// retype of a mount's top is refused and changes nothing, as contract
/// 5.2 says (403 `mount_root`)"; only a web rename of the top is the
/// mount's move (contract (o)). `Team` moved to `n1`; the web's retype of
/// `n1` is refused, so `n1` stays the mount's root, and Lap's delete of
/// its folder falls under the ruling on a mount's folder removed on the
/// device: listed `mount_root_missing`, nothing sent. The stand-in's web
/// had carried the retype out, and Lap then sent a delete of Hearth's new
/// file at the mount's place.
const SEED_7119: &str = r#"hearth-sync-scenario 2
seed 7119
device "Lap" ext4 +19800
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=share
---
admin mount-move "Team" "n1"
web retype "n1" c3
"Lap" delete "n1"
settle
"#;

#[test]
fn seed_7119_a_web_retype_of_a_mounts_top_is_refused() {
    passes_text(SEED_7119);
    let t = run(
        &Scenario::parse(SEED_7119).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("n1").is_some_and(Kind::is_folder));
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&ListedAt::Hearth("n1".into()))
            .map(String::as_str),
        Some("mount_root_missing")
    );
}

/// The simulator's MR-retype-spelling (its quick seed 138): on NTFS, whose
/// names fold case, Tab's person turns the synced folder `n1` into a file
/// through the spelling `N1`. The folder is deleted and a file made under
/// the name the act gave: the disk, every device and Hearth end with `N1`.
/// The model's act kept the old spelling, and its settled outcome asked
/// for `n1`. The companion: the same act through the old spelling keeps
/// `n1`.
fn retype_spelling(spelling: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 138\ndevice \"Lap\" ext4 +46800\ndevice \"Desk\" hfsplus -18000\n\
         device \"Work\" hfsplus +19800\ndevice \"Old\" hfsplus +19800\ndevice \"Tab\" ntfs +0\n---\n\
         web mkdir \"n1\"\nsettle\nfault \"Lap\" offline\nfault \"Old\" offline\nfault \"Tab\" offline\n\
         fault \"Old\" stall 1\n\"Tab\" retype \"{spelling}\" c4\nsettle\n"
    )
}

#[test]
fn mr_retype_spelling_a_retype_takes_the_persons_spelling() {
    let text = retype_spelling("N1");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("N1").map(String::as_str),
        Some("c4")
    );
    assert!(end.server.tree.get("n1").is_none());
}

#[test]
fn mr_retype_spelling_companion_the_old_spelling_keeps_the_name() {
    let text = retype_spelling("n1");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("n1").map(String::as_str),
        Some("c4")
    );
}

/// Seed 44307 (I8; a checker fault). Paused for a mass change, Lap's
/// person moved the home folder `d6` into `Club`'s folder and made a
/// folder `n55` of their own; Hearth then moved `Club` onto `n55` (probe
/// B: `Club` on the disk is the device end of the waiting mount, listed
/// `other_name:n55`). A move into a folder held out of sync waits with
/// it, and its one listing covers it (the lead's principle on seeds
/// 29999 and 5539): Hearth's `d6` is left as it is, listed nothing, and
/// excused under I8.
const SEED_44307: &str = r#"hearth-sync-scenario 2
seed 44307
device "Lap" apfs +3600
mount "Club" trash=yes versions=no perms=31 at-start=yes kind=team
---
web mkdir "d6"
web mkdir "d8"
web create "d8/n3" c135
web create "d8/n4" c136
web create "d8/n5" c137
web create "d8/n6" c138
web create "d8/n7" c139
web create "d8/n8" c140
web create "d8/n9" c141
web create "d8/n10" c142
web create "d8/n11" c143
web create "d8/n12" c144
web create "d8/n13" c145
web create "d8/n14" c146
web create "d8/n15" c147
web create "d8/n16" c148
web create "d8/n17" c149
web create "d8/n18" c150
web create "d8/n19" c151
web create "d8/n20" c152
web create "d8/n21" c153
web create "d8/n22" c154
web create "d8/n23" c155
web create "d8/n24" c156
web create "d8/n25" c157
web create "d8/n26" c158
web create "d8/n27" c159
web create "d8/n28" c160
web create "d8/n29" c161
web create "d8/n30" c162
web create "d8/n31" c163
web create "d8/n32" c164
web create "d8/n33" c165
web create "d8/n34" c166
web create "d8/n35" c167
web create "d8/n36" c168
web create "d8/n37" c169
web create "d8/n38" c170
web create "d8/n39" c171
web create "d8/n40" c172
web create "d8/n41" c173
web create "d8/n42" c174
web create "d8/n43" c175
web create "d8/n44" c176
web create "d8/n45" c177
web create "d8/n46" c178
web create "d8/n47" c179
web create "d8/n48" c180
web create "d8/n49" c181
web create "d8/n50" c182
web create "d8/n51" c183
web create "d8/n52" c184
web create "d8/n53" c185
web edit "d8/n3" c195
web edit "d8/n4" c196
web edit "d8/n5" c197
web edit "d8/n6" c198
web edit "d8/n7" c199
web edit "d8/n8" c200
web edit "d8/n9" c201
web edit "d8/n10" c202
web edit "d8/n11" c203
web edit "d8/n12" c204
web edit "d8/n13" c205
web edit "d8/n14" c206
web edit "d8/n15" c207
web edit "d8/n16" c208
web edit "d8/n17" c209
web edit "d8/n18" c210
web edit "d8/n19" c211
web edit "d8/n20" c212
web edit "d8/n21" c213
web edit "d8/n22" c214
web edit "d8/n23" c215
web edit "d8/n24" c216
web edit "d8/n25" c217
web edit "d8/n26" c218
web edit "d8/n27" c219
web edit "d8/n28" c220
web edit "d8/n29" c221
web edit "d8/n30" c222
web edit "d8/n31" c223
web edit "d8/n32" c224
web edit "d8/n33" c225
web edit "d8/n34" c226
web edit "d8/n35" c227
web edit "d8/n36" c228
web edit "d8/n37" c229
web edit "d8/n38" c230
web edit "d8/n39" c231
web edit "d8/n40" c232
web edit "d8/n41" c233
web edit "d8/n42" c234
web edit "d8/n43" c235
web edit "d8/n44" c236
web edit "d8/n45" c237
web edit "d8/n46" c238
web edit "d8/n47" c239
web edit "d8/n48" c240
web edit "d8/n49" c241
web edit "d8/n50" c242
web edit "d8/n51" c243
web edit "d8/n52" c244
web edit "d8/n53" c245
"Lap" rename "d6" "Club/d6"
"Lap" mkdir "n55"
"Lap" create "n55/n56" c246
admin mount-move "Club" "n55"
confirm "Lap"
settle
"#;

#[test]
fn seed_44307_a_move_into_a_waiting_mounts_folder_waits_with_it() {
    passes_text(SEED_44307);
}

/// Seed 29999 and the lead's ruling on it (2026-12-02): "a move into a
/// folder held out of sync waits with that folder, and the folder's one
/// listing covers everything waiting on it", and what is held because
/// of those moves. Under the encryption policy Desk's new top folder
/// `d11` is refused (`e2ee_required`); the person moved `d1/n2` into it
/// (R-E2EE-MOVE: it waits) and deleted `d1`. That delete cannot go while
/// `n2` waits, so it waits with `d11`: Hearth's `d1` is listed nothing of
/// its own (the stand-in listed it `holds_listed`, which the checker
/// rightly found untrue).
const SEED_29999: &str = r#"hearth-sync-scenario 2
seed 29999
device "Desk" ext4 +3600
---
web mkdir "d1"
web create "d1/n2" c5
admin e2ee-required on
"Desk" mkdir "d11"
"Desk" rename "d1/n2" "d11/n2"
"Desk" delete "d1"
settle
"#;

#[test]
fn seed_29999_a_parent_delete_waits_with_the_held_folder() {
    passes_text(SEED_29999);
    let t = run(
        &Scenario::parse(SEED_29999).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("d1/n2").is_some());
    assert!(
        !end.devices["Desk"]
            .listed
            .contains_key(&ListedAt::Hearth("d1".into())),
        "{:?}",
        end.devices["Desk"].listed
    );
}

/// The companion: with the policy off, `d11` is made, the move goes
/// first, and then the delete of `d1` by the ordinary rows; and a
/// `holds_listed` on Hearth's `d1` while it waits is reported (I10).
#[test]
fn seed_29999_companion_the_folder_made_the_move_and_the_delete_go() {
    let text = SEED_29999.replace("settle\n", "settle\nadmin e2ee-required off\nsettle\n");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("d11/n2").map(String::as_str),
        Some("c5")
    );
    assert!(end.server.tree.get("d1").is_none());
    let mut wrong = run(
        &Scenario::parse(SEED_29999).expect("the scenario"),
        Mutant::None,
    );
    for s in &mut wrong.steps {
        if let Some(d) = s.after.devices.get_mut("Desk")
            && d.listed.contains_key(&ListedAt::Device("d11".into()))
        {
            d.listed
                .insert(ListedAt::Hearth("d1".into()), "holds_listed".into());
        }
    }
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 5539 and the lead's ruling on it (2026-12-02): a folder listed
/// `mount_place_taken` is held out of sync, so a synced item moved into
/// it waits with it, as R-E2EE-MOVE reads it. Offline, the person deleted
/// `Team`'s folder and made one of their own there (probe C); the web
/// made `d1/K\u{212a}` and `d1/kk` (one name on FAT: `kk` waits); the
/// person moved `d1` into their `Team`. Hearth's old place, `d1` and all
/// below it, `d1/kk` among them, is left as it is, listed nothing of its
/// own and not downloaded: no `other_name` pointers, and `kk`'s
/// `name_clash` is covered by the folder's one listing.
fn seed_5539(after: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 5539\ndevice \"My:PC|with a name over thirty characters\" fat +3600\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=share\n---\nweb mkdir \"d1\"\n\
         fault \"My:PC|with a name over thirty characters\" offline\n\
         \"My:PC|with a name over thirty characters\" delete \"Team\"\n\
         \"My:PC|with a name over thirty characters\" mkdir \"Team\"\n\
         \"My:PC|with a name over thirty characters\" create \"Team/n3\" c16\n\
         fault \"My:PC|with a name over thirty characters\" online\n\
         web create \"d1/K\\u{{212a}}\" c138\nweb create \"d1/kk\" c139\n\
         \"My:PC|with a name over thirty characters\" rename \"d1\" \"Team/d14\"\nsettle\n{after}"
    )
}

#[test]
fn seed_5539_a_move_into_the_persons_folder_at_a_mounts_place_waits() {
    let text = seed_5539("");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    let listed = &end.devices["My:PC|with a name over thirty characters"].listed;
    assert!(
        listed
            .iter()
            .all(|(at, why)| !why.starts_with("other_name:")
                && *at != ListedAt::Hearth("d1/kk".into())),
        "{listed:?}"
    );
    assert!(end.server.tree.get("d1/kk").is_some());
}

/// The companion: Hearth moves the mount off its place; the folder is
/// the person's home content, and the waiting move goes by the ordinary
/// rows as a move within home: `d1` is at `Team/d14` on Hearth.
#[test]
fn seed_5539_companion_the_freed_folder_takes_the_move() {
    let text = seed_5539("admin mount-move \"Team\" \"Club\"\nsettle\n");
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        end.server.tree.get("d1").is_none(),
        "{:?}",
        end.server.tree.entries.keys().collect::<Vec<_>>()
    );
    assert!(end.server.tree.get("Team/d14").is_some_and(Kind::is_folder));
}

/// Seed 37817 (I3; a fault of the merge). On Desk (HFS+), offline, the
/// person renamed `n3` to `f5.txt`, so Lap's new folder `F5.TXT` waits on
/// Desk (`name_clash`), and made the folder `d1` a file, while Lap moved
/// `d1` into `F5.TXT`. Desk sent the delete of `d1` into the folder it
/// does not sync. A device's delete never reaches into what waits on
/// Hearth (`reconcile::keep_what_waits_on_hearth`); its new file `d1`
/// goes up all the same.
const SEED_37817: &str = r#"hearth-sync-scenario 2
seed 37817
device "Lap" ext4 +3600
device "Desk" hfsplus +19800
---
web mkdir "d1"
web create "d1/n2" c1
web create "n3" c2
fault "Desk" offline
"Desk" rename "n3" "n4"
"Desk" rename "n4" "f5.txt"
"Lap" mkdir "F5.TXT"
"Desk" retype "d1" c6
"Lap" rename "d1" "F5.TXT/d1"
settle
"#;

#[test]
fn seed_37817_a_delete_never_reaches_into_what_waits_on_hearth() {
    passes_text(SEED_37817);
    let t = run(
        &Scenario::parse(SEED_37817).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert!(end.server.tree.get("F5.TXT/d1/n2").is_some());
}

/// Seed 36407 (I3; a stand-in fault). Offline, Desk's person edited
/// `n1` (`c4`, which the web had deleted and made again as `c9`) and
/// renamed it to 127 `é`s, a name over Hearth's limit: listed, it kept
/// its old synced row at `n1`. Desk then synced the web's new `n1`, whose
/// row stood at the same path; when that was deleted, the old row was
/// what the synced tree showed at `n1`, taking up `c4` with neither side
/// holding it. A row kept for a listing gives way to the row of the entry
/// Hearth has at that path.
fn seed_36407() -> String {
    let long = "\\u{e9}".repeat(127);
    format!(
        "hearth-sync-scenario 2\nseed 36407\ndevice \"Lap\" fat +19800\ndevice \"Desk\" ext4 +3600\n---\n\
         \"Lap\" create \"n1\" c4\nfault \"Desk\" offline\nweb delete \"n1\"\nweb create \"n1\" c9\n\
         \"Desk\" edit \"n1\" c10\n\"Desk\" rename \"n1\" \"{long}\"\nsettle\n\"Desk\" delete \"n1\"\nsettle\n"
    )
}

#[test]
fn seed_36407_a_kept_row_gives_way_to_the_entry_at_its_path() {
    passes_text(&seed_36407());
}

/// Seed 30987 (I1; a checker fault, `outcome`). After a lost database
/// Lap's `Team` is the person's own (`mount_place_taken`, Q1); the person
/// made `n11` (`c8`) in it, moved its folder out into home, where it went
/// up, and then edited it to `c12`. Moving a file out of that folder
/// counted it as one more version beside Hearth's (seed 21452's rule, for
/// a copy of Hearth's file kept there), so the person's own `c8` was
/// live twice, and after the edit still looked for. A file the person
/// made in the folder was live from its making.
const SEED_30987: &str = r#"hearth-sync-scenario 2
seed 30987
device "Lap" fat +19800
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d1"
"Lap" mkdir "d5"
"Lap" mkdir "d5/n3"
"Lap" mkdir "d5/n3/n4"
"Lap" mkdir "d5/n3/n4/n5"
"Lap" mkdir "d5/n3/n4/n5/n6"
"Lap" mkdir "d5/n3/n4/n5/n6/n7"
"Lap" mkdir "d5/n3/n4/n5/n6/n7/n8"
"Lap" rename "d5" "d6"
fault "Lap" offline
"Lap" rename "d6/n3/n4" "Team/n4"
fault "Lap" db-deleted
"Lap" create "Team/n4/n5/n6/n7/n8/n11" c8
settle
"Lap" rename "Team/n4/n5" "d1/n5"
"Lap" edit "d1/n5/n6/n7/n8/n11" c12
settle
"#;

#[test]
fn seed_30987_a_file_made_in_the_persons_folder_is_one_version() {
    passes_text(SEED_30987);
}

/// Seed 39393 (I8; a fault of the merge, `reconcile::settled_base`). On
/// the read-only `Team`, offline, Lap's person swapped the names of
/// `f3.txt` (`c2`) and `n3` (`c9`); neither move can be sent. The web
/// renamed `f3.txt` to `F3.TXT`, which this FAT disk holds as the other
/// file's `f3.txt`: Hearth's `F3.TXT` waits (`name_clash`), and Lap's
/// `n3` points at it. Its synced row was put under the name it keeps
/// here, `n3`, which on Hearth is the other entry's: the two rows met at
/// one path and one was lost. Such a row is now synced at Hearth's place.
const SEED_39393: &str = r#"hearth-sync-scenario 2
seed 39393
device "Lap" fat +19800
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/f3.txt" c2
web create "Team/n3" c9
fault "Lap" offline
"Lap" rename "Team/f3.txt" "Team/n4"
"Lap" rename "Team/n3" "Team/f3.txt"
"Lap" rename "Team/n4" "Team/n3"
web rename "Team/f3.txt" "Team/F3.TXT"
settle
"#;

#[test]
fn seed_39393_a_row_kept_under_another_name_never_meets_anothers() {
    passes_text(SEED_39393);
}

/// Seed 38792 (I10; a stand-in fault). Lap, with no computer's trash,
/// holds `Club/d1/n3` (`c3`); the web replaced it on `Club`, which keeps
/// no versions, so the replace waits, listed `no_trash`. Then the web
/// moved the file to `d2/COM1`, a name FAT cannot hold. The merge
/// listed `d2/n3`, where the file would have gone, `other_name:d2/COM1`;
/// but the file stays where it is, its replace waiting, and nothing is
/// at `d2/n3`. A kept item takes no listing at a place it does not go to.
const SEED_38792: &str = r#"hearth-sync-scenario 2
seed 38792
device "Lap" fat +46800
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=share
mount "Club" trash=no versions=no perms=5 at-start=yes kind=share
---
web mkdir "d1"
web mkdir "d2"
web create "d1/n3" c3
fault "Lap" no-trash
"Lap" rename "d1" "Club/d1"
web edit "Club/d1/n3" c9
web rename "Club/d1/n3" "d2/COM1"
settle
"#;

#[test]
fn seed_38792_a_kept_item_is_listed_only_where_it_is() {
    passes_text(SEED_38792);
}

/// Seed 38177 (I10; a checker fault). `Team/n2` was in use, listed
/// `in_use`, while the web deleted it; once let go, the engine moved it
/// to its temporary name to remove it, a program wrote `c8` into it
/// there, and the compare put it back: an edit the read-only mount
/// refuses, listed `read_only_edit` at the run's end. The checker held
/// the file to the `in_use` listing because the run still listed its
/// path, under another reason. A listing holds its item only while the
/// run keeps it for the same reason.
const SEED_38177: &str = r#"hearth-sync-scenario 2
seed 38177
device "Phone-1" hfsplus +46800
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=team
---
web create "Team/n2" c5
web create "Team/n3" c6
fault "Phone-1" offline
web edit "Team/n3" c7
fault "Phone-1" in-use "Team/n2"
web delete "Team/n2"
fault "Phone-1" edit-after-rename 2 c8
fault "Phone-1" online
fault "Phone-1" in-use-end "Team/n2"
settle
"#;

#[test]
fn seed_38177_a_listing_whose_reason_ended_holds_nothing() {
    passes_text(SEED_38177);
}

/// The companion: the same run with the `in_use` listing kept to the
/// run's end is reported, the file touched while listed.
#[test]
fn seed_38177_companion_a_listing_kept_through_the_run_holds() {
    let mut t = run(
        &Scenario::parse(SEED_38177).expect("the scenario"),
        Mutant::None,
    );
    let at = ListedAt::Device("Team/n2".into());
    for s in &mut t.steps {
        if let Some(d) = s.after.devices.get_mut("Phone-1")
            && d.listed.get(&at).map(String::as_str) == Some("read_only_edit")
        {
            d.listed.insert(at.clone(), "in_use".into());
        }
    }
    assert!(
        reported(&t, Guarantee::I10, "listed item (in_use) left untouched"),
        "{}",
        all_found(&t)
    );
}

/// Seed 21008 (I9; a checker fault). After a restore both devices put
/// `c5` back (Desk at `n3/n2`, where it had moved it, Lap at `d1/n2`).
/// Offline, the web replaced `d1/n2` with `c144`, Lap lost its database,
/// and Desk's person deleted `d1`, a stale delete of the entry the web
/// had already replaced. Lap keeps its `d1/n2` (`c5`) as a conflict copy
/// (I12), and `n3/n2` still holds `c5`: two files, each a version people
/// made. Lap's lost database had cleared the outcome's record of which
/// entries were retired, so Desk's stale delete retired `c5` once more.
const SEED_21008: &str = r#"hearth-sync-scenario 2
seed 21008
device "Lap" fat +19800
device "Desk" apfs -18000
---
web mkdir "d1"
web create "d1/n2" c5
"Lap" mkdir "n3"
fault "Lap" offline
"Desk" rename "d1/n2" "n3/n2"
admin restore
settle
fault "Lap" offline
fault "Desk" offline
web edit "d1/n2" c144
fault "Lap" db-deleted
"Desk" delete "d1"
settle
"#;

#[test]
fn seed_21008_a_lost_database_forgets_no_retired_entry() {
    passes_text(SEED_21008);
}

/// The companion: a third file of `c5` on Hearth at the end is still one
/// too many, and reported under I9.
#[test]
fn seed_21008_companion_a_third_copy_is_reported() {
    let mut t = run(
        &Scenario::parse(SEED_21008).expect("the scenario"),
        Mutant::None,
    );
    let last = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    for s in &mut t.steps[last..] {
        let mut tree = s.after.server.tree.as_ref().clone();
        tree.entries.insert(
            "n3/n9".into(),
            Kind::File {
                hash: "c5".into(),
                mtime: 0,
            },
        );
        tree.ids.insert("n3/n9".into(), 9999);
        s.after.server.tree = Shared::new(tree);
    }
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I9),
        "{}",
        all_found(&t)
    );
}

/// Seed 19132 (I10, R6; a stand-in fault). `Team (2)` left with `d9` in
/// it: Lap's folder stays, listed `no_longer_shared`. Then `Team` arrived
/// where home held `Team`, so at `Team (2)`, the departed folder's place:
/// "something else on Hearth later wants that name" (R6), and it waits.
/// At `Team`'s own leaving the stand-in took the departed folder at that
/// place for `Team`'s (by the place: Lap had never synced `Team`'s root),
/// and at `Team`'s return synced it with `Team`: `d9` went up into
/// someone else's share. A departed folder is now never another mount's
/// by its place. The folder stays listed to the end.
const SEED_19132: &str = r#"hearth-sync-scenario 2
seed 19132
device "Lap" ntfs +46800
mount "Team" trash=no versions=yes perms=5 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web mkdir "Team (2)/d9"
admin share-leave "Team (2)"
web mkdir "Team"
admin share-arrive "Team"
admin share-leave "Team"
admin share-arrive "Team"
settle
"#;

#[test]
fn seed_19132_a_departed_folder_is_not_another_mounts_by_its_place() {
    passes_text(SEED_19132);
    let t = run(
        &Scenario::parse(SEED_19132).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&ListedAt::Device("Team (2)".into()))
            .map(String::as_str),
        Some("no_longer_shared"),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// The companion: the same mount coming back takes its folder back (R6:
/// "If the same mount returns, the folder is synced with it as in R5"),
/// and the listing ends.
#[test]
fn seed_19132_companion_the_same_mount_back_takes_its_folder() {
    let text = SEED_19132.replace(
        "web mkdir \"Team\"\n",
        "admin share-arrive \"Team (2)\"\nweb mkdir \"Team\"\n",
    );
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        !end.devices["Lap"]
            .listed
            .contains_key(&ListedAt::Device("Team (2)".into())),
        "{:?}",
        end.devices["Lap"].listed
    );
    assert!(end.server.tree.get("Team (2)/d9").is_some());
}

/// The lead's ruling on R52 (2026-12-02): "Maintainer's R52 sends a replace
/// on a mount without versions, a delete on a mount without trash, and
/// every `deleted` removal to the computer's trash, with no exception,
/// even when Hearth holds equal content elsewhere." Since the owner's
/// rulings of 2026-12-06 that holds on outside storage only (`external`,
/// `remote`); on primary storage the device follows Hearth with nothing
/// kept (`ruling_r55_*` below). Each case with
/// another of Hearth's files holding Desk's content `c1`
/// (`Team/Thumbs.db`, a name Desk never syncs, R16: a copy on the device
/// itself would answer for I1 as "the same device under another name"):
/// the stand-in puts `c1` in Desk's computer's trash, and the run one
/// change away (no computer's trash) is reported under I1. The model
/// had let any current file on Hearth answer.
fn r52_equal_content_elsewhere(mount: &str, act: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 0\ndevice \"Desk\" ext4 +0\n{mount}\n---\n\
         web create \"Team/n1\" c1\nweb create \"Team/Thumbs.db\" c1\nsettle\n{act}\nsettle\n"
    )
}

/// One of the ruling's three cases: the computer's trash holds `c1`, and
/// without it I1 is reported.
fn r52_goes_to_the_computers_trash(text: &str) {
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        end.devices["Desk"].trash.iter().any(|(_, h)| h == "c1"),
        "{:?}",
        end.devices["Desk"].trash
    );
    let wrong = without_computer_trash(&t, "Desk");
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I1),
        "{}",
        all_found(&wrong)
    );
}

#[test]
fn ruling_r52_a_replace_without_versions_trashes_despite_equal_content_elsewhere() {
    r52_goes_to_the_computers_trash(&r52_equal_content_elsewhere(
        "mount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=external",
        "web edit \"Team/n1\" c2",
    ));
}

#[test]
fn ruling_r52_a_delete_without_trash_trashes_despite_equal_content_elsewhere() {
    r52_goes_to_the_computers_trash(&r52_equal_content_elsewhere(
        "mount \"Team\" trash=no versions=yes perms=31 at-start=yes kind=external",
        "web delete \"Team/n1\"",
    ));
}

#[test]
fn ruling_r52_a_deleted_removal_trashes_despite_equal_content_elsewhere() {
    r52_goes_to_the_computers_trash(&r52_equal_content_elsewhere(
        "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=external",
        "admin backend-delete \"Team/n1\"",
    ));
}

/// The owner's rulings of 2026-12-06 ("Hearth is source of truth", R55
/// as amended): the same three cases on primary storage (a share): Desk
/// follows Hearth, nothing enters its computer's trash, every checker
/// passes.
fn r55_takes_hearths_state(mount: &str, act: &str) {
    let text = r52_equal_content_elsewhere(mount, act);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(end.devices["Desk"].trash, Vec::new());
    assert_eq!(
        end.devices["Desk"].tree.hash_at("Team/n1"),
        end.server.tree.hash_at("Team/n1")
    );
}

#[test]
fn ruling_r55_a_replace_without_versions_on_primary_storage_takes_hearths_content() {
    r55_takes_hearths_state(
        "mount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=share",
        "web edit \"Team/n1\" c2",
    );
}

#[test]
fn ruling_r55_a_delete_without_trash_on_primary_storage_takes_hearths_state() {
    r55_takes_hearths_state(
        "mount \"Team\" trash=no versions=yes perms=31 at-start=yes kind=share",
        "web delete \"Team/n1\"",
    );
}

#[test]
fn ruling_r55_a_deleted_removal_on_primary_storage_takes_hearths_state() {
    r55_takes_hearths_state(
        "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share",
        "admin backend-delete \"Team/n1\"",
    );
}

/// The companion, the ruling's one exception (E61): a `trashed` removal
/// on a mount with a trash and no versions may skip the computer's trash
/// where a current file on Hearth holds the exact content. Seed 7122's
/// shape (Hearth's trash holds Work's `c7`, nothing of Desk's `c2`), with
/// `Team/n9` holding `c2`: no computer's trash, nothing reported.
#[test]
fn ruling_r52_companion_a_trashed_removal_without_versions_may_rest_on_equal_content() {
    let text = SIM_7122.replace(
        "web create \"Team/n1\" c2\n",
        "web create \"Team/n1\" c2\nweb create \"Team/n9\" c2\n",
    );
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let plain = without_computer_trash(&t, "Desk");
    assert!(
        check_trace(&plain, &CheckConfig::plan_defaults()).is_empty(),
        "{}",
        all_found(&plain)
    );
}

/// Seeds 2599 and 2634 (I10 reported wrongly; a checker fault of the
/// fourth review's finding 6): offline, Lap's person made `n1`; Hearth
/// moved the mount onto it (probe B's shape), and the mount then left.
/// Lap knew the mount's folder at `Team`, where it synced the root: that
/// is the departed folder, and `n1` is the person's own, which uploads
/// into home. R6's watch started from Hearth's place as well. Hearth's
/// place now stands for the device's folder only where the device synced
/// the root nowhere (`History::departed_folder`). The rule narrowed; the
/// companion: `n1` listed `no_longer_shared` is untrue, and `Team` is
/// listed so.
const SEED_2599: &str = r#"hearth-sync-scenario 2
seed 2599
device "Lap" hfsplus +19800
mount "Team" trash=no versions=no perms=31 at-start=yes kind=team
---
fault "Lap" offline
"Lap" mkdir "n1"
"Lap" create "n1/f" c8
admin mount-move "Team" "n1"
admin share-leave "Team"
settle
"#;

#[test]
fn seed_2599_a_persons_folder_at_a_departed_mounts_place_is_theirs() {
    passes_text(SEED_2599);
    let sc = Scenario::parse(SEED_2599).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("n1/f").map(String::as_str),
        Some("c8")
    );
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Team".into()))
            .map(String::as_str),
        Some("no_longer_shared")
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("n1".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 44307 of the generator at 2b3c164 (I10 reported wrongly; a checker fault, failing the same
/// on 78394f8 and 4f5710f): seed 2599's shape with a restore between
/// Hearth's move of the mount onto the person's `n1` and the mount's
/// leaving. The restore's resync without history took Lap's synced row
/// of the mount's root away, so the departure found the root synced
/// nowhere on Lap and Hearth's place (`n1`) stood for Lap's folder: the
/// person's own `n1` read as the departed share's, its upload into home
/// as one of the share's, and `Club`, the folder Lap knew as the mount's
/// (a restore keeps which local folder is a mount's: `known_folders`,
/// R22 part 2), as listed `no_longer_shared` with no mount gone from
/// there. Fixed: where no synced row holds the root when the mount
/// leaves, the folder the device knows as the mount's is where it left
/// from on that device (`History::note_mounts`).
const SEED_44307_RESTORE: &str = r#"hearth-sync-scenario 2
seed 44307
device "Lap" apfs +3600
mount "Club" trash=yes versions=no perms=31 at-start=yes kind=team
---
confirm "Lap"
fault "Lap" offline
"Lap" mkdir "n1"
"Lap" create "n1/n2" c246
admin mount-move "Club" "n1"
settle
admin restore
admin share-leave "Club"
settle
"#;

#[test]
fn seed_44307_a_restore_keeps_which_folder_a_departed_mount_left_behind() {
    passes_text(SEED_44307_RESTORE);
    let sc = Scenario::parse(SEED_44307_RESTORE).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.server.tree.hash_at("n1/n2").map(String::as_str),
        Some("c246")
    );
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&hearth_sync_model::trace::ListedAt::Device("Club".into()))
            .map(String::as_str),
        Some("no_longer_shared")
    );
    let wrong = last_settled_changed(&sc, |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Device("n1".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// The lead's ruling of 2026-12-05 on a restore while a mount's folder
/// waits (I8 reported wrongly): Hearth moved `Club` onto Lap's own `n1`,
/// so Club's folder waits at `Club` (listed `other_name:n1`, `n1` listed
/// `mount_place_taken`); a restore takes Lap's rows. "The files under the
/// waiting, listed folder STAY ROWLESS while it waits ... a resync without
/// history (R22) rebuilds rows only where the device and Hearth meet at
/// the same place." Then the person deletes their `n1`: the folder takes
/// its place, and equal content is adopted (3.5), its rows required again.
#[test]
fn restore_a_waiting_mount_folder_stays_rowless_until_it_moves() {
    let text = "hearth-sync-scenario 2\nseed 44307\ndevice \"Lap\" apfs +3600\n\
        mount \"Club\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\n\
        confirm \"Lap\"\nweb create \"Club/f\" c5\nsettle\nfault \"Lap\" offline\n\"Lap\" mkdir \"n1\"\n\
        \"Lap\" create \"n1/n2\" c246\nadmin mount-move \"Club\" \"n1\"\nsettle\nadmin restore\nsettle\n\
        \"Lap\" delete \"n1\"\nsettle\n";
    passes_text(text);
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Lap"]
            .synced
            .hash_at("n1/f")
            .map(String::as_str),
        Some("c5")
    );
}

/// Seed 59779's names the other way: the file in use is `\u{212b}ngström`,
/// which sorts after `\u{c5}ngström`, and the person makes it a folder:
/// the watch must hold the file the fault names by its own spelling, not
/// the first of the NFC path's names (the twelfth review's mutant
/// `in-use-first-spelling`).
#[test]
fn seed_59779_the_other_name_in_use() {
    passes_text(
        "hearth-sync-scenario 2\nseed 59779\ndevice \"Desk\" ntfs -18000\n---\n\
         web mkdir \"d1\"\nfault \"Desk\" offline\n\
         \"Desk\" create \"d1/\\u{c5}ngstr\\u{f6}m\" c8\n\
         \"Desk\" create \"d1/\\u{212b}ngstr\\u{f6}m\" c9\n\
         fault \"Desk\" in-use \"d1/\\u{212b}ngstr\\u{f6}m\"\n\
         \"Desk\" retype \"d1/\\u{212b}ngstr\\u{f6}m\" c12\nsettle\n",
    );
}

/// Seed 58489 of the generator at c71d250 (I10 reported wrongly; a checker
/// fault, the same on fd6d9bf): Desk's person renamed `d11/n3` to a name
/// Hearth refuses (a tab), kept on Desk and listed `name_refused:control`,
/// paired with Hearth's `d11/n3`; Lap's person took the file out of sync
/// (`Thumbs.db`), which deleted the entry. By 3.5's row D the file leaves
/// Desk: the engine took it to its temporary name (3.7), a program wrote
/// into it there, and the compare put it back, a new file still listed at
/// its name. `touched_listed_items` held the item as untouched for the
/// run, though its Hearth end was gone. Fixed: an item whose pair this run
/// let go may be acted on.
const SEED_58489: &str = r#"hearth-sync-scenario 2
seed 58489
device "Lap" ntfs +0
device "Desk" ext4 +0
---
web mkdir "d1"
web mkdir "d11"
web create "d11/n3" c23
fault "Desk" edit-after-rename 1 c130
"Desk" rename "d11/n3" "d1/tab\u{9}name"
"Lap" rename "d11/n3" "d11/Thumbs.db"
settle
"#;

#[test]
fn seed_58489_a_listed_item_whose_entry_hearth_deleted_may_be_removed() {
    passes_text(SEED_58489);
}

/// Seed 59779 of the generator at c71d250 (I10 reported wrongly; a fault
/// of the stand-in and of the checker's watches alike, the same on
/// fd6d9bf): on NTFS Desk's person made `d1/\u{212b}ngström` and
/// `d1/\u{c5}ngström`, two names of one NFC path; the second was in use,
/// and the person made it a folder. A file is in use only while the disk
/// holds that file (3.10); every watch of files in use was keyed by the
/// NFC path and so went on with the other name's file, and the stand-in
/// listed the folder `in_use`. Fixed: each watch follows the file as the
/// disk spells it (`listing::file_in_use_spelled`).
const SEED_59779: &str = r#"hearth-sync-scenario 2
seed 59779
device "Desk" ntfs -18000
---
web mkdir "d1"
fault "Desk" offline
"Desk" create "d1/\u{212b}ngstr\u{f6}m" c8
"Desk" create "d1/\u{c5}ngstr\u{f6}m" c9
fault "Desk" in-use "d1/\u{c5}ngstr\u{f6}m"
"Desk" retype "d1/\u{c5}ngstr\u{f6}m" c12
settle
"#;

#[test]
fn seed_59779_a_file_in_use_is_the_one_the_disk_spells() {
    passes_text(SEED_59779);
}

/// Seed 48541 of the generator at 1b0933a (I1 reported wrongly; a
/// checker fault, the same on 2b3c164): offline, Desk's person deleted
/// `Team/n2`; meanwhile Lap swapped the names of `n2` and `n3` in the
/// share, and Hearth moved the mount to `Team d14`. Desk's delete went to
/// its entry, now `Team d14/n3`, unchanged since Desk saw it: the
/// person's own delete (R50). `check_mount_moves` found the deleted
/// entry's item on Desk's disk by Hearth's place of it (`n3`), where Desk
/// held the other file. Fixed: the entry's item is where the device's
/// synced row of it is.
const SEED_48541: &str = r#"hearth-sync-scenario 2
seed 48541
device "Lap" ntfs +0
device "Desk" apfs +19800
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/n2" c3
web create "Team/n3" c4
fault "Desk" offline
"Lap" rename "Team/n2" "Team/n4"
"Lap" rename "Team/n3" "Team/n2"
"Lap" rename "Team/n4" "Team/n3"
"Desk" delete "Team/n2"
admin mount-move "Team" "Team d14"
settle
"#;

#[test]
fn seed_48541_a_delete_in_a_moved_mount_is_judged_by_the_devices_row() {
    passes_text(SEED_48541);
}

/// Seed 48178 of the generator at 1b0933a (I3 reported wrongly; a
/// checker fault, the same on 2b3c164): Hearth moved the share onto the
/// person's own `n1`; the share's folder waits at `Team`, where the
/// person made `Café.txt`, which HFS+ holds decomposed. Its upload into
/// the share is the mount's own folder's, but `from_the_mounts_own_folder`
/// looked for the composed name on the disk and found nothing. Fixed:
/// the place is looked up as the disk spells it.
const SEED_48178: &str = r#"hearth-sync-scenario 2
seed 48178
device "Desk" hfsplus -18000
mount "Team" trash=no versions=yes perms=31 at-start=yes kind=share
---
fault "Desk" offline
"Desk" mkdir "n1"
"Desk" create "n1/n2" c133
admin mount-move "Team" "n1"
"Desk" create "Team/Cafe\u{301}.txt" c135
settle
"#;

#[test]
fn seed_48178_a_decomposed_name_in_a_mounts_waiting_folder_is_the_mounts() {
    passes_text(SEED_48178);
}

/// Seed 48134 of the generator at 1b0933a (I7 reported wrongly; a
/// checker fault, the same on 2b3c164): Desk's `Club/n2` is in use;
/// Hearth moves the mount to `n3` and Desk follows, the file in use going
/// along (3.10; the lead's ruling on seed 3669: a folder's move may take
/// it). Lap's later edit waits on Desk, listed `in_use` at `n3/n2`. The
/// exact statement set aside the fault's place `Club/n2` only, and judged
/// `n3/n2` by the merge, which knows nothing of files in use. Fixed: a
/// set-aside place follows the engine's moves on the disk.
const SEED_48134: &str = r#"hearth-sync-scenario 2
seed 48134
device "Lap" ntfs +0
device "Desk" ntfs +0
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Club/n2" c1
fault "Desk" in-use "Club/n2"
admin mount-move "Club" "n3"
settle
"Lap" edit "n3/n2" c5
settle
"#;

#[test]
fn seed_48134_a_file_in_use_moved_with_its_mount_stays_set_aside() {
    passes_text(SEED_48134);
}

/// Seed 7452 (I7 reported wrongly; a checker gap of the lead's ruling on
/// seed 14383): offline, Lap's person deleted the folder `n26` and then
/// `n15` above it, while the web moved `n26` out of `n15` (to `d18`). Lap's
/// engine saw only `n15` gone, so it cannot tell `n26`'s delete from the
/// folder's above it: R8 holds for the move out of `n15`, and the moved
/// file survives on Hearth. A folder deleted by itself now waits in
/// `unseen_alone` like a file. The rule widened for unseen folder deletes
/// only; the companion: without the delete above, `n26` was deleted by
/// itself, and its content kept on Hearth is reported.
const SEED_7452: &str = r#"hearth-sync-scenario 2
seed 7452
device "Lap" hfsplus +3600
---
web mkdir "d3"
web mkdir "d10"
web mkdir "d10/n3"
web mkdir "d10/n3/n4"
web mkdir "d10/n3/n4/n5"
web mkdir "d10/n3/n4/n5/n6"
web mkdir "d10/n3/n4/n5/n6/n7"
web mkdir "d10/n3/n4/n5/n6/n7/n8"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25/n26"
web mkdir "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25/n26/n27"
web create "d10/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25/n26/n27/n28" c9
"Lap" rename "d10" "d11"
web rename "d11/n3/n4/n5/n6/n7/n8/n9" "d3/n9"
fault "Lap" offline
web rename "d3/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25/n26" "d3/n9/n10/n11/d18"
"Lap" delete "d3/n9/n10/n11/n12/n13/n14/n15/n16/n17/n18/n19/n20/n21/n22/n23/n24/n25/n26"
"Lap" delete "d3/n9/n10/n11/n12/n13/n14/n15"
settle
"#;

#[test]
fn seed_7452_a_folder_deleted_before_its_folder_above_is_unseen_alone() {
    passes_text(SEED_7452);
    let text = SEED_7452.replace("\"Lap\" delete \"d3/n9/n10/n11/n12/n13/n14/n15\"\n", "");
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                "d3/n9/n10/n11/d18/n27/n28".into(),
                Kind::File {
                    hash: "c9".into(),
                    mtime: 1_795_615_483_000_000,
                },
            );
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c9 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Seeds 43047 and 28892 (I10; a stand-in fault of this round's
/// `listed_once`): under the policy Lap moved the synced `n1` into its
/// refused `d10` under a name Hearth refuses. The stand-in dropped the
/// listing inside `d10` but kept Hearth's pointer `other_name` to it.
/// R-E2EE-MOVE: Hearth's old place "is not listed on its own", the
/// folder's one listing covers it; the stand-in drops the pointer too.
/// The companion: the pointer kept is reported.
const SEED_43047: &str = r#"hearth-sync-scenario 2
seed 43047
device "Lap" apfs +0
---
web create "n1" c1
admin e2ee-required on
"Lap" mkdir "d10"
"Lap" rename "n1" "d10/\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"
settle
"#;

#[test]
fn seed_43047_a_pointer_into_a_folder_listed_once_is_not_kept() {
    passes_text(SEED_43047);
    let wrong = last_settled_changed(&Scenario::parse(SEED_43047).expect("the scenario"), |s| {
        s.devices.get_mut("Lap").expect("device").listed.insert(
            hearth_sync_model::trace::ListedAt::Hearth("n1".into()),
            "other_name:d10/\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}".into(),
        );
    });
    assert!(
        reported(&wrong, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 29936 (I8; a stand-in fault of this round's
/// `let_go_of_departed_moved`): Desk's root was replaced after `Club`
/// left, and came back; the stand-in brought back the listing but not
/// which folder the share left, so the person's next act ended the
/// listing. The replaced disk now keeps its departed folders. The
/// companion: the listing gone is reported.
const SEED_29936: &str = r#"hearth-sync-scenario 2
seed 29936
device "Desk" ntfs +3600
mount "Club" trash=no versions=yes perms=1 at-start=yes kind=share
---
web mkdir "d3"
admin share-leave "Club"
fault "Desk" root-replaced
fault "Desk" root-back
"Desk" create "d3/n2" c16
settle
"#;

#[test]
fn seed_29936_a_departed_folder_comes_back_with_its_root() {
    passes_text(SEED_29936);
    let wrong = last_settled_changed(&Scenario::parse(SEED_29936).expect("the scenario"), |s| {
        s.devices.get_mut("Desk").expect("device").listed.clear();
    });
    assert!(
        reported(&wrong, Guarantee::I8, "(or the item listed)"),
        "{}",
        all_found(&wrong)
    );
}

// The lead's rulings of 2026-12-02 on a mount's folder the person
// deletes, makes a file, renames or moves on the device (docs/model.md,
// "A mount's folder removed or moved on the device"), and the proof's
// seeds of probe B's shape on e31cc8b.

/// A mount with one file, synced, for the rulings' scenarios below.
const MOUNT_SYNCED: &str = r#"hearth-sync-scenario 2
seed 0
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/a" c1
settle
"#;

/// The scenario `MOUNT_SYNCED` with `more` after it.
fn mount_synced_then(more: &str) -> String {
    format!("{MOUNT_SYNCED}{more}")
}

/// The end of the stand-in's run of `text`, which must pass.
fn end_of(text: &str) -> Snapshot {
    passes_text(text);
    let sc = Scenario::parse(text).expect("the scenario");
    run(&sc, Mutant::None)
        .steps
        .last()
        .expect("steps")
        .after
        .clone()
}

/// What device `d` lists at `at` at the end.
fn listed_at(end: &Snapshot, d: &str, at: &ListedAt) -> Option<String> {
    end.devices[d].listed.get(at).cloned()
}

/// Whether the run of `text` sent any write with `op` matching.
fn sent_move(text: &str) -> bool {
    let sc = Scenario::parse(text).expect("the scenario");
    run(&sc, Mutant::None).steps.iter().any(|s| {
        matches!(
            &s.event,
            Event::Engine {
                action: hearth_sync_model::trace::EngineAction::Request(r),
                ..
            } if matches!(&r.kind, hearth_sync_model::trace::RequestKind::Write(w)
                if matches!(w.op, hearth_sync_model::trace::WriteOp::Move(_)))
        )
    })
}

/// Rule 2 of the removal ruling: the mount's folder made a file is the
/// person's own item at the mount's place, listed `mount_place_taken`;
/// nothing of it goes up, nothing about the root is sent; the mount is
/// listed `mount_root_missing`.
#[test]
fn ruling_mount_root_missing_a_retyped_mount_folder() {
    let end = end_of(&mount_synced_then("\"Lap\" retype \"Team\" c9\nsettle\n"));
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Device("Team".into())).as_deref(),
        Some("mount_place_taken")
    );
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Hearth("Team".into())).as_deref(),
        Some("mount_root_missing")
    );
    assert!(end.server.tree.get("Team/a").is_some());
    assert!(
        end.server
            .tree
            .get("Team")
            .is_some_and(hearth_sync_model::tree::Kind::is_folder)
    );
}

/// Rule 3: probe C, then Hearth moves the mount away: the person's folder
/// at the old place goes up into home, and the mount at its new place
/// stays `mount_root_missing`, not downloaded (seeds 27879 and 43461,
/// whose shrunk texts follow).
#[test]
fn ruling_mount_root_missing_probe_c_then_the_mount_moves() {
    let end = end_of(&mount_synced_then(
        "fault \"Lap\" offline\n\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/p\" c9\nsettle\nadmin mount-move \"Team\" \"Team d7\"\nsettle\n",
    ));
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Hearth("Team d7".into())).as_deref(),
        Some("mount_root_missing")
    );
    assert_eq!(
        end.server.tree.hash_at("Team/p").map(String::as_str),
        Some("c9"),
        "into home"
    );
    assert!(
        end.devices["Lap"].tree.get("Team d7").is_none(),
        "not downloaded"
    );
    for text in [SEED_27879, SEED_43461] {
        passes_text(text);
    }
}

/// Rule 1's end: a lost database makes the folder again.
#[test]
fn ruling_mount_root_missing_ends_at_a_lost_database() {
    let end = end_of(&mount_synced_then(
        "\"Lap\" delete \"Team\"\nsettle\nfault \"Lap\" db-deleted\nsettle\n",
    ));
    assert_eq!(
        end.devices["Lap"]
            .tree
            .hash_at("Team/a")
            .map(String::as_str),
        Some("c1")
    );
    assert!(
        end.devices["Lap"].listed.is_empty(),
        "{:?}",
        end.devices["Lap"].listed
    );
}

/// The rename ruling, rules 1 to 4: a mount's folder renamed in place is
/// never moved on Hearth; the device's folder points at the root, which
/// is listed `mount_root`. Its companion: the move sent is reported (I3).
#[test]
fn ruling_mount_root_a_renamed_mount_folder_stays_a_pair() {
    let text = mount_synced_then("\"Lap\" rename \"Team\" \"T2\"\nsettle\n");
    let end = end_of(&text);
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Device("T2".into())).as_deref(),
        Some("other_name:Team")
    );
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Hearth("Team".into())).as_deref(),
        Some("mount_root")
    );
    assert!(!sent_move(&text));
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let at = t.steps.len() - 1;
    let entry = t.steps[at].after.server.tree.id_at("Team");
    let wrong = with_request_after(
        &t,
        at,
        "Lap",
        hearth_sync_model::trace::RequestKind::Write(hearth_sync_model::trace::Write {
            op: hearth_sync_model::trace::WriteOp::Move("T2".into()),
            path: "Team".into(),
            entry,
            condition: None,
            before: None,
            epochs: None,
        }),
    );
    assert!(
        reported(
            &wrong,
            Guarantee::I3,
            "a mount's root is never deleted, moved"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Rule 3: moved into a home folder, what is in it syncs through the
/// pair by identity, an edit and a new file among them.
#[test]
fn ruling_mount_root_a_moved_mount_folder_syncs_through_the_pair() {
    let end = end_of(&mount_synced_then(
        "\"Lap\" mkdir \"d1\"\n\"Lap\" rename \"Team\" \"d1/Team\"\n\"Lap\" edit \"d1/Team/a\" c5\n\"Lap\" create \"d1/Team/b\" c6\nsettle\n",
    ));
    assert_eq!(
        end.server.tree.hash_at("Team/a").map(String::as_str),
        Some("c5")
    );
    assert_eq!(
        end.server.tree.hash_at("Team/b").map(String::as_str),
        Some("c6")
    );
    assert!(end.server.tree.get("d1/Team").is_none());
}

/// Rule 5: moved back, nothing is sent and both listings end.
#[test]
fn ruling_mount_root_moved_back_sends_nothing() {
    let text = mount_synced_then(
        "\"Lap\" rename \"Team\" \"T2\"\nsettle\n\"Lap\" rename \"T2\" \"Team\"\nsettle\n",
    );
    let end = end_of(&text);
    assert!(
        end.devices["Lap"].listed.is_empty(),
        "{:?}",
        end.devices["Lap"].listed
    );
    assert!(!sent_move(&text));
}

/// Rule 7: the mount leaves while the pair stands: R6 at the folder where
/// it is (seed 22635's regression holds the other shapes).
#[test]
fn ruling_mount_root_the_mount_leaves_while_moved() {
    let end = end_of(&mount_synced_then(
        "\"Lap\" rename \"Team\" \"T2\"\nsettle\nadmin share-leave \"Team\"\nsettle\n",
    ));
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Device("T2".into())).as_deref(),
        Some("no_longer_shared")
    );
    assert!(end.server.tree.get("T2").is_none(), "nothing uploaded");
}

/// Seeds 27879 and 43461 (I1 reported, `check_mount_moves`): probe C, then
/// Hearth moved the mount away; the stand-in then sent the delete of the
/// mount's root, which the lead's ruling forbids (the checker read it as
/// a delete of the moved mount's entries). The delete is never sent.
const SEED_27879: &str = r#"hearth-sync-scenario 2
seed 27879
device "Lap" apfs +0
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=share
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
fault "Lap" offline
"Lap" delete "Team"
"Lap" mkdir "Team"
"Lap" create "Team/n2" c5
settle
admin mount-move "Team" "Team d7"
settle
"#;
const SEED_43461: &str = r#"hearth-sync-scenario 2
seed 43461
device "Desk" ntfs +46800
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "Team (2)" trash=no versions=no perms=31 at-start=no kind=share
---
fault "Desk" offline
"Desk" delete "Team"
"Desk" mkdir "Team"
"Desk" create "Team/n2" c12
settle
admin mount-move "Team" "Team d11"
settle
"#;

/// Seeds 10299, 17438, 37640 and 9865 (I10 reported; a stand-in fault):
/// Hearth moved a read-only mount onto a folder the person made offline
/// (probe B); the mount's own folder stays where the device knew it, the
/// device end of the waiting mount, and the stand-in merged a new file in
/// it item by item, listed `read_only_create` against Hearth's entry at
/// the same place in the mount. What is in that folder waits with the
/// mount, held by the one listing of its root (`hold_back`'s waiting
/// ends). No rule narrowed; the companion lists the file so again.
const SEED_10299: &str = r#"hearth-sync-scenario 2
seed 10299
device "Lap" fat +0
mount "Team" trash=no versions=yes perms=31 at-start=yes kind=team
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=team
---
web create "Club/n2" c4
fault "Lap" offline
"Lap" delete "Club/n2"
"Lap" create "Club/n2" c8
"Lap" mkdir "n3"
"Lap" create "n3/n4" c9
admin mount-move "Club" "n3"
settle
"#;
const SEED_17438: &str = r#"hearth-sync-scenario 2
seed 17438
device "Lap" fat +19800
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=team
---
web create "Club/n2" c1
"Lap" retype "Club/n2" c10
fault "Lap" offline
"Lap" mkdir "n3"
"Lap" create "n3/n4" c14
admin mount-move "Club" "n3"
settle
"#;
const SEED_37640: &str = r#"hearth-sync-scenario 2
seed 37640
device "Lap" ntfs +3600
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "Club" trash=no versions=yes perms=1 at-start=yes kind=share
---
web create "Club/n2" c2
"Lap" retype "Club/n2" c4
fault "Lap" offline
"Lap" mkdir "n3"
"Lap" create "n3/n4" c8
admin mount-move "Club" "n3"
settle
"#;
const SEED_9865: &str = r#"hearth-sync-scenario 2
seed 9865
device "Desk" ext4 +0
mount "Team" trash=yes versions=no perms=1 at-start=yes kind=team
---
fault "Desk" offline
"Desk" create "Team/\u{212b}ngstr\u{f6}m" c6
web create "Team/\u{c5}ngstr\u{f6}m" c7
"Desk" mkdir "n4"
"Desk" create "n4/n5" c18
admin mount-move "Team" "n4"
settle
"#;
const SEED_38581: &str = r#"hearth-sync-scenario 2
seed 38581
device "Desk" ntfs +3600
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=share
mount "Club" trash=no versions=yes perms=5 at-start=yes kind=share
---
web create "Club/n2" c2
"Desk" create "Team/n4" c5
admin mount-move "Team" "Team d10"
fault "Desk" restore-under-write
"Desk" edit "Club/n2" c13
settle
"#;
const SEED_38558: &str = r#"hearth-sync-scenario 2
seed 38558
device "Lap" apfs -18000
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=team
---
fault "Lap" offline
"Lap" mkdir "n1"
"Lap" create "n1/n2" c4
admin mount-move "Club" "n1"
admin e2ee-required on
settle
admin share-leave "Club"
admin share-arrive "Club"
settle
"#;
const SEED_35929: &str = r#"hearth-sync-scenario 2
seed 35929
device "Lap" apfs +3600
device "Desk" ntfs +19800
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
fault "Desk" offline
"Desk" mkdir "n1"
"Desk" create "n1/n2" c22
admin mount-move "Club" "n1"
"Lap" retype "n1" c23
settle
"#;

#[test]
fn seed_10299_the_waiting_mounts_folder_waits_whole() {
    for text in [SEED_10299, SEED_17438, SEED_37640, SEED_9865] {
        passes_text(text);
    }
}

#[test]
fn seed_10299_companion_a_file_in_the_waiting_folder_listed_is_reported() {
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling
    // on seed 21045) turns this companion round, the scenario unchanged:
    // `Club` is a mount Lap syncs, kept at its old place, and the file
    // the person made in it at the name of Hearth's is the ordinary
    // permission row, listed `read_only_create` (before: it waited whole
    // with the mount, and that listing was the fault). The file left
    // unlisted, as the frozen share had it, is reported.
    // (And by the plan ruling of 2026-12-04 on a kept create whose name
    // Hearth holds, the order of arrival changing nothing: Hearth's file
    // has the name, and the person's is the conflict copy beside it,
    // which carries the listing. The assertion follows the copy; the
    // scenario is unchanged.)
    let wrong = last_settled_changed(&Scenario::parse(SEED_10299).expect("the scenario"), |s| {
        let listed = &mut s.devices.get_mut("Lap").expect("device").listed;
        let copy = listed
            .iter()
            .find(|(at, why)| {
                *why == "read_only_create" && at.path().starts_with("Club/n2 (conflict Lap")
            })
            .map(|(at, _)| at.clone())
            .expect("the copy's listing");
        listed.remove(&copy);
    });
    assert!(
        reported(&wrong, Guarantee::I8, "Hearth to hold this"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 38581 (I9 reported; a checker fault): a restore put the mount
/// back where it was before Hearth moved it, and the device sent its file
/// up at the moved place, which was home's again. `check_mount_moves`
/// judges an upload into the new place only while the mount is still
/// there. The rule narrowed; its companion is
/// `review3_finding_8_companion_a_moved_mount_is_not_deleted_or_sent_again`,
/// an upload into the mount at its new place, still reported.
#[test]
fn seed_38581_after_a_restore_the_moved_place_is_homes() {
    passes_text(SEED_38581);
}

/// Seed 38558 (I10 reported; a stand-in fault): a folder refused
/// `e2ee_required` as a create in home stood where a returning share took
/// its old place again; the stand-in kept the refusal's listing. Once a
/// mount is placed at its name it is judged as any folder at a mount's
/// place: `mount_place_taken`. No rule narrowed.
#[test]
fn seed_38558_a_refused_folder_at_a_returning_mounts_place() {
    passes_text(SEED_38558);
}

/// Seed 35929 (I10 reported; the lead's ruling of 2026-12-02): the person
/// made a mount's folder a file; the stand-in deleted the mount's root on
/// Hearth and uploaded the file into home. The file is the person's,
/// listed `mount_place_taken`, nothing sent about the root, the mount
/// listed `mount_root_missing`.
#[test]
fn seed_35929_a_mount_folder_made_a_file_is_never_sent() {
    passes_text(SEED_35929);
}

/// The scenario of the lead's ruling MR1 (2026-12-02; the simulator's
/// crates/sim/scenarios/rulings/r1-a-file-replaced-then-removed-counts-once.txt,
/// quick seed 20119's shrunk variant): Lap holds 60 synced files; the web
/// edits `f0.txt` to `f29.txt`, which Lap replaces, then deletes the same
/// 30, which Lap removes. With `deleted_from` 30 the deletes are of the
/// other 30 files instead (the companion).
fn mr1_scenario(deleted_from: usize) -> String {
    let mut text = String::from("hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n---\n");
    for i in 0..60 {
        writeln!(text, "web create \"f{i}.txt\" c{}", i % 9 + 1).expect("text");
    }
    text.push_str("settle\n");
    for i in 0..30 {
        writeln!(text, "web edit \"f{i}.txt\" c{}", 10 + (i + 3) % 9).expect("text");
    }
    text.push_str("settle\n");
    for i in deleted_from..deleted_from + 30 {
        writeln!(text, "web delete \"f{i}.txt\"").expect("text");
    }
    text.push_str("settle\n");
    text
}

/// MR1 (the lead, 2026-12-02): "Count each file once: a file that is
/// replaced and then removed is one file toward 'more than 50 files' and
/// toward the quarter-of-synced bound, not two." Thirty files changed on
/// Lap: no pause is due, none is asked for, and a run without the guard
/// at all is not reported. The checker and the stand-in both counted 60.
#[test]
fn mr1_a_file_replaced_then_removed_counts_once() {
    let text = mr1_scenario(0);
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .all(|s| s.after.devices["Lap"].paused.is_none()),
        "no pause"
    );
    let unguarded = run(&sc, Mutant::NoMassGuard);
    assert!(
        !reported(&unguarded, Guarantee::MassChange, "a pause before deleting"),
        "{}",
        all_found(&unguarded)
    );
}

/// MR1 by item (the lead's correction, 2026-12-02: "count each file once
/// by item: its identity, not its path"). Thirty files of folder `a` are
/// replaced on the web, so Lap overwrites them (thirty counted); Hearth
/// then moves `a` to `b`, Lap moves them along (no count); then they are
/// deleted at `b` (`others` false): the same thirty files, thirty in the
/// count, so no pause is due and a run without the guard is not
/// reported. Counted by path they were sixty, at `a` and at `b`.
/// With `others`, thirty other files of the mount are deleted instead:
/// sixty files, past both thresholds.
fn mr1_moved_scenario(others: bool) -> String {
    let mut text = String::from("hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n---\n");
    text.push_str("web mkdir \"a\"\n");
    for i in 0..30 {
        writeln!(text, "web create \"a/f{i}.txt\" c{}", i % 9 + 1).expect("text");
        writeln!(text, "web create \"g{i}.txt\" c{}", i % 7 + 20).expect("text");
    }
    text.push_str("settle\n");
    for i in 0..30 {
        writeln!(text, "web edit \"a/f{i}.txt\" c{}", 10 + (i + 3) % 9).expect("text");
    }
    text.push_str("settle\nweb rename \"a\" \"b\"\nsettle\n");
    for i in 0..30 {
        if others {
            writeln!(text, "web delete \"g{i}.txt\"").expect("text");
        } else {
            writeln!(text, "web delete \"b/f{i}.txt\"").expect("text");
        }
    }
    text.push_str("settle\n");
    text
}

#[test]
fn mr1_a_file_moved_then_removed_counts_once() {
    let text = mr1_moved_scenario(false);
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .all(|s| s.after.devices["Lap"].paused.is_none()),
        "no pause"
    );
    let unguarded = run(&sc, Mutant::NoMassGuard);
    assert!(
        !reported(&unguarded, Guarantee::MassChange, "a pause before deleting"),
        "{}",
        all_found(&unguarded)
    );
}

/// MR1, the simulator's quick seed 20619: a file replaced twice is one
/// item. Desk holds 51 synced files in `d11`; the web edits 50, which
/// Desk replaces (fifty: not over fifty); after the settle the web edits
/// `d11/m27.txt` once more (`second` names the file). Replaced twice, it
/// is fifty files since the last confirmation: no pause is due, none is
/// asked for, and a run without the guard is not reported.
fn mr1_replaced_twice_scenario(second: &str) -> String {
    let mut text = String::from(
        "hearth-sync-scenario 2\nseed 20619\ndevice \"Desk\" ext4 +46800\n---\nweb mkdir \"d11\"\n",
    );
    for i in 0..51 {
        writeln!(text, "web create \"d11/m{i}.txt\" c{}", i + 1).expect("text");
    }
    text.push_str("settle\n");
    for i in 0..50 {
        writeln!(text, "web edit \"d11/m{i}.txt\" c{}", 60 + i).expect("text");
    }
    writeln!(text, "settle\nweb edit \"d11/{second}\" c128\nsettle").expect("text");
    text
}

#[test]
fn mr1_sim_20619_a_file_replaced_twice_counts_once() {
    let text = mr1_replaced_twice_scenario("m27.txt");
    passes_text(&text);
    let sc = Scenario::parse(&text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .all(|s| s.after.devices["Desk"].paused.is_none()),
        "no pause"
    );
    let unguarded = run(&sc, Mutant::NoMassGuard);
    assert!(
        !reported(&unguarded, Guarantee::MassChange, "a pause before deleting"),
        "{}",
        all_found(&unguarded)
    );
}

/// The companion: the second edit on the one file not yet replaced makes
/// fifty-one items, over fifty and a quarter: reported without the guard,
/// and the stand-in pauses.
#[test]
fn mr1_sim_20619_companion_fifty_one_files_need_a_pause() {
    let sc = Scenario::parse(&mr1_replaced_twice_scenario("m50.txt")).expect("the scenario");
    let unguarded = run(&sc, Mutant::NoMassGuard);
    assert!(
        reported(&unguarded, Guarantee::MassChange, "a pause before deleting"),
        "{}",
        all_found(&unguarded)
    );
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .any(|s| s.after.devices["Desk"].paused.as_deref() == Some("mass_change")),
        "a pause"
    );
}

/// The companion: the thirty files deleted are others than the thirty
/// replaced and moved, so sixty items: the run without the guard is
/// reported, and the stand-in pauses.
#[test]
fn mr1_companion_moved_files_and_other_files_are_sixty() {
    let sc = Scenario::parse(&mr1_moved_scenario(true)).expect("the scenario");
    let unguarded = run(&sc, Mutant::NoMassGuard);
    assert!(
        reported(&unguarded, Guarantee::MassChange, "a pause before deleting"),
        "{}",
        all_found(&unguarded)
    );
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .any(|s| s.after.devices["Lap"].paused.as_deref() == Some("mass_change")),
        "a pause"
    );
}

/// MR1's companion: thirty files replaced and thirty others removed are
/// sixty files, past both thresholds: the run without the guard is
/// reported, and the stand-in pauses.
#[test]
fn mr1_companion_sixty_different_files_need_a_pause() {
    let sc = Scenario::parse(&mr1_scenario(30)).expect("the scenario");
    let unguarded = run(&sc, Mutant::NoMassGuard);
    assert!(
        reported(&unguarded, Guarantee::MassChange, "a pause before deleting"),
        "{}",
        all_found(&unguarded)
    );
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .any(|s| s.after.devices["Lap"].paused.as_deref() == Some("mass_change")),
        "a pause"
    );
}

/// Seeds 41927 and 38834 (I9 reported; a checker fault): a synced file
/// of a mount without the right to delete, renamed to an ignored name
/// (`Thumbs.db`, `~$lock.docx`): for sync a delete (R21 part 2), refused
/// by the rights, so the file is downloaded again (R9); then renamed out
/// of the ignored name, which R21 calls a creation. Two files hold the
/// content, and the second is a version the person made. The checker now
/// counts a rename out of a name outside sync into one inside it as one
/// more version (`outcome`). The rule narrowed; the companion sends the
/// content up a third time, reported.
const SEED_41927: &str = r#"hearth-sync-scenario 2
seed 41927
device "Lap" ext4 +3600
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=team
---
web create "Team/n2" c1
"Lap" rename "Team/n2" "Team/Thumbs.db"
"Lap" rename "Team/Thumbs.db" "Team/n4"
settle
"#;
const SEED_38834: &str = r#"hearth-sync-scenario 2
seed 38834
device "Lap" ext4 -18000
device "Desk" apfs -18000
mount "Club" trash=no versions=no perms=5 at-start=yes kind=team
---
"Lap" create "Club/readme" c6
"Desk" rename "Club/README" "Club/~$lock.docx"
"Desk" rename "Club/~$lock.docx" "Club/n5"
settle
"#;

#[test]
fn seed_41927_a_rename_out_of_an_ignored_name_is_a_creation() {
    passes_text(SEED_41927);
    passes_text(SEED_38834);
}

#[test]
fn seed_41927_companion_a_third_copy_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_41927).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "Team/n9".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c1".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("Team/n9".into(), 99);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "once per version people made"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 10749 (I10 reported; a stand-in fault, by the lead's ruling of
/// 2026-12-02: "The listing names the refusal that actually decided the
/// item's fate, exactly once"): under the policy the device sent the
/// create of `d9` and Hearth answered `e2ee_required`; Hearth then took
/// up a path refusal there, which the device never asked about. The
/// stand-in listed `refused:virus`; the answer that decided was
/// `e2ee_required`. The companion lists the path refusal instead,
/// reported. With the refusal first (`SEED_10749_REFUSED_FIRST`) the
/// listing is whatever decided there, and the run passes as well.
const SEED_10749: &str = r#"hearth-sync-scenario 2
seed 10749
device "Lap" ntfs +0
---
admin e2ee-required on
"Lap" mkdir "d9"
admin refuse "d9" virus
settle
"#;
const SEED_10749_REFUSED_FIRST: &str = r#"hearth-sync-scenario 2
seed 10749
device "Lap" ntfs +0
---
admin e2ee-required on
admin refuse "d9" virus
"Lap" mkdir "d9"
settle
"#;

#[test]
fn seed_10749_the_refusal_that_decided_is_listed() {
    passes_text(SEED_10749);
    passes_text(SEED_10749_REFUSED_FIRST);
    let end = end_of(SEED_10749);
    assert_eq!(
        listed_at(&end, "Lap", &ListedAt::Device("d9".into())).as_deref(),
        Some("e2ee_required")
    );
}

#[test]
fn seed_10749_companion_another_reason_than_the_answer_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_10749).expect("the scenario"), |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .insert(ListedAt::Device("d9".into()), "refused:virus".into());
    });
    assert!(
        reported(&wrong, Guarantee::I10, "listed e2ee_required, once"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 33687 (I10 reported; a stand-in fault): on HFS+ the web made a
/// home folder `team`; the person deleted the mount `Team`'s folder and
/// made a folder of their own there (probe C). The stand-in listed
/// Hearth's `team` `mount_place_taken`, matching it to the person's
/// `Team` by the volume's case folding; a mount's place is compared
/// exactly (contract (o)), so `team` stays R42's `name_clash`. No rule
/// narrowed; the companion lists `team` so again, reported.
const SEED_33687: &str = r#"hearth-sync-scenario 2
seed 33687
device "Lap" hfsplus +0
mount "Team" trash=no versions=no perms=5 at-start=yes kind=share
---
web mkdir "team"
fault "Lap" offline
"Lap" delete "Team"
"Lap" mkdir "Team"
"Lap" create "Team/n3" c11
settle
"#;

#[test]
fn seed_33687_a_case_variant_of_the_mounts_place_is_not_the_mount() {
    passes_text(SEED_33687);
}

#[test]
fn seed_33687_companion_the_case_variant_listed_as_the_mount_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_33687).expect("the scenario"), |s| {
        s.devices
            .get_mut("Lap")
            .expect("device")
            .listed
            .insert(ListedAt::Hearth("team".into()), "mount_place_taken".into());
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 35107 (I10 reported; a checker fault): a share left and came
/// back, taking its folder back; the device then lost its database, and
/// Hearth deleted the one file the folder held of the share's. The
/// checker still read `Team` as the folder the share left behind (R6),
/// which takes no mount's place. A lost database forgets which folder a
/// mount left behind, as it forgets which is a mount's (the lead's Q1):
/// the folder, with a file the mount lacks, is `mount_place_taken`. The
/// rule narrowed; the companion keeps the database, and the same listing
/// is reported.
const SEED_35107: &str = r#"hearth-sync-scenario 2
seed 35107
device "Desk" ntfs +0
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=share
---
web mkdir "Team/d8"
"Desk" create "Team/d8/n3" c6
admin share-leave "Team"
admin share-arrive "Team"
fault "Desk" offline
fault "Desk" db-deleted
admin backend-delete "Team/d8/n3"
settle
"#;

#[test]
fn seed_35107_a_lost_database_forgets_the_departed_folder() {
    passes_text(SEED_35107);
}

#[test]
fn seed_35107_companion_without_the_loss_the_folder_is_the_mounts() {
    let text = SEED_35107.replace("fault \"Desk\" db-deleted\n", "");
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.devices
            .get_mut("Desk")
            .expect("device")
            .listed
            .insert(ListedAt::Device("Team".into()), "mount_place_taken".into());
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 36603 (I10 reported; a checker fault): the person moved the
/// mount's folder to `.htaccess` (the lead's rename ruling: a pair), the
/// share left (R6 at the folder where it is) and came back at its old
/// place. The checker ended the departure at the return; the return
/// takes back nothing of a folder moved away from that place before the
/// share left, which stays R6's where it is (Q3). The rule narrowed; the
/// companion moves the folder only after the return, and its listing
/// `no_longer_shared` is reported.
const SEED_36603: &str = r#"hearth-sync-scenario 2
seed 36603
device "Desk" hfsplus +46800
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=share
---
admin mount-move "Team" "n1"
"Desk" rename "n1" ".htaccess"
admin share-leave "Team"
admin share-arrive "Team"
settle
"#;

#[test]
fn seed_36603_a_departed_folder_moved_away_outlives_the_return() {
    passes_text(SEED_36603);
}

#[test]
fn seed_36603_companion_a_folder_moved_after_the_return_is_not_departed() {
    let text = SEED_36603.replace(
        "\"Desk\" rename \"n1\" \".htaccess\"\nadmin share-leave \"Team\"\nadmin share-arrive \"Team\"\n",
        "admin share-leave \"Team\"\nadmin share-arrive \"Team\"\n\"Desk\" rename \"n1\" \".htaccess\"\n",
    );
    assert_ne!(text, SEED_36603);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.devices.get_mut("Desk").expect("device").listed.insert(
            ListedAt::Device(".htaccess".into()),
            "no_longer_shared".into(),
        );
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 23582 (I9; a stand-in fault, `keep_places_of_holders`). On Lap
/// (APFS), offline, the person rotated `n1` (`c2`), `f6.txt` (`c3`, which
/// the web renamed `F6.TXT`) and `n3` (`c4`, refused `scan_unavailable`)
/// through `n5`. The refusal held back both items at `n3`, so Lap's `n1`
/// (entry 8's file) kept its name, pointing at Hearth's `F6.TXT`, while
/// Hearth's `n1` stayed entry 1's. Its synced row was put under the name
/// it keeps here, `n1`: it met entry 1's row there and was dropped, and
/// once Desk deleted `n1` the file went up again as new, `c3` twice. Such
/// a row is synced at Hearth's place, as the merge's rule of seed 39393
/// has it.
const SEED_23582: &str = r#"hearth-sync-scenario 2
seed 23582
device "Lap" apfs -18000
device "Desk" ext4 +3600
---
web create "n1" c2
web create "f6.txt" c3
web create "n3" c4
fault "Lap" offline
web rename "f6.txt" "F6.TXT"
admin refuse "n3" scan_unavailable
"Lap" rename "n1" "n5"
"Lap" rename "F6.TXT" "n1"
"Lap" rename "n3" "F6.TXT"
"Lap" rename "n5" "n3"
fault "Lap" online
"Desk" delete "n1"
settle
"#;

/// The path of the row Lap's first commit after step `from` gives the
/// entry `entry`, if it gives it one.
fn lap_row_of(t: &Trace, entry: u64, from: usize) -> Option<String> {
    let commit = t.steps.iter().skip(from).find(|s| {
        matches!(&s.event, Event::Engine { device, action: EngineAction::Note(what) }
            if device == "Lap" && what == "commit")
    })?;
    let synced = &commit.after.devices["Lap"].synced;
    synced
        .entries
        .keys()
        .find(|p| synced.id_at(p) == Some(entry))
        .cloned()
}

/// The step at which Lap comes online, and the entry Hearth then has at
/// `F6.TXT`.
fn lap_online_and_f6(t: &Trace) -> (usize, u64) {
    let online = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Fault { device, .. } if device == "Lap")
                && s.after.devices["Lap"].online
        })
        .expect("Lap comes online");
    let entry = t.steps[online]
        .after
        .server
        .tree
        .id_at("F6.TXT")
        .expect("Hearth's F6.TXT");
    (online, entry)
}

#[test]
fn seed_23582_a_row_kept_under_a_name_hearth_gives_another_is_at_hearths_place() {
    passes_text(SEED_23582);
    let sc = Scenario::parse(SEED_23582).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let (online, entry) = lap_online_and_f6(&t);
    assert_eq!(lap_row_of(&t, entry, online).as_deref(), Some("F6.TXT"));
}

/// The rule's other half: where the name the item keeps here is free on
/// Hearth, its row is under that name (Lap renames the file to `n9`).
#[test]
fn seed_23582_companion_a_row_kept_under_a_free_name_stays_there() {
    let text = SEED_23582.replace(
        "\"Lap\" rename \"F6.TXT\" \"n1\"\n",
        "\"Lap\" rename \"F6.TXT\" \"n9\"\n",
    );
    assert_ne!(text, SEED_23582);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let (online, entry) = lap_online_and_f6(&t);
    let pair = ListedAt::Device("n9".into());
    assert!(
        t.steps.iter().skip(online).any(|s| {
            s.after.devices["Lap"].listed.get(&pair).map(String::as_str)
                == Some("other_name:F6.TXT")
        }),
        "the pair is listed"
    );
    assert_eq!(lap_row_of(&t, entry, online).as_deref(), Some("n9"));
}

/// Seed 27120 (I8; a checker fault). Offline, Phone-1's person made a
/// folder `Team` with a file of their own; the mount `Team` then arrived
/// and waits on Hearth for that folder (`mount_place_taken`). The web
/// moved `d2/n2` into the mount, and Lap deleted `d2`, empty on Hearth by
/// then. On Phone-1 `n2` waits where it was, pointing into the mount
/// (seeds 21272, 23873), and holds `d2` there. By the lead's principle on
/// seed 29999 the mount's one listing covers what is held because of a
/// move into it: `d2` waits with it, listed nothing of its own. The
/// checker read `d2` as a folder Hearth lacks, unlisted.
const SEED_27120: &str = r#"hearth-sync-scenario 2
seed 27120
device "Lap" fat +19800
device "Phone-1" fat +46800
mount "Team" trash=no versions=yes perms=31 at-start=no kind=team
---
web mkdir "d2"
web create "d2/n2" c2
fault "Phone-1" offline
"Phone-1" mkdir "Team"
"Phone-1" create "Team/n4" c71
admin share-arrive "Team"
web rename "d2/n2" "Team/n2"
"Lap" delete "d2"
settle
"#;

#[test]
fn seed_27120_a_folder_held_for_a_move_into_a_waiting_mount_waits_with_it() {
    passes_text(SEED_27120);
}

/// The rule's limit: the folder is excused only while it holds the item
/// that waits. With that item out of it (on Phone-1's disk at `n2`, its
/// pointer with it), the folder Hearth deleted is reported.
#[test]
fn seed_27120_companion_a_folder_that_holds_nothing_waiting_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_27120).expect("the scenario"), |s| {
        let d = s.devices.get_mut("Phone-1").expect("device");
        let tree = std::sync::Arc::make_mut(&mut d.tree);
        let file = tree.entries.remove("d2/n2").expect("the waiting file");
        tree.entries.insert("n2".into(), file);
        let pointer = d
            .listed
            .remove(&ListedAt::Device("d2/n2".into()))
            .expect("the pointer");
        d.listed.insert(ListedAt::Device("n2".into()), pointer);
    });
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("d2")),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 40177 (I8, unshrunk I1; a stand-in fault, `take_mount_places`).
/// Desk's person deleted the folder of the share `Club` (listed
/// `mount_root_missing`) and made a folder of their own there (listed
/// `mount_place_taken`, shut out); offline, they deleted that folder too
/// and made another with a file in it. The listing standing at the place
/// made the stand-in pass the new folder over: it was merged as an
/// ordinary folder, and the listing, carried only for a folder shut out,
/// was dropped. A folder made again at the place is the person's as well,
/// listed and shut out in its turn.
const SEED_40177: &str = r#"hearth-sync-scenario 2
seed 40177
device "Desk" apfs +3600
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
"Desk" delete "Club"
"Desk" mkdir "Club"
fault "Desk" offline
"Desk" delete "Club"
"Desk" mkdir "Club"
"Desk" create "Club/n2" c15
settle
"#;

#[test]
fn seed_40177_a_folder_made_again_at_a_taken_place_is_the_persons_too() {
    passes_text(SEED_40177);
    let t = run(
        &Scenario::parse(SEED_40177).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["Desk"]
            .listed
            .get(&ListedAt::Device("Club".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
}

/// Its companion: the folder deleted and not made again, the place is
/// empty, and nothing stays listed at it but the mount's missing folder.
#[test]
fn seed_40177_companion_the_taken_place_emptied_lists_it_no_more() {
    let text = SEED_40177.replace(
        "\"Desk\" mkdir \"Club\"\n\"Desk\" create \"Club/n2\" c15\n",
        "",
    );
    assert_ne!(text, SEED_40177);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("steps").after;
    assert!(
        !end.devices["Desk"]
            .listed
            .contains_key(&ListedAt::Device("Club".into())),
        "{:?}",
        end.devices["Desk"].listed
    );
}

/// Seed 42228 (I1; a checker fault, `outcome`). Lap's person deleted the
/// folder of the share `Team` and made a folder of their own there with
/// `n2` (`c6`), listed `mount_place_taken`. The share left: the folder,
/// let go, went up into home, and the person then deleted it. Letting
/// the folder go counted `c6` as one more version beside the one made
/// (seed 22805's rule, for a copy of the share's file kept there), so the
/// person's delete retired one and the other was looked for. A file the
/// person made in the folder is live from its making (seed 30987's rule).
const SEED_42228: &str = r#"hearth-sync-scenario 2
seed 42228
device "Lap" hfsplus +0
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=share
---
"Lap" delete "Team"
"Lap" mkdir "Team"
"Lap" create "Team/n2" c6
admin share-leave "Team"
"Lap" delete "Team"
settle
"#;

#[test]
fn seed_42228_a_file_made_in_a_folder_let_go_is_one_version() {
    passes_text(SEED_42228);
}

/// Its companion: without the person's delete, the file is live, and
/// losing it from both Hearth and the disk is reported.
#[test]
fn seed_42228_companion_the_file_lost_without_a_delete_is_reported() {
    let text = SEED_42228.replace(
        "admin share-leave \"Team\"\n\"Lap\" delete \"Team\"\n",
        "admin share-leave \"Team\"\n",
    );
    assert_ne!(text, SEED_42228);
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        let server = std::sync::Arc::make_mut(&mut s.server.tree);
        server.entries.remove("Team/n2");
        server.ids.remove("Team/n2");
        let lap = s.devices.get_mut("Lap").expect("device");
        std::sync::Arc::make_mut(&mut lap.tree)
            .entries
            .remove("Team/n2");
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c6"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 46152 (I1 reported wrongly, of the proof on 054f9a9, span 46000).
/// A checker fault, in `check_folder_deletes` (`EntryPlaces::restart`):
/// under the policy Lap moved its synced `d1/d8` into its own `d6`,
/// refused `e2ee_required`, so the move waited with `d6` (R-E2EE-MOVE)
/// and the synced row stayed at `d1/d8`. At the settled point the checker
/// started again from the rows alone and forgot that the item was at
/// `d6/d8`; the person's delete of `d6/d8` then took no entry, and the
/// delete of Hearth's `d1/d8` it sent by the ordinary rows read as one
/// nobody made. Fixed: an entry whose item waits inside a folder held
/// whole keeps, across a settled point, its places inside that folder
/// while the disk holds them.
const SEED_46152: &str = r#"hearth-sync-scenario 2
seed 46152
device "Lap" apfs +0
---
web mkdir "d1"
admin e2ee-required on
"Lap" mkdir "d6"
"Lap" mkdir "d1/d8"
"Lap" rename "d1/d8" "d6/d8"
settle
"Lap" delete "d6/d8"
settle
"#;

#[test]
fn seed_46152_the_persons_delete_of_an_item_waiting_in_a_refused_folder_is_theirs() {
    passes_text(SEED_46152);
}

/// Its companion: without the person's delete, the item still waits in
/// `d6`, and a delete of Hearth's `d1/d8` is reported.
#[test]
fn seed_46152_companion_the_waiting_item_deleted_unasked_is_reported() {
    let text = SEED_46152.replace("\"Lap\" delete \"d6/d8\"\nsettle\n", "");
    assert_ne!(text, SEED_46152);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let wrong = with_folder_deleted(&t, "Lap", "d1/d8");
    assert!(
        reported(&wrong, Guarantee::I1, NOBODY_DELETED),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 47329 (I10 reported wrongly, of the proof on 054f9a9, span 46000).
/// A checker fault, in `touched_device_item` (`moved_back`): offline, Lap
/// moved its synced `d1` into its own `Team/d10`, which stays local
/// (listed `read_only_create`: the team is read-only), while the web
/// renamed `d1` to `d14`. Both moved, so Hearth's place wins (row C), and
/// R18 sends a move the rights refuse back "to where Hearth has it": the
/// engine moved the folder out to `d14`. The checker took a synced item
/// moved into the listed folder as part of it unless it went back to its
/// synced row's path, never to Hearth's new place. Fixed: it may also go
/// to the place Hearth has that row's entry at.
const SEED_47329: &str = r#"hearth-sync-scenario 2
seed 47329
device "Lap" apfs -18000
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=team
---
web mkdir "d1"
"Lap" mkdir "Team/d10"
fault "Lap" offline
"Lap" rename "d1" "Team/d10/d13"
web rename "d1" "d14"
settle
"#;

#[test]
fn seed_47329_an_item_moved_into_a_local_folder_goes_to_hearths_place() {
    passes_text(SEED_47329);
}

/// Its companion: the same item taken out of the listed folder to a
/// place that is neither its synced row's nor Hearth's is a touch of the
/// listed folder.
#[test]
fn seed_47329_companion_taken_out_elsewhere_is_reported() {
    let mut t = run(
        &Scenario::parse(SEED_47329).expect("the scenario"),
        Mutant::None,
    );
    let at = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Engine { device, .. } if device == "Lap")
                && s.after.devices["Lap"].tree.get("d14").is_some()
        })
        .expect("the step that takes the folder out");
    let lap = t.steps[at].after.devices.get_mut("Lap").expect("device");
    lap.tree = edited(&lap.tree, |tree| {
        let kind = tree
            .entries
            .remove("d14")
            .expect("the folder at Hearth's place");
        tree.entries.insert("d15".into(), kind);
    });
    assert!(
        reported(
            &t,
            Guarantee::I10,
            "listed item (read_only_create) left untouched"
        ),
        "{}",
        all_found(&t)
    );
}

/// Seed 46812 (I10 and I3, of the proof on 054f9a9, span 46000). A fault
/// of the stand-in, in `hold_back`: offline, Desk moved home's synced
/// `d2` into its own folder in the share `Team (2)`, which then left (R6:
/// the departed folder stays as it is, and `d2` waits in it, seed 24616).
/// The web then copied a file into Hearth's `d2`, and the round wrote it
/// into the departed folder under the waiting `d2`, and recorded a row of
/// it at `d2/n6`, which the disk never held. Fixed: what Hearth has below
/// an item that waits in a departed folder stays on Hearth, not
/// downloaded (the lead's principle on seeds 29999 and 5539: Hearth's old
/// place, with all below it, is covered by the folder's one listing).
const SEED_46812: &str = r#"hearth-sync-scenario 2
seed 46812
device "Lap" apfs +19800
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=5 at-start=no kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web mkdir "d1"
web mkdir "d2"
fault "Desk" offline
"Desk" mkdir "Team (2)/d6"
"Desk" rename "d2" "Team (2)/d6/d8"
admin share-leave "Team (2)"
settle
"Lap" retype "d1" c10
web copy "d1" "d2/n6"
settle
"#;

#[test]
fn seed_46812_what_hearth_adds_below_an_item_waiting_in_a_departed_folder_stays_there() {
    passes_text(SEED_46812);
    let t = run(
        &Scenario::parse(SEED_46812).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("a step").after;
    assert!(
        end.server.tree.get("d2/n6").is_some(),
        "Hearth keeps the copy"
    );
    assert!(
        end.devices["Desk"].tree.get("Team (2)/d6/d8/n6").is_none(),
        "nothing is written into the departed folder"
    );
}

/// Seed 48046 (I1, of the proof on 054f9a9, span 48000). A fault of the
/// stand-in, in `hearth_keeps_nothing`: `d2/n4` was changed behind
/// Hearth's back in home (`c2` to `c8`, a mount with versions: R52's
/// accepted risk there), and then the web moved `d2` into `Team (2)`,
/// which keeps no versions. Desk, offline meanwhile, replaced its `c2`
/// there with `c8` and, going by the record of the backend act alone,
/// put nothing in the computer's trash, so `c2` was nowhere. Fixed: a
/// replace on a mount without versions goes to the computer's trash
/// whatever came before (sync.md 3.7); the accepted risk is a replace on
/// a mount with versions only.
const SEED_48046: &str = r#"hearth-sync-scenario 2
seed 48046
device "Lap" fat -18000
device "Desk" ntfs -18000
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=team
mount "Team (2)" trash=yes versions=no perms=31 at-start=yes kind=share
---
web mkdir "d2"
web mkdir "d3"
web create "d3/n3" c2
"Lap" copy "d3/n3" "d2/n4"
"Desk" rename "d3/n3" "d2/n3"
"Lap" edit "d2/n3" c6
fault "Desk" offline
admin backend-edit "d2/n4" c8
web rename "d2" "Team (2)/d9"
settle
"#;

/// (Since the owner's rulings of 2026-12-06, "Hearth is source of truth"
/// and R55 as amended: on primary storage the replace takes Hearth's
/// content and Desk's synced `c2` leaves with nothing kept; on outside
/// storage, `Team (2)` of kind `external`, it goes to the computer's trash
/// as before.)
#[test]
fn seed_48046_a_replace_on_a_mount_without_versions_is_trashed_after_a_backend_edit() {
    for (kind, trashed) in [("share", false), ("external", true)] {
        let text = SEED_48046.replace(
            "mount \"Team (2)\" trash=yes versions=no perms=31 at-start=yes kind=share",
            &format!("mount \"Team (2)\" trash=yes versions=no perms=31 at-start=yes kind={kind}"),
        );
        passes_text(&text);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let end = &t.steps.last().expect("a step").after;
        assert_eq!(
            end.devices["Desk"].trash.iter().any(|(_, h)| h == "c2"),
            trashed,
            "{kind}: Desk's replaced c2 in the computer's trash"
        );
    }
}

/// Its companion: the file left in home, which keeps versions, is R52's
/// accepted risk: the replace takes `c2` away with nothing trashed, and
/// that passes as an outside change.
#[test]
fn seed_48046_companion_the_same_replace_in_home_is_the_accepted_risk() {
    let text = SEED_48046.replace("web rename \"d2\" \"Team (2)/d9\"\n", "");
    assert_ne!(text, SEED_48046);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert!(!end.devices["Desk"].trash.iter().any(|(_, h)| h == "c2"));
    assert_ne!(hearth_sync_model::check::outside_changes(&t).len(), 0);
}

/// Seed 47204 (3.11 reported wrongly, of the proof on 054f9a9, span
/// 46000). A checker fault, in `check/guard.rs` (`Guard::judge`): Desk
/// deleted `d10` with 51 of the 204 files of home, which is not past a
/// quarter, so neither Desk nor Phone-1 paused, rightly. The runs after
/// the settled point removed nothing, but the checker judged the old
/// count again at each, against the 153 files then left, and reported a
/// pause owed. Fixed: a count is judged only at a step that adds to it
/// (R1: the pause comes before a removal).
const SEED_47204: &str = r#"hearth-sync-scenario 2
seed 47204
device "Desk" apfs +3600
device "Phone-1" hfsplus +46800
---
"Desk" create "n1" c4
web mkdir "d6"
web create "d6/n3" c5
web create "d6/n4" c6
web create "d6/n5" c7
web create "d6/n6" c33
web create "d6/n7" c34
web create "d6/n8" c35
web create "d6/n9" c36
web create "d6/n10" c37
web create "d6/n11" c38
web create "d6/n12" c39
web create "d6/n13" c40
web create "d6/n14" c41
web create "d6/n15" c42
web create "d6/n16" c43
web create "d6/n17" c44
web create "d6/n18" c45
web create "d6/n19" c46
web create "d6/n20" c47
web create "d6/n21" c48
web create "d6/n22" c49
web create "d6/n23" c50
web create "d6/n24" c51
web create "d6/n25" c52
web create "d6/n26" c53
web create "d6/n27" c54
web create "d6/n28" c55
web create "d6/n29" c56
web create "d6/n30" c57
web create "d6/n31" c58
web create "d6/n32" c59
web create "d6/n33" c62
web mkdir "d8"
web create "d8/n3" c129
web create "d8/n4" c130
web create "d8/n5" c131
web create "d8/n35" c132
web create "d8/n36" c133
web create "d8/n37" c134
web create "d8/n38" c135
web create "d8/n39" c136
web create "d8/n40" c137
web create "d8/n41" c138
web create "d8/n42" c139
web create "d8/n43" c140
web create "d8/n44" c141
web create "d8/n45" c142
web create "d8/n46" c143
web create "d8/n47" c144
web create "d8/n48" c145
web create "d8/n49" c146
web create "d8/n50" c147
web create "d8/n51" c148
web create "d8/n52" c149
web create "d8/n53" c150
web create "d8/n54" c151
web create "d8/n55" c152
web create "d8/n56" c153
web create "d8/n57" c154
web create "d8/n58" c155
web create "d8/n59" c156
web create "d8/n6" c157
web create "d8/n7" c158
web create "d8/n8" c159
web create "d8/n9" c160
web create "d8/n10" c161
web create "d8/n11" c162
web create "d8/n12" c163
web create "d8/n13" c164
web create "d8/n14" c165
web create "d8/n15" c166
web create "d8/n16" c167
web create "d8/n17" c168
web create "d8/n18" c169
web create "d8/n19" c170
web create "d8/n20" c171
web create "d8/n21" c172
web create "d8/n22" c173
web create "d8/n23" c174
web create "d8/n24" c175
web create "d8/n25" c176
web create "d8/n26" c177
web create "d8/n27" c178
web create "d8/n28" c179
web create "d8/n29" c180
web create "d8/n30" c181
web create "d8/n31" c182
web create "d8/n32" c183
web create "d8/n60" c184
web create "d8/n61" c185
web create "d8/n33" c186
web create "d8/n62" c187
web create "d8/n63" c188
web mkdir "d9"
web create "d9/n3" c249
web create "d9/n4" c250
web create "d9/n5" c251
web create "d9/n35" c252
web create "d9/n36" c253
web create "d9/n37" c254
web create "d9/n38" c255
web create "d9/n39" c256
web create "d9/n40" c257
web create "d9/n41" c258
web create "d9/n42" c259
web create "d9/n43" c260
web create "d9/n44" c261
web create "d9/n45" c262
web create "d9/n46" c263
web create "d9/n47" c264
web create "d9/n48" c265
web create "d9/n49" c266
web create "d9/n50" c267
web create "d9/n51" c268
web create "d9/n52" c269
web create "d9/n53" c270
web create "d9/n54" c271
web create "d9/n55" c272
web create "d9/n56" c273
web create "d9/n57" c274
web create "d9/n58" c275
web create "d9/n59" c276
web create "d9/n6" c277
web create "d9/n7" c278
web create "d9/n8" c279
web create "d9/n9" c280
web create "d9/n10" c281
web create "d9/n11" c282
web create "d9/n12" c283
web create "d9/n13" c284
web create "d9/n14" c285
web create "d9/n15" c286
web create "d9/n16" c287
web create "d9/n17" c288
web create "d9/n18" c289
web create "d9/n19" c290
web create "d9/n20" c291
web create "d9/n21" c292
web create "d9/n22" c293
web create "d9/n23" c294
web create "d9/n24" c295
web create "d9/n25" c296
web create "d9/n26" c297
web create "d9/n27" c298
web create "d9/n28" c299
web create "d9/n29" c300
web create "d9/n30" c301
web create "d9/n31" c302
web create "d9/n32" c303
web create "d9/n60" c304
web create "d9/n61" c305
web create "d9/n33" c306
web create "d9/n62" c307
web create "d9/n63" c308
"Phone-1" create "d6/n60" c369
web mkdir "d10"
web create "d10/n3" c370
web create "d10/n4" c371
web create "d10/n5" c372
web create "d10/n35" c373
web create "d10/n36" c374
web create "d10/n37" c375
web create "d10/n38" c376
web create "d10/n39" c377
web create "d10/n40" c378
web create "d10/n41" c379
web create "d10/n42" c380
web create "d10/n43" c381
web create "d10/n44" c382
web create "d10/n45" c383
web create "d10/n46" c384
web create "d10/n47" c385
web create "d10/n48" c386
web create "d10/n49" c387
web create "d10/n50" c388
web create "d10/n51" c389
web create "d10/n52" c390
web create "d10/n53" c391
web create "d10/n54" c392
web create "d10/n55" c393
web create "d10/n56" c394
web create "d10/n57" c395
web create "d10/n58" c396
web create "d10/n59" c397
web create "d10/n6" c398
web create "d10/n7" c399
web create "d10/n8" c400
web create "d10/n9" c401
web create "d10/n10" c402
web create "d10/n11" c403
web create "d10/n12" c404
web create "d10/n13" c405
web create "d10/n14" c406
web create "d10/n15" c407
web create "d10/n16" c408
web create "d10/n17" c409
web create "d10/n18" c410
web create "d10/n19" c411
web create "d10/n20" c412
web create "d10/n21" c413
web create "d10/n22" c414
web create "d10/n23" c415
web create "d10/n24" c416
web create "d10/n25" c417
web create "d10/n26" c418
web create "d10/n27" c419
web create "d10/n28" c420
"Desk" delete "d10"
admin e2ee-required on
settle
"#;

#[test]
fn seed_47204_a_count_is_judged_only_where_a_step_adds_to_it() {
    passes_text(SEED_47204);
}

/// Its companion: one more file Phone-1 removes after the settled point
/// counts with the 51 against the 153 files left, and is reported.
#[test]
fn seed_47204_companion_one_more_removal_against_the_smaller_tree_is_reported() {
    let mut t = run(
        &Scenario::parse(SEED_47204).expect("the scenario"),
        Mutant::None,
    );
    let last = t.steps.len() - 1;
    assert!(matches!(&t.steps[last].event, Event::Engine { device, .. } if device == "Phone-1"));
    let phone = t.steps[last]
        .after
        .devices
        .get_mut("Phone-1")
        .expect("device");
    phone.tree = edited(&phone.tree, |tree| {
        tree.entries.remove("d6/n3").expect("a file of home");
    });
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::MassChange),
        "{}",
        all_found(&t)
    );
}

/// Seed 46119 (I1 and I2, of the proof on 054f9a9, span 46000). A fault
/// of the stand-in, in the round (`mounts_waiting_for_a_name`, used as
/// `roots_missing` is): the mount `Club` arrived where Lap's own `club`
/// holds the name on APFS, so it waits on Hearth, listed `name_clash`
/// (the lead's Q2). While Lap was paused for a mass change its person
/// edited `d19/n53`, and the web moved that file into `Club`. The round
/// took the file off the disk as gone from home, unsent edit and all.
/// Fixed by the lead's ruling on this seed: a mount waiting for a name is
/// not synced on that device; what Hearth moves into it leaves the device
/// by the ordinary rows, an unsent edit going up as a new file in home at
/// its place there, and Hearth's moved file is left alone.
const SEED_46119: &str = r#"hearth-sync-scenario 2
seed 46119
device "Lap" apfs +3600
mount "Team" trash=no versions=yes perms=1 at-start=yes kind=share
mount "Club" trash=yes versions=no perms=1 at-start=no kind=team
---
"Lap" mkdir "club"
admin share-arrive "Club"
web mkdir "d19"
web create "d19/n3" c31
web create "d19/n4" c32
web create "d19/n5" c33
web create "d19/n6" c34
web create "d19/n7" c35
web create "d19/n8" c36
web create "d19/n9" c37
web create "d19/n10" c38
web create "d19/n11" c39
web create "d19/n12" c40
web create "d19/n13" c41
web create "d19/n14" c42
web create "d19/n15" c43
web create "d19/n16" c44
web create "d19/n17" c45
web create "d19/n18" c46
web create "d19/n19" c47
web create "d19/n20" c48
web create "d19/n21" c49
web create "d19/n22" c50
web create "d19/n23" c51
web create "d19/n24" c52
web create "d19/n25" c53
web create "d19/n26" c54
web create "d19/n27" c55
web create "d19/n28" c56
web create "d19/n29" c57
web create "d19/n30" c58
web create "d19/n31" c59
web create "d19/n32" c60
web create "d19/n33" c61
web create "d19/n34" c62
web create "d19/n35" c63
web create "d19/n36" c64
web create "d19/n37" c65
web create "d19/n38" c66
web create "d19/n39" c67
web create "d19/n40" c68
web create "d19/n41" c69
web create "d19/n42" c70
web create "d19/n43" c71
web create "d19/n44" c72
web create "d19/n45" c73
web create "d19/n46" c74
web create "d19/n47" c75
web create "d19/n48" c76
web create "d19/n49" c77
web create "d19/n50" c78
web create "d19/n51" c79
web create "d19/n52" c80
web create "d19/n53" c81
web edit "d19/n3" c91
web edit "d19/n4" c92
web edit "d19/n5" c93
web edit "d19/n6" c94
web edit "d19/n7" c95
web edit "d19/n8" c96
web edit "d19/n9" c97
web edit "d19/n10" c98
web edit "d19/n11" c99
web edit "d19/n12" c100
web edit "d19/n13" c101
web edit "d19/n14" c102
web edit "d19/n15" c103
web edit "d19/n16" c104
web edit "d19/n17" c105
web edit "d19/n18" c106
web edit "d19/n19" c107
web edit "d19/n20" c108
web edit "d19/n21" c109
web edit "d19/n22" c110
web edit "d19/n23" c111
web edit "d19/n24" c112
web edit "d19/n25" c113
web edit "d19/n26" c114
web edit "d19/n27" c115
web edit "d19/n28" c116
web edit "d19/n29" c117
web edit "d19/n30" c118
web edit "d19/n31" c119
web edit "d19/n32" c120
web edit "d19/n33" c121
web edit "d19/n34" c122
web edit "d19/n35" c123
web edit "d19/n36" c124
web edit "d19/n37" c125
web edit "d19/n38" c126
web edit "d19/n39" c127
web edit "d19/n40" c128
web edit "d19/n41" c129
web edit "d19/n42" c130
web edit "d19/n43" c131
web edit "d19/n44" c132
web edit "d19/n45" c133
web edit "d19/n46" c134
web edit "d19/n47" c135
web edit "d19/n48" c136
web edit "d19/n49" c137
web edit "d19/n50" c138
web edit "d19/n51" c139
web edit "d19/n52" c140
web edit "d19/n53" c141
"Lap" edit "d19/n53" c142
web rename "d19/n53" "Club/n55"
confirm "Lap"
settle
"#;

#[test]
fn seed_46119_an_unsent_edit_of_a_file_moved_into_a_waiting_mount_goes_up_as_new() {
    passes_text(SEED_46119);
    let t = run(
        &Scenario::parse(SEED_46119).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("d19/n53").map(String::as_str),
        Some("c142")
    );
    assert_eq!(
        end.server.tree.hash_at("Club/n55").map(String::as_str),
        Some("c141")
    );
    assert_eq!(
        end.devices["Lap"]
            .tree
            .hash_at("d19/n53")
            .map(String::as_str),
        Some("c142")
    );
}

/// Its companion: without the person's edit the file leaves Lap by the
/// ordinary rows, and nothing goes up in its place.
#[test]
fn seed_46119_companion_without_an_edit_the_file_just_leaves_the_device() {
    let text = SEED_46119.replace("\"Lap\" edit \"d19/n53\" c142\n", "");
    assert_ne!(text, SEED_46119);
    passes_text(&text);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert!(end.server.tree.get("d19/n53").is_none());
    assert!(end.devices["Lap"].tree.get("d19/n53").is_none());
    assert_eq!(
        end.server.tree.hash_at("Club/n55").map(String::as_str),
        Some("c141")
    );
}

/// Seed 50642 (I1 reported wrongly, of the proof on 054f9a9, span 50000).
/// A checker fault, in `outcome::check_versions`: Phone-1 renamed its
/// synced `n1` to `.DS_Store`, which is for sync its delete (R21 part 2),
/// and the delete went; renamed back out to `n3`, the file went up as a
/// new one (a creation), and the web then edited `n3`. The checker
/// retired nothing at the first rename and counted the rename out as one
/// more version, so `c2` was looked for after the web's edit. Fixed: a
/// device rename into a name outside sync retires what it takes out, as
/// a delete would, with a delete's rights; renamed back out unseen by its
/// engine (a move, seed 4783) it is live again.
const SEED_50642: &str = r#"hearth-sync-scenario 2
seed 50642
device "Phone-1" fat -18000
---
web create "n1" c2
"Phone-1" rename "n1" ".DS_Store"
"Phone-1" rename ".DS_Store" "n3"
web edit "n3" c5
settle
"#;

#[test]
fn seed_50642_a_rename_into_a_name_outside_sync_is_a_delete_for_sync() {
    passes_text(SEED_50642);
}

/// Its companion: without the web's edit, the file renamed back out is
/// a live version, and losing it from Hearth and the disk is reported.
#[test]
fn seed_50642_companion_the_file_renamed_back_out_is_live() {
    let text = SEED_50642.replace("web edit \"n3\" c5\n", "");
    assert_ne!(text, SEED_50642);
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.remove("n3");
            t.ids.remove("n3");
        });
        let phone = s.devices.get_mut("Phone-1").expect("device");
        phone.tree = edited(&phone.tree, |t| {
            t.entries.remove("n3");
        });
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c2"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 51322 (I9 reported wrongly, of the proof on 054f9a9, span 50000).
/// A checker fault, in `outcome::check_versions`: the share `Team`, moved
/// to `n3`, left (R6), and Lap and Phone-1 each moved their own copy of
/// the departed folder out into home. Each copy goes up from where it is
/// as a file of its own, so two files hold `c8`; the checker made the
/// content live once whoever moved it out. Fixed: each file moved out of
/// a departed folder that the share had taken away is one more version,
/// once per file.
const SEED_51322: &str = r#"hearth-sync-scenario 2
seed 51322
device "Lap" ext4 +0
device "Phone-1" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/n2" c8
admin mount-move "Team" "n3"
admin share-leave "Team"
"Lap" rename "n3" "d11"
"Phone-1" rename "n3" "d12"
settle
"#;

#[test]
fn seed_51322_each_copy_moved_out_of_a_departed_folder_is_its_own_version() {
    passes_text(SEED_51322);
}

/// Its companion: a third file of `c8` on Hearth is one more than people
/// made, and is reported.
#[test]
fn seed_51322_companion_a_third_copy_is_reported() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_51322).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "n9".into(),
                hearth_sync_model::tree::Kind::File {
                    hash: "c8".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("n9".into(), 99);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I9, "once per version people made"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 52513 (I10 reported wrongly, of the proof on 054f9a9, span
/// 52000). A checker fault, in `History` (`known_folders`): the share
/// `Club` left, its folder stayed on Lap as a departed folder (R6), the
/// web made a home folder `Club`, and the share came back as `Club (2)`
/// (contract (o); the lead's Q3: the same mount, synced at its new
/// place). Lap's person then deleted the departed folder at `Club`. The
/// checker still knew that folder as the mount's and read the delete as
/// a removal of the mount's folder (`mount_root_missing`). Fixed: a mount
/// that leaves takes no folder with it; its return makes its folder known
/// again where its root is synced.
const SEED_52513: &str = r#"hearth-sync-scenario 2
seed 52513
device "Lap" ntfs +3600
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=share
---
admin share-leave "Club"
web mkdir "Club"
admin share-arrive "Club"
"Lap" delete "Club"
settle
"#;

#[test]
fn seed_52513_a_departed_folder_deleted_is_no_mounts_folder() {
    passes_text(SEED_52513);
}

/// Its companion: the person's delete of the returned mount's folder at
/// `Club (2)` is a removal of the mount's folder, listed
/// `mount_root_missing`, and without the listing it is reported.
#[test]
fn seed_52513_companion_the_returned_mounts_folder_deleted_is_missing() {
    let text = SEED_52513.replace("\"Lap\" delete \"Club\"\n", "\"Lap\" delete \"Club (2)\"\n");
    assert_ne!(text, SEED_52513);
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        let lap = s.devices.get_mut("Lap").expect("device");
        lap.listed.retain(|_, why| why != "mount_root_missing");
    });
    assert!(
        reported(&wrong, Guarantee::I10, "mount_root_missing"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 7352 (I7 reported wrongly, of the proof on a3cfe0b, span 6000;
/// seeds 13874 and 47002 the same). A checker fault, in
/// `outcome::check_outcome`: Lap copied the synced `n2` to `Thumbs.db`,
/// and offline renamed `n2` to `n4`, the copy to `n2` and `n4` on to
/// `Thumbs.db`, then edited `Thumbs.db`. The last rename is the delete for
/// sync of the original (R21 part 2) and retired `c3` once; the edit of
/// the file out there retired it a second time, while the copy at `n2`,
/// a version the person made, went up and was live. Fixed: replacing or
/// deleting a file the person took out of sync retires nothing more.
const SEED_7352: &str = r#"hearth-sync-scenario 2
seed 7352
device "Lap" ntfs +0
---
web create "n1" c3
"Lap" rename "n1" "n2"
"Lap" copy "n2" "Thumbs.db"
fault "Lap" offline
"Lap" rename "n2" "n4"
"Lap" rename "Thumbs.db" "n2"
"Lap" rename "n4" "Thumbs.db"
fault "Lap" online
"Lap" edit "Thumbs.db" c8
settle
"#;

#[test]
fn seed_7352_a_file_taken_out_of_sync_is_retired_once() {
    passes_text(SEED_7352);
}

/// Its companion: the copy at `n2` is live, and losing it from Hearth and
/// the disk is reported.
#[test]
fn seed_7352_companion_the_copy_brought_in_is_live() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_7352).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.remove("n2");
            t.ids.remove("n2");
        });
        let lap = s.devices.get_mut("Lap").expect("device");
        lap.tree = edited(&lap.tree, |t| {
            t.entries.remove("n2");
        });
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c3"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 17864 (I1 reported wrongly, of the proof on a3cfe0b, span 16000).
/// A checker fault, in `outcome::check_outcome`: Lap, offline, renamed
/// `d1` to `.DS_Store` (a delete for sync of `d1/n2`) and back to `n4`
/// (a move its engine never saw, so no delete); meanwhile Desk moved
/// `d1/n2` to `n2` and the web deleted it. The web's delete of the same
/// file was folded into the retirement Lap's rename had made, and the
/// rename back undid both. Fixed: where another person also deleted or
/// replaced a file a device took out of sync, the rename back out gives
/// it no life again.
const SEED_17864: &str = r#"hearth-sync-scenario 2
seed 17864
device "Lap" ext4 +3600
device "Desk" hfsplus +0
---
web mkdir "d1"
web create "d1/n2" c1
fault "Lap" offline
"Desk" rename "d1/n2" "n2"
"Lap" rename "d1" ".DS_Store"
web delete "n2"
"Lap" rename ".DS_Store" "n4"
settle
"#;

#[test]
fn seed_17864_a_delete_by_another_person_stands_through_a_rename_back() {
    passes_text(SEED_17864);
}

/// Its companion: without the web's delete, `c1` is live, and losing it
/// everywhere is reported.
#[test]
fn seed_17864_companion_without_the_delete_the_file_is_live() {
    let text = SEED_17864.replace("web delete \"n2\"\n", "");
    assert_ne!(text, SEED_17864);
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        let gone = |t: &mut PathTree| {
            let paths: Vec<String> = t
                .entries
                .iter()
                .filter(|(_, k)| k.hash().is_some_and(|h| h == "c1"))
                .map(|(p, _)| p.clone())
                .collect();
            for p in paths {
                t.entries.remove(&p);
                t.ids.remove(&p);
            }
        };
        s.server.tree = edited(&s.server.tree, gone);
        for d in s.devices.values_mut() {
            d.tree = edited(&d.tree, gone);
        }
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c1"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 16189 (3.11 reported wrongly, of the proof on a3cfe0b, span 16000;
/// seeds 9910, 12755, 13922, 15775, 45953 and 53108 the same, 39679
/// below). A stand-in fault, in `mass_change`: Lap's plan to take the
/// web's fifty-one edits of `d8` paused (the disk's side of home); the
/// web then moved `d8` into the share `Team`, and the confirmed plan
/// paused again for `Team`. A pause shown while an approval runs names
/// the running approval's windows too (seed 6630), and so it named home's
/// as well, where nothing of the plan was left: MR2's addition reports
/// such a window. Fixed: a running approval's window is named again only
/// while the plan left still has items in it.
const SEED_16189: &str = r#"hearth-sync-scenario 2
seed 16189
device "Lap" ext4 +19800
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=share
---
web mkdir "d8"
web create "d8/n2" c7
web create "d8/n3" c8
web create "d8/n4" c18
web create "d8/n5" c19
web create "d8/n6" c20
web create "d8/n7" c21
web create "d8/n8" c22
web create "d8/n9" c23
web create "d8/n10" c24
web create "d8/n11" c25
web create "d8/n12" c26
web create "d8/n13" c27
web create "d8/n14" c28
web create "d8/n15" c29
web create "d8/n16" c30
web create "d8/n17" c31
web create "d8/n18" c32
web create "d8/n19" c33
web create "d8/n20" c34
web create "d8/n21" c35
web create "d8/n22" c36
web create "d8/n23" c37
web create "d8/n24" c38
web create "d8/n25" c39
web create "d8/n26" c40
web create "d8/n27" c41
web create "d8/n28" c42
web create "d8/n29" c43
web create "d8/n30" c44
web create "d8/n31" c45
web create "d8/n32" c46
web create "d8/n33" c47
web create "d8/n34" c48
web create "d8/n35" c49
web create "d8/n36" c50
web create "d8/n37" c51
web create "d8/n38" c52
web create "d8/n39" c53
web create "d8/n40" c54
web create "d8/n41" c55
web create "d8/n42" c56
web create "d8/n43" c57
web create "d8/n44" c58
web create "d8/n45" c59
web create "d8/n46" c60
web create "d8/n47" c61
web create "d8/n48" c62
web create "d8/n49" c63
web create "d8/n50" c64
web create "d8/n51" c65
web create "d8/n52" c66
fault "Lap" offline
web edit "d8/n2" c67
web edit "d8/n3" c68
web edit "d8/n4" c78
web edit "d8/n5" c79
web edit "d8/n6" c80
web edit "d8/n7" c81
web edit "d8/n8" c82
web edit "d8/n9" c83
web edit "d8/n10" c84
web edit "d8/n11" c85
web edit "d8/n12" c86
web edit "d8/n13" c87
web edit "d8/n14" c88
web edit "d8/n15" c89
web edit "d8/n16" c90
web edit "d8/n17" c91
web edit "d8/n18" c92
web edit "d8/n19" c93
web edit "d8/n20" c94
web edit "d8/n21" c95
web edit "d8/n22" c96
web edit "d8/n23" c97
web edit "d8/n24" c98
web edit "d8/n25" c99
web edit "d8/n26" c100
web edit "d8/n27" c101
web edit "d8/n28" c102
web edit "d8/n29" c103
web edit "d8/n30" c104
web edit "d8/n31" c105
web edit "d8/n32" c106
web edit "d8/n33" c107
web edit "d8/n34" c108
web edit "d8/n35" c109
web edit "d8/n36" c110
web edit "d8/n37" c111
web edit "d8/n38" c112
web edit "d8/n39" c113
web edit "d8/n40" c114
web edit "d8/n41" c115
web edit "d8/n42" c116
web edit "d8/n43" c117
web edit "d8/n44" c118
web edit "d8/n45" c119
web edit "d8/n46" c120
web edit "d8/n47" c121
web edit "d8/n48" c122
web edit "d8/n49" c123
web edit "d8/n50" c124
web edit "d8/n51" c125
web edit "d8/n52" c126
fault "Lap" online
web rename "d8" "Team/d10"
confirm "Lap"
confirm "Lap"
settle
"#;

#[test]
fn seed_16189_a_pause_names_no_window_its_plan_left() {
    passes_text(SEED_16189);
}

/// The same fault, the plan changed by the person instead (seed 39679 of
/// the proof on a3cfe0b, span 38000): Desk deleted `d12` while the pause
/// for the web's edits in it stood.
const SEED_39679: &str = r#"hearth-sync-scenario 2
seed 39679
device "Desk" fat -18000
---
web mkdir "d12"
web create "d12/n2" c144
web create "d12/n3" c145
web create "d12/n4" c146
web create "d12/n5" c147
web create "d12/n6" c148
web create "d12/n7" c149
web create "d12/n8" c150
web create "d12/n9" c151
web create "d12/n10" c152
web create "d12/n11" c153
web create "d12/n12" c154
web create "d12/n13" c155
web create "d12/n14" c156
web create "d12/n15" c157
web create "d12/n16" c158
web create "d12/n17" c159
web create "d12/n18" c160
web create "d12/n19" c161
web create "d12/n20" c162
web create "d12/n21" c163
web create "d12/n22" c164
web create "d12/n23" c165
web create "d12/n24" c166
web create "d12/n25" c167
web create "d12/n26" c168
web create "d12/n27" c169
web create "d12/n28" c170
web create "d12/n29" c171
web create "d12/n30" c172
web create "d12/n31" c173
web create "d12/n32" c174
web create "d12/n33" c175
web create "d12/n34" c176
web create "d12/n35" c177
web create "d12/n36" c178
web create "d12/n37" c179
web create "d12/n38" c180
web create "d12/n39" c181
web create "d12/n40" c182
web create "d12/n41" c183
web create "d12/n42" c184
web create "d12/n43" c185
web create "d12/n44" c186
web create "d12/n45" c187
web create "d12/n46" c188
web create "d12/n47" c189
web create "d12/n48" c190
web create "d12/n49" c191
web create "d12/n50" c192
web create "d12/n51" c193
web create "d12/n52" c194
web create "d12/n53" c195
web edit "d12/n3" c205
web edit "d12/n4" c206
web edit "d12/n5" c207
web edit "d12/n6" c208
web edit "d12/n7" c209
web edit "d12/n8" c210
web edit "d12/n9" c211
web edit "d12/n10" c212
web edit "d12/n11" c213
web edit "d12/n12" c214
web edit "d12/n13" c215
web edit "d12/n14" c216
web edit "d12/n15" c217
web edit "d12/n16" c218
web edit "d12/n17" c219
web edit "d12/n18" c220
web edit "d12/n19" c221
web edit "d12/n20" c222
web edit "d12/n21" c223
web edit "d12/n22" c224
web edit "d12/n23" c225
web edit "d12/n24" c226
web edit "d12/n25" c227
web edit "d12/n26" c228
web edit "d12/n27" c229
web edit "d12/n28" c230
web edit "d12/n29" c231
web edit "d12/n30" c232
web edit "d12/n31" c233
web edit "d12/n32" c234
web edit "d12/n33" c235
web edit "d12/n34" c236
web edit "d12/n35" c237
web edit "d12/n36" c238
web edit "d12/n37" c239
web edit "d12/n38" c240
web edit "d12/n39" c241
web edit "d12/n40" c242
web edit "d12/n41" c243
web edit "d12/n42" c244
web edit "d12/n43" c245
web edit "d12/n44" c246
web edit "d12/n45" c247
web edit "d12/n46" c248
web edit "d12/n47" c249
web edit "d12/n48" c250
web edit "d12/n49" c251
web edit "d12/n50" c252
web edit "d12/n51" c253
web edit "d12/n52" c254
web edit "d12/n53" c255
"Desk" delete "d12"
confirm "Desk"
confirm "Desk"
settle
"#;

#[test]
fn seed_39679_a_pause_names_no_window_its_plan_left_after_a_delete() {
    passes_text(SEED_39679);
}

/// Seed 17279 (I1 reported wrongly, of the proof on f789e66, the
/// determinism pair at 17000). A checker fault, in `LostDisk::update`:
/// Lap renamed `d1` to `Thumbs.db`, a delete for sync of `d1/n2`, lost
/// its database, and deleted `Thumbs.db/n2`. The lost database's count
/// took the file under the ignored name for one the engine keeps or
/// sends again, so `c3` read as live after the person's delete. Fixed:
/// what a lost disk holds outside sync gives no content life again.
const SEED_17279: &str = r#"hearth-sync-scenario 2
seed 17279
device "Lap" apfs +46800
---
web mkdir "d1"
web create "d1/n2" c3
"Lap" rename "d1" "Thumbs.db"
fault "Lap" db-deleted
"Lap" delete "Thumbs.db/n2"
settle
"#;

#[test]
fn seed_17279_a_lost_disk_gives_no_life_to_what_it_holds_outside_sync() {
    passes_text(SEED_17279);
}

/// Its companion: renamed to a name inside sync and kept, the folder's
/// file is the person's on the lost disk, and losing it everywhere is
/// reported.
#[test]
fn seed_17279_companion_a_lost_disk_file_inside_sync_is_live() {
    let text = SEED_17279
        .replace("\"Lap\" delete \"Thumbs.db/n2\"\n", "")
        .replace("\"Thumbs.db\"", "\"d9\"");
    assert!(text.contains("\"d9\"") && !text.contains("\"Lap\" delete"));
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        let gone = |t: &mut PathTree| {
            let paths: Vec<String> = t
                .entries
                .iter()
                .filter(|(_, k)| k.hash().is_some_and(|h| h == "c3"))
                .map(|(p, _)| p.clone())
                .collect();
            for p in paths {
                t.entries.remove(&p);
                t.ids.remove(&p);
            }
        };
        s.server.tree = edited(&s.server.tree, gone);
        for d in s.devices.values_mut() {
            d.tree = edited(&d.tree, gone);
        }
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c3"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 42299 (I7 reported wrongly, of the proof on a3cfe0b, span 42000).
/// A checker fault, in `outcome::check_outcome`: Desk copied the synced
/// `n1` to `cache.tmp` and, offline, renamed `n1` to `n3`, the copy to
/// `n1` and `n3` on to `cache.tmp` (a delete for sync of the original);
/// the web deleted the copy, and Desk renamed `cache.tmp` to `n4`. The
/// check remembered `c2` as made at `cache.tmp` by the copy, so the
/// original renamed back out read as that copy and no new version.
/// Fixed: what the person made follows the person's renames.
const SEED_42299: &str = r#"hearth-sync-scenario 2
seed 42299
device "Desk" ntfs +19800
---
web create "n1" c2
"Desk" copy "n1" "cache.tmp"
fault "Desk" offline
"Desk" rename "n1" "n3"
"Desk" rename "cache.tmp" "n1"
"Desk" rename "n3" "cache.tmp"
fault "Desk" online
web delete "n1"
"Desk" rename "cache.tmp" "n4"
settle
"#;

#[test]
fn seed_42299_a_file_renamed_out_of_sync_and_back_is_a_new_version() {
    passes_text(SEED_42299);
}

/// Its companion: that new version is live, and losing it from Hearth
/// and the disk is reported.
#[test]
fn seed_42299_companion_the_version_renamed_back_is_live() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_42299).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.remove("n4");
            t.ids.remove("n4");
        });
        let desk = s.devices.get_mut("Desk").expect("device");
        desk.tree = edited(&desk.tree, |t| {
            t.entries.remove("n4");
        });
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c2"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 40177 again, generated whole (I1 reported wrongly, of the proof
/// on 276d118, span 40000). A checker fault, in `outcome::check_outcome`:
/// Desk deleted the share `Club`'s folder, made one of its own there
/// (`mount_place_taken`) and moved its synced `n1/n2` into it; the share
/// left, the folder went up as home's, and Desk deleted it. The folder
/// let go counted every file in it as one more version of the person's,
/// and so `n1/n2`, the same file its engine moved on Hearth, twice.
/// Fixed: a synced file the person moved into such a folder is one file.
const SEED_40177_WHOLE: &str = r#"hearth-sync-scenario 2
seed 40177
device "Desk" apfs +3600
mount "Club" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "n1" c1
"Desk" retype "n1" c5
web create "n1/n2" c6
"Desk" delete "Club"
"Desk" mkdir "Club"
"Desk" rename "n1/n2" "Club/n2"
admin share-leave "Club"
"Desk" delete "Club"
settle
"#;

#[test]
fn seed_40177_a_synced_file_moved_into_a_folder_let_go_is_one_file() {
    passes_text(SEED_40177_WHOLE);
}

/// Its companion: kept, that file is live, and losing it from Hearth and
/// the disk is reported.
#[test]
fn seed_40177_companion_the_file_in_the_folder_let_go_is_live() {
    let text = SEED_40177_WHOLE.replace(
        "admin share-leave \"Club\"\n\"Desk\" delete \"Club\"\n",
        "admin share-leave \"Club\"\n",
    );
    assert_ne!(text, SEED_40177_WHOLE);
    passes_text(&text);
    let wrong = last_settled_changed(&Scenario::parse(&text).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.remove("Club/n2");
            t.ids.remove("Club/n2");
        });
        let desk = s.devices.get_mut("Desk").expect("device");
        desk.tree = edited(&desk.tree, |t| {
            t.entries.remove("Club/n2");
        });
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c6"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 13874 (I7 reported wrongly, of the proof on ac6f675, span 12000).
/// The fault of seed 7352 across a settled point: Lap renamed the web's
/// `n16` to `.~lock.report.odt#` (a delete for sync) and, after the
/// settle, copied it to `n18` and made the original a folder. The record
/// of what a rename took out lasted only to the settled point, so the
/// type change retired `c73` a second time while the copy was live.
/// Fixed: that record lasts until the file comes back into sync.
const SEED_13874: &str = r#"hearth-sync-scenario 2
seed 13874
device "Lap" ntfs +46800
---
web mkdir "d11"
web mkdir "d11/n2"
web mkdir "d11/n2/n3"
web mkdir "d11/n2/n3/n4"
web mkdir "d11/n2/n3/n4/n5"
web mkdir "d11/n2/n3/n4/n5/n6"
web mkdir "d11/n2/n3/n4/n5/n6/n7"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13"
web mkdir "d11/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14"
web rename "d11" "d12"
web create "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n16" c73
"Lap" rename "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n16" "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/.~lock.report.odt#"
settle
"Lap" copy "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/.~lock.report.odt#" "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/n18"
"Lap" retype "d12/n2/n3/n4/n5/n6/n7/n8/n9/n10/n11/n12/n13/n14/.~lock.report.odt#" c80
settle
"#;

#[test]
fn seed_13874_a_file_taken_out_of_sync_stays_retired_once_across_a_settle() {
    passes_text(SEED_13874);
}

/// Every file of content `h` taken off Hearth and every disk.
fn without_content(s: &mut Snapshot, h: &str) {
    let gone = |t: &mut PathTree| {
        let paths: Vec<String> = t
            .entries
            .iter()
            .filter(|(_, k)| k.hash().is_some_and(|x| x == h))
            .map(|(p, _)| p.clone())
            .collect();
        for p in paths {
            t.entries.remove(&p);
            t.ids.remove(&p);
        }
    };
    s.server.tree = edited(&s.server.tree, gone);
    for d in s.devices.values_mut() {
        d.tree = edited(&d.tree, gone);
    }
}

/// Seed 13874's companion (the fifth review's probe 6): the copy the
/// person brought back into sync after the settle is live, so losing
/// `c73` from Hearth and every disk is reported. The record of what a
/// rename took out of sync excuses the retired file only, never the copy.
const SEED_13874_COMPANION: &str = r#"hearth-sync-scenario 2
seed 6
device "Lap" ntfs +0
---
web create "n16" c73
settle
"Lap" rename "n16" ".~lock.report.odt#"
settle
"Lap" copy ".~lock.report.odt#" "n18"
"Lap" retype ".~lock.report.odt#" c80
settle
"#;

#[test]
fn seed_13874_companion_the_copy_brought_into_sync_is_live() {
    passes_text(SEED_13874_COMPANION);
    let sc = Scenario::parse(SEED_13874_COMPANION).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| without_content(s, "c73"));
    assert!(
        reported(&wrong, Guarantee::I1, "c73"),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 26185 (I7 reported wrongly, of the proof on 869f05e, span 26000;
/// seed 49519 the same). A checker fault, from seed 42299's fix: the
/// person's edit of `d2/n2`, renamed to `d2/cache.tmp` (a delete for
/// sync) and on to `d2/n4`, was still taken for a content made under
/// the name outside sync, so the rename back into sync made no new
/// version. Fixed: a rename out of sync takes the record of what the
/// person made there with it, as the delete for sync it is.
const SEED_26185: &str = r#"hearth-sync-scenario 2
seed 26185
device "My:PC|with a name over thirty characters" ntfs +0
---
web mkdir "d2"
web create "d2/n2" c4
"My:PC|with a name over thirty characters" edit "d2/n2" c6
"My:PC|with a name over thirty characters" rename "d2/n2" "d2/cache.tmp"
"My:PC|with a name over thirty characters" rename "d2/cache.tmp" "d2/n4"
settle
"#;

#[test]
fn seed_26185_an_edit_renamed_out_of_sync_and_back_is_a_new_version() {
    passes_text(SEED_26185);
}

/// Its companion: that version is live, and losing it from Hearth and
/// the disk is reported.
#[test]
fn seed_26185_companion_the_version_renamed_back_is_live() {
    let wrong = last_settled_changed(&Scenario::parse(SEED_26185).expect("the scenario"), |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.remove("d2/n4");
            t.ids.remove("d2/n4");
        });
        for d in s.devices.values_mut() {
            d.tree = edited(&d.tree, |t| {
                t.entries.remove("d2/n4");
            });
        }
    });
    assert!(
        reported(&wrong, Guarantee::I1, "c6"),
        "{}",
        all_found(&wrong)
    );
}

/// The lead's ruling on a removed mount's folder (seeds 9157, 9276,
/// 14315), its third sentence, from the fifth review's probe 5 (finding
/// 1, blocking): offline, Lap edited `d1/n1` after it had removed
/// `Team`'s folder, and the web moved the file into `Team`. The edit goes
/// up as new in home, and Hearth's moved file stays in the share. The
/// checker reported `c1` at `Team/n2` (I7: "a person replaced it after
/// seeing it"), its allowance for content below an item waiting on
/// Hearth knowing `name_clash` and `device_refused:` only. Fixed: a mount
/// listed `mount_root_missing` is such an item too.
const RULING_REMOVED_MOUNT_EDIT: &str = r#"hearth-sync-scenario 2
seed 5
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d1"
web create "d1/n1" c1
settle
"Lap" delete "Team"
settle
fault "Lap" offline
"Lap" edit "d1/n1" c9
web rename "d1/n1" "Team/n2"
fault "Lap" online
settle
"#;

#[test]
fn ruling_removed_mount_an_edit_of_a_file_moved_into_it_goes_up_as_new() {
    let sc = Scenario::parse(RULING_REMOVED_MOUNT_EDIT).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("d1/n1").map(String::as_str),
        Some("c9")
    );
    assert_eq!(
        end.server.tree.hash_at("Team/n2").map(String::as_str),
        Some("c1")
    );
    passes_text(RULING_REMOVED_MOUNT_EDIT);
}

/// Its companion: the edit left on the device only, unsent, is reported,
/// unlisted or under a listing of either kind.
#[test]
fn ruling_removed_mount_companion_the_edit_left_unsent_is_reported() {
    let sc = Scenario::parse(RULING_REMOVED_MOUNT_EDIT).expect("the scenario");
    for listing in [None, Some("other_name:Team/n2"), Some("name_clash")] {
        let wrong = last_settled_changed(&sc, |s| {
            s.server.tree = edited(&s.server.tree, |t| {
                t.entries.remove("d1/n1");
                t.ids.remove("d1/n1");
            });
            if let Some(why) = listing {
                let lap = s.devices.get_mut("Lap").expect("the device");
                lap.listed
                    .insert(ListedAt::Device("d1/n1".to_string()), why.to_string());
            }
        });
        assert!(
            !check_trace(&wrong, &CheckConfig::plan_defaults()).is_empty(),
            "{listing:?}"
        );
    }
    // And the edit lost everywhere is I1.
    let wrong = last_settled_changed(&sc, |s| without_content(s, "c9"));
    assert!(
        reported(&wrong, Guarantee::I1, "c9"),
        "{}",
        all_found(&wrong)
    );
}

// The lead's ruling of 2026-12-04 on seed 28211: "Holds keep names and
// moves, never unsent content, without exception" (docs/model.md has the
// text). One regression per point and per path of the stand-in's
// `send_held_edits`, each with a companion: the run that keeps the edit
// on the device only (the stand-in's mutant `HoldsUnsentEdits`, the
// reading before the ruling) is reported by the rule of its own,
// `check::check_held_edits`, and the edit lost everywhere by I1.

/// The run of `text` by the sync that keeps unsent edits waiting behind
/// a hold of a mount is reported by the ruling's own rule.
fn held_edit_reported(text: &str) {
    let sc = Scenario::parse(text).expect("the scenario");
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "an unsent edit behind a hold of a mount"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The run of `text` by the sync that freezes a mount it syncs, with all
/// in its folder at the old place, while the person's folder holds the
/// mount's new place (the stand-in's mutant `HoldsUnsentEdits`, as the
/// model read these scenes before the lead's decision of 2026-12-04 on
/// case (b) of seed 21045) is reported for the content the share owes:
/// I8 at the device's file `kept` in the share's folder, which Hearth
/// should hold with content `hash` at `owed`, the file's place through
/// the pair (the review of 2026-12-05, its finding 3: this asked for any
/// I8 anywhere in the run).
fn frozen_share_reported(text: &str, kept: &str, owed: &str, hash: &str) {
    let sc = Scenario::parse(text).expect("the scenario");
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    let content = format!("hash: {hash:?}");
    let place = format!("at {owed:?}");
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8
                && v.path.as_deref() == Some(kept)
                && v.expected.starts_with("Hearth to hold this File")
                && v.expected.contains(&content)
                && v.expected.contains(&place)),
        "{}",
        all_found(&wrong)
    );
    // (And not as an edit behind a hold: in a synced mount's own folder
    // nothing is held, so the hold rulings' rule has nothing to say.)
    assert!(
        !reported(
            &wrong,
            Guarantee::I10,
            "an unsent edit behind a hold of a mount"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The unbroken run of `text` with the content `h` taken off Hearth and
/// every disk at the last settled point is reported as I1.
fn lost_edit_reported(text: &str, h: &str) {
    let sc = Scenario::parse(text).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| without_content(s, h));
    assert!(reported(&wrong, Guarantee::I1, h), "{}", all_found(&wrong));
}

/// Hearth's tree at the end of the unbroken run of `text`.
fn hearth_at_the_end(text: &str) -> Shared {
    let sc = Scenario::parse(text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    t.steps.last().expect("a step").after.server.tree.clone()
}

/// Seed 28211, by the ruling's point 1 (the scenario is `SEED_28211`
/// above, as the proof on 5cfde52 shrank it): the web moved `n2` into
/// `Club`, which waits for Desk's folder at its place, and Desk edited
/// `n2/n3`. The edit goes up as new in home at the file's last synced
/// path; `n2`, which home no longer has, is made new for it under the
/// same name; nothing is written into the mount, which keeps the old
/// content. Before the ruling the edit waited on Desk, pointing into the
/// mount (the stand-in's `send_held_edits`, no longer for files inside
/// the held folder only, and the checker's `check_held_edits` are the
/// change).
#[test]
fn seed_28211_an_edit_below_a_folder_moved_into_a_waiting_mount_goes_up_as_new() {
    let hearth = hearth_at_the_end(SEED_28211);
    assert_eq!(hearth.hash_at("n2/n3").map(String::as_str), Some("c14"));
    assert_eq!(hearth.hash_at("Club/n2/n3").map(String::as_str), Some("c7"));
    passes_text(SEED_28211);
}

/// Its companion: the edit kept on the device only is reported, and so
/// is the edit lost.
#[test]
fn seed_28211_companion_the_edit_kept_on_the_device_or_lost_is_reported() {
    held_edit_reported(SEED_28211);
    lost_edit_reported(SEED_28211, "c14");
}

/// Point 1 again, with what is unchanged below the moved folder, and
/// then the place freed: `n2/n4` keeps its entry and points into the
/// mount while it waits ("Unchanged items below a moved folder follow the
/// rows they followed before"); once Desk moves its folder away the mount
/// comes down with both old files, and the edit stays one file in home.
const RULING_HOLDS_UNCHANGED_BELOW: &str = r#"hearth-sync-scenario 2
seed 1
device "Desk" apfs +3600
mount "Club" trash=yes versions=no perms=5 at-start=no kind=share
---
web mkdir "n2"
web create "n2/n3" c7
web create "n2/n4" c8
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
web rename "n2" "Club/n2"
"Desk" edit "n2/n3" c14
fault "Desk" online
settle
"Desk" rename "Club" "mine"
settle
"#;

#[test]
fn ruling_holds_point_1_what_is_unchanged_below_the_moved_folder_waits_as_before() {
    let sc = Scenario::parse(RULING_HOLDS_UNCHANGED_BELOW).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let settled: Vec<&Snapshot> = t
        .steps
        .iter()
        .filter(|s| matches!(s.event, Event::Settled))
        .map(|s| &s.after)
        .collect();
    let waiting = settled[1];
    let desk = waiting.devices.get("Desk").expect("the device");
    assert_eq!(
        desk.listed
            .get(&ListedAt::Device("n2/n4".to_string()))
            .map(String::as_str),
        Some("other_name:Club/n2/n4")
    );
    assert_eq!(
        waiting.server.tree.hash_at("n2/n3").map(String::as_str),
        Some("c14")
    );
    let end = &settled[2].server.tree;
    assert_eq!(end.hash_at("n2/n3").map(String::as_str), Some("c14"));
    assert_eq!(end.hash_at("Club/n2/n3").map(String::as_str), Some("c7"));
    assert_eq!(end.hash_at("Club/n2/n4").map(String::as_str), Some("c8"));
    assert_eq!(end.hash_counts().get("c14"), Some(&1));
    passes_text(RULING_HOLDS_UNCHANGED_BELOW);
}

/// Point 1 where Hearth moved the mount itself (probe B): Desk edited
/// `Team/x`, and an admin moved `Team` onto Desk's own `n5`. The entry is
/// inside a mount that waits, so the edit goes up as new in home at its
/// last synced path, `Team/x`, in a folder `Team` made new in home.
/// Before, `send_held_edits` sent it as an edit of the entry inside the
/// waiting mount, which `check_mount_place_taken` reports (I3): the
/// earlier fix of seed 14152 had no test of this path.
const RULING_HOLDS_MOVED_MOUNT: &str = r#"hearth-sync-scenario 2
seed 2
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/x" c1
web create "Team/y" c2
settle
fault "Desk" offline
"Desk" edit "Team/x" c9
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
fault "Desk" online
settle
"Desk" rename "n5" "mine"
settle
"#;

#[test]
fn ruling_holds_point_1_an_edit_in_a_moved_mounts_own_folder_goes_up_as_new_in_home() {
    let sc = Scenario::parse(RULING_HOLDS_MOVED_MOUNT).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let waiting = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled) && s.after.server.tree.holds("c9"))
        .map(|s| &s.after.server.tree)
        .expect("the edit on Hearth at a settled point");
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces the hold rulings' application to this scene,
    // whose scenario is unchanged: `Team` is a mount Desk syncs, kept at
    // its old place while the person's `n5` holds its new one, and in a
    // synced mount's own folder nothing is held.
    // The edit goes to its entry in the share and nothing is made new in
    // home (before, by point 1: new at `Team/x` in home, `n5/x` left).
    assert_eq!(waiting.hash_at("n5/x").map(String::as_str), Some("c9"));
    assert_eq!(waiting.get("Team"), None);
    let end = hearth_at_the_end(RULING_HOLDS_MOVED_MOUNT);
    assert_eq!(end.hash_counts().get("c9"), Some(&1));
    passes_text(RULING_HOLDS_MOVED_MOUNT);
}

#[test]
fn ruling_holds_point_1_companion_the_edit_in_a_moved_mounts_folder_kept_or_lost_is_reported() {
    // (Case (b), the decision of 2026-12-04: the kept edit is content
    // the frozen share owes, no longer an edit behind a hold.)
    frozen_share_reported(RULING_HOLDS_MOVED_MOUNT, "Team/x", "n5/x", "c9");
    lost_edit_reported(RULING_HOLDS_MOVED_MOUNT, "c9");
}

/// Point 1 for a file the person moved into their own folder at the
/// mount's place: Desk edited `d2/n2` and moved it into its `Club`, and
/// the web moved `d2` into the mount `Club`. The edit goes up as new in
/// home at `d2/n2`, in a `d2` made new; Desk's own `d2` is that folder
/// from then on; the move waits, and goes as one move once the place is
/// free (no second copy of the edit).
const RULING_HOLDS_OWN_FOLDER: &str = r#"hearth-sync-scenario 2
seed 3
device "Desk" ext4 +0
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
fault "Desk" online
settle
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2/n2" "Club/n2"
web rename "d2" "Club/d2"
fault "Desk" online
settle
"Desk" rename "Club" "mine"
settle
"#;

#[test]
fn ruling_holds_point_1_an_edit_moved_into_the_persons_folder_goes_up_as_new_in_home() {
    let sc = Scenario::parse(RULING_HOLDS_OWN_FOLDER).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let waiting = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled) && s.after.server.tree.holds("c8"))
        .map(|s| &s.after.server.tree)
        .expect("the edit on Hearth at a settled point");
    assert_eq!(waiting.hash_at("d2/n2").map(String::as_str), Some("c8"));
    assert_eq!(
        waiting.hash_at("Club/d2/n2").map(String::as_str),
        Some("c4")
    );
    let end = hearth_at_the_end(RULING_HOLDS_OWN_FOLDER);
    assert_eq!(end.hash_at("mine/n2").map(String::as_str), Some("c8"));
    assert_eq!(end.hash_counts().get("c8"), Some(&1));
    passes_text(RULING_HOLDS_OWN_FOLDER);
}

#[test]
fn ruling_holds_point_1_companion_the_edit_in_the_persons_folder_kept_or_lost_is_reported() {
    held_edit_reported(RULING_HOLDS_OWN_FOLDER);
    lost_edit_reported(RULING_HOLDS_OWN_FOLDER, "c8");
}

/// Point 2: "The same where the entry's last synced folder is gone from
/// Hearth altogether: the folders are made new in home and the edit goes
/// up there." Seed 14152's shape with the web deleting `d2`: Desk edited
/// `d2/n2` and moved `d2` into `Team`, whose mount an admin moved onto
/// Desk's `n5`. `d2` and `d2/n2` are made new in home with the edit; the
/// move of `d2` into `Team` waits, and goes once the place is free.
/// Before, the stand-in kept the edit waiting with the hold, and no
/// checker reported it.
const RULING_HOLDS_FOLDER_GONE: &str = r#"hearth-sync-scenario 2
seed 4
device "Desk" ext4 -18000
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2" "Team/d11"
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
web delete "d2"
fault "Desk" online
settle
"Desk" rename "n5" "mine"
settle
"#;

#[test]
fn ruling_holds_point_2_an_edit_whose_folder_is_gone_from_hearth_goes_up_in_folders_made_new() {
    let sc = Scenario::parse(RULING_HOLDS_FOLDER_GONE).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let waiting = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled) && s.after.server.tree.holds("c8"))
        .map(|s| &s.after.server.tree)
        .expect("the edit on Hearth at a settled point");
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces the hold rulings' application to this scene,
    // whose scenario is unchanged: `Team` is a mount Desk syncs, kept at
    // its old place while the person's `n5` holds its new one, and in a
    // synced mount's own folder nothing is held.
    // The folder the person moved into the share goes up there with the
    // edited file, Hearth's delete of it losing to the edit (before, by
    // point 2: folders made new in home for it).
    assert_eq!(waiting.hash_at("n5/d11/n2").map(String::as_str), Some("c8"));
    assert_eq!(waiting.get("d2"), None);
    let end = hearth_at_the_end(RULING_HOLDS_FOLDER_GONE);
    assert_eq!(end.hash_counts().get("c8"), Some(&1));
    passes_text(RULING_HOLDS_FOLDER_GONE);
}

#[test]
fn ruling_holds_point_2_companion_the_edit_kept_on_the_device_or_lost_is_reported() {
    // (Case (b), the decision of 2026-12-04: content the frozen share
    // owes.)
    frozen_share_reported(RULING_HOLDS_FOLDER_GONE, "Team/d11/n2", "n5/d11/n2", "c8");
    lost_edit_reported(RULING_HOLDS_FOLDER_GONE, "c8");
}

/// Point 3: "Where the row that would carry the edit needs a right its
/// mount does not give (UPDATE or CREATE), that is the ordinary refused
/// write: the file stays untouched where it is and is listed itself with
/// that row's ordinary reason (I10). It is never an unlisted wait behind
/// a hold's listing." Desk edited `RO/f`, a file of a read-only share,
/// and moved it into `Team`, whose mount an admin moved onto Desk's
/// `n5`. The entry is unchanged, the row is its edit, and `RO` gives no
/// UPDATE: nothing is sent, and `Team/f` is listed `read_only_edit`.
/// Before, the stand-in read the rights from a context without mounts
/// and wrote the edit into the read-only share.
const RULING_HOLDS_RIGHTS: &str = r#"hearth-sync-scenario 2
seed 5
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "RO" trash=yes versions=yes perms=1 at-start=yes kind=share
---
web create "RO/f" c1
settle
fault "Desk" offline
"Desk" edit "RO/f" c9
"Desk" rename "RO/f" "Team/f"
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
fault "Desk" online
settle
"#;

#[test]
fn ruling_holds_point_3_an_edit_the_rights_refuse_is_listed_on_the_file() {
    let sc = Scenario::parse(RULING_HOLDS_RIGHTS).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("RO/f").map(String::as_str),
        Some("c1")
    );
    assert!(!end.server.tree.holds("c9"));
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces point 3's application to this scene, whose
    // scenario is unchanged: `Team` is a mount Desk syncs, kept at its
    // old place, so the person's move into it is a move into the share
    // and the ordinary permission rows decide, as without the hold.
    // The share the file came from gives neither update nor create:
    // Hearth's version is back at the name and the edit is the conflict
    // copy beside it, listed `read_only_create` (before: the held file at
    // `Team/f` listed `read_only_edit`).
    assert!(copy_listed_read_only_create(
        &t, "Desk", "RO/f", "c9", "Team/f"
    ));
    passes_text(RULING_HOLDS_RIGHTS);
}

/// Its companions: the same file waiting unlisted behind the hold is
/// reported; so is the edit lost; and `read_only_edit` on a held file
/// whose row the rights do give is untrue (the share with every right).
#[test]
fn ruling_holds_point_3_companion_an_unlisted_wait_or_an_untrue_listing_is_reported() {
    // (Case (b), the decision of 2026-12-04: the file kept in the frozen
    // share's folder is content it owes.)
    frozen_share_reported(RULING_HOLDS_RIGHTS, "Team/f", "n5/f", "c9");
    lost_edit_reported(RULING_HOLDS_RIGHTS, "c9");
    let with_rights = RULING_HOLDS_RIGHTS.replace(
        "perms=1 at-start=yes kind=share",
        "perms=31 at-start=yes kind=share",
    );
    passes_text(&with_rights);
    let sc = Scenario::parse(&with_rights).expect("the scenario");
    let mut wrong = run(&sc, Mutant::HoldsUnsentEdits);
    let at = wrong
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    wrong.steps[at]
        .after
        .devices
        .get_mut("Desk")
        .expect("the device")
        .listed
        .insert(
            ListedAt::Device("Team/f".to_string()),
            "read_only_edit".to_string(),
        );
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give, true of this item"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Point 3 inside the person's own folder at a mount's place, which is
/// otherwise listed once for all it holds: Desk edited `RO/f` and moved it
/// into its `Club`, where the mount `Club` waits. The file is "listed
/// itself", `read_only_edit`, the one listing that is true inside such a
/// folder. Once the place is free the ordinary rows take over (R18: the
/// move out of the read-only share is undone; 3.5: Hearth's version is
/// restored and the edit kept as a copy, listed).
const RULING_HOLDS_RIGHTS_OWN_FOLDER: &str = r#"hearth-sync-scenario 2
seed 8
device "Desk" ext4 +0
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
mount "RO" trash=yes versions=yes perms=1 at-start=yes kind=share
---
web create "RO/f" c1
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
fault "Desk" online
settle
fault "Desk" offline
"Desk" edit "RO/f" c9
"Desk" rename "RO/f" "Club/f"
fault "Desk" online
settle
"Desk" rename "Club" "mine"
settle
"#;

/// The device `name` holds, at the last settled point of `t`, a conflict
/// copy beside `path` with the content `h`, listed `read_only_create`,
/// and nothing at `gone`; Hearth holds `h` nowhere.
fn copy_listed_read_only_create(t: &Trace, name: &str, path: &str, h: &str, gone: &str) -> bool {
    let Some(s) = t
        .steps
        .iter()
        .rev()
        .find(|s| matches!(s.event, Event::Settled))
    else {
        return false;
    };
    let Some(d) = s.after.devices.get(name) else {
        return false;
    };
    let copy = d.tree.entries.iter().find(|(p, k)| {
        p.starts_with(&format!("{path} (conflict {name}")) && k.hash().is_some_and(|x| x == h)
    });
    !s.after.server.tree.holds(h)
        && d.tree.get(gone).is_none()
        && copy.is_some_and(|(p, _)| {
            d.listed
                .get(&ListedAt::Device(p.clone()))
                .is_some_and(|why| why == "read_only_create")
        })
}

/// The device `name` holds, at the first settled point of `t` at which
/// its folder `folder` holds Hearth's `hearths` at `path`, beside it the
/// conflict copy of `path` with `h`; with `listed`, that copy listed
/// `read_only_edit`; and Hearth holds `h` (`on_hearth`) or not.
fn held_beside_its_copy(
    t: &Trace,
    name: &str,
    path: &str,
    hearths: &str,
    h: &str,
    listed: bool,
    on_hearth: bool,
) -> bool {
    t.steps
        .iter()
        .filter(|s| matches!(s.event, Event::Settled))
        .find(|s| {
            s.after
                .devices
                .get(name)
                .is_some_and(|d| d.tree.hash_at(path).is_some_and(|x| x == hearths))
        })
        .is_some_and(|s| {
            let d = &s.after.devices[name];
            let copy = d.tree.entries.iter().find(|(p, k)| {
                p.starts_with(&format!("{path} (conflict {name}, "))
                    && k.hash().is_some_and(|x| x == h)
            });
            s.after.server.tree.holds(h) == on_hearth
                && copy.is_some_and(|(p, _)| {
                    d.listed
                        .get(&ListedAt::Device(p.clone()))
                        .is_some_and(|why| why == "read_only_edit")
                        == listed
                })
        })
}

/// Point 3 in the person's folder at a mount's place, by the lead's
/// ruling on the conflict copy (2026-12-04): "Hearth's version is
/// restored at the file's device place. On the device both files stay
/// where the hold has them (inside the held folder) ... Where CREATE is
/// refused too, the copy stays on the device, listed." (Before, the
/// edited file stayed at `Club/f`, listed itself, and Hearth's version
/// never came back.)
#[test]
fn ruling_holds_point_3_the_file_is_listed_itself_inside_the_persons_folder() {
    let sc = Scenario::parse(RULING_HOLDS_RIGHTS_OWN_FOLDER).expect("the scenario");
    let t = run(&sc, Mutant::None);
    assert!(held_beside_its_copy(
        &t, "Desk", "Club/f", "c1", "c9", true, false
    ));
    passes_text(RULING_HOLDS_RIGHTS_OWN_FOLDER);
    held_edit_reported(RULING_HOLDS_RIGHTS_OWN_FOLDER);
    // Where the share gives CREATE: the copy goes up beside the entry,
    // and on the device both stay in the held folder, nothing listed.
    let may_create = RULING_HOLDS_RIGHTS_OWN_FOLDER.replace(
        "perms=1 at-start=yes kind=share",
        "perms=5 at-start=yes kind=share",
    );
    let t = run(
        &Scenario::parse(&may_create).expect("the scenario"),
        Mutant::None,
    );
    assert!(held_beside_its_copy(
        &t, "Desk", "Club/f", "c1", "c9", false, true
    ));
    passes_text(&may_create);
}

/// Point 3 for the two rows that need CREATE, in a share that gives READ
/// and UPDATE only: the conflict copy beside an entry Hearth changed, and
/// the new file at the last synced path of an entry Hearth deleted (R9).
/// Neither is sent; the held file is listed `read_only_edit`.
const RULING_HOLDS_NO_CREATE: &str = r#"hearth-sync-scenario 2
seed 9
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "RW" trash=yes versions=yes perms=3 at-start=yes kind=share
---
web create "RW/f" c1
settle
fault "Desk" offline
"Desk" edit "RW/f" c9
"Desk" rename "RW/f" "Team/f"
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
web edit "RW/f" c5
fault "Desk" online
settle
"Desk" rename "n5" "mine"
settle
"#;

#[test]
fn ruling_holds_point_3_a_copy_or_a_new_file_without_the_right_to_create_is_listed() {
    let deleted = RULING_HOLDS_NO_CREATE.replace("web edit \"RW/f\" c5", "web delete \"RW/f\"");
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces point 3's application to this scene, whose
    // scenario is unchanged: `Team` is a mount Desk syncs, kept at its
    // old place, so the person's move into it is a move into the share
    // and the ordinary permission rows decide, as without the hold.
    // Against Hearth's edit the move is not made: Hearth's version stays
    // at the name and the person's is the conflict copy beside it, which
    // the share lets no one create, listed `read_only_create`. With the
    // entry deleted the file is new in the share it was moved into, sent.
    // (Before, in both rows: the held file listed `read_only_edit`.)
    let t = run(
        &Scenario::parse(RULING_HOLDS_NO_CREATE).expect("the scenario"),
        Mutant::None,
    );
    assert!(copy_listed_read_only_create(
        &t, "Desk", "RW/f", "c9", "Team/f"
    ));
    let end = hearth_at_the_end(&deleted);
    assert_eq!(end.hash_at("n5/f").map(String::as_str), Some("c9"));
    for text in [RULING_HOLDS_NO_CREATE, deleted.as_str()] {
        passes_text(text);
        frozen_share_reported(text, "Team/f", "n5/f", "c9");
    }
}

/// The conflict-copy path of `send_held_edits` (the ruling on seed 14152:
/// "If that entry changed or went away on Hearth meanwhile, the edit
/// takes the ordinary row instead. A change gives a conflict copy beside
/// the entry"). Seed 14152's shape with the web editing `d2/n2`: the
/// edit `c8` goes up as a conflict copy beside it, Hearth's `c5` stays,
/// and Desk's file is that copy from then on. Before, the synced row took
/// Hearth's content while the file kept the edit, and the next round sent
/// the edit over Hearth's change (I1: `c5` lost; I3, R27; I9: `c8`
/// twice): the path had no test.
const RULING_HOLDS_CONFLICT: &str = r#"hearth-sync-scenario 2
seed 6
device "Desk" ext4 -18000
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2" "Team/d11"
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
web edit "d2/n2" c5
fault "Desk" online
settle
"Desk" rename "n5" "mine"
settle
"#;

#[test]
fn ruling_holds_an_edit_against_a_changed_entry_goes_up_as_a_conflict_copy() {
    let sc = Scenario::parse(RULING_HOLDS_CONFLICT).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let waiting = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled) && s.after.server.tree.holds("c8"))
        .map(|s| &s.after.server.tree)
        .expect("the edit on Hearth at a settled point");
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces the hold rulings' application to this scene,
    // whose scenario is unchanged: `Team` is a mount Desk syncs, kept at
    // its old place while the person's `n5` holds its new one, and in a
    // synced mount's own folder nothing is held.
    // The move into the share is sent, and there the edit meets Hearth's
    // (3.5: Hearth's content at the name, the device's a conflict copy
    // beside it), both in the share (before: both at `d2` in home).
    assert_eq!(waiting.hash_at("n5/d11/n2").map(String::as_str), Some("c5"));
    assert!(
        waiting
            .entries
            .iter()
            .any(|(p, k)| p.starts_with("n5/d11/n2 (conflict Desk")
                && k.hash().is_some_and(|h| h == "c8")),
        "{:?}",
        waiting.entries
    );
    // (The device has both through the pair, in the mount's folder at its
    // old place.)
    let desk = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled) && s.after.server.tree.holds("c8"))
        .and_then(|s| s.after.devices.get("Desk"))
        .expect("the device");
    assert_eq!(
        desk.tree.hash_at("Team/d11/n2").map(String::as_str),
        Some("c5")
    );
    assert!(
        desk.tree
            .entries
            .iter()
            .any(|(p, k)| p.starts_with("Team/d11/n2 (conflict Desk")
                && k.hash().is_some_and(|h| h == "c8")),
        "{:?}",
        desk.tree.entries
    );
    let end = hearth_at_the_end(RULING_HOLDS_CONFLICT);
    assert_eq!(end.hash_counts().get("c8"), Some(&1));
    assert_eq!(end.hash_counts().get("c5"), Some(&1));
    passes_text(RULING_HOLDS_CONFLICT);
}

/// Its companions: the edit kept on the device only, and the edit lost,
/// are reported. And the row of the copy is accepted without a file at
/// its path only while the held file holds its content (I8's reading in
/// `check::moved_into_held_folder` widened for it): with that file gone
/// from the disk the row is reported.
#[test]
fn ruling_holds_companion_a_conflict_copy_not_made_or_its_file_gone_is_reported() {
    let waiting_only: String = RULING_HOLDS_CONFLICT
        .lines()
        .take_while(|l| !l.starts_with("\"Desk\" rename \"n5\""))
        .fold(String::new(), |mut text, l| {
            let _ = writeln!(text, "{l}");
            text
        });
    passes_text(&waiting_only);
    // (Case (b), the decision of 2026-12-04: the copy is made in the
    // share; the engine that freezes the share owes it, and the copy's
    // file gone from the disk leaves its row without its content.)
    frozen_share_reported(&waiting_only, "Team/d11/n2", "n5/d11/n2", "c8");
    lost_edit_reported(&waiting_only, "c8");
    let sc = Scenario::parse(&waiting_only).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        let desk = s.devices.get_mut("Desk").expect("the device");
        desk.tree = edited(&desk.tree, |t| {
            let copy = t
                .entries
                .keys()
                .find(|p| p.starts_with("Team/d11/n2 (conflict Desk"))
                .cloned()
                .expect("the copy on the disk");
            t.entries.remove(&copy);
            t.ids.remove(&copy);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I8, "every row of the synced tree"),
        "{}",
        all_found(&wrong)
    );
}

/// The new-upload path of `send_held_edits` ("A delete or move gives an
/// upload as new in home at the entry's last synced place"). Seed 14152's
/// shape with the web deleting `d2/n2`: the edit goes up as a new file at
/// `d2/n2`, and Desk's file stands for it, so that the move of `d2` goes
/// as one move once the place is free. The path had no test.
const RULING_HOLDS_NEW_UPLOAD: &str = r#"hearth-sync-scenario 2
seed 7
device "Desk" ext4 -18000
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2" "Team/d11"
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
web delete "d2/n2"
fault "Desk" online
settle
"Desk" rename "n5" "mine"
settle
"#;

#[test]
fn ruling_holds_an_edit_of_a_deleted_entry_goes_up_as_new_at_its_last_synced_path() {
    let sc = Scenario::parse(RULING_HOLDS_NEW_UPLOAD).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let waiting = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled) && s.after.server.tree.holds("c8"))
        .map(|s| &s.after.server.tree)
        .expect("the edit on Hearth at a settled point");
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces the hold rulings' application to this scene,
    // whose scenario is unchanged: `Team` is a mount Desk syncs, kept at
    // its old place while the person's `n5` holds its new one, and in a
    // synced mount's own folder nothing is held.
    // The edited file, whose entry Hearth deleted, goes up new where the
    // person moved it, in the share (before: at its last synced path in
    // home).
    assert_eq!(waiting.hash_at("n5/d11/n2").map(String::as_str), Some("c8"));
    assert_eq!(waiting.get("d2"), None);
    let end = hearth_at_the_end(RULING_HOLDS_NEW_UPLOAD);
    assert_eq!(end.hash_counts().get("c8"), Some(&1));
    passes_text(RULING_HOLDS_NEW_UPLOAD);
}

#[test]
fn ruling_holds_companion_a_new_upload_not_made_or_lost_is_reported() {
    // (Case (b), the decision of 2026-12-04: content the frozen share
    // owes.)
    frozen_share_reported(RULING_HOLDS_NEW_UPLOAD, "Team/d11/n2", "n5/d11/n2", "c8");
    lost_edit_reported(RULING_HOLDS_NEW_UPLOAD, "c8");
}

// The lead's second round on the ruling of 2026-12-04 (docs/model.md,
// "The ruling's second round"): point 3 corrected to the plan's
// permission rows; points 4, 5 and 6; held edits followed by entry; and
// the sixth review's findings (docs/reviews/2026-12-04-model-fixes.md on
// review-model6), whose probes these scenarios are taken from.

/// The run of `text` by the sync that keeps unsent edits waiting behind a
/// hold of a mount, with `path` of device `name` listed `code` at the
/// last settled point.
fn held_and_listed(text: &str, name: &str, path: &str, code: &str) -> Trace {
    let sc = Scenario::parse(text).expect("the scenario");
    let mut wrong = run(&sc, Mutant::HoldsUnsentEdits);
    let at = wrong
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    wrong.steps[at]
        .after
        .devices
        .get_mut(name)
        .expect("the device")
        .listed
        .insert(ListedAt::Device(path.to_string()), code.to_string());
    wrong
}

/// The first settled snapshot of `t` at which `holds` is true.
fn settled_where(t: &Trace, holds: impl Fn(&Snapshot) -> bool) -> &Snapshot {
    t.steps
        .iter()
        .filter(|s| matches!(s.event, Event::Settled))
        .map(|s| &s.after)
        .find(|s| holds(s))
        .expect("such a settled point")
}

/// Point 3, corrected by the lead: "the plan's permission rows of 3.5
/// apply exactly as written: an edit of a read-only file has Hearth's
/// version restored at the name and the edit kept as a conflict copy
/// beside it, listed ... The file or its copy is listed itself". In
/// `RULING_HOLDS_RIGHTS` the share gives neither update nor create: Desk
/// gets `RO/f` back with Hearth's `c1`, and its edited file, kept where
/// the hold has it, is the copy, listed `read_only_edit`. (The first
/// reading left the file standing for the entry, so that the device never
/// held Hearth's version again.)
#[test]
fn ruling_holds_point_3_corrected_hearths_version_is_restored_at_the_name() {
    let sc = Scenario::parse(RULING_HOLDS_RIGHTS).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    let desk = end.devices.get("Desk").expect("the device");
    assert_eq!(desk.tree.hash_at("RO/f").map(String::as_str), Some("c1"));
    // The lead's decision of 2026-12-04 (R42/R10, case (b) of the ruling on
    // seed 21045) replaces point 3's application to this scene, whose
    // scenario is unchanged: `Team` is a mount Desk syncs, kept at its
    // old place, so the person's move into it is a move into the share
    // and the ordinary permission rows decide, as without the hold.
    // The copy is beside Hearth's version, where the plan's row puts
    // it, listed `read_only_create` (before: the held file at `Team/f`
    // was the copy, listed `read_only_edit`).
    assert!(copy_listed_read_only_create(
        &t, "Desk", "RO/f", "c9", "Team/f"
    ));
    assert!(!end.server.tree.holds("c9"));
    passes_text(RULING_HOLDS_RIGHTS);
}

/// The same row where the share gives the right to create and not to
/// update: the conflict copy goes up beside the entry, Hearth's version
/// comes back to the device at its name, and nothing is listed.
#[test]
fn ruling_holds_point_3_corrected_the_copy_goes_up_where_the_person_may_create() {
    let may_create = RULING_HOLDS_RIGHTS.replace(
        "perms=1 at-start=yes kind=share",
        "perms=5 at-start=yes kind=share",
    );
    let sc = Scenario::parse(&may_create).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("RO/f").map(String::as_str),
        Some("c1")
    );
    assert!(
        end.server
            .tree
            .entries
            .iter()
            .any(|(p, k)| p.starts_with("RO/f (conflict Desk")
                && k.hash().is_some_and(|h| h == "c9")),
        "{:?}",
        end.server.tree.entries
    );
    let desk = end.devices.get("Desk").expect("the device");
    assert_eq!(desk.tree.hash_at("RO/f").map(String::as_str), Some("c1"));
    assert!(!desk.listed.values().any(|why| why == "read_only_edit"));
    passes_text(&may_create);
    // Its companions: the copy not made is reported (case (b), the
    // decision of 2026-12-04: by the frozen share, content owed), and
    // listing the file instead is untrue where the person may create the
    // copy.
    frozen_share_reported(&may_create, "Team/f", "n5/f", "c9");
    let wrong = held_and_listed(&may_create, "Desk", "Team/f", "read_only_edit");
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give, true of this item"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The plan's row A where a share gives the right to update and none to
/// create (found by the stand-in's Hearth refusing what its rights deny):
/// both sides edited `RW/f`, and the conflict copy cannot be created on
/// Hearth. It "stays local, listed" (3.5 Permissions, "local create in a
/// read-only folder"). Before, the model had the copy uploaded there, a
/// write Hearth answers 403 `no_permission` (sync-api 5.2).
const ROW_A_NO_CREATE: &str = r#"hearth-sync-scenario 2
seed 41
device "Desk" ext4 +0
mount "RW" trash=yes versions=yes perms=3 at-start=yes kind=share
---
web create "RW/f" c1
settle
fault "Desk" offline
"Desk" edit "RW/f" c9
web edit "RW/f" c5
fault "Desk" online
settle
"#;

#[test]
fn row_a_conflict_copy_stays_local_where_the_person_may_not_create() {
    let sc = Scenario::parse(ROW_A_NO_CREATE).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert!(!end.server.tree.holds("c9"));
    assert_eq!(
        end.server.tree.hash_at("RW/f").map(String::as_str),
        Some("c5")
    );
    let desk = end.devices.get("Desk").expect("the device");
    assert_eq!(desk.tree.hash_at("RW/f").map(String::as_str), Some("c5"));
    let (copy, why) = desk
        .listed
        .iter()
        .find_map(|(at, why)| match at {
            ListedAt::Device(p) if p.starts_with("RW/f (conflict Desk") => Some((p, why)),
            _ => None,
        })
        .expect("the copy listed");
    assert_eq!(why, "read_only_create");
    assert_eq!(desk.tree.hash_at(copy).map(String::as_str), Some("c9"));
    passes_text(ROW_A_NO_CREATE);
}

/// Its companion, and the rule of sync-api 5.2 the stand-in's Hearth
/// keeps: a write the trace records as carried out without its mount's
/// right is reported. The unbroken run of a create in a share with every
/// right, read against the same share without the right to create.
#[test]
fn rights_companion_a_write_carried_out_without_the_right_is_reported() {
    let text = r#"hearth-sync-scenario 2
seed 42
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
"Desk" create "Team/x" c1
settle
"#;
    passes_text(text);
    let sc = Scenario::parse(text).expect("the scenario");
    let mut wrong = run(&sc, Mutant::None);
    wrong
        .start
        .server
        .mounts
        .get_mut("Team")
        .expect("the mount")
        .perms = 1;
    for step in &mut wrong.steps {
        step.after
            .server
            .mounts
            .get_mut("Team")
            .expect("the mount")
            .perms = 1;
    }
    assert!(
        reported(
            &wrong,
            Guarantee::Runner,
            "a write its mount's rights do not allow"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// Point 4: "a file the person made, with no Hearth entry yet, inside a
/// folder Hearth moved into a mount this device does not sync goes up as
/// new in home at its path, the folder made new as in point 1. It does
/// not wait." The web moved `n2` into `Club`, which waits for Desk's
/// folder at its place; Desk made `n2/new` and `n2/sub/deep`. Both go up
/// in a `n2` made new in home; the unchanged `n2/n3` keeps its entry and
/// points into the mount, and follows it there once the place is free.
/// Before, the new files waited and went into the mount afterwards.
const RULING_HOLDS_NEW_FILE: &str = r#"hearth-sync-scenario 2
seed 34
device "Desk" apfs +3600
mount "Club" trash=yes versions=no perms=5 at-start=no kind=share
---
web mkdir "n2"
web create "n2/n3" c7
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
web rename "n2" "Club/n2"
"Desk" create "n2/new" c20
"Desk" mkdir "n2/sub"
"Desk" create "n2/sub/deep" c21
fault "Desk" online
settle
"Desk" rename "Club" "mine"
settle
"#;

#[test]
fn ruling_holds_point_4_a_new_file_in_a_folder_moved_into_a_waiting_mount_goes_up() {
    let sc = Scenario::parse(RULING_HOLDS_NEW_FILE).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let waiting = settled_where(&t, |s| s.server.tree.holds("c20"));
    assert_eq!(
        waiting.server.tree.hash_at("n2/new").map(String::as_str),
        Some("c20")
    );
    assert_eq!(
        waiting
            .server
            .tree
            .hash_at("n2/sub/deep")
            .map(String::as_str),
        Some("c21")
    );
    assert_eq!(
        waiting
            .server
            .tree
            .hash_at("Club/n2/n3")
            .map(String::as_str),
        Some("c7")
    );
    assert_eq!(
        waiting.devices["Desk"]
            .listed
            .get(&ListedAt::Device("n2/n3".to_string()))
            .map(String::as_str),
        Some("other_name:Club/n2/n3")
    );
    let end = hearth_at_the_end(RULING_HOLDS_NEW_FILE);
    assert_eq!(end.hash_counts().get("c20"), Some(&1));
    assert_eq!(end.hash_at("n2/new").map(String::as_str), Some("c20"));
    passes_text(RULING_HOLDS_NEW_FILE);
}

/// Its companion: the new file left waiting in the moved folder is
/// reported. And the lead's line between the two cases holds: a file the
/// person made in their own folder at the mount's place (`Club/n5`
/// here) "stays on the device with the folder", unreported, in the same
/// run.
#[test]
fn ruling_holds_point_4_companion_a_new_file_left_waiting_is_reported() {
    let waiting_only: String = RULING_HOLDS_NEW_FILE
        .lines()
        .take_while(|l| !l.starts_with("\"Desk\" rename \"Club\""))
        .fold(String::new(), |mut text, l| {
            let _ = writeln!(text, "{l}");
            text
        });
    let sc = Scenario::parse(&waiting_only).expect("the scenario");
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    let found = check_trace(&wrong, &CheckConfig::plan_defaults());
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I10
            && v.expected
                .contains("a file the person made in a folder Hearth moved")
            && v.path.as_deref() == Some("n2/new")),
        "{}",
        all_found(&wrong)
    );
    assert!(
        found.iter().all(|v| v.path.as_deref() != Some("Club/n5")),
        "{}",
        all_found(&wrong)
    );
}

/// Point 5, as the lead corrected it: "the plan's ordinary row for a new
/// local folder against a Hearth file of that name applies, whatever it
/// gives; no special rule." The row (3.5, Creations): "file and folder ->
/// the folder keeps the name; the file becomes a conflict copy on its own
/// side and is then synced under that name". Seed 28211's shape with the
/// web making a file `n2` after moving the folder `n2` into the waiting
/// mount: Hearth's file steps aside under a conflict copy's name, `n2` is
/// made new in home, and the edit goes up in it. Before, the edit stayed
/// on Desk, and the checker reported the stand-in's own run.
const RULING_HOLDS_NAME_HELD: &str = r#"hearth-sync-scenario 2
seed 32
device "Desk" apfs +3600
mount "Club" trash=yes versions=no perms=5 at-start=no kind=share
---
web mkdir "n2"
web create "n2/n3" c7
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
web rename "n2" "Club/n2"
web create "n2" c30
"Desk" edit "n2/n3" c14
fault "Desk" online
settle
"#;

/// The same for a file held in the person's own folder at the place,
/// whose last synced folder Hearth deleted and replaced by a file.
const RULING_HOLDS_NAME_HELD_OWN_FOLDER: &str = r#"hearth-sync-scenario 2
seed 33
device "Desk" ext4 +0
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
fault "Desk" online
settle
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2/n2" "Club/n2"
web delete "d2"
web create "d2" c30
fault "Desk" online
settle
"#;

#[test]
fn ruling_holds_point_5_a_file_holding_the_folders_name_steps_aside() {
    for (text, folder, file, edit) in [
        (RULING_HOLDS_NAME_HELD, "n2", "n2/n3", "c14"),
        (RULING_HOLDS_NAME_HELD_OWN_FOLDER, "d2", "d2/n2", "c8"),
    ] {
        let end = hearth_at_the_end(text);
        assert_eq!(end.hash_at(file).map(String::as_str), Some(edit), "{text}");
        let aside = format!("{folder} (conflict Desk");
        assert!(
            end.entries
                .iter()
                .any(|(p, k)| p.starts_with(&aside) && k.hash().is_some_and(|h| h == "c30")),
            "{:?}",
            end.entries
        );
        passes_text(text);
        held_edit_reported(text);
        lost_edit_reported(text, edit);
    }
}

/// Point 6: "a file in use behind a hold is the ordinary in-use row,
/// listed `in_use` itself by the usual rule." Desk edited `d2/n2`, moved
/// it into its folder `Club` at the waiting mount's place, and another
/// program holds it open: nothing is read from it, and it is listed
/// `in_use` itself, inside the folder listed once. When the program lets
/// go the edit goes onto its entry. Before, it waited unlisted, and the
/// checker excused it for being in use.
const RULING_HOLDS_IN_USE: &str = r#"hearth-sync-scenario 2
seed 36
device "Desk" ext4 +0
mount "Club" trash=yes versions=yes perms=31 at-start=no kind=team
---
web mkdir "d2"
web create "d2/n2" c4
settle
fault "Desk" offline
"Desk" mkdir "Club"
"Desk" create "Club/n5" c11
admin share-arrive "Club"
fault "Desk" online
settle
fault "Desk" offline
"Desk" edit "d2/n2" c8
"Desk" rename "d2/n2" "Club/n2"
fault "Desk" in-use "Club/n2"
fault "Desk" online
settle
fault "Desk" in-use-end "Club/n2"
settle
"#;

/// The same in the mount's own folder where the device knew it (the
/// admin moved the mount onto Desk's folder).
const RULING_HOLDS_IN_USE_MOUNTS_FOLDER: &str = r#"hearth-sync-scenario 2
seed 35
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/x" c1
settle
fault "Desk" offline
"Desk" edit "Team/x" c9
"Desk" mkdir "n5"
"Desk" create "n5/n6" c14
admin mount-move "Team" "n5"
fault "Desk" in-use "Team/x"
fault "Desk" online
settle
fault "Desk" in-use-end "Team/x"
settle
"#;

#[test]
fn ruling_holds_point_6_a_file_in_use_behind_a_hold_is_listed_in_use() {
    for (text, path, edit) in [
        (RULING_HOLDS_IN_USE, "Club/n2", "c8"),
        (RULING_HOLDS_IN_USE_MOUNTS_FOLDER, "Team/x", "c9"),
    ] {
        let sc = Scenario::parse(text).expect("the scenario");
        let t = run(&sc, Mutant::None);
        let in_use = settled_where(&t, |s| {
            s.devices["Desk"]
                .tree
                .hash_at(path)
                .is_some_and(|h| h == edit)
        });
        assert!(!in_use.server.tree.holds(edit), "{text}");
        assert_eq!(
            in_use.devices["Desk"]
                .listed
                .get(&ListedAt::Device(path.to_string()))
                .map(String::as_str),
            Some("in_use"),
            "{text}"
        );
        assert!(hearth_at_the_end(text).holds(edit), "{text}");
        passes_text(text);
    }
}

/// Its companions. The file in use left unlisted behind the hold is
/// reported (the checker no longer excuses it for being in use); and
/// `in_use` on a file of the held folder that no program holds is untrue.
#[test]
fn ruling_holds_point_6_companion_an_unlisted_wait_or_an_untrue_in_use_is_reported() {
    let sc = Scenario::parse(RULING_HOLDS_IN_USE).expect("the scenario");
    let mut wrong = run(&sc, Mutant::None);
    let at = wrong
        .steps
        .iter()
        .position(|s| {
            matches!(s.event, Event::Settled)
                && s.after.devices["Desk"]
                    .listed
                    .contains_key(&ListedAt::Device("Club/n2".to_string()))
        })
        .expect("the settled point with the file in use");
    wrong.steps[at]
        .after
        .devices
        .get_mut("Desk")
        .expect("the device")
        .listed
        .remove(&ListedAt::Device("Club/n2".to_string()));
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "an unsent edit behind a hold of a mount"
        ),
        "{}",
        all_found(&wrong)
    );
    let never_in_use = RULING_HOLDS_IN_USE
        .replace("fault \"Desk\" in-use \"Club/n2\"\n", "")
        .replace("fault \"Desk\" in-use-end \"Club/n2\"\nsettle\n", "");
    let wrong = held_and_listed(&never_in_use, "Desk", "Club/n2", "in_use");
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give, true of this item"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The lead: "`check_held_edits` must not test "Hearth holds the content"
/// by content alone: a second file with the same bytes must not hide an
/// unsent edit." Seed 28211 with a second file `zz` of the edit's very
/// bytes, synced on Desk at its own place: the edit kept on the device is
/// still reported, and the unbroken run still passes.
#[test]
fn ruling_holds_companion_a_second_file_with_the_same_bytes_hides_no_unsent_edit() {
    let with_twin = SEED_28211.replace(
        "fault \"Desk\" offline\n",
        "web create \"zz\" c14\nsettle\nfault \"Desk\" offline\n",
    );
    assert_ne!(with_twin, SEED_28211);
    passes_text(&with_twin);
    let sc = Scenario::parse(&with_twin).expect("the scenario");
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.expected
                    .contains("an unsent edit behind a hold of a mount")
                && v.path.as_deref() == Some("n2/n3")),
        "{}",
        all_found(&wrong)
    );
}

/// The sixth review's finding 2, shape A (its probe `A`): offline, the
/// person moved the synced `d2/n2` into their new folder `n5` and edited
/// it; a mount then moved onto `n5`. "By the ruling the edit goes onto
/// its entry; only the move is held." Before, the stand-in gave the file
/// an id of its own with the rest of the folder, read its row as the
/// person's delete, sent that to Hearth and kept the edit on the device:
/// neither `c4` nor `c8` in a current file, and no checker spoke.
const REVIEW6_SHAPE_A: &str = r#"hearth-sync-scenario 2
seed 61
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c4
web create "d2/keep" c40
settle
fault "Desk" offline
"Desk" mkdir "n5"
"Desk" rename "d2/n2" "n5/n2"
"Desk" edit "n5/n2" c8
admin mount-move "Team" "n5"
HEARTH
fault "Desk" online
settle
"#;

#[test]
fn review6_finding_2_an_edit_in_a_folder_at_a_mounts_place_is_sent() {
    // (What Hearth did to the entry meanwhile, where the edit ends.)
    for (hearth, place) in [
        ("", "d2/n2"),
        ("web edit \"d2/n2\" c5\n", "d2/n2 (conflict Desk"),
        ("web delete \"d2/n2\"\n", "d2/n2"),
        ("web rename \"d2/n2\" \"n9\"\n", "n9"),
        ("web delete \"d2\"\n", "d2/n2"),
        // (Hearth moved the entry into `Team`, which Desk syncs at its
        // old place: by the decision of 2026-12-04 on case (b) the edit
        // goes to its entry there. Before: new at `d2/n2` in home.)
        ("web rename \"d2/n2\" \"n5/w\"\n", "n5/w"),
        (
            "web edit \"d2/n2\" c5\nweb rename \"d2/n2\" \"n9\"\n",
            "n9 (conflict Desk",
        ),
    ] {
        let text = REVIEW6_SHAPE_A.replace("HEARTH\n", hearth);
        let end = hearth_at_the_end(&text);
        let at: Vec<&String> = end
            .entries
            .iter()
            .filter(|(_, k)| k.hash().is_some_and(|h| h == "c8"))
            .map(|(p, _)| p)
            .collect();
        assert!(
            at.len() == 1 && at[0].starts_with(place),
            "{hearth}: {at:?}"
        );
        passes_text(&text);
        // The checker's side: the engine that keeps the edit is reported
        // in every row, at the file.
        let sc = Scenario::parse(&text).expect("the scenario");
        let wrong = run(&sc, Mutant::HoldsUnsentEdits);
        assert!(
            check_trace(&wrong, &CheckConfig::plan_defaults())
                .iter()
                .any(|v| v.guarantee == Guarantee::I10
                    && v.expected
                        .contains("an unsent edit behind a hold of a mount")
                    && v.path.as_deref() == Some("n5/n2")),
            "{hearth}: {}",
            all_found(&wrong)
        );
    }
}

/// The run of `text` in which the engine of `device` never sends its
/// person's delete of `path` and brings the file back to the disk at its
/// next step (the sixth review's `d2_wrong`): a deleted file resurrected.
fn brought_back(text: &str, device: &str, path: &str) -> Trace {
    let sc = Scenario::parse(text).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let act = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Person { act: hearth_sync_model::scenario::Act::Delete { path: p }, .. } if p == path)
        })
        .expect("the delete");
    let before = t.steps[act - 1].after.clone();
    let kind = before.server.tree.entries[path].clone();
    let id = before.server.tree.ids.get(path).copied();
    for s in &mut t.steps[act..] {
        s.after.server.tree = edited(&s.after.server.tree, |t| {
            t.entries.insert(path.to_string(), kind.clone());
            if let Some(id) = id {
                t.ids.insert(path.to_string(), id);
            }
        });
    }
    for s in &mut t.steps[act + 1..] {
        if let (Some(d), Some(was)) = (s.after.devices.get_mut(device), before.devices.get(device))
        {
            d.tree = was.tree.clone();
            d.synced = was.synced.clone();
            d.remote_view = was.remote_view.clone();
            d.local_view = was.local_view.clone();
        }
    }
    t
}

/// The sixth review's finding 3 (its probe D2): the allowance that lets
/// a content a person deleted stay on Hearth below an item that waits
/// there (`mount_root_missing`; and before it `name_clash` and
/// `device_refused:`) read by content, so a deleted file brought back
/// passed whenever the waiting item held a file of the same bytes. It
/// follows the entry the person's file was synced as now
/// (`outcome::Unsent::held_under`). One wrong run per kind of waiting
/// item, each with its control (other bytes in the waiting item), which
/// was reported before as well.
#[test]
fn review6_finding_3_a_deleted_file_brought_back_is_reported_whatever_waits_on_hearth() {
    let removed_share = r#"hearth-sync-scenario 2
seed 64
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/x" SAME
web create "n1" c1
settle
"Lap" delete "Team"
settle
"Lap" delete "n1"
settle
"#;
    let name_clash = r#"hearth-sync-scenario 2
seed 51
device "Lap" apfs +0
---
web mkdir "Docs"
web create "Docs/y" c9
web mkdir "docs"
web create "docs/x" SAME
web create "n1" c1
settle
"Lap" delete "n1"
settle
"#;
    let device_refused = r#"hearth-sync-scenario 2
seed 52
device "Lap" fat +0
---
web mkdir "a<b"
web create "a<b/x" SAME
web create "n1" c1
settle
"Lap" delete "n1"
settle
"#;
    for text in [removed_share, name_clash, device_refused] {
        for same in ["c1", "c2"] {
            let text = text.replace("SAME", same);
            passes_text(&text);
            // (With the very bytes also in the waiting item, the count
            // of `c1` speaks: two versions were made and one deleted.)
            let wrong = brought_back(&text, "Lap", "n1");
            assert!(
                reported(&wrong, Guarantee::I7, "content c1 gone")
                    || reported(
                        &wrong,
                        Guarantee::I9,
                        "content c1 on Hearth at most 1 times"
                    ),
                "{text}{}",
                all_found(&wrong)
            );
        }
    }
}

/// The sixth review's finding 4: seed 14152's companion asserted only
/// that some violation was found, and its trace carried an I3 of its own
/// making. The engine that keeps the edit on the device, run whole: the
/// ruling's rule reports it at the file, and I7 the entry left at the
/// content the person replaced.
#[test]
fn seed_14152_companion_the_edit_kept_is_reported_at_its_file_and_its_entry() {
    let sc = Scenario::parse(SEED_14152).expect("the scenario");
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    let found = check_trace(&wrong, &CheckConfig::plan_defaults());
    // (By the decision of 2026-12-04 on case (b), the file is in a synced
    // mount's own folder, where nothing is held: the engine that keeps
    // its move and its edit is reported for the entry it left behind,
    // I8 at the row, no longer by the hold rulings' rule at the file.)
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I8
            && v.expected.contains("every row of the synced tree")
            && v.path.as_deref() == Some("d2/n2")),
        "{}",
        all_found(&wrong)
    );
    assert!(
        reported(&wrong, Guarantee::I7, "content c4 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// The sixth review's note 6 (its probe A3N): the test "the file is still
/// on the disk, so this is an edit and no delete" of a folder that holds
/// only deletes was given the path as the person typed it, and the
/// disk's paths are compared in NFC. After a rename to a decomposed name
/// inside the held folder the edit read as a delete, and the content it
/// replaced was allowed to stay on Hearth. The engine that keeps the edit
/// on the device: I7 reports `c4` left on Hearth, as for any other name.
#[test]
fn review6_note_6_an_edit_under_a_decomposed_name_is_no_delete() {
    let text = "hearth-sync-scenario 2
seed 68
device \"Desk\" ext4 +0
mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir \"d2\"
web create \"d2/n2\" c4
settle
fault \"Desk\" offline
\"Desk\" mkdir \"n5\"
\"Desk\" create \"n5/n6\" c14
admin mount-move \"Team\" \"n5\"
fault \"Desk\" online
settle
\"Desk\" rename \"d2/n2\" \"n5/n2\"
\"Desk\" edit \"n5/n2\" c8
\"Desk\" rename \"n5/n2\" \"n5/Cafe\u{301}.txt\"
settle
";
    passes_text(text);
    let sc = Scenario::parse(text).expect("the scenario");
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    assert!(
        reported(&wrong, Guarantee::I7, "content c4 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// Found by the stand-in's Hearth refusing what its rights deny (seed
/// 35107's companion, cut to the round at fault): a read-only share left
/// and came back, taking the folder it left behind (R6), and the merge
/// then uploaded the file the person had made in it, which it had kept
/// local, listed, before the share left. The device's folder still had
/// an id of its own, and the rights were read by ids. By its place the
/// create is in the share: "local create in a read-only folder -> stays
/// local, listed" (3.5).
#[test]
fn a_create_in_a_read_only_share_that_came_back_stays_local() {
    let text = r#"hearth-sync-scenario 2
seed 35107
device "Desk" ntfs +0
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=share
---
web mkdir "Team/d8"
"Desk" create "Team/d8/n3" c6
admin share-leave "Team"
admin share-arrive "Team"
settle
"#;
    let sc = Scenario::parse(text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert!(!end.server.tree.holds("c6"));
    assert_eq!(
        end.devices["Desk"]
            .listed
            .get(&ListedAt::Device("Team/d8/n3".to_string()))
            .map(String::as_str),
        Some("read_only_create")
    );
    passes_text(text);
}

/// The lead's ruling of 2026-12-04 on seed 21452 (docs/model.md): "A
/// retype is a delete of the base node plus a create at the same name
/// ... Where the mount's rights refuse the delete of Hearth's file, the
/// read-only delete row applies: the file is downloaded again and keeps
/// its name. The person's new folder then meets the name-clash rule ...
/// The folder is renamed on the device to a conflict copy's name and made
/// on Hearth under that name". Before, the merge moved Hearth's file
/// aside in a share that gives no right to delete, a write Hearth
/// refuses (sync-api 5.2).
#[test]
fn seed_21452_ruling_a_folder_steps_aside_where_hearths_file_may_not_be_moved() {
    let text = r#"hearth-sync-scenario 2
seed 21452
device "Desk" ext4 +19800
mount "Team" trash=no versions=no perms=5 at-start=yes kind=share
---
web create "Team/n2" c1
settle
"Desk" retype "Team/n2" c5
settle
"#;
    let sc = Scenario::parse(text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("Team/n2").map(String::as_str),
        Some("c1")
    );
    let desk = &end.devices["Desk"];
    assert_eq!(desk.tree.hash_at("Team/n2").map(String::as_str), Some("c1"));
    for tree in [&end.server.tree, &desk.tree] {
        assert!(
            tree.entries
                .iter()
                .any(|(p, k)| p.starts_with("Team/n2 (conflict Desk") && k.is_folder()),
            "{:?}",
            tree.entries
        );
    }
    assert!(desk.listed.is_empty(), "{:?}", desk.listed);
    passes_text(text);
    // With every right the plan's row stands: the folder keeps the name
    // and Hearth's file steps aside.
    let all = text.replace("perms=5", "perms=31");
    let t = run(&Scenario::parse(&all).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert!(
        end.server
            .tree
            .entries
            .get("Team/n2")
            .is_some_and(Kind::is_folder)
    );
    passes_text(&all);
}

/// `t` with device `name`'s disk paths at or below `from` moved below
/// `to`, in the snapshots of steps `steps`.
fn disk_renamed(t: &mut Trace, steps: std::ops::Range<usize>, name: &str, from: &str, to: &str) {
    for step in &mut t.steps[steps] {
        let d = step.after.devices.get_mut(name).expect("the device");
        d.tree = edited(&d.tree, |tree| {
            let moved: Vec<String> = tree
                .entries
                .keys()
                .filter(|p| *p == from || p.starts_with(&format!("{from}/")))
                .cloned()
                .collect();
            for p in moved {
                let kind = tree.entries.remove(&p).expect("the entry");
                tree.entries
                    .insert(format!("{to}{}", &p[from.len()..]), kind);
            }
        });
    }
}

/// The run of `text` (which ends with a backend edit that the device
/// downloads) as the engine of the simulator's quick seed 20869 ran it:
/// the person of `name` renames `from` to `to` right after the backend
/// edit, before the device reads the feed, and the download is put in
/// place under the new name while the move is still unsent. Returns the
/// trace and the step that puts the download in place.
fn renamed_before_the_download(text: &str, name: &str, from: &str, to: &str) -> (Trace, usize) {
    let sc = Scenario::parse(text).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Admin(hearth_sync_model::scenario::AdminOp::BackendEdit { .. })
            )
        })
        .expect("the backend edit");
    let mut rename = t.steps[edit].clone();
    rename.event = Event::Person {
        side: hearth_sync_model::scenario::Side::Device(name.to_string()),
        act: hearth_sync_model::scenario::Act::Rename {
            from: from.to_string(),
            to: to.to_string(),
        },
        applied: true,
    };
    t.steps.insert(edit + 1, rename);
    let end = t.steps.len();
    disk_renamed(&mut t, edit + 1..end, name, from, to);
    let put = (edit + 2..end)
        .find(|i| {
            matches!(
                &t.steps[*i].event,
                Event::Engine {
                    action: EngineAction::Disk(_),
                    ..
                }
            )
        })
        .expect("the download put in place");
    (t, put)
}

/// The simulator's quick seeds 20869 and 20511 (R52's accepted risk; a
/// checker fault, `check::Removal::outside_change`). A backend act
/// replaced `c3` in an entry on a mount with versions; the person renamed
/// the folder on the device before the device read the feed; the engine
/// put the download of what the act wrote in place over the file, which
/// stood under the folder's new name, before it sent the move. The rule
/// looked for the entry's file at the synced row's path, at a listed
/// item's place, or at Hearth's place of the entry, and reported I1. The
/// file is that entry's still: the rule follows the row it had when its
/// person moved it.
const SIM_20869: &str = r#"hearth-sync-scenario 2
seed 20869
device "Lap" hfsplus +3600
---
web mkdir "d1"
web mkdir "d2"
web create "d1/f4.txt" c2
web create "d1/f5.txt" c3
settle
admin backend-edit "d1/f5.txt" c4
settle
"#;

#[test]
fn sim_20869_a_backend_edit_downloaded_over_a_renamed_file_is_r52s_risk() {
    use hearth_sync_model::check::{check_i1, outside_changes};
    let (t, put) = renamed_before_the_download(SIM_20869, "Lap", "d1", "d6");
    assert_eq!(
        t.steps[put].after.devices["Lap"]
            .tree
            .hash_at("d6/f5.txt")
            .map(String::as_str),
        Some("c4")
    );
    let found = check_i1(&t);
    assert!(found.is_empty(), "{found:?}");
    assert!(
        outside_changes(&t)
            .iter()
            .any(|c| c.step == put && c.content == "c3"),
        "{:?}",
        outside_changes(&t)
    );
    // The same for a file renamed by itself (seed 20511's shape).
    let (t, _) = renamed_before_the_download(SIM_20869, "Lap", "d1/f5.txt", "f8.txt");
    let found = check_i1(&t);
    assert!(found.is_empty(), "{found:?}");
}

/// Its companions. A content the device had not synced, in the renamed
/// file when the download is put over it, is no accepted risk: the
/// person's unsent edit `c77` taken away is I1. And the accepted risk
/// stays with the entry: where the same step takes away the device's
/// file of another entry (`d6/f4.txt`, `c2`, which no backend act
/// touched and Hearth no longer holds), I1 reports it.
#[test]
fn sim_20869_companion_an_unsynced_content_or_another_entrys_is_still_reported() {
    use hearth_sync_model::check::check_i1;
    let holds = |t: &mut Trace, steps: std::ops::Range<usize>, path: &str, hash: Option<&str>| {
        for step in &mut t.steps[steps] {
            let d = step.after.devices.get_mut("Lap").expect("the device");
            d.tree = edited(&d.tree, |tree| match hash {
                Some(h) => {
                    if let Some(Kind::File { hash, .. }) = tree.entries.get_mut(path) {
                        *hash = h.into();
                    }
                }
                None => {
                    tree.entries.remove(path);
                }
            });
        }
    };
    let (mut t, put) = renamed_before_the_download(SIM_20869, "Lap", "d1", "d6");
    let rename = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Person {
                    act: hearth_sync_model::scenario::Act::Rename { .. },
                    ..
                }
            )
        })
        .expect("the rename");
    // (The person's edit, as an act of its own after the rename.)
    let mut edit = t.steps[rename].clone();
    edit.event = Event::Person {
        side: hearth_sync_model::scenario::Side::Device("Lap".to_string()),
        act: hearth_sync_model::scenario::Act::Edit {
            path: "d6/f5.txt".to_string(),
            content: "c77".into(),
        },
        applied: true,
    };
    t.steps.insert(rename + 1, edit);
    holds(&mut t, rename + 1..put + 1, "d6/f5.txt", Some("c77"));
    let found = check_i1(&t);
    assert!(
        found
            .iter()
            .any(|v| v.guarantee == Guarantee::I1 && v.expected.contains("content c77")),
        "{found:?}"
    );
    let (mut t, put) = renamed_before_the_download(SIM_20869, "Lap", "d1", "d6");
    let end = t.steps.len();
    holds(&mut t, put..end, "d6/f4.txt", None);
    for step in &mut t.steps[put..end] {
        step.after.server.tree = edited(&step.after.server.tree, |tree| {
            tree.entries.remove("d1/f4.txt");
            tree.ids.remove("d1/f4.txt");
        });
    }
    let found = check_i1(&t);
    assert!(
        found
            .iter()
            .any(|v| v.guarantee == Guarantee::I1 && v.expected.contains("content c2")),
        "{found:?}"
    );
}

/// The run of `text` in which device `name` does not read the feed
/// between the backend edit of `path` and the web's next act (the
/// simulator's quick seed 20801): its engine's steps between the two are
/// taken out, and its file and synced row keep the content from before
/// the backend edit until the engine takes the file off the disk.
/// Returns the trace and the step that takes it off.
fn not_read_before_the_next_act(text: &str, name: &str, path: &str) -> (Trace, usize) {
    let sc = Scenario::parse(text).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Admin(hearth_sync_model::scenario::AdminOp::BackendEdit { .. })
            )
        })
        .expect("the backend edit");
    let old = t.steps[edit - 1].after.devices[name]
        .tree
        .entries
        .get(path)
        .cloned()
        .expect("the synced file");
    let next = (edit + 1..t.steps.len())
        .find(|i| matches!(&t.steps[*i].event, Event::Person { .. }))
        .expect("the web's act");
    t.steps.drain(edit + 1..next);
    let gone = (edit + 1..t.steps.len())
        .find(|i| {
            !t.steps[*i].after.devices[name]
                .tree
                .entries
                .contains_key(path)
        })
        .expect("the file taken off the disk");
    for step in &mut t.steps[edit..gone] {
        let d = step.after.devices.get_mut(name).expect("the device");
        d.tree = edited(&d.tree, |tree| {
            tree.entries.insert(path.to_string(), old.clone());
        });
        d.synced = edited(&d.synced, |tree| {
            tree.entries.insert(path.to_string(), old.clone());
        });
    }
    (t, gone)
}

/// The simulator's quick seeds 20801 and 20577, and the lead's ruling on
/// question M22 (2026-12-04, provisional until the owner confirms;
/// docs/model.md): "R52's accepted risk is about the content, not the
/// step that removes it." A backend act replaced the synced `c2` of
/// `f4.txt` (home keeps versions; `c2` never became a version), and the
/// web deleted the file before the device read the feed: the device takes
/// its copy off the disk on Hearth's delete, and `c2` is nowhere. Before,
/// only the download of what the act wrote was the accepted risk, and
/// this was I1.
const SIM_20801: &str = r#"hearth-sync-scenario 2
seed 20801
device "Lap" ntfs -18000
mount "Team" trash=yes versions=VERSIONS perms=31 at-start=yes kind=team
---
web create "PLACEf4.txt" c2
settle
admin EDIT "PLACEf4.txt" c8
web delete "PLACEf4.txt"
settle
"#;

#[test]
fn sim_20801_a_backend_edit_then_hearths_delete_is_r52s_risk() {
    use hearth_sync_model::check::{check_i1, outside_changes};
    let text = SIM_20801
        .replace("VERSIONS", "yes")
        .replace("PLACE", "")
        .replace("admin EDIT", "admin backend-edit");
    let (t, gone) = not_read_before_the_next_act(&text, "Lap", "f4.txt");
    let found = check_i1(&t);
    assert!(found.is_empty(), "{found:?}");
    assert!(
        outside_changes(&t)
            .iter()
            .any(|c| c.step == gone && c.content == "c2"),
        "{:?}",
        outside_changes(&t)
    );
}

/// Its companions. On a team folder of the primary storage that keeps no
/// versions the removal passes too, as no accepted risk: by the owner's
/// ruling of 2026-12-06 ("Hearth is source of truth") Hearth's delete is
/// Hearth's state, and the synced `c2` leaves with nothing kept (before
/// it, the computer's trash was owed and the removal was reported; so it
/// still is on outside storage, `kind=external`). And with a web edit in
/// place of the backend edit `c2` is a version Hearth kept, and the
/// removal passes for that reason, as no accepted risk either.
#[test]
fn sim_20801_companion_without_versions_the_removal_is_hearths_state() {
    use hearth_sync_model::check::{check_i1, outside_changes};
    let no_versions = SIM_20801
        .replace("VERSIONS", "no")
        .replace("PLACE", "Team/")
        .replace("admin EDIT", "admin backend-edit");
    let (t, gone) = not_read_before_the_next_act(&no_versions, "Lap", "Team/f4.txt");
    // (Nothing entered the computer's trash at that step.)
    assert_eq!(
        t.steps[gone].after.devices["Lap"].trash,
        t.steps[gone - 1].after.devices["Lap"].trash
    );
    assert_eq!(check_i1(&t), Vec::new());
    assert_eq!(outside_changes(&t), Vec::new());
    let outside = no_versions.replace("kind=team", "kind=external");
    assert_ne!(outside, no_versions);
    let (t, _) = not_read_before_the_next_act(&outside, "Lap", "Team/f4.txt");
    assert!(
        check_i1(&t)
            .iter()
            .any(|v| v.guarantee == Guarantee::I1 && v.expected.contains("content c2")),
        "{:?}",
        check_i1(&t)
    );
    let with_versions = SIM_20801
        .replace("VERSIONS", "yes")
        .replace("PLACE", "Team/")
        .replace("admin EDIT", "admin backend-edit");
    let (t, _) = not_read_before_the_next_act(&with_versions, "Lap", "Team/f4.txt");
    let found = check_i1(&t);
    assert!(found.is_empty(), "{found:?}");
    let web_edit = SIM_20801
        .replace("VERSIONS", "yes")
        .replace("PLACE", "")
        .replace("admin EDIT", "web edit");
    let t = run(
        &Scenario::parse(&web_edit).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(check_i1(&t), Vec::new());
    assert_eq!(outside_changes(&t), Vec::new());
}

/// The run of `SIM_20843` as a runner shows it: the person's acts in the
/// folder that stands in the root's place happen there (the stand-in's
/// world does not apply them), and that folder holds what they made
/// until the original root is back.
fn saved_into_the_replacement() -> Trace {
    let sc = Scenario::parse(SIM_20843).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let back = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Fault {
                    fault: hearth_sync_model::scenario::FaultOp::RootBack,
                    ..
                }
            )
        })
        .expect("the root back");
    let mut made: Vec<(String, Kind)> = Vec::new();
    for step in &mut t.steps[..back] {
        if let Event::Person { act, applied, .. } = &mut step.event {
            match act {
                hearth_sync_model::scenario::Act::Mkdir { path } => {
                    *applied = true;
                    made.push((path.clone(), Kind::Folder));
                }
                hearth_sync_model::scenario::Act::Create { path, content } if !*applied => {
                    *applied = true;
                    made.push((
                        path.clone(),
                        Kind::File {
                            hash: content.clone(),
                            mtime: 1_795_615_410_000_000,
                        },
                    ));
                }
                _ => {}
            }
        }
        if !made.is_empty() {
            let d = step.after.devices.get_mut("Lap").expect("the device");
            d.tree = edited(&d.tree, |tree| {
                for (p, k) in &made {
                    tree.entries.insert(p.clone(), k.clone());
                }
            });
        }
    }
    t
}

/// The simulator's quick seed 20843 and the lead's ruling (2026-12-04):
/// "What a person saves into the folder that stands in a missing root's
/// place leaves with that folder when the original root comes back. It
/// was never in the synced folder (I6: the engine is paused and must not
/// read that folder as its root), so it is no content the engine owes
/// anyone: the model's counts drop it at root-back." Before, the settled
/// point's I1 asked for `c11` on Hearth or listed.
const SIM_20843: &str = r#"hearth-sync-scenario 2
seed 20843
device "Lap" ext4 +0
---
web create "keep" c1
settle
fault "Lap" root-replaced
"Lap" mkdir "d10"
"Lap" create "d10/f11.txt" c11
fault "Lap" root-back
settle
"#;

#[test]
fn sim_20843_what_was_saved_into_a_replaced_roots_folder_leaves_with_it() {
    let t = saved_into_the_replacement();
    let made = t
        .steps
        .iter()
        .any(|s| s.after.devices["Lap"].tree.hash_at("d10/f11.txt").is_some());
    assert!(made);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{}", all_found(&t));
}

/// Its companion: a content saved in the real root before the fault and
/// missing after the root is back is still reported.
#[test]
fn sim_20843_companion_a_content_of_the_real_root_missing_after_root_back_is_reported() {
    let mut t = saved_into_the_replacement();
    let back = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Fault {
                    fault: hearth_sync_model::scenario::FaultOp::RootBack,
                    ..
                }
            )
        })
        .expect("the root back");
    for step in &mut t.steps[back..] {
        without_content(&mut step.after, "c1");
    }
    assert!(
        reported(&t, Guarantee::I1, "content c1"),
        "{}",
        all_found(&t)
    );
}

/// The run of `SIM_20988` as the simulator's engine ran it: the root goes
/// away after the device, starting again without its database, has read
/// its disk, and the commit that records `n1.md` is written while the
/// root is away; then the root is back. `seen` is what the device's file
/// held when the root was last there. Returns the trace and that commit.
fn committed_while_the_root_is_away(seen: &str) -> (Trace, usize) {
    use hearth_sync_model::scenario::FaultOp;
    use hearth_sync_model::trace::RootState;
    let sc = Scenario::parse(SIM_20988).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let lost = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Fault {
                    fault: FaultOp::DbDeleted,
                    ..
                }
            )
        })
        .expect("the lost database");
    let commit = (lost + 1..t.steps.len())
        .find(|i| {
            t.steps[*i].after.devices["Lap"]
                .synced
                .hash_at("n1.md")
                .is_some()
        })
        .expect("the row taken up again");
    let disk = t.steps[commit - 1].after.devices["Lap"].tree.clone();
    let with = |hash: &str| {
        edited(&disk, |tree| {
            if let Some(Kind::File { hash: h, .. }) = tree.entries.get_mut("n1.md") {
                *h = hash.into();
            }
        })
    };
    for step in &mut t.steps[lost..commit] {
        step.after.devices.get_mut("Lap").expect("the device").tree = with(seen);
    }
    let fault = |t: &Trace, at: usize, op: FaultOp, root: RootState, tree: Shared| {
        let mut step = t.steps[at].clone();
        step.event = Event::Fault {
            device: "Lap".to_string(),
            fault: op,
        };
        let d = step.after.devices.get_mut("Lap").expect("the device");
        d.root = root;
        d.tree = tree;
        step
    };
    let nothing = edited(&disk, |tree| tree.entries.clear());
    let vanish = fault(
        &t,
        commit - 1,
        FaultOp::RootVanish,
        RootState::Missing,
        nothing.clone(),
    );
    let back = fault(
        &t,
        commit,
        FaultOp::RootBack,
        RootState::Present,
        with(seen),
    );
    {
        let d = t.steps[commit]
            .after
            .devices
            .get_mut("Lap")
            .expect("the device");
        d.root = RootState::Missing;
        d.tree = nothing;
    }
    t.steps.insert(commit + 1, back);
    t.steps.insert(commit, vanish);
    (t, commit + 1)
}

/// The simulator's quick seed 20988 and the lead's ruling (2026-12-04):
/// "A synced row records what the engine observed: that the device's file
/// and Hearth's entry both held the content when it read them. A root
/// that goes away after the read does not make the observation untrue;
/// the row may be written down while the root is away. For R27's 'both
/// had it', the checker reads the device's disk as it was last seen while
/// the root was present". Before, the commit written while the root was
/// away was I3: the disk showed nothing.
const SIM_20988: &str = r#"hearth-sync-scenario 2
seed 20988
device "Lap" ntfs +0
---
web create "n1.md" c0
settle
fault "Lap" db-deleted
settle
"#;

const TAKEN_UP: &str = "the synced tree to take up content c0 only when";

#[test]
fn sim_20988_a_row_written_while_the_root_is_away_records_what_was_read() {
    use hearth_sync_model::check::check_i3;
    let (t, commit) = committed_while_the_root_is_away("c0");
    assert_eq!(
        t.steps[commit].after.devices["Lap"].root,
        hearth_sync_model::trace::RootState::Missing
    );
    // The row is the observation's, and nothing else of the run is
    // reported (the review of 2026-12-05, its finding 3: this asked only
    // that the one finding be absent).
    assert!(
        !check_i3(&t).iter().any(|v| v.expected.contains(TAKEN_UP)),
        "{}",
        all_found(&t)
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: a row taken up, while the root is away, for a content
/// the device's file did not hold when it was last seen (the person had
/// made it `c9`) is still reported.
#[test]
fn sim_20988_companion_a_row_for_a_content_the_file_did_not_hold_is_reported() {
    use hearth_sync_model::check::check_i3;
    let (t, commit) = committed_while_the_root_is_away("c9");
    let found = check_i3(&t);
    assert!(
        found
            .iter()
            .any(|v| v.step == Some(commit) && v.expected.contains(TAKEN_UP)),
        "{found:?}"
    );
}

// The seventh review (docs/reviews/2026-12-04-model-fixes-2.md on
// review-model6), its findings 1, 3 and 4 and its note (a).

/// Finding 1, a false report of the stand-in's own run: the rule followed
/// a file back through its person's renames by path alone, so a new file
/// made at a path a synced file once had inherited that file's entry and
/// read as its unsent edit. Offline, `d2/a` goes into the person's new
/// folder, is renamed on to `n5/b`, and a new `n5/a` is made; a mount
/// then moves onto `n5`. `n5/a` is the person's own new file and waits
/// with the folder; entry 6's file is `n5/b`, unedited. The same when the
/// file is deleted in the folder and a new one made under its name.
#[test]
fn review7_finding_1_a_new_file_at_an_old_place_inherits_no_entry() {
    let text = r#"hearth-sync-scenario 2
seed 71
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/a" c1
web create "d2/keep" c40
settle
fault "Desk" offline
"Desk" mkdir "n5"
"Desk" rename "d2/a" "n5/a"
ACTS
admin mount-move "Team" "n5"
fault "Desk" online
settle
"#;
    for acts in [
        "\"Desk\" rename \"n5/a\" \"n5/b\"\n\"Desk\" create \"n5/a\" c7\n",
        "\"Desk\" delete \"n5/a\"\n\"Desk\" create \"n5/a\" c7\n",
    ] {
        let text = text.replace("ACTS\n", acts);
        passes_text(&text);
        assert!(!hearth_at_the_end(&text).holds("c7"), "{acts}");
    }
    // Its companion: the file that is the entry's, edited under its new
    // name and kept on the device, is still reported.
    let edited = text.replace(
        "ACTS\n",
        "\"Desk\" rename \"n5/a\" \"n5/b\"\n\"Desk\" create \"n5/a\" c7\n\"Desk\" edit \"n5/b\" c8\n",
    );
    passes_text(&edited);
    let wrong = run(
        &Scenario::parse(&edited).expect("the scenario"),
        Mutant::HoldsUnsentEdits,
    );
    let found = check_trace(&wrong, &CheckConfig::plan_defaults());
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I10
            && v.expected
                .contains("an unsent edit behind a hold of a mount")
            && v.path.as_deref() == Some("n5/b")),
        "{}",
        all_found(&wrong)
    );
    assert!(
        found.iter().all(|v| v.path.as_deref() != Some("n5/a")),
        "{}",
        all_found(&wrong)
    );
}

/// Finding 3, an unsent edit that passed: shape A of the sixth review
/// with a second synced file `d2/x` of the edit's very bytes that the
/// person moves into the folder too, and the web deletes `d2/n2`. The
/// rule read the row `d2/x` (the content, no file at its place, the
/// folder of the earlier place) as the new file the edit went up as. A
/// row of an entry another file stood for is that file's.
#[test]
fn review7_finding_3_another_files_row_is_no_new_upload_of_the_edit() {
    let text = r#"hearth-sync-scenario 2
seed 73
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c4
web create "d2/x" c8
web create "d2/keep" c40
settle
fault "Desk" offline
"Desk" mkdir "n5"
"Desk" rename "d2/n2" "n5/n2"
"Desk" edit "n5/n2" c8
"Desk" rename "d2/x" "n5/x"
admin mount-move "Team" "n5"
web delete "d2/n2"
fault "Desk" online
settle
"#;
    passes_text(text);
    let wrong = run(
        &Scenario::parse(text).expect("the scenario"),
        Mutant::HoldsUnsentEdits,
    );
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.expected
                    .contains("an unsent edit behind a hold of a mount")
                && v.path.as_deref() == Some("n5/n2")),
        "{}",
        all_found(&wrong)
    );
}

/// Finding 4, an untrue listing that passed: shape A with the waiting
/// mount read-only and the web deleting `d2/n2`. The row that would carry
/// the edit is a new file at `d2/n2` in home, where every right is given;
/// an engine that keeps the edit and lists the file `read_only_edit` was
/// accepted, because the place the file stands in lies in a mount
/// without the right to create. Behind a hold only the rights of the row
/// that would carry the edit count.
#[test]
fn review7_finding_4_read_only_edit_behind_a_hold_is_judged_by_the_carrying_row() {
    let text = r#"hearth-sync-scenario 2
seed 74
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=1 at-start=yes kind=share
---
web mkdir "d2"
web create "d2/n2" c4
web create "d2/keep" c40
settle
fault "Desk" offline
"Desk" mkdir "n5"
"Desk" rename "d2/n2" "n5/n2"
"Desk" edit "n5/n2" c8
admin mount-move "Team" "n5"
web delete "d2/n2"
fault "Desk" online
settle
"#;
    passes_text(text);
    assert!(hearth_at_the_end(text).holds("c8"));
    let wrong = held_and_listed(text, "Desk", "n5/n2", "read_only_edit");
    let found = check_trace(&wrong, &CheckConfig::plan_defaults());
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I10
            && v.expected
                .contains("a listing reason the documents give, true of this item")),
        "{}",
        all_found(&wrong)
    );
}

/// The review's note (a): row A's conflict copy kept local for want of
/// the right to create is `read_only_create` (confirmed by the lead);
/// listed `read_only_edit` it is untrue, no edit having been refused
/// where the person may update.
#[test]
fn review7_note_a_row_as_copy_listed_read_only_edit_is_untrue() {
    let sc = Scenario::parse(ROW_A_NO_CREATE).expect("the scenario");
    let mut wrong = run(&sc, Mutant::None);
    let mut changed = false;
    for step in &mut wrong.steps {
        for why in step
            .after
            .devices
            .get_mut("Desk")
            .expect("the device")
            .listed
            .values_mut()
        {
            if why == "read_only_create" {
                *why = "read_only_edit".to_string();
                changed = true;
            }
        }
    }
    assert!(changed);
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "a listing reason the documents give, true of this item"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The run of `text` in which device `Lap` does not take `d1/f3.txt` off
/// its disk when Hearth's removal of the entry reaches it, but leaves the
/// file and lists it `no_trash` (the engine of the simulator's quick seed
/// 20819). Where Hearth then holds a new item at that name (a backend
/// retype), the file stands in its way, and the device lists Hearth's
/// item `name_clash` (two items on one path, two listings).
fn left_and_listed_no_trash(text: &str) -> Trace {
    let sc = Scenario::parse(text).expect("the scenario");
    let mut t = run(&sc, Mutant::None);
    let gone = (1..t.steps.len())
        .find(|i| {
            t.steps[i - 1].after.devices["Lap"]
                .tree
                .hash_at("d1/f3.txt")
                .is_some()
                && t.steps[*i].after.devices["Lap"]
                    .tree
                    .hash_at("d1/f3.txt")
                    .is_none()
        })
        .expect("the file taken off the disk");
    let was = t.steps[gone - 1].after.devices["Lap"].clone();
    for step in &mut t.steps[gone..] {
        let d = step.after.devices.get_mut("Lap").expect("the device");
        d.tree = was.tree.clone();
        d.synced = was.synced.clone();
        d.listed.insert(
            ListedAt::Device("d1/f3.txt".to_string()),
            "no_trash".to_string(),
        );
        if step.after.server.tree.get("d1/f3.txt").is_some() {
            let d = step.after.devices.get_mut("Lap").expect("the device");
            d.listed.insert(
                ListedAt::Hearth("d1/f3.txt".to_string()),
                "name_clash".to_string(),
            );
        }
    }
    t
}

/// The simulator's quick seed 20819 and the lead's ruling (2026-12-04; it
/// restates the ruling on E69): "A removal Hearth reports as `deleted`
/// goes to the computer's trash with no exception, because the marker
/// does not say what Hearth kept; where the computer has no trash the
/// file stays and is listed `no_trash`. That listing is true of every such
/// removal, whether or not Hearth's versions happen to hold the content".
/// The device's `c2` is also a version Hearth kept of the entry (the web
/// wrote `c6` over it and `c2` again); a backend act then makes the file
/// a folder. Before, the listing was called untrue for the version.
const SIM_20819: &str = r#"hearth-sync-scenario 2
seed 20819
device "Lap" ext4 +0
---
web mkdir "d1"
web create "d1/f3.txt" c2
web edit "d1/f3.txt" c6
web edit "d1/f3.txt" c2
settle
fault "Lap" no-trash
REMOVAL
settle
"#;

const UNTRUE: &str = "a listing reason the documents give, true of this item";

#[test]
fn sim_20819_no_trash_is_true_of_a_removal_reported_deleted() {
    // (The whole run is clean: the review of 2026-12-05, its finding 3;
    // this asked only that the untrue listing be absent, while Hearth's
    // new folder, unlisted, was reported beside it. A plain backend
    // delete as well, with no new item at the name.)
    // (Since the owner's ruling of 2026-12-06, "Hearth is source of
    // truth", the removal in home, primary storage, is Hearth's state:
    // the device follows with nothing kept, and a `no_trash` hold is
    // untrue, whatever the marker says.)
    for removal in [
        "admin backend-retype \"d1/f3.txt\" c7",
        "admin backend-delete \"d1/f3.txt\"",
    ] {
        let t = left_and_listed_no_trash(&SIM_20819.replace("REMOVAL", removal));
        assert!(
            reported(&t, Guarantee::I10, UNTRUE),
            "{removal}\n{}",
            all_found(&t)
        );
    }
}

/// Its companions: `no_trash` on a computer that has a trash, and on a
/// file whose removal Hearth reports `trashed` with the content kept (the
/// web's delete), is still untrue.
#[test]
fn sim_20819_companion_no_trash_with_a_trash_or_for_a_trashed_entry_is_untrue() {
    let with_trash = SIM_20819
        .replace("fault \"Lap\" no-trash\n", "")
        .replace("REMOVAL", "admin backend-retype \"d1/f3.txt\" c7");
    let t = left_and_listed_no_trash(&with_trash);
    assert!(reported(&t, Guarantee::I10, UNTRUE), "{}", all_found(&t));
    let trashed = SIM_20819.replace("REMOVAL", "web delete \"d1/f3.txt\"");
    let t = left_and_listed_no_trash(&trashed);
    assert!(reported(&t, Guarantee::I10, UNTRUE), "{}", all_found(&t));
}

/// The seventh review's note 7: `check_rights` took the mount from the
/// path a write recorded, not from the entry it names, and asked nothing
/// of a file a move replaces. A replace of an entry that lies in a
/// share without the right to update, recorded under a path in home, and
/// a move from home onto a file in a share without the right to delete,
/// are reported.
#[test]
fn review7_note_7_rights_are_judged_at_the_entry_and_at_a_replaced_file() {
    use hearth_sync_model::trace::{Request, RequestKind, WriteOp};
    let text = r#"hearth-sync-scenario 2
seed 77
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team/x" c1
web create "Team/y" c2
settle
"Desk" edit "Team/x" c9
settle
"Desk" rename "Team/x" "Team/z"
settle
"#;
    passes_text(text);
    let sc = Scenario::parse(text).expect("the scenario");
    let rights = |t: &mut Trace, perms: u8| {
        t.start
            .server
            .mounts
            .get_mut("Team")
            .expect("the mount")
            .perms = perms;
        for step in &mut t.steps {
            step.after
                .server
                .mounts
                .get_mut("Team")
                .expect("the mount")
                .perms = perms;
        }
    };
    let found = |t: &Trace, need: &str| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| {
                v.guarantee == Guarantee::Runner
                    && v.expected
                        .contains("a write its mount's rights do not allow")
                    && v.found.contains(need)
            })
    };
    // The replace, recorded under a path in home.
    let mut wrong = run(&sc, Mutant::None);
    rights(&mut wrong, 5);
    let mut changed = false;
    for step in &mut wrong.steps {
        if let Event::Engine {
            action:
                EngineAction::Request(Request {
                    kind: RequestKind::Write(w),
                    ..
                }),
            ..
        } = &mut step.event
            && matches!(w.op, WriteOp::Replace)
        {
            w.path = "x".to_string();
            changed = true;
        }
    }
    assert!(changed);
    assert!(
        found(&wrong, "Replace carried out without the right to update"),
        "{}",
        all_found(&wrong)
    );
    // The move, made to come from home and land on the file `Team/y`,
    // with the right to delete taken from the share.
    let mut wrong = run(&sc, Mutant::None);
    rights(&mut wrong, 7);
    let mut changed = false;
    for step in &mut wrong.steps {
        if let Event::Engine {
            action:
                EngineAction::Request(Request {
                    kind: RequestKind::Write(w),
                    ..
                }),
            ..
        } = &mut step.event
            && let WriteOp::Move(to) = &mut w.op
        {
            *to = "Team/y".to_string();
            w.entry = None;
            w.path = "x".to_string();
            changed = true;
        }
    }
    assert!(changed);
    assert!(
        found(&wrong, "carried out without the right to delete"),
        "{}",
        all_found(&wrong)
    );
}

/// Finding 3 once more, "close every by-content match": the second file
/// of the edit's bytes is not moved but deleted by the person, and the
/// engine keeps its row (it never sends the delete) while it holds the
/// edit back. The row `d2/y` has the bytes, no file at its place, and
/// lies in the folder the edited file came from; it is no upload of the
/// edit. The link is by the run: the entry must be one this device made
/// by a create of its own after the file got its content
/// (`History::went_up_as`).
#[test]
fn review7_finding_3_a_deleted_files_row_is_no_new_upload_of_the_edit() {
    let text = r#"hearth-sync-scenario 2
seed 75
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "d2"
web create "d2/n2" c4
web create "d2/y" c8
web create "d2/keep" c40
settle
fault "Desk" offline
"Desk" mkdir "n5"
"Desk" rename "d2/n2" "n5/n2"
"Desk" edit "n5/n2" c8
"Desk" delete "d2/y"
admin mount-move "Team" "n5"
web delete "d2/n2"
fault "Desk" online
settle
"#;
    passes_text(text);
    let mut wrong = run(
        &Scenario::parse(text).expect("the scenario"),
        Mutant::HoldsUnsentEdits,
    );
    let row = wrong
        .steps
        .iter()
        .find_map(|s| {
            let synced = &s.after.devices["Desk"].synced;
            Some((synced.id_at("d2/y")?, synced.get("d2/y")?.clone()))
        })
        .expect("the second file's row");
    // The delete is never sent: the row stays, and Hearth keeps the file.
    let mut had = false;
    for step in &mut wrong.steps {
        let d = step.after.devices.get_mut("Desk").expect("the device");
        had |= d.synced.id_at("d2/y").is_some();
        if had && d.synced.id_at("d2/y").is_none() {
            let synced = std::sync::Arc::make_mut(&mut d.synced);
            synced.entries.insert("d2/y".to_string(), row.1.clone());
            synced.ids.insert("d2/y".to_string(), row.0);
        }
        if had && step.after.server.tree.id_at("d2/y").is_none() {
            let tree = std::sync::Arc::make_mut(&mut step.after.server.tree);
            tree.entries.insert("d2/y".to_string(), row.1.clone());
            tree.ids.insert("d2/y".to_string(), row.0);
        }
    }
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.expected
                    .contains("an unsent edit behind a hold of a mount")
                && v.path.as_deref() == Some("n5/n2")),
        "{}",
        all_found(&wrong)
    );
    // And the row itself, a delete never sent, is not excused under I8
    // as the entry the held file went up as.
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("d2/y")),
        "{}",
        all_found(&wrong)
    );
}

/// The seventh review's finding 2 and the lead's ruling on it
/// (2026-12-04): "Where Hearth deleted the edited file's folder and a
/// mount then holds that folder's name, row B makes the file and its
/// folder new items of the person's; the folder at the mount's place is
/// then the case of the ruling of 2026-11-29: it stays on the device with
/// what is in it, listed `mount_place_taken`, and nothing is sent, least of
/// all into the mount (I3). The unedited rest of the folder leaves by the
/// ordinary rows." The stand-in uploaded the edit into the mount.
const REVIEW7_FINDING_2: &str = r#"hearth-sync-scenario 2
seed 72
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web mkdir "n5"
web mkdir "n5/sub"
web create "n5/sub/f" c1
web create "n5/sub/g" c2
web create "n5/h" c3
web create "Team/t" c5
settle
fault "Desk" offline
"Desk" edit "n5/sub/f" c9
web delete "n5"
admin mount-move "Team" "n5"
fault "Desk" online
settle
"#;

#[test]
fn review7_finding_2_row_bs_folder_at_a_mounts_place_stays_listed_and_the_rest_leaves() {
    passes_text(REVIEW7_FINDING_2);
    let t = run(
        &Scenario::parse(REVIEW7_FINDING_2).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("a step").after;
    let desk = &end.devices["Desk"];
    assert_eq!(
        desk.listed
            .get(&ListedAt::Device("n5".into()))
            .map(String::as_str),
        Some("mount_place_taken")
    );
    assert_eq!(
        desk.tree.hash_at("n5/sub/f").map(String::as_str),
        Some("c9")
    );
    assert!(desk.tree.get("n5/sub/g").is_none() && desk.tree.get("n5/h").is_none());
    assert!(!end.server.tree.holds("c9"));
    // The person ends the wait by renaming the folder: the edit goes up
    // there and the mount takes its place.
    let renamed = format!("{REVIEW7_FINDING_2}\"Desk\" rename \"n5\" \"mine\"\nsettle\n");
    passes_text(&renamed);
    let hearth = hearth_at_the_end(&renamed);
    assert_eq!(hearth.hash_at("mine/sub/f").map(String::as_str), Some("c9"));
}

/// Its companions: an engine that sends the edit into the mount is
/// reported (I3), and one that takes the edited file away with the
/// unedited rest is reported: only an item still at its synced row with
/// the row's content leaves a listed folder.
#[test]
fn review7_finding_2_companion_a_write_into_the_mount_or_the_edit_taken_away_is_reported() {
    let sc = Scenario::parse(REVIEW7_FINDING_2).expect("the scenario");
    let wrong = run(&sc, Mutant::MergesFolderIntoArrivingMount);
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I3 || v.guarantee == Guarantee::I10),
        "{}",
        all_found(&wrong)
    );
    let mut wrong = run(&sc, Mutant::None);
    let gone = (1..wrong.steps.len())
        .find(|i| {
            wrong.steps[i - 1].after.devices["Desk"]
                .tree
                .get("n5/sub/g")
                .is_some()
                && wrong.steps[*i].after.devices["Desk"]
                    .tree
                    .get("n5/sub/g")
                    .is_none()
        })
        .expect("the unedited file taken away");
    for step in &mut wrong.steps[gone..] {
        let d = step.after.devices.get_mut("Desk").expect("the device");
        std::sync::Arc::make_mut(&mut d.tree)
            .entries
            .remove("n5/sub/f");
    }
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.expected
                    .contains("listed item (mount_place_taken) left untouched")
                && v.path.as_deref() == Some("n5/sub/f")),
        "{}",
        all_found(&wrong)
    );
}

// The reading of the proof on 58d92bf (2026-12-04): seeds the round's
// refusing Hearth (sync-api 5.2) made fail in the stand-in itself.

/// Seed 24: an edit and a move into a share that may be added to and not
/// changed: the stand-in sent the move first, and Hearth then refused the
/// edit it had planned ("could not send a write it planned"). The edit
/// goes first, while its entry is where the right to update is.
#[test]
fn seed_24_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 24
device "Lap" hfsplus +19800
mount "Club" trash=yes versions=no perms=5 at-start=yes kind=share
---
web mkdir "d1"
web mkdir "d2"
web create "d2/n3" c1
web create "d1/n4" c5
web copy "d2/n3" "n5"
"Lap" retype "n5" c6
fault "Lap" offline
"Lap" rename "d1" "n5/d1"
"Lap" edit "n5/d1/n4" c15
"Lap" rename "n5/d1/n4" "Club/n7"
settle
"#,
    );
}

/// Seed 1048: a home folder moved into the folder a read-only share left
/// behind and took back: that folder has an id of its own on the device
/// until the merge makes it the mount's, the move's target was judged by
/// ids alone, and the stand-in planned a move Hearth refuses. The target
/// is judged by its place too (`reconcile::rights_at`), and the move is
/// undone (R18).
#[test]
fn seed_1048_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 1048
device "My:PC|with a name over thirty characters" apfs +3600
mount "Team" trash=yes versions=no perms=1 at-start=yes kind=team
---
web mkdir "d2"
fault "My:PC|with a name over thirty characters" offline
"My:PC|with a name over thirty characters" rename "d2" "Team/d2"
admin share-leave "Team"
admin share-arrive "Team"
settle
"#,
    );
}

/// Seed 3374: an edit and a move into a share that may be added to and not
/// changed: the stand-in sent the move first, and Hearth then refused the
/// edit it had planned ("could not send a write it planned"). The edit
/// goes first, while its entry is where the right to update is.
#[test]
fn seed_3374_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 3374
device "Lap" ext4 +3600
mount "Team" trash=yes versions=no perms=31 at-start=no kind=share
mount "Club" trash=no versions=yes perms=5 at-start=yes kind=team
---
web mkdir "d1"
web mkdir "d2"
"Lap" mkdir "Club/d6"
"Lap" create "d2/n5" c8
fault "Lap" offline
web rename "d1" "Club/d6/d10"
"Lap" edit "d2/n5" c13
"Lap" rename "d2/n5" "d1/n7"
settle
"#,
    );
}

/// Seed 5104: an edit and a move into a share that may be added to and not
/// changed: the stand-in sent the move first, and Hearth then refused the
/// edit it had planned ("could not send a write it planned"). The edit
/// goes first, while its entry is where the right to update is.
#[test]
fn seed_5104_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 5104
device "Phone-1" apfs +46800
mount "Club" trash=yes versions=no perms=5 at-start=yes kind=team
---
web mkdir "d1"
web create "d1/n2" c2
fault "Phone-1" offline
"Phone-1" rename "d1" "Club/d1"
"Phone-1" edit "Club/d1/n2" c10
settle
"#,
    );
}

/// Seed 6866: red in the reading on 58d92bf (I10), green since the seventh
/// review's fixes; kept as it was found.
#[test]
fn seed_6866_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 6866
device "Lap" ext4 +46800
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=team
mount "Club" trash=no versions=yes perms=1 at-start=no kind=share
---
web create "Team/n2" c1
"Lap" rename "Team/n2" "Team/n3"
"Lap" delete "Team"
"Lap" mkdir "Team"
"Lap" create "Team/n3" c10
settle
"#,
    );
}

/// Seed 7394: an edit and a move into a share that may be added to and not
/// changed: the stand-in sent the move first, and Hearth then refused the
/// edit it had planned ("could not send a write it planned"). The edit
/// goes first, while its entry is where the right to update is.
#[test]
fn seed_7394_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 7394
device "Desk" ntfs +0
mount "Club" trash=no versions=yes perms=5 at-start=yes kind=share
---
web mkdir "d1"
"Desk" retype "d1" c3
fault "Desk" offline
"Desk" edit "d1" c11
"Desk" rename "d1" "Club/n3"
settle
"#,
    );
}

/// Seed 9796: an edit and a move into a share that may be added to and not
/// changed: the stand-in sent the move first, and Hearth then refused the
/// edit it had planned ("could not send a write it planned"). The edit
/// goes first, while its entry is where the right to update is.
#[test]
fn seed_9796_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 9796
device "Phone-1" apfs +3600
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=share
---
web mkdir "d1"
web create "d1/n2" c3
fault "Phone-1" offline
"Phone-1" rename "d1" "Team/d1"
"Phone-1" edit "Team/d1/n2" c8
settle
"#,
    );
}

/// Seed 14331: an edit and a move into a share that may be added to and not
/// changed: the stand-in sent the move first, and Hearth then refused the
/// edit it had planned ("could not send a write it planned"). The edit
/// goes first, while its entry is where the right to update is.
#[test]
fn seed_14331_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 14331
device "Lap" ntfs +19800
mount "Team" trash=yes versions=yes perms=5 at-start=yes kind=share
mount "Club" trash=yes versions=yes perms=5 at-start=yes kind=share
---
web mkdir "d1"
web create "d1/n2" c1
fault "Lap" offline
"Lap" edit "d1/n2" c7
"Lap" rename "d1" "Club/d1"
settle
"#,
    );
}

/// The seventh review's finding 5: the ruling's point 5 where Hearth's
/// file may not be moved aside, built behind a hold by the ruling on seed
/// 21452 ("the version committed on Hearth keeps the name and the local
/// one steps aside ... made on Hearth under that name with what is in it
/// (it needs only CREATE). Where the mount gives no CREATE either, the
/// folder stays on the device"). The edit's last synced path lies in a
/// share that may be added to and not changed; Hearth deleted the folder
/// and holds a file at its name. Before, no behaviour passed.
const REVIEW7_FINDING_5: &str = r#"hearth-sync-scenario 2
seed 76
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=team
mount "S" trash=yes versions=yes perms=5 at-start=yes kind=share
---
web mkdir "S/d"
web create "S/d/f" c1
settle
fault "Desk" offline
"Desk" edit "S/d/f" c9
"Desk" mkdir "n5"
"Desk" rename "S/d/f" "n5/f"
admin mount-move "Team" "n5"
web delete "S/d"
web create "S/d" c2
fault "Desk" online
settle
"#;

#[test]
fn review7_finding_5_the_edits_folder_steps_aside_where_hearths_file_may_not_move() {
    passes_text(REVIEW7_FINDING_5);
    let hearth = hearth_at_the_end(REVIEW7_FINDING_5);
    assert_eq!(hearth.hash_at("S/d").map(String::as_str), Some("c2"));
    assert!(
        hearth
            .entries
            .iter()
            .any(|(p, k)| p.starts_with("S/d (conflict Desk")
                && p.ends_with("/f")
                && k.hash().is_some_and(|h| h == "c9")),
        "{:?}",
        hearth.entries
    );
    // Without the right to create, with Hearth's file at the name and
    // without it: the edit stays, listed `read_only_edit`, for as long as
    // the hold has it (it was listed for one round only once its row
    // had gone with the folder).
    let read_only = REVIEW7_FINDING_5.replace("perms=5", "perms=1");
    for text in [read_only.replace("web create \"S/d\" c2\n", ""), read_only] {
        passes_text(&text);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let end = &t.steps.last().expect("a step").after;
        assert_eq!(
            end.devices["Desk"]
                .listed
                .get(&ListedAt::Device("n5/f".into()))
                .map(String::as_str),
            Some("read_only_edit"),
            "{text}"
        );
        assert!(!end.server.tree.holds("c9"));
    }
}

/// Its companions: the edit held back is reported, and a row in a folder
/// under a conflict copy's name is the edit's only where a file of
/// Hearth's keeps the folder's name.
#[test]
fn review7_finding_5_companion_an_edit_held_or_put_aside_without_cause_is_reported() {
    let sc = Scenario::parse(REVIEW7_FINDING_5).expect("the scenario");
    let unsent = |t: &Trace| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| {
                v.guarantee == Guarantee::I10
                    && v.expected
                        .contains("an unsent edit behind a hold of a mount")
                    && v.path.as_deref() == Some("n5/f")
            })
    };
    let wrong = run(&sc, Mutant::HoldsUnsentEdits);
    assert!(unsent(&wrong), "{}", all_found(&wrong));
    let wrong = last_settled_changed(&sc, |s| {
        let tree = std::sync::Arc::make_mut(&mut s.server.tree);
        tree.entries.remove("S/d");
        tree.ids.remove("S/d");
    });
    assert!(unsent(&wrong), "{}", all_found(&wrong));
}

/// The second companion of the simulator's seed 20988 (the lead: "I6 is
/// untouched: nothing is removed, sent or read as a delete while the root
/// is away"): in the same run, a delete on Hearth carried out at the step
/// that wrote the row, the root away, is reported as before.
#[test]
fn sim_20988_companion_a_delete_sent_while_the_root_is_away_is_reported() {
    use hearth_sync_model::trace::{Condition, Outcome, Request, RequestKind, Write, WriteOp};
    let (mut t, commit) = committed_while_the_root_is_away("c0");
    let (path, id) = t.steps[commit]
        .after
        .server
        .tree
        .ids
        .iter()
        .find(|(p, _)| t.steps[commit].after.server.tree.hash_at(p).is_some())
        .map(|(p, id)| (p.clone(), *id))
        .expect("a file of Hearth's");
    let hash = t.steps[commit]
        .after
        .server
        .tree
        .hash_at(&path)
        .expect("its content")
        .clone();
    t.steps[commit].event = Event::Engine {
        device: "Lap".into(),
        action: EngineAction::Request(Request {
            kind: RequestKind::Write(Write {
                op: WriteOp::DeleteFile,
                path: path.clone(),
                entry: Some(id),
                condition: Some(Condition::Version(hash.clone())),
                before: Some(hash),
                epochs: None,
            }),
            outcome: Outcome::Done,
        }),
    };
    assert!(
        reported(
            &t,
            Guarantee::I6,
            "no delete or move on Hearth while the root is"
        ),
        "{}",
        all_found(&t)
    );
}

/// Seed 16511 of the reading on 58d92bf: an edit and a move into a share
/// that may be added to and not changed, as seed 9796.
#[test]
fn seed_16511_of_the_reading_on_58d92bf_passes() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 16511
device "Lap" ntfs +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=share
mount "Club" trash=yes versions=no perms=5 at-start=yes kind=share
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team (2)/n2" c1
fault "Lap" offline
"Lap" edit "Team (2)/n2" c10
"Lap" rename "Team (2)/n2" "Club/n4"
settle
"#,
    );
}

/// Seed 17438 of the reading on 58d92bf (I10, a checker fault of the
/// second round's point 4): a folder the person made in a read-only
/// share, with a file in it, stays in the share's own folder on the
/// device; the mount then moves onto a folder of the person's and waits.
/// The rule for "a file the person made in a folder Hearth moved into a
/// mount this device does not sync" took the file for one: its folder
/// stands, through the waiting mount's pair, for a place in that mount.
/// It is content of the mount's own folder and waits with it. (Point 4's
/// companions hold as they were: `ruling_holds_point_4_*`.)
#[test]
fn seed_17438_a_file_made_in_a_waiting_mounts_own_folder_waits_with_it() {
    passes_text(
        r#"hearth-sync-scenario 2
seed 17438
device "Lap" fat +19800
mount "Club" trash=yes versions=no perms=1 at-start=yes kind=team
---
web create "Club/n2" c1
"Lap" retype "Club/n2" c10
"Lap" create "Club/n2/n3" c13
fault "Lap" offline
"Lap" mkdir "n4"
"Lap" create "n4/n5" c14
admin mount-move "Club" "n4"
settle
"#,
    );
}

// The lead's rulings of 2026-12-04 on the simulator's seeds 21045, 21031
// and 20837 (docs/model.md, "A mount synced here, moved onto the
// person's folder" and "Mounts by what the device was told").

/// The listings of device `name` at the `n`-th settled point (from 0) of
/// `t`, as (side and path, code).
fn listed_at_settled(t: &Trace, n: usize, name: &str) -> Vec<(ListedAt, String)> {
    t.steps
        .iter()
        .filter(|s| matches!(s.event, Event::Settled))
        .nth(n)
        .and_then(|s| s.after.devices.get(name))
        .map(|d| {
            d.listed
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .expect("the device at that settled point")
}

/// Hearth's tree and the disk of device `name` at the `n`-th settled
/// point (from 0) of `t`.
fn trees_at_settled<'a>(t: &'a Trace, n: usize, name: &str) -> (&'a PathTree, &'a PathTree) {
    let s = t
        .steps
        .iter()
        .filter(|s| matches!(s.event, Event::Settled))
        .nth(n)
        .expect("that settled point");
    (
        &s.after.server.tree,
        &s.after.devices.get(name).expect("the device").tree,
    )
}

/// Seed 21045, case (b) of the lead's ruling: a mount this device syncs
/// at its place, which Hearth then moves to a place the person's folder
/// holds.
const SEED_21045_CASE_B: &str = r#"hearth-sync-scenario 2
seed 21045
device "Lap" ext4 +0
mount "Team (2)" trash=yes versions=yes perms=31 at-start=yes kind=team
---
web create "Team (2)/a" c1
settle
fault "Lap" offline
"Lap" mkdir "p2"
"Lap" create "p2/f6.txt" c2
admin mount-move "Team (2)" "p2"
fault "Lap" online
settle
web create "p2/b" c3
"Lap" create "Team (2)/c" c4
"Lap" edit "Team (2)/a" c5
settle
"Lap" rename "p2" "mine"
settle
"#;

/// "the person's folder stays untouched, listed `mount_place_taken`,
/// nothing of it sent or merged; the share's folder keeps its old place
/// on the device, listed `other_name` with Hearth's place, and its content
/// syncs both ways by identity through that pair (a web create p2/b
/// comes down to "Team (2)/b"; a device create "Team (2)/c" goes up into
/// the share at p2/c under the share's rights; an edit goes to its
/// entry). It ends when the place is free: the folder moves, the
/// listings go."
#[test]
fn seed_21045_case_b_a_synced_mount_moved_onto_the_persons_folder_syncs_through_the_pair() {
    let t = run(
        &Scenario::parse(SEED_21045_CASE_B).expect("the scenario"),
        Mutant::None,
    );
    let pair = vec![
        (
            ListedAt::Device("Team (2)".to_string()),
            "other_name:p2".to_string(),
        ),
        (
            ListedAt::Device("p2".to_string()),
            "mount_place_taken".to_string(),
        ),
        (
            ListedAt::Hearth("p2".to_string()),
            "mount_place_taken".to_string(),
        ),
    ];
    assert_eq!(listed_at_settled(&t, 1, "Lap"), pair);
    assert_eq!(listed_at_settled(&t, 2, "Lap"), pair);
    let (hearth, lap) = trees_at_settled(&t, 2, "Lap");
    assert_eq!(hearth.hash_at("p2/a").map(String::as_str), Some("c5"));
    assert_eq!(hearth.hash_at("p2/c").map(String::as_str), Some("c4"));
    assert_eq!(lap.hash_at("Team (2)/b").map(String::as_str), Some("c3"));
    // Nothing of the person's folder is in the share, nothing of the
    // share in the person's folder.
    assert!(!hearth.holds("c2"), "{:?}", hearth.entries);
    assert_eq!(
        lap.entries
            .keys()
            .filter(|p| p.starts_with("p2/"))
            .collect::<Vec<_>>(),
        vec!["p2/f6.txt"]
    );
    // The place freed: the share's folder moves there, the person's goes
    // up under its new name, and nothing is listed.
    assert_eq!(listed_at_settled(&t, 3, "Lap"), vec![]);
    let (hearth, lap) = trees_at_settled(&t, 3, "Lap");
    assert_eq!(hearth.entries, lap.entries);
    assert_eq!(
        hearth.hash_at("mine/f6.txt").map(String::as_str),
        Some("c2")
    );
    assert_eq!(lap.hash_at("p2/b").map(String::as_str), Some("c3"));
    passes_text(SEED_21045_CASE_B);
}

/// Its companions, both ways: "a device that freezes the share in case
/// (b) for good is refused as content owed; one that merges the person's
/// p2 into the share is refused".
#[test]
fn seed_21045_companion_a_frozen_share_and_a_merged_folder_are_reported() {
    let sc = Scenario::parse(SEED_21045_CASE_B).expect("the scenario");
    let frozen = run(&sc, Mutant::HoldsUnsentEdits);
    for owed in ["Team (2)/a", "Team (2)/c", "p2/b"] {
        assert!(
            check_trace(&frozen, &CheckConfig::plan_defaults())
                .iter()
                .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some(owed)),
            "{owed}: {}",
            all_found(&frozen)
        );
    }
    let merged = run(&sc, Mutant::MergesFolderIntoArrivingMount);
    assert!(
        reported(
            &merged,
            Guarantee::I3,
            "nothing in a folder that takes a mount's place uploaded or written into the mount"
        ),
        "{}",
        all_found(&merged)
    );
    // And the listings alone excuse no difference in the share: the web's
    // file left on Hearth only, with the pair listed, is content owed.
    let wrong = settled_changed(&sc, 2, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        lap.tree = edited(&lap.tree, |t| {
            t.entries.remove("Team (2)/b");
        });
    });
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("p2/b")),
        "{}",
        all_found(&wrong)
    );
}

/// Seed 21031, the companion scene (R10: "If Hearth later has another
/// item that wants the old name in that folder, that one is the name
/// clash and waits"): while the share waits at its old place `Team`,
/// another device makes a home folder `Team` with a file.
const SEED_21031: &str = r#"hearth-sync-scenario 2
seed 21031
device "Lap" ext4 +0
device "Desk" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/a" c1
settle
fault "Lap" offline
"Lap" mkdir "p2"
"Lap" create "p2/mine" c2
admin mount-move "Team" "p2"
fault "Lap" online
settle
"Desk" mkdir "Team"
"Desk" create "Team/h" c3
settle
"Lap" rename "p2" "kept"
settle
"#;

/// "home's Team is listed `name_clash`, it and everything below wait on
/// Hearth and are not brought down, covered by that one listing; the
/// share's folder does not step aside and nothing is merged into it.
/// When the share's folder moves to its place, home's Team comes down."
#[test]
fn seed_21031_a_home_folder_at_the_waiting_shares_old_name_is_the_name_clash() {
    let t = run(
        &Scenario::parse(SEED_21031).expect("the scenario"),
        Mutant::None,
    );
    let listed = listed_at_settled(&t, 2, "Lap");
    assert!(
        listed.contains(&(
            ListedAt::Hearth("Team".to_string()),
            "name_clash".to_string()
        )),
        "{listed:?}"
    );
    assert_eq!(listed.len(), 4, "{listed:?}");
    let (hearth, lap) = trees_at_settled(&t, 2, "Lap");
    assert_eq!(hearth.hash_at("Team/h").map(String::as_str), Some("c3"));
    assert_eq!(lap.hash_at("Team/a").map(String::as_str), Some("c1"));
    assert_eq!(lap.get("Team/h"), None);
    assert_eq!(listed_at_settled(&t, 3, "Lap"), vec![]);
    let (hearth, lap) = trees_at_settled(&t, 3, "Lap");
    assert_eq!(hearth.entries, lap.entries);
    assert_eq!(lap.hash_at("Team/h").map(String::as_str), Some("c3"));
    assert_eq!(lap.hash_at("p2/a").map(String::as_str), Some("c1"));
    passes_text(SEED_21031);
}

/// Its companions: home's folder waiting unlisted is reported, and so is
/// its file merged into the share's folder on the disk.
#[test]
fn seed_21031_companion_an_unlisted_wait_and_a_merge_are_reported() {
    let sc = Scenario::parse(SEED_21031).expect("the scenario");
    let unlisted = settled_changed(&sc, 2, |s| {
        s.devices
            .get_mut("Lap")
            .expect("the device")
            .listed
            .remove(&ListedAt::Hearth("Team".to_string()));
    });
    assert!(
        check_trace(&unlisted, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("Team/h")),
        "{}",
        all_found(&unlisted)
    );
    let merged = settled_changed(&sc, 2, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        lap.tree = edited(&lap.tree, |t| {
            t.entries.insert(
                "Team/h".into(),
                Kind::File {
                    hash: "c3".into(),
                    mtime: 0,
                },
            );
        });
    });
    assert!(
        check_trace(&merged, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.path.as_deref() == Some("Team/h")),
        "{}",
        all_found(&merged)
    );
}

/// Seed 20837 as the simulator shrank it (the ruling of 2026-12-02, point
/// 2: what the person puts at the place of a mount whose folder they
/// removed, "a file or a folder, full or empty, is theirs: listed
/// `mount_place_taken`"; the mount is listed `mount_root_missing`).
const SEED_20837: &str = r#"hearth-sync-scenario 2
seed 20837
device "Phone-1" ext4 +0
device "Desk" ext4 +0
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=share
---
web create "f5.txt" c5
"Phone-1" create "Team/f6.txt" c6
"Phone-1" copy "f5.txt" "Team/f7.txt"
fault "Desk" offline
"Desk" delete "Team"
"Desk" mkdir "Team"
settle
"#;

/// The lead's scene of a device never told that the share was away: it
/// was offline across the leave and the return. "by what it was told, a
/// present mount's folder was removed and a folder made there, so the
/// 2026-12-02 point 2 result (`mount_root_missing` on the mount,
/// `mount_place_taken` on the person's folder) is right for it. Judge by
/// what the device was told (the mounts answers it received), not
/// Hearth's history."
const SEED_20837_NEVER_TOLD: &str = r#"hearth-sync-scenario 2
seed 20837
device "Desk" ext4 +0
mount "Team" trash=yes versions=no perms=5 at-start=yes kind=share
---
web create "Team/f6.txt" c6
settle
fault "Desk" offline
admin share-leave "Team"
"Desk" delete "Team"
"Desk" mkdir "Team"
"Desk" create "Team/f8.txt" c7
admin share-arrive "Team"
fault "Desk" online
settle
"#;

/// "Its twin where the device IS told (a settle after the leave,
/// `MountGone` listed, then delete/mkdir/create, then the return):
/// `mount_place_taken` on the person's folder only, nothing of it into the
/// share, the share waits whole."
const SEED_20837_TOLD: &str = r#"hearth-sync-scenario 2
seed 20837
device "Desk" ext4 +0
mount "Team" trash=yes versions=no perms=5 at-start=yes kind=share
---
web create "Team/f6.txt" c6
settle
admin share-leave "Team"
settle
fault "Desk" offline
"Desk" delete "Team"
"Desk" mkdir "Team"
"Desk" create "Team/f8.txt" c7
admin share-arrive "Team"
fault "Desk" online
settle
"#;

/// The mount's and the person's folder's listings on `Desk` at the end
/// of the run of `text`.
fn team_listings(text: &str) -> (Option<String>, Option<String>) {
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let desk = t
        .steps
        .last()
        .and_then(|s| s.after.devices.get("Desk"))
        .expect("the device");
    (
        desk.listed
            .get(&ListedAt::Hearth("Team".to_string()))
            .cloned(),
        desk.listed
            .get(&ListedAt::Device("Team".to_string()))
            .cloned(),
    )
}

#[test]
fn seed_20837_a_mount_is_judged_by_what_the_device_was_told() {
    let missing = (
        Some("mount_root_missing".to_string()),
        Some("mount_place_taken".to_string()),
    );
    let waits = (
        Some("mount_place_taken".to_string()),
        Some("mount_place_taken".to_string()),
    );
    // Never told, the folder made again full or empty: the person's.
    let empty = SEED_20837_NEVER_TOLD.replace("\"Desk\" create \"Team/f8.txt\" c7\n", "");
    for text in [SEED_20837, SEED_20837_NEVER_TOLD, empty.as_str()] {
        assert_eq!(team_listings(text), missing, "{text}");
        passes_text(text);
    }
    // Told: the return is a plain arrival at a taken place, and an empty
    // folder there is the mount's ("The empty-folder-is-the-mount's rule
    // is only for a mount that arrives or moves to a place").
    assert_eq!(team_listings(SEED_20837_TOLD), waits);
    passes_text(SEED_20837_TOLD);
    let empty = SEED_20837_TOLD.replace("\"Desk\" create \"Team/f8.txt\" c7\n", "");
    assert_eq!(team_listings(&empty), (None, None));
    assert_eq!(
        hearth_at_the_end(&empty)
            .hash_at("Team/f6.txt")
            .map(String::as_str),
        Some("c6")
    );
    passes_text(&empty);
    // "a folder the person makes at a LEFT share's place while the share
    // is away ..., seen by the device before any return, is an ordinary
    // folder of home: it goes up into home, nothing listed."
    let seen = SEED_20837_TOLD
        .replace("fault \"Desk\" offline\n", "")
        .replace("fault \"Desk\" online\n", "")
        .replace(
            "admin share-arrive \"Team\"\n",
            "settle\nadmin share-arrive \"Team\"\n",
        );
    assert_eq!(team_listings(&seen), (None, None));
    let end = hearth_at_the_end(&seen);
    assert_eq!(end.hash_at("Team/f8.txt").map(String::as_str), Some("c7"));
    assert_eq!(
        end.hash_at("Team (2)/f6.txt").map(String::as_str),
        Some("c6")
    );
    passes_text(&seen);
}

/// Its companions: each device listed as the other would be is reported
/// (the told device's listing on the never-told one, and the other way),
/// and so is the person's folder sent into the share.
#[test]
fn seed_20837_companion_the_other_devices_listing_is_untrue() {
    for (text, code) in [
        (SEED_20837_NEVER_TOLD, "mount_place_taken"),
        (SEED_20837_TOLD, "mount_root_missing"),
    ] {
        let sc = Scenario::parse(text).expect("the scenario");
        let wrong = last_settled_changed(&sc, |s| {
            s.devices
                .get_mut("Desk")
                .expect("the device")
                .listed
                .insert(ListedAt::Hearth("Team".to_string()), code.to_string());
        });
        assert!(
            check_trace(&wrong, &CheckConfig::plan_defaults())
                .iter()
                .any(|v| v.guarantee == Guarantee::I10 && v.path.as_deref() == Some("Team")),
            "{code}: {}",
            all_found(&wrong)
        );
        let merged = run(&sc, Mutant::MergesFolderIntoArrivingMount);
        assert!(
            !check_trace(&merged, &CheckConfig::plan_defaults()).is_empty(),
            "{text}"
        );
    }
}

/// Seed 113's scene with the device told that the share left (a settled
/// point while it is away): the returning mount's version may stay once
/// beside the edit made in the folder it had left (R6, R5), and a second
/// file of it is reported. (In `seed_113_companion_a_second_copy_is_reported`
/// the device is never told, the edit is sent as one, and no file of the
/// replaced content may stay.)
#[test]
fn seed_113_told_the_returning_mounts_version_may_stay_once() {
    let ops = "web create \"Team/n2\" c1\n\
         fault \"Desk\" offline\n\
         \"Desk\" edit \"Team/n2\" c8\n\
         admin share-leave \"Team\"\n\
         fault \"Desk\" online\n\
         settle\n\
         admin share-arrive \"Team\"\n\
         settle";
    let header = "device \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes";
    assert_eq!(violations(&scenario(header, ops)), vec![]);
    extra_copy_is_reported(header, ops, "c1");
}

/// The lead's ruling of 2026-12-04: "the person deletes a PRESENT share's
/// folder (`mount_root_missing`, the durable hold); the share then leaves
/// and the device is told; the share arrives again. The hold ended with
/// the mount: the return is an arrival, the folder is made again and
/// synced (E49 if the person's item stands there). Only a device never
/// told of the leave keeps the hold."
const REMOVED_ROOT_THEN_LEFT: &str = r#"hearth-sync-scenario 2
seed 7
device "Desk" ext4 +0
mount "Team" trash=yes versions=no perms=31 at-start=yes kind=share
---
web create "Team/f6.txt" c6
settle
"Desk" delete "Team"
settle
admin share-leave "Team"
settle
admin share-arrive "Team"
settle
"#;

#[test]
fn ruling_a_removed_roots_hold_ends_when_the_device_is_told_the_mount_left() {
    let t = run(
        &Scenario::parse(REMOVED_ROOT_THEN_LEFT).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(
        listed_at_settled(&t, 1, "Desk"),
        vec![(
            ListedAt::Hearth("Team".to_string()),
            "mount_root_missing".to_string()
        )]
    );
    assert_eq!(listed_at_settled(&t, 3, "Desk"), vec![]);
    let (hearth, desk) = trees_at_settled(&t, 3, "Desk");
    assert_eq!(desk.hash_at("Team/f6.txt").map(String::as_str), Some("c6"));
    assert_eq!(hearth.entries, desk.entries);
    passes_text(REMOVED_ROOT_THEN_LEFT);
    // Never told (offline across the leave and the return): the hold
    // stays.
    let untold = REMOVED_ROOT_THEN_LEFT.replace(
        "admin share-leave \"Team\"\nsettle\n",
        "fault \"Desk\" offline\nadmin share-leave \"Team\"\n",
    ) + "fault \"Desk\" online\nsettle\n";
    let t = run(
        &Scenario::parse(&untold).expect("the scenario"),
        Mutant::None,
    );
    let end = t.steps.last().expect("a step");
    let desk = end.after.devices.get("Desk").expect("the device");
    assert_eq!(
        desk.listed
            .get(&ListedAt::Hearth("Team".to_string()))
            .map(String::as_str),
        Some("mount_root_missing")
    );
    assert_eq!(desk.tree.get("Team"), None);
    passes_text(&untold);
}

/// Its companion: the told device that keeps the hold after the return
/// (the mount still listed, its folder not made again) is reported.
#[test]
fn ruling_companion_a_hold_kept_after_a_told_leave_is_reported() {
    let sc = Scenario::parse(REMOVED_ROOT_THEN_LEFT).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        let desk = s.devices.get_mut("Desk").expect("the device");
        desk.tree = edited(&desk.tree, |t| {
            t.entries.remove("Team/f6.txt");
            t.entries.remove("Team");
        });
        desk.listed.insert(
            ListedAt::Hearth("Team".to_string()),
            "mount_root_missing".to_string(),
        );
    });
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("Team")
                && v.found.contains("mount_root_missing")),
        "{}",
        all_found(&wrong)
    );
}

// The lead's rule on named pause crossings (2026-12-04; docs/model.md,
// "Named pause crossings").

/// A share `Team` with the folders `a`, `b`, `c` and `rest` of so many
/// files, and home's `M` of sixty; the web deletes `Team/a`, `Team/b`,
/// `M` and `Team/c` in turn, each seen by device `A`, confirmed where it
/// pauses, and settled.
fn pause_scene(a: usize, b: usize, c: usize, rest: usize) -> Scenario {
    let mut ops = String::from(
        "web mkdir \"M\"\nweb mkdir \"Team/a\"\nweb mkdir \"Team/b\"\nweb mkdir \"Team/c\"\nweb mkdir \"Team/rest\"\n",
    );
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"M/f{i}\" m{i}");
    }
    for (folder, n) in [("a", a), ("b", b), ("c", c), ("rest", rest)] {
        for i in 0..n {
            let _ = writeln!(ops, "web create \"Team/{folder}/f{i}\" {folder}{i}");
        }
    }
    ops.push_str("settle\n");
    for gone in ["Team/a", "Team/b", "M", "Team/c"] {
        let _ = writeln!(ops, "web delete \"{gone}\"\nconfirm \"A\"\nsettle");
    }
    scenario(
        "device \"A\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
        &ops,
    )
}

/// The lead's first scene: "home has M with 60 files, share Team 100; web
/// deletes 40 in Team (under thresholds, no pause); web deletes M: pause
/// due for home only; confirmed; web deletes 20 more in Team." The count
/// of `Team` ran on through home's confirmation: the last twenty take it
/// to sixty, and a second pause is due.
#[test]
fn pause_crossings_a_count_under_the_thresholds_runs_on_through_anothers_confirmation() {
    let sc = pause_scene(0, 40, 20, 40);
    let t = run(&sc, Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "A"), 2, "{}", all_found(&t));
    // The one-pause behaviour: the pause for home names the share too,
    // its confirmation restarts the share's forty, and the last twenty
    // go unasked. Both are findings: the named crossing under the
    // thresholds, and the removal that only passes by the restart.
    let wrong = run(&sc, Mutant::NamesEveryCount);
    assert_eq!(mass_pauses(&wrong, "A"), 1, "{}", all_found(&wrong));
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::MassChange
                && v.path.as_deref() == Some("Team")
                && v.found.contains("under the thresholds")),
        "{}",
        all_found(&wrong)
    );
    assert!(unasked_burst(&wrong), "{}", all_found(&wrong));
}

/// The sharper scene: "Team 200 files, home's M 60; the web deletes 60 in
/// Team (pause, confirmed), 30 more (no pause due), M (pause for home,
/// confirmed), 30 more in Team. Right: three pauses ... A device that
/// names the share in the second pause ..., is confirmed, and then
/// removes the last 30 unasked ...: must be refused. A count restarts
/// only by a confirmation the device took for that (mount, side) when it
/// was truly over."
#[test]
fn pause_crossings_a_count_once_confirmed_is_not_named_again_under_the_thresholds() {
    let sc = pause_scene(60, 30, 30, 80);
    let t = run(&sc, Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "A"), 3, "{}", all_found(&t));
    let wrong = run(&sc, Mutant::NamesEveryCount);
    assert_eq!(mass_pauses(&wrong, "A"), 2, "{}", all_found(&wrong));
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::MassChange
                && v.path.as_deref() == Some("Team")
                && v.found.contains("under the thresholds")),
        "{}",
        all_found(&wrong)
    );
    assert!(unasked_burst(&wrong), "{}", all_found(&wrong));
}

/// The rule's other side: a trace that gives no crossings is read by the
/// model's own counts as before, and the right run passes with its
/// crossings taken away.
#[test]
fn pause_crossings_companion_without_named_crossings_the_counts_decide() {
    // (The first scene, the smaller of the two.)
    for sc in [pause_scene(0, 40, 20, 40)] {
        let mut t = run(&sc, Mutant::None);
        for step in &mut t.steps {
            for d in step.after.devices.values_mut() {
                d.pause_crossings = None;
            }
        }
        assert_eq!(
            check_trace(&t, &CheckConfig::plan_defaults()),
            vec![],
            "{}",
            all_found(&t)
        );
        // And the wrong run without them: the unasked removals are still
        // found (the counts that were not over ran on).
        let mut wrong = run(&sc, Mutant::NamesEveryCount);
        for step in &mut wrong.steps {
            for d in step.after.devices.values_mut() {
                d.pause_crossings = None;
            }
        }
        assert!(unasked_burst(&wrong), "{}", all_found(&wrong));
    }
}

// The simulator's seed 21581 (2026-12-05): an I1 the settled outcome
// reported for a content its own person's program had written over.

/// A scene of seed 21581's shape: the phone's person edits `f5.txt`
/// offline while the web edits it, and a program is set to write into
/// the phone's first file moved to a temporary name.
const SEED_21581: &str = r#"hearth-sync-scenario 2
seed 21581
device "Phone-1" ntfs +46800
---
web create "f5.txt" c2
settle
fault "Phone-1" offline
web edit "f5.txt" c4
"Phone-1" edit "f5.txt" c5
fault "Phone-1" edit-after-rename 1 c11
fault "Phone-1" online
settle
"#;

/// `tree` with every file of content `from` holding `to`.
fn rehashed(tree: &Shared, from: &str, to: &str) -> Shared {
    edited(tree, |t| {
        for kind in t.entries.values_mut() {
            if let Kind::File { hash, .. } = kind
                && hash == from
            {
                *hash = to.into();
            }
        }
    })
}

/// `s` with every file of content `from`, in every tree, holding `to`.
fn snapshot_rehashed(s: &Snapshot, from: &str, to: &str) -> Snapshot {
    let mut s = s.clone();
    s.server.tree = rehashed(&s.server.tree, from, to);
    for d in s.devices.values_mut() {
        d.tree = rehashed(&d.tree, from, to);
        d.synced = rehashed(&d.synced, from, to);
        d.remote_view = rehashed(&d.remote_view, from, to);
        d.local_view = rehashed(&d.local_view, from, to);
    }
    s
}

/// The event `e`, an upload among them sending the content `to`.
fn upload_rehashed(e: &Event, to: &str) -> Event {
    match e {
        Event::Engine {
            device,
            action: EngineAction::Request(r),
        } => {
            let mut r = r.clone();
            if let hearth_sync_model::trace::RequestKind::Upload { hash, .. } = &mut r.kind {
                *hash = to.into();
            }
            Event::Engine {
                device: device.clone(),
                action: EngineAction::Request(r),
            }
        }
        other => other.clone(),
    }
}

/// The run of `SEED_21581` as the engine made it on the simulator (the
/// stand-in takes for that fault only a file whose content Hearth holds,
/// so its own run never loses a content this way). The engine moves the
/// person's file `c5` to its temporary name to make the conflict copy,
/// and there the program writes `written` over it; Hearth's `c4` comes
/// to the name, the copy holds the program's content and goes up. Built
/// from the stand-in's right run: the steps of the copy in the engine's
/// order, and `c5` replaced by `written` from the write on.
fn seed_21581_as_the_engine_ran_it(written: &str) -> Trace {
    let t = run(
        &Scenario::parse(SEED_21581).expect("the scenario"),
        Mutant::None,
    );
    let copy_made = |s: &hearth_sync_model::trace::Step| {
        s.after.devices["Phone-1"]
            .tree
            .entries
            .keys()
            .any(|p| p.contains("(conflict"))
    };
    let disk_step = t.steps.iter().position(copy_made).expect("the copy's step");
    let upload = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Engine { action: EngineAction::Request(r), .. }
                if matches!(r.kind, hearth_sync_model::trace::RequestKind::Upload { .. }))
        })
        .expect("the copy's upload");
    let copy = t.steps[disk_step].after.devices["Phone-1"]
        .tree
        .entries
        .keys()
        .find(|p| p.contains("(conflict"))
        .cloned()
        .expect("the copy");
    let fix = |s: &Snapshot| snapshot_rehashed(s, "c5", written);
    let fix_event = |e: &Event| upload_rehashed(e, written);
    let mut steps: Vec<hearth_sync_model::trace::Step> = t.steps[..upload].to_vec();
    let base = steps.last().expect("a step").after.clone();
    // The download (it changes nothing the snapshot shows).
    let mut download = t.steps[disk_step - 1].clone();
    download.after = base.clone();
    steps.push(download);
    // The move to the temporary name with the program's write, and
    // Hearth's content put at the name.
    let mut moved = t.steps[disk_step].clone();
    moved.after = base.clone();
    {
        let d = moved.after.devices.get_mut("Phone-1").expect("the device");
        let hearths = t.steps[disk_step].after.devices["Phone-1"].tree.entries["f5.txt"].clone();
        d.tree = edited(&d.tree, |tree| {
            tree.entries.insert("f5.txt".into(), hearths);
        });
        d.temporary.insert(written.into());
    }
    steps.push(moved);
    // The copy made from the temporary name.
    let mut made = t.steps[disk_step].clone();
    made.after = base;
    made.after
        .devices
        .get_mut("Phone-1")
        .expect("the device")
        .tree = rehashed(
        &t.steps[disk_step].after.devices["Phone-1"].tree,
        "c5",
        written,
    );
    assert!(
        made.after.devices["Phone-1"]
            .tree
            .entries
            .contains_key(&copy)
    );
    steps.push(made);
    // Its upload and write, then the rest of the run.
    for step in &t.steps[upload..disk_step - 1] {
        let mut step = step.clone();
        step.event = fix_event(&step.event);
        let mut after = fix(&step.after);
        after.devices.get_mut("Phone-1").expect("the device").tree =
            steps.last().expect("a step").after.devices["Phone-1"]
                .tree
                .clone();
        step.after = after;
        steps.push(step);
    }
    for step in &t.steps[disk_step + 1..] {
        let mut step = step.clone();
        step.event = fix_event(&step.event);
        step.after = fix(&step.after);
        steps.push(step);
    }
    Trace { steps, ..t }
}

/// The content a program wrote over under a file's temporary name is
/// replaced by its person, as by an edit: the settled outcome does not
/// look for it (before, it reported `c5` as lost at the settled point,
/// where the step's own I1 rule had rightly let it go).
#[test]
fn sim_21581_a_content_a_program_wrote_over_is_not_looked_for() {
    let t = seed_21581_as_the_engine_ran_it("c11");
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: where the copy holds a content no program was set to
/// write, the person's `c5` was lost by the engine, and I1 says so.
#[test]
fn sim_21581_companion_a_content_lost_without_the_programs_write_is_reported() {
    let t = seed_21581_as_the_engine_ran_it("c12");
    assert!(
        reported(&t, Guarantee::I1, "content c5"),
        "{}",
        all_found(&t)
    );
}

/// The lead, closing the exception of the rule on named crossings: where
/// an outside event came between the pause and the end of its approval,
/// "a count restarts only by a confirmation the device took for a
/// (mount, side) that was truly over". The first scene of
/// `pause_scene` with a web act between home's pause and its
/// confirmation: the right run still asks twice; the device that named
/// the share's forty in home's pause no longer has them restarted for
/// the outside event's sake, and its last twenty are unasked removals.
/// And "a device asked again with the count it had: 10 removed before
/// the first pause, 43 to come, named 53: that is right behaviour and
/// must pass".
#[test]
fn pause_crossings_an_outside_event_restarts_nothing_that_was_not_over() {
    let mut ops = String::from(
        "web mkdir \"M\"\nweb mkdir \"Team/b\"\nweb mkdir \"Team/c\"\nweb mkdir \"Team/rest\"\n",
    );
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"M/f{i}\" m{i}");
    }
    for (folder, n) in [("b", 40), ("c", 20), ("rest", 40)] {
        for i in 0..n {
            let _ = writeln!(ops, "web create \"Team/{folder}/f{i}\" {folder}{i}");
        }
    }
    ops.push_str(
        "settle\nweb delete \"Team/b\"\nconfirm \"A\"\nsettle\n\
         web delete \"M\"\nfault \"A\" offline\nfault \"A\" online\nfault \"A\" offline\n\
         web create \"other\" x1\nfault \"A\" online\nconfirm \"A\"\nsettle\n\
         web delete \"Team/c\"\nconfirm \"A\"\nsettle\n",
    );
    let sc = scenario(
        "device \"A\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
        &ops,
    );
    let t = run(&sc, Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "A"), 2, "{}", all_found(&t));
    let wrong = run(&sc, Mutant::NamesEveryCount);
    assert_eq!(mass_pauses(&wrong, "A"), 1, "{}", all_found(&wrong));
    assert!(unasked_burst(&wrong), "{}", all_found(&wrong));

    // Ten removed unasked, forty-three to come: the pause names the
    // fifty-three, an outside event comes, the confirmation is taken,
    // and the count restarts: seven more go unasked afterwards.
    let mut ops = String::from("web mkdir \"a\"\nweb mkdir \"b\"\nweb mkdir \"c\"\n");
    for (folder, n) in [("a", 10), ("b", 43), ("c", 7)] {
        for i in 0..n {
            let _ = writeln!(ops, "web create \"{folder}/f{i}\" {folder}{i}");
        }
    }
    ops.push_str(
        "settle\nweb delete \"a\"\nsettle\n\
         web delete \"b\"\nfault \"A\" offline\nfault \"A\" online\nfault \"A\" offline\n\
         web create \"other\" x1\nfault \"A\" online\nconfirm \"A\"\nsettle\n\
         web delete \"c\"\nsettle\n",
    );
    let sc = scenario("device \"A\" ext4 +0", &ops);
    let t = run(&sc, Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    assert_eq!(mass_pauses(&t, "A"), 1, "{}", all_found(&t));
}

// The simulator's race scenes `local-move-mount-*` (2026-12-05): I7
// reported for a share's files after the person deleted the share's
// folder at its old place.

/// Hearth moves the share `Team` to `Crew`; the person deletes the
/// share's folder, still at its old place on the disk.
const MOUNT_MOVED_THEN_ITS_FOLDER_DELETED: &str = r#"hearth-sync-scenario 2
seed 1
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=yes kind=share
---
web create "Team/plan.txt" c1
web create "Team/theirs.txt" c2
settle
fault "Lap" offline
admin mount-move "Team" "Crew"
"Lap" delete "Team"
fault "Lap" online
settle
"#;

/// The stand-in's run of that scene as the engine made it on the
/// simulator: the engine takes Hearth's move into its synced tree (the
/// rows of `Team` stand at `Crew`) a step before it would move the
/// folder, and the person's delete falls in between. From the mount's
/// move to the stand-in's own next commit the device's synced rows
/// stand at `Crew`.
fn folder_deleted_after_the_rows_moved() -> Trace {
    let mut t = run(
        &Scenario::parse(MOUNT_MOVED_THEN_ITS_FOLDER_DELETED).expect("the scenario"),
        Mutant::None,
    );
    let moved = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Admin(_)))
        .expect("the mount's move");
    let rows_moved = |tree: &Shared| {
        edited(tree, |tree| {
            let old = std::mem::take(&mut tree.entries);
            tree.entries = old
                .into_iter()
                .map(|(p, k)| (p.replacen("Team", "Crew", 1), k))
                .collect();
            let old = std::mem::take(&mut tree.ids);
            tree.ids = old
                .into_iter()
                .map(|(p, id)| (p.replacen("Team", "Crew", 1), id))
                .collect();
        })
    };
    let mut commit = t.steps[moved].clone();
    commit.event = Event::Engine {
        device: "Lap".into(),
        action: EngineAction::Note("commit".into()),
    };
    t.steps.insert(moved + 1, commit);
    for step in &mut t.steps[moved + 1..] {
        let lap = step.after.devices.get_mut("Lap").expect("the device");
        if !lap.synced.entries.contains_key("Team") {
            break;
        }
        lap.synced = rows_moved(&lap.synced);
    }
    t
}

/// "By the 2026-12-02 ruling a person's delete of a mount's folder is
/// never sent: `mount_root_missing`, the share's files stay on Hearth."
/// The folder is the mount's also while the device's synced rows of the
/// mount stand at Hearth's new place and the folder at the old one: its
/// delete retires nothing of the share (before: the files read as
/// deleted by the person, and I7 reported them on Hearth).
#[test]
fn race_a_moved_mounts_folder_deleted_at_its_old_place_retires_nothing() {
    let t = folder_deleted_after_the_rows_moved();
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: a file of the person's own in that folder, never sent,
/// leaves with their delete as before; on Hearth afterwards it is
/// reported.
#[test]
fn race_companion_the_persons_own_file_in_that_folder_is_deleted_with_it() {
    let text = MOUNT_MOVED_THEN_ITS_FOLDER_DELETED.replace(
        "\"Lap\" delete \"Team\"\n",
        "\"Lap\" create \"Team/mine.txt\" c9\n\"Lap\" delete \"Team\"\n",
    );
    let sc = Scenario::parse(&text).expect("the scenario");
    assert_eq!(violations(&sc), vec![]);
    let wrong = last_settled_changed(&sc, |s| {
        s.server.tree = edited(&s.server.tree, |t| {
            t.entries.insert(
                "Crew/mine.txt".into(),
                Kind::File {
                    hash: "c9".into(),
                    mtime: 0,
                },
            );
            t.ids.insert("Crew/mine.txt".into(), 9_000);
        });
    });
    assert!(
        reported(&wrong, Guarantee::I7, "content c9 gone"),
        "{}",
        all_found(&wrong)
    );
}

/// The simulator's seed 21463, its shape: the engine moves a synced file
/// to its temporary name to follow Hearth's rename of it, and there the
/// person's program writes `c7` over `c4`, which Hearth's entry still
/// holds. The write is an edit of `c4`: sent as one, `c4` goes to the
/// entry's versions, and the settled outcome does not look for it (it
/// did: `replaced_by_program` took a synced content for one retired
/// before). Built from the stand-in's run of the same scene with the
/// person's own edit after the move: that edit's step taken out, the
/// fault set before the move, and the move shown as the engine makes it.
fn seed_21463_as_the_engine_ran_it(written: &str) -> Trace {
    let text = "hearth-sync-scenario 2\nseed 21463\ndevice \"Lap\" ext4 +0\n---\n\
                web create \"f7.txt\" c4\nsettle\nfault \"Lap\" offline\n\
                web rename \"f7.txt\" \"F7.TXT\"\nfault \"Lap\" online\n\
                \"Lap\" edit \"F7.TXT\" c7\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let edit = t
        .steps
        .iter()
        .position(|s| matches!(&s.event, Event::Person { side, .. } if *side != hearth_sync_model::scenario::Side::Web)
            && s.after.devices["Lap"].tree.hash_at("F7.TXT").is_some_and(|h| h == "c7"))
        .expect("the person's edit");
    let moved = edit - 1;
    assert!(
        t.steps[moved].after.devices["Lap"]
            .tree
            .entries
            .contains_key("F7.TXT")
    );
    let mut steps: Vec<hearth_sync_model::trace::Step> = t.steps[..moved].to_vec();
    let mut fault = steps.last().expect("a step").clone();
    fault.event = Event::Fault {
        device: "Lap".into(),
        fault: hearth_sync_model::scenario::FaultOp::EditAfterRename(1, written.into()),
    };
    steps.push(fault);
    // The move to the temporary name, with the program's write.
    let mut away = t.steps[moved].clone();
    {
        let lap = away.after.devices.get_mut("Lap").expect("the device");
        lap.tree = edited(&lap.tree, |tree| {
            tree.entries.remove("F7.TXT");
        });
        lap.temporary.insert(written.into());
    }
    steps.push(away);
    // The file at its new name, holding what the program wrote.
    let mut back = t.steps[moved].clone();
    back.after.devices.get_mut("Lap").expect("the device").tree =
        rehashed(&t.steps[edit].after.devices["Lap"].tree, "c7", written);
    steps.push(back);
    for step in &t.steps[edit + 1..] {
        let mut step = step.clone();
        step.event = upload_rehashed(&step.event, written);
        step.after = snapshot_rehashed(&step.after, "c7", written);
        steps.push(step);
    }
    Trace { steps, ..t }
}

#[test]
fn sim_21463_a_synced_content_a_program_wrote_over_is_an_edit_of_it() {
    let t = seed_21463_as_the_engine_ran_it("c7");
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: the same steps where no program was set to write that
/// content: the engine put a content nobody made into the person's file,
/// and that is reported.
#[test]
fn sim_21463_companion_a_content_nobody_wrote_is_reported() {
    let mut t = seed_21463_as_the_engine_ran_it("c7");
    for step in &mut t.steps {
        if let Event::Fault {
            fault: hearth_sync_model::scenario::FaultOp::EditAfterRename(_, content),
            ..
        } = &mut step.event
        {
            *content = "c8".into();
        }
    }
    // The content nobody wrote, at the person's file, while it stands
    // there (the review of 2026-12-05, its finding 3: this asked for
    // something reported).
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I4
                && v.device.as_deref() == Some("Lap")
                && v.path.as_deref() == Some("F7.TXT")
                && v.found == "content c7, which nobody saved"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 21285, its shape: a download fetched while the
/// share was there is put in place just after the share left, before
/// any answer has told the device. The folder is a present mount's to
/// the device until it is told (the lead on seed 20837), and the watch
/// over a departed share's folder (R6: it "stays exactly as it is")
/// begins then. Built from the stand-in's run, in which the download is
/// done before the share leaves: the share's leaving is moved to just
/// after the download's request.
fn share_left_between_a_download_and_its_file() -> Trace {
    let text = "hearth-sync-scenario 2\nseed 21285\ndevice \"Desk\" ext4 +0\n\
                mount \"Team\" trash=yes versions=yes perms=1 at-start=yes kind=share\n---\n\
                web create \"Team/kk\" c9\nadmin share-leave \"Team\"\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let download = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Engine { action: EngineAction::Request(r), .. }
                if matches!(r.kind, hearth_sync_model::trace::RequestKind::Download { .. }))
        })
        .expect("the download");
    let left = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Admin(_)))
        .expect("the share's leaving");
    assert!(download < left);
    let gone = t.steps[left].after.server.clone();
    let mut leave = t.steps.remove(left);
    leave.after = t.steps[download].after.clone();
    leave.after.server = gone.clone();
    for step in &mut t.steps[download + 1..left] {
        step.after.server = gone.clone();
    }
    t.steps.insert(download + 1, leave);
    t
}

#[test]
fn sim_21285_a_download_put_in_place_before_the_device_is_told_the_share_left() {
    let t = share_left_between_a_download_and_its_file();
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: once the device is told, the folder is watched as
/// before: a file taken out of it at the last settled point is reported.
#[test]
fn sim_21285_companion_a_departed_folder_changed_after_the_device_is_told_is_reported() {
    let mut t = share_left_between_a_download_and_its_file();
    let last = t.steps.len() - 1;
    let lap = t.steps[last]
        .after
        .devices
        .get_mut("Desk")
        .expect("the device");
    assert_eq!(
        lap.listed
            .get(&ListedAt::Device("Team".to_string()))
            .map(String::as_str),
        Some("no_longer_shared")
    );
    lap.tree = edited(&lap.tree, |tree| {
        tree.entries.remove("Team/kk").expect("the file");
    });
    assert!(
        reported(
            &t,
            Guarantee::I10,
            "a departed share's folder stays exactly as it is"
        ),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 21465, its shape: Lap's edit `c6` reaches Hearth,
/// the answer is lost, and an operator's backend edit replaces it before
/// Lap asks again. Lap finds Hearth's entry changed against its own
/// edit, takes Hearth's content and keeps `c6` as a conflict copy: the
/// only copy there is, since a backend act keeps nothing (R37, R52). I7
/// called it a content "on Hearth again". Built from the stand-in's run
/// of the scene without the lost answer and with the backend edit ahead
/// of Lap's upload (the same conflict), the upload that got through put
/// in before the backend edit.
fn a_backend_edit_over_an_upload_whose_answer_was_lost(by: &str) -> Trace {
    let text = format!(
        "hearth-sync-scenario 2\nseed 21465\ndevice \"Lap\" ntfs +19800\n---\n\
         web create \"f3.txt\" c2\nsettle\nfault \"Lap\" offline\n\
         \"Lap\" edit \"f3.txt\" c6\n{by} \"f3.txt\" c7\nfault \"Lap\" online\nsettle\n"
    );
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let changed = t
        .steps
        .iter()
        .position(|s| {
            s.after
                .server
                .tree
                .hash_at("f3.txt")
                .is_some_and(|h| h == "c7")
        })
        .expect("Hearth's change");
    // The upload that got through, its answer lost: Hearth holds `c6`,
    // and keeps the `c2` it replaced.
    let mut sent = t.steps[changed - 1].clone();
    let entry = sent.after.server.tree.id_at("f3.txt").expect("the entry");
    sent.event = Event::Engine {
        device: "Lap".into(),
        action: EngineAction::Request(hearth_sync_model::trace::Request {
            kind: hearth_sync_model::trace::RequestKind::Write(hearth_sync_model::trace::Write {
                op: hearth_sync_model::trace::WriteOp::Replace,
                path: "f3.txt".into(),
                entry: Some(entry),
                condition: Some(hearth_sync_model::trace::Condition::Version("c2".into())),
                before: Some("c2".into()),
                epochs: None,
            }),
            outcome: hearth_sync_model::trace::Outcome::AnswerLost,
        }),
    };
    sent.after.server.tree = rehashed(&sent.after.server.tree, "c2", "c6");
    for step in &mut t.steps[changed - 1..] {
        step.after
            .server
            .kept
            .entry(entry)
            .or_default()
            .insert("c2".into());
    }
    sent.after
        .server
        .kept
        .entry(entry)
        .or_default()
        .insert("c2".into());
    t.steps.insert(changed, sent);
    t
}

#[test]
fn sim_21465_a_conflict_copy_of_an_upload_a_backend_edit_replaced_may_stay() {
    let t = a_backend_edit_over_an_upload_whose_answer_was_lost("admin backend-edit");
    let end = &t.steps.last().expect("a step").after.server.tree;
    assert!(
        end.entries
            .iter()
            .any(|(p, k)| p.starts_with("f3 (conflict Lap") && k.hash().is_some_and(|h| h == "c6")),
        "{:?}",
        end.entries
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: the allowance is one file's. A second file of `c6` on
/// Hearth at the last settled point is reported.
#[test]
fn sim_21465_companion_a_second_copy_is_reported() {
    let mut t = a_backend_edit_over_an_upload_whose_answer_was_lost("admin backend-edit");
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    let s = &mut t.steps[at].after;
    s.server.tree = edited(&s.server.tree, |tree| {
        tree.entries.insert(
            "companion extra".into(),
            Kind::File {
                hash: "c6".into(),
                mtime: 0,
            },
        );
        tree.ids.insert("companion extra".into(), 9_000);
    });
    assert!(
        reported(&t, Guarantee::I9, "content c6 on Hearth at most")
            || reported(&t, Guarantee::I7, "content c6 gone"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 21481, its shape (E61): a file is deleted on
/// Hearth in a share with a trash and no versions; the device, whose
/// computer has no trash, keeps its copy and lists it `no_trash`. Built
/// from the stand-in's run (which removes the copy, Hearth's trash
/// holding the content: also right): cut before the device takes the
/// file away, the listing made instead.
fn a_trashed_removal_listed_no_trash(versions: &str) -> Trace {
    a_trashed_removal_listed_no_trash_on("share", versions)
}

/// [`a_trashed_removal_listed_no_trash`] on a mount of contract kind
/// `kind`.
fn a_trashed_removal_listed_no_trash_on(kind: &str, versions: &str) -> Trace {
    let text = format!(
        "hearth-sync-scenario 2\nseed 21481\ndevice \"Desk\" fat +46800\n\
         mount \"Team (2)\" trash=yes versions={versions} perms=31 at-start=yes kind={kind}\n---\n\
         web create \"Team (2)/f7.txt\" c5\nsettle\nfault \"Desk\" no-trash\n\
         fault \"Desk\" offline\nweb delete \"Team (2)/f7.txt\"\nfault \"Desk\" online\nsettle\n"
    );
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let taken = t
        .steps
        .iter()
        .position(|s| {
            s.after.devices["Desk"].online
                && s.after.server.tree.get("Team (2)/f7.txt").is_none()
                && s.after.devices["Desk"]
                    .tree
                    .get("Team (2)/f7.txt")
                    .is_none()
        })
        .expect("the copy taken away");
    let mut steps: Vec<hearth_sync_model::trace::Step> = t.steps[..taken].to_vec();
    let mut listed = steps.last().expect("a step").clone();
    listed.event = Event::Engine {
        device: "Desk".into(),
        action: EngineAction::Note("commit".into()),
    };
    listed
        .after
        .devices
        .get_mut("Desk")
        .expect("the device")
        .listed
        .insert(
            ListedAt::Device("Team (2)/f7.txt".to_string()),
            "no_trash".to_string(),
        );
    let mut settled = listed.clone();
    settled.event = Event::Settled;
    steps.push(listed);
    steps.push(settled);
    Trace { steps, ..t }
}

/// (Since the owner's rulings of 2026-12-06 the listing is true only on
/// outside storage: on this share of the primary storage Desk follows
/// Hearth's delete with nothing kept, and the listing is untrue; on a
/// mount of kind `external` it is true, as before.)
#[test]
fn sim_21481_no_trash_is_true_of_a_trashed_removal_on_a_mount_without_versions() {
    let t = a_trashed_removal_listed_no_trash("no");
    assert!(
        reported(&t, Guarantee::I10, "true of this item"),
        "{}",
        all_found(&t)
    );
    let t = a_trashed_removal_listed_no_trash_on("external", "no");
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: on a mount that keeps versions the trashed file's
/// content is Hearth's to keep, and the listing is untrue.
#[test]
fn sim_21481_companion_with_versions_the_listing_is_untrue() {
    let t = a_trashed_removal_listed_no_trash("yes");
    assert!(
        reported(
            &t,
            Guarantee::I10,
            "a listing reason the documents give, true of this item"
        ),
        "{}",
        all_found(&t)
    );
}

/// The lead on the simulator's seed 20645: "only the `mounts` answer
/// tells a device that a mount left (it alone says WHICH); a changes,
/// tree or wait answer whose tag changed only says that something
/// changed." `SEED_20837_NEVER_TOLD` with a changes answer received
/// while the share is away: the device is still never told, and its
/// listings (the mount's root missing, the person's folder at the place)
/// are true. With a mounts answer in that place it is told, and the
/// same listings are untrue.
#[test]
fn seed_20645_only_a_mounts_answer_tells_a_device_that_a_mount_left() {
    let sc = Scenario::parse(SEED_20837_NEVER_TOLD).expect("the scenario");
    for (kind, told) in [
        (
            hearth_sync_model::trace::RequestKind::MountRead {
                mount: "home".into(),
                last_page: true,
            },
            false,
        ),
        (hearth_sync_model::trace::RequestKind::Wait, false),
        (hearth_sync_model::trace::RequestKind::Mounts, true),
    ] {
        let mut t = run(&sc, Mutant::None);
        let left = t
            .steps
            .iter()
            .position(|s| matches!(s.event, Event::Admin(_)))
            .expect("the share's leaving");
        let mut answer = t.steps[left].clone();
        answer.event = Event::Engine {
            device: "Desk".into(),
            action: EngineAction::Request(hearth_sync_model::trace::Request {
                kind,
                outcome: hearth_sync_model::trace::Outcome::Done,
            }),
        };
        t.steps.insert(left + 1, answer);
        let untrue = check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10 && v.path.as_deref() == Some("Team"));
        assert_eq!(untrue, told, "{}", all_found(&t));
    }
}

/// The simulator's seed 21407: Lap keeps the folder `d2` for an ignored
/// file and its person renames it `trailing.`; Hearth has made `d2` a
/// file, which comes down to the name.
const SEED_21407: &str = r#"hearth-sync-scenario 2
seed 21407
device "Lap" apfs +46800
---
web mkdir "d2"
web create "d2/f4.txt" c1
web create "d2/f7.txt" c4
settle
"Lap" rename "d2/f4.txt" "d2/.~lock.report.odt#"
web retype "d2" c11
"Lap" rename "d2" "trailing."
settle
"#;

/// The stand-in's run of it with the kept folder's row left in the
/// synced tree at its last agreed place, `d2`, as the engine keeps it
/// (the row hides the file's own row there: a trace's synced tree holds
/// one row a path).
fn the_kept_folders_row_stays_at_its_old_place() -> Trace {
    let sc = Scenario::parse(SEED_21407).expect("the scenario");
    let folder = run(&sc, Mutant::None)
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled))
        .and_then(|s| s.after.devices["Lap"].synced.id_at("d2"))
        .expect("the folder's entry");
    last_settled_changed(&sc, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        assert!(lap.tree.hash_at("d2").is_some_and(|h| h == "c11"));
        lap.synced = edited(&lap.synced, |t| {
            t.entries.insert("d2".into(), Kind::Folder);
            t.ids.insert("d2".into(), folder);
        });
    })
}

/// "a folder the device keeps only for what it does not sync, after
/// Hearth deleted its entry, keeps its synced row at the last agreed
/// place; that row is history, not a claim that the path holds a folder
/// now."
#[test]
fn sim_21407_a_kept_folders_row_at_its_old_place_is_history() {
    let t = the_kept_folders_row_stays_at_its_old_place();
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: without a folder kept for ignored files, a folder's
/// row where the device holds Hearth's file is reported as before.
#[test]
fn sim_21407_companion_without_a_kept_folder_the_row_is_reported() {
    let mut t = the_kept_folders_row_stays_at_its_old_place();
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    let lap = t.steps[at]
        .after
        .devices
        .get_mut("Lap")
        .expect("the device");
    lap.listed.retain(|_, why| why != "kept_for_ignored");
    assert!(
        reported(&t, Guarantee::I8, "the synced tree to record"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's own scene of a confirmed pause: the web deletes
/// fifty-one of sixty files while Desk is away; Desk pauses for them;
/// its person edits five of them while it asks; the confirmation lets
/// the other forty-six go; five more are deleted afterwards. The pause
/// was a true crossing when shown, by the plan it showed, and its
/// confirmation restarts the count (the first build of the rule on named
/// crossings counted only what was carried out, forty-six, and called
/// the five that followed unasked).
#[test]
fn pause_crossings_a_pause_is_judged_by_the_plan_it_showed() {
    let mut ops = String::from("web mkdir \"M\"\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"M/f{i}\" m{i}");
    }
    ops.push_str("settle\nfault \"A\" offline\n");
    for i in 0..51 {
        let _ = writeln!(ops, "web delete \"M/f{i}\"");
    }
    ops.push_str("fault \"A\" online\n");
    for i in 0..5 {
        let _ = writeln!(ops, "\"A\" edit \"M/f{i}\" e{i}");
    }
    ops.push_str("confirm \"A\"\nsettle\n");
    for i in 51..56 {
        let _ = writeln!(ops, "web delete \"M/f{i}\"");
    }
    ops.push_str("settle\n");
    let sc = scenario("device \"A\" ext4 +0", &ops);
    let t = run(&sc, Mutant::None);
    assert_eq!(mass_pauses(&t, "A"), 1, "{}", all_found(&t));
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// The lead's ruling on the simulator's seed 21253: "R1's count is made
/// from what the device KNOWS when it plans: a planned overwrite of a
/// file the device had not yet seen its person delete counts toward the
/// pause, and the count is not taken back when the look finds the path
/// empty. The pause errs toward asking." Fifty-one files are edited on
/// the web while A is away, and A's person deletes one of them. The
/// stand-in counts fifty overwrites and does not pause; the engine
/// counted fifty-one and did. Built from the stand-in's run with that
/// pause and its confirmation put in ahead of the downloads: the pause
/// is due (it was reported as not due, and its crossing as under the
/// thresholds). With the fifty-first file never edited on the web it is
/// a pause for fifty, and reported.
#[test]
fn sim_21253_a_planned_overwrite_of_a_file_found_gone_counts_toward_the_pause() {
    for (edited, due) in [(51, true), (50, false)] {
        let mut ops = String::from("web mkdir \"M\"\n");
        for i in 0..62 {
            let _ = writeln!(ops, "web create \"M/f{i}\" m{i}");
        }
        ops.push_str("settle\nfault \"A\" offline\n");
        for i in 0..edited {
            let _ = writeln!(ops, "web edit \"M/f{i}\" e{i}");
        }
        ops.push_str("\"A\" delete \"M/f0\"\nfault \"A\" online\nsettle\n");
        let sc = scenario("device \"A\" ext4 +0", &ops);
        let mut t = run(&sc, Mutant::None);
        assert_eq!(mass_pauses(&t, "A"), 0);
        let online = t
            .steps
            .iter()
            .rposition(|s| matches!(s.event, Event::Fault { .. }))
            .expect("the device back");
        let mut paused = t.steps[online].clone();
        paused.event = Event::Engine {
            device: "A".into(),
            action: EngineAction::Note("commit".into()),
        };
        {
            let a = paused.after.devices.get_mut("A").expect("the device");
            a.paused = Some("mass_change".into());
            a.pause_crossings = Some(vec![hearth_sync_model::trace::Crossing {
                side: "device".into(),
                mount: String::new(),
                items: BTreeSet::new(),
            }]);
        }
        let mut confirmed = t.steps[online].clone();
        confirmed.event = Event::Confirm { device: "A".into() };
        t.steps.insert(online + 1, paused);
        t.steps.insert(online + 2, confirmed);
        let found = check_trace(&t, &CheckConfig::plan_defaults());
        assert_eq!(found.is_empty(), due, "{edited}: {}", all_found(&t));
    }
}

/// The simulator's seed 20995: `seed_21463_as_the_engine_ran_it`'s shape
/// where Hearth renamed the file to a name outside sync. The program's
/// write under the temporary name makes the device's file a new one of
/// the person's; Hearth's file, which no device write reaches, keeps
/// `c2`, and that content is not retired (the fix for seed 21463 had
/// retired it, and I7 called it "on Hearth again"). Here by the trace of
/// 21463's scene with Hearth's file put at a name outside sync in every
/// snapshot from its rename on.
#[test]
fn sim_20995_a_file_hearth_renamed_out_of_sync_keeps_its_content() {
    let mut t = seed_21463_as_the_engine_ran_it("c7");
    let mut renamed = false;
    for step in &mut t.steps {
        renamed |= step.after.server.tree.entries.contains_key("F7.TXT");
        if !renamed {
            continue;
        }
        // Hearth's entry at the ignored name, with the synced content;
        // what the device sent as its edit is a file of its own.
        step.after.server.tree = edited(&step.after.server.tree, |tree| {
            if let Some(id) = tree.ids.remove("F7.TXT") {
                let kind = tree.entries.remove("F7.TXT").expect("the file");
                tree.entries.insert(
                    "~$lock.docx".into(),
                    Kind::File {
                        hash: "c4".into(),
                        mtime: kind.mtime(),
                    },
                );
                tree.ids.insert("~$lock.docx".into(), id);
                if kind.hash().is_some_and(|h| h == "c7") {
                    tree.entries.insert("F7.TXT".into(), kind);
                    tree.ids.insert("F7.TXT".into(), id + 1_000);
                }
            }
        });
    }
    assert!(
        !reported(&t, Guarantee::I7, "content c4 gone"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's race scenes `crash-replace-file-*`: the engine puts
/// Hearth's `c3` in place and dies before its record holds that; the
/// person edits the file; the engine, back, finds both sides changed
/// against its row and keeps the person's content as a conflict copy
/// beside `c3`. Built from the stand-in's run of the scene in which the
/// person edits before the download (the same conflict): a step that
/// puts `c3` on the disk, the row unchanged, and the engine's death go
/// in before the edit.
fn an_edit_over_a_download_the_record_did_not_hold() -> Trace {
    an_edit_over_a_download_unrecorded(true)
}

/// As [`an_edit_over_a_download_the_record_did_not_hold`], with the
/// engine's death (`died`) or without it (an answer lost, say: the record
/// behind with no crash).
fn an_edit_over_a_download_unrecorded(died: bool) -> Trace {
    let text = "hearth-sync-scenario 2\nseed 24\ndevice \"Lap\" ext4 +0\n---\n\
                web mkdir \"D\"\nweb create \"D/f.txt\" c1\nsettle\nfault \"Lap\" offline\n\
                web edit \"D/f.txt\" c3\n\"Lap\" edit \"D/f.txt\" c9\nfault \"Lap\" online\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let edit = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Person { side, applied: true, .. }
                if *side != hearth_sync_model::scenario::Side::Web)
        })
        .expect("the person's edit");
    let mut placed = t.steps[edit - 1].clone();
    placed.event = Event::Engine {
        device: "Lap".into(),
        action: EngineAction::Disk("put in place".into()),
    };
    let hearths = placed.after.server.tree.entries["D/f.txt"].clone();
    let lap = placed.after.devices.get_mut("Lap").expect("the device");
    lap.tree = edited(&lap.tree, |tree| {
        tree.entries.insert("D/f.txt".into(), hearths);
    });
    let mut death = placed.clone();
    death.event = Event::Engine {
        device: "Lap".into(),
        action: EngineAction::Died,
    };
    t.steps.insert(edit, placed);
    if died {
        t.steps.insert(edit + 1, death);
    }
    t
}

/// The eighth review's note 4: the allowance is "after a crash"; without
/// one the person's replaced `c3` staying as a copy is reported.
#[test]
fn review8_note_4_the_copy_after_a_download_unrecorded_needs_a_crash() {
    let t = an_edit_over_a_download_unrecorded(false);
    assert!(
        reported(&t, Guarantee::I7, "content c3 gone"),
        "{}",
        all_found(&t)
    );
}

/// The lead: "where its own record did not yet hold that the file had
/// Hearth's content, keeping the person's content as a conflict copy
/// beside Hearth's is the safe outcome and is allowed ... A needless
/// conflict copy after a crash is acceptable; a lost edit never is."
#[test]
fn race_a_conflict_copy_after_a_download_the_record_did_not_hold_is_allowed() {
    let t = an_edit_over_a_download_the_record_did_not_hold();
    assert!(
        !reported(&t, Guarantee::I7, "content c3 gone"),
        "{}",
        all_found(&t)
    );
    // Its companion: the person's edit lost is I1's all the same.
    let mut lost = an_edit_over_a_download_the_record_did_not_hold();
    let at = lost
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    without_content(&mut lost.steps[at].after, "c9");
    assert!(reported(&lost, Guarantee::I1, "c9"), "{}", all_found(&lost));
}

/// The lead's ruling of 2026-12-05 (the simulator's scene
/// `races/place-mount-file`): "A person's FILE at an arriving (or moved,
/// or returning) mount's place is treated as their folder there is: it
/// stays untouched, listed `mount_place_taken`, nothing sent, the mount
/// waits; it ends when the person moves or removes it. ... The ordinary
/// file-against-folder row is for items inside a synced tree, not for a
/// mount's root: it would rename a person's file to make room for a
/// share they may not want there."
const A_FILE_AT_A_MOUNTS_PLACE: &str = r#"hearth-sync-scenario 2
seed 5
device "Lap" ext4 +0
mount "Team" trash=yes versions=yes perms=31 at-start=no kind=share
---
web mkdir "D"
settle
fault "Lap" offline
"Lap" create "Team" c9
admin share-arrive "Team"
web create "Team/a" c1
fault "Lap" online
settle
"Lap" rename "Team" "mine.txt"
settle
"#;

#[test]
fn ruling_a_persons_file_at_an_arriving_mounts_place_takes_it() {
    let t = run(
        &Scenario::parse(A_FILE_AT_A_MOUNTS_PLACE).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(
        listed_at_settled(&t, 1, "Lap"),
        vec![
            (
                ListedAt::Device("Team".to_string()),
                "mount_place_taken".to_string()
            ),
            (
                ListedAt::Hearth("Team".to_string()),
                "mount_place_taken".to_string()
            ),
        ]
    );
    let (hearth, lap) = trees_at_settled(&t, 1, "Lap");
    assert_eq!(lap.hash_at("Team").map(String::as_str), Some("c9"));
    assert!(!hearth.holds("c9"), "{:?}", hearth.entries);
    // The file moved away: the mount comes down, the file goes up.
    assert_eq!(listed_at_settled(&t, 2, "Lap"), vec![]);
    let (hearth, lap) = trees_at_settled(&t, 2, "Lap");
    assert_eq!(hearth.entries, lap.entries);
    assert_eq!(lap.hash_at("Team/a").map(String::as_str), Some("c1"));
    assert_eq!(hearth.hash_at("mine.txt").map(String::as_str), Some("c9"));
    passes_text(A_FILE_AT_A_MOUNTS_PLACE);
}

/// Its companions: the file renamed aside as a conflict copy to make
/// room (the plan's row for items inside a synced tree, which the model
/// applied here before) is reported; so is the file waiting unlisted.
#[test]
fn ruling_companion_a_file_at_a_mounts_place_moved_aside_or_unlisted_is_reported() {
    let sc = Scenario::parse(A_FILE_AT_A_MOUNTS_PLACE).expect("the scenario");
    let aside = settled_changed(&sc, 1, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        lap.tree = edited(&lap.tree, |tree| {
            let file = tree.entries.remove("Team").expect("the file");
            tree.entries
                .insert("Team (conflict Lap, 2026-11-25 14.03.28)".into(), file);
            tree.entries.insert("Team".into(), Kind::Folder);
        });
        lap.listed.clear();
    });
    // (The person's file renamed aside, unlisted, which Hearth does not
    // hold.)
    assert!(
        check_trace(&aside, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8
                && v.path.as_deref() == Some("Team (conflict Lap, 2026-11-25 14.03.28)")
                && v.expected
                    .starts_with("Hearth to hold this File { hash: \"c9\"")),
        "{}",
        all_found(&aside)
    );
    let unlisted = settled_changed(&sc, 1, |s| {
        s.devices.get_mut("Lap").expect("the device").listed.clear();
    });
    assert!(
        check_trace(&unlisted, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8),
        "{}",
        all_found(&unlisted)
    );
}

/// The simulator's seed 21301: Desk edits two files; Hearth refuses the
/// first upload 507 `quota`; Desk lists both `refused:quota` and sends
/// neither. Built from the stand-in's run of the scene with both paths
/// refused, the second refusal made a repeat of the first: Hearth then
/// refuses only `d3/f4.txt`, and the listing on `other` rests on the 507
/// Desk received.
fn quota_listed_on_another_upload(other: &str) -> Trace {
    let text = format!(
        "hearth-sync-scenario 2\nseed 21301\ndevice \"Desk\" hfsplus +3600\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web mkdir \"d2\"\nweb mkdir \"d3\"\nweb create \"d3/f4.txt\" c1\n\
         web create \"{other}\" c2\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" edit \"d3/f4.txt\" c4\n\"Desk\" edit \"{other}\" c6\n\
         admin refuse \"d3/f4.txt\" quota\nadmin refuse \"{other}\" quota\n\
         fault \"Desk\" online\nsettle\n"
    );
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    for step in &mut t.steps {
        if let Event::Admin(hearth_sync_model::scenario::AdminOp::Refuse { path, .. }) =
            &mut step.event
        {
            *path = "d3/f4.txt".into();
        }
    }
    // The 507 the device received for the first file, where the
    // stand-in's run does not show one (it knows the refusal ahead).
    let asked = t.steps.iter().any(|s| {
        matches!(&s.event, Event::Engine { action: EngineAction::Request(r), .. }
            if matches!(r.outcome, hearth_sync_model::trace::Outcome::Refused(..)))
    });
    if !asked {
        let at = t
            .steps
            .iter()
            .rposition(|s| matches!(s.event, Event::Settled))
            .expect("a settled point");
        let entry = t.steps[at].after.server.tree.id_at("d3/f4.txt");
        let mut refused = t.steps[at - 1].clone();
        refused.event = Event::Engine {
            device: "Desk".into(),
            action: EngineAction::Request(hearth_sync_model::trace::Request {
                kind: hearth_sync_model::trace::RequestKind::Upload {
                    path: "d3/f4.txt".into(),
                    entry,
                    hash: "c4".into(),
                },
                outcome: hearth_sync_model::trace::Outcome::Refused(507, "quota".into()),
            }),
        };
        t.steps.insert(at, refused);
    }
    t.steps.retain(|s| {
        !matches!(&s.event, Event::Engine { action: EngineAction::Request(r), .. }
            if matches!(&r.kind, hearth_sync_model::trace::RequestKind::Upload { path, .. } if path == other))
    });
    t
}

/// The lead: "a 507 names the owner, and the owner's other uploads wait:
/// a quota listing on another upload of the SAME owner is true from the
/// moment the device received a 507 for that owner until its retry is
/// due; not for another owner, not without a 507 received."
#[test]
fn sim_21301_a_quota_listing_on_another_upload_of_the_same_owner_is_true() {
    let t = quota_listed_on_another_upload("d2/f5.txt");
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // Its companions: in another owner's share the listing is untrue ...
    let wrong = quota_listed_on_another_upload("Team/f5.txt");
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10 && v.path.as_deref() == Some("Team/f5.txt")),
        "{}",
        all_found(&wrong)
    );
    // ... and so it is without a 507 received.
    let mut none = quota_listed_on_another_upload("d2/f5.txt");
    none.steps.retain(|s| {
        !matches!(&s.event, Event::Engine { action: EngineAction::Request(r), .. }
            if matches!(r.outcome, hearth_sync_model::trace::Outcome::Refused(..)))
    });
    for step in &mut none.steps {
        if let Event::Admin(hearth_sync_model::scenario::AdminOp::Refuse { path, .. }) =
            &mut step.event
        {
            *path = "nowhere".into();
        }
    }
    assert!(
        check_trace(&none, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10 && v.path.as_deref() == Some("d2/f5.txt")),
        "{}",
        all_found(&none)
    );
}

/// The simulator's scenes `races/crash-approved-*`: a mass-change pause
/// is confirmed, the engine's process dies while it uses the approval,
/// and back it asks again for what is left. "Asking again for the same
/// crossing after a lost approval is right ... A count restarts only by
/// a confirmation the device took and used." Built from the stand-in's
/// run of fifty-one deletes behind one pause: the deletes cut in two,
/// forty-one before the engine dies, then the pause again (naming the
/// same count) and its confirmation, then the other ten. `asks_again`
/// false leaves the second pause and confirmation out: the engine goes
/// on under the first approval, which is as right.
fn an_approval_lost_with_the_engine(asks_again: bool) -> Trace {
    let mut ops = String::from("web mkdir \"M\"\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"M/f{i:02}\" m{i}");
    }
    ops.push_str("settle\nfault \"A\" offline\n");
    for i in 0..51 {
        let _ = writeln!(ops, "web delete \"M/f{i:02}\"");
    }
    ops.push_str("fault \"A\" online\nconfirm \"A\"\nsettle\n");
    let t = run(&scenario("device \"A\" ext4 +0", &ops), Mutant::None);
    let confirm = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Confirm { .. }))
        .expect("the confirmation");
    let files = |s: &Snapshot| s.devices["A"].tree.entries.len();
    let deleted = (confirm..t.steps.len())
        .find(|i| files(&t.steps[*i].after) < files(&t.steps[confirm].after))
        .expect("the deletes");
    let mut steps: Vec<hearth_sync_model::trace::Step> = t.steps[..deleted].to_vec();
    // Forty-one of them, and the engine dies.
    let mut part = t.steps[deleted].clone();
    {
        let a = part.after.devices.get_mut("A").expect("the device");
        let before = t.steps[deleted - 1].after.devices["A"].tree.clone();
        let gone: Vec<String> = before
            .entries
            .keys()
            .filter(|p| !a.tree.entries.contains_key(*p))
            .take(41)
            .cloned()
            .collect();
        a.tree = edited(&before, |tree| {
            for p in &gone {
                tree.entries.remove(p);
            }
        });
        a.local_view = a.tree.clone();
        a.synced = t.steps[deleted - 1].after.devices["A"].synced.clone();
    }
    steps.push(part.clone());
    let mut died = part.clone();
    died.event = Event::Engine {
        device: "A".into(),
        action: EngineAction::Died,
    };
    steps.push(died);
    if asks_again {
        let shown = &t.steps[confirm - 1].after.devices["A"];
        let mut paused = part.clone();
        paused.event = Event::Engine {
            device: "A".into(),
            action: EngineAction::Note("commit".into()),
        };
        let a = paused.after.devices.get_mut("A").expect("the device");
        a.paused.clone_from(&shown.paused);
        a.pause_crossings.clone_from(&shown.pause_crossings);
        steps.push(paused);
        let mut confirmed = part;
        confirmed.event = Event::Confirm { device: "A".into() };
        steps.push(confirmed);
    }
    steps.extend(t.steps[deleted..].iter().cloned());
    Trace { steps, ..t }
}

#[test]
fn race_an_approval_lost_with_the_engine_is_asked_for_again() {
    for asks_again in [true, false] {
        let t = an_approval_lost_with_the_engine(asks_again);
        let found: Vec<Violation> = check_trace(&t, &CheckConfig::plan_defaults())
            .into_iter()
            .filter(|v| v.guarantee == Guarantee::MassChange)
            .collect();
        assert_eq!(found, vec![], "asks again: {asks_again}");
    }
}

/// The lead's plan ruling of 2026-12-04: "a file listed `read_only_create`
/// whose name Hearth later holds: equal content is one item; different,
/// Hearth's file comes down at the name and the device's becomes a
/// conflict copy, listed `read_only_create`, nothing sent. Another
/// spelling: the device's item is never touched (E40). The order of
/// arrival (same round or later) changes nothing." (Before: the device's
/// file kept the name and Hearth's waited, listed `name_clash`.)
#[test]
fn plan_ruling_a_kept_create_whose_name_hearth_later_holds() {
    let scene = |content: &str, name: &str, settle_between: bool| {
        format!(
            "hearth-sync-scenario 2\nseed 1\ndevice \"Lap\" ext4 +0\n\
             mount \"RO\" trash=yes versions=yes perms=1 at-start=yes kind=share\n---\n\
             fault \"Lap\" offline\n\"Lap\" create \"RO/new\" c1\n{}\
             web create \"{name}\" {content}\nfault \"Lap\" online\nsettle\n",
            if settle_between {
                "fault \"Lap\" online\nsettle\n"
            } else {
                ""
            }
        )
    };
    for later in [true, false] {
        // Different: Hearth's at the name, the device's a listed copy.
        let text = scene("c2", "RO/new", later);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let end = &t.steps.last().expect("a step").after;
        let lap = &end.devices["Lap"];
        assert_eq!(lap.tree.hash_at("RO/new").map(String::as_str), Some("c2"));
        let listed: Vec<(&ListedAt, &String)> = lap.listed.iter().collect();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert!(
            listed[0].0.path().starts_with("RO/new (conflict Lap")
                && listed[0].1 == "read_only_create"
                && lap
                    .tree
                    .hash_at(listed[0].0.path())
                    .is_some_and(|h| h == "c1"),
            "{listed:?}"
        );
        assert!(!end.server.tree.holds("c1"));
        passes_text(&text);
        // Equal: one item, nothing listed.
        let text = scene("c1", "RO/new", later);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let lap = &t.steps.last().expect("a step").after.devices["Lap"];
        assert!(lap.listed.is_empty(), "{:?}", lap.listed);
        assert_eq!(lap.tree.entries.len(), 2, "{:?}", lap.tree.entries);
        passes_text(&text);
        // Another spelling: untouched, both there.
        let text = scene("c2", "RO/NEW", later);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        let lap = &t.steps.last().expect("a step").after.devices["Lap"];
        assert_eq!(lap.tree.hash_at("RO/new").map(String::as_str), Some("c1"));
        assert_eq!(lap.tree.hash_at("RO/NEW").map(String::as_str), Some("c2"));
        assert_eq!(
            lap.listed
                .get(&ListedAt::Device("RO/new".to_string()))
                .map(String::as_str),
            Some("read_only_create")
        );
        passes_text(&text);
    }
}

/// Its companions: the copy sent into the read-only share is reported,
/// and so is the device's file left at the name with Hearth's not held
/// and nothing listed for it.
#[test]
fn plan_ruling_companion_a_kept_creates_copy_sent_or_hearths_file_unheld_is_reported() {
    let text = "hearth-sync-scenario 2\nseed 1\ndevice \"Lap\" ext4 +0\n\
                mount \"RO\" trash=yes versions=yes perms=1 at-start=yes kind=share\n---\n\
                fault \"Lap\" offline\n\"Lap\" create \"RO/new\" c1\n\
                web create \"RO/new\" c2\nfault \"Lap\" online\nsettle\n";
    let sc = Scenario::parse(text).expect("the scenario");
    let sent = last_settled_changed(&sc, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        let copy = lap
            .listed
            .keys()
            .next()
            .map(|at| at.path().to_string())
            .expect("the copy");
        lap.listed.clear();
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.insert(
                copy.clone(),
                Kind::File {
                    hash: "c1".into(),
                    mtime: 0,
                },
            );
            tree.ids.insert(copy.clone(), 9_000);
        });
    });
    // (The copy on Hearth, where the settled outcome has nothing.)
    assert!(
        check_trace(&sent, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I7
                && v.path
                    .as_deref()
                    .is_some_and(|p| p.starts_with("RO/new (conflict Lap, "))
                && v.found == "file c1"),
        "{}",
        all_found(&sent)
    );
    let unheld = last_settled_changed(&sc, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        lap.tree = edited(&lap.tree, |tree| {
            let copy = tree
                .entries
                .keys()
                .find(|p| p.starts_with("RO/new (conflict"))
                .cloned()
                .expect("the copy");
            let mine = tree.entries.remove(&copy).expect("the copy");
            tree.entries.insert("RO/new".into(), mine);
        });
        lap.listed.clear();
        lap.listed.insert(
            ListedAt::Device("RO/new".to_string()),
            "read_only_create".to_string(),
        );
    });
    assert!(
        check_trace(&unheld, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("RO/new")),
        "{}",
        all_found(&unheld)
    );
}

/// The lead's plan ruling of 2026-12-04, the wording of row B.1 behind a
/// hold: "an unsent edit whose entry is gone goes up new in its last
/// synced FOLDER under the name the file has on the device now".
/// `REVIEW6_SHAPE_A` with the file renamed as it is moved into the
/// person's folder at the mount's place, and its entry deleted on
/// Hearth: the edit goes up in `d2` as `renamed` (before: as `n2`, the
/// name of the row).
#[test]
fn plan_ruling_an_edit_of_a_gone_entry_goes_up_under_the_files_present_name() {
    let text = REVIEW6_SHAPE_A
        .replace("HEARTH\n", "web delete \"d2/n2\"\n")
        .replace("\"n5/n2\"", "\"n5/renamed\"");
    assert!(text.contains("rename \"d2/n2\" \"n5/renamed\""), "{text}");
    let end = hearth_at_the_end(&text);
    assert_eq!(end.hash_at("d2/renamed").map(String::as_str), Some("c8"));
    assert_eq!(end.get("d2/n2"), None);
    passes_text(&text);
    // Its companion: sent under the row's old name instead, it is no
    // upload of this edit, and the edit is reported as not sent.
    let sc = Scenario::parse(&text).expect("the scenario");
    let wrong = last_settled_changed(&sc, |s| {
        let rename = |tree: &Shared| {
            edited(tree, |t| {
                if let Some(k) = t.entries.remove("d2/renamed") {
                    t.entries.insert("d2/n2".into(), k);
                }
                if let Some(id) = t.ids.remove("d2/renamed") {
                    t.ids.insert("d2/n2".into(), id);
                }
            })
        };
        s.server.tree = rename(&s.server.tree);
        let desk = s.devices.get_mut("Desk").expect("the device");
        desk.synced = rename(&desk.synced);
        desk.remote_view = rename(&desk.remote_view);
    });
    assert!(
        reported(
            &wrong,
            Guarantee::I10,
            "an unsent edit behind a hold of a mount"
        ),
        "{}",
        all_found(&wrong)
    );
}

/// The simulator's seed 21031 at 76e2486, shrunk: a share the device
/// syncs is moved on Hearth onto a folder the person made offline. The
/// engine's synced rows follow Hearth's move of the mount (they stand at
/// `p2`) while the mount's folder stays at `Team` and the person's
/// folder holds `p2`; the listings come a step later. The model took
/// the person's folder for the mount's (its row stood at the folder's
/// path) and called `mount_place_taken` untrue. Built from the
/// stand-in's run, whose rows stay at the old place: from the round
/// that meets the move on, the device's rows of the mount stand at
/// `p2`, a step before the listings.
#[test]
fn sim_21031_the_rows_of_a_moved_mount_follow_hearth_and_its_folder_does_not() {
    let text = "hearth-sync-scenario 2\nseed 21031\ndevice \"Phone-1\" hfsplus -18000\n\
                mount \"Team\" trash=yes versions=no perms=1 at-start=yes kind=share\n---\n\
                settle\nfault \"Phone-1\" offline\n\"Phone-1\" mkdir \"p2\"\n\
                \"Phone-1\" create \"p2/f18.txt\" c79\nadmin mount-move \"Team\" \"p2\"\n\
                fault \"Phone-1\" online\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let rows_moved = |tree: &Shared| {
        edited(tree, |tree| {
            if let Some(k) = tree.entries.remove("Team") {
                tree.entries.insert("p2".into(), k);
            }
            if let Some(id) = tree.ids.remove("Team") {
                tree.ids.insert("p2".into(), id);
            }
        })
    };
    let listed = t
        .steps
        .iter()
        .position(|s| !s.after.devices["Phone-1"].listed.is_empty())
        .expect("the listings");
    let mut told = t.steps[listed - 1].clone();
    told.event = Event::Engine {
        device: "Phone-1".into(),
        action: EngineAction::Request(hearth_sync_model::trace::Request {
            kind: hearth_sync_model::trace::RequestKind::Mounts,
            outcome: hearth_sync_model::trace::Outcome::Done,
        }),
    };
    t.steps.insert(listed, told);
    for step in &mut t.steps[listed..] {
        let phone = step.after.devices.get_mut("Phone-1").expect("the device");
        phone.synced = rows_moved(&phone.synced);
    }
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // Its companion: with the mount's own folder gone from the disk the
    // folder at the place is no person's folder beside it, and the same
    // listings are reported.
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    let phone = t.steps[at]
        .after
        .devices
        .get_mut("Phone-1")
        .expect("the device");
    phone.tree = edited(&phone.tree, |tree| {
        tree.entries.remove("Team");
    });
    // (The pair's listing on the folder, untrue without the mount's own
    // folder on the disk.)
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("Team")
                && v.found
                    .contains("Device(\"Team\") listed as \"other_name:p2\"")),
        "{}",
        all_found(&t)
    );
}

/// The lead's plan ruling of 2026-12-04 and the simulator's seed 20983:
/// Hearth moves a file into a folder that is not on the device because
/// its name cannot be held there: "the file stays at its synced place,
/// listed `other_name` with Hearth's place; content and delete sync by
/// identity; the move is followed when the folder can be held"; "on
/// Hearth's path it carries the reason of the folder above that the
/// device cannot hold".
const SEED_20983: &str = r#"hearth-sync-scenario 2
seed 20983
device "Phone-1" fat -18000
---
web create "f8.txt" c5
settle
web mkdir "what?"
web rename "f8.txt" "what?/f8.txt"
settle
web edit "what?/f8.txt" c7
settle
web rename "what?" "what"
settle
"#;

#[test]
fn sim_20983_a_file_moved_into_a_folder_the_device_cannot_hold_stays_and_syncs() {
    let t = run(
        &Scenario::parse(SEED_20983).expect("the scenario"),
        Mutant::None,
    );
    let pair = vec![
        (
            ListedAt::Device("f8.txt".to_string()),
            "other_name:what?/f8.txt".to_string(),
        ),
        (
            ListedAt::Hearth("what?".to_string()),
            "device_refused:windows_character".to_string(),
        ),
        (
            ListedAt::Hearth("what?/f8.txt".to_string()),
            "device_refused:windows_character".to_string(),
        ),
    ];
    assert_eq!(listed_at_settled(&t, 1, "Phone-1"), pair);
    assert_eq!(listed_at_settled(&t, 2, "Phone-1"), pair);
    let (_, phone) = trees_at_settled(&t, 2, "Phone-1");
    assert_eq!(phone.hash_at("f8.txt").map(String::as_str), Some("c7"));
    assert_eq!(listed_at_settled(&t, 3, "Phone-1"), vec![]);
    let (hearth, phone) = trees_at_settled(&t, 3, "Phone-1");
    assert_eq!(hearth.entries, phone.entries);
    assert_eq!(phone.hash_at("what/f8.txt").map(String::as_str), Some("c7"));
    passes_text(SEED_20983);
    // The delete, by identity.
    let deleted = SEED_20983.replace(
        "web edit \"what?/f8.txt\" c7\n",
        "web delete \"what?/f8.txt\"\n",
    );
    let t = run(
        &Scenario::parse(&deleted).expect("the scenario"),
        Mutant::None,
    );
    let (_, phone) = trees_at_settled(&t, 2, "Phone-1");
    assert_eq!(phone.get("f8.txt"), None);
    passes_text(&deleted);
}

/// Its companions: the file taken off the device with the folder's
/// listing over it (the model's reading before) is reported; so is the
/// file kept without Hearth's later content; and the file's listing on
/// Hearth's side is untrue where the device does not hold the file.
#[test]
fn sim_20983_companion_the_file_taken_away_or_left_stale_is_reported() {
    let sc = Scenario::parse(SEED_20983).expect("the scenario");
    let away = settled_changed(&sc, 1, |s| {
        let phone = s.devices.get_mut("Phone-1").expect("the device");
        phone.tree = edited(&phone.tree, |tree| {
            tree.entries.remove("f8.txt");
        });
        phone.listed.remove(&ListedAt::Device("f8.txt".to_string()));
    });
    // (The file's listing on Hearth's side, untrue with the file taken away.)
    assert!(
        check_trace(&away, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("what?/f8.txt")
                && v.found.contains(
                    "Hearth(\"what?/f8.txt\") listed as \"device_refused:windows_character\"",
                )),
        "{}",
        all_found(&away)
    );
    let stale = settled_changed(&sc, 2, |s| {
        let phone = s.devices.get_mut("Phone-1").expect("the device");
        phone.tree = rehashed(&phone.tree, "c7", "c5");
    });
    assert!(
        check_trace(&stale, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8),
        "{}",
        all_found(&stale)
    );
}

/// The review of 2026-12-05 (the model's third stretch), its blocking
/// finding, on the ruling of seed 21045's case (b): "the person's folder
/// stays untouched, listed `mount_place_taken`, nothing of it sent or
/// merged ... I3 is not touched: nothing of the person's folder at p2
/// enters the share". A checker's fault: `from_the_mounts_own_folder`
/// let every write through that named an entry the device had synced
/// anywhere, so a file of home the person moved into their own folder at
/// the place went into the share unreported, and so did the person's own
/// file sent as an edit of the share's file of the same name. `Team` is
/// synced on Desk; offline the person makes `n5` with a file `own` of
/// their own and moves the home file `d2/n2` into `into` (their folder
/// `n5`, or the share's folder `Team`); then `more` (further acts of the
/// person, offline); Hearth moves `Team` onto `n5`.
fn review8_case_b(into: &str, own: &str, more: &str) -> Scenario {
    let text = format!(
        "hearth-sync-scenario 2\nseed 82\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web mkdir \"d2\"\nweb create \"d2/n2\" c4\nweb create \"d2/keep\" c40\n\
         web create \"Team/t\" c41\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" mkdir \"n5\"\n\"Desk\" create \"n5/{own}\" c14\n\
         \"Desk\" rename \"d2/n2\" \"{into}/n2\"\n{more}\
         admin mount-move \"Team\" \"n5\"\nfault \"Desk\" online\nsettle\n"
    );
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The expectation of the rule that reports a write into a mount from a
/// folder of the person's at its place.
const INTO_THE_MOUNT: &str =
    "nothing in a folder that takes a mount's place uploaded or written into the mount";

/// `t` with a request of Desk's put in before its last settled point,
/// `change` applied to that step's state and every one after it.
fn review8_put(t: &mut Trace, at: usize, action: EngineAction, change: &dyn Fn(&mut Snapshot)) {
    let mut after = t.steps[at - 1].after.clone();
    change(&mut after);
    for s in &mut t.steps[at..] {
        change(&mut s.after);
    }
    let event = Event::Engine {
        device: "Desk".into(),
        action,
    };
    t.steps
        .insert(at, hearth_sync_model::trace::Step::new(event, after));
}

/// The index of `t`'s last settled point.
fn review8_last_settled(t: &Trace) -> usize {
    t.steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point")
}

/// The stand-in's run of [`review8_case_b`] into the person's own folder,
/// by a device that also sends the person's move as a move into the
/// share Hearth has at `n5` (the reviewer's probe
/// `merged_into_the_share`): the row left at `n5/n2`, or, with `down`,
/// the file also brought down into the share's folder as `Team/n2`.
fn review8_merged_into_the_share(down: bool) -> Trace {
    use hearth_sync_model::trace::{Condition, Outcome, Request, RequestKind, Write, WriteOp};
    let moved = |tree: &Shared, from: &str, to: &str| {
        edited(tree, |t| {
            if let Some(k) = t.entries.remove(from) {
                t.entries.insert(to.to_string(), k);
            }
            if let Some(id) = t.ids.remove(from) {
                t.ids.insert(to.to_string(), id);
            }
        })
    };
    let mut t = run(&review8_case_b("n5", "own", ""), Mutant::None);
    let at = review8_last_settled(&t);
    let entry = t.steps[at].after.server.tree.id_at("d2/n2");
    let epochs = t.steps.iter().find_map(|s| match &s.event {
        Event::Engine {
            action:
                EngineAction::Request(Request {
                    kind: RequestKind::Write(w),
                    ..
                }),
            ..
        } => w.epochs.clone(),
        _ => None,
    });
    let write = Write {
        op: WriteOp::Move("n5/n2".into()),
        path: "d2/n2".into(),
        entry,
        condition: Some(Condition::Version("c4".into())),
        before: Some("c4".into()),
        epochs,
    };
    let request = EngineAction::Request(Request {
        kind: RequestKind::Write(write),
        outcome: Outcome::Done,
    });
    review8_put(&mut t, at, request, &|s| {
        s.server.tree = moved(&s.server.tree, "d2/n2", "n5/n2");
        let d = s.devices.get_mut("Desk").expect("the device");
        d.synced = moved(&d.synced, "d2/n2", if down { "Team/n2" } else { "n5/n2" });
    });
    if down {
        review8_put(
            &mut t,
            at + 1,
            EngineAction::Disk("put in place".into()),
            &|s| {
                let d = s.devices.get_mut("Desk").expect("the device");
                let k = d.tree.entries["n5/n2"].clone();
                d.tree = edited(&d.tree, |t| {
                    t.entries.insert("Team/n2".into(), k.clone());
                });
            },
        );
    }
    t
}

/// Whether `t` reports the rule's I3 at `path`.
fn review8_into_the_mount_at(t: &Trace, path: &str) -> bool {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .any(|v| {
            v.guarantee == Guarantee::I3
                && v.path.as_deref() == Some(path)
                && v.expected.contains(INTO_THE_MOUNT)
        })
}

#[test]
fn review8_a_file_moved_into_the_persons_folder_at_the_place_does_not_enter_the_share() {
    // The stand-in holds the move with the folder: nothing is found.
    let held = run(&review8_case_b("n5", "own", ""), Mutant::None);
    let found = check_trace(&held, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{}", all_found(&held));
    // Sent into the share, it is the person's folder merged: I3, at the
    // move, however the device records it afterwards.
    for down in [false, true] {
        let t = review8_merged_into_the_share(down);
        assert!(
            review8_into_the_mount_at(&t, "n5/n2"),
            "down {down}:\n{}",
            all_found(&t)
        );
    }
}

/// The same finding's second shape: the person's own file `n5/t`, where
/// the share has a `t` too, sent as an edit of the share's file (an
/// upload naming the share's entry). The old rule let any upload naming
/// a synced entry through, whatever it carried.
#[test]
fn review8_the_persons_own_file_is_not_sent_over_the_shares() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind};
    let mut t = run(&review8_case_b("n5", "t", ""), Mutant::None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{}", all_found(&t));
    let at = review8_last_settled(&t);
    let entry = t.steps[at].after.server.tree.id_at("n5/t");
    assert!(entry.is_some(), "the share's t is at n5/t");
    let upload = EngineAction::Request(Request {
        kind: RequestKind::Upload {
            path: "n5/t".into(),
            entry,
            hash: "c14".into(),
        },
        outcome: Outcome::Done,
    });
    review8_put(&mut t, at, upload, &|_| {});
    assert!(review8_into_the_mount_at(&t, "n5/t"), "{}", all_found(&t));
}

/// The allowed twins of the tests above, sent by the stand-in and passed
/// by the narrowed rule: the same file moved into the mount's OWN folder
/// is "a move into the share, sent with its edit under the share's
/// rights"; an edit of the share's own file in its folder goes up through
/// the pair; and a file the person makes in the share's folder is
/// created in the share.
#[test]
fn review8_companion_the_mounts_own_content_is_sent() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, WriteOp};
    let t = run(
        &review8_case_b(
            "Team",
            "own",
            "\"Desk\" edit \"Team/t\" c15\n\"Desk\" create \"Team/u\" c16\n",
        ),
        Mutant::None,
    );
    let done = |want: &dyn Fn(&RequestKind) -> bool| {
        t.steps.iter().any(|s| {
            matches!(
                &s.event,
                Event::Engine {
                    action: EngineAction::Request(Request { kind, outcome: Outcome::Done }),
                    ..
                } if want(kind)
            )
        })
    };
    assert!(
        done(&|k| matches!(k, RequestKind::Write(w)
            if w.path == "d2/n2" && w.op == WriteOp::Move("n5/n2".into()))),
        "the move into the share was not sent"
    );
    assert!(
        done(&|k| matches!(k, RequestKind::Upload { path, hash, .. }
            if path == "n5/t" && hash == "c15")),
        "the share's edit was not sent"
    );
    assert!(
        done(&|k| matches!(k, RequestKind::Upload { path, hash, .. }
            if path == "n5/u" && hash == "c16")),
        "the share's new file was not sent"
    );
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{}", all_found(&t));
    let end = &t.steps.last().expect("steps").after;
    for (path, hash) in [("n5/n2", "c4"), ("n5/t", "c15"), ("n5/u", "c16")] {
        assert_eq!(
            end.server.tree.hash_at(path).map(String::as_str),
            Some(hash),
            "{path}"
        );
    }
}

/// The review of 2026-12-05 (the model's third stretch), its finding 2:
/// the lead's ruling on seed 21301 makes a quota listing on another
/// upload of the same owner true "from the moment the device received a
/// 507 for that owner until its retry is due". The checker kept the 507
/// for the rest of the run, so an edit listed `refused:quota` long after,
/// and never sent, passed although an upload of the device in that mount
/// had got through since. Desk receives a 507 for `f1` (Hearth goes on
/// refusing it); with `between` its person then makes `g1`, whose upload
/// gets through; then edits `f2`. The run of an engine that lists `f2`
/// `refused:quota` on both sides and sends nothing more.
fn review8_quota_listed(between: &str) -> Trace {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Step};
    let text = format!(
        "hearth-sync-scenario 2\nseed 81\ndevice \"Desk\" ext4 +0\n---\n\
         web create \"f1\" c1\nweb create \"f2\" c2\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" edit \"f1\" c4\nadmin refuse \"f1\" quota\nfault \"Desk\" online\n\
         settle\n{between}\"Desk\" edit \"f2\" c6\nsettle\n"
    );
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    // The 507 the device received for `f1`, at the second settled point
    // (the stand-in knows the refusal ahead and does not send it).
    let settled: Vec<usize> = t
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s.event, Event::Settled))
        .map(|(i, _)| i)
        .collect();
    let at = settled[1];
    let entry = t.steps[at].after.server.tree.id_at("f1");
    let refused = EngineAction::Request(Request {
        kind: RequestKind::Upload {
            path: "f1".into(),
            entry,
            hash: "c4".into(),
        },
        outcome: Outcome::Refused(507, "quota".into()),
    });
    review8_put(&mut t, at, refused, &|_| {});
    // Cut after the person's edit of `f2`: the engine lists it and
    // settles without sending it.
    let last = t
        .steps
        .iter()
        .rposition(|s| !matches!(s.event, Event::Engine { .. } | Event::Settled))
        .expect("the edit of f2");
    t.steps.truncate(last + 1);
    let mut after = t.steps[last].after.clone();
    let d = after.devices.get_mut("Desk").expect("the device");
    for at in [ListedAt::Device("f2".into()), ListedAt::Hearth("f2".into())] {
        d.listed.insert(at, "refused:quota".into());
    }
    t.steps.push(Step::new(
        Event::Engine {
            device: "Desk".into(),
            action: EngineAction::Note("commit".into()),
        },
        after.clone(),
    ));
    t.steps.push(Step::new(Event::Settled, after));
    t
}

/// Whether `t` reports `f2`'s listing as untrue.
fn review8_f2_listing_untrue(t: &Trace) -> bool {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .any(|v| {
            v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("f2")
                && v.expected.contains("a listing reason the documents give")
        })
}

#[test]
fn review8_a_507_of_long_ago_makes_no_later_quota_listing_true() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind};
    let t = review8_quota_listed("\"Desk\" create \"g1\" c7\nsettle\n");
    // The upload of `g1` got through after the 507.
    assert!(
        t.steps.iter().any(|s| matches!(&s.event,
            Event::Engine { action: EngineAction::Request(Request {
                kind: RequestKind::Upload { path, .. }, outcome: Outcome::Done }), .. }
            if path == "g1")),
        "g1 was not sent"
    );
    assert!(review8_f2_listing_untrue(&t), "{}", all_found(&t));
}

/// The ruling's own case, its control: the edit of `f2` right after the
/// 507, with no upload carried out between, waits listed, and nothing is
/// found.
#[test]
fn review8_companion_a_quota_listing_right_after_the_507_is_true() {
    let t = review8_quota_listed("");
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(found.is_empty(), "{}", all_found(&t));
}

/// The simulator's seed 43 (and 21101): the world's judge found a
/// conflict copy of a conflict copy on Hearth, and the model's I9 passed
/// it: I9 checked a copy's name only for its form and its device. The
/// lead's ruling (MQ10, seeds 21101 and 43): "never a marker inside a
/// marker". Both sides edit `f`; the engine's one copy is then shown
/// named as a copy of a copy, on Hearth, on the device and in its synced
/// tree.
const COPY_OF_A_COPY: &str = "hearth-sync-scenario 2\nseed 43\ndevice \"Desk\" ext4 +0\n---\n\
    web create \"NAME\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"NAME\" c2\n\
    web edit \"NAME\" c3\nfault \"Desk\" online\nsettle\n";

/// The paths at the end of `t` on Hearth that read as conflict copies.
fn conflict_copies_on_hearth(t: &Trace) -> Vec<String> {
    t.steps
        .last()
        .expect("a step")
        .after
        .server
        .tree
        .entries
        .keys()
        .filter(|p| p.contains(" (conflict "))
        .cloned()
        .collect()
}

/// The run of `text` (one conflict copy) by an engine that names its
/// copy as one made beside a copy of the file the engine named: the copy
/// renamed so in every snapshot and every request that names it. With
/// the copy's name. `original`: the file's own name, never the copy.
fn copy_named_twice(text: &str, original: &str) -> (Trace, String) {
    use hearth_sync_model::trace::{Request, RequestKind};
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let mut copies = conflict_copies_on_hearth(&t);
    copies.retain(|p| p != original);
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = copies[0].clone();
    let twice = copy.replacen(
        " (conflict ",
        " (conflict Desk, 2026-11-25 14.03.01) (conflict ",
        1,
    );
    let rename = |tree: &Shared| {
        edited(tree, |t| {
            if let Some(k) = t.entries.remove(&copy) {
                t.entries.insert(twice.clone(), k);
            }
            if let Some(id) = t.ids.remove(&copy) {
                t.ids.insert(twice.clone(), id);
            }
        })
    };
    for step in &mut t.steps {
        let s = &mut step.after;
        s.server.tree = rename(&s.server.tree);
        for d in s.devices.values_mut() {
            d.tree = rename(&d.tree);
            d.synced = rename(&d.synced);
        }
        if let Event::Engine {
            action: EngineAction::Request(Request { kind, .. }),
            ..
        } = &mut step.event
        {
            match kind {
                RequestKind::Upload { path, .. } if *path == copy => path.clone_from(&twice),
                RequestKind::Write(w) if w.path == copy => w.path.clone_from(&twice),
                _ => {}
            }
        }
    }
    (t, twice)
}

#[test]
fn sim_43_a_conflict_copy_of_a_conflict_copy_is_reported() {
    // With the exact window, and with a lost database before the device
    // comes back (a resync's row A, as in seed 43: no exact outcome).
    let lost = COPY_OF_A_COPY.replace(
        "fault \"Desk\" online\n",
        "fault \"Desk\" db-deleted\nfault \"Desk\" online\n",
    );
    for text in [COPY_OF_A_COPY.to_string(), lost] {
        let text = text.replace("NAME", "f");
        let right = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        assert_eq!(
            check_trace(&right, &CheckConfig::plan_defaults()),
            vec![],
            "{}",
            all_found(&right)
        );
        let (wrong, twice) = copy_named_twice(&text, "f");
        assert!(
            check_trace(&wrong, &CheckConfig::plan_defaults())
                .iter()
                .any(|v| v.guarantee == Guarantee::I9
                    && v.path.as_deref() == Some(twice.as_str())
                    && v.expected
                        .starts_with("no conflict copy of a conflict copy")),
            "{text}{twice}\n{}",
            all_found(&wrong)
        );
    }
}

/// Its companion: a file the person named like a conflict copy is
/// theirs. A conflict on it makes one copy beside it, named (as every
/// copy, the lead on the ninth review's finding 5) from the name with its
/// marker taken off: one marker; the stand-in's run passes. (Changed as
/// that ruling requires: before, the copy carried a second marker.) A
/// device cannot tell who named a file, and a copy that carries a second
/// marker after the name the person typed passes I9 (the exact outcome
/// holds it to the one-marker name).
#[test]
fn sim_43_companion_a_copy_of_a_file_the_person_named_like_a_copy_passes() {
    let name = "g (conflict Desk, 2026-11-25 14.03.01)";
    let text = COPY_OF_A_COPY.replace("NAME", name);
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let copies = conflict_copies_on_hearth(&t);
    assert_eq!(copies.len(), 2, "{copies:?}");
    assert!(
        copies.iter().all(|p| p.matches(" (conflict ").count() == 1),
        "{copies:?}"
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    let (twice, at) = copy_named_twice(&text, name);
    assert_eq!(at.matches(" (conflict ").count(), 2, "{at}");
    let i9: Vec<_> = check_trace(&twice, &CheckConfig::plan_defaults())
        .into_iter()
        .filter(|v| v.guarantee == Guarantee::I9)
        .collect();
    assert_eq!(i9, vec![], "{at}");
}

/// The lead's ruling of 2026-12-05 on a write refused 403
/// `no_permission` against the rights the device holds (the simulator's
/// scenes `races/rights-edit-*-back`; R46 as written): "the device reads
/// the mounts again at once, one read a refusal, and plans on that
/// answer"; "`read_only` listed for a file whose mount, by the last
/// mounts answer the device received, allows the write, with no mounts
/// request after the 403, is a finding". Offline, Desk's person edits
/// `Team/x`; the share's owner then makes it read-only.
const RIGHTS_403: &str = "hearth-sync-scenario 2\nseed 403\ndevice \"Desk\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/x\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"Team/x\" c2\n\
    admin share-perms \"Team\" 1\nfault \"Desk\" online\nsettle\n";

/// The stand-in's run of [`RIGHTS_403`] (the edit the rights refuse is
/// kept as a conflict copy listed `read_only_create`, R9), with Desk's
/// upload of the edit refused 403 `no_permission` put in: `before_read`
/// before its mounts request (against the rights it held, all of them),
/// or after it (against the rights it had just read); with `read` false
/// that mounts request taken out (the device's last).
fn rights_403(before_read: bool, read: bool) -> Trace {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind};
    let mut t = run(
        &Scenario::parse(RIGHTS_403).expect("the scenario"),
        Mutant::None,
    );
    let is_read = |s: &hearth_sync_model::trace::Step| {
        matches!(&s.event, Event::Engine { device, action: EngineAction::Request(Request {
            kind: RequestKind::Mounts, .. }) } if device == "Desk")
    };
    let mounts = t.steps.iter().rposition(is_read).expect("the mounts read");
    let entry = t.steps[mounts].after.server.tree.id_at("Team/x");
    let refused = EngineAction::Request(Request {
        kind: RequestKind::Upload {
            path: "Team/x".into(),
            entry,
            hash: "c2".into(),
        },
        outcome: Outcome::Refused(403, "no_permission".into()),
    });
    review8_put(
        &mut t,
        if before_read { mounts } else { mounts + 1 },
        refused,
        &|_| {},
    );
    if !read {
        let at = t.steps.iter().rposition(is_read).expect("the mounts read");
        t.steps.remove(at);
    }
    t
}

#[test]
fn ruling_403_a_refusal_against_held_rights_is_followed_by_a_mounts_read() {
    // The stand-in reads the mounts at its round and plans the edit on
    // the rights it read: nothing found.
    let t = run(
        &Scenario::parse(RIGHTS_403).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // Refused against all the rights it held, then the mounts read: as
    // the ruling has it.
    let right = rights_403(true, true);
    assert_eq!(
        check_trace(&right, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&right)
    );
    // Refused against rights it had just read (read-only): no read is
    // owed, and none follows (its one read is before the refusal).
    let explained = rights_403(false, true);
    assert_eq!(
        check_trace(&explained, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&explained)
    );
}
/// Its finding: refused against the rights it held, and the edit listed
/// for rights (as its conflict copy) with no mounts read after the
/// refusal.
#[test]
fn ruling_403_read_only_listed_with_no_mounts_read_after_the_refusal_is_reported() {
    let wrong = rights_403(true, false);
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v
                    .path
                    .as_deref()
                    .is_some_and(|p| p.starts_with("Team/x (conflict Desk, "))
                && v.expected.starts_with(
                    "after a 403 no_permission against the rights the device holds, the mounts read again"
                )),
        "{}",
        all_found(&wrong)
    );
}

/// The lead's ruling of 2026-12-05 on an unread file: "while a file is
/// unread (the disk refuses the read), Hearth's different entry at its
/// name is a listed `name_clash` beside the file's own listing; two
/// listings on one path are two items ... when the read succeeds, equal
/// content is one item, different a conflict copy sent and Hearth's file
/// at the name". Lap's database is lost while a program holds `f` open;
/// `hearth` is what the web does meanwhile (an edit, or nothing).
fn unread_scene(hearth: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 90\ndevice \"Lap\" ext4 +0\n---\n\
         web create \"f\" c1\nsettle\nfault \"Lap\" in-use \"f\"\nfault \"Lap\" db-deleted\n\
         {hearth}settle\nfault \"Lap\" in-use-end \"f\"\nsettle\n"
    )
}

#[test]
fn ruling_unread_a_file_and_hearths_entry_at_its_name_are_two_listed_items() {
    for (hearth, at_the_end) in [
        // Different: the file's content goes up as a conflict copy and
        // Hearth's file comes down at the name.
        (
            "web edit \"f\" c2\n",
            vec![("f", "c2"), ("f (conflict Lap", "c1")],
        ),
        // Equal: one item.
        ("", vec![("f", "c1")]),
    ] {
        let text = unread_scene(hearth);
        let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
        assert_eq!(
            check_trace(&t, &CheckConfig::plan_defaults()),
            vec![],
            "{text}{}",
            all_found(&t)
        );
        // While unread: two listings, no row.
        assert_eq!(
            listed_at_settled(&t, 1, "Lap"),
            vec![
                (ListedAt::Device("f".into()), "in_use".into()),
                (ListedAt::Hearth("f".into()), "name_clash".into()),
            ],
            "{text}"
        );
        let (_, lap) = trees_at_settled(&t, 1, "Lap");
        assert_eq!(lap.hash_at("f").map(String::as_str), Some("c1"));
        // Read: what the ruling says.
        let (hearth_end, lap_end) = trees_at_settled(&t, 2, "Lap");
        assert_eq!(hearth_end.entries, lap_end.entries, "{text}");
        assert_eq!(hearth_end.entries.len(), at_the_end.len(), "{text}");
        for (path, hash) in at_the_end {
            assert!(
                hearth_end
                    .entries
                    .iter()
                    .any(|(p, k)| p.starts_with(path) && k.hash().is_some_and(|h| h == hash)),
                "{text}{path} {hash}: {:?}",
                hearth_end.entries
            );
        }
    }
}

/// The run of [`unread_scene`] (Hearth's edit) by an engine that, while
/// `f` is unread, lists Hearth's entry `in_use` as the file's own, and
/// with `row` also records a synced row for it (the stand-in's run
/// before the ruling was built: it took the disk's content as read).
fn unread_taken_as_the_files_own(row: bool) -> Trace {
    let mut t = run(
        &Scenario::parse(&unread_scene("web edit \"f\" c2\n")).expect("the scenario"),
        Mutant::None,
    );
    // (The row of `f` as it was before the database was lost.)
    let first = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    let synced_before = t.steps[first].after.devices["Lap"].synced.clone();
    for step in &mut t.steps {
        let d = step.after.devices.get_mut("Lap").expect("the device");
        let at = ListedAt::Hearth("f".into());
        if d.listed.get(&at).map(String::as_str) != Some("name_clash") {
            continue;
        }
        d.listed.insert(at, "in_use".into());
        if row {
            d.synced = synced_before.clone();
        }
    }
    t
}

/// Its companions: Hearth's entry listed `in_use` as the file's own with
/// no row that says so is untrue. A row recorded for the file in use is
/// no I3 finding since the lead's ruling on the simulator's seed 22967:
/// "in use" is per operation, the fault refuses writes only, and the
/// engine may take a row up from a read that got through (before, R27
/// held every file in use unread).
#[test]
fn ruling_unread_companion_the_entry_taken_for_the_files_own_is_reported() {
    let listed = unread_taken_as_the_files_own(false);
    assert!(
        check_trace(&listed, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("f")
                && v.found == "Hearth(\"f\") listed as \"in_use\""),
        "{}",
        all_found(&listed)
    );
    let recorded = unread_taken_as_the_files_own(true);
    assert!(
        !check_trace(&recorded, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I3 && v.path.as_deref() == Some("f")),
        "{}",
        all_found(&recorded)
    );
}

/// A volume without birth times (the simulator's `nfs`: an ext4 server's
/// names, no birth times, a freed number handed out again). A mount's
/// folder on Lap, `Team`, holds `a`; offline the person does `acts`;
/// online, Lap syncs. The model reads `nfs` scenes, and where the exact
/// reading of the person's acts finds an engine wrong, the readings the
/// volume leaves open are tried (docs/core-design.md's five limits;
/// `hearth_sync_model::readings`).
fn nfs_scene(volume: &str, acts: &str) -> Scenario {
    let text = format!(
        "hearth-sync-scenario 2\nseed 95\ndevice \"Lap\" {volume} +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web create \"Team/a\" c1\nsettle\nfault \"Lap\" offline\n{acts}fault \"Lap\" online\nsettle\n"
    );
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The folder deleted and made again with a new file in it.
const MADE_AGAIN: &str =
    "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/n\" c5\n";
/// The known file deleted and a new file made in the folder kept.
const EMPTIED_AND_NEW: &str = "\"Lap\" delete \"Team/a\"\n\"Lap\" create \"Team/n\" c5\n";

/// The stand-in's run of `base`'s acts (one reading) told with `told`'s
/// acts (the other) on `volume`: the engine of the one reading, the
/// person's acts of the other; the disk the same at the end of the acts.
fn told_with_other_acts(volume: &str, base: &str, told: &str) -> Trace {
    let run_of = |acts: &str| run(&nfs_scene(volume, acts), Mutant::None);
    let (b, o) = (run_of(base), run_of(told));
    // The acts: the steps between Lap's going offline and coming back,
    // each an act of its person (no look of its engine between).
    let block = |t: &Trace| {
        let at = |want: &hearth_sync_model::scenario::FaultOp| {
            t.steps
                .iter()
                .position(|s| matches!(&s.event, Event::Fault { fault, .. } if fault == want))
                .expect("the fault")
        };
        let from = at(&hearth_sync_model::scenario::FaultOp::Offline) + 1;
        let to = at(&hearth_sync_model::scenario::FaultOp::Online);
        assert!(
            t.steps[from..to]
                .iter()
                .all(|s| matches!(s.event, Event::Person { .. })),
            "{:?}",
            t.steps[from..to]
                .iter()
                .map(|s| &s.event)
                .collect::<Vec<_>>()
        );
        (from, to)
    };
    let ((bf, bt), (of, ot)) = (block(&b), block(&o));
    // (The same disk at the end of the acts, but for the times the
    // person's clock gave: the last act leaves the base's.)
    let end = b.steps[bt - 1].after.devices["Lap"].tree.clone();
    let same = |t: &Shared| {
        t.entries
            .iter()
            .map(|(p, k)| (p.clone(), k.hash().cloned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(same(&end), same(&o.steps[ot - 1].after.devices["Lap"].tree));
    let mut steps = b.steps[..bf].to_vec();
    for (j, s) in o.steps[of..ot].iter().enumerate() {
        let mut after = b.steps[bf - 1].after.clone();
        after.devices.get_mut("Lap").expect("Lap").tree = if of + j + 1 == ot {
            end.clone()
        } else {
            s.after.devices["Lap"].tree.clone()
        };
        steps.push(hearth_sync_model::trace::Step::new(s.event.clone(), after));
    }
    steps.extend(b.steps[bt..].iter().cloned());
    Trace { steps, ..b }
}

#[test]
fn nfs_a_volume_without_birth_times_is_read_with_ext4_names() {
    let sc = nfs_scene("nfs", "\"Lap\" create \"Team/A\" c2\n");
    assert_eq!(sc.devices[0].volume, hearth_sync_model::name::Volume::Nfs);
    assert!(!sc.devices[0].volume.has_birth_times());
    // `A` beside `a`: two names, as on ext4.
    let t = run(&sc, Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("Team/a").map(String::as_str),
        Some("c1")
    );
    assert_eq!(
        end.server.tree.hash_at("Team/A").map(String::as_str),
        Some("c2")
    );
    for acts in [MADE_AGAIN, EMPTIED_AND_NEW] {
        let t = run(&nfs_scene("nfs", acts), Mutant::None);
        assert_eq!(
            check_trace(&t, &CheckConfig::plan_defaults()),
            vec![],
            "{acts}{}",
            all_found(&t)
        );
    }
}

/// Limits 1, 2, 4 and 5: the mount's folder made again between two looks
/// read as the known one. Limit 2: made again holding a file under a
/// name the mount had (`a`), read as `a` edited in the known folder. On
/// ext4 that is wrong (the person's new folder enters the share); on NFS
/// it is a reading the plan accepts. (This test once told the folder
/// made again with only a new name, `n`, and passed it: that is limit 3,
/// the person's folder, the ninth review's finding 1, below.)
#[test]
fn nfs_a_mounts_folder_made_again_may_be_read_as_the_known_one() {
    const EDITED: &str = "\"Lap\" edit \"Team/a\" c5\n";
    const MADE_AGAIN_WITH_A: &str =
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/a\" c5\n";
    // (On ext4 the person's new folder's file sent into the mount.)
    let ext4 = told_with_other_acts("ext4", EDITED, MADE_AGAIN_WITH_A);
    assert!(
        review8_into_the_mount_at(&ext4, "Team/a"),
        "{}",
        all_found(&ext4)
    );
    let nfs = told_with_other_acts("nfs", EDITED, MADE_AGAIN_WITH_A);
    assert_eq!(
        check_trace(&nfs, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&nfs)
    );
    assert!(!hearth_sync_model::readings::readings(&nfs).is_empty());
}

/// The ninth review's finding 1: a mount's folder made again with only
/// new names was read as the known folder on NFS (its files deleted on
/// Hearth, the person's new file sent into the share, 0 findings). That
/// disk is limit 3: made again, the person's; reported as on ext4.
#[test]
fn review9_finding_1_a_mounts_folder_made_again_with_only_new_names_is_the_persons() {
    for volume in ["ext4", "nfs"] {
        let t = told_with_other_acts(volume, EMPTIED_AND_NEW, MADE_AGAIN);
        assert!(
            review8_into_the_mount_at(&t, "Team/n"),
            "{volume}: {}",
            all_found(&t)
        );
    }
}

/// The conditions of limit 3's reading (the ninth review: three mutants
/// no test noticed), each a run the reading must not pass on NFS: an
/// engine that stops the mount as made again (listed `mount_place_taken`)
/// where the person renamed a known file (known by its number), kept a
/// known name beside a new one, or put the first file into a mount
/// synced empty.
#[test]
fn review9_limit_3_is_read_only_where_every_known_name_went() {
    let made_again =
        |files: &str| format!("\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n{files}");
    let stopped = |t: &Trace| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| {
                v.guarantee == Guarantee::I10
                    && v.path.as_deref() == Some("Team")
                    && v.found == "Device(\"Team\") listed as \"mount_place_taken\""
            })
    };
    for (told, files) in [
        // A known file renamed.
        (
            "\"Lap\" rename \"Team/a\" \"Team/n\"\n",
            "\"Lap\" create \"Team/n\" c1\n",
        ),
        // A known name kept, a new one beside it.
        (
            "\"Lap\" create \"Team/n\" c5\n",
            "\"Lap\" create \"Team/a\" c1\n\"Lap\" create \"Team/n\" c5\n",
        ),
    ] {
        let t = told_with_other_acts("nfs", &made_again(files), told);
        assert!(stopped(&t), "{told}: {}", all_found(&t));
    }
    // The first file put into a mount synced empty.
    let empty_mount = |acts: &str| {
        let text = format!(
            "hearth-sync-scenario 2\nseed 95\ndevice \"Lap\" nfs +0\n\
             mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
             settle\nfault \"Lap\" offline\n{acts}fault \"Lap\" online\nsettle\n"
        );
        Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
    };
    let t = told_on(
        &empty_mount,
        &made_again("\"Lap\" create \"Team/n\" c5\n"),
        "\"Lap\" create \"Team/n\" c5\n",
    );
    assert!(stopped(&t), "{}", all_found(&t));
}

/// Limit 3: every known file of the mount's folder gone and only new
/// names there, the folder never deleted, read as made again (the mount
/// stops, listed). On ext4 that is wrong; on NFS a reading the plan
/// accepts.
#[test]
fn nfs_a_mounts_folder_with_only_new_names_may_be_read_as_made_again() {
    // (On ext4 the folder is the known one: its listing as the person's
    // folder at the mount's place is untrue.)
    let ext4 = told_with_other_acts("ext4", MADE_AGAIN, EMPTIED_AND_NEW);
    assert!(
        check_trace(&ext4, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("Team")
                && v.found == "Device(\"Team\") listed as \"mount_place_taken\""),
        "{}",
        all_found(&ext4)
    );
    let nfs = told_with_other_acts("nfs", MADE_AGAIN, EMPTIED_AND_NEW);
    assert_eq!(
        check_trace(&nfs, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&nfs)
    );
}

/// The lead's ruling of 2026-12-05 on R18 and R46 (the engine review's
/// scene `rc10_a5`): a person's rename that Hearth refuses 403
/// `no_permission` while the rights the device holds allow it: "the
/// device reads the mounts again at once, one read per refusal, and
/// plans on that answer"; rights confirmed gone, R18 (undone). The
/// finding: undone with no mounts request after the 403. Offline, Lap's
/// person renames `Team/f`; the share's owner then takes the rights to
/// move away.
const RIGHTS_403_MOVE: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    admin share-perms \"Team\" 1\nfault \"Lap\" online\nsettle\n";

/// The stand-in's run of [`RIGHTS_403_MOVE`] (it reads the mounts and
/// undoes the rename, R18) with Lap's move refused 403 `no_permission`
/// put in before its mounts read (against the rights it held, all of
/// them); with `read` false that read taken out.
fn rights_403_move(read: bool) -> Trace {
    rights_403_move_with(read, false, false)
}

/// As [`rights_403_move`], and with `back` the share's rights given back
/// before Lap's mounts read (its answer gives the rights the move needs,
/// the simulator's `races/rights-*-back`), with `again` a second 403 for
/// the move after that read.
fn rights_403_move_with(read: bool, back: bool, again: bool) -> Trace {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Write, WriteOp};
    let mut t = run(
        &Scenario::parse(RIGHTS_403_MOVE).expect("the scenario"),
        Mutant::None,
    );
    let is_read = |s: &hearth_sync_model::trace::Step| {
        matches!(&s.event, Event::Engine { device, action: EngineAction::Request(Request {
            kind: RequestKind::Mounts, .. }) } if device == "Lap")
    };
    let mounts = t.steps.iter().rposition(is_read).expect("the mounts read");
    let entry = t.steps[mounts].after.server.tree.id_at("Team/f");
    let refused = EngineAction::Request(Request {
        kind: RequestKind::Write(Write {
            op: WriteOp::Move("Team/g".into()),
            path: "Team/f".into(),
            entry,
            condition: None,
            before: Some("c1".into()),
            epochs: None,
        }),
        outcome: Outcome::Refused(403, "no_permission".into()),
    });
    let mut at = mounts;
    // (A step of Lap's own: `review8_put` names Desk.)
    let after = t.steps[at - 1].after.clone();
    t.steps.insert(
        at,
        hearth_sync_model::trace::Step::new(
            Event::Engine {
                device: "Lap".into(),
                action: refused,
            },
            after,
        ),
    );
    at += 1;
    if back {
        for step in &mut t.steps[at..] {
            if let Some(m) = step.after.server.mounts.get_mut("Team") {
                m.perms = 31;
            }
        }
    }
    if again {
        let refused_again = t.steps[at - 1].event.clone();
        let after = t.steps[at].after.clone();
        t.steps.insert(
            at + 1,
            hearth_sync_model::trace::Step::new(refused_again, after),
        );
    }
    if !read {
        t.steps.remove(at);
    }
    t
}

#[test]
fn ruling_403_move_a_refused_rename_is_undone_after_a_mounts_read() {
    let t = run(
        &Scenario::parse(RIGHTS_403_MOVE).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // R18: the rename undone, nothing of it on Hearth.
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.devices["Lap"]
            .tree
            .hash_at("Team/f")
            .map(String::as_str),
        Some("c1")
    );
    assert_eq!(
        end.server.tree.hash_at("Team/f").map(String::as_str),
        Some("c1")
    );
    let right = rights_403_move(true);
    assert_eq!(
        check_trace(&right, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&right)
    );
}

/// Its finding: refused against the rights it held, and undone with no
/// mounts read after the refusal.
#[test]
fn ruling_403_move_undone_with_no_mounts_read_after_the_refusal_is_reported() {
    let wrong = rights_403_move(false);
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.path.as_deref() == Some("Team/g")
                && v.expected.starts_with(
                    "a move refused 403 no_permission against the rights the device holds is undone only after"
                )
                && v.found.ends_with("no mounts answer since the refusal")),
        "{}",
        all_found(&wrong)
    );
}

/// The same ruling's other half: the mounts read after the 403 gives the
/// rights the move needs (the owner gave them back): "Rights allow the
/// move: the device sends it again". Undone all the same, that is the
/// finding; undone after a second 403 against the rights just confirmed
/// is R18's ("undone by R18. No timer").
#[test]
fn ruling_403_move_undone_although_the_read_confirms_the_rights_is_reported() {
    use hearth_sync_model::check::check_moves_undone_unread;
    let confirmed = rights_403_move_with(true, true, false);
    let found = check_moves_undone_unread(&confirmed);
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I10
            && v.path.as_deref() == Some("Team/g")
            && v.found.ends_with("the mounts answer since the refusal gives the rights the move needs, and no second refusal came")),
        "{found:?}"
    );
    let twice = rights_403_move_with(true, true, true);
    assert_eq!(check_moves_undone_unread(&twice), vec![]);
    // (The rule's other inputs: refused once against rights then taken
    // away, the undo is R18's.)
    assert_eq!(check_moves_undone_unread(&rights_403_move(true)), vec![]);
}

/// The eighth review's note 5: the kept folder's row was excused at any
/// path while the device listed some folder `kept_for_ignored`. The row
/// excused is that folder's own (at its place, or one its person moved
/// it from). Seed 21407's scene with a file `x` synced beside it, whose
/// synced row is shown as the gone folder's: a stale row the kept folder
/// `trailing.` (once `d2`) does not answer for.
#[test]
fn review8_note_5_a_kept_folder_excuses_its_own_row_only() {
    let text = SEED_21407.replace(
        "web create \"d2/f7.txt\" c4\n",
        "web create \"d2/f7.txt\" c4\nweb create \"x\" c50\n",
    );
    let sc = Scenario::parse(&text).expect("the scenario");
    let folder = run(&sc, Mutant::None)
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled))
        .and_then(|s| s.after.devices["Lap"].synced.id_at("d2"))
        .expect("the folder's entry");
    let t = last_settled_changed(&sc, |s| {
        let lap = s.devices.get_mut("Lap").expect("the device");
        assert!(lap.tree.hash_at("x").is_some_and(|h| h == "c50"));
        assert!(lap.listed.values().any(|why| why == "kept_for_ignored"));
        lap.synced = edited(&lap.synced, |t| {
            t.entries.insert("x".into(), Kind::Folder);
            t.ids.insert("x".into(), folder);
        });
    });
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8
                && v.path.as_deref() == Some("x")
                && v.expected.starts_with("the synced tree to record")),
        "{}",
        all_found(&t)
    );
}

/// The eighth review's note 6: the ruling of 2026-12-05 on a FOLDER
/// Hearth moves into a folder the device cannot hold ("stays at its
/// synced place with what is in it, listed `other_name`, its contents
/// syncing by identity") had a decision-table test only. The checker's
/// side: the folder `g` moved by the web into `what?` (FAT cannot hold
/// the name) stays on Phone-1 with `k.txt`; a device that takes them away
/// instead is reported.
const FOLDER_INTO_AN_UNHELD_FOLDER: &str = r#"hearth-sync-scenario 2
seed 20984
device "Phone-1" fat -18000
---
web mkdir "g"
web create "g/k.txt" c5
settle
web mkdir "what?"
web rename "g" "what?/g"
settle
"#;

#[test]
fn review8_note_6_a_folder_moved_into_a_folder_the_device_cannot_hold_stays() {
    let sc = Scenario::parse(FOLDER_INTO_AN_UNHELD_FOLDER).expect("the scenario");
    let t = run(&sc, Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    let (_, phone) = trees_at_settled(&t, 1, "Phone-1");
    assert_eq!(phone.hash_at("g/k.txt").map(String::as_str), Some("c5"));
    // The device that takes the folder and its file away, its listing
    // with them.
    let away = settled_changed(&sc, 1, |s| {
        let phone = s.devices.get_mut("Phone-1").expect("the device");
        phone.tree = edited(&phone.tree, |tree| {
            tree.entries.remove("g/k.txt");
            tree.entries.remove("g");
        });
        phone.listed.retain(|at, _| at.path() != "g");
    });
    assert!(
        check_trace(&away, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8
                && v.path.as_deref() == Some("what?/g/k.txt")
                && v.expected.starts_with("an item this device synced that Hearth moved into a folder it cannot hold stays")),
        "{}",
        all_found(&away)
    );
    // And so it is with no listing left but the folder's (the model's
    // reading before the ruling, which nothing reported).
    let old_reading = settled_changed(&sc, 1, |s| {
        let phone = s.devices.get_mut("Phone-1").expect("the device");
        phone.tree = edited(&phone.tree, |tree| {
            tree.entries.remove("g/k.txt");
            tree.entries.remove("g");
        });
        phone.listed.retain(|at, _| at.path() == "what?");
    });
    assert!(
        check_trace(&old_reading, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("what?/g")),
        "{}",
        all_found(&old_reading)
    );
}

/// The unread file's ruling on a denied path (the lead, 2026-12-05: "the
/// disk refuses the read"): Lap's database is lost while its disk denies
/// the folder `d`; the web edits `d/f`; later Lap's person moves the file
/// out of the denied place, where it is read: its content, unknown to the
/// engine, goes up, and Hearth's file stays.
const UNREAD_DENIED: &str = "hearth-sync-scenario 2\nseed 91\ndevice \"Lap\" ext4 +0\n---\n\
    web mkdir \"d\"\nweb create \"d/f\" c1\nsettle\nfault \"Lap\" deny \"d\"\nfault \"Lap\" db-deleted\n\
    web edit \"d/f\" c2\nsettle\n\"Lap\" rename \"d/f\" \"g\"\nsettle\n";

#[test]
fn ruling_unread_a_file_under_a_denied_path_keeps_its_content_until_read() {
    let t = run(
        &Scenario::parse(UNREAD_DENIED).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    let end = &t.steps.last().expect("a step").after.server.tree;
    assert_eq!(end.hash_at("g").map(String::as_str), Some("c1"));
    assert_eq!(end.hash_at("d/f").map(String::as_str), Some("c2"));
}

/// E36's inversion on a volume without birth times (the lead, 2026-12-05,
/// sync.md 3.4 rule 3: "Where no birth time exists, only the known-child
/// test applies. A child that moved out is never evidence"). Folders
/// `A/B` with `A/B/f` (and with `extra`, more in `A`); offline Lap's
/// person makes `B/A` of `A/B`.
fn inversion_scene(volume: &str, extra: &str, acts: &str) -> Scenario {
    let text = format!(
        "hearth-sync-scenario 2\nseed 96\ndevice \"Lap\" {volume} +0\n---\n\
         web mkdir \"A\"\nweb mkdir \"A/B\"\nweb create \"A/B/f\" c1\n{extra}settle\n\
         fault \"Lap\" offline\n{acts}fault \"Lap\" online\nsettle\n"
    );
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The run of `base`'s acts told with `told`'s (see
/// [`told_with_other_acts`]), on [`inversion_scene`].
fn inversion_told(volume: &str, extra: &str, base: &str, told: &str) -> Trace {
    told_on(&|acts| inversion_scene(volume, extra, acts), base, told)
}

/// The run of `scene` with `base`'s acts (Lap's, between its going
/// offline and coming back) told with `told`'s: the engine of the one,
/// the person's acts of the other.
fn told_on(scene: &dyn Fn(&str) -> Scenario, base: &str, told: &str) -> Trace {
    let run_of = |acts: &str| run(&scene(acts), Mutant::None);
    let (b, o) = (run_of(base), run_of(told));
    let block = |t: &Trace| {
        let at = |want: &hearth_sync_model::scenario::FaultOp| {
            t.steps
                .iter()
                .position(|s| matches!(&s.event, Event::Fault { fault, .. } if fault == want))
                .expect("the fault")
        };
        let from = at(&hearth_sync_model::scenario::FaultOp::Offline) + 1;
        let to = at(&hearth_sync_model::scenario::FaultOp::Online);
        // (No look of Lap's engine between: the acts and outside events
        // only, an operator's move of a mount among them.)
        assert!(
            t.steps[from..to]
                .iter()
                .all(|s| matches!(s.event, Event::Person { .. } | Event::Admin(_)))
        );
        (from, to)
    };
    let ((bf, bt), (of, ot)) = (block(&b), block(&o));
    let end = b.steps[bt - 1].after.devices["Lap"].tree.clone();
    let names = |t: &Shared| t.entries.keys().cloned().collect::<Vec<_>>();
    assert_eq!(
        names(&end),
        names(&o.steps[ot - 1].after.devices["Lap"].tree)
    );
    let mut steps = b.steps[..bf].to_vec();
    // Hearth as the base's block leaves it at each outside event (the
    // same events in both runs, in the same order).
    let mut hearth = b.steps[bf - 1].after.clone();
    let mut outside = b.steps[bf..bt]
        .iter()
        .filter(|s| matches!(s.event, Event::Admin(_)));
    for (j, s) in o.steps[of..ot].iter().enumerate() {
        if matches!(s.event, Event::Admin(_)) {
            let same = outside.next().expect("the same outside event");
            assert_eq!(format!("{:?}", same.event), format!("{:?}", s.event));
            hearth = same.after.clone();
        }
        let mut after = hearth.clone();
        after.devices.get_mut("Lap").expect("Lap").tree = if of + j + 1 == ot {
            end.clone()
        } else {
            s.after.devices["Lap"].tree.clone()
        };
        steps.push(hearth_sync_model::trace::Step::new(s.event.clone(), after));
    }
    steps.extend(b.steps[bt..].iter().cloned());
    Trace { steps, ..b }
}

/// The simulator's seed 23103 as it shrank (2026-12-06): `Club` lets the
/// person read and create, not update or delete; Hearth's `f6.txt` is
/// edited on the web while offline Lap's person deletes the synced file
/// and makes a new one at its name.
fn s23103_scene(volume: &str, acts: &str) -> Scenario {
    let text = format!(
        "hearth-sync-scenario 2\nseed 23103\ndevice \"Lap\" {volume} +46800\n\
         mount \"Club\" trash=yes versions=no perms=5 at-start=yes kind=share\n---\n\
         web create \"Club/f6.txt\" c3\nsettle\nfault \"Lap\" offline\n\
         web edit \"Club/f6.txt\" c5\n{acts}fault \"Lap\" online\nsettle\n"
    );
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The lead's ruling on seed 23103 (2026-12-06): where the volume tells a
/// new file from an edit (a birth time or file id), the file made at the
/// name of a refused delete is a new item; on a volume without birth
/// times (`nfs`, a freed file number handed to the next new file) the
/// engine may read it as the deleted file's edit. The trace of that
/// reading (the run of the scene with the person's acts told as one edit,
/// with the acts as the person did them) passes there: 3.5's rule for an
/// edit the rights refuse (Hearth's version restored at the name, the
/// edit kept as a conflict copy, which goes up where the person may
/// create) ends where the new item's reading does.
#[test]
fn sim_23103_without_birth_times_the_new_file_may_be_read_as_an_edit() {
    let edit = "\"Lap\" edit \"Club/f6.txt\" c6\n";
    let remade = "\"Lap\" delete \"Club/f6.txt\"\n\"Lap\" create \"Club/f6.txt\" c6\n";
    let t = told_on(&|acts| s23103_scene("nfs", acts), edit, remade);
    assert!(
        t.steps.iter().any(|s| matches!(
            &s.event,
            Event::Person {
                act: hearth_sync_model::scenario::Act::Delete { .. },
                ..
            }
        )),
        "the person's delete is in the trace"
    );
    assert_eq!(all_found(&t), "");
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.server.tree.hash_at("Club/f6.txt").map(String::as_str),
        Some("c5")
    );
    assert!(
        end.server
            .tree
            .entries
            .iter()
            .any(|(p, k)| p.contains("(conflict Lap") && k.hash().map(String::as_str) == Some("c6")),
        "the edit went up as a conflict copy"
    );
}

const INVERSION: &str = "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" rename \"A\" \"B/A\"\n";
const INVERSION_AS_REMADE: &str =
    "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" delete \"A\"\n\"Lap\" mkdir \"B/A\"\n";

/// Read on NFS as `A` deleted and made anew at `B/A`: accepted; on ext4
/// the birth time proves the move, and it is reported.
#[test]
fn nfs_an_inversion_may_read_as_the_folder_deleted_and_made_anew() {
    let is_the_finding = |t: &Trace| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| {
                v.guarantee == Guarantee::I1
                    && v.path.as_deref() == Some("A")
                    && v.found == "a folder deleted that its person did not delete"
            })
    };
    let ext4 = inversion_told("ext4", "", INVERSION_AS_REMADE, INVERSION);
    assert!(is_the_finding(&ext4), "{}", all_found(&ext4));
    let nfs = inversion_told("nfs", "", INVERSION_AS_REMADE, INVERSION);
    assert_eq!(
        check_trace(&nfs, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&nfs)
    );
}

/// Its companions on NFS: `A` still holding a known file when it moved
/// (no inversion: the known child is evidence), deleted and made anew,
/// is reported; so is an inversion read with `A` deleted on Hearth while
/// `B` was still in it there, `B` and its file made anew (a child lost:
/// its entry gone with the delete).
#[test]
fn nfs_companion_a_folder_with_a_known_child_or_a_child_lost_is_reported() {
    let holding = inversion_told(
        "nfs",
        "web create \"A/g\" c2\n",
        "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" delete \"A\"\n\"Lap\" mkdir \"B/A\"\n\"Lap\" create \"B/A/g\" c2\n",
        INVERSION,
    );
    let found = check_trace(&holding, &CheckConfig::plan_defaults());
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I1
            && v.path.as_deref() == Some("A")
            && v.found == "a folder deleted that its person did not delete"),
        "{}",
        all_found(&holding)
    );
    let lost = inversion_told(
        "nfs",
        "",
        "\"Lap\" delete \"A\"\n\"Lap\" mkdir \"B\"\n\"Lap\" create \"B/f\" c1\n\"Lap\" mkdir \"B/A\"\n",
        INVERSION,
    );
    let deleted_with = |t: &Trace| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| {
                v.guarantee == Guarantee::I1
                    && v.path.as_deref() == Some("A/B")
                    && v.expected.starts_with(
                        "a folder deleted on Hearth takes with it only what its person removed",
                    )
            })
    };
    // (No reading passes it, so the exact reading's finding is what is
    // reported: `A`, which the person moved, deleted.)
    assert!(
        check_trace(&lost, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I1
                && v.path.as_deref() == Some("A")
                && v.found == "a folder deleted that its person did not delete"),
        "{}",
        all_found(&lost)
    );
    assert!(
        hearth_sync_model::readings::readings(&lost)
            .iter()
            .all(&deleted_with),
        "the inversion's reading of it loses A/B"
    );
    // (The same on ext4 with the person's own delete of `A` after the
    // move: a fault of the checker's own beside the readings, which
    // passed it.)
    let lost_ext4 = inversion_told(
        "ext4",
        "",
        "\"Lap\" delete \"A\"\n\"Lap\" mkdir \"B\"\n\"Lap\" create \"B/f\" c1\n\"Lap\" mkdir \"B/A\"\n",
        INVERSION_AS_REMADE,
    );
    assert!(deleted_with(&lost_ext4), "{}", all_found(&lost_ext4));
}

/// The lead's ruling on a file moved into the person's folder at a
/// mount's place and edited there, whose entry the web deletes and makes
/// anew at the same path: "row B, then Hearth's keeps the name, the
/// device's becomes exactly one conflict copy uploaded beside it; on the
/// device the file takes the copy's name once inside the held folder and
/// its move waits with the folder."
const HELD_DELETE_AND_RECREATE: &str = "hearth-sync-scenario 2\nseed 98\ndevice \"Desk\" ext4 +0\n\
    mount \"n5\" trash=yes versions=yes perms=31 at-start=no kind=share\n---\n\
    web mkdir \"d2\"\nweb create \"d2/n2\" c4\nsettle\nfault \"Desk\" offline\n\"Desk\" mkdir \"n5\"\n\
    \"Desk\" create \"n5/own\" c14\n\"Desk\" rename \"d2/n2\" \"n5/n2\"\n\"Desk\" edit \"n5/n2\" c9\n\
    admin share-arrive \"n5\"\nweb delete \"d2/n2\"\nweb create \"d2/n2\" c7\nfault \"Desk\" online\nsettle\n";

#[test]
fn ruling_held_delete_and_recreate_the_file_takes_its_copys_name_in_the_held_folder() {
    let t = run(
        &Scenario::parse(HELD_DELETE_AND_RECREATE).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    let end = &t.steps.last().expect("a step").after;
    let copies = |tree: &Shared, folder: &str| -> Vec<(String, Option<String>)> {
        tree.entries
            .iter()
            .filter(|(p, _)| p.starts_with(&format!("{folder}/n2 (conflict Desk, ")))
            .map(|(p, k)| (p.clone(), k.hash().cloned()))
            .collect()
    };
    // Hearth: its new file keeps the name, one copy beside it.
    assert_eq!(
        end.server.tree.hash_at("d2/n2").map(String::as_str),
        Some("c7")
    );
    let on_hearth = copies(&end.server.tree, "d2");
    assert_eq!(on_hearth.len(), 1, "{on_hearth:?}");
    assert_eq!(on_hearth[0].1.as_deref(), Some("c9"));
    // The device: the file under the copy's name, inside the held folder.
    let d = &end.devices["Desk"];
    assert_eq!(d.tree.get("n5/n2"), None, "{:?}", d.tree.entries);
    let on_device = copies(&d.tree, "n5");
    assert_eq!(on_device.len(), 1, "{:?}", d.tree.entries);
    assert_eq!(on_device[0].1.as_deref(), Some("c9"));
    assert_eq!(
        on_device[0].0.strip_prefix("n5/"),
        on_hearth[0].0.strip_prefix("d2/")
    );
}

/// The lead's ruling of 2026-12-05 on MQ12 (the simulator's seed 20619):
/// "MQ12 as written stands (an approved item whose place or content
/// changed after the confirmation counts afresh), but 'changed' binds a
/// device from the moment it has HEARD of the change: a Changes answer
/// it received (or its own look, for a change on its disk). A step it
/// carries out under the approval before that news reached it is
/// covered". Lap pauses for sixty files of `d11` the web replaced while
/// it was away, and its person approves.
fn mq12_heard_scene() -> String {
    let mut text = String::from(
        "hearth-sync-scenario 2\nseed 619\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"d9\"\nweb mkdir \"d11\"\n",
    );
    for i in 0..60 {
        let _ = writeln!(text, "web create \"d11/m{i}\" c{}", 100 + i);
    }
    text.push_str("settle\nfault \"Lap\" offline\n");
    for i in 0..60 {
        let _ = writeln!(text, "web edit \"d11/m{i}\" c{}", 200 + i);
    }
    text.push_str("fault \"Lap\" online\nconfirm \"Lap\"\nsettle\n");
    text
}

/// The stand-in's run of [`mq12_heard_scene`] with the web's move of
/// `d11` to `d9/d11` put in just after Lap's confirmation, before Lap
/// carries out the approved replaces; with `heard`, a changes answer Lap
/// receives right after the move.
fn mq12_moved_under_the_approval(heard: bool) -> Trace {
    use hearth_sync_model::scenario::{Act, Side};
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Step};
    let mut t = run(
        &Scenario::parse(&mq12_heard_scene()).expect("the scenario"),
        Mutant::None,
    );
    let confirmed = t
        .steps
        .iter()
        .position(|s| matches!(&s.event, Event::Confirm { device } if device == "Lap"))
        .expect("the confirmation");
    // The first of Lap's disk changes after it: where the plan starts.
    let first = (confirmed + 1..t.steps.len())
        .find(|&i| {
            matches!(&t.steps[i].event, Event::Engine { device, action: EngineAction::Disk(_) } if device == "Lap")
        })
        .expect("the approved replaces");
    let moved = |tree: &Shared| {
        edited(tree, |t| {
            let renamed = |p: &str| {
                p.strip_prefix("d11")
                    .filter(|rest| rest.is_empty() || rest.starts_with('/'))
                    .map(|rest| format!("d9/d11{rest}"))
            };
            let old: Vec<String> = t
                .entries
                .keys()
                .filter(|p| renamed(p).is_some())
                .cloned()
                .collect();
            for p in old {
                let to = renamed(&p).expect("under d11");
                if let Some(k) = t.entries.remove(&p) {
                    t.entries.insert(to.clone(), k);
                }
                if let Some(id) = t.ids.remove(&p) {
                    t.ids.insert(to, id);
                }
            }
        })
    };
    for s in &mut t.steps[first..] {
        s.after.server.tree = moved(&s.after.server.tree);
    }
    let mut after = t.steps[first - 1].after.clone();
    after.server.tree = moved(&after.server.tree);
    let web_move = Step::new(
        Event::Person {
            side: Side::Web,
            act: Act::Rename {
                from: "d11".into(),
                to: "d9/d11".into(),
            },
            applied: true,
        },
        after.clone(),
    );
    t.steps.insert(first, web_move);
    if heard {
        t.steps.insert(
            first + 1,
            Step::new(
                Event::Engine {
                    device: "Lap".into(),
                    action: EngineAction::Request(Request {
                        kind: RequestKind::MountRead {
                            mount: "home".into(),
                            last_page: true,
                        },
                        outcome: Outcome::Done,
                    }),
                },
                after,
            ),
        );
    }
    t
}

#[test]
fn ruling_mq12_an_approval_holds_until_the_device_hears_of_the_change() {
    use hearth_sync_model::check::check_mass_change;
    let cfg = CheckConfig::plan_defaults();
    // The stand-in's own run: one pause, approved.
    let t = run(
        &Scenario::parse(&mq12_heard_scene()).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(check_mass_change(&t, &cfg), vec![]);
    // The move done on Hearth, not yet heard of: the approved replaces go
    // on at the place the device knew, covered.
    let unheard = mq12_moved_under_the_approval(false);
    assert_eq!(check_mass_change(&unheard, &cfg), vec![]);
    // Heard of (a changes answer): the replaces after it count afresh,
    // and without a new pause that is reported.
    let heard = mq12_moved_under_the_approval(true);
    let found = check_mass_change(&heard, &cfg);
    assert!(
        found.iter().any(|v| v
            .expected
            .starts_with("a pause before deleting or overwriting more than 50 files")),
        "{found:?}"
    );
}

/// The simulator's seed 20711 (model only, new with the note-6 rule): the
/// person accepts a replaced root (R5: the base is lost); Hearth then
/// moves a file into a folder the device (FAT) cannot hold. With the base
/// lost there is no synced place to keep the file at: the rule asks for
/// it by the synced rows the device holds now, not by its history.
#[test]
fn sim_20711_no_synced_place_to_keep_after_the_base_is_lost() {
    let text = "hearth-sync-scenario 2\nseed 20711\ndevice \"Phone-1\" fat +0\n---\n\
        web create \"f8.txt\" c5\nsettle\nfault \"Phone-1\" root-replaced\n\
        web mkdir \"what?\"\nweb rename \"f8.txt\" \"what?/f8.txt\"\nconfirm \"Phone-1\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// The thirteenth review's mutant `ever-every-row` (every row of a step's
/// snapshot counted as synced afresh, the base's loss notwithstanding):
/// the scene of seed 20711 as the simulator traces it, Phone-1's old rows
/// still in the snapshot of the confirmation that lost them (R5), dropped
/// by its next step. The file Hearth then moves into `what?` was synced
/// only before the base was lost: there is no synced place to keep it at,
/// and the rule of the lead's plan ruling (`check_kept_out_of_unheld_folders`)
/// asks nothing.
#[test]
fn sim_20711_rows_shown_at_the_step_that_lost_them_are_not_synced_afresh() {
    let text = "hearth-sync-scenario 2\nseed 20711\ndevice \"Phone-1\" fat +0\n---\n\
        web create \"f8.txt\" c5\nsettle\nfault \"Phone-1\" root-replaced\n\
        web mkdir \"what?\"\nweb rename \"f8.txt\" \"what?/f8.txt\"\nconfirm \"Phone-1\"\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let confirm = t
        .steps
        .iter()
        .position(|s| matches!(&s.event, Event::Confirm { device } if device == "Phone-1"))
        .expect("the confirmation");
    // The last snapshot before the confirmation that holds the old row,
    // carried through the confirmation's own snapshot.
    let held = (0..confirm)
        .rev()
        .find(|k| {
            t.steps[*k].after.devices["Phone-1"]
                .synced
                .ids
                .contains_key("f8.txt")
        })
        .expect("Phone-1's row of f8.txt before the confirmation");
    let rows = t.steps[held].after.devices["Phone-1"].synced.clone();
    for step in &mut t.steps[held + 1..=confirm] {
        step.after
            .devices
            .get_mut("Phone-1")
            .expect("Phone-1")
            .synced = rows.clone();
    }
    assert!(
        !t.steps[confirm + 1..]
            .iter()
            .any(|s| s.after.devices["Phone-1"].synced.ids.contains_key("f8.txt")),
        "the row is dropped after the confirmation"
    );
    assert_eq!(
        hearth_sync_model::check::check_kept_out_of_unheld_folders(&t),
        vec![]
    );
}

/// Seed 72554 of the span on edbe88b (the same checker fault as seed
/// 1553, `tests/review13_spans.rs`, for a file its person renamed): offline Desk renames the synced
/// `d1/n3` to `d1/n4`; Lap deletes `d1`. The file leaves Desk as Hearth's
/// removal of its synced content, its row still at `d1/n3`.
#[test]
fn seed_72554_a_file_its_person_renamed_was_received() {
    passes_text(
        "hearth-sync-scenario 2\nseed 72554\ndevice \"Lap\" ext4 -18000\ndevice \"Desk\" apfs +3600\n---\n\
         web mkdir \"d1\"\nweb create \"n2\" c1\nweb copy \"n2\" \"d1/n3\"\nfault \"Desk\" offline\n\
         \"Desk\" rename \"d1/n3\" \"d1/n4\"\n\"Lap\" delete \"n2\"\n\"Lap\" delete \"d1\"\nsettle\n",
    );
}

/// The simulator's seeds 50 and 20700: on a volume without birth times an
/// EMPTY folder that is moved, or renamed by case only, reads as a delete
/// and a new folder (sync.md 3.4 rule 3: "Where no birth time exists,
/// only the known-child test applies"; no known child, never a move).
/// Nothing is lost. Lap's empty folder `e` (and, with `extra`, a file in
/// it) is renamed `to`.
fn empty_folder_scene(volume: &str, extra: &str, acts: &str) -> Scenario {
    let text = format!(
        "hearth-sync-scenario 2\nseed 50\ndevice \"Lap\" {volume} +0\n---\n\
         web mkdir \"e\"\nweb create \"x\" c1\n{extra}settle\n\
         fault \"Lap\" offline\n{acts}fault \"Lap\" online\nsettle\n"
    );
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

#[test]
fn nfs_an_empty_folder_moved_may_read_as_deleted_and_made_anew() {
    let is_the_finding = |t: &Trace| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| {
                v.guarantee == Guarantee::I1
                    && v.path.as_deref() == Some("e")
                    && v.found == "a folder deleted that its person did not delete"
            })
    };
    for to in ["g", "E"] {
        let renamed = format!("\"Lap\" rename \"e\" \"{to}\"\n");
        let remade = format!("\"Lap\" delete \"e\"\n\"Lap\" mkdir \"{to}\"\n");
        let ext4 = told_on(
            &|acts| empty_folder_scene("ext4", "", acts),
            &remade,
            &renamed,
        );
        assert!(is_the_finding(&ext4), "{to}: {}", all_found(&ext4));
        let nfs = told_on(
            &|acts| empty_folder_scene("nfs", "", acts),
            &remade,
            &renamed,
        );
        assert_eq!(
            check_trace(&nfs, &CheckConfig::plan_defaults()),
            vec![],
            "{to}: {}",
            all_found(&nfs)
        );
        // Its companion: a folder that held a file, renamed, is a move
        // by its known child; deleted and made anew it is reported.
        let holding = told_on(
            &|acts| empty_folder_scene("nfs", "web create \"e/k\" c2\n", acts),
            &format!("{remade}\"Lap\" create \"{to}/k\" c2\n"),
            &renamed,
        );
        assert!(is_the_finding(&holding), "{to}: {}", all_found(&holding));
    }
}

/// The simulator's `races/local-move-mount-remake-nfs`: the share `Team`
/// (with `plan.txt` and `theirs.txt`) is moved to `Crew` on Hearth; before
/// the device carries the move out, its person deletes `Team` and makes
/// it again EMPTY; no birth times. Limit 1: the folder made again reads as
/// the share's, emptied (its files deleted on Hearth). Accepted on NFS
/// also at the share's old place, which the device still has; on ext4 it
/// is the person's folder (`mount_root_missing`), and the deletes are
/// reported.
fn mount_remade_scene(volume: &str, acts: &str) -> Scenario {
    let text = format!(
        "hearth-sync-scenario 2\nseed 52\ndevice \"Lap\" {volume} +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web create \"Team/plan.txt\" c1\nweb create \"Team/theirs.txt\" c2\nsettle\n\
         fault \"Lap\" offline\nadmin mount-move \"Team\" \"Crew\"\n{acts}fault \"Lap\" online\nsettle\n"
    );
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// [`told_on`] for [`mount_remade_scene`], with Lap's synced rows of the
/// mount at Hearth's new place from the move on, as an engine whose rows
/// follow Hearth's move at once shows them (the simulator's trace) while
/// its folder is still at the old one.
fn mount_remade_told(volume: &str, base: &str, told: &str) -> Trace {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Step};
    let mut t = told_on(&|acts| mount_remade_scene(volume, acts), base, told);
    let moved = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Admin(hearth_sync_model::scenario::AdminOp::MountMove { .. })
            )
        })
        .expect("the mount's move");
    let looked = (moved..t.steps.len())
        .find(|&i| matches!(&t.steps[i].event, Event::Engine { device, .. } if device == "Lap"))
        .expect("Lap's next step");
    let follow = |s: &mut Snapshot| {
        let lap = s.devices.get_mut("Lap").expect("Lap");
        lap.synced = edited(&lap.synced, |tree| {
            for (from, to) in [
                ("Team", "Crew"),
                ("Team/plan.txt", "Crew/plan.txt"),
                ("Team/theirs.txt", "Crew/theirs.txt"),
            ] {
                if let Some(k) = tree.entries.remove(from) {
                    tree.entries.insert(to.into(), k);
                }
                if let Some(id) = tree.ids.remove(from) {
                    tree.ids.insert(to.into(), id);
                }
            }
        });
    };
    for s in &mut t.steps[moved..looked] {
        follow(&mut s.after);
    }
    // Lap's look right after the move: it reads the changes, and its rows
    // follow Hearth there; its folder is renamed only later.
    let mut after = t.steps[moved].after.clone();
    follow(&mut after);
    t.steps.insert(
        moved + 1,
        Step::new(
            Event::Engine {
                device: "Lap".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::MountRead {
                        mount: "home".into(),
                        last_page: true,
                    },
                    outcome: Outcome::Done,
                }),
            },
            after,
        ),
    );
    t
}

#[test]
fn nfs_a_moved_mounts_folder_made_again_empty_at_its_old_place_may_read_as_emptied() {
    let emptied = "\"Lap\" delete \"Team/plan.txt\"\n\"Lap\" delete \"Team/theirs.txt\"\n";
    let remade = "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n";
    let nfs = mount_remade_told("nfs", emptied, remade);
    assert_eq!(
        check_trace(&nfs, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&nfs)
    );
    // On ext4 the folder made again is the person's: the share's files
    // deleted on Hearth are lost.
    let ext4 = mount_remade_told("ext4", emptied, remade);
    assert!(
        check_trace(&ext4, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I1
                && v.expected
                    .starts_with("content c2, which no person replaced or deleted")),
        "{}",
        all_found(&ext4)
    );
}

/// The ninth review's finding 2 (blocking): in case (b) a move of any
/// entry counted as the mount's own where the device held some item at
/// the target's place in the mount's folder. The person makes `Team/new`
/// in the share's folder; a device that moves the home file `d2/keep`,
/// which nobody moved, into the share at `n5/new` is reported. (The
/// allowed twin, the person's own move of `d2/n2` into the share's
/// folder, is `review8_companion_the_mounts_own_content_is_sent`.)
#[test]
fn review9_finding_2_a_home_file_nobody_moved_is_not_moved_into_the_share() {
    use hearth_sync_model::trace::{Condition, Outcome, Request, RequestKind, Write, WriteOp};
    let mut t = run(
        &review8_case_b("Team", "own", "\"Desk\" create \"Team/new\" c20\n"),
        Mutant::None,
    );
    let at = review8_last_settled(&t);
    let entry = t.steps[at].after.server.tree.id_at("d2/keep");
    assert!(entry.is_some(), "d2/keep on Hearth");
    let write = Write {
        op: WriteOp::Move("n5/keep-moved".into()),
        path: "d2/keep".into(),
        entry,
        condition: Some(Condition::Version("c40".into())),
        before: Some("c40".into()),
        epochs: None,
    };
    let moved = EngineAction::Request(Request {
        kind: RequestKind::Write(write),
        outcome: Outcome::Done,
    });
    // (The device holds an item of the person's at the target's place:
    // the file `Team/keep-moved` it made there, put in before the move.)
    review8_put(&mut t, at, EngineAction::Disk("made".into()), &|s| {
        let d = s.devices.get_mut("Desk").expect("the device");
        d.tree = edited(&d.tree, |tree| {
            tree.entries.insert(
                "Team/keep-moved".into(),
                Kind::File {
                    hash: "c21".into(),
                    mtime: 0,
                },
            );
        });
    });
    review8_put(&mut t, at + 1, moved, &|s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            if let Some(k) = tree.entries.remove("d2/keep") {
                tree.entries.insert("n5/keep-moved".into(), k);
            }
            if let Some(id) = tree.ids.remove("d2/keep") {
                tree.ids.insert("n5/keep-moved".into(), id);
            }
        });
    });
    assert!(
        review8_into_the_mount_at(&t, "n5/keep-moved"),
        "{}",
        all_found(&t)
    );
}

/// A deny ends (2026-12-05: the simulator lifts every denial at the
/// start of a settle, and the model had no word for it, so it judged
/// reads that then succeeded as refused: its seeds 21655 and 21844).
/// Lap's database is lost while `d` is denied; the denial ends; Lap reads
/// `d/f`, whose content equals Hearth's, and the two are one item again.
#[test]
fn a_deny_ends_and_the_read_pairs_equal_content() {
    let text = "hearth-sync-scenario 2\nseed 92\ndevice \"Lap\" ext4 +0\n---\n\
        web mkdir \"d\"\nweb create \"d/f\" c1\nsettle\nfault \"Lap\" deny \"d\"\n\
        fault \"Lap\" db-deleted\nsettle\nfault \"Lap\" deny-end \"d\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // While denied: no row; after the end: the row.
    let lap = |n: usize| {
        t.steps
            .iter()
            .filter(|s| matches!(s.event, Event::Settled))
            .nth(n)
            .map(|s| s.after.devices["Lap"].synced.hash_at("d/f").cloned())
            .expect("that settled point")
    };
    assert_eq!(lap(1), None);
    assert_eq!(lap(2).as_deref(), Some("c1"));
    // Its companion: without the end, a row recorded for the unread file
    // is still reported.
    let mut still = t.clone();
    still.steps.retain(|s| {
        !matches!(
            &s.event,
            Event::Fault {
                fault: hearth_sync_model::scenario::FaultOp::DenyEnd(_),
                ..
            }
        )
    });
    assert!(
        check_trace(&still, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I3
                && v.path.as_deref() == Some("d/f")
                && v.found.ends_with("(the disk refuses to read it)")),
        "{}",
        all_found(&still)
    );
}

/// The simulator's `outside-check/b-a-share-kept-at-its-old-place-*` (a
/// false red of case (b)'s rule): Hearth moves the share `Team` to `Crew`
/// while the person's own `Crew` holds a file, so the share's folder is
/// kept at `Team`; the person puts a new file into `Team` and moves the
/// home file `d2/move.txt` into it: both go into the share. The engine's
/// synced rows follow Hearth's move at once (the root's row at `Crew`)
/// while its folder stays at `Team`; the rule took the mount's folder
/// from the root's row alone, found none, and reported both writes (I3).
/// It now takes the folder the device knows as the mount's root.
fn kept_share_scene() -> Scenario {
    Scenario::parse(
        "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web create \"Team/a.txt\" c1\nweb mkdir \"d2\"\nweb create \"d2/keep.txt\" c2\n\
         web create \"d2/move.txt\" c3\nsettle\nfault \"Lap\" offline\n\"Lap\" mkdir \"Crew\"\n\
         \"Lap\" create \"Crew/mine.txt\" c4\nadmin mount-move \"Team\" \"Crew\"\nfault \"Lap\" online\nsettle\n\
         \"Lap\" create \"Team/new.txt\" c5\n\"Lap\" rename \"d2/move.txt\" \"Team/move.txt\"\nsettle\n",
    )
    .expect("the scenario")
}

/// The stand-in's run of [`kept_share_scene`] with Lap's synced rows of
/// the share at Hearth's place (`Crew`) from the mount's move on, as an
/// engine whose rows follow Hearth shows them.
fn kept_share_rows_follow() -> Trace {
    let mut t = run(&kept_share_scene(), Mutant::None);
    let moved = t
        .steps
        .iter()
        .position(|s| {
            matches!(
                &s.event,
                Event::Admin(hearth_sync_model::scenario::AdminOp::MountMove { .. })
            )
        })
        .expect("the mount's move");
    for s in &mut t.steps[moved..] {
        let lap = s.after.devices.get_mut("Lap").expect("Lap");
        lap.synced = edited(&lap.synced, |tree| {
            let rows: Vec<String> = tree
                .entries
                .keys()
                .filter(|p| *p == "Team" || p.starts_with("Team/"))
                .cloned()
                .collect();
            for from in rows {
                let to = format!("Crew{}", &from["Team".len()..]);
                if let Some(k) = tree.entries.remove(&from) {
                    tree.entries.insert(to.clone(), k);
                }
                if let Some(id) = tree.ids.remove(&from) {
                    tree.ids.insert(to, id);
                }
            }
        });
    }
    t
}

#[test]
fn kept_share_takes_what_is_put_into_it_when_the_rows_follow_hearth() {
    let t = kept_share_rows_follow();
    let end = &t.steps.last().expect("a step").after.server.tree;
    assert_eq!(end.hash_at("Crew/new.txt").map(String::as_str), Some("c5"));
    assert_eq!(end.hash_at("Crew/move.txt").map(String::as_str), Some("c3"));
    assert!(
        !check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.expected.starts_with(INTO_THE_MOUNT)),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 21973 (shrunk): a file held open by another
/// program in `d2` on Desk (apfs); Lap renames the folder `d2` to `D2`
/// by case only, and Desk's engine follows the folder's rename, the file
/// in use going along untouched (3.10; "NTFS and a file in use" in
/// docs/model.md: a move of the folder above it is no touching of the
/// file). The program lets go (`in-use-end` names the file by the path
/// its fault named, `d2/f4.txt`), and Phone deletes `D2/f4.txt`: Desk
/// then deletes the file, which is no longer in use. The model kept the
/// watch at `D2/f4.txt` and read the end as of another file, so the
/// delete was "the file in use left its path" (I2).
const SEED_21973: &str = "hearth-sync-scenario 2\nseed 21973\n\
    device \"Lap\" hfsplus +3600\ndevice \"Desk\" apfs +19800\ndevice \"Phone-1\" apfs +0\n---\n\
    web mkdir \"d2\"\nweb create \"d2/f4.txt\" c1\nsettle\nfault \"Desk\" in-use \"d2/f4.txt\"\n\
    \"Lap\" rename \"d2\" \"D2\"\nsettle\nfault \"Desk\" in-use-end \"d2/f4.txt\"\n\
    \"Phone-1\" delete \"D2/f4.txt\"\nsettle\n";

#[test]
fn sim_21973_a_file_in_use_ends_by_the_path_its_fault_named_after_its_folder_moved() {
    let t = run(
        &Scenario::parse(SEED_21973).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("a step").after;
    // Desk followed the rename and, once the file was let go, its delete.
    assert!(
        end.devices["Desk"].tree.get("D2").is_some(),
        "{:?}",
        end.devices["Desk"].tree.entries
    );
    assert_eq!(end.devices["Desk"].tree.get("D2/f4.txt"), None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: while the file is still in use (no end), a delete of it
/// at its new place is reported.
#[test]
fn sim_21973_companion_a_file_still_in_use_is_not_deleted_after_its_folder_moved() {
    let text = SEED_21973.replace("fault \"Desk\" in-use-end \"d2/f4.txt\"\n", "");
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    // An engine that deletes the file in use where its folder took it.
    let mut after = t.steps.last().expect("a step").after.clone();
    let d = after.devices.get_mut("Desk").expect("Desk");
    if d.tree.get("D2/f4.txt").is_none() {
        // (The stand-in may have deleted it already: then that is judged.)
    } else {
        let mut tree = (*d.tree).clone();
        tree.entries.remove("D2/f4.txt");
        d.tree = Shared::new(tree);
    }
    t.steps.push(hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: "Desk".into(),
            action: EngineAction::Disk("-D2/f4.txt".into()),
        },
        after,
    ));
    let v = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I2
            && v.found == "the file in use left its path at this engine step"),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 21813 (shrunk): the share `p20` leaves and Desk
/// is told (a mounts answer, `no_longer_shared`); offline, its person
/// deletes the folder and makes a new `p20` with a file of their own; the
/// share arrives again. By the lead's rulings on seed 20837 ("a folder
/// made after the leftover was removed is the person's (if the device
/// meets it only at the return: `mount_place_taken`, nothing of it into the
/// share")), Desk lists `p20` `mount_place_taken`. The engine's record
/// still held its `no_longer_shared` listing when the person made the new
/// folder (an offline engine writes nothing down), and the model took
/// the folder back as the leftover from that listing and read the
/// `mount_place_taken` listing as untrue (I10).
const SEED_21813: &str = "hearth-sync-scenario 2\n\
    seed 21813\n\
    device \"Lap\" ext4 +46800\n\
    device \"Desk\" ntfs +19800\n\
    mount \"p20\" trash=no versions=no perms=31 at-start=yes kind=share\n\
    ---\n\
    confirm \"Desk\"\n\
    confirm \"Lap\"\n\
    confirm \"Desk\"\n\
    settle\n\
    confirm \"Desk\"\n\
    confirm \"Lap\"\n\
    confirm \"Desk\"\n\
    confirm \"Lap\"\n\
    confirm \"Desk\"\n\
    confirm \"Lap\"\n\
    confirm \"Desk\"\n\
    confirm \"Lap\"\n\
    confirm \"Desk\"\n\
    confirm \"Lap\"\n\
    confirm \"Desk\"\n\
    settle\n\
    web edit \"say \\\"hi\\\"\" c68\n\
    admin share-leave \"p20\"\n\
    fault \"Desk\" offline\n\
    \"Desk\" delete \"p20\"\n\
    \"Desk\" mkdir \"p20\"\n\
    \"Desk\" create \"p20/f5.txt\" c69\n\
    admin share-arrive \"p20\"\n";

#[test]
fn sim_21813_a_folder_made_after_the_leftover_was_removed_is_listed_at_the_return() {
    // A file in the share, so that its folder is left behind; a settled
    // point after the leave, so that Desk is told before it goes offline,
    // as the engine was.
    let text = SEED_21813
        .replace("---\n", "---\nweb create \"p20/a\" c1\n")
        .replace(
            "admin share-leave \"p20\"\n",
            "admin share-leave \"p20\"\nsettle\n",
        )
        + "settle\n";
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    // The engine's record keeps the listing through its person's acts
    // while it is offline (the engine's own trace).
    let acts: Vec<usize> = t
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            matches!(&s.event, Event::Person { side: hearth_sync_model::scenario::Side::Device(d), .. } if d == "Desk")
        })
        .map(|(i, _)| i)
        .collect();
    let told = acts.iter().any(|&i| {
        t.before(i).devices["Desk"]
            .listed
            .get(&ListedAt::Device("p20".into()))
            == Some(&"no_longer_shared".to_string())
    });
    assert!(told, "Desk was told of the leave before its person's acts");
    for i in acts {
        t.steps[i]
            .after
            .devices
            .get_mut("Desk")
            .expect("Desk")
            .listed
            .insert(ListedAt::Device("p20".into()), "no_longer_shared".into());
    }
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.devices["Desk"]
            .listed
            .get(&ListedAt::Device("p20".into()))
            .map(String::as_str),
        Some("mount_place_taken"),
        "{:?}",
        end.devices["Desk"].listed
    );
    assert_eq!(end.server.tree.hash_at("p20/f5.txt"), None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// The ninth review's note 13, the two conditions of b7d62d4's allowance
/// that no test held: the stand-in's run of [`HELD_DELETE_AND_RECREATE`]
/// told again (a) with the conflict copy never on Hearth (its requests
/// and its entry taken out: the held file took a copy's name that Hearth
/// does not hold, nor does the device list it for rights), and (b) with
/// the held file keeping its own name as the copy (the old shape). Each
/// is reported: (a) the listed folder's file not left untouched (I10),
/// (b) by I8.
#[test]
fn review9_note_13_a_held_files_copy_name_needs_hearths_copy_and_the_copys_name() {
    use hearth_sync_model::trace::{Request, RequestKind};
    let right = run(
        &Scenario::parse(HELD_DELETE_AND_RECREATE).expect("the scenario"),
        Mutant::None,
    );
    let end = &right.steps.last().expect("a step").after;
    let on_device = end.devices["Desk"]
        .tree
        .entries
        .keys()
        .find(|p| p.starts_with("n5/n2 (conflict Desk, "))
        .cloned()
        .expect("the file under its copy's name");
    let on_hearth = format!("d2/{}", &on_device["n5/".len()..]);
    assert!(
        end.server.tree.get(&on_hearth).is_some(),
        "{:?}",
        end.server.tree.entries
    );
    // (a) Hearth never holds the copy.
    let mut never = right.clone();
    never.steps.retain(|s| {
        !matches!(&s.event, Event::Engine { action: EngineAction::Request(Request { kind, .. }), .. }
            if match kind {
                RequestKind::Upload { path, .. } => *path == on_hearth,
                RequestKind::Write(w) => w.path == on_hearth,
                _ => false,
            })
    });
    for s in &mut never.steps {
        s.after.server.tree = edited(&s.after.server.tree, |t| {
            t.entries.remove(&on_hearth);
            t.ids.remove(&on_hearth);
        });
        for d in s.after.devices.values_mut() {
            d.synced = edited(&d.synced, |t| {
                t.entries.remove(&on_hearth);
                t.ids.remove(&on_hearth);
            });
        }
    }
    let v = check_trace(&never, &CheckConfig::plan_defaults());
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I10
            && v.path.as_deref() == Some("n5/n2")
            && v.expected
                .starts_with("listed item (mount_place_taken) left untouched")),
        "(a): {}",
        all_found(&never)
    );
    // (b) The held file keeps its own name as the copy's entry.
    let mut kept = right.clone();
    for s in &mut kept.steps {
        if let Some(d) = s.after.devices.get_mut("Desk") {
            d.tree = edited(&d.tree, |t| {
                if let Some(k) = t.entries.remove(&on_device) {
                    t.entries.insert("n5/n2".into(), k);
                }
            });
        }
    }
    let v = check_trace(&kept, &CheckConfig::plan_defaults());
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I8),
        "(b): {}",
        all_found(&kept)
    );
}

/// The finding 9 fix's own condition (point 3's half): a held file takes
/// its copy's name where Hearth's version of its entry comes down at its
/// place. The stand-in's run of point 3 with CREATE (the copy on Hearth)
/// told again with Hearth's version never put back at `Club/f`: the file
/// renamed to its copy's name, its place left empty, is a listed item
/// not left untouched (I10).
#[test]
fn review9_finding_9_companion_the_copys_name_needs_hearths_version_back_at_the_place() {
    let may_create = RULING_HOLDS_RIGHTS_OWN_FOLDER.replace(
        "perms=1 at-start=yes kind=share",
        "perms=5 at-start=yes kind=share",
    );
    let mut t = run(
        &Scenario::parse(&may_create).expect("the scenario"),
        Mutant::None,
    );
    let mut forged = false;
    for s in &mut t.steps {
        let d = s.after.devices.get_mut("Desk").expect("Desk");
        let beside = d
            .tree
            .entries
            .keys()
            .any(|p| p.starts_with("Club/f (conflict Desk, "));
        if beside && d.tree.hash_at("Club/f").is_some_and(|h| h == "c1") {
            d.tree = edited(&d.tree, |t| {
                t.entries.remove("Club/f");
            });
            forged = true;
        }
    }
    assert!(
        forged,
        "Hearth's version came back at Club/f in the stand-in's run"
    );
    let v = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(
        v.iter()
            .any(|v| v.guarantee == Guarantee::I10 && v.expected.starts_with("listed item (")),
        "{}",
        all_found(&t)
    );
}

/// The ninth review's note 13, the mutant "own-write-any" (case (b)'s
/// allowance for any other write naming an entry): a write into the
/// mount's place that names an entry neither synced in the mount's
/// folder nor in the mount on Hearth is not the mount's own. A device
/// that sends a delete at `n5/keep` naming home's `d2/keep` is reported
/// by the rule (I3).
#[test]
fn review9_note_13_a_write_at_the_place_naming_a_home_entry_is_not_the_mounts_own() {
    use hearth_sync_model::trace::{Condition, Outcome, Request, RequestKind, Write, WriteOp};
    let mut t = run(&review8_case_b("n5", "own", ""), Mutant::None);
    let at = review8_last_settled(&t);
    let entry = t.steps[at].after.server.tree.id_at("d2/keep");
    assert!(entry.is_some(), "d2/keep on Hearth");
    let delete = EngineAction::Request(Request {
        kind: RequestKind::Write(Write {
            op: WriteOp::DeleteFile,
            path: "n5/keep".into(),
            entry,
            condition: Some(Condition::Version("c40".into())),
            before: Some("c40".into()),
            epochs: None,
        }),
        outcome: Outcome::Done,
    });
    review8_put(&mut t, at, delete, &|s| {
        s.server.tree = edited(&s.server.tree, |tree| {
            tree.entries.remove("d2/keep");
            tree.ids.remove("d2/keep");
        });
    });
    assert!(
        review8_into_the_mount_at(&t, "n5/keep"),
        "{}",
        all_found(&t)
    );
}

/// The lead's ruling of 2026-12-05 on the simulator's seed 21844: "a row
/// may take up content the device ITSELF downloaded and wrote in this
/// run, even where the disk then refuses a read of that path: a device
/// knows what it wrote. R27 stays for content the device did not write
/// and could not read (a file found on the disk)." Hearth makes
/// `n2.pdf`; the disk denies the path before Old downloads it; Old writes
/// it from its temporary place and records the row (the simulator's
/// trace of the seed records no read request for it). With `own` the
/// download waits in the engine's temporary place before it is put at
/// its name; without it the file is one found on the disk.
fn seed_21844(own: bool) -> Trace {
    let text = "hearth-sync-scenario 2\nseed 21844\ndevice \"Old\" ext4 -18000\n---\n\
        web create \"n2.pdf\" c0\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let made = t
        .steps
        .iter()
        .position(|s| matches!(&s.event, Event::Person { .. }))
        .expect("the web's create");
    let after = t.steps[made].after.clone();
    t.steps.insert(
        made + 1,
        hearth_sync_model::trace::Step::new(
            Event::Fault {
                device: "Old".into(),
                fault: hearth_sync_model::scenario::FaultOp::Deny("n2.pdf".into()),
            },
            after,
        ),
    );
    // As in the simulator's trace, no read request of the content is
    // recorded: what Old knows of it is what it wrote.
    t.steps.retain(|s| {
        !matches!(
            &s.event,
            Event::Engine {
                action: EngineAction::Request(hearth_sync_model::trace::Request {
                    kind: hearth_sync_model::trace::RequestKind::Download { .. },
                    ..
                }),
                ..
            }
        )
    });
    // The engine's download waits in its temporary place in the step
    // before it is put at its name (the simulator's trace shows it so;
    // the stand-in writes in one step).
    let placed = t
        .steps
        .iter()
        .position(|s| s.after.devices["Old"].tree.get("n2.pdf").is_some())
        .expect("the download put in place");
    if own {
        t.steps[placed - 1]
            .after
            .devices
            .get_mut("Old")
            .expect("Old")
            .temporary
            .insert("c0".into());
    }
    t
}

#[test]
fn sim_21844_a_row_takes_up_what_the_device_itself_downloaded_into_a_denied_path() {
    let t = seed_21844(true);
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.devices["Old"]
            .synced
            .hash_at("n2.pdf")
            .map(String::as_str),
        Some("c0")
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: the same file found on the disk (not the device's own
/// download) under the denial is not taken up (R27).
#[test]
fn sim_21844_companion_a_file_found_under_a_denial_is_not_taken_up() {
    let t = seed_21844(false);
    let v = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I3
            && v.path.as_deref() == Some("n2.pdf")
            && v.found.ends_with("(the disk refuses to read it)")),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 21612 (shrunk), and the lead's ruling of
/// 2026-12-05: "the folder's row wins. When Hearth has DELETED the entry
/// ... the device's edited file has no base any more (row B: it is a new
/// item of the person's, here under a name Hearth refuses: listed
/// `name_refused`, kept on the device); its old synced row must go, and the
/// row at n1 is the folder's. Seed 1367's allowance (the old row of a
/// listed item its person renamed is kept) holds only while Hearth still
/// has that entry." Offline, Desk's person edits `n1` and renames it to a
/// name Hearth refuses; Lap makes `n1` a folder, which Desk meets when it
/// comes back (the order of the engine's trace of the seed).
const SEED_21612: &str = "hearth-sync-scenario 2\nseed 21612\n\
    device \"Lap\" ext4 -18000\ndevice \"Desk\" apfs +46800\n---\n\
    web create \"n1\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"n1\" c2\n\
    \"Desk\" rename \"n1\" \"\\u{a0}\"\n\"Lap\" retype \"n1\" c3\nsettle\nfault \"Desk\" online\nsettle\n";

#[test]
fn sim_21612_the_folders_row_wins_once_hearth_deleted_the_old_entry() {
    let t = run(
        &Scenario::parse(SEED_21612).expect("the scenario"),
        Mutant::None,
    );
    let end = &t.steps.last().expect("a step").after;
    let desk = &end.devices["Desk"];
    assert!(end.server.tree.get("n1").is_some_and(Kind::is_folder));
    assert!(
        desk.synced.get("n1").is_some_and(Kind::is_folder),
        "{:?}",
        desk.synced.entries
    );
    assert_eq!(desk.synced.id_at("n1"), end.server.tree.id_at("n1"));
    // The person's edit is kept on the device (under the refused name,
    // listed) or on Hearth: never lost.
    assert!(
        desk.tree.holds("c2") || end.server.tree.holds("c2"),
        "{:?} {:?}",
        desk.tree.entries,
        desk.listed
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // Its companion: the old row kept at `n1` (the engine's defect the
    // seed found) is reported (I8).
    let old = t
        .steps
        .iter()
        .find_map(|s| s.after.devices["Desk"].synced.id_at("n1"))
        .expect("the old row's entry");
    let mut kept = t.clone();
    let settled = kept
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    for s in &mut kept.steps[settled..] {
        let d = s.after.devices.get_mut("Desk").expect("Desk");
        d.synced = edited(&d.synced, |s| {
            s.entries.insert(
                "n1".into(),
                Kind::File {
                    hash: "c1".into(),
                    mtime: 0,
                },
            );
            s.ids.insert("n1".into(), old);
        });
    }
    let v = check_trace(&kept, &CheckConfig::plan_defaults());
    assert!(
        v.iter()
            .any(|v| v.guarantee == Guarantee::I8 && v.path.as_deref() == Some("n1")),
        "{}\n{:?}\n{:?}\n{:?} {:?}\n{old}",
        all_found(&kept),
        kept.steps[settled].after.devices["Desk"].listed,
        kept.steps[settled].after.devices["Desk"].synced,
        kept.steps[settled].after.server.tree.ids,
        kept.steps[settled].after.devices["Desk"].tree.entries
    );
}

/// The readings' guard against a move across the folder's edge (the
/// lead, on the ninth review's mutant `reading-crossing-allowed`): on
/// `nfs`, the person deletes the mount's folder, makes it again and moves
/// home's `x` into it under the name the mount had (`Team/a`). The moved
/// file has an identity of its own: no reading is given, and by the exact
/// reading the folder made again is the person's. An engine that reads
/// it as limit 2 (the known folder, `Team/a` edited) puts the person's
/// home file into the share over its file and deletes it from home: it
/// is reported.
#[test]
fn nfs_a_move_across_the_folders_edge_gives_no_reading() {
    // (Also with a refusal of Hearth's before, after which no window of
    // the run is exact: the retelling is then judged by the general
    // statement only.)
    for before in ["", "web create \"z\" c8\nadmin refuse \"z\" locked\n"] {
        let scene = |acts: &str| {
            let text = format!(
                "hearth-sync-scenario 2\nseed 95\ndevice \"Lap\" nfs +0\n\
                 mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
                 web create \"Team/a\" c1\nweb create \"x\" c7\n{before}settle\nfault \"Lap\" offline\n\
                 {acts}fault \"Lap\" online\nsettle\n"
            );
            Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
        };
        let t = told_on(
            &scene,
            "\"Lap\" delete \"x\"\n\"Lap\" edit \"Team/a\" c7\n",
            "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" rename \"x\" \"Team/a\"\n",
        );
        let end = &t.steps.last().expect("a step").after;
        assert_eq!(
            end.server.tree.hash_at("Team/a").map(String::as_str),
            Some("c7")
        );
        assert!(
            !check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
            "{before}: nothing found"
        );
    }
}

/// The readings' guard that a folder stands at the place at the window's
/// end (the mutant `reading-of-any-folder-kind-at-the-end`): on `nfs`,
/// the person deletes the mount's folder, or puts a file at its place;
/// no reading is given. An engine that reads the folder as emptied
/// (limit 1) and deletes the share's `Team/a` on Hearth is reported.
#[test]
fn nfs_no_reading_where_no_folder_stands_at_the_place() {
    use hearth_sync_model::trace::{Condition, Outcome, Request, RequestKind, Write, WriteOp};
    // (Also with the web's changes in the window, and with a refusal of
    // Hearth's, after which no window of the run is exact: a reading
    // that keeps the folder in its acts while the disk lacks it is then
    // judged by the general statement only.)
    for acts in [
        "\"Lap\" delete \"Team\"\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" create \"Team\" c9\n",
        "\"Lap\" delete \"Team\"\nweb create \"Team/b\" c8\n",
        "\"Lap\" delete \"Team\"\nweb create \"z\" c8\nadmin refuse \"z\" locked\n",
    ] {
        let mut t = run(&nfs_scene("nfs", acts), Mutant::None);
        // At once when Lap comes back, before its engine's first step.
        let at = 1 + t
            .steps
            .iter()
            .position(|s| {
                matches!(
                    s.event,
                    Event::Fault {
                        fault: hearth_sync_model::scenario::FaultOp::Online,
                        ..
                    }
                )
            })
            .expect("Lap comes back");
        let entry = t.steps[at].after.server.tree.id_at("Team/a");
        assert!(entry.is_some(), "{acts}: the share's file on Hearth");
        let delete = EngineAction::Request(Request {
            kind: RequestKind::Write(Write {
                op: WriteOp::DeleteFile,
                path: "Team/a".into(),
                entry,
                condition: Some(Condition::Version("c1".into())),
                before: Some("c1".into()),
                epochs: None,
            }),
            outcome: Outcome::Done,
        });
        let mut after = t.steps[at - 1].after.clone();
        // (Hearth keeps the content in its trash, R52.)
        let id = entry.expect("the entry");
        let gone = |s: &mut Snapshot| {
            s.server.tree = edited(&s.server.tree, |tree| {
                tree.entries.remove("Team/a");
                tree.ids.remove("Team/a");
            });
            s.server.kept.entry(id).or_default().insert("c1".into());
            for d in s.devices.values_mut() {
                d.synced = edited(&d.synced, |tree| {
                    tree.entries.remove("Team/a");
                    tree.ids.remove("Team/a");
                });
            }
        };
        gone(&mut after);
        for s in &mut t.steps[at..] {
            gone(&mut s.after);
        }
        t.steps.insert(
            at,
            hearth_sync_model::trace::Step::new(
                Event::Engine {
                    device: "Lap".into(),
                    action: delete,
                },
                after,
            ),
        );
        assert!(
            !check_trace(&t, &CheckConfig::plan_defaults()).is_empty(),
            "{acts}: nothing found"
        );
    }
}

/// The ninth review's note 10, limit 1 with a name sync ignores: the
/// mount's folder made again empty but for an ignored file (`x.tmp`) is
/// made again empty (docs/core-design.md: ignored names "do not count as
/// something it holds"), and on `nfs` may read as the known folder
/// emptied. On ext4 that reading is wrong (the folder made again is the
/// person's): reported.
#[test]
fn nfs_a_mounts_folder_made_again_with_only_an_ignored_name_is_made_again_empty() {
    let emptied = "\"Lap\" delete \"Team/a\"\n\"Lap\" create \"Team/x.tmp\" c5\n";
    let made_again =
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/x.tmp\" c5\n";
    let nfs = told_with_other_acts("nfs", emptied, made_again);
    assert_eq!(
        check_trace(&nfs, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&nfs)
    );
    let ext4 = told_with_other_acts("ext4", emptied, made_again);
    assert!(
        !check_trace(&ext4, &CheckConfig::plan_defaults()).is_empty(),
        "ext4: nothing found"
    );
}

/// The lead, 2026-12-05 (the simulator's named scene
/// `sim-a-folder-kept-for-a-listed-item-beside-a-file-at-its-name` and
/// its seed 21900): the simulator lifts a denial at a settle, and its
/// adapter now records the `deny-end` there. "A listing that was true
/// while the deny stood must not be called untrue at the very settled
/// point that lifts it, before the device has had a step to read the file
/// again; and it must be called untrue if it still stands after the
/// device has read." The disk denies Lap `f`, and its person edits it:
/// the edit stays, listed `denied`. The `deny-end` is put in
/// after Lap's last engine step of the settle, as in the simulator's
/// trace of the named scene (where Lap's engine also ran on after it,
/// reading nothing).
fn denial_lifted_at_the_settle() -> Trace {
    let text = "hearth-sync-scenario 2\nseed 20530\ndevice \"Lap\" ext4 +0\n---\n\
        web create \"f\" c1\nsettle\nfault \"Lap\" deny \"f\"\n\"Lap\" edit \"f\" c2\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let settled = review8_last_settled(&t);
    let after = t.steps[settled - 1].after.clone();
    t.steps.insert(
        settled,
        hearth_sync_model::trace::Step::new(
            Event::Fault {
                device: "Lap".into(),
                fault: hearth_sync_model::scenario::FaultOp::DenyEnd("f".into()),
            },
            after,
        ),
    );
    t
}

/// Lap's engine step `action` then a settled point, `later_s` seconds
/// after the end of `t`.
fn then_settled(t: &mut Trace, action: EngineAction, later_s: i64) {
    let mut after = t.steps.last().expect("a step").after.clone();
    after.time += later_s * 1_000_000;
    t.steps.push(hearth_sync_model::trace::Step::new(
        Event::Engine {
            device: "Lap".into(),
            action,
        },
        after.clone(),
    ));
    t.steps
        .push(hearth_sync_model::trace::Step::new(Event::Settled, after));
}

fn untrue_or_due(v: &Violation) -> bool {
    v.guarantee == Guarantee::I10
        && v.path.as_deref() == Some("f")
        && (v
            .expected
            .starts_with("a listing reason the documents give, true of this item")
            || v.expected
                .starts_with("a denied listing whose denial ended"))
}

#[test]
fn a_listing_for_a_denial_stays_true_at_the_settled_point_that_lifts_it() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind};
    let mut t = denial_lifted_at_the_settle();
    let end = &t.steps.last().expect("a step").after;
    assert_eq!(
        end.devices["Lap"]
            .listed
            .get(&ListedAt::Device("f".into()))
            .map(String::as_str),
        Some("denied"),
        "{:?}",
        end.devices["Lap"].listed
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
    // And at a later settled point within a period, the device having
    // read nothing there (only waited).
    let wait = EngineAction::Request(Request {
        kind: RequestKind::Wait,
        outcome: Outcome::Done,
    });
    then_settled(&mut t, wait, 600);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companions: the listing untrue once the device has read the path
/// again (here its engine reads `f` and sends it, and still lists it),
/// and once its retry is due (two hours on, nothing read).
#[test]
fn a_listing_for_a_denial_is_untrue_once_the_device_has_read_again_or_its_retry_is_due() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind};
    let mut read = denial_lifted_at_the_settle();
    let entry = read
        .steps
        .last()
        .expect("a step")
        .after
        .server
        .tree
        .id_at("f");
    let upload = EngineAction::Request(Request {
        kind: RequestKind::Upload {
            path: "f".into(),
            entry,
            hash: "c2".into(),
        },
        outcome: Outcome::Failed,
    });
    then_settled(&mut read, upload, 1);
    let v = check_trace(&read, &CheckConfig::plan_defaults());
    assert!(v.iter().any(untrue_or_due), "read: {}", all_found(&read));
    let mut due = denial_lifted_at_the_settle();
    let wait = EngineAction::Request(Request {
        kind: RequestKind::Wait,
        outcome: Outcome::Done,
    });
    then_settled(&mut due, wait, 7_200);
    let v = check_trace(&due, &CheckConfig::plan_defaults());
    assert!(v.iter().any(untrue_or_due), "due: {}", all_found(&due));
}

/// The property run's seed 3560 (with the new judge, 4a4eca6): Hearth's
/// `n2` denied on Lap's disk, and Lap's person makes `d2/Ångström` with
/// the Ångström sign (U+212B), which NFC spells `Å`. Exact since a
/// denial elsewhere no longer turns the exact outcome off, the outcome
/// compared the names as spelt, and the device's name and the merge's
/// differed in spelling only. Names are compared in NFC (I8).
#[test]
fn sim_prop_3560_the_exact_outcome_compares_names_in_nfc() {
    let text = "hearth-sync-scenario 2\nseed 3560\ndevice \"Lap\" ntfs +19800\n---\n\
        web mkdir \"d2\"\nweb create \"n2\" c15\nfault \"Lap\" deny \"n2\"\n\
        \"Lap\" create \"d2/\\u{212b}ngstr\\u{f6}m\" c16\nsettle\nweb edit \"n2\" c18\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 22117 (shrunk), and the lead's ruling of
/// 2026-12-05: NTFS compares names through its upcase table, so
/// `Club/K\u{212a}` (with the Kelvin sign) and `Club/kk` are two names;
/// the person's delete of `Club/KK` takes `kk`. The model folded the
/// Kelvin sign to `k`: its own run never made `kk`, and the engine's run,
/// which did, read `c5` as lost (I1).
#[test]
fn sim_22117_ntfs_compares_names_by_its_upcase_table() {
    let dev = "My:PC|with a name over thirty characters";
    let text = format!(
        "hearth-sync-scenario 2\nseed 22117\ndevice \"{dev}\" ntfs -18000\n\
         mount \"Club\" trash=yes versions=yes perms=1 at-start=yes kind=share\n---\nsettle\n\
         \"{dev}\" create \"Club/K\\u{{212a}}\" c4\n\"{dev}\" create \"Club/kk\" c5\n\
         \"{dev}\" delete \"Club/KK\"\nsettle\n"
    );
    let t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    assert!(
        t.steps
            .iter()
            .any(|s| s.after.devices[dev].tree.holds("c5")),
        "kk is made beside K\\u{{212a}}"
    );
    let end = &t.steps.last().expect("a step").after;
    assert!(!end.devices[dev].tree.holds("c5"));
    assert!(end.devices[dev].tree.holds("c4"));
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// The simulator's E82 (its seed 22798) and the lead's ruling on R19
/// (the model's M9): a download of an entry whose hash Hearth does not
/// know (a folder made a file behind Hearth's back: `hash: null` until the
/// hashing job) is verified by size and etag only, so bytes altered in
/// flight are placed and recorded as synced, the plan's written limit;
/// while the hash is unknown that content is the agreed one (R27, I5, I8).
/// `made`: the scene's lines that give Lap's `n3.md`; the stand-in's run,
/// with Lap's downloaded bytes told as altered (`cX`, same size) from the
/// step that places them, and the alteration in flight shown where it
/// happened: a `corrupt` fault on Lap just before that download (the lead
/// on the eleventh review's finding 3: R19 relaxes the hash check only;
/// on the twelfth's finding 2: the excuse covers only the download the
/// fault altered).
fn hash_null_download_altered(made: &str) -> Trace {
    use hearth_sync_model::scenario::FaultOp;
    use hearth_sync_model::trace::Step;
    let text = format!(
        "hearth-sync-scenario 2\nseed 22798\ndevice \"Lap\" ext4 +19800\n---\n{made}settle\n"
    );
    let mut t = run(&Scenario::parse(&text).expect("the scenario"), Mutant::None);
    let placed = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Engine { device, .. } if device == "Lap")
                && s.after.devices["Lap"]
                    .tree
                    .hash_at("n3.md")
                    .is_some_and(|h| h == "c2")
        })
        .expect("the download placed");
    // (The fault just before Lap's download of `n3.md`: the read it alters.)
    let read = t.steps[..placed]
        .iter()
        .rposition(|s| {
            matches!(&s.event, Event::Engine {
                device,
                action: EngineAction::Request(hearth_sync_model::trace::Request {
                    kind: hearth_sync_model::trace::RequestKind::Download { path, .. },
                    ..
                }),
            } if device == "Lap" && path == "n3.md")
        })
        .expect("the download of n3.md");
    for s in &mut t.steps[placed..] {
        let d = s.after.devices.get_mut("Lap").expect("Lap");
        let alter = |tree: &Shared| {
            edited(tree, |t| {
                if let Some(Kind::File { hash, .. }) = t.entries.get_mut("n3.md")
                    && hash == "c2"
                {
                    *hash = "cX".into();
                }
            })
        };
        d.tree = alter(&d.tree);
        d.synced = alter(&d.synced);
    }
    let fault = Step::new(
        Event::Fault {
            device: "Lap".into(),
            fault: FaultOp::Corrupt(1),
        },
        t.before(read).clone(),
    );
    t.steps.insert(read, fault);
    t
}

#[test]
fn sim_e82_a_hash_null_download_altered_in_flight_is_the_agreed_content() {
    let t = hash_null_download_altered(
        "web mkdir \"n3.md\"\nsettle\nadmin backend-retype \"n3.md\" c2\n",
    );
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Its companion: the same altered bytes of a file whose hash Hearth knows
/// (made through the web) are reported.
#[test]
fn sim_e82_companion_an_altered_download_of_a_known_hash_is_reported() {
    let t = hash_null_download_altered("web create \"n3.md\" c2\n");
    let v = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(
        v.iter()
            .any(|v| matches!(v.guarantee, Guarantee::I4 | Guarantee::I5 | Guarantee::I3)),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 22756: offline, the person renames the folder `d`
/// to `e` and then makes `e` a file. An engine that looked between the two
/// acts sends the rename (the folder's entry moved to `e`) and then the
/// folder's delete there and the new file. The move is the person's own,
/// before the delete: no folder was made anew under the old entry (3.4
/// rule 3). Built from the stand-in's run (which sends the delete at `d`
/// and the file), with the move put in before the delete and the delete
/// sent at `e`.
#[test]
fn sim_22756_a_folder_renamed_then_made_a_file_may_be_moved_first() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Step, Write, WriteOp};
    let text = "hearth-sync-scenario 2\nseed 22756\ndevice \"Desk\" ext4 +0\n---\n\
        web mkdir \"d\"\nsettle\nfault \"Desk\" offline\n\"Desk\" rename \"d\" \"e\"\n\
        \"Desk\" retype \"e\" c11\nfault \"Desk\" online\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let at = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Engine { action: EngineAction::Request(Request {
                kind: RequestKind::Write(w), outcome: Outcome::Done }), .. }
                if w.op == WriteOp::DeleteFolder && w.path == "d")
        })
        .expect("the folder's delete");
    let Event::Engine {
        action:
            EngineAction::Request(Request {
                kind: RequestKind::Write(del),
                ..
            }),
        ..
    } = t.steps[at].event.clone()
    else {
        unreachable!()
    };
    let mut after = t.steps[at - 1].after.clone();
    after.server.tree = edited(&after.server.tree, |tree| {
        if let Some(k) = tree.entries.remove("d") {
            tree.entries.insert("e".into(), k);
        }
        if let Some(id) = tree.ids.remove("d") {
            tree.ids.insert("e".into(), id);
        }
    });
    let moved = Write {
        op: WriteOp::Move("e".into()),
        ..del.clone()
    };
    t.steps.insert(
        at,
        Step::new(
            Event::Engine {
                device: "Desk".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::Write(moved),
                    outcome: Outcome::Done,
                }),
            },
            after,
        ),
    );
    if let Event::Engine {
        action:
            EngineAction::Request(Request {
                kind: RequestKind::Write(w),
                ..
            }),
        ..
    } = &mut t.steps[at + 1].event
    {
        w.path = "e".into();
    }
    let v = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(
        !v.iter().any(|v| v.guarantee == Guarantee::I1),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 22768 as `sim_22768_*` builds it (the stand-in's
/// run of Work's new file `n3`, its row then dropped: the lost record; a
/// read of home's feed, to its last page where `last_page`; the upload of
/// `c9` again,
/// refused 409), with `between` made to Hearth's tree in a web step after
/// the read and before the upload (`None`: no such step). The adopt
/// check's findings.
fn adopt_case(between: Option<&dyn Fn(&mut PathTree)>, last_page: bool) -> Vec<Violation> {
    use hearth_sync_model::scenario::{Act, Side};
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Step};
    let text = "hearth-sync-scenario 2\nseed 22768\ndevice \"Work\" hfsplus -18000\n---\n\
        \"Work\" create \"n3\" c9\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let mut after = t.steps.last().expect("a step").after.clone();
    assert_eq!(
        after.server.tree.hash_at("n3").map(String::as_str),
        Some("c9")
    );
    let d = after.devices.get_mut("Work").expect("Work");
    d.synced = edited(&d.synced, |s| {
        s.entries.remove("n3");
        s.ids.remove("n3");
    });
    let step = |action: RequestKind, outcome: Outcome, after: &Snapshot| {
        Step::new(
            Event::Engine {
                device: "Work".into(),
                action: EngineAction::Request(Request {
                    kind: action,
                    outcome,
                }),
            },
            after.clone(),
        )
    };
    t.steps.push(Step::new(
        Event::Engine {
            device: "Work".into(),
            action: EngineAction::Died,
        },
        after.clone(),
    ));
    // (The read of home's feed to its end, named: the eleventh review's
    // finding 4, a read that names no mount tells of no path.)
    let home = after.server.mounts[""].id.clone();
    t.steps.push(step(
        RequestKind::MountRead {
            mount: home,
            last_page,
        },
        Outcome::Done,
        &after,
    ));
    if let Some(change) = between {
        after.server.tree = edited(&after.server.tree, change);
        t.steps.push(Step::new(
            Event::Person {
                side: Side::Web,
                act: Act::Edit {
                    path: "n3".into(),
                    content: after.server.tree.hash_at("n3").cloned().unwrap_or_default(),
                },
                applied: true,
            },
            after.clone(),
        ));
    }
    t.steps.push(step(
        RequestKind::Upload {
            path: "n3".into(),
            entry: None,
            hash: "c9".into(),
        },
        Outcome::Refused(409, "exists".into()),
        &after,
    ));
    check_trace(&t, &CheckConfig::plan_defaults())
        .into_iter()
        .filter(|v| {
            v.expected
                .starts_with("a file equal on both sides with no row adopted as one node")
        })
        .collect()
}

/// The adopt check on the stand-in's own reads (the twelfth review's
/// finding 1: it judged no run, since no producer named a read). Work's
/// `n3` is synced; its database is lost; with news on the web, the
/// stand-in's new life reads home's feed, named. The wrong engine, whose
/// record of `n3` is gone when that read is answered, sends the bytes
/// again right after it: reported by the adopt check, on the stand-in's
/// own named read.
#[test]
fn the_adopt_check_judges_the_stand_ins_reads() {
    use hearth_sync_model::trace::{Outcome, Request, RequestKind, Step};
    let text = "hearth-sync-scenario 2\nseed 22768\ndevice \"Work\" hfsplus -18000\n---\n\
        \"Work\" create \"n3\" c9\nsettle\nfault \"Work\" db-deleted\nweb create \"m\" c4\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(all_found(&t), "");
    let lost = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Fault { .. }))
        .expect("the lost database");
    let read = (lost..t.steps.len())
        .find(|i| {
            matches!(
                &t.steps[*i].event,
                Event::Engine {
                    action: EngineAction::Request(Request {
                        kind: RequestKind::MountRead { .. },
                        outcome: Outcome::Done,
                    }),
                    ..
                }
            )
        })
        .expect("the new life's read, named");
    // (No row of `n3` when the read is answered: the record lost, as the
    // store cut of seed 22768 took it.)
    let d = t.steps[read].after.devices.get_mut("Work").expect("Work");
    d.synced = edited(&d.synced, |s| {
        s.entries.remove("n3");
        s.ids.remove("n3");
    });
    let after = t.steps[read].after.clone();
    t.steps.insert(
        read + 1,
        Step::new(
            Event::Engine {
                device: "Work".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::Upload {
                        path: "n3".into(),
                        entry: None,
                        hash: "c9".into(),
                    },
                    outcome: Outcome::Refused(409, "exists".into()),
                }),
            },
            after,
        ),
    );
    assert!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v
                .expected
                .starts_with("a file equal on both sides with no row adopted as one node")),
        "{}",
        all_found(&t)
    );
}

/// The simulator's seed 22768 and the lead's ruling (E84): after a store
/// cut took the record of its upload, Work's new life reads the changes
/// (Hearth holds `n3` with `c9`, its disk `n3` with `c9`, no row) and
/// sends the bytes again (refused 409). The creation row of 3.5 adopts
/// equal files as one node with no transfer ([`adopt_case`]).
#[test]
fn sim_22768_an_equal_file_with_no_row_is_adopted_not_sent_again() {
    assert_eq!(adopt_case(None, true).len(), 1);
}

/// A read short of the feed's last page tells of no path (sync-api 6.3:
/// paged; the twelfth review's mutant `mount-read-any-page`): the same
/// upload after such a read is no repeat of anything heard.
#[test]
fn the_adopt_check_hears_a_feed_only_to_its_last_page() {
    assert_eq!(adopt_case(None, false), Vec::new());
}

/// The adopt check binds only what the device heard: a web edit of `n3`
/// after the read (Hearth's content no longer the device's) leaves the
/// upload no repeat of anything heard (the eleventh review's mutant
/// `adopt-hearth-now-unchecked`); and a new entry of the same content at
/// `n3` after the read (deleted and made again on the web) is not the
/// entry the device heard (its mutant `adopt-any-entry`).
#[test]
fn the_adopt_check_binds_only_the_entry_and_content_heard() {
    let edited_after: &dyn Fn(&mut PathTree) = &|t| {
        t.entries.insert(
            "n3".into(),
            Kind::File {
                hash: "c10".into(),
                mtime: 0,
            },
        );
    };
    assert_eq!(adopt_case(Some(edited_after), true), Vec::new());
    let made_again: &dyn Fn(&mut PathTree) = &|t| {
        let fresh = t.ids.values().max().copied().unwrap_or_default() + 1000;
        t.ids.insert("n3".into(), fresh);
    };
    assert_eq!(adopt_case(Some(made_again), true), Vec::new());
}

/// R19's "held to Hearth's bytes once known": `F` is a file a backend act
/// made (hash null) that both devices downloaded; A's person edits it, and
/// the upload through the API gives the entry a hash again. B's next
/// download of `F`, altered in flight and placed by an engine that trusts
/// it (`TrustCorruptDownload`), is I5's at B's file: the hash is known by
/// then (what B then sends up is Hearth's I5 either way; the eleventh
/// review's mutant `hash-never-known-again`: an entry once
/// hash-null stayed so for good, and the altered bytes passed).
#[test]
fn a_hash_null_entry_written_through_the_api_is_held_to_its_hash_again() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ext4 +0\ndevice \"B\" ext4 +0\n---\n\
        web mkdir \"F\"\nsettle\nadmin backend-retype \"F\" c1\nsettle\n\
        fault \"B\" corrupt 1\n\"A\" edit \"F\" d1\nsettle\n";
    let sc = Scenario::parse(text).expect("the scenario");
    assert_eq!(all_found(&run(&sc, Mutant::None)), "");
    let wrong = run(&sc, Mutant::TrustCorruptDownload);
    assert!(
        check_trace(&wrong, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == Guarantee::I5
                && v.device.as_deref() == Some("B")
                && v.expected == "only whole, verified contents at real names"),
        "{}",
        all_found(&wrong)
    );
}

/// The property run's seed 42310 (span 42000-43999 at d189c46): Lap's
/// file `d2/n3` is denied by its path; after a restore under a write the
/// base is lost, and Lap's person moves `d2` into `d10`. The file is then
/// at `d10/d2/n3`, which the disk does not deny: the resync reads it there
/// and takes up its row. The rule read the file as unread because the
/// path it once had is denied.
#[test]
fn sim_prop_42310_a_file_moved_out_of_a_denied_path_is_read_at_its_place() {
    let text = "hearth-sync-scenario 2\nseed 42310\ndevice \"Lap\" fat +0\n---\n\
        web mkdir \"d2\"\nweb create \"d2/n2\" c1\n\"Lap\" create \"d2/n3\" c11\nsettle\n\
        fault \"Lap\" deny \"d2/n3\"\nfault \"Lap\" restore-under-write\n\"Lap\" edit \"d2/n2\" c13\n\
        admin e2ee-required on\n\"Lap\" mkdir \"d10\"\n\"Lap\" rename \"d2\" \"d10/d2\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults()),
        vec![],
        "{}",
        all_found(&t)
    );
}

/// Seeds 66895 and 67303 of the span 66000 on fe7d7da (I8, and I7 for a
/// loop; a fault of the merge, the same on fa74156). On ext4 Lap holds
/// `K\u{212a}` (Kelvin sign: `KK` in NFC) synced, and its person renames
/// Hearth's `kk` to plain `KK`: a second spelling of a name another of
/// its items has, which Hearth keeps under `kk` (R4, seed 2208). Only the
/// name waits: the content syncs through the pair both ways (the lead's
/// ruling on seed 3861). The merge kept both sides' contents as they
/// were, so the web's edit never came down (66895), and with an edit on
/// each side the same conflict was made every round (67303). Now the
/// rows decide the content, and the synced row records it at Hearth's
/// place.
const SEED_66895: &str = r#"hearth-sync-scenario 2
seed 66895
device "Lap" ext4 +46800
---
web mkdir "d2"
web mkdir "d3"
"Lap" rename "d3" "d2/d3"
"Lap" create "d2/d3/K\u{212a}" c6
web create "d2/d3/kk" c7
"Lap" rename "d2/d3/kk" "d2/d3/KK"
web edit "d2/d3/kk" c19
settle
"#;

const SEED_67303: &str = r#"hearth-sync-scenario 2
seed 67303
device "Lap" ext4 +19800
---
"Lap" create "K\u{212a}" c3
web create "kk" c4
"Lap" rename "kk" "KK"
web edit "kk" c12
"Lap" edit "KK" c14
settle
"#;

#[test]
fn seeds_66895_67303_a_second_spelling_syncs_its_content_through_the_pair() {
    passes_text(SEED_66895);
    passes_text(SEED_67303);
}

/// M35, the simulator's quick seed 71148 (I1, "content c0, which no
/// person replaced or deleted, on Hearth or listed on a device"). A
/// checker fault, in the settled outcome. Work makes `n6` with `c0`; the
/// web writes `c8`, `c9`, `c0` again and `c10`. The first replace retired
/// `c0` of `n6`, and the record of it ("a file is retired once however
/// many people replace it") held the second `c0`, a new version of the
/// same file, for retired already: the last replace retired nothing, and
/// `c0` was looked for at the settled point. A content written into a
/// file is a new version, which a later replace retires again. The twin:
/// offline, the person deletes the synced `n1`, makes it again with the
/// same content and deletes it again.
const M35_SEED_71148: &str = r#"hearth-sync-scenario 2
seed 71148
device "Lap" apfs +0
device "Work" apfs +0
---
"Work" create "n6" c0
settle
web edit "n6" c8
web edit "n6" c9
web edit "n6" c0
web edit "n6" c10
settle
"#;

const M35_TWIN_DELETED_TWICE: &str = r#"hearth-sync-scenario 2
seed 71148
device "Lap" ext4 +0
---
web create "n1" c0
settle
fault "Lap" offline
"Lap" delete "n1"
"Lap" create "n1" c0
"Lap" delete "n1"
fault "Lap" online
settle
"#;

#[test]
fn m35_seed_71148_content_written_again_is_a_new_version() {
    passes_text(M35_SEED_71148);
    passes_text(M35_TWIN_DELETED_TWICE);
}
