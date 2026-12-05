//! What each kind of volume does with names, as modelled rules.
//!
//! The simulated disk takes these rules from here, written from the
//! operating systems' documented behaviour (docs/sync.md 3.8 has the
//! table), not from the engine's own name handling: if the engine's idea
//! of a volume is wrong, the simulated volume disagrees with it and a run
//! shows it. What is modelled:
//!
//! | Volume | Case | Unicode forms | Stored form | Refused names |
//! | --- | --- | --- | --- | --- |
//! | ext4 | sensitive | different bytes are different names | as given | `/`, NUL, over 255 bytes |
//! | APFS | insensitive (full folding), preserving | one name (compares normalised) | as given | not UTF-8, over 255 UTF-16 units |
//! | HFS+ | insensitive, preserving | one name | decomposed (NFD) | not UTF-8, over 255 UTF-16 units once decomposed |
//! | NTFS | insensitive (upper-case table), preserving | different code points are different names | as given | Windows' characters, trailing dot or space, device names, over 255 UTF-16 units |
//! | FAT, exFAT | as NTFS | as NTFS | as given | as NTFS |
//! | NFS (of ext4) | as ext4 | as ext4 | as given | as ext4; no birth times |
//!
//! Invariants:
//!
//! - `key` is a pure function of the kind and the name: two names are one
//!   name on a volume exactly when their keys are equal, and a name's key
//!   is the same whatever form it was given in.
//! - `holds(name)` is false exactly for names the volume refuses to
//!   create; a name it holds can always be created where its key is free.
//! - Nothing here is taken from the engine's name code, so a wrong idea
//!   of a volume in the engine shows as a disagreement in a run.
//!
//! Case on APFS is folded, not lowered: `Σ`, `σ` and the final `ς` are
//! one letter there, as are `S`, `s` and the long `ſ`. APFS folds fully,
//! as real disks answered (GitHub run 47503601807, the lead's table of
//! 2026-12-05): `ß` and `ẞ` are `ss`, the Kelvin sign is `k`; the
//! dotless `ı` stays itself and the dotted `İ` folds to `i` with a
//! combining dot, so neither is `i` or `I`. It is computed as the lower
//! case of the upper case, twice (`fold_case_full`). HFS+ compares by
//! Apple's lower-case table, one unit to one, after decomposing (TN1150;
//! not measured): `ß`, `ſ` and the final `ς` stay themselves
//! (`lower_one_unit`). NTFS (and FAT here) compares each UTF-16 unit by
//! the upper-case table Windows 7 writes into the volume
//! (crates/core/data/ntfs-upcase-windows-7.txt, measured data), which
//! merges none of the measured pairs and neither the final sigma nor the
//! micro sign with their letters (`ntfs_upcase`).
//!
//! Not modelled: ext4's per-folder casefold attribute, NTFS's per-folder
//! case sensitivity, 8.3 short names, path length limits of 260 and
//! 32,767 (the engine works below one root; docs/sim.md lists this).

use hearth_sync_core::names::VolumeRules;
use unicode_normalization::UnicodeNormalization;

/// A kind of volume a device's sync root is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VolumeKind {
    /// ext4, btrfs, xfs.
    Ext4,
    /// APFS, case-insensitive (macOS's default).
    Apfs,
    /// HFS+ (macOS's older volumes, disk images).
    HfsPlus,
    /// NTFS.
    Ntfs,
    /// FAT32 and exFAT.
    Fat,
    /// A Linux server's ext4 through an NFS mount: ext4's names and reused
    /// numbers, but no birth time (NFS carries none), so the engine can
    /// tell a moved folder from a new one only by the known-child test
    /// (plan 3.4 rule 3). The reference model has no such volume yet.
    Nfs,
}

impl VolumeKind {
    /// Every kind the engine syncs on: all but HFS+, which it refuses at
    /// set-up until a real disk is measured (`probe::sim_volume`).
    pub const SYNCED: [VolumeKind; 5] = [
        VolumeKind::Ext4,
        VolumeKind::Apfs,
        VolumeKind::Ntfs,
        VolumeKind::Fat,
        VolumeKind::Nfs,
    ];

