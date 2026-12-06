//! The probes of docs/reviews/2026-12-05-model-delta-2.md: the file
//! beside the review, included here so that it builds with the stand-in.

#[allow(dead_code)]
mod common;

include!("../../../docs/reviews/2026-12-05-model-delta-2/probes.rs");

/// The tenth review's mutant `left-here-removals-ignored`: finding 7's
/// run, judged at the listing itself: the person's new folder listed
/// `no_longer_shared` is an untrue listing (I10), whatever else the run
/// shows.
#[test]
fn review9_finding_7_the_new_folders_leftover_listing_is_untrue() {
    let t = a_folder_made_after_the_leftover_was_removed_goes_into_the_share("ext4");
    let v = found(&t);
    assert!(
        v.iter()
            .any(|v| v.guarantee == Guarantee::I10
                && v.found.contains("listed as \"no_longer_shared\"")),
        "{v:?}"
    );
}
