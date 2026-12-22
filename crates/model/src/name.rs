//! Names: what Hearth accepts, what each kind of device volume can hold,
//! when two names are "the same" on a device, and how conflict copies are
//! named.
//!
//! Sources: docs/sync-api.md section 13 (Hearth's rules), docs/sync.md
//! 3.8 (devices, case, Unicode, Windows) and 3.5.1 (conflict copy names).
//! Each rule below names its sentence. Nothing here asks the engine.
//!
//! Invariants of this module:
//!
//! - Every function is pure: the same name gives the same answer, with
//!   no state and no input but its arguments.
//! - Hearth's names are judged in the form given; a device's name is
//!   judged in NFC, the form the engine writes ([`hearth_refuses_local`],
//!   [`device_refuses`]).
//! - [`name_key`] is the engine's estimate of when a volume holds two
//!   names as one (NFC, plus simple case folding on case-insensitive
//!   volumes, sync.md 3.17 R7); [`volume_key`] is what the volume itself
//!   does (3.8, the table). Names the volume holds as one have one
//!   `name_key` too; the reverse does not hold (R4).
//! - [`conflict_name`] and [`parse_conflict_name`] are inverses for every
//!   name the first makes (so are [`swap_name`] and [`parse_swap_name`]),
//!   and a made name never passes the byte limit it was given unless the
//!   marker alone does.
//! - The Unicode version is pinned ([`UNICODE_VERSION`]); a test fails
//!   when the compiler or the normalisation crate moves it.

use unicode_normalization::{UnicodeNormalization, is_nfc};

/// The longest name Hearth stores, in bytes of UTF-8
/// (docs/sync-api.md 13, `limits.nameBytesMax`).
pub const HEARTH_NAME_BYTES_MAX: usize = 250;

/// A name in Unicode Normalization Form C. Hearth stores and compares
/// names in this form (sync-api 13); devices are compared to it by it
/// (sync.md 3.8, I8).
#[must_use]
pub fn nfc(name: &str) -> String {
    name.nfc().collect()
}

/// The same name decomposed (NFD): what an HFS+ volume hands back for a
/// composed name (sync.md 3.8, the volume table).
#[must_use]
pub fn nfd(name: &str) -> String {
    name.nfd().collect()
}

/// Why Hearth refuses a name on the sync API: the `details.reason` of
/// sync-api 13, one variant per row of its table. Inside end-to-end
/// encrypted folders there is one more rule (`e2ee_name`); the model has
/// no such folders yet (sync.md 5 is out of its scope for now).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HearthRefusal {
    /// Not in NFC. The engine normalises before sending, so for the engine
    /// this never applies to a name it sends; it is here for completeness
    /// of the server's table.
    NotNfc,
    /// The empty name.
    Empty,
    /// `.` or `..`.
    Dot,
    /// More than 250 bytes of UTF-8.
    TooLong,
    /// Contains `/` or `\`.
    Separator,
    /// Contains U+0000 to U+001F or U+007F.
    Control,
    /// Only white space.
    Blank,
    /// `.htaccess` or `.part`, in any case of letters.
    Reserved,
}

impl HearthRefusal {
    /// The reason's wire name (sync-api 13), used in listings and the
    /// scenario text.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            HearthRefusal::NotNfc => "not_nfc",
            HearthRefusal::Empty => "empty",
            HearthRefusal::Dot => "dot",
            HearthRefusal::TooLong => "too_long",
            HearthRefusal::Separator => "separator",
            HearthRefusal::Control => "control",
            HearthRefusal::Blank => "blank",
            HearthRefusal::Reserved => "reserved",
        }
    }
}

/// Whether Hearth would refuse `name` exactly as given (sync-api 13, the
/// table, top to bottom; the first rule that applies is the reason).
pub fn hearth_refuses(name: &str) -> Option<HearthRefusal> {
    if !is_nfc(name) {
        return Some(HearthRefusal::NotNfc);
    }
    if name.is_empty() {
        return Some(HearthRefusal::Empty);
    }
    if name == "." || name == ".." {
        return Some(HearthRefusal::Dot);
    }
    if name.len() > HEARTH_NAME_BYTES_MAX {
        return Some(HearthRefusal::TooLong);
    }
    if name.contains('/') || name.contains('\\') {
        return Some(HearthRefusal::Separator);
    }
    if name.chars().any(|c| (c as u32) <= 0x1F || c as u32 == 0x7F) {
        return Some(HearthRefusal::Control);
    }
    if name.chars().all(char::is_whitespace) {
        return Some(HearthRefusal::Blank);
    }
    let lower = name.to_lowercase();
    if lower == ".htaccess" || lower == ".part" {
        return Some(HearthRefusal::Reserved);
    }
    None
}

/// Whether Hearth refuses the name a device would send for a local name:
/// the engine sends the NFC form (sync.md 3.8: "A local file created in
/// NFD is uploaded under its NFC name"), so normalisation itself is never
/// the reason.
#[must_use]
pub fn hearth_refuses_local(name: &str) -> Option<HearthRefusal> {
    hearth_refuses(&nfc(name))
}

/// The kinds of volume a sync root can be on (sync.md 3.8, the table).
/// The simulator gives each device one; the model needs to know only the
/// three facts below about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Volume {
    /// ext4, btrfs, xfs: case sensitive, bytes as given, 255-byte names.
    Ext4,
    /// APFS by default: case insensitive and preserving, compares
    /// normalised, 255 UTF-16 units a name (sync.md 3.8 "Long paths").
    Apfs,
    /// HFS+: case insensitive, stores a decomposed form.
    HfsPlus,
    /// NTFS: case insensitive and preserving, Windows names, 255 UTF-16.
    Ntfs,
    /// exFAT, FAT32: case insensitive, Windows names ("fewer characters":
    /// the model applies the Windows rules, which is the documented part).
    Fat,
    /// An ext4 server's export seen through NFS (the simulator's `nfs`):
    /// ext4's names, but no birth times, and a freed file number is handed
    /// to the next new item. A folder deleted and made again between two
    /// looks cannot be told from the known one there (sync.md 3.4 rule 3;
    /// docs/model.md, "A volume without birth times").
    Nfs,
}

