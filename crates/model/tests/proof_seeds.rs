//! The seeds of the proof dry run on 2d15e0e (spans of 2,000 seeds of
//! `naive_sync_satisfies_every_checker` over 0 to 39999, release, with the
//! coverage gate): each cause found there, shrunk, kept as a named test
//! that runs for ever, beside the seed archive (tests/regressions.rs) so
//! that the two files are edited apart.
//!
//! Invariants of this file, as of the archive: a scenario here is never
//! edited to make it pass, no test is removed, and every test requires
//! zero violations from every checker unless it names the one it shows.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{EngineAction, Event, Request, RequestKind, Trace};

/// The stand-in's run of a shrunk scenario, given as its whole text.
fn played(text: &str) -> Trace {
    let sc = Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    run(&sc, Mutant::None)
}

/// The unbroken stand-in plays the scenario without any violation.
fn passes(text: &str) {
    let found = check_trace(&played(text), &CheckConfig::plan_defaults());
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

/// Seeds 547, 1700, 9767, 24451 and others (I3 reported wrongly). A
/// checker fault, in `check_i3`'s unread files: R27's rule took every
/// `in-use` fault as a file the disk refuses to read, also where the disk
/// had no file at that path (here the root was away), so the row the
/// resync took up for the file once the root was back read as one taken
/// up unread. Only a file the disk has can be in use (docs/model-needs.md;
/// `check_in_use` and the stand-in held so already). Fixed by one watch of
/// files in use for both checkers (`InUseWatch`).
#[test]
fn proof_seed_547_an_in_use_fault_while_the_root_is_away_binds_no_file() {
    passes(
        "hearth-sync-scenario 2\nseed 547\ndevice \"Desk\" ext4 -18000\n---\n\
         \"Desk\" create \"d1\" c11\n\
         settle\n\
         fault \"Desk\" root-vanish-at 1\n\
         fault \"Desk\" in-use \"d1\"\n\
         fault \"Desk\" db-deleted\n\
         settle\n",
    );
}

/// Seeds 31185, 32545, 27443, 19805, 20340, 10376, 18232 and others (I3
/// reported wrongly). The same checker fault's other half: R27's unread
/// files kept a file in use until its `in-use-end` only, after the person
/// had moved the file away (or a replaced root's confirmed disk no longer
/// had it), where the watch of 3.10 ends; the file the engine then put at
/// that name read as unread. Fixed by the one watch (`InUseWatch`).
#[test]
fn proof_seed_31185_a_file_in_use_moved_away_by_its_person_ends_its_watch() {
    passes(
        "hearth-sync-scenario 2\nseed 31185\ndevice \"Lap\" apfs +19800\n---\n\
         web create \"f5.txt\" c4\n\
         fault \"Lap\" in-use \"f5.txt\"\n\
         fault \"Lap\" db-deleted\n\
         settle\n\
         \"Lap\" rename \"f5.txt\" \"F5.TXT\"\n\
         settle\n",
    );
}

/// Seed 29611 (I3, found rightly). A stand-in fault: after a lost
/// database it put Hearth's `d1/n2` in place by copying the bytes of the
/// person's file `d1/n3`, which the disk denies, with no download; the
/// row it then took up rested on a read the disk refuses (R27; the lead's
/// ruling of 2026-12-05 on an unread file). Fixed in the stand-in: only a
/// file the engine may read stands in for a download (`reads_locally`).
#[test]
fn proof_seed_29611_no_local_copy_from_a_denied_file() {
    passes(
        "hearth-sync-scenario 2\nseed 29611\ndevice \"Lap\" apfs +19800\n---\n\
         web mkdir \"d1\"\n\
         web create \"d1/n2\" c2\n\
         settle\n\
         fault \"Lap\" offline\n\
         \"Lap\" rename \"d1/n2\" \"d1/n3\"\n\
         fault \"Lap\" deny \"d1/n3\"\n\
         fault \"Lap\" db-deleted\n\
         settle\n",
    );
}

/// Seed 30528, the same stand-in fault with a file in use: after a
/// restore the stand-in put Hearth's `d1/n2` in place from the bytes of
/// the file in use at `n3/n2`. No checker asks where a put-in-place
/// content was read from once the watch follows the file (the content is
/// right), so the test asks the trace: the file comes down.
#[test]
fn proof_seed_30528_no_local_copy_from_a_file_in_use() {
    let t = played(
        "hearth-sync-scenario 2\nseed 30528\ndevice \"Phone-1\" ntfs +19800\n---\n\
         web mkdir \"d1\"\n\
         web create \"d1/n2\" c6\n\
         settle\n\
         fault \"Phone-1\" in-use \"d1/n2\"\n\
         web rename \"d1\" \"n3\"\n\
         admin restore\n\
         settle\n",
    );
    let downloaded = t
        .steps
        .iter()
        .skip_while(|s| !matches!(s.event, Event::Admin(_)))
        .any(|s| {
            matches!(
                &s.event,
                Event::Engine {
                    action: EngineAction::Request(Request {
                        kind: RequestKind::Download { path, .. },
                        ..
                    }),
                    ..
                } if path == "d1/n2"
            )
        });
    assert!(
        downloaded,
        "d1/n2 put in place without a download after the restore"
    );
    assert_eq!(check_trace(&t, &CheckConfig::plan_defaults()), vec![]);
}

/// Seeds 4773, 12048, 7407 and others (I8, found rightly). A stand-in
/// fault: a denied path is compared in NFC, exactly, wherever the
/// stand-in holds back what it would do there; but at the commit its
/// list of files the disk refuses to read found them by the volume's
/// name, so on NTFS the person's `d3/F4.TXT`, which the round had read
/// and sent as Hearth's new content, read as the denied `d3/f4.txt` and
/// kept its old row. Fixed in the stand-in: the commit compares as the
/// round does.
#[test]
fn proof_seed_4773_a_denied_path_binds_its_own_spelling_only_at_the_commit_too() {
    passes(
        "hearth-sync-scenario 2\nseed 4773\ndevice \"Lap\" ntfs +46800\n---\n\
         web mkdir \"d3\"\n\
         web create \"d3/f4.txt\" c1\n\
         fault \"Lap\" deny \"d3/f4.txt\"\n\
         \"Lap\" rename \"d3/f4.txt\" \"d3/F4.TXT\"\n\
         \"Lap\" edit \"d3/F4.TXT\" c12\n\
         settle\n",
    );
}

/// Seeds 3111, 25565 and 20084 (I10, found rightly). A stand-in fault: a
/// share that left while the device was offline, and that a restore
/// brought back before the device read the mounts again, was still
/// "told" to the device as gone at its next round, and its folder was
/// shut out, listed `no_longer_shared`, beside a share that was there
/// (the lead on seed 20837: judge by what the device was told). Fixed in
/// the stand-in: a restore's return goes the way of any return
/// (`tell_share_back`).
#[test]
fn proof_seed_3111_a_share_a_restore_brings_back_before_the_device_hears_never_left_it() {
    passes(
        "hearth-sync-scenario 2\nseed 3111\ndevice \"Desk\" ntfs +46800\n\
         mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         fault \"Desk\" offline\n\
         admin share-leave \"Club\"\n\
         admin restore\n\
         settle\n",
    );
}

/// Seed 20084: the same, with the restore under a write of another
/// device's (`restore-under-write`).
#[test]
fn proof_seed_20084_a_share_a_restore_under_a_write_brings_back_never_left_it() {
    passes(
        "hearth-sync-scenario 2\nseed 20084\ndevice \"Lap\" ext4 +46800\n\
         device \"Phone-1\" ntfs +3600\n\
         mount \"Team\" trash=no versions=yes perms=1 at-start=yes kind=team\n---\n\
         web create \"n1\" c1\n\
         fault \"Lap\" offline\n\
         fault \"Phone-1\" offline\n\
         fault \"Lap\" restore-under-write\n\
         \"Lap\" edit \"n1\" c6\n\
         admin share-leave \"Team\"\n\
         fault \"Lap\" online\n\
         settle\n",
    );
}

/// Seeds 5754 and 16108 (I8, found rightly). A stand-in fault: a file
/// whose path the disk denies, after a lost database, at a path Hearth
/// also refuses. The hold took the path refusal first, found nothing
/// the round would change there (equal content), and held nothing; the
/// commit then dropped the unread file's row (R27), and the file had
/// neither a row nor a listing. Fixed in the stand-in: a row the round
/// would take up for a file the disk refuses to read is held for that
/// refusal, ahead of Hearth's (`hold_back`).
#[test]
fn proof_seed_5754_an_unread_file_at_a_path_hearth_refuses_is_held_for_the_denial() {
    passes(
        "hearth-sync-scenario 2\nseed 5754\ndevice \"Lap\" apfs -18000\n---\n\
         web mkdir \"d12\"\n\
         web create \"d12/n2\" c102\n\
         fault \"Lap\" deny \"d12/n2\"\n\
         fault \"Lap\" db-deleted\n\
         admin refuse \"d12/n2\" forbidden\n\
         settle\n",
    );
}

/// Seeds 8920, 12681 and 31862: the same with a file in use, after a
/// restore or a lost database.
#[test]
fn proof_seed_8920_a_file_in_use_at_a_path_hearth_refuses_is_held_for_its_use() {
    passes(
        "hearth-sync-scenario 2\nseed 8920\ndevice \"Lap\" apfs +46800\n---\n\
         \"Lap\" create \"n1\" c8\n\
         fault \"Lap\" in-use \"n1\"\n\
         settle\n\
         admin refuse \"n1\" locked\n\
         admin restore\n\
         settle\n",
    );
}

/// Seed 22128 (I3 reported wrongly). A checker fault, in
/// `check_mount_place_taken`: a mount the device syncs, moved on Hearth
/// to the place of a folder of the person's, keeps its old place on the
/// device and its content syncs by identity (the lead's ruling on seed
/// 21045, case (b)); a file of the mount that the device keeps under
/// another name than Hearth's (R10: Hearth renamed it while it was in
/// use) and whose edit goes up to its entry read as the person's folder
/// sending content into the mount. Fixed: the mount's own file, known by
/// its entry at its synced row in the mount's own folder, is no such
/// content.
#[test]
fn proof_seed_22128_the_mounts_own_file_under_another_name_syncs_into_the_moved_mount() {
    passes(
        "hearth-sync-scenario 2\nseed 22128\ndevice \"Lap\" apfs +46800\n\
         mount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\n\
         web create \"Team/n2\" c2\n\
         fault \"Lap\" in-use \"Team/n2\"\n\
         \"Lap\" edit \"Team/n2\" c6\n\
         web rename \"Team/n2\" \"Team/CON\"\n\
         fault \"Lap\" offline\n\
         \"Lap\" mkdir \"n4\"\n\
         \"Lap\" create \"n4/n5\" c8\n\
         admin mount-move \"Team\" \"n4\"\n\
         fault \"Lap\" in-use-end \"Team/n2\"\n\
         settle\n",
    );
}

/// Seed 35279 (I10, found rightly). A stand-in fault: after a restore
/// (its resync has no base) Hearth moved a mount the device knew in its
/// folder `Club` to `n53`. The stand-in merged without the mount's root
/// row, so its own folder of the mount read as a new folder of the
/// person's (sent to home as `Club`) and a new `n53` was made for the
/// mount; the person's rename of that one was then listed `mount_root`,
/// untrue of a folder the device never knew as the mount's. Fixed in the
/// stand-in: a restore keeps which local folder is a mount's (R22 part
/// 2), and the round merges from that root row (`with_known_mount_roots`).
#[test]
fn proof_seed_35279_a_mount_moved_after_a_restore_is_followed_by_its_known_folder() {
    let mut ops = String::from("web mkdir \"d8\"\n");
    for n in 2..=52 {
        let _ = writeln!(ops, "web create \"d8/n{n}\" c{}", n + 73);
    }
    ops.push_str(
        "\"Lap\" delete \"d8\"\n\
         admin restore\n\
         admin mount-move \"Club\" \"n53\"\n\
         confirm \"Lap\"\n\
         \"Lap\" rename \"n53\" \"n54\"\n\
         settle\n",
    );
    passes(&format!(
        "hearth-sync-scenario 2\nseed 35279\ndevice \"Lap\" fat +3600\n\
         mount \"Club\" trash=yes versions=yes perms=5 at-start=yes kind=share\n---\n{ops}"
    ));
}

/// Seed 4336 (I7 reported wrongly). A checker fault, in
/// `outcome::check_versions`: after a lost database a file in use is
/// unread, and it and Hearth's entry at its name are two items (the
/// lead's ruling of 2026-12-05). The person deleted the file after the
/// resync's settled point; the device has no row of Hearth's entry and
/// sends no delete, so Hearth's file stays and comes down (I12). The
/// version check read the delete as one of Hearth's content and reported
/// it back on Hearth. Fixed: a delete of a file the lost database's disk
/// still keeps unread lets Hearth's file at its path stay, once
/// (`deleted_unread`).
#[test]
fn proof_seed_4336_a_file_in_use_deleted_after_a_lost_database_leaves_hearths_entry() {
    passes(
        "hearth-sync-scenario 2\nseed 4336\ndevice \"Lap\" ntfs +3600\n---\n\
         \"Lap\" create \"n1\" c7\n\
         fault \"Lap\" in-use \"n1\"\n\
         fault \"Lap\" db-deleted\n\
         settle\n\
         \"Lap\" delete \"n1\"\n\
         settle\n",
    );
}

/// Seeds 1696, 2530 and 3410 (I8, found rightly; new since 2d15e0e, seen
/// in the spans on 48b8f13 and failing the same on 3b3f891 and model-fix
/// 40c1e7e). A fault of the model's merge (`reconcile`), which the
/// stand-in plays: Hearth moved the synced folder `d3` into `Nul.tar.gz`,
/// which NTFS cannot hold; stage 8 kept `d3` at its synced place (the
/// lead's plan ruling of 2026-12-05, seed 20983:
/// `keep_what_moved_into_an_unheld_folder`), but a name clash elsewhere
/// (`d2/σοφίασ` beside `d2/Σοφίας`) made the clash loop spread "Hearth's
/// alone" again without that rule, and `d3` left the device. I10: what
/// cannot sync is left untouched where it is, and listed. Fixed: the
/// clash loop spreads by the same rule as the first spread.
#[test]
fn proof_seed_1696_a_folder_moved_into_an_unheld_folder_stays_beside_a_name_clash() {
    passes(
        "hearth-sync-scenario 2\nseed 1696\ndevice \"Lap\" ntfs +0\ndevice \"Desk\" apfs -18000\n---\n\
         web mkdir \"d2\"\n\
         web mkdir \"d3\"\n\
         \"Desk\" mkdir \"Nul.tar.gz\"\n\
         web create \"d2/\\u{3a3}\\u{3bf}\\u{3c6}\\u{3af}\\u{3b1}\\u{3c2}\" c11\n\
         web create \"d2/\\u{3c3}\\u{3bf}\\u{3c6}\\u{3af}\\u{3b1}\\u{3c3}\" c12\n\
         web rename \"d3\" \"Nul.tar.gz/d3\"\n\
         settle\n",
    );
}

/// Seed 2530 on 691ec56 (I8 reported wrongly; C11). A checker fault, in
/// `check_kept_out_of_unheld_folders`: the rule asks every entry the
/// device has held a synced row of since its base was last lost, and
/// counted a lost database and a confirmed replaced root as such a loss,
/// but not a restore, whose resync has no history either (R22, 6.8).
/// After the restore the device could not know its `d9/n3` for Hearth's
/// `d9/Nul.tar.gz` and sent it up as new; Hearth's `n4` inside the folder
/// it cannot hold was then read as an item it synced and took away.
/// Fixed: a restore ends what the devices have held, as a lost database
/// does.
#[test]
fn proof_seed_2530_a_restore_forgets_what_was_synced_into_an_unheld_folder() {
    passes(
        "hearth-sync-scenario 2\nseed 2530\ndevice \"Lap\" ntfs +19800\ndevice \"Desk\" ext4 +3600\n---\n\
         web create \"n1\" c1\n\
         \"Desk\" mkdir \"d8\"\n\
         \"Desk\" mkdir \"d8/n3\"\n\
         \"Desk\" mkdir \"d8/n3/n4\"\n\
         web rename \"d8\" \"d9\"\n\
         web rename \"d9/n3\" \"d9/Nul.tar.gz\"\n\
         settle\n\
         fault \"Desk\" restore-under-write\n\
         \"Desk\" edit \"n1\" c13\n\
         settle\n",
    );
}

/// Seed 40309 (I8, found rightly; new, seen in the span 40000-41999 on
/// 9d836de and failing the same on model-fix 4f5710f). A fault of the
/// model's merge (`reconcile::settled_base`): a file Hearth moved into a
/// folder the device cannot hold (`a>b` on NTFS) stays at its synced
/// place `n1/n4`, listed (the lead's plan ruling of 2026-12-05); when the
/// web then made a folder `n1/n4`, which waits on Hearth (`name_clash`),
/// the merge took that place for "another entry's" and put the file's
/// row at Hearth's place inside the folder the device cannot hold, where
/// the synced tree has no folder: the row was lost. Only an entry the
/// device holds at that place has a row there (seed 39393's case). Fixed:
/// the place is another's only where the device holds that entry.
#[test]
fn proof_seed_40309_a_kept_file_keeps_its_row_beside_a_waiting_name_clash() {
    passes(
        "hearth-sync-scenario 2\nseed 40309\ndevice \"Lap\" ext4 -18000\ndevice \"Desk\" ntfs -18000\n---\n\
         \"Lap\" mkdir \"n1\"\n\
         web mkdir \"a>b\"\n\
         \"Lap\" create \"n3\" c13\n\
         \"Lap\" copy \"n3\" \"n1/n4\"\n\
         \"Lap\" rename \"n1/n4\" \"a>b/n5\"\n\
         web mkdir \"n1/n4\"\n\
         settle\n",
    );
}

/// Seeds 5385 and 40397 (the run panicked; new, seen in the spans on
/// 9d836de, the same on model-fix 4f5710f). A fault of the model's merge
/// (stage 8's name clashes): on NTFS the person made `Straße` and
/// `STRAẞE`, which the volume holds as two names, and the web renamed
/// the second to `straße`, which the volume holds as one with the first.
/// The merge asked whether an item already holds its name by the
/// engine's key (`ẞ` folds to `ß`), so the renamed item counted as
/// holding `straße`, and the disk was asked for `Straße` and `straße`
/// side by side; the stand-in could not place them. R7: the disk decides
/// ("whatever the key estimates"). Fixed: holders by the volume's own
/// comparison (`volume_key`).
#[test]
fn proof_seed_5385_a_name_the_volume_holds_as_anothers_is_a_clash_not_a_hold() {
    passes(
        "hearth-sync-scenario 2\nseed 5385\ndevice \"Desk\" ntfs +3600\n---\n\
         web mkdir \"d1\"\n\
         \"Desk\" create \"d1/Stra\\u{df}e\" c4\n\
         \"Desk\" create \"d1/STRA\\u{1e9e}E\" c5\n\
         web rename \"d1/STRA\\u{1e9e}E\" \"d1/stra\\u{df}e\"\n\
         settle\n",
    );
}