    /// Every kind.
    pub const ALL: [VolumeKind; 6] = [
        VolumeKind::Ext4,
        VolumeKind::Apfs,
        VolumeKind::HfsPlus,
        VolumeKind::Ntfs,
        VolumeKind::Fat,
        VolumeKind::Nfs,
    ];

    /// Whether the volume keeps a birth time for every item and shows it
    /// (`Meta::birth_ns`): all but NFS.
    #[must_use]
    pub fn has_birth_times(self) -> bool {
        self != VolumeKind::Nfs
    }

    /// Whether the volume gives a removed item's number to the next new
    /// one (ext4's inode table; NFS shows the server's numbers).
    #[must_use]
    pub fn reuses_numbers(self) -> bool {
        matches!(self, VolumeKind::Ext4 | VolumeKind::Nfs)
    }

    /// The word for it in scenario files (the reference model's words).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            VolumeKind::Ext4 => "ext4",
            VolumeKind::Apfs => "apfs",
            VolumeKind::HfsPlus => "hfsplus",
            VolumeKind::Ntfs => "ntfs",
            VolumeKind::Fat => "fat",
            VolumeKind::Nfs => "nfs",
        }
    }

    /// The kind a word names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<VolumeKind> {
        VolumeKind::ALL.into_iter().find(|v| v.code() == code)
    }

    /// What the real file system crate's probe would tell the engine about
    /// this volume (the engine's `Config::volume`).
    #[must_use]
    pub fn rules(self) -> VolumeRules {
        match self {
            VolumeKind::Ext4 | VolumeKind::Nfs => VolumeRules::LINUX,
            VolumeKind::Apfs | VolumeKind::HfsPlus => VolumeRules::MACOS,
            VolumeKind::Ntfs | VolumeKind::Fat => VolumeRules::WINDOWS,
        }
    }

    /// The form a name is stored in when created with `name`.
    #[must_use]
    pub fn stored(self, name: &[u8]) -> Vec<u8> {
        match (self, std::str::from_utf8(name)) {
            (VolumeKind::HfsPlus, Ok(s)) => hfs_decompose(s).into_bytes(),
            _ => name.to_vec(),
        }
    }

    /// The estimate of this volume's comparison that the plan gives an
    /// engine (3.17, R7): the name in NFC, and on a volume that ignores
    /// case each letter by Unicode's simple case folding. It is not what
    /// the volume does (`key` is): NTFS compares by its upper-case table,
    /// under which `ß` and `ẞ` are two letters, while the estimate folds
    /// them together. R7 accepts that: "a clash it saw wrongly costs one
    /// listed item". So a listed clash is judged true under either.
    #[must_use]
    pub fn estimated_key(self, name: &str) -> String {
        let nfc = name.nfc();
        match self {
            VolumeKind::Ext4 | VolumeKind::Nfs => nfc.collect(),
            _ => nfc.map(fold_case).collect(),
        }
    }

    /// The comparison key: two names with one key are one name on this
    /// volume (a lookup of either finds the other).
    pub fn key(self, name: &[u8]) -> Vec<u8> {
        let Ok(s) = std::str::from_utf8(name) else {
            return name.to_vec();
        };
        match self {
            VolumeKind::Ext4 | VolumeKind::Nfs => name.to_vec(),
            // Normalisation-insensitive and case-insensitive: decompose,
            // fold case, compose again (so the key is stable whatever form
            // came in).
            // APFS folds case fully (`ß` and `ẞ` are `ss`: measured, GitHub
            // run 47503601807).
            VolumeKind::Apfs => {
                let folded: String = s.nfd().flat_map(fold_case_full).collect();
                folded.nfc().collect::<String>().into_bytes()
            }
            // HFS+ compares its own decomposed form by Apple's lower-case
            // table (TN1150; not measured). Not composed again: that would
            // join the Angstrom sign, which HFS+ keeps apart, with `Å`.
            VolumeKind::HfsPlus => hfs_decompose(s)
                .chars()
                .map(lower_one_unit)
                .collect::<String>()
                .into_bytes(),
            // NTFS compares UTF-16 units through its upper-case table: one
            // unit to one unit, no normalisation.
            VolumeKind::Ntfs | VolumeKind::Fat => {
                let table = ntfs_upcase();
                let units: Vec<u16> = s
                    .encode_utf16()
                    .map(|u| table.get(&u).copied().unwrap_or(u))
                    .collect();
                String::from_utf16_lossy(&units).into_bytes()
            }
        }
    }

    /// Whether this volume can hold a name at all.
    #[must_use]
    pub fn holds(self, name: &[u8]) -> bool {
        if name.is_empty() || name == b"." || name == b".." || name.contains(&b'/') {
            return false;
        }
        if matches!(self, VolumeKind::Ext4 | VolumeKind::Nfs) {
            return name.len() <= 255 && !name.contains(&0);
        }
        let Ok(s) = std::str::from_utf8(name) else {
            return false;
        };
        // HFS+ keeps the decomposed form, and its limit is of what it keeps.
        let units = match self {
            VolumeKind::HfsPlus => hfs_decompose(s).encode_utf16().count(),
            _ => s.encode_utf16().count(),
        };
        if units > 255 {
            return false;
        }
        match self {
            VolumeKind::Apfs | VolumeKind::HfsPlus => !s.contains('\0'),
            VolumeKind::Ntfs | VolumeKind::Fat => windows_holds(s),
            VolumeKind::Ext4 | VolumeKind::Nfs => true,
        }
    }
}