impl Volume {
    /// Every volume with birth times: the ones the generator draws, so
    /// that a seed's run stays what it was ([`Volume::Nfs`] is named by
    /// scenarios, the simulator's among them).
    pub const ALL: [Volume; 5] = [
        Volume::Ext4,
        Volume::Apfs,
        Volume::HfsPlus,
        Volume::Ntfs,
        Volume::Fat,
    ];

    /// The name used in the scenario text.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Volume::Ext4 => "ext4",
            Volume::Apfs => "apfs",
            Volume::HfsPlus => "hfsplus",
            Volume::Ntfs => "ntfs",
            Volume::Fat => "fat",
            Volume::Nfs => "nfs",
        }
    }

    /// The volume named `code`, the inverse of [`Volume::code`].
    #[must_use]
    pub fn from_code(code: &str) -> Option<Volume> {
        Volume::ALL
            .into_iter()
            .chain([Volume::Nfs])
            .find(|v| v.code() == code)
    }

    /// Whether `a` and `A` are one name here (sync.md 3.8 table).
    #[must_use]
    pub fn case_insensitive(self) -> bool {
        !matches!(self, Volume::Ext4 | Volume::Nfs)
    }

    /// Whether the volume gives each item a birth time (sync.md 3.4 rule
    /// 3): every one but NFS, where a folder made again under a number
    /// handed back reads as the known one.
    #[must_use]
    pub fn has_birth_times(self) -> bool {
        !matches!(self, Volume::Nfs)
    }

    /// Whether names Windows refuses are refused here (sync.md 3.8,
    /// "Names Windows refuses"; NTFS and FAT are the Windows volumes).
    #[must_use]
    pub fn windows_names(self) -> bool {
        matches!(self, Volume::Ntfs | Volume::Fat)
    }

    /// Whether a name's length is counted in UTF-16 units (else in UTF-8
    /// bytes); the limit is 255 either way (sync.md 3.8 "Long paths").
    fn counts_utf16(self) -> bool {
        matches!(
            self,
            Volume::Apfs | Volume::HfsPlus | Volume::Ntfs | Volume::Fat
        )
    }
}

/// The longest name a volume holds, in its own unit (sync.md 3.8).
pub const VOLUME_NAME_MAX: usize = 255;

/// Why a device cannot hold a name Hearth has (sync.md 3.8). Such an item
/// is left on Hearth and listed on that device (I10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceRefusal {
    /// A character Windows refuses: `< > : " / \ | ? *` or U+0000-001F.
    WindowsCharacter,
    /// The name ends in a dot or a space.
    WindowsTrailing,
    /// CON, PRN, AUX, NUL, COM1-9, LPT1-9 (and superscript digit forms),
    /// alone or before an extension, in any case.
    WindowsReserved,
    /// Longer than the volume's single-name limit. Listed, never
    /// truncated.
    TooLong,
}

impl DeviceRefusal {
    /// The reason's name in listings and the scenario text.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            DeviceRefusal::WindowsCharacter => "windows_character",
            DeviceRefusal::WindowsTrailing => "windows_trailing",
            DeviceRefusal::WindowsReserved => "windows_reserved",
            DeviceRefusal::TooLong => "device_too_long",
        }
    }
}

/// Whether `volume` cannot hold `name` (sync.md 3.8 "Names Windows
/// refuses" and "Long paths"). The name is the one written locally, which
/// is the NFC form (3.8: "Locally the engine writes the NFC form").
#[must_use]
pub fn device_refuses(volume: Volume, name: &str) -> Option<DeviceRefusal> {
    if volume.windows_names() {
        if name.chars().any(|c| {
            matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) <= 0x1F
        }) {
            return Some(DeviceRefusal::WindowsCharacter);
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return Some(DeviceRefusal::WindowsTrailing);
        }
        if is_windows_device_name(name) {
            return Some(DeviceRefusal::WindowsReserved);
        }
    }
    let length = if volume.counts_utf16() {
        name.encode_utf16().count()
    } else {
        name.len()
    };
    if length > VOLUME_NAME_MAX {
        return Some(DeviceRefusal::TooLong);
    }
    None
}

/// CON, PRN, AUX, NUL, COM1-COM9, LPT1-LPT9 and COM/LPT with superscript
/// 1, 2, 3, "alone or before an extension", in any case (sync.md 3.8).
/// "Before an extension" is read as: the part before the first dot.
fn is_windows_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).to_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = base.strip_prefix(prefix) {
            let mut chars = rest.chars();
            if let (Some(c), None) = (chars.next(), chars.next())
                && matches!(c, '1'..='9' | '\u{B9}' | '\u{B2}' | '\u{B3}')
            {
                return true;
            }
        }
    }
    false
}

/// The key two local names are compared by on a volume: NFC, and on case
/// insensitive volumes also case folded (sync.md 3.8, `name_key`). Two
/// names with one key are one name on that device.
pub fn name_key(volume: Volume, name: &str) -> String {
    let n = nfc(name);
    if volume.case_insensitive() {
        n.chars().map(simple_fold).collect()
    } else {
        n
    }
}

