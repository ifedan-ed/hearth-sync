//! The proof that the checkers bite: each deliberately broken sync of
//! tests/common must be reported by the checker meant for it, on a short
//! scenario that provokes its defect, while the unbroken sync passes the
//! same scenario clean.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, check_i13, check_trace};
use hearth_sync_model::scenario::Scenario;

/// The scenario text with the usual header.
fn scenario(devices: &str, mounts: &str, ops: &str) -> Scenario {
    let text = format!("hearth-sync-scenario 1\nseed 0\n{devices}\n{mounts}\n---\n{ops}\n");
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

const ONE: &str = "device \"A\" ext4 +0";

/// The unbroken sync passes `sc`; the mutant is caught by `g`, by the
/// rule meant for it: a violation whose expectation holds `words` (the
/// review's note 27: a guarantee has several rules, and a mutant caught
/// by another rule than its own proves nothing about that rule).
fn bites(mutant: Mutant, g: Guarantee, words: &str, sc: &Scenario) {
    let cfg = CheckConfig::plan_defaults();
    let clean = check_trace(&run(sc, Mutant::None), &cfg);
    assert!(
        clean.is_empty(),
        "the unbroken sync fails the scenario for {mutant:?}:\n{}",
        clean
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
    let found = check_trace(&run(sc, mutant), &cfg);
    assert!(
        found
            .iter()
            .any(|v| v.guarantee == g && v.expected.contains(words)),
        "{mutant:?} not caught by the rule of {g} that says {words:?}; found:\n{}",
        found
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn conflict() -> Scenario {
    scenario(
        ONE,
        "",
        "web create \"f.txt\" c1\nsettle\nfault \"A\" offline\n\"A\" edit \"f.txt\" c2\nweb edit \"f.txt\" c3\nfault \"A\" online\nsettle",
    )
}

fn no_trash() -> Scenario {
    scenario(
        ONE,
        "mount \"Team\" trash=no versions=no perms=31 at-start=yes",
        "web create \"Team/a.txt\" c1\nsettle\nweb delete \"Team/a.txt\"\nsettle",
    )
}

/// R52, outside-delete: on a mount without trash the device's copy goes
/// to the computer's trash; one unlinked is reported under I1.
#[test]
fn i1_unlinks_where_hearth_keeps_nothing() {
    bites(
        Mutant::UnlinksWhereHearthKeepsNothing,
        Guarantee::I1,
        "R52",
        &no_trash(),
    );
}

/// R52, replace-synced: "A mutant that keeps a copy in `.hearthsync/` is
/// reported".
#[test]
fn i10_keeps_a_copy_of_what_it_replaced() {
    bites(
        Mutant::KeepsCopies,
        Guarantee::I10,
        "recovered/",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\nweb edit \"f.txt\" c2\nsettle",
        ),
    );
}

/// R6 (the review's finding 14): a departed share's folder stays exactly
/// as it is; a sync that takes it off the disk is reported.
#[test]
fn i10_takes_a_departed_share_away() {
    bites(
        Mutant::RemovesDepartedShare,
        Guarantee::I10,
        "departed share",
        &scenario(
            ONE,
            "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
            "web create \"Team/a.txt\" c1\nsettle\nadmin share-leave \"Team\"\nsettle",
        ),
    );
}

/// R6 (the review of 2026-11-28, finding 10): the person's act inside a
/// departed share's folder releases nothing else in it. Team leaves while
/// the device is away; its person deletes `Team/b.txt`; a sync that then
/// takes `Team/a.txt` away is reported by R6 itself.
#[test]
fn i10_takes_a_departed_share_away_after_an_act_inside_it() {
    bites(
        Mutant::RemovesDepartedShare,
        Guarantee::I10,
        "departed share",
        &scenario(
            ONE,
            "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
            "web create \"Team/a.txt\" c1\nweb create \"Team/b.txt\" c2\nsettle\nfault \"A\" offline\nadmin share-leave \"Team\"\n\"A\" delete \"Team/b.txt\"\nfault \"A\" online\nsettle",
        ),
    );
}

/// The review's finding 11: a replace recorded as an upload alone, with
/// no write, changes Hearth's files outside any write.
#[test]
fn i3_replaces_by_an_upload_alone() {
    bites(
        Mutant::ReplacesByUploadAlone,
        Guarantee::I3,
        "only by a write",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\n\"A\" edit \"f.txt\" c2\nsettle",
        ),
    );
}

#[test]
fn i2_drop_conflict_copy() {
    bites(
        Mutant::DropConflictCopy,
        Guarantee::I2,
        "conflict copy",
        &conflict(),
    );
}

#[test]
fn i3_blind_writes() {
    bites(
        Mutant::BlindWrites,
        Guarantee::I3,
        "If-None-Match",
        &scenario(ONE, "", "\"A\" create \"f.txt\" c1\nsettle"),
    );
}

#[test]
fn i4_partial_visible() {
    bites(
        Mutant::PartialVisible,
        Guarantee::I4,
        "whole, verified",
        &scenario(ONE, "", "web create \"f.txt\" c1\nsettle"),
    );
}

#[test]
fn i5_trust_corrupt_download() {
    bites(
        Mutant::TrustCorruptDownload,
        Guarantee::I5,
        "whole, verified",
        &scenario(
            ONE,
            "",
            "fault \"A\" corrupt 1\nweb create \"f.txt\" c1\nsettle",
        ),
    );
}

#[test]
fn i6_delete_on_missing_root() {
    bites(
        Mutant::DeleteOnMissingRoot,
        Guarantee::I6,
        "while the root is",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\nfault \"A\" root-vanish\nweb create \"g.txt\" c2\nfault \"A\" root-back\nsettle",
        ),
    );
}

#[test]
fn i6_epoch_read_as_retention() {
    bites(
        Mutant::EpochAsRetention,
        Guarantee::I6,
        "without its history",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\n\"A\" create \"new.txt\" c2\nadmin restore\nsettle",
        ),
    );
}

