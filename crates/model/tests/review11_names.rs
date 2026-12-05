//! The eleventh review of the model (docs/reviews/2026-12-05-model-delta-4.md):
//! `name::volume_key` against the lead's ruling on NTFS ("a
//! per-UTF-16-unit simple uppercase mapping"). An ignored test that fails
//! at 9dd6134 for the finding's own reason.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

use hearth_sync_model::name::{Volume, volume_key};

/// Finding 6. NTFS's upcase table maps one UTF-16 unit to one: a
/// character outside the basic plane is two surrogate units, which the
/// table maps to themselves, so no such letter is ever one name with its
/// capital on NTFS (Deseret `𐐨`/`𐐀`, Osage, Adlam, Warang Citi ...). The
/// model's `upcase` maps "one character of as many units" and so joins
/// them. (A second kind, not probed here: letters given an uppercase in
/// Unicode after the table Windows writes at format time, Georgian
/// Mkhedruli `ა` and Mtavruli `Ა` (Unicode 11), Cherokee small letters
/// (Unicode 8): the model joins them by Unicode 18, the table does not.)
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 6)"]
fn review11_finding_6_ntfs_keeps_letters_outside_the_basic_plane_apart() {
    for (small, capital) in [("\u{10428}", "\u{10400}"), ("\u{104d8}", "\u{104b0}")] {
        assert_ne!(
            volume_key(Volume::Ntfs, small),
            volume_key(Volume::Ntfs, capital),
            "{small:?} {capital:?}: two units each, which NTFS's table leaves as they are"
        );
    }
}
