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

mod common;

use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Violation, check_trace};
use hearth_sync_model::scenario::Scenario;

/// The scenario of a regression: `header` holds its device and mount
/// lines, `ops` what happens.
fn scenario(header: &str, ops: &str) -> Scenario {
    let text = format!("hearth-sync-scenario 1\nseed 0\n{header}\n---\n{ops}\n");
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