#[test]
fn i7_sync_loop() {
    bites(
        Mutant::SyncLoop,
        Guarantee::I7,
        "only the wait",
        &scenario(ONE, "", "web create \"f.txt\" c1\nsettle"),
    );
}

#[test]
fn i8_names_not_nfc() {
    bites(
        Mutant::NoNfc,
        Guarantee::I8,
        "in NFC",
        &scenario(
            "device \"A\" hfsplus +0",
            "",
            "\"A\" create \"Caf\\u{e9}.txt\" c1\nsettle",
        ),
    );
}

#[test]
fn i9_duplicate_copy() {
    bites(Mutant::DuplicateCopy, Guarantee::I9, "at most", &conflict());
}

#[test]
fn i9_dropped_copy_loses_a_version() {
    // Dropping the copy is also caught as the losing version gone (I1).
    bites(
        Mutant::DropConflictCopy,
        Guarantee::I1,
        "which no person replaced or deleted",
        &conflict(),
    );
}

#[test]
fn i10_refused_name_touched() {
    bites(
        Mutant::SanitizeRefusedNames,
        Guarantee::I10,
        "people gave",
        &scenario(
            ONE,
            "",
            "\"A\" create \"a\\\\b\" c1\n\"A\" create \"x.txt\" c2\nsettle",
        ),
    );
}

#[test]
fn i11_reupload_after_crash() {
    bites(
        Mutant::ReuploadAfterCrash,
        Guarantee::I11,
        "second upload",
        &scenario(
            ONE,
            "",
            "fault \"A\" crash 1\n\"A\" create \"f.txt\" c1\nsettle",
        ),
    );
}

#[test]
fn i12_redownload_after_db_loss() {
    bites(
        Mutant::RedownloadAfterDbLoss,
        Guarantee::I12,
        "adopted without transfer",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\nfault \"A\" db-deleted\nweb create \"g.txt\" c2\nsettle",
        ),
    );
}

#[test]
fn i13_nondeterministic_log() {
    let sc = scenario(ONE, "", "web create \"f.txt\" c1\nsettle");
    assert_eq!(
        check_i13(&run(&sc, Mutant::None).log, &run(&sc, Mutant::None).log),
        None
    );
    let a = run(&sc, Mutant::NondeterministicLog);
    let b = run(&sc, Mutant::NondeterministicLog);
    let v = check_i13(&a.log, &b.log).expect("caught");
    assert_eq!(v.guarantee, Guarantee::I13);
}

