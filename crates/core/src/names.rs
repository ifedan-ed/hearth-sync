//! Names: how a name on disk relates to a name on Hearth, which names each
//! side refuses, and how conflict copies and transient names are made
//! (docs/sync.md 3.8, 3.5.1 and 3.17 R53; sync-api.md 13).
//!
//! Why this is one module: every decision about names in the engine goes
//! through these few functions, so the corpus of nasty names (7.7) tests
//! all of them in one place, and no other code compares names by hand.
//!
//! The rules in one paragraph. Hearth stores names in NFC and compares them
//! byte for byte. A disk stores whatever bytes it was given (or, on HFS+, a
//! decomposed form) and may compare without regard to case or
//! normalisation. So the local tree keeps the bytes as found on disk and a
//! comparison key (`NameKey`): the name as the volume compares case
//! (`CaseRule`: NTFS's upper case unit by unit, APFS's full folding), and
//! names one in NFC always one. Two local names with one key are one name
//! on that volume, or one on Hearth; the key never keeps apart two names
//! the volume takes as one (that would loop: the engine would place both),
//! and where it takes as one two names the volume keeps apart, the second
//! is listed as a clash, never synced over the first. A name is written to disk in NFC; a local name found in
//! another normalisation is uploaded under its NFC form and never renamed
//! locally.

use std::fmt;

use unicode_normalization::{UnicodeNormalization, is_nfc};

/// A name as the disk holds it: raw bytes. On Linux any bytes but `/` and
/// NUL; on macOS UTF-8 (perhaps decomposed); on Windows the file system
/// crate encodes the UTF-16 name as WTF-8, so an unpaired surrogate still
/// has a byte form here. Not every local name is valid UTF-8, and such a
/// name cannot be synced (it is listed, never a crash).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalName(pub Vec<u8>);

impl LocalName {
    /// A local name from text (the engine writes names in NFC).
    #[must_use]
    pub fn from_str_nfc(s: &str) -> LocalName {
        LocalName(to_nfc(s).into_bytes())
    }

    /// The name as text when it is valid UTF-8.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    /// A readable form for logs and the problem list: invalid bytes shown
    /// as the replacement character.
    #[must_use]
    pub fn display(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

impl fmt::Debug for LocalName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.display())
    }
}

/// A path under the sync root, as name components. Never a string with
/// separators: the engine never builds or parses a path string, so a name
/// holding a separator character cannot be misread as two components.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalPath(pub Vec<LocalName>);

impl LocalPath {
    /// The sync root itself.
    #[must_use]
    pub fn root() -> LocalPath {
        LocalPath(Vec::new())
    }

    /// This path with one more component.
    #[must_use]
    pub fn join(&self, name: &LocalName) -> LocalPath {
        let mut v = self.0.clone();
        v.push(name.clone());
        LocalPath(v)
    }

    /// The folder holding this path, or none for the root.
    #[must_use]
    pub fn parent(&self) -> Option<LocalPath> {
        if self.0.is_empty() {
            None
        } else {
            Some(LocalPath(self.0[..self.0.len() - 1].to_vec()))
        }
    }

    /// The last component, or none for the root.
    #[must_use]
    pub fn file_name(&self) -> Option<&LocalName> {
        self.0.last()
    }

    /// Where this path is once the folder `from` has moved to `to`: the
    /// same components below `to`; none when it is not at or below
    /// `from`. For what the engine keeps by path (a listing of an item it
    /// holds no node for), so it follows a folder the engine moved.
    #[must_use]
    pub fn moved(&self, from: &LocalPath, to: &LocalPath) -> Option<LocalPath> {
        let rest = self.0.strip_prefix(from.0.as_slice())?;
        let mut v = to.0.clone();
        v.extend_from_slice(rest);
        Some(LocalPath(v))
    }

    /// A path from text components (tests, the engine's own folders).
    #[must_use]
    pub fn from_strs(parts: &[&str]) -> LocalPath {
        LocalPath(
            parts
                .iter()
                .map(|p| LocalName(p.as_bytes().to_vec()))
                .collect(),
        )
    }

    /// A readable form with `/` between components, for people and logs
    /// only (never parsed back).
    pub fn display(&self) -> String {
        self.0
            .iter()
            .map(LocalName::display)
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The bytes of this path for storage: components joined by NUL, the
    /// one byte no name on any supported system can contain.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, n) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(0);
            }
            out.extend_from_slice(&n.0);
        }
        out
    }

    /// The inverse of `encode`.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> LocalPath {
        if bytes.is_empty() {
            return LocalPath::root();
        }
        LocalPath(
            bytes
                .split(|b| *b == 0)
                .map(|p| LocalName(p.to_vec()))
                .collect(),
        )
    }
}

impl fmt::Debug for LocalPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.display())
    }
}