/// The key under which a device can hold two names as one item at most:
/// equal where the engine's estimate ([`name_key`]) or the volume itself
/// ([`volume_key`]) calls the two one name. R4: a `name_clash` is true
/// "when another item in the same folder ... has the same name under this
/// volume's rules or under Hearth's"; and a merge that gives two items
/// names one of these keys joins puts them at one name on the disk. Of
/// the two keys it is the coarser: on APFS and HFS+ the volume's (NFC and
/// full case folding, which joins all that simple folding joins, and `ß`
/// with `ss` and `ẞ` besides: the simulator's M10, measured on real APFS
/// by the lead); on every other volume the engine's (ext4 keeps bytes as
/// given; NTFS and FAT join by their upcase table, which simple folding
/// covers, and keep a composed and a decomposed spelling apart, which
/// NFC joins).
#[must_use]
pub fn one_name_key(volume: Volume, name: &str) -> String {
    match volume {
        Volume::Apfs | Volume::HfsPlus => volume_key(volume, name),
        Volume::Ext4 | Volume::Nfs | Volume::Ntfs | Volume::Fat => name_key(volume, name),
    }
}

/// The key a volume itself holds two names as one by: what its file
/// system does, by the table of sync.md 3.8. It is not [`name_key`]: that
/// one is the engine's estimate, "never the truth" (3.17, R7), and the
/// two differ exactly where R4 arises. A volume that keeps bytes as
/// given (ext4; NTFS and FAT apart from case) holds a composed and a
/// decomposed spelling as two names, which the engine's key calls one.
///
/// - ext4 (and NFS, an ext4 server's names): case sensitive, bytes as
///   given: the name itself.
/// - NTFS, FAT: case insensitive through the volume's upcase table, one
///   UTF-16 unit to one, not normalised: the lead's ruling of 2026-12-05
///   on the simulator's seed 22117 ("NTFS compares names through its
///   upcase table, a per-UTF-16-unit simple uppercase mapping, not Unicode
///   case folding": `K\u{212a}` and `kk` are two names; before, the model
///   folded the Kelvin sign to `k`).
/// - APFS, HFS+: case insensitive, compare normalised: NFC and full case
///   folding (status C and F of CaseFolding.txt), normalised again.
///
/// Measured on real disks (the lead, 2026-12-05, GitHub run 47503601807):
/// NTFS keeps apart `K\u{212a}`/`kk`, `ſ`/`s`, `Straße`/`STRASSE`,
/// `ẞ`/`ss`, `ẞ`/`ß` and the dotted and dotless i's; APFS holds the first
/// five as one name each and keeps the i's apart.
pub fn volume_key(volume: Volume, name: &str) -> String {
    match volume {
        Volume::Ext4 | Volume::Nfs => name.to_string(),
        Volume::Ntfs | Volume::Fat => name.chars().map(upcase).collect(),
        Volume::Apfs | Volume::HfsPlus => {
            let folded: String = nfc(name).chars().flat_map(full_fold).collect();
            nfc(&folded)
        }
    }
}

/// NTFS's upcase of one character, by the table Windows writes on the
/// volume at format time ([`NTFS_UPCASE`]): one UTF-16 unit to one. A
/// character outside the basic plane is two surrogate units, which the
/// table maps to themselves: it is never one name with its capital (the
/// eleventh review's finding 6, the lead: "letters beyond the BMP are
/// never joined"). The table, not Unicode's present case pairs, decides:
/// it leaves as they are the Kelvin sign, `ſ`, `ı`, `ß`, `ẞ`, final sigma
/// and every letter whose uppercase Unicode added after it (Georgian
/// Mkhedruli, the Cherokee small letters, `ɡ`, `ꞵ` and the rest: the
/// twelfth review's note 9, the thirteenth review's finding 5), and it
/// joins the Greek letters with ypogegrammeni to their titlecase forms.
/// The lead's ruling on the twelfth review's note 9: the model follows
/// the volume's table; the engine's key may join more names, which lists
/// a clash, a permitted outcome (the listing's truth reads `name_key`).
fn upcase(c: char) -> char {
    let Ok(unit) = u16::try_from(u32::from(c)) else {
        return c;
    };
    ntfs_upcase()
        .get(&unit)
        .and_then(|&u| char::from_u32(u32::from(u)))
        .unwrap_or(c)
}

/// [`upcase`]'s table, read once from [`NTFS_UPCASE`]: each unit the
/// table maps to another, with that other.
fn ntfs_upcase() -> &'static std::collections::BTreeMap<u16, u16> {
    static TABLE: std::sync::OnceLock<std::collections::BTreeMap<u16, u16>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        NTFS_UPCASE
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .map(|line| {
                let read = |hex: Option<&str>| {
                    hex.and_then(|h| u16::from_str_radix(h, 16).ok())
                        .unwrap_or_else(|| panic!("ntfs-upcase-windows7.txt: bad line {line:?}"))
                };
                let mut fields = line.split_whitespace();
                (read(fields.next()), read(fields.next()))
            })
            .collect()
    })
}

/// NTFS's default upcase table as Windows 7 and later write it (the
/// Windows XP table with the Vista and Windows 7 changes), one line per
/// unit it maps to another. Read from ntfs-3g's published form,
/// `ntfs_upcase_table_build` in libntfs-3g/unistr.c with `UPCASE_MAJOR` 6
/// and `UPCASE_MINOR` 1 (github.com/tuxera/ntfs-3g, commit ff38bd6); the
/// whole table these lines give has the MD5 that file records for the
/// `$UpCase` of Windows 8 (the file's header says how it was checked).
/// Kept as data in the crate, as [`CASE_FOLDING`] is, so that no range is
/// copied by hand.
const NTFS_UPCASE: &str = include_str!("../data/ntfs-upcase-windows7.txt");