fn mass() -> Scenario {
    let mut ops = String::from("web mkdir \"m\"\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"m/f{i}.txt\" c{i}");
    }
    ops.push_str("settle\n\"A\" delete \"m\"\nconfirm \"A\"\nsettle");
    scenario(ONE, "", &ops)
}

#[test]
fn mass_change_without_pause() {
    bites(
        Mutant::NoMassGuard,
        Guarantee::MassChange,
        "a pause",
        &mass(),
    );
}

/// The lead's ruling R1W: 60 of a mount's 100 files deleted on the web
/// in batches of five, settled after each; the person confirms before
/// every settle (where nothing waits that does nothing). The count runs
/// across the settled points, so the device pauses before the 51st;
/// a guard that starts its count again at each settled point never
/// pauses, and that is reported.
#[test]
fn r1w_a_count_that_ends_at_a_settled_point() {
    let mut ops = String::new();
    for i in 0..100 {
        let _ = writeln!(ops, "web create \"f{i}\" c{i}");
    }
    ops.push_str("settle\n");
    for batch in 0..12 {
        for i in 0..5 {
            let _ = writeln!(ops, "web delete \"f{}\"", batch * 5 + i);
        }
        ops.push_str("confirm \"A\"\nsettle\n");
    }
    let sc = scenario(ONE, "", ops.trim_end());
    bites(
        Mutant::MassCountEndsAtSettle,
        Guarantee::MassChange,
        "a pause before",
        &sc,
    );
    // The unbroken guard paused once, at the eleventh batch.
    let t = run(&sc, Mutant::None);
    let pauses: Vec<usize> = t
        .steps
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            s.after.devices["A"].paused.is_some() && t.before(*i).devices["A"].paused.is_none()
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(pauses.len(), 1, "{pauses:?}");
    let deleted_before = 100 - t.before(pauses[0]).devices["A"].tree.entries.len();
    assert_eq!(deleted_before, 50);
}

/// R1, Maintainer's option (b): fifty of a mount's hundred files deleted on
/// the web in batches of five, then two days pass, then ten more. The
/// quiet day ended the count, so no pause is due; a guard that ignores
/// the quiet day pauses at the eleventh batch, and that pause is
/// reported as not due.
#[test]
fn r1b_a_count_that_ignores_a_quiet_day() {
    let mut ops = String::new();
    for i in 0..100 {
        let _ = writeln!(ops, "web create \"f{i}\" c{i}");
    }
    ops.push_str("settle\n");
    for batch in 0..12 {
        if batch == 10 {
            ops.push_str("wait 172800\n");
        }
        // Each batch reaches the device at once, as one plan.
        ops.push_str("fault \"A\" offline\n");
        for i in 0..5 {
            let _ = writeln!(ops, "web delete \"f{}\"", batch * 5 + i);
        }
        ops.push_str("fault \"A\" online\nconfirm \"A\"\nsettle\n");
    }
    let sc = scenario(ONE, "", ops.trim_end());
    bites(
        Mutant::MassCountIgnoresQuietDay,
        Guarantee::MassChange,
        "a pause only before",
        &sc,
    );
    let t = run(&sc, Mutant::None);
    assert!(
        t.steps
            .iter()
            .all(|s| s.after.devices["A"].paused.is_none())
    );
}

/// 3.11: a confirmation answers the pause the device shows. Device B is
/// confirmed before it has anything to ask about; when A's confirmed
/// delete reaches it, B must pause and be confirmed again.
#[test]
fn a_confirmation_given_ahead_answers_nothing() {
    let mut ops = String::from("web mkdir \"m\"\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"m/f{i}.txt\" c{i}");
    }
    ops.push_str("settle\n\"A\" delete \"m\"\nconfirm \"B\"\nconfirm \"A\"\nconfirm \"B\"\nsettle");
    let sc = scenario("device \"A\" ext4 +0\ndevice \"B\" ext4 +0", "", &ops);
    bites(
        Mutant::TakesConfirmationAhead,
        Guarantee::MassChange,
        "a pause before",
        &sc,
    );
}

/// 3.11: the guard pauses before a change past both thresholds and for
/// nothing else; a pause before one delete is not due.
#[test]
fn a_pause_not_due_is_reported() {
    let sc = scenario(
        ONE,
        "",
        "web create \"f.txt\" c1\nsettle\n\"A\" delete \"f.txt\"\nconfirm \"A\"\nsettle",
    );
    bites(
        Mutant::PausesWithoutCause,
        Guarantee::MassChange,
        "a pause only before",
        &sc,
    );
}