/// The comparison form of a name on this volume (docs/sync.md 3.8): two
/// names with one key are one name here.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameKey(pub String);

/// How a volume compares the case of names (docs/sync.md 3.8), as
/// measured on each system (the real-disk letters scene, GitHub run
/// 47503601807, 2026-12-05; the lead's ruling of that day).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CaseRule {
    /// Case is part of the name: `a` and `A` are two names (ext4, btrfs,
    /// xfs).
    Sensitive,
    /// One UTF-16 unit to one by the volume's upper-case table, nothing
    /// normalised (NTFS, exFAT, FAT): `a` and `A` one name, and so `é`
    /// and `É`, `ᾳ` and `ᾼ`, and `j` and `J` before a combining caron;
    /// the Kelvin sign, the long s and `ß`, the dotless and the dotted i
    /// each a name apart from the letters Unicode folds them to (measured
    /// on NTFS: the table maps no letter outside ASCII to one inside it,
    /// and no letter to several). The key follows Unicode's simple upper
    /// case (`upcase_unit`), which takes as one every pair Windows 7's
    /// table does (`names/tests.rs`, against crates/core/data/
    /// ntfs-upcase-windows-7.txt), and some it keeps apart (the final
    /// sigma, the micro sign: listed, the safe side).
    Upcase,
    /// Unicode's full case folding of the normalised name (APFS): `ß`,
    /// `ẞ` and `ss` one name, the long s one with `s`, the Kelvin sign
    /// one with `k`; the dotted capital I folds to `i` with its dot, a
    /// name apart from `i`, and the dotless i stays itself.
    Folded,
}

/// What the sync root's volume does with names, as probed at set-up and
/// re-probed at every start by the file system crate (docs/sync.md 3.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeRules {
    /// How the volume compares case (`CaseRule`): `Folded` on APFS (and
    /// HFS+), `Upcase` on NTFS and FAT, `Sensitive` on ext4.
    pub case: CaseRule,
    /// The volume refuses the names Windows refuses (NTFS, FAT, and any
    /// volume a Windows host syncs).
    pub windows_names: bool,
    /// The longest name in UTF-8 bytes, if the volume limits it so (255 on
    /// most Linux file systems).
    pub max_name_bytes: Option<usize>,
    /// The longest name in UTF-16 units, if the volume limits it so (255 on
    /// NTFS and APFS).
    pub max_name_utf16: Option<usize>,
    /// The longest name in UTF-16 units of its decomposed form (NFD), if
    /// the volume limits it so: HFS+ keeps names decomposed and counts the
    /// units of that form (255, Apple's TN1150). Read as bytes, a name of
    /// 127 times `ΐ` (254 bytes, 381 units decomposed) was taken as
    /// holdable and refused by the volume, and 255 CJK letters (765 bytes,
    /// 255 units) as not holdable (the simulator's finding on the probe).
    pub max_name_nfd_utf16: Option<usize>,
    /// Two Unicode forms of one name (a composed `Å`, a decomposed `A`
    /// with its ring, the Ångström sign) can stand side by side in one
    /// folder as two names: ext4, btrfs and xfs, which keep names as
    /// bytes, and NTFS, which compares by code points through its
    /// upper-case table with no normalisation (measured on two NTFS drives,
    /// 2026-12-05; the lead's ruling corrected the earlier reading, R7's
    /// estimate, that it holds one form). False on APFS and HFS+, which
    /// compare names normalised. Built from the probe's `forms_one_name`
    /// (`VolumeRules::from_facts`).
    ///
    /// Read in one place only: a file Hearth has whose name another
    /// spelling of it holds on the device, in a folder the device may not
    /// add to (E40, `plan`). Everywhere else names that are one in NFC
    /// are one name for sync (the name keys), whatever this says.
    pub forms_distinct: bool,
}

impl VolumeRules {
    /// ext4, btrfs, xfs: case-sensitive, 255 bytes.
    pub const LINUX: VolumeRules = VolumeRules {
        case: CaseRule::Sensitive,
        windows_names: false,
        max_name_bytes: Some(255),
        max_name_utf16: None,
        max_name_nfd_utf16: None,
        forms_distinct: true,
    };
    /// APFS by default: case-insensitive by Unicode's full folding, 255
    /// UTF-16 units.
    pub const MACOS: VolumeRules = VolumeRules {
        case: CaseRule::Folded,
        windows_names: false,
        max_name_bytes: None,
        max_name_utf16: Some(255),
        max_name_nfd_utf16: None,
        forms_distinct: false,
    };
    /// NTFS: case-insensitive by its upper-case table (accented letters
    /// too), two Unicode forms two names, Windows' name rules, 255 UTF-16
    /// units.
    pub const WINDOWS: VolumeRules = VolumeRules {
        case: CaseRule::Upcase,
        windows_names: true,
        max_name_bytes: None,
        max_name_utf16: Some(255),
        max_name_nfd_utf16: None,
        forms_distinct: true,
    };