/// The full case folding of one character: the mappings of status C and
/// F in [`CASE_FOLDING`] (F, which may give several characters, wins over
/// S; T is never taken), the character itself where none is listed.
fn full_fold(c: char) -> Vec<char> {
    full_folding().get(&c).cloned().unwrap_or_else(|| vec![c])
}

/// [`full_fold`]'s table, read once from [`CASE_FOLDING`].
fn full_folding() -> &'static std::collections::BTreeMap<char, Vec<char>> {
    static TABLE: std::sync::OnceLock<std::collections::BTreeMap<char, Vec<char>>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = std::collections::BTreeMap::new();
        for line in CASE_FOLDING.lines() {
            let data = line.split('#').next().unwrap_or("");
            let fields: Vec<&str> = data.split(';').map(str::trim).collect();
            let [code, status, mapping, ..] = fields.as_slice() else {
                continue;
            };
            if !matches!(*status, "C" | "F") {
                continue;
            }
            let read = |hex: &str| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
            let Some(from) = read(code) else { continue };
            let to: Option<Vec<char>> = mapping.split_whitespace().map(read).collect();
            if let Some(to) = to {
                table.insert(from, to);
            }
        }
        table
    })
}

/// Unicode's CaseFolding.txt of the pinned version (sync.md 3.17, R7;
/// [`UNICODE_VERSION`]), as published at
/// unicode.org/Public/18.0.0/ucd/CaseFolding.txt, byte for byte. Kept in
/// the crate so that the table cannot drift from the file: R7 names the
/// file's lines, and a table copied by hand lacked some of them (the
/// model's review, finding 16). The Unicode Data Files licence allows its
/// redistribution (docs/decisions.md).
const CASE_FOLDING: &str = include_str!("../data/CaseFolding-18.0.0.txt");

/// The simple case folding of R7: the mappings of status C and S in
/// [`CASE_FOLDING`], read once. Status T (Turkish) and F (full, which
/// changes a string's length) are left out: "never T ... and never F".
fn simple_folding() -> &'static std::collections::BTreeMap<char, char> {
    static TABLE: std::sync::OnceLock<std::collections::BTreeMap<char, char>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = std::collections::BTreeMap::new();
        for line in CASE_FOLDING.lines() {
            let data = line.split('#').next().unwrap_or("");
            let fields: Vec<&str> = data.split(';').map(str::trim).collect();
            let [code, status, mapping, ..] = fields.as_slice() else {
                continue;
            };
            if !matches!(*status, "C" | "S") {
                continue;
            }
            let read = |hex: &str| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
            // A C or S mapping is one code point to one code point; a line
            // that is not is no line of the file's grammar and is skipped
            // (the test over the file proves none is).
            if let (Some(from), Some(to)) = (read(code), read(mapping)) {
                table.insert(from, to);
            }
        }
        table
    })
}

/// Unicode simple case folding of one character (sync.md 3.8 names
/// "Unicode simple folding"; 3.17, R7: "the mappings of status C and S in
/// CaseFolding.txt"). "All code points not listed in this file map to
/// themselves" (the file's own words).
fn simple_fold(c: char) -> char {
    simple_folding().get(&c).copied().unwrap_or(c)
}

/// Whether the engine keeps `name` for itself in a folder (`at_root`:
/// the sync root itself) and never syncs an entry so named there
/// (sync-api 13; sync.md 3.17, R14): `.hearthsync` at the root, and
/// anything ending `.hearthtmp` in any folder, compared as `volume`
/// compares names.
#[must_use]
pub fn is_engine_name(name: &str, at_root: bool, volume: Volume) -> bool {
    // "Compared as the volume compares names" (3.17, R14).
    let key = name_key(volume, name);
    (at_root && key == name_key(volume, ".hearthsync"))
        || key.ends_with(&name_key(volume, ".hearthtmp"))
}

/// A name split into stem and extension for a conflict copy. The
/// extension is from the last dot when that dot is neither the first nor
/// the last character (".bashrc" and "notes." have none). The documents do
/// not define the split; docs/contract-questions.md M2 records this
/// reading.
#[must_use]
pub fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// The device name as it appears in a conflict copy (sync.md 3.17, R3):
/// the name in NFC; `< > : " / \ | ? *` and control characters removed;
/// cut to 30 characters (Unicode scalar values); leading spaces and
/// trailing dots and spaces removed; `device` when nothing is left.
#[must_use]
pub fn conflict_device_label(device: &str) -> String {
    let cleaned: String = nfc(device)
        .chars()
        .filter(|c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                && (*c as u32) > 0x1F
                && *c as u32 != 0x7F
        })
        .collect();
    let cut: String = cleaned.chars().take(30).collect();
    let trimmed = cut.trim_start_matches(' ').trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "device".to_string()
    } else {
        trimmed.to_string()
    }
}

/// The Unicode version the name keys follow: 18.0.0 (sync.md 3.17, R7:
/// the engine and the model use one version, and changing it is a
/// migration of the engine's database). Case folding comes from that
/// version's CaseFolding.txt ([`CASE_FOLDING`]); NFC comes from
/// unicode-normalization 0.1.26, the same version; the compiler's own
/// character tables (Rust 1.100.0) are that version too. A test fails
/// when any of the three changes, so the change is made on purpose.
pub const UNICODE_VERSION: (u8, u8, u8) = char::UNICODE_VERSION;

/// The ignore rules every root starts with (sync.md 3.14, and
/// `lost+found` at the root, ruled 2026-12-22), in
/// gitignore syntax, matched against names with exact case. Ignored names
/// are outside sync in both directions (3.17, R16).
pub const DEFAULT_IGNORES: &[&str] = &[
    "~$*",
    ".~lock.*#",
    "*.tmp",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    "*.hearthtmp",
    "/.hearthsync/",
    "/lost+found/",
];