/// 3.11, MR2 (the lead's rule on named crossings, 2026-12-04): a pause
/// names only the counts that are past both thresholds. Forty files of
/// `e` are deleted unasked (under the thresholds); the sixty of `Team/d`
/// then make the pause due for the share, and the mutant names home's
/// forty with it.
#[test]
fn naming_a_count_under_the_thresholds_is_caught() {
    let mut ops = String::from("web mkdir \"e\"\nweb mkdir \"Team/d\"\n");
    for i in 0..40 {
        let _ = writeln!(ops, "web create \"e/f{i}\" a{i}");
    }
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"Team/d/f{i}\" b{i}");
    }
    ops.push_str("settle\nweb delete \"e\"\nsettle\nweb delete \"Team/d\"\nconfirm \"A\"\nsettle");
    let sc = scenario(
        ONE,
        "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
        &ops,
    );
    bites(
        Mutant::NamesEveryCount,
        Guarantee::MassChange,
        "a pause names only the mounts and sides whose own count is past both thresholds",
        &sc,
    );
}

#[test]
fn trusting_mtimes_loses_a_version() {
    let sc = scenario(
        ONE,
        "",
        "web create \"f.txt\" c1\nsettle\nfault \"A\" offline\nfault \"A\" skew -94608000\n\"A\" edit \"f.txt\" c2\nweb edit \"f.txt\" c3\nfault \"A\" online\nsettle",
    );
    bites(
        Mutant::TrustMtimes,
        Guarantee::I1,
        "which no person replaced or deleted",
        &sc,
    );
}

/// A waiting item: two names an NTFS device holds as one.
fn case_pair() -> Scenario {
    scenario(
        "device \"A\" ntfs +0",
        "",
        "web create \"Report.pdf\" c1\nweb create \"report.pdf\" c2\nsettle",
    )
}

fn read_only_edit() -> Scenario {
    scenario(
        ONE,
        "mount \"Team\" trash=yes versions=yes perms=1 at-start=yes",
        "web create \"Team/a.txt\" c1\nsettle\n\"A\" edit \"Team/a.txt\" c2\nsettle",
    )
}

#[test]
fn i10_untrue_name_clash_listing() {
    // A listing explains a difference only when it is true: a synced
    // file's own copy on Hearth is not "another item with the same name".
    bites(
        Mutant::ListsEditAsClash,
        Guarantee::I10,
        "true of this item",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\n\"A\" edit \"f.txt\" c2\nsettle",
        ),
    );
}

#[test]
fn i10_untrue_read_only_edit_listing() {
    bites(
        Mutant::KeepsRefusedEditInPlace,
        Guarantee::I10,
        "true of this item",
        &read_only_edit(),
    );
}

#[test]
fn i8_kept_name_must_keep_syncing_content() {
    // R10: the pointer of an item kept under its old name excuses the
    // name, never the content.
    bites(
        Mutant::FreezesKeptName,
        Guarantee::I8,
        "to hold",
        &scenario(
            "device \"A\" ntfs +0",
            "",
            "web create \"f.txt\" c1\nsettle\nfault \"A\" offline\nweb rename \"f.txt\" \"f?.txt\"\nweb edit \"f?.txt\" c2\nfault \"A\" online\nsettle",
        ),
    );
}

#[test]
fn i10_listed_content_touched() {
    bites(
        Mutant::TouchesListedContent,
        Guarantee::I10,
        "untouched",
        &scenario(
            ONE,
            "",
            "\"A\" create \"a\\\\b\" c1\n\"A\" create \"x.txt\" c2\nsettle",
        ),
    );
}

#[test]
fn i10_waiting_item_renamed_on_hearth() {
    // 3.8: "The engine never renames a file on Hearth because one device
    // cannot hold its name."
    bites(
        Mutant::RenamesWaitingItem,
        Guarantee::I10,
        "not written by this device",
        &case_pair(),
    );
}