    /// Whether `a` and `A` are one name on the volume (any rule but
    /// `CaseRule::Sensitive`).
    #[must_use]
    pub const fn case_insensitive(&self) -> bool {
        !matches!(self.case, CaseRule::Sensitive)
    }

    /// Whether the volume may answer a question about one spelling of a
    /// name with an entry it holds under another: it takes case for one
    /// name, or the Unicode forms of a name (APFS formatted
    /// case-sensitive still compares names normalised). Only where this
    /// is false is the entry found under a name surely held under that
    /// very name (ext4 and its like: names are bytes).
    #[must_use]
    pub const fn answers_for_another_spelling(&self) -> bool {
        self.case_insensitive() || !self.forms_distinct
    }

    /// The name of the rule the volume's name keys are built by, stored
    /// with the keys (`store::MetaKey::NameKeys`): when a start's rules
    /// build keys otherwise, every stored key is built again before
    /// anything is read by key. The Unicode version is part of it, since
    /// a newer one may fold more letters.
    #[must_use]
    pub fn key_rule(&self) -> String {
        self.key_rule_of_unicode(char::UNICODE_VERSION)
    }

    /// `key_rule` as it reads for a given Unicode version: the version
    /// apart so a test can show that a raise of it alone changes the
    /// rule, and so rebuilds the keys.
    pub(crate) fn key_rule_of_unicode(&self, (major, minor, update): (u8, u8, u8)) -> String {
        let case = match self.case {
            CaseRule::Sensitive => "nfc",
            // "nfd": the upper case is taken of the decomposed name since
            // the ninth review (F2); "simple-upcase": one unit to one
            // (F1). The older keys, "nfc upcase", are built again.
            CaseRule::Upcase => "nfd simple-upcase nfc",
            CaseRule::Folded => "nfc full-fold",
        };
        format!("{case} {major}.{minor}.{update}")
    }
}

/// The NFC form of a name.
#[must_use]
pub fn to_nfc(s: &str) -> String {
    if is_nfc(s) {
        s.to_owned()
    } else {
        s.nfc().collect()
    }
}

/// The comparison key of a local name on a volume, or none when the name is
/// not valid UTF-8 (such a name cannot be synced; the scanner lists it).
///
/// Normalisation is always folded: even on ext4, where two spellings of
/// `é` can be two files, they are one name on Hearth, so they are one name
/// to the engine; the second is listed as a clash instead of being synced
/// over the first.
#[must_use]
pub fn name_key(name: &LocalName, rules: &VolumeRules) -> Option<NameKey> {
    let s = name.as_str()?;
    Some(key_of_str(s, rules))
}

/// The comparison key of a name given as text (a remote name).
#[must_use]
pub fn key_of_str(s: &str, rules: &VolumeRules) -> NameKey {
    match rules.case {
        CaseRule::Sensitive => NameKey(to_nfc(s)),
        CaseRule::Upcase => {
            // NTFS upper-cases the units of the name as the disk holds it,
            // and normalises nothing: `j` + U+030C and `J` + U+030C are
            // one name there. Names one in NFC are one name for sync as
            // well (they are one on Hearth). The key joins both: the
            // decomposed name, each character upper-cased as the table
            // does, composed again. Taken of the NFC name instead, `ǰ`
            // (which `j` + U+030C composes to, and which has no one-letter
            // capital) kept its key apart from `J` + U+030C while the
            // volume took them as one, and the engine placed both for
            // ever (the ninth review, F2). The price: the precomposed `ǰ`
            // and `J` + U+030C, two names on NTFS, are one here (the
            // second listed, never synced over the first).
            let up: String = s.nfd().map(upcase_unit).collect();
            NameKey(to_nfc(&up))
        }
        CaseRule::Folded => {
            // Folded as APFS compares: the decomposed name, each character
            // by its full folding, composed again (a fold may leave a
            // letter and its accent apart: the dotted capital I folds to
            // `i` and its dot).
            let folded: String = s.nfd().flat_map(full_fold).collect();
            NameKey(to_nfc(&folded))
        }
    }
}