/// Unicode's simple case folding of one letter (see the module comment
/// for how it is computed and its one exception).
fn fold_case(c: char) -> char {
    if c == '\u{131}' {
        return c;
    }
    let mut up = c.to_uppercase();
    let upper = match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    };
    let mut low = upper.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// The upper-case table Windows 7 writes into an NTFS volume (`$UpCase`),
/// as measured data (crates/core/data/ntfs-upcase-windows-7.txt: one
/// "unit;upper" line in hexadecimal per unit not mapped to itself), read
/// once. Data, not the engine's name code: the engine keys by Unicode's
/// simple upper case.
fn ntfs_upcase() -> &'static std::collections::BTreeMap<u16, u16> {
    static TABLE: std::sync::OnceLock<std::collections::BTreeMap<u16, u16>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../core/data/ntfs-upcase-windows-7.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let (a, b) = l.split_once(';').expect("unit;upper");
                (
                    u16::from_str_radix(a.trim(), 16).expect("a unit"),
                    u16::from_str_radix(b.trim(), 16).expect("an upper case"),
                )
            })
            .collect()
    })
}

/// The form HFS+ keeps a name in (Apple's TN1150, "Unicode
/// Subtleties"): decomposed, except the characters U+2000 to U+2FFF,
/// U+F900 to U+FAFF and U+2F800 to U+2FAFF, which it leaves as they are
/// (so the Angstrom sign U+212B stays itself, a name apart from a composed
/// `Å`). Not measured on a disk.
fn hfs_decompose(s: &str) -> String {
    let kept =
        |c: char| matches!(u32::from(c), 0x2000..=0x2FFF | 0xF900..=0xFAFF | 0x2F800..=0x2FAFF);
    let mut out = String::new();
    for c in s.chars() {
        if kept(c) {
            out.push(c);
        } else {
            out.extend(std::iter::once(c).nfd());
        }
    }
    out
}

/// HFS+'s case comparison of one letter (TN1150, "Case-Insensitive
/// Comparison"): Apple's lower-case table, one unit to one, so a letter
/// whose lower case is several letters, or that is lower case already
/// (`ß`, `ſ`, the final `ς`), stays itself. Not measured on a disk.
fn lower_one_unit(c: char) -> char {
    let mut low = c.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) if l.len_utf16() == c.len_utf16() => l,
        _ => c,
    }
}

/// Full case folding of one letter, as APFS compares (one letter may
/// fold to several: `ß` and `ẞ` to `ss`): the lower case of the upper
/// case, taken twice so that `ẞ`, whose upper case is itself and lower
/// case `ß`, reaches `ss`. The dotless `ı` stays itself (measured: two
/// names with `i` and with `I`), and `İ` folds to `i` with a combining
/// dot above, so it is neither `i` nor `I`.
fn fold_case_full(c: char) -> Vec<char> {
    if c == '\u{131}' {
        return vec![c];
    }
    let once = |cs: Vec<char>| -> Vec<char> {
        cs.into_iter()
            .flat_map(|c| {
                let up: String = c.to_uppercase().collect();
                up.to_lowercase().chars().collect::<Vec<char>>()
            })
            .collect()
    };
    once(once(vec![c]))
}