/// Whether a name at a place is ignored by the default rules (sync.md
/// 3.14). `at_root`: the item is directly in the sync root; `is_folder`:
/// it is a folder (the rule `/.hearthsync/` names a folder at the root).
/// The patterns are matched as gitignore matches a single name: `*`
/// stands for any run of characters, everything else is literal, case
/// exact.
#[must_use]
pub fn is_ignored(name: &str, at_root: bool, is_folder: bool) -> bool {
    DEFAULT_IGNORES
        .iter()
        .any(|pattern| match pattern.strip_prefix('/') {
            Some(rooted) => {
                let (body, dir_only) = match rooted.strip_suffix('/') {
                    Some(b) => (b, true),
                    None => (rooted, false),
                };
                at_root && (!dir_only || is_folder) && glob(body, name)
            }
            None => glob(pattern, name),
        })
}

/// A gitignore single-name match with `*` as the only wildcard (the
/// default list uses no other).
fn glob(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !name.starts_with(first) || name.len() < first.len() + last.len() || !name.ends_with(last) {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for middle in &parts[1..parts.len() - 1] {
        match rest.find(middle) {
            Some(i) => rest = &rest[i + middle.len()..],
            None => return false,
        }
    }
    true
}

/// A civil date and time, for the stamp of a conflict copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// Year, for example 2026.
    pub year: i64,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    /// 0 to 23.
    pub hour: u32,
    /// 0 to 59.
    pub minute: u32,
    /// 0 to 59.
    pub second: u32,
}

impl Stamp {
    /// The local civil time of a moment: `unix_micros` is the file's last
    /// change (microseconds since 1970 UTC, sync-api 1.6) and
    /// `utc_offset_secs` the device's offset from UTC. "The time is the
    /// local file's last change, in local time" (sync.md 3.5.1).
    #[must_use]
    pub fn local(unix_micros: i64, utc_offset_secs: i64) -> Stamp {
        let secs = unix_micros.div_euclid(1_000_000) + utc_offset_secs;
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        // `rem` is in 0..86400, so each part fits (the zero is never
        // taken).
        let part = |n: i64| u32::try_from(n).unwrap_or(0);
        Stamp {
            year,
            month,
            day,
            hour: part(rem / 3600),
            minute: part(rem % 3600 / 60),
            second: part(rem % 60),
        }
    }

    /// `yyyy-MM-dd HH.mm.ss`: "with dots, never colons" (3.5.1).
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Days since 1970-01-01 to (year, month, day) in the proleptic Gregorian
/// calendar (H. Hinnant's public-domain algorithm `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    // A day of 1 to 31 and a month of 1 to 12 by the algorithm, so both
    // fit (the zero is never taken).
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(0);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(0);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The name of a conflict copy (sync.md 3.5.1):
/// `<stem> (conflict <device>, <yyyy-MM-dd HH.mm.ss>)<.ext>`, with ` n`
/// before the closing bracket for the n-th taken name (n >= 2), and the
/// stem shortened (never the extension or the marker) until the whole
/// name fits `max_bytes`.
///
/// `max_bytes` is the tighter of Hearth's 250 bytes and the device's own
/// limit; the model passes Hearth's, because a copy is uploaded and must
/// be a name Hearth keeps (I9: copies sync as ordinary files).
///
/// Where the marker and the extension alone pass the limit (an extension
/// of some 200 bytes), 3.5.1 has no rule; the model's reading
/// (docs/contract-questions.md M20) is that the extension is then cut
/// from its end too, after the whole stem, so that the copy is still a
/// name Hearth holds and syncs like any file. The marker is never cut.
///
/// A conflict on a file whose name is itself a conflict copy's gives one
/// marker, never a marker inside a marker: the copy is named from the
/// name with its markers taken off ([`without_conflict_markers`]; the
/// lead's ruling on the ninth review's finding 5, MQ10).
#[must_use]
pub fn conflict_name(
    original: &str,
    device: &str,
    stamp: Stamp,
    n: u32,
    max_bytes: usize,
) -> String {
    marked_name(
        &without_conflict_markers(original),
        "conflict",
        device,
        stamp,
        n,
        max_bytes,
    )
}

/// `name` with every conflict marker at its end (before its extension)
/// taken off: the name a copy of it is made from. A marker is only what
/// the copy's own name format writes in full, `(conflict <label>,
/// <yyyy-MM-dd HH.mm.ss>[ n])` ([`parse_conflict_name`]); any other
/// bracket stays. The lead, on the ninth review's finding 5: "a conflict
/// on an engine-made conflict copy gives ONE marker: the new copy's name
/// is the original's name (the marker stripped ...) with a new marker
/// ... never a marker inside a marker, also for names without an
/// extension" (whose marker's time holds the dots a plain split of the
/// extension would take).
#[must_use]
pub fn without_conflict_markers(name: &str) -> String {
    let mut out = name.to_string();
    while let Some(c) = parse_conflict_name(&out) {
        out = format!("{}{}", c.stem, c.ext);
    }
    out
}

/// The transient name of a swap of names on the device (sync.md 3.17,
/// R53, point 2): 3.5.1's form with the word `swap` in place of
/// `conflict`, `stamp` being the time the operation was planned:
/// `Photos (swap Daniels-Laptop, 2026-11-27 14.03.22)`.
#[must_use]
pub fn swap_name(original: &str, device: &str, stamp: Stamp, n: u32, max_bytes: usize) -> String {
    marked_name(original, "swap", device, stamp, n, max_bytes)
}

/// `<stem> (<word> <device>, <stamp>[ n])<.ext>`, cut to `max_bytes` as
/// [`conflict_name`] says.
fn marked_name(
    original: &str,
    word: &str,
    device: &str,
    stamp: Stamp,
    n: u32,
    max_bytes: usize,
) -> String {
    let (stem, ext) = split_extension(original);
    let number = if n >= 2 {
        format!(" {n}")
    } else {
        String::new()
    };
    let marker = format!(
        " ({word} {}, {}{})",
        conflict_device_label(device),
        stamp.text(),
        number
    );
    let mut stem: String = stem.to_string();
    let mut ext: String = ext.to_string();
    while stem.len() + marker.len() + ext.len() > max_bytes && !stem.is_empty() {
        stem.pop();
    }
    // M20: the extension only when the stem is gone and the name still
    // does not fit; never below its dot.
    while marker.len() + ext.len() > max_bytes && ext.len() > 1 {
        ext.pop();
    }
    format!("{stem}{marker}{ext}")
}

/// A conflict copy's name taken apart; the inverse of [`conflict_name`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictName {
    /// The (possibly shortened) stem of the original name.
    pub stem: String,
    /// The extension with its dot, or empty.
    pub ext: String,
    /// The device label inside the marker.
    pub device: String,
    /// The stamp text, `yyyy-MM-dd HH.mm.ss`.
    pub stamp: String,
    /// The number before the bracket, 1 when there is none.
    pub n: u32,
}