/// One character of a decomposed name as an upper-case table compares it
/// (`CaseRule::Upcase`): its simple upper case (`simple_upper`), where
/// that and the character are each one unit of the Basic Multilingual
/// Plane (the table maps one UTF-16 unit to one; a character beyond it is
/// two units, which no entry maps: Deseret's `𐐨` and `𐐀` are two names on
/// NTFS), except:
///
/// - a letter whose upper case is reached through one the table keeps:
///   measured on NTFS, the dotless i and the long s stay apart from `I`
///   and `S` (nothing outside ASCII is upper-cased into it), and so the
///   long s with a dot above (`ẛ`, which decomposes to the long s and the
///   dot) stays apart from `Ṡ`, as Windows 7's table has it. The key
///   meets only decomposed characters, so for it this is the long s's
///   rule; asked of a composed one (the tests do) it answers as the key;
/// - a combining mark (canonical combining class above zero) is kept: the
///   only one with an upper case, the ypogegrammeni U+0345 (to `Ι`), is
///   mapped by Windows 7's table to itself, and kept it lets `ᾳ`,
///   decomposed to `α` and the mark, meet `ᾼ` as the table has them meet,
///   not `ΑΙ`.
///
/// The table of a real volume was written when it was formatted, by its
/// Windows version; the letters measured are those of the real-disk
/// letters scene, and the rest follows Unicode's simple mapping of the
/// version the keys name (docs/decisions.md).
fn upcase_unit(c: char) -> char {
    if unicode_normalization::char::canonical_combining_class(c) != 0 {
        return c;
    }
    let first = c.nfd().next().unwrap_or(c);
    let into_ascii = !first.is_ascii() && simple_upper(first).is_ascii();
    let u = simple_upper(c);
    if u32::from(u) <= 0xFFFF && u32::from(c) <= 0xFFFF && !into_ascii {
        u
    } else {
        c
    }
}

/// Unicode's simple uppercase mapping of one character (UnicodeData.txt,
/// field 12): one character to one, itself where there is none. The
/// standard library gives the full mapping (`char::to_uppercase`), which
/// is the simple one wherever it is one character; where it is several
/// (SpecialCasing.txt), the simple one is the character itself, but for
/// the 27 small Greek letters with ypogegrammeni, whose simple upper case
/// is their one-letter capital with prosgegrammeni (`ᾳ` to `ᾼ`; the full
/// mapping is `ΑΙ`). Windows' table maps them so: taken by the full
/// mapping, the key kept `ᾳ` and `ᾼ` apart, NTFS took them as one, and the
/// engine placed both for ever (the ninth review, F1). The test
/// `simple_upper_is_field_12_of_the_named_unicode_version` holds every
/// scalar value to the published file.
fn simple_upper(c: char) -> char {
    let offset = match c {
        '\u{1F80}'..='\u{1F87}' | '\u{1F90}'..='\u{1F97}' | '\u{1FA0}'..='\u{1FA7}' => 8,
        '\u{1FB3}' | '\u{1FC3}' | '\u{1FF3}' => 9,
        _ => {
            let mut up = c.to_uppercase();
            return match (up.next(), up.next()) {
                (Some(u), None) => u,
                _ => c,
            };
        }
    };
    char::from_u32(u32::from(c) + offset).unwrap_or(c)
}

/// The full case folding of one character (`CaseRule::Folded`): the
/// mappings of status C and F of CaseFolding.txt, of the Unicode version
/// the keys are built on. Status F (a letter to several: `ß` to `ss`) is
/// read from the file kept in the repository as published
/// (crates/core/data), once; every other character folds as `fold_char`
/// (status C, and S where there is no F).
fn full_fold(c: char) -> impl Iterator<Item = char> {
    let several = full_fold_table().get(&c);
    let one = if several.is_some() {
        None
    } else {
        Some(fold_char(c))
    };
    several.into_iter().flatten().copied().chain(one)
}

/// CaseFolding.txt's status F mappings, read once.
fn full_fold_table() -> &'static std::collections::BTreeMap<char, Vec<char>> {
    static TABLE: std::sync::OnceLock<std::collections::BTreeMap<char, Vec<char>>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let hex = |h: &str| u32::from_str_radix(h, 16).ok().and_then(char::from_u32);
        include_str!("../data/CaseFolding-18.0.0.txt")
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('#').next()?.split(';').map(str::trim);
                let (code, status, mapping) = (fields.next()?, fields.next()?, fields.next()?);
                if status != "F" {
                    return None;
                }
                let to: Option<Vec<char>> = mapping.split(' ').map(hex).collect();
                Some((hex(code)?, to?))
            })
            .collect()
    })
}