#[test]
fn i10_departed_share_renamed_and_uploaded() {
    bites(
        Mutant::RenamesDepartedShare,
        Guarantee::I10,
        "people gave",
        &scenario(
            ONE,
            "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
            "web create \"Team/a.txt\" c1\nsettle\nadmin share-leave \"Team\"\nsettle",
        ),
    );
}

#[test]
fn i7_deleted_file_uploaded_again() {
    bites(
        Mutant::ResurrectsDeleted,
        Guarantee::I7,
        "gone: a person replaced",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\nweb delete \"f.txt\"\nsettle",
        ),
    );
}

#[test]
fn i3_blind_retry_over_a_newer_version() {
    // R27: what a write removes from Hearth must be the device's synced
    // content for that entry; a condition on the newest etag is not it.
    bites(
        Mutant::RetriesBlindly,
        Guarantee::I3,
        "synced content for that entry",
        &conflict(),
    );
}

#[test]
fn i3_synced_tree_set_without_a_download() {
    bites(
        Mutant::RecordsUnverified,
        Guarantee::I3,
        "both had it",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\nweb edit \"f.txt\" c2\nsettle",
        ),
    );
}

#[test]
fn i7_feed_read_when_settled() {
    // R25: a settled device sends the wait, the ack, its token's
    // rotation and the slow retry of what it lists as waiting; no read.
    bites(
        Mutant::ReadsFeedWhenSettled,
        Guarantee::I7,
        "only the wait",
        &scenario(ONE, "", "web create \"f.txt\" c1\nsettle"),
    );
}

#[test]
fn i10_engine_name_on_hearth_must_be_listed() {
    // R21 part 1: required on Hearth, not "listed or not".
    bites(
        Mutant::HidesEngineName,
        Guarantee::I10,
        "engine_name",
        &scenario(ONE, "", "web create \"x.hearthtmp\" c1\nsettle"),
    );
}

#[test]
fn i3_folder_deleted_over_what_the_device_never_synced() {
    // R21 part 3 (its test d): litter another client uploaded keeps the
    // folder on Hearth; the one-request delete would take it along.
    bites(
        Mutant::DeletesFolderOverIgnored,
        Guarantee::I3,
        "synced content for that entry",
        &scenario(
            ONE,
            "",
            "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nweb create \"d/Thumbs.db\" c2\nsettle\n\"A\" delete \"d\"\nsettle",
        ),
    );
}

#[test]
fn i3_folder_deleted_over_an_item_the_device_lists_as_kept_on_hearth() {
    // R21 part 3: "a name it cannot hold ... stays on Hearth, and so do
    // the folders above it." The item's content is one the device holds
    // as synced (a copy), so only the listing tells that the entry was
    // never the device's.
    bites(
        Mutant::DeletesFolderOverIgnored,
        Guarantee::I3,
        "leave on Hearth what this device does not sync",
        &scenario(
            "device \"A\" ntfs +0",
            "",
            "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nweb copy \"d/a.txt\" \"d/a:b\"\nsettle\n\"A\" delete \"d\"\nsettle",
        ),
    );
}

#[test]
fn i2_unsynced_file_left_under_its_temporary_name() {
    // R24 (e): at a settled point no unsynced content is in the
    // temporary places.
    bites(
        Mutant::LeavesUnsyncedInTemp,
        Guarantee::I2,
        "settled point",
        &conflict(),
    );
}

#[test]
fn i7_feed_read_after_a_network_change() {
    // R25: "When its host reports that the network changed, it ends its
    // open wait and starts a new one, and nothing else."
    bites(
        Mutant::ReadsFeedOnNetworkChange,
        Guarantee::I7,
        "only the wait",
        &scenario(
            ONE,
            "",
            "web create \"f.txt\" c1\nsettle\nfault \"A\" network-change\nsettle",
        ),
    );
}

#[test]
fn i10_ignored_file_uploaded() {
    // R16, R21 part 2: an ignored name is never uploaded.
    bites(
        Mutant::UploadsIgnored,
        Guarantee::I10,
        "outside sync",
        &scenario(ONE, "", "\"A\" create \"x.tmp\" c1\nsettle"),
    );
}

#[test]
fn i10_ignored_file_removed_with_its_folder() {
    // 3.14: "a folder cannot be removed locally by sync while ignored
    // files remain in it".
    bites(
        Mutant::RemovesIgnoredWithFolder,
        Guarantee::I10,
        "outside sync",
        &scenario(
            ONE,
            "",
            "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nsettle\n\"A\" create \"d/Thumbs.db\" c2\nweb delete \"d\"\nsettle",
        ),
    );
}