/// Reads `name` as a conflict copy name, or `None` when it is not one.
/// Used by the checkers to find copies in an observed tree whatever the
/// engine's clock said.
#[must_use]
pub fn parse_conflict_name(name: &str) -> Option<ConflictName> {
    parse_marked_name(name, "conflict")
}

/// Reads `name` as a transient swap name of R53, or `None`.
#[must_use]
pub fn parse_swap_name(name: &str) -> Option<ConflictName> {
    parse_marked_name(name, "swap")
}

/// The inverse of [`marked_name`] for `word`.
fn parse_marked_name(name: &str, word: &str) -> Option<ConflictName> {
    let opening = format!(" ({word} ");
    let open = name.rfind(&opening)?;
    let close = open + name[open..].find(')')?;
    let inner = &name[open + opening.len()..close];
    let rest = &name[close + 1..];
    let (device, when) = inner.rsplit_once(", ")?;
    // The stamp is 19 characters; an optional " n" follows.
    if when.len() < 19 || !when.is_char_boundary(19) {
        return None;
    }
    let (stamp, number) = when.split_at(19);
    if !is_stamp(stamp) {
        return None;
    }
    let n = if number.is_empty() {
        1
    } else {
        let digits = number.strip_prefix(' ')?;
        let n: u32 = digits.parse().ok()?;
        if n < 2 || digits.starts_with('0') {
            return None;
        }
        n
    };
    if !rest.is_empty() && !rest.starts_with('.') {
        return None;
    }
    Some(ConflictName {
        stem: name[..open].to_string(),
        ext: rest.to_string(),
        device: device.to_string(),
        stamp: stamp.to_string(),
        n,
    })
}

/// Whether `s` has the shape `yyyy-MM-dd HH.mm.ss`.
fn is_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 19
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 | 16 => *c == b'.',
            _ => c.is_ascii_digit(),
        })
}

