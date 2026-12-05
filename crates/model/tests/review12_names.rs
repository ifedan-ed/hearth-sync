//! The twelfth review of the model (docs/reviews/2026-12-05-model-delta-5.md):
//! `name::volume_key` for NTFS against the upcase table a volume is
//! formatted with. The authors' open point (letters of the basic plane
//! given an uppercase in Unicode after the table), shown to be a real
//! difference by the table's published form (ntfs-3g's
//! `ntfs_upcase_table_build`: the Windows XP table with the Vista and
//! Windows 7 changes; it maps U+10D0, U+13F8, U+AB70 to themselves).

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

use hearth_sync_model::name::{Volume, volume_key};

/// Note 9. Georgian Mkhedruli `ა` (U+10D0) and Mtavruli `Ა` (U+1C90,
/// Unicode 11), Cherokee small `ꭰ` (U+AB70) and `Ꭰ` (U+13A0, Unicode 8),
/// `ᏸ` (U+13F8) and `Ᏸ` (U+13F0): the volume's table leaves the small
/// letters as they are, so each pair is two names on NTFS; the model's
/// `upcase` (Rust's present Unicode) joins them.
#[test]
#[ignore = "review12 note 9: fails at cd3c5bd"]
fn review12_note_9_ntfs_keeps_letters_newer_than_its_table_apart() {
    for (small, capital) in [
        ("\u{10d0}", "\u{1c90}"),
        ("\u{ab70}", "\u{13a0}"),
        ("\u{13f8}", "\u{13f0}"),
    ] {
        assert_ne!(
            volume_key(Volume::Ntfs, small),
            volume_key(Volume::Ntfs, capital),
            "{small:?} {capital:?}: the volume's table maps the small letter to itself"
        );
    }
}

/// The control: Greek final sigma, which the Windows 7 table maps to
/// itself (its change of the XP row), is kept apart from `Σ` by the model
/// too; a plain pair of the table is one name.
#[test]
fn review12_holds_ntfs_final_sigma_and_plain_letters() {
    assert_ne!(
        volume_key(Volume::Ntfs, "\u{3c2}"),
        volume_key(Volume::Ntfs, "\u{3a3}")
    );
    assert_eq!(
        volume_key(Volume::Ntfs, "\u{3c3}"),
        volume_key(Volume::Ntfs, "\u{3a3}")
    );
}