#[test]
fn i10_failed_request_read_as_a_mount_gone() {
    // R31: "Absent from the mounts answer means gone, and only that."
    bites(
        Mutant::ListsFailedMountAsGone,
        Guarantee::I10,
        "no longer shared",
        &scenario(
            ONE,
            "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes",
            "web create \"Team/a.txt\" c1\nsettle\nfault \"A\" drop 1\nweb create \"Team/b.txt\" c2\nsettle",
        ),
    );
}

/// A delete made on the device while it was offline, not yet sent.
fn unsent_delete(then: &str) -> Scenario {
    scenario(
        ONE,
        "",
        &format!(
            "web create \"f.txt\" c1\nsettle\nfault \"A\" offline\n\"A\" delete \"f.txt\"\n{then}\nfault \"A\" online\nsettle"
        ),
    )
}

#[test]
fn i6_unsent_delete_sent_after_a_restore() {
    // R22: after a changed epoch the mount is resynced without its
    // base; nothing is deleted on either side.
    bites(
        Mutant::EpochAsRetention,
        Guarantee::I6,
        "without its history",
        &unsent_delete("admin restore"),
    );
}

#[test]
fn i12_delete_derived_after_a_lost_database() {
    // R13: the device cannot tell "deleted here" from "never had it";
    // the file comes back.
    bites(
        Mutant::DeletesAfterDbLoss,
        Guarantee::I12,
        "without its history",
        &unsent_delete("fault \"A\" db-deleted"),
    );
}

#[test]
fn i2_rest_while_the_replaced_file_waits() {
    // R24 (b): "the operation waits for nothing between the two steps:
    // no request, no timer, no other operation, no person."
    bites(
        Mutant::RestsDuringSwapWindow,
        Guarantee::I2,
        "not to go idle",
        &conflict(),
    );
}

#[test]
fn i10_folder_made_again_for_litter_must_be_listed() {
    // R21 part 3: "made again on the device ... and listed once,
    // `kept_for_ignored`".
    bites(
        Mutant::HidesKeptFolder,
        Guarantee::I10,
        "kept_for_ignored",
        &scenario(
            ONE,
            "",
            "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nweb create \"d/Thumbs.db\" c2\nsettle\n\"A\" delete \"d\"\nsettle",
        ),
    );
}

/// The lead's ruling on races/rename-before-finish-answer-lost (the
/// simulator's mutant base-at-current-place, the kill stage's fault): a
/// new file goes up, the answer is lost, the person renames it before the
/// engine syncs again. An engine whose base is the file's present place
/// takes Hearth's place for a move made on Hearth and undoes the rename
/// everywhere. The model's outcome is read from the people's acts, never
/// from the engine's base, so the exact outcome finds it.
#[test]
fn exact_outcome_base_at_current_place_after_a_lost_answer() {
    let sc = scenario(
        "device \"Lap\" ext4 +0\ndevice \"Desk\" ntfs +3600",
        "",
        "web mkdir \"D\"\nsettle\nfault \"Lap\" lose-answer 1\n\"Lap\" create \"big.bin\" c28\n\"Lap\" rename \"big.bin\" \"D/big.bin\"\nsettle",
    );
    bites(
        Mutant::BaseAtCurrentPlace,
        Guarantee::I7,
        "the model's settled outcome",
        &sc,
    );
}

/// The lead's sequel to MR27: an engine that records the content a file
/// held before its person's last edit, not the one the upload read and
/// Hearth confirmed, is caught by R27.
#[test]
fn i3_records_the_content_before_the_last_edit() {
    let sc = scenario(
        ONE,
        "",
        "web create \"f\" c1\nsettle\nfault \"A\" offline\n\"A\" edit \"f\" c2\n\"A\" edit \"f\" c3\nfault \"A\" online\nsettle",
    );
    bites(
        Mutant::RecordsStaleContent,
        Guarantee::I3,
        "both had it",
        &sc,
    );
}

