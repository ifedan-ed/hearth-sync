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
//! | APFS | insensitive, preserving | one name (compares normalised) | as given | not UTF-8, over 255 UTF-16 units |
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
//! Case on APFS and HFS+ is folded, not lowered: `Σ`, `σ` and the final
//! `ς` are one letter there, as are `S`, `s` and the long `ſ`. The fold
//! is Unicode's simple case folding (one letter to one letter: `ß` stays
//! `ß`, the dotless `ı` and the dotted `İ` stay themselves), which is
//! what Apple documents for both. It is computed here as "the lower case
//! of the upper case, where both are one letter", which gives the same
//! classes as CaseFolding.txt's C and S lines for every letter but the
//! dotless `ı`, kept by an exception (finding 20 of the review). Not
//! checked against a real volume: that is layer 5.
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
    /// Every kind, for generators.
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
            (VolumeKind::HfsPlus, Ok(s)) => s.nfd().collect::<String>().into_bytes(),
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
            VolumeKind::Apfs | VolumeKind::HfsPlus => {
                let folded: String = s.nfd().map(fold_case).collect();
                folded.nfc().collect::<String>().into_bytes()
            }
            // NTFS compares UTF-16 units through its upper-case table: one
            // unit to one unit, no normalisation.
            VolumeKind::Ntfs | VolumeKind::Fat => s
                .chars()
                .map(|c| {
                    let mut up = c.to_uppercase();
                    match (up.next(), up.next()) {
                        (Some(u), None) if u.len_utf16() == c.len_utf16() => u,
                        _ => c,
                    }
                })
                .collect::<String>()
                .into_bytes(),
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
            VolumeKind::HfsPlus => s.nfd().map(char::len_utf16).sum::<usize>(),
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
        // letter on APFS; sharp s is not "ss"; the dotless i is itself.
        let apfs = |s: &str| VolumeKind::Apfs.key(s.as_bytes());
        assert_eq!(
            apfs("\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}"),
            apfs("\u{3c3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c3}")
        );
        assert_eq!(apfs("Mi\u{17f}t"), apfs("MIST"));
        assert_eq!(apfs("STRA\u{1e9e}E"), apfs("stra\u{df}e"));
        assert_ne!(apfs("stra\u{df}e"), apfs("strasse"));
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
