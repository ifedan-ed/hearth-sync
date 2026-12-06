//! The thirteenth review of the model (docs/reviews/2026-12-06-model-delta-6.md),
//! finding 5: `name::volume_key` for NTFS against the upcase table a
//! volume is formatted with. The model now reads that table itself
//! (crates/model/data/ntfs-upcase-windows7.txt, from ntfs-3g's published
//! `ntfs_upcase_table_build`, libntfs-3g/unistr.c, with the Vista and
//! Windows 7 changes), instead of Unicode's present case pairs less the
//! ranges found newer one review at a time.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

use hearth_sync_model::name::{Volume, name_key, volume_key};

/// Finding 5. Each small letter is its own name on NTFS: the table maps
/// it to itself (its capital came in Unicode 6.0 or later): `ɡ`/`Ɡ`
/// (U+A7AC), `ɥ`/`Ɥ` (U+A78D), `ʞ`/`Ʞ` (U+A7B0), `ϳ`/`Ϳ` (U+037F),
/// `ꞵ`/`Ꞵ` (U+A7B4); and `ᲀ` (U+1C80) with `В`. The rest of the table's
/// letters of the kind: `ʂ` (U+0282), Cyrillic `ԥ` (U+0525), Glagolitic
/// U+2C5F, Georgian `ⴧ` (U+2D27), `ꞑ` (U+A791), `ꭓ` (U+AB53).
#[test]
fn review13_finding_5_ntfs_keeps_more_letters_newer_than_its_table_apart() {
    let joined: Vec<(&str, &str)> = [
        ("\u{261}", "\u{a7ac}"),
        ("\u{265}", "\u{a78d}"),
        ("\u{29e}", "\u{a7b0}"),
        ("\u{3f3}", "\u{37f}"),
        ("\u{1c80}", "\u{412}"),
        ("\u{a7b5}", "\u{a7b4}"),
        ("\u{282}", "\u{a7c5}"),
        ("\u{525}", "\u{524}"),
        ("\u{2c5f}", "\u{2c2f}"),
        ("\u{2d27}", "\u{10c7}"),
        ("\u{a791}", "\u{a790}"),
        ("\u{ab53}", "\u{a7b3}"),
    ]
    .into_iter()
    .filter(|(small, capital)| volume_key(Volume::Ntfs, small) == volume_key(Volume::Ntfs, capital))
    .collect();
    assert!(
        joined.is_empty(),
        "joined by the model, apart on the volume: {joined:?}"
    );
}

/// The table also joins what Unicode's one-to-one case pairs do not: a
/// Greek small letter with ypogegrammeni and its titlecase form
/// (`ᾀ` U+1F80 with `ᾈ` U+1F88, `ᾳ` U+1FB3 with `ᾼ` U+1FBC: the Vista
/// change), whose uppercase is two letters in Unicode.
#[test]
fn review13_ntfs_joins_the_tables_titlecase_greek() {
    for (small, title) in [
        ("\u{1f80}", "\u{1f88}"),
        ("\u{1fb3}", "\u{1fbc}"),
        ("\u{1ff3}", "\u{1ffc}"),
    ] {
        assert_eq!(
            volume_key(Volume::Ntfs, small),
            volume_key(Volume::Ntfs, title),
            "{small:?} {title:?}: one name on the volume"
        );
    }
}

/// The control: `ɐ` (U+0250), which the Windows 7 change joins with `Ɐ`
/// (U+2C6F), is one name in the model too; final sigma, which the Windows
/// 7 change maps to itself, stays apart from `Σ`; the Kelvin sign stays
/// apart from `k` (the lead's seed 22117).
#[test]
fn review13_holds_ntfs_joins_a_windows_7_change() {
    assert_eq!(
        volume_key(Volume::Ntfs, "\u{250}"),
        volume_key(Volume::Ntfs, "\u{2c6f}")
    );
    assert_ne!(
        volume_key(Volume::Ntfs, "\u{3c2}"),
        volume_key(Volume::Ntfs, "\u{3a3}")
    );
    assert_ne!(
        volume_key(Volume::Ntfs, "\u{212a}"),
        volume_key(Volume::Ntfs, "k")
    );
}

/// `one_name_key` takes the engine's key on NTFS as the coarser of the
/// two ("NTFS and FAT join by their upcase table, which simple folding
/// covers"): every unit of the basic plane and the unit the table maps it
/// to have one engine key, so no two names the volume holds as one are
/// two names to the engine.
#[test]
fn every_ntfs_join_is_one_name_to_the_engine() {
    let apart: Vec<(char, String)> = (0u32..0x1_0000)
        .filter_map(char::from_u32)
        .filter_map(|c| {
            let up = volume_key(Volume::Ntfs, &c.to_string());
            (name_key(Volume::Ntfs, &c.to_string()) != name_key(Volume::Ntfs, &up))
                .then_some((c, up))
        })
        .collect();
    assert!(
        apart.is_empty(),
        "joined by the table, apart by the engine's key: {apart:?}"
    );
}