/// Windows' name rules (the Win32 layer every program goes through).
fn windows_holds(s: &str) -> bool {
    if s.chars()
        .any(|c| (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*'))
    {
        return false;
    }
    if s.ends_with('.') || s.ends_with(' ') {
        return false;
    }
    // The device names, alone or with any extension, in any case, also
    // with spaces before the dot; COM and LPT with 1-9 and the superscript
    // digits Windows also reserves.
    let stem = s.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper = stem.to_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = upper.strip_prefix(prefix) {
            let mut cs = rest.chars();
            if let (Some(d), None) = (cs.next(), cs.next())
                && matches!(d, '1'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
            {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HFS+ keeps a name decomposed, in at most 255 UTF-16 units (Apple's
    /// TN1150, `HFSUniStr255`): the limit is of the stored form, so 128
    /// composed `é` (256 units once decomposed) do not fit, while APFS,
    /// which keeps a name as given, holds them.
    #[test]
    fn hfs_plus_counts_its_limit_in_the_decomposed_form() {
        let composed = "\u{e9}".repeat(128);
        assert!(VolumeKind::Apfs.holds(composed.as_bytes()));
        assert!(!VolumeKind::HfsPlus.holds(composed.as_bytes()));
        assert!(VolumeKind::HfsPlus.holds("\u{e9}".repeat(127).as_bytes()));
        assert!(!VolumeKind::HfsPlus.holds("e\u{301}".repeat(128).as_bytes()));
    }

    /// One name or two, as real disks answered (GitHub run 47503601807,
    /// the lead's table of 2026-12-05): NTFS compares each UTF-16 unit by
    /// its own upper-case table, which merges none of these pairs; APFS
    /// normalises and folds case fully (`ß` and `ẞ` are `ss`); ext4 keeps
    /// every name apart. FAT goes by NTFS's rules here (Windows' table).
    #[test]
    fn names_as_real_disks_measured_them() {
        let pairs: [(&str, &str, bool, bool); 9] = [
            // (first, second, one name on NTFS, one name on APFS)
            ("\u{212a}", "k", false, true),
            ("\u{17f}", "s", false, true),
            ("Stra\u{df}e", "STRASSE", false, true),
            ("\u{1e9e}", "ss", false, true),
            ("\u{1e9e}", "\u{df}", false, true),
            ("\u{131}", "I", false, false),
            ("\u{131}", "i", false, false),
            ("\u{130}", "i", false, false),
            ("\u{130}", "I", false, false),
        ];
        for (a, b, ntfs, apfs) in pairs {
            let one = |k: VolumeKind| k.key(a.as_bytes()) == k.key(b.as_bytes());
            assert_eq!(one(VolumeKind::Ntfs), ntfs, "NTFS {a:?} {b:?}");
            assert_eq!(one(VolumeKind::Fat), ntfs, "FAT {a:?} {b:?}");
            assert_eq!(one(VolumeKind::Apfs), apfs, "APFS {a:?} {b:?}");
            assert!(!one(VolumeKind::Ext4), "ext4 {a:?} {b:?}");
        }
    }

    /// NTFS (and FAT here) compares each UTF-16 unit by the upper-case
    /// table Windows writes into the volume (crates/core/data/
    /// ntfs-upcase-windows-7.txt, measured data): it maps neither the final
    /// sigma nor the micro sign, which Unicode's upper case does, and maps
    /// `é` to `É` and `a` to `A`.
    #[test]
    fn ntfs_compares_by_its_own_table() {
        let one = |a: &str, b: &str| {
            VolumeKind::Ntfs.key(a.as_bytes()) == VolumeKind::Ntfs.key(b.as_bytes())
        };
        assert!(one("a", "A"));
        assert!(one("\u{e9}", "\u{c9}"));
        assert!(
            !one("\u{3c2}", "\u{3c3}"),
            "the final sigma is its own letter"
        );
        assert!(
            !one("\u{b5}", "\u{3bc}"),
            "the micro sign is its own letter"
        );
        assert!(!one("e\u{301}", "\u{e9}"), "no normalisation");
    }

    /// HFS+ compares case by Apple's lower-case table, one unit to one,
    /// after decomposing (TN1150, "Case-Insensitive Comparison"; not
    /// measured on a disk): `ß` and `ss`, the long `ſ` and `s`, the final
    /// sigma and `σ` stay apart, which the engine's probe reads as an
    /// upper-case table with Unicode forms one name.
    #[test]
    fn hfs_plus_folds_one_unit_to_one() {
        let one = |a: &str, b: &str| {
            VolumeKind::HfsPlus.key(a.as_bytes()) == VolumeKind::HfsPlus.key(b.as_bytes())
        };
        assert!(one("a", "A"));
        assert!(one("\u{e9}", "E\u{301}"));
        assert!(!one("\u{df}", "ss"));
        assert!(!one("\u{17f}", "s"));
        assert!(!one("\u{3c2}", "\u{3c3}"));
        // U+2000 to U+2FFF are not decomposed: the Angstrom sign is a name
        // apart from `Å`, composed or not.
        assert!(!one("\u{212b}", "\u{c5}"));
        assert!(!one("\u{212b}", "A\u{30a}"));
        assert!(one("\u{c5}", "A\u{30a}"));
    }

    #[test]
    fn names_as_each_volume_treats_them() {
        let nfc = "Caf\u{e9}".as_bytes();
        let nfd = "Cafe\u{301}".as_bytes();
        assert_ne!(VolumeKind::Ext4.key(nfc), VolumeKind::Ext4.key(nfd));
        assert_eq!(
            VolumeKind::Apfs.key(nfc),
            VolumeKind::Apfs.key(b"CAFE\xcc\x81")
        );
        assert_ne!(VolumeKind::Ntfs.key(nfc), VolumeKind::Ntfs.key(nfd));
        assert_eq!(
            VolumeKind::Ntfs.key(b"readme"),
            VolumeKind::Ntfs.key(b"README")
        );
        assert_eq!(VolumeKind::HfsPlus.stored(nfc), nfd.to_vec());
        // Folding, not lowering (finding 20): the three sigmas are one
        // letter on APFS; sharp s is "ss" (full folding, measured); the
        // dotless i is itself.
        let apfs = |s: &str| VolumeKind::Apfs.key(s.as_bytes());
        assert_eq!(
            apfs("\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}"),
            apfs("\u{3c3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c3}")
        );
        assert_eq!(apfs("Mi\u{17f}t"), apfs("MIST"));
        assert_eq!(apfs("STRA\u{1e9e}E"), apfs("stra\u{df}e"));
        assert_eq!(apfs("stra\u{df}e"), apfs("strasse"));
        assert_ne!(apfs("\u{131}"), apfs("i"));
        assert_ne!(apfs("\u{130}"), apfs("i"));
        assert_eq!(apfs("I"), apfs("i"));
        // NTFS compares by its upper-case table, one unit to one unit.
        assert_ne!(
            VolumeKind::Ntfs.key("Stra\u{df}e".as_bytes()),
            VolumeKind::Ntfs.key("STRA\u{1e9e}E".as_bytes())
        );
        assert!(!VolumeKind::Ntfs.holds(b"con.txt"));
        assert!(!VolumeKind::Ntfs.holds(b"COM1"));
        assert!(VolumeKind::Ntfs.holds(b"COM10"));
        assert!(!VolumeKind::Ntfs.holds(b"a."));
        assert!(!VolumeKind::Fat.holds(b"a:b"));
        assert!(VolumeKind::Apfs.holds(b"a:b"));
        assert!(VolumeKind::Ext4.holds(b"\xff\xfe"));
        assert!(!VolumeKind::Apfs.holds(b"\xff\xfe"));
        assert!(!VolumeKind::Ext4.holds(&[b'a'; 256]));
    }
}