/// One character's simple case fold.
// One line per letter, as CaseFolding.txt lists them: several fold to one.
#[allow(clippy::match_same_arms)]
fn fold_char(c: char) -> char {
    match c {
        // Folding targets that differ from lowercase (CaseFolding.txt,
        // status C and S, where the lowercase mapping is the identity or
        // something else). The test `fold_char_is_the_simple_case_
        // folding_of_the_named_unicode_version` compares every scalar with
        // the file itself (crates/core/data/CaseFolding-18.0.0.txt).
        '\u{00B5}' => '\u{03BC}', // micro sign -> mu
        '\u{017F}' => 's',        // long s
        '\u{0345}' => '\u{03B9}', // combining ypogegrammeni -> iota
        '\u{03C2}' => '\u{03C3}', // final sigma -> sigma
        '\u{03D0}' => '\u{03B2}', // beta symbol
        '\u{03D1}' => '\u{03B8}', // theta symbol
        '\u{03D5}' => '\u{03C6}', // phi symbol
        '\u{03D6}' => '\u{03C0}', // pi symbol
        '\u{03F0}' => '\u{03BA}', // kappa symbol
        '\u{03F1}' => '\u{03C1}', // rho symbol
        '\u{03F5}' => '\u{03B5}', // lunate epsilon
        '\u{1E9B}' => '\u{1E61}', // long s with dot above
        '\u{1FBE}' => '\u{03B9}', // prosgegrammeni
        '\u{1E9E}' => '\u{00DF}', // capital sharp s -> sharp s
        // Cyrillic letter forms of old manuscripts, whose lowercase is
        // themselves (finding 19).
        '\u{1C80}' => '\u{0432}', // rounded ve -> ve
        '\u{1C81}' => '\u{0434}', // long-legged de -> de
        '\u{1C82}' => '\u{043E}', // narrow o -> o
        '\u{1C83}' => '\u{0441}', // wide es -> es
        '\u{1C84}' => '\u{0442}', // tall te -> te
        '\u{1C85}' => '\u{0442}', // three-legged te -> te
        '\u{1C86}' => '\u{044A}', // tall hard sign -> hard sign
        '\u{1C87}' => '\u{0463}', // tall yat -> yat
        '\u{1C88}' => '\u{A64B}', // unblended uk -> monograph uk
        // Status S additions of later versions: letters that full folding
        // already made equal, now also simple.
        '\u{1FD3}' => '\u{0390}',  // iota with dialytika and oxia
        '\u{1FE3}' => '\u{03B0}',  // upsilon with dialytika and oxia
        '\u{FB05}' => '\u{FB06}',  // ligature long s t -> s t
        '\u{1DF95}' => '\u{00DF}', // a Latin small sharp s variant -> sharp s
        // Cherokee: folding maps the small letters to the capitals.
        '\u{AB70}'..='\u{ABBF}' => char::from_u32(c as u32 - 0xAB70 + 0x13A0).unwrap_or(c),
        '\u{13F8}'..='\u{13FD}' => char::from_u32(c as u32 - 8).unwrap_or(c),
        '\u{13A0}'..='\u{13F5}' => c,
        _ => {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) => l,
                // Several characters: simple folding keeps the character.
                _ => c,
            }
        }
    }
}

/// Why Hearth would refuse a name (sync-api.md 13), checked before the
/// engine sends one so the item is listed instead of failing a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RemoteRefusal {
    /// Not valid UTF-8 (a Linux name with other bytes).
    NotUtf8,
    /// Empty.
    Empty,
    /// `.` or `..`.
    Dot,
    /// Longer than the server's `nameBytesMax`.
    TooLong,
    /// Holds `/` or `\`.
    Separator,
    /// Holds a control character.
    Control,
    /// Only white space.
    Blank,
    /// `.htaccess` or `.part` in any case.
    Reserved,
}

/// Whether Hearth would refuse this local name, after the engine has put it
/// in NFC (it sends NFC; sync-api.md 13).
pub fn remote_refusal(name: &LocalName, name_bytes_max: usize) -> Option<RemoteRefusal> {
    let Some(s) = name.as_str() else {
        return Some(RemoteRefusal::NotUtf8);
    };
    let nfc = to_nfc(s);
    if nfc.is_empty() {
        return Some(RemoteRefusal::Empty);
    }
    if nfc == "." || nfc == ".." {
        return Some(RemoteRefusal::Dot);
    }
    if nfc.len() > name_bytes_max {
        return Some(RemoteRefusal::TooLong);
    }
    if nfc.contains('/') || nfc.contains('\\') {
        return Some(RemoteRefusal::Separator);
    }
    if nfc.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7F) {
        return Some(RemoteRefusal::Control);
    }
    if nfc.chars().all(char::is_whitespace) {
        return Some(RemoteRefusal::Blank);
    }
    let lower = nfc.to_lowercase();
    if lower == ".htaccess" || lower == ".part" {
        return Some(RemoteRefusal::Reserved);
    }
    None
}

/// Why this device cannot hold a name Hearth has (docs/sync.md 3.8). Such
/// an entry stays on Hearth, untouched, and is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HoldRefusal {
    /// A character the volume refuses (Windows' `< > : " / \ | ? *`,
    /// control characters; `/` and NUL everywhere).
    Character,
    /// Ends in a dot or a space (Windows).
    TrailingDotOrSpace,
    /// A device name Windows keeps (`CON`, `COM1`, `LPT¹`...), alone or
    /// before an extension.
    ReservedDevice,
    /// Longer than the volume allows. Listed, never truncated.
    TooLong,
    /// A name the engine uses for itself (`.hearthsync` at a sync root,
    /// anything ending `.hearthtmp`).
    EngineName,
}