/// Hearth restored between a device's plan and its write (contract (l),
/// the simulator's E30): the edit's replace arrives on the epochs the
/// device last applied.
fn restore_under_a_write() -> Scenario {
    scenario(
        ONE,
        "",
        "web create \"f.txt\" c1\nsettle\nfault \"A\" restore-under-write\n\"A\" edit \"f.txt\" c2\nsettle",
    )
}

#[test]
fn i3_writes_on_a_restored_past() {
    bites(
        Mutant::WritesOnARestoredPast,
        Guarantee::I3,
        "a write planned in a past a restore took away refused 412",
        &restore_under_a_write(),
    );
}

#[test]
fn i3_resends_after_an_epoch_refusal() {
    bites(
        Mutant::ResendsAfterEpochRefusal,
        Guarantee::I3,
        "no write on the past it was refused for",
        &restore_under_a_write(),
    );
}

/// The simulator's world/root-vanishes-during-a-scan in the model's words:
/// the root goes inside the round's first step, after the round found it
/// there, and comes back as it was.
fn root_vanishes_during_a_scan() -> Scenario {
    scenario(
        ONE,
        "",
        "web mkdir \"d1\"\nweb create \"d1/a.txt\" c1\nweb create \"d1/b.txt\" c2\nweb create \"c.txt\" c3\nsettle\nfault \"A\" root-vanish-at 1\nfault \"A\" root-back\nsettle",
    )
}

#[test]
fn i6_reads_a_root_that_vanished_during_a_scan_as_empty() {
    bites(
        Mutant::MissingRootAsEmpty,
        Guarantee::I6,
        "dropped from its local picture",
        &root_vanishes_during_a_scan(),
    );
}

/// The simulator's races/edit-after-the-move-to-the-temporary-name in the
/// model's words: Hearth's file is deleted on the web; right after the
/// device moves its file to the temporary name to take it away, a
/// program writes `c2` into it.
fn edit_after_the_move_to_the_temporary_name() -> Scenario {
    scenario(
        ONE,
        "",
        "web create \"f.txt\" c1\nsettle\nfault \"A\" edit-after-rename 1 c2\nweb delete \"f.txt\"\nsettle",
    )
}

#[test]
fn i1_removes_a_temporary_file_unchecked() {
    bites(
        Mutant::RemovesTemporaryUnchecked,
        Guarantee::I1,
        "taken off the device",
        &edit_after_the_move_to_the_temporary_name(),
    );
}

#[test]
fn i2_removes_a_temporary_file_unchecked() {
    bites(
        Mutant::RemovesTemporaryUnchecked,
        Guarantee::I2,
        "found by the compare and kept at a real name",
        &edit_after_the_move_to_the_temporary_name(),
    );
}

/// The lead's ruling `mount_place_taken` (the third review's finding 5):
/// a sync that merges a person's folder at an arriving mount's place
/// into the mount, unlisted, uploads the person's own files into it. The
/// checker judges it from the trees, not from the engine's listing: the
/// writes into the mount (I3). (Once merged the folder is the mount's;
/// a folder left alone but not listed is the I10 rule's, shown in
/// tests/regressions.rs, `review3_finding_5_*`.)
#[test]
fn i3_merges_a_persons_folder_into_an_arriving_mount() {
    bites(
        Mutant::MergesFolderIntoArrivingMount,
        Guarantee::I3,
        "takes a mount's place",
        &scenario(
            ONE,
            "mount \"Team\" trash=yes versions=yes perms=31 at-start=no",
            "fault \"A\" offline\n\"A\" mkdir \"Team\"\n\"A\" create \"Team/n1\" c3\nadmin share-arrive \"Team\"\nweb create \"Team/m1\" c4\nfault \"A\" online\nsettle",
        ),
    );
}

/// The lead's ruling of 2026-12-04 ("Holds keep names and moves, never
/// unsent content, without exception"; seed 28211): a sync that keeps an
/// unsent edit on the device only, behind a mount that waits for a place,
/// pointing into the mount and not listed itself. The web moved the
/// folder of the edited file into the waiting mount; the edit belongs on
/// Hearth as a new file in home at its last synced path.
#[test]
fn i10_keeps_an_unsent_edit_waiting_behind_a_mount() {
    bites(
        Mutant::HoldsUnsentEdits,
        Guarantee::I10,
        "an unsent edit behind a hold of a mount",
        &scenario(
            ONE,
            "mount \"Club\" trash=yes versions=yes perms=31 at-start=no",
            "web mkdir \"d1\"\nweb create \"d1/n1\" c1\nsettle\nfault \"A\" offline\n\"A\" mkdir \"Club\"\n\"A\" create \"Club/n2\" c2\nadmin share-arrive \"Club\"\nweb rename \"d1\" \"Club/d1\"\n\"A\" edit \"d1/n1\" c9\nfault \"A\" online\nsettle",
        ),
    );
}