/// Whether `copy` is a well-formed conflict copy name of `original` made
/// by `device` (any stamp, any number). The stem may be shortened.
#[must_use]
pub fn is_conflict_copy_of(copy: &str, original: &str, device: &str) -> bool {
    let Some(parsed) = parse_conflict_name(copy) else {
        return false;
    };
    let original = without_conflict_markers(original);
    let (stem, ext) = split_extension(&original);
    parsed.ext == ext
        && stem.starts_with(&parsed.stem)
        && parsed.device == conflict_device_label(device)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names measured on real disks (the lead, 2026-12-05, GitHub run
    /// 47503601807): one name (true) or two (false), on NTFS and APFS.
    #[test]
    fn volume_keys_agree_with_the_real_disks() {
        let pairs: [(&str, &str, bool, bool); 9] = [
            ("K\u{212a}", "kk", false, true),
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
            let one = |v: Volume| volume_key(v, a) == volume_key(v, b);
            assert_eq!(one(Volume::Ntfs), ntfs, "NTFS {a:?} {b:?}");
            assert_eq!(one(Volume::Apfs), apfs, "APFS {a:?} {b:?}");
            assert!(!one(Volume::Ext4), "ext4 {a:?} {b:?}");
        }
        assert_eq!(volume_key(Volume::Ntfs, "k"), volume_key(Volume::Ntfs, "K"));
    }

    /// APFS compares normalised after the folding too: a fold may leave a
    /// sequence that composes (U+0390 folds to iota, diaeresis, acute;
    /// U+03AA with an acute folds to U+03CA with it), and the volume holds
    /// the two spellings as one name (the eleventh review's mutant
    /// `apfs-no-nfc-after-fold`). NTFS keeps them apart: two units against
    /// one.
    #[test]
    fn apfs_composes_again_after_the_fold() {
        let (a, b) = ("\u{390}", "\u{3aa}\u{301}");
        assert_eq!(volume_key(Volume::Apfs, a), volume_key(Volume::Apfs, b));
        assert_eq!(
            volume_key(Volume::HfsPlus, a),
            volume_key(Volume::HfsPlus, b)
        );
        assert_ne!(volume_key(Volume::Ntfs, a), volume_key(Volume::Ntfs, b));
    }

    /// A copy of an engine's copy is a copy of the original (one marker,
    /// the ninth review's finding 5), also without an extension, whose
    /// marker's time holds the dots a plain split would take (the tenth
    /// review's mutant `no-strip-in-copy-of`).
    #[test]
    fn a_copy_of_a_copy_is_a_copy_of_the_original() {
        let first = "f (conflict Desk, 2026-11-25 14.03.35)";
        let second = "f (conflict Desk, 2026-11-25 14.03.56)";
        assert!(is_conflict_copy_of(second, first, "Desk"));
        assert!(is_conflict_copy_of(second, "f", "Desk"));
        assert_eq!(without_conflict_markers(first), "f");
        assert_eq!(
            without_conflict_markers("f (conflict Desk, 2026-11-25 14.03.35).txt"),
            "f.txt"
        );
    }

    #[test]
    fn hearth_rules_follow_the_table() {
        assert_eq!(hearth_refuses("a\u{301}"), Some(HearthRefusal::NotNfc));
        assert_eq!(hearth_refuses(""), Some(HearthRefusal::Empty));
        assert_eq!(hearth_refuses(".."), Some(HearthRefusal::Dot));
        assert_eq!(
            hearth_refuses(&"x".repeat(251)),
            Some(HearthRefusal::TooLong)
        );
        assert_eq!(hearth_refuses(&"x".repeat(250)), None);
        assert_eq!(hearth_refuses("a\\b"), Some(HearthRefusal::Separator));
        assert_eq!(hearth_refuses("a\u{7F}"), Some(HearthRefusal::Control));
        assert_eq!(hearth_refuses("   "), Some(HearthRefusal::Blank));
        assert_eq!(hearth_refuses(".HTaccess"), Some(HearthRefusal::Reserved));
        // Accepted as sent (sync-api 13, "Everything else").
        for ok in [
            "CON", "a:b", "trail. ", " lead", "-x", ".hidden", "\u{200B}",
        ] {
            assert_eq!(hearth_refuses(ok), None, "{ok:?}");
        }
    }

    #[test]
    fn windows_rules() {
        let v = Volume::Ntfs;
        assert_eq!(
            device_refuses(v, "a:b"),
            Some(DeviceRefusal::WindowsCharacter)
        );
        assert_eq!(
            device_refuses(v, "a."),
            Some(DeviceRefusal::WindowsTrailing)
        );
        assert_eq!(
            device_refuses(v, "a "),
            Some(DeviceRefusal::WindowsTrailing)
        );
        assert_eq!(
            device_refuses(v, "con.txt"),
            Some(DeviceRefusal::WindowsReserved)
        );
        assert_eq!(
            device_refuses(v, "COM\u{B9}"),
            Some(DeviceRefusal::WindowsReserved)
        );
        assert_eq!(device_refuses(v, "COM10"), None);
        assert_eq!(device_refuses(v, "CONSOLE"), None);
        assert_eq!(device_refuses(Volume::Ext4, "a:b"), None);
        assert_eq!(
            device_refuses(Volume::Ext4, &"é".repeat(128)),
            Some(DeviceRefusal::TooLong)
        );
        assert_eq!(device_refuses(Volume::Apfs, &"é".repeat(128)), None);
    }

    #[test]
    fn keys() {
        assert_eq!(
            name_key(Volume::Apfs, "Report.PDF"),
            name_key(Volume::Apfs, "report.pdf")
        );
        assert_ne!(
            name_key(Volume::Ext4, "Report.pdf"),
            name_key(Volume::Ext4, "report.pdf")
        );
        assert_eq!(
            name_key(Volume::Ext4, "e\u{301}"),
            name_key(Volume::Ext4, "\u{E9}")
        );
        assert_eq!(
            name_key(Volume::Ntfs, "\u{3A3}"),
            name_key(Volume::Ntfs, "\u{3C2}")
        );
        // Turkish dotted capital I has no simple fold.
        assert_ne!(
            name_key(Volume::Ntfs, "\u{130}"),
            name_key(Volume::Ntfs, "i")
        );
    }

    #[test]
    fn conflict_names_round_trip() {
        let stamp = Stamp::local(1_795_615_402_000_000, 3600);
        assert_eq!(stamp.text(), "2026-11-25 15.03.22");
        let name = conflict_name("Budget.xlsx", "Daniels-Laptop", stamp, 1, 250);
        assert_eq!(
            name,
            "Budget (conflict Daniels-Laptop, 2026-11-25 15.03.22).xlsx"
        );
        let parsed = parse_conflict_name(&name).expect("parses");
        assert_eq!(
            (parsed.stem.as_str(), parsed.ext.as_str(), parsed.n),
            ("Budget", ".xlsx", 1)
        );
        let second = conflict_name("Budget.xlsx", "Daniels-Laptop", stamp, 2, 250);
        assert!(second.ends_with(" 2).xlsx"));
        assert_eq!(parse_conflict_name(&second).map(|p| p.n), Some(2));
        let long = conflict_name(&format!("{}.txt", "a".repeat(240)), "D", stamp, 1, 250);
        assert_eq!(long.len(), 250);
        assert!(long.ends_with(").txt"));
        assert!(is_conflict_copy_of(
            &long,
            &format!("{}.txt", "a".repeat(240)),
            "D"
        ));
        assert_eq!(parse_conflict_name("plain.txt"), None);
    }

    #[test]
    fn device_label_is_cleaned_and_cut() {
        assert_eq!(conflict_device_label("My:PC|"), "MyPC");
        assert_eq!(conflict_device_label(&"x".repeat(40)).len(), 30);
        assert_eq!(conflict_device_label("Laptop. "), "Laptop");
        assert_eq!(conflict_device_label("  Lap"), "Lap");
        assert_eq!(conflict_device_label("::"), "device");
        assert_eq!(conflict_device_label("Cafe\u{301}"), "Caf\u{E9}");
        assert_eq!(
            conflict_device_label(&"\u{E9}".repeat(31)).chars().count(),
            30
        );
    }

    /// R7: one Unicode version, changed on purpose only. Raising the
    /// compiler changes it: update this, docs/decisions.md, and tell the
    /// core (its database's name keys migrate).
    #[test]
    fn unicode_version_is_the_named_one() {
        assert_eq!(UNICODE_VERSION, (18, 0, 0));
        // NFC's tables come from the normalisation crate: the same version.
        assert_eq!(unicode_normalization::UNICODE_VERSION, UNICODE_VERSION);
        // And case folding from that version's own file.
        let (a, b, c) = UNICODE_VERSION;
        assert!(
            CASE_FOLDING.starts_with(&format!("# CaseFolding-{a}.{b}.{c}.txt\n")),
            "data/CaseFolding-*.txt is not the pinned version's"
        );
    }

    /// Finding 16 of the model's review: R7 names "the mappings of status
    /// C and S in CaseFolding.txt". Every such line of the file is the
    /// fold `name_key` applies, every T and F line is not used, and the
    /// characters the hand-made table lacked fold as the file says.
    #[test]
    fn r7_case_folding_is_every_c_and_s_line_of_the_file() {
        let (mut c_and_s, mut others) = (0, 0);
        for line in CASE_FOLDING.lines() {
            let data = line.split('#').next().unwrap_or("");
            let fields: Vec<&str> = data.split(';').map(str::trim).collect();
            let [code, status, mapping, ..] = fields.as_slice() else {
                continue;
            };
            let from = char::from_u32(u32::from_str_radix(code, 16).expect("hex")).expect("char");
            match *status {
                "C" | "S" => {
                    c_and_s += 1;
                    let to = char::from_u32(u32::from_str_radix(mapping, 16).expect("one code"))
                        .expect("char");
                    assert_eq!(simple_fold(from), to, "{line}");
                }
                "T" | "F" => others += 1,
                other => panic!("unknown status {other:?} in {line}"),
            }
        }
        assert_eq!(c_and_s, simple_folding().len());
        assert!(c_and_s > 1500 && others > 100, "{c_and_s} {others}");
        for (a, b) in [
            ('\u{B5}', '\u{3BC}'),
            ('\u{1C80}', '\u{432}'),
            ('\u{1C88}', '\u{A64B}'),
            ('\u{FB05}', '\u{FB06}'),
            ('\u{1E9E}', '\u{DF}'),
            ('\u{3C2}', '\u{3C3}'),
            ('\u{212A}', 'k'),
        ] {
            assert_eq!(
                name_key(Volume::Ntfs, &a.to_string()),
                name_key(Volume::Ntfs, &b.to_string()),
                "{a:?} {b:?}"
            );
        }
        // Full folding is not applied: sharp s stays itself.
        assert_ne!(
            name_key(Volume::Ntfs, "\u{DF}"),
            name_key(Volume::Ntfs, "ss")
        );
    }

    /// Note 38 of the model's review (contract-questions M20): a copy's
    /// name fits Hearth's limit also when the extension and the marker
    /// alone would pass it; the extension is cut last, the marker never.
    #[test]
    fn m20_a_conflict_name_always_fits() {
        let stamp = Stamp::local(0, 0);
        let name = format!("a.{}", "x".repeat(240));
        let copy = conflict_name(&name, "Lap", stamp, 1, HEARTH_NAME_BYTES_MAX);
        assert!(copy.len() <= HEARTH_NAME_BYTES_MAX, "{}", copy.len());
        assert!(copy.starts_with(" (conflict Lap, 1970-01-01 00.00.00).x"));
        assert!(hearth_refuses(&copy).is_none());
        let parsed = parse_conflict_name(&copy).expect("parses");
        assert_eq!(parsed.stem, "");
        // A long label alone still fits by the stem.
        let label = "\u{1F600}".repeat(30);
        let other = conflict_name(&format!("{}.txt", "b".repeat(200)), &label, stamp, 1, 250);
        assert!(other.len() <= 250 && other.ends_with(").txt"));
    }

    /// R53, point 2: the transient name of a swap reads back, and is not
    /// a conflict copy's name.
    #[test]
    fn r53_swap_names_round_trip() {
        let stamp = Stamp::local(1_795_615_402_000_000, 0);
        let name = swap_name("Photos", "Daniels-Laptop", stamp, 1, 250);
        assert_eq!(name, "Photos (swap Daniels-Laptop, 2026-11-25 14.03.22)");
        assert!(parse_swap_name(&name).is_some());
        assert!(parse_conflict_name(&name).is_none());
        assert_eq!(
            parse_swap_name(&swap_name("a.txt", "D", stamp, 2, 250)).map(|p| (p.n, p.ext)),
            Some((2, ".txt".into()))
        );
    }

    #[test]
    fn default_ignores() {
        for (name, root, folder) in [
            ("~$Budget.xlsx", false, false),
            (".~lock.a.odt#", false, false),
            ("x.tmp", false, false),
            (".DS_Store", false, false),
            ("Thumbs.db", false, false),
            ("desktop.ini", false, false),
            ("a.hearthtmp", false, false),
            (".hearthsync", true, true),
            ("lost+found", true, true),
        ] {
            assert!(is_ignored(name, root, folder), "{name}");
        }
        for (name, root, folder) in [
            ("thumbs.db", false, false),
            ("x.TMP", false, false),
            (".hearthsync", false, true),
            (".hearthsync", true, false),
            ("lost+found", false, true),
            ("tmp", false, false),
            (".~lock.a.odt", false, false),
        ] {
            assert!(!is_ignored(name, root, folder), "{name}");
        }
    }

    #[test]
    fn dates() {
        assert_eq!(Stamp::local(0, 0).text(), "1970-01-01 00.00.00");
        assert_eq!(Stamp::local(-1_000_000, 0).text(), "1969-12-31 23.59.59");
        assert_eq!(
            Stamp::local(951_782_400_000_000, 0).text(),
            "2000-02-29 00.00.00"
        );
    }
}