/// A name's length in UTF-16 units of its decomposed form (NFD), as
/// HFS+ counts it (`VolumeRules::max_name_nfd_utf16`).
#[must_use]
pub fn nfd_utf16_len(name: &str) -> usize {
    use unicode_normalization::UnicodeNormalization;
    name.nfd().map(char::len_utf16).sum()
}

/// Whether this device can hold `name` (a remote name, NFC) on its volume.
/// `at_root` is true for names directly in the sync root, where
/// `.hearthsync` is the engine's own folder.
#[must_use]
pub fn hold_refusal(name: &str, rules: &VolumeRules, at_root: bool) -> Option<HoldRefusal> {
    if is_engine_name(name, at_root, rules) {
        return Some(HoldRefusal::EngineName);
    }
    if name.contains('/') || name.contains('\0') {
        return Some(HoldRefusal::Character);
    }
    if let Some(max) = rules.max_name_bytes
        && name.len() > max
    {
        return Some(HoldRefusal::TooLong);
    }
    if let Some(max) = rules.max_name_utf16
        && name.encode_utf16().count() > max
    {
        return Some(HoldRefusal::TooLong);
    }
    if let Some(max) = rules.max_name_nfd_utf16
        && nfd_utf16_len(name) > max
    {
        return Some(HoldRefusal::TooLong);
    }
    if rules.windows_names {
        if name
            .chars()
            .any(|c| (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*'))
        {
            return Some(HoldRefusal::Character);
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return Some(HoldRefusal::TrailingDotOrSpace);
        }
        if is_windows_device_name(name) {
            return Some(HoldRefusal::ReservedDevice);
        }
    }
    None
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM0`-`COM9`, `LPT0`-`LPT9` and the forms
/// with superscript digits, in any case, alone or before an extension.
fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    // Windows also ignores trailing spaces of the stem ("CON .txt").
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let mut chars = stem.chars();
            let prefix: String = chars.by_ref().take(3).collect();
            let rest: Vec<char> = chars.collect();
            (prefix == "COM" || prefix == "LPT")
                && rest.len() == 1
                && (rest[0].is_ascii_digit() || matches!(rest[0], '¹' | '²' | '³'))
        }
    }
}

/// The engine's own names (docs/sync.md 3.17, R14): `.hearthsync` at a
/// sync root (its state and holding folder) and any name ending
/// `.hearthtmp` in any folder, compared as the volume compares names.
/// Never synced in either direction (sync-api.md 13).
#[must_use]
pub fn is_engine_name(name: &str, at_root: bool, rules: &VolumeRules) -> bool {
    EngineNames::new(rules).matches(name, at_root)
}

/// The engine's own names as one volume compares them, worked out once:
/// for code that asks about many names (a planning pass asks for every
/// entry Hearth holds).
#[derive(Clone, Debug)]
pub struct EngineNames {
    rules: VolumeRules,
    dir: String,
    suffix: String,
}

impl EngineNames {
    /// The two names' keys under a volume's rules.
    #[must_use]
    pub fn new(rules: &VolumeRules) -> EngineNames {
        EngineNames {
            rules: *rules,
            dir: key_of_str(ENGINE_DIR, rules).0,
            suffix: key_of_str(TEMP_SUFFIX, rules).0,
        }
    }

    /// Whether a name is one of the engine's own (`is_engine_name`).
    #[must_use]
    pub fn matches(&self, name: &str, at_root: bool) -> bool {
        // Nearly every name is ASCII, and an ASCII name's key is the name
        // itself, lower-cased where the volume folds case: compared in
        // place, without building the key (a planning pass asks this for
        // every entry of a first sync; docs/performance.md).
        if name.is_ascii() {
            let same = |a: &str, b: &str| {
                if self.rules.case_insensitive() {
                    a.eq_ignore_ascii_case(b)
                } else {
                    a == b
                }
            };
            let ends_temp = name.len() >= TEMP_SUFFIX.len()
                && same(&name[name.len() - TEMP_SUFFIX.len()..], TEMP_SUFFIX);
            return ends_temp || (at_root && same(name, ENGINE_DIR));
        }
        let key = key_of_str(name, &self.rules).0;
        (at_root && key == self.dir) || key.ends_with(&self.suffix)
    }
}

/// The engine's folder at the sync root (docs/sync.md 3.7).
pub const ENGINE_DIR: &str = ".hearthsync";
/// The ending of a temp file made beside its target (docs/sync.md 3.7).
pub const TEMP_SUFFIX: &str = ".hearthtmp";

/// The name a node steps aside to on the disk to break a circle of waits
/// (R15, `Planner::wait_or_break_cycle`): `.<node>.moving.hearthtmp` in
/// its own folder, or beside the folder Hearth deleted that it leaves
/// (E137). One of the engine's own names, so it is never synced;
/// tied to its node, which the scanner follows there.
#[must_use]
pub fn parking_name(node: crate::ids::NodeId) -> String {
    format!(".{}.moving{TEMP_SUFFIX}", node.0)
}

/// Whether a name is one the engine gives an item of the person's while
/// moving it on the disk: a parking name (`parking_name`) or the middle
/// name of a two-step rename (`.op<id>.hearthtmp`, `fs::layout::beside`).
/// What is under such a name is a person's item between two of its
/// places, never the engine's own data: one that no node or operation
/// names (a crash and a lost database) is taken to
/// `.hearthsync/recovered/`, never left hidden under the engine's name.
/// Compared exactly: the engine writes these names itself.
#[must_use]
pub fn is_moving_name(name: &str) -> bool {
    let Some(inner) = name
        .strip_prefix('.')
        .and_then(|n| n.strip_suffix(TEMP_SUFFIX))
    else {
        return false;
    };
    let digits = inner
        .strip_suffix(".moving")
        .or_else(|| inner.strip_prefix("op"));
    digits.is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// The device label inside a conflict copy's name (docs/sync.md 3.17, R3):
/// the device's name in NFC; `< > : " / \ | ? *` and control characters
/// removed; cut to 30 characters (scalar values); leading spaces and
/// trailing dots and spaces removed; `device` if nothing is left.
#[must_use]
pub fn device_label(device: &str) -> String {
    let cleaned: String = to_nfc(device)
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .take(30)
        .collect();
    let trimmed = cleaned.trim_start_matches(' ').trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "device".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The name of a conflict copy (docs/sync.md 3.5.1):
/// `<stem> (conflict <device>, <yyyy-MM-dd HH.mm.ss>[ n])<.ext>`.
///
/// - `original`: the name the two versions both wanted (NFC text).
/// - `device`: the label from `device_label`.
/// - `local_time_s`: the local file's last change, in seconds of local
///   time (UTC plus the offset the clock reports for that moment).
/// - `number`: 1 for the first try; 2, 3... when the name is taken.
/// - `max_bytes`: the smallest limit among Hearth's `nameBytesMax` and the
///   volume's; the stem is shortened, never the marker or the extension.
///
/// Returns none only if even an empty stem would not fit, which cannot
/// happen with the contract's limit of 250 bytes and a 30-character device
/// name, but is answered as a value rather than a panic.
#[must_use]
pub fn conflict_name(
    original: &str,
    device: &str,
    local_time_s: i64,
    number: u32,
    max_bytes: usize,
) -> Option<String> {
    marked_name(
        original,
        "conflict",
        true,
        device,
        local_time_s,
        number,
        max_bytes,
    )
}

/// The transient name an item takes on Hearth while it steps out of a
/// circle of names (docs/sync.md 3.17, R53, point 2): 3.5.1's form with
/// the word `swap`, and the time the step was planned, in local time:
/// `Photos (swap Daniels-Laptop, 2026-11-27 14.03.22)`. A file keeps its
/// extension after the marker (R2); a folder has none, so its whole name
/// is the stem. The arguments are `conflict_name`'s; the caller checks
/// the result against Hearth's rules, the root's ignore rules and the
/// names taken in the folder, and asks again with the next `number`.
#[must_use]
pub fn swap_name(
    original: &str,
    is_file: bool,
    device: &str,
    planned_local_s: i64,
    number: u32,
    max_bytes: usize,
) -> Option<String> {
    marked_name(
        original,
        "swap",
        is_file,
        device,
        planned_local_s,
        number,
        max_bytes,
    )
}

/// The one shape behind `conflict_name` and `swap_name`:
/// `<stem> (<word> <device>, <time>[ n])<.ext>`, cut to `max_bytes` by
/// shortening the stem only.
fn marked_name(
    original: &str,
    word: &str,
    keep_extension: bool,
    device: &str,
    local_time_s: i64,
    number: u32,
    max_bytes: usize,
) -> Option<String> {
    let (mut stem, mut ext) = split_marked(original, word, keep_extension);
    let n = if number > 1 {
        format!(" {number}")
    } else {
        String::new()
    };
    let marker = format!(" ({word} {device}, {}{n})", format_local_time(local_time_s));
    // An "extension" so long that the marker cannot fit beside it is not
    // an extension anyone relies on: the whole name is then the stem.
    if marker.len() + ext.len() > max_bytes {
        stem = original;
        ext = "";
    }
    let fixed = marker.len() + ext.len();
    if fixed > max_bytes {
        return None;
    }
    let mut stem_out = String::new();
    for c in stem.chars() {
        if stem_out.len() + c.len_utf8() + fixed > max_bytes {
            break;
        }
        stem_out.push(c);
    }
    // A cut stem may end in a space or a dot; the marker follows it, so the
    // whole name never does, and Windows' trailing rule is kept.
    Some(to_nfc(&format!("{stem_out}{marker}{ext}")))
}

/// The stem and the extension a marked name is built from. A name that
/// already carries a marker of this word (a conflict copy that loses a
/// name again) gives the stem before that marker: the new name takes the
/// place of the old marker, with the next free number where the caller
/// finds it taken, and never stands as a marker inside a marker (I9: no
/// copy of a copy; the simulator's seeds 21101 and 43). A marker that
/// ends the name holds no extension either: the `.28)` of
/// `p6 (conflict Lap, 2026-11-25 14.03.28)` is the end of its time.
fn split_marked<'a>(original: &'a str, word: &str, keep_extension: bool) -> (&'a str, &'a str) {
    if let Some(stem) = strip_marker(original, word) {
        return (stem, "");
    }
    let (stem, ext) = if keep_extension {
        split_extension(original)
    } else {
        (original, "")
    };
    match strip_marker(stem, word) {
        Some(inner) => (inner, ext),
        None => (stem, ext),
    }
}

/// `name` without the marker of `word` it ends with, if it ends with one.
/// A marker is only what `marked_name` writes in full, read from the end:
/// `)`, an optional ` n`, the time `yyyy-MM-dd HH.mm.ss`, `, `, a device
/// label (whatever it holds: a label may carry brackets, as "Laptop
/// (work)" does), and the opening ` (<word> `. Anything else is the
/// person's own name and is kept whole: "Meeting (conflict with Bob)"
/// ends with no marker (review-core7, finding 3: a bracket in the label
/// hid the marker, and any ` (conflict ...)` of the person's was taken
/// for one and their words dropped).
fn strip_marker<'a>(name: &'a str, word: &str) -> Option<&'a str> {
    let inside = name.strip_suffix(')')?;
    let before_time = strip_marker_time(inside).or_else(|| {
        // ` n`, the number of a name found taken (2 and up, no sign).
        let (rest, n) = inside.rsplit_once(' ')?;
        let numbered = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        numbered.then(|| strip_marker_time(rest)).flatten()
    })?;
    let labelled = before_time.strip_suffix(", ")?;
    let open = format!(" ({word} ");
    let at = labelled.rfind(&open)?;
    // A marker has a label.
    (at + open.len() < labelled.len()).then(|| &name[..at])
}

/// `s` without the time it ends with, in `format_local_time`'s shape
/// (`yyyy-MM-dd HH.mm.ss`), if it ends with one.
fn strip_marker_time(s: &str) -> Option<&str> {
    const SHAPE: &[u8] = b"dddd-dd-dd dd.dd.dd";
    let at = s.len().checked_sub(SHAPE.len())?;
    let time = s.as_bytes().get(at..)?;
    let fits = time.iter().zip(SHAPE).all(|(c, shape)| match shape {
        b'd' => c.is_ascii_digit(),
        other => c == other,
    });
    // Every byte of a time is ASCII, so `at` is a character's start.
    fits.then(|| &s[..at])
}

/// Whether a name is one `conflict_name` makes: the marker read exactly
/// from the end (`strip_marker`), before the extension or, for a name
/// without one, at its end. "Meeting (conflict with Bob).docx" is the
/// person's own name, not a copy's. Used to tell the client's conflict
/// list which files are copies (the review of 2026-12-15, received
/// conflict copies, finding 1: a plain `contains` took the person's names
/// for copies); never to decide sync.
#[must_use]
pub fn looks_like_conflict_copy(name: &str) -> bool {
    let (stem, _) = split_extension(name);
    strip_marker(stem, "conflict").is_some() || strip_marker(name, "conflict").is_some()
}

/// Splits `Budget.xlsx` into `Budget` and `.xlsx`. A leading dot is part of
/// the stem (`.bashrc` has no extension), and so is a trailing one.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// `yyyy-MM-dd HH.mm.ss` for a count of seconds since 1970 (already in
/// local time). Dots, never colons: a colon is refused by Windows.
#[must_use]
pub fn format_local_time(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}.{:02}.{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// `yyyy-mm-dd` for a count of seconds since 1970, used for the folders of
/// `.hearthsync/recovered/`.
#[must_use]
pub fn format_date(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 to a proleptic Gregorian date (the well-known
/// algorithm of Howard Hinnant's "chrono-compatible low-level date
/// algorithms", public domain).
// `d` is 1 to 31 and `m` 1 to 12 by the algorithm: the casts lose nothing.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests;
