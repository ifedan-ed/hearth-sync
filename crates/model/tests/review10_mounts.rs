//! The probes of docs/reviews/2026-12-05-model-delta-3.md on case (b)'s
//! I3 allowance, one marker for a copy and the smaller rules of the
//! range: the file beside the review, included here so that it builds
//! with the stand-in.

#[allow(dead_code)]
mod common;

include!("../../../docs/reviews/2026-12-05-model-delta-3/probes_mounts.rs");

/// The tenth review's finding 4, its case (b) half: a home file the
/// person moved through the share's folder and back out stays out of the
/// share; a device that reads the acts as "moved in and edited" (the
/// home entry replaced and moved into the share) is reported.
/// `History::earlier_places` follows the item by identity: the new file
/// at `Team/n2` has no earlier place `d2/n2`.
#[test]
fn review10_mounts_finding_1_case_b_a_home_file_moved_through_the_shares_folder_stays_out() {
    let wrong = retold(&case_b(MOVED_THROUGH_BASE), &case_b(MOVED_THROUGH), "Desk");
    assert!(share_at_keeps(&wrong, "n5", "c4"), "c4 kept in the share");
    assert!(!found(&wrong).is_empty(), "nothing found");
}

/// The tenth review's note 12, by the lead's ruling (2026-12-05): a
/// departed share's folder its person renames away and back is the same
/// folder, not removed: a device that keeps it listed `no_longer_shared`
/// (and takes it up at the share's return) passes. Before, the rename
/// read as a removal (I10).
#[test]
fn review10_mounts_note_12_a_departed_folder_moved_away_and_back_is_the_leftover() {
    for tail in ["", "admin share-arrive \"Team\"\nsettle\n"] {
        let kept = retold(
            &departed(INSIDE_AND_BACK, tail),
            &departed(AWAY_AND_BACK, tail),
            "Lap",
        );
        assert_eq!(found(&kept), vec![], "tail {tail:?}");
    }
}