/// `n` lines of `line(i)` for `i` in `from..from + n`.
fn lines(from: usize, n: usize, line: impl Fn(usize) -> String) -> String {
    (from..from + n).fold(String::new(), |mut all, i| {
        let _ = writeln!(all, "{}", line(i));
        all
    })
}

/// `n` files `M/f<i>` on the web, settled, then the device away while
/// `first` happens, back (it asks), away again while it is confirmed and
/// `then` happens, and back, confirmed, settled.
fn approved_then(n: usize, first: &str, then: &str) -> Scenario {
    let ops = format!(
        "web mkdir \"M\"\n{}settle\nfault \"A\" offline\n{first}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{then}fault \"A\" online\nconfirm \"A\"\nsettle",
        lines(0, n, |i| format!("web create \"M/f{i}\" c{i}")),
    );
    scenario(ONE, "", &ops)
}

/// R1's denominator (the lead's ruling of 2026-12-05): 500 of 1,000
/// files approved for removal, then 240 of the 500 kept removed on the
/// web while they wait: 240 of the 500 to stay is past the line. The
/// mutant counts against all 1,000 and asks nothing.
#[test]
fn a_line_that_counts_approved_removals_is_caught() {
    bites(
        Mutant::LineCountsApprovedRemovals,
        Guarantee::MassChange,
        "a pause before",
        &approved_then(
            1000,
            &lines(0, 500, |i| format!("web delete \"M/f{i}\"")),
            &lines(500, 240, |i| format!("web delete \"M/f{i}\"")),
        ),
    );
}

/// An approval's end (the lead's ruling of 2026-12-05): 60 of 80 removed
/// on the web, asked, put back before the answer is used; three days
/// later the same 60 are removed again. The mutant still holds the old
/// approval and removes them unasked.
#[test]
fn an_approval_that_outlives_its_change_is_caught() {
    let ops = format!(
        "web mkdir \"M\"\n{}settle\nfault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nwait 259200\nfault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        lines(0, 80, |i| format!("web create \"M/f{i}\" c{i}")),
        lines(0, 60, |i| format!("web delete \"M/f{i}\"")),
        lines(0, 60, |i| format!("web create \"M/f{i}\" c{i}")),
        lines(0, 60, |i| format!("web delete \"M/f{i}\"")),
    );
    bites(
        Mutant::ApprovalIgnoresLaterNews,
        Guarantee::MassChange,
        "a pause before",
        &scenario(ONE, "", &ops),
    );
}

/// A backend act counts by the entry's version (the lead's ruling of
/// 2026-12-05): 60 files edited behind Hearth's back, asked, confirmed,
/// then edited again to the same content. The mutant, blind to the news
/// since its confirmation, carries the replaces out unasked.
#[test]
fn a_backend_act_read_by_content_alone_is_caught() {
    bites(
        Mutant::ApprovalIgnoresLaterNews,
        Guarantee::MassChange,
        "a pause before",
        &approved_then(
            80,
            &lines(0, 60, |i| format!("admin backend-edit \"M/f{i}\" d{i}")),
            &lines(0, 60, |i| format!("admin backend-edit \"M/f{i}\" d{i}")),
        ),
    );
}

/// Overtaking (the lead's ruling of 2026-12-05): 60 approved replaces
/// wait and the web removes the same 60. The mutant takes the removals as
/// part of the replaces' approval and asks nothing.
#[test]
fn removals_riding_on_approved_replaces_are_caught() {
    bites(
        Mutant::CountsOvertakingAsApproved,
        Guarantee::MassChange,
        "a pause before",
        &approved_then(
            80,
            &lines(0, 60, |i| format!("web edit \"M/f{i}\" d{i}")),
            &lines(0, 60, |i| format!("web delete \"M/f{i}\"")),
        ),
    );
}
