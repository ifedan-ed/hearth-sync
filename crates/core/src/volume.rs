//! What the sync root's volume does, measured rather than assumed
//! (docs/sync.md 3.8: "The engine probes the sync root's volume at set-up
//! ... and stores the answers; it re-probes at every start and stops with
//! a clear message if they changed").
//!
//! Three parts, each with one job:
//!
//! - `VolumeFacts`: the answers of one volume to a fixed list of
//!   questions, every one measured or marked as not measured with the
//!   reason, never a default.
//! - `probe`: the questions themselves, asked through `ProbeDisk`, a small
//!   interface on a scratch folder. The host's file-system crate
//!   (hearth-sync-fs) answers it on the real disk; the test kit's fake disk
//!   answers it in memory. The questions are pure code over the interface:
//!   this crate still makes no system call.
//! - `Volume`: the facts and the `VolumeRules` built from them by the one
//!   function `VolumeRules::from_facts`, which refuses a volume the rules
//!   cannot describe. The engine is given a `Volume` (`Config::volume`)
//!   and reads its rules; it stores the facts' record with the root and
//!   compares it at every start (`engine::startup`).
//!
//! Invariants:
//!
//! - A `Volume` exists only through `Volume::from_facts`: the rules the
//!   engine reads are always the ones built from the facts it stores.
//! - `VolumeFacts::record` begins with the question set's version
//!   (`QUESTIONS`) and names every fact on its own line, in a fixed
//!   order, with values written as text that holds no tab and no line end
//!   (names as code points): two records are compared line by line, and a
//!   changed line names the fact that changed.
//! - A fact that varies by chance from one probe to the next is never
//!   recorded with its chance part: number reuse is "seen" or "not seen in
//!   N tries" with N fixed, so a volume answers the same record at every
//!   start.

use std::fmt;
use std::ops::Deref;

use unicode_normalization::{is_nfc, is_nfd};

use crate::fs::Meta;
use crate::names::{CaseRule, TEMP_SUFFIX, VolumeRules};

/// One measured answer, or why it was not measured. There is no third
/// form: a fact is never assumed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fact<T> {
    /// What the volume answered.
    Measured(T),
    /// The question could not be asked on this volume or through this
    /// layer, with the reason (for the record and the person).
    NotMeasured(String),
}

/// The form in which a listing hands back a name that was made in one
/// Unicode form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListedForm {
    /// The bytes it was made with (ext4, APFS, NTFS).
    AsGiven,
    /// Composed (NFC), though it was made otherwise.
    Composed,
    /// Decomposed (NFD), though it was made otherwise (HFS+).
    Decomposed,
    /// Something else, as code points.
    Other(String),
}

/// What a volume does with one name it is asked to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameAnswer {
    /// Made, and listed under exactly that name.
    Kept,
    /// Refused (too long, a character it does not take).
    Refused,
    /// Made, but listed under another name (Windows drops a trailing dot
    /// or space on NTFS), as code points.
    StoredAs(String),
}

/// The answers to names of four lengths, around the 255 limit most volumes
/// have, in bytes or in UTF-16 units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameLengths {
    /// 255 ASCII letters: 255 bytes, 255 units.
    pub ascii_255: NameAnswer,
    /// 256 ASCII letters.
    pub ascii_256: NameAnswer,
    /// 128 times `é` (composed): 256 bytes, 128 units.
    pub two_byte_128: NameAnswer,
    /// 255 times `é`: 510 bytes, 255 units.
    pub two_byte_255: NameAnswer,
}

/// What became of an item's birth time when its modification time was
/// set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BirthMove {
    /// It stayed.
    Unchanged,
    /// It moved to the time that was set (APFS, for a time set before it).
    ToTheTimeSet,
    /// It moved somewhere else.
    Elsewhere,
}

/// Whether and how a volume keeps the time an item was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Births {
    /// No item has one (ext2, ext4 with 128-byte inodes, many network
    /// volumes).
    NotKept,
    /// Every item has one.
    Kept {
        /// Unchanged by a rename and by a write into the file.
        through_rename_and_write: bool,
        /// After a modification time set a day before it.
        earlier_mtime: BirthMove,
        /// After a modification time set an hour after it.
        later_mtime: BirthMove,
    },
}

/// Whether a volume hands a freed file number to the next new item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reuse {
    /// An item deleted and made again at once got the number it had.
    Seen,
    /// Not in this many tries for a file and as many for a folder. Never
    /// read as "never".
    NotSeen {
        /// The tries of each kind.
        tries: u32,
    },
}

/// What a volume does with file numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    /// A file and a folder keep their numbers through a rename.
    pub stable_through_rename: bool,
    /// Whether a freed number came back.
    pub reuse: Reuse,
}

/// The answers of one volume to the probe's questions. Every field is a
/// `Fact`: measured, or not measured with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeFacts {
    /// `a` finds `A`.
    pub ascii_case_one_name: Fact<bool>,
    /// `é` finds `É`.
    pub accented_case_one_name: Fact<bool>,
    /// A composed `é` finds a decomposed `e` with its accent.
    pub forms_one_name: Fact<bool>,
    /// The Angstrom sign (U+212B) finds a composed `Å` (U+00C5).
    pub angstrom_one_name: Fact<bool>,
    /// The long s (`ſ`, U+017F) finds `s`: true where case is folded by
    /// Unicode's folding (APFS), false where by an upper-case table that
    /// maps nothing outside ASCII into it (NTFS) and where case is kept.
    pub long_s_one_name: Fact<bool>,
    /// `ß` finds `ss`: true where case is folded fully, a letter to
    /// several (APFS), false where one unit maps to one (NTFS) and where
    /// case is kept. With `long_s_one_name` it tells the volume's
    /// `names::CaseRule`.
    pub sharp_s_one_name: Fact<bool>,
    /// How a listing hands back a name made composed.
    pub listed_composed: Fact<ListedForm>,
    /// How a listing hands back a name made decomposed.
    pub listed_decomposed: Fact<ListedForm>,
    /// A name ending in a dot.
    pub trailing_dot: Fact<NameAnswer>,
    /// A name ending in a space.
    pub trailing_space: Fact<NameAnswer>,
    /// A name holding each character Windows refuses (`WINDOWS_CHARACTERS`),
    /// in that order.
    pub windows_characters: Fact<Vec<(char, NameAnswer)>>,
    /// Names around the 255 limit.
    pub name_lengths: Fact<NameLengths>,
    /// 255 times `一` (U+4E00): 765 bytes, 255 UTF-16 units, none of which
    /// decomposes. With `name_lengths` it tells the unit of the limit
    /// apart: bytes refuse it, UTF-16 units and decomposed units keep it,
    /// and only decomposed units refuse 128 `é` while keeping it (HFS+).
    /// A fact of its own, not a field of `name_lengths`, so a record of the
    /// earlier question set compares the facts both hold.
    pub three_byte_255: Fact<NameAnswer>,
    /// Birth times.
    pub births: Fact<Births>,
    /// File numbers.
    pub numbers: Fact<Numbers>,
    /// The grain of a stored modification time, in nanoseconds: a time
    /// set is read back cut to it (1 on ext4 and APFS, 100 on NTFS, a
    /// second on ext2).
    pub time_grain_ns: Fact<u64>,
    /// A rename that refuses a taken name is available (`Fs::rename_noreplace`).
    pub rename_noreplace: Fact<bool>,
    /// An atomic swap of two items is available (`Fs::exchange`).
    pub exchange: Fact<bool>,
}

/// The characters Windows refuses in a name and a control character, in
/// the order `VolumeFacts::windows_characters` holds them. `/` and NUL are
/// not here: no volume takes them, and `/` is a separator everywhere.
pub const WINDOWS_CHARACTERS: [char; 9] = ['<', '>', ':', '"', '\\', '|', '?', '*', '\u{1}'];

/// How many times an item is deleted and made again to see a number
/// handed out again (`Reuse`): for a file, then for a folder.
pub const REUSE_TRIES: u32 = 4;

/// The version of the probe's question set, the first line of every
/// record (`VolumeFacts::record`). Raised whenever a question is added,
/// removed or asked differently, so a record of another set is compared
/// on the facts both hold only (`VolumeFacts::changes_from`).
pub const QUESTIONS: u32 = 3;

/// The name of the record's line that holds `QUESTIONS`.
const QUESTIONS_LINE: &str = "questions";

/// One fact whose recorded value changed since the facts were stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactChange {
    /// The fact's name in the record.
    pub fact: String,
    /// Its value as stored ("(none)" when the stored record lacks it).
    pub was: String,
    /// Its value now ("(none)" when this record lacks it).
    pub now: String,
}

impl fmt::Display for FactChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: was {}, now {}", self.fact, self.was, self.now)
    }
}

/// What a host tells the person when the engine stops for a changed
/// volume (`PauseReason::VolumeChanged`): what changed, the two ways on,
/// and what setting the folder up again costs.
#[must_use]
pub fn changed_message(changes: &[FactChange]) -> String {
    let list: Vec<String> = changes.iter().map(ToString::to_string).collect();
    format!(
        "The sync folder's disk answers differently from the disk it was set up on, so \
         nothing is synced: {}. Move the folder back to its disk, or set it up again on this \
         one: sync then treats it as a new disk, forgets what it knew of the old one (each \
         file's last synced state among it), and compares every file with Hearth afresh, \
         keeping both versions where they differ.",
        list.join("; ")
    )
}

/// A name's code points, `U+00E9 U+0074`: how names are written in the
/// record and in messages, so no byte of a name can break a line.
fn code_points(name: &str) -> String {
    name.chars()
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

impl fmt::Display for ListedForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ListedForm::AsGiven => write!(f, "as given"),
            ListedForm::Composed => write!(f, "composed"),
            ListedForm::Decomposed => write!(f, "decomposed"),
            ListedForm::Other(cp) => write!(f, "other ({cp})"),
        }
    }
}

impl fmt::Display for NameAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NameAnswer::Kept => write!(f, "kept"),
            NameAnswer::Refused => write!(f, "refused"),
            NameAnswer::StoredAs(cp) => write!(f, "stored as {cp}"),
        }
    }
}

impl fmt::Display for BirthMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BirthMove::Unchanged => "unchanged",
            BirthMove::ToTheTimeSet => "moved to the time set",
            BirthMove::Elsewhere => "moved elsewhere",
        })
    }
}

impl fmt::Display for Births {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Births::NotKept => write!(f, "not kept"),
            Births::Kept {
                through_rename_and_write,
                earlier_mtime,
                later_mtime,
            } => write!(
                f,
                "kept; unchanged by a rename and a write: {}; a modification time set before \
                 it: {earlier_mtime}; one set after it: {later_mtime}",
                yes_no(*through_rename_and_write)
            ),
        }
    }
}

impl fmt::Display for Numbers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "stable through a rename: {}; a freed number handed out again: {}",
            yes_no(self.stable_through_rename),
            match self.reuse {
                Reuse::Seen => String::from("seen"),
                Reuse::NotSeen { tries } => format!("not seen in {tries} tries"),
            }
        )
    }
}

impl<T> Fact<T> {
    /// The fact's value in the record: `D` writes a measured value.
    fn written(&self, value: impl Fn(&T) -> String) -> String {
        match self {
            Fact::Measured(v) => value(v),
            Fact::NotMeasured(why) => format!("not measured: {why}"),
        }
    }
}

impl VolumeFacts {
    /// Every fact as (name, value), in the record's order: the one list
    /// `record` and `changes_from` are made of.
    fn lines(&self) -> Vec<(&'static str, String)> {
        let shown = |v: &dyn fmt::Display| v.to_string();
        vec![
            (
                "ascii_case_one_name",
                self.ascii_case_one_name.written(|b| yes_no(*b).into()),
            ),
            (
                "accented_case_one_name",
                self.accented_case_one_name.written(|b| yes_no(*b).into()),
            ),
            (
                "forms_one_name",
                self.forms_one_name.written(|b| yes_no(*b).into()),
            ),
            (
                "angstrom_one_name",
                self.angstrom_one_name.written(|b| yes_no(*b).into()),
            ),
            (
                "long_s_one_name",
                self.long_s_one_name.written(|b| yes_no(*b).into()),
            ),
            (
                "sharp_s_one_name",
                self.sharp_s_one_name.written(|b| yes_no(*b).into()),
            ),
            (
                "listed_composed",
                self.listed_composed.written(|v| shown(v)),
            ),
            (
                "listed_decomposed",
                self.listed_decomposed.written(|v| shown(v)),
            ),
            ("trailing_dot", self.trailing_dot.written(|v| shown(v))),
            ("trailing_space", self.trailing_space.written(|v| shown(v))),
            (
                "windows_characters",
                self.windows_characters.written(|all| {
                    all.iter()
                        .map(|(c, a)| format!("{} {a}", code_points(&c.to_string())))
                        .collect::<Vec<_>>()
                        .join(", ")
                }),
            ),
            (
                "name_lengths",
                self.name_lengths.written(|l| {
                    format!(
                        "255 ASCII {}, 256 ASCII {}, 128 two-byte {}, 255 two-byte {}",
                        l.ascii_255, l.ascii_256, l.two_byte_128, l.two_byte_255
                    )
                }),
            ),
            ("three_byte_255", self.three_byte_255.written(|v| shown(v))),
            ("births", self.births.written(|v| shown(v))),
            ("numbers", self.numbers.written(|v| shown(v))),
            (
                "time_grain_ns",
                self.time_grain_ns.written(ToString::to_string),
            ),
            (
                "rename_noreplace",
                self.rename_noreplace
                    .written(|b| if *b { "available" } else { "not available" }.into()),
            ),
            (
                "exchange",
                self.exchange
                    .written(|b| if *b { "available" } else { "not available" }.into()),
            ),
        ]
    }

    /// The facts as the store keeps them with the root
    /// (`store::MetaKey::VolumeFacts`): one line per fact, its name, a tab,
    /// its value. Also what a host shows when it reports a volume.
    #[must_use]
    pub fn record(&self) -> String {
        std::iter::once((QUESTIONS_LINE, QUESTIONS.to_string()))
            .chain(self.lines())
            .map(|(name, value)| format!("{name}\t{value}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The facts whose values differ from a stored record, in the record's
    /// order. Empty when the volume answers as it did.
    ///
    /// A record of the same question set (`QUESTIONS`) must hold exactly
    /// these facts: one it lacks, or holds and this one does not, is a
    /// change too. A record of another question set (an older engine's
    /// probe) is compared on the facts both hold only: a question added
    /// since is new knowledge, not a change of the volume, and never
    /// stops a start; the engine then stores the new record.
    #[must_use]
    pub fn changes_from(&self, stored: &str) -> Vec<FactChange> {
        let none = || String::from("(none)");
        let mut was: Vec<(String, String)> = stored
            .lines()
            .map(|l| match l.split_once('\t') {
                Some((k, v)) => (k.to_owned(), v.to_owned()),
                None => (l.to_owned(), String::new()),
            })
            .collect();
        let same_questions = match was.iter().position(|(k, _)| k == QUESTIONS_LINE) {
            Some(i) => was.remove(i).1 == QUESTIONS.to_string(),
            None => false,
        };
        let mut out = Vec::new();
        for (name, now) in self.lines() {
            let before = was
                .iter()
                .position(|(k, _)| k == name)
                .map(|i| was.remove(i).1);
            if before.is_none() && !same_questions {
                continue;
            }
            if before.as_ref() != Some(&now) {
                out.push(FactChange {
                    fact: name.to_owned(),
                    was: before.unwrap_or_else(none),
                    now,
                });
            }
        }
        if same_questions {
            for (fact, value) in was {
                out.push(FactChange {
                    fact,
                    was: value,
                    now: none(),
                });
            }
        }
        out
    }
}

/// Why the engine cannot sync on a volume: a fact its rules cannot
/// describe, named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    /// The fact's name in the record.
    pub fact: &'static str,
    /// What it answered and why the engine cannot work with that.
    pub why: String,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.fact, self.why)
    }
}

impl std::error::Error for Unsupported {}

/// The measured value of a fact the rules need, or `Unsupported` naming it.
fn needed<'a, T>(fact: &'static str, f: &'a Fact<T>) -> Result<&'a T, Unsupported> {
    match f {
        Fact::Measured(v) => Ok(v),
        Fact::NotMeasured(why) => Err(Unsupported {
            fact,
            why: format!("not measured ({why}), and the engine's rules need it"),
        }),
    }
}

impl VolumeRules {
    /// The rules of a volume, built from its measured facts: the one way
    /// the engine's rules come to be (docs/core-design.md, "The volume
    /// probe").
    ///
    /// Each rule is read from the facts as follows; where the answers
    /// contradict the engine's assumptions, the volume is refused, naming
    /// the fact, instead of being given a rule that would be wrong for it.
    ///
    /// - `case`: `a` finds `A`. The accented pair must answer the same:
    ///   the engine folds every letter or none. Where case is folded, the
    ///   long s and `ß` tell how: both one name with `s` and `ss`, Unicode's
    ///   full folding (`CaseRule::Folded`, APFS); both two, an upper-case
    ///   table (`CaseRule::Upcase`, NTFS); where case is kept, both must be
    ///   two. Any other answer is a rule the engine does not know.
    /// - `forms_distinct`: a composed name does not find its decomposed
    ///   form. The Angstrom pair must answer the same.
    /// - `windows_names`: any of the trailing dot, the trailing space and
    ///   the Windows characters is not kept as given. Where only some are
    ///   refused, the rule refuses all of them, and the device names
    ///   (`CON`, `LPT1`), which no probe makes (on Windows a name such as
    ///   `CON` opens the console device): a name the volume could hold is
    ///   then listed instead of synced, and nothing is lost.
    /// - `max_name_bytes` / `max_name_utf16` / `max_name_nfd_utf16`: 255
    ///   ASCII kept and 256 refused; then 128 two-byte letters refused and
    ///   255 three-byte ones refused means 255 bytes; the two-byte ones
    ///   refused and the three-byte ones kept, 255 UTF-16 units of the
    ///   decomposed form (`é` decomposes to two units; HFS+); all kept,
    ///   255 UTF-16 units. Any other answer is a limit the engine knows no
    ///   rule for.
    ///
    /// Read by no rule, but refused where they break the engine's
    /// assumptions (docs/core-design.md, "A folder's identity"): a birth
    /// time moved by a rename, a write or a later modification time, or
    /// moved elsewhere than to an earlier one set; a file number changed by
    /// a rename; a rename that refuses a taken name, or an atomic swap,
    /// measured as not available. The same facts not measured are no
    /// refusal: no rule reads them, and the call is the layer's to make.
    ///
    /// # Errors
    ///
    /// `Unsupported`, naming the first fact the engine cannot work with.
    pub fn from_facts(f: &VolumeFacts) -> Result<VolumeRules, Unsupported> {
        let (case, forms_one) = case_and_forms(f)?;
        let dot = needed("trailing_dot", &f.trailing_dot)?;
        let space = needed("trailing_space", &f.trailing_space)?;
        let chars = needed("windows_characters", &f.windows_characters)?;
        let windows_names = *dot != NameAnswer::Kept
            || *space != NameAnswer::Kept
            || chars.iter().any(|(_, a)| *a != NameAnswer::Kept);
        let (max_name_bytes, max_name_utf16, max_name_nfd_utf16) = name_limit(
            needed("name_lengths", &f.name_lengths)?,
            needed("three_byte_255", &f.three_byte_255)?,
        )?;
        if let Fact::Measured(Births::Kept {
            through_rename_and_write,
            earlier_mtime,
            later_mtime,
        }) = f.births
        {
            let fine = through_rename_and_write
                && later_mtime == BirthMove::Unchanged
                && earlier_mtime != BirthMove::Elsewhere;
            if !fine {
                return Err(Unsupported {
                    fact: "births",
                    why: format!(
                        "{}: the engine knows an item by a birth time that never moves, or \
                         moves only back to a modification time set before it",
                        f.births.written(ToString::to_string)
                    ),
                });
            }
        }
        if let Fact::Measured(n) = f.numbers
            && !n.stable_through_rename
        {
            return Err(Unsupported {
                fact: "numbers",
                why: "a rename changed an item's number: the engine follows a moved item by it"
                    .into(),
            });
        }
        for (fact, call) in [
            ("rename_noreplace", &f.rename_noreplace),
            ("exchange", &f.exchange),
        ] {
            if *call == Fact::Measured(false) {
                return Err(Unsupported {
                    fact,
                    why: "not available on this volume, and the engine never replaces a file \
                          without it"
                        .into(),
                });
            }
        }
        Ok(VolumeRules {
            case,
            windows_names,
            max_name_bytes,
            max_name_utf16,
            max_name_nfd_utf16,
            forms_distinct: !forms_one,
        })
    }
}

/// How the volume compares case and Unicode forms
/// (`VolumeRules::from_facts`): its `CaseRule`, and whether two forms of a
/// name are one name.
fn case_and_forms(f: &VolumeFacts) -> Result<(CaseRule, bool), Unsupported> {
    let case = *needed("ascii_case_one_name", &f.ascii_case_one_name)?;
    let accented = *needed("accented_case_one_name", &f.accented_case_one_name)?;
    if accented != case {
        return Err(Unsupported {
            fact: "accented_case_one_name",
            why: format!(
                "ASCII case is {} one name, accented case {}: the engine folds every \
                     letter's case or none",
                if case { "" } else { "not" },
                if accented { "is" } else { "is not" }
            ),
        });
    }
    let forms_one = *needed("forms_one_name", &f.forms_one_name)?;
    let angstrom_one = *needed("angstrom_one_name", &f.angstrom_one_name)?;
    // HFS+ (Mac OS Extended) answers so: forms one name, but U+2000 to
    // U+2FFF left undecomposed (Apple's TN1150). Refused at set-up with
    // that said, until a real HFS+ disk is measured (the lead's ruling
    // of 2026-12-05 on the eighth review's N2; docs/decisions.md).
    if forms_one && !angstrom_one {
        return Err(Unsupported {
            fact: "angstrom_one_name",
            why: "the disk answers as HFS+ (Mac OS Extended) does: a composed and a \
                      decomposed name are one, the Angstrom sign and a composed A with its \
                      ring are two. Sync does not support HFS+ yet: use a disk formatted \
                      APFS, or another disk"
                .into(),
        });
    }
    if angstrom_one != forms_one {
        return Err(Unsupported {
            fact: "angstrom_one_name",
            why: format!(
                "the Angstrom sign and a composed A with its ring are {} one name, while a \
                     composed and a decomposed name are {}: the engine knows no rule for that",
                if angstrom_one { "" } else { "not" },
                if forms_one { "one" } else { "two" }
            ),
        });
    }
    let long_s = *needed("long_s_one_name", &f.long_s_one_name)?;
    let sharp_s = *needed("sharp_s_one_name", &f.sharp_s_one_name)?;
    let case = match (case, long_s, sharp_s) {
        (false, false, false) => CaseRule::Sensitive,
        (true, false, false) => CaseRule::Upcase,
        (true, true, true) => CaseRule::Folded,
        _ => {
            return Err(Unsupported {
                fact: if long_s == sharp_s {
                    "ascii_case_one_name"
                } else {
                    "sharp_s_one_name"
                },
                why: format!(
                    "case is {} one name, the long s and s {}, sharp s and ss {}: the \
                         engine knows case kept, an upper-case table, and Unicode's full \
                         folding, and this is none of them",
                    if case { "" } else { "not" },
                    if long_s { "one" } else { "two" },
                    if sharp_s { "one" } else { "two" },
                ),
            });
        }
    };
    Ok((case, forms_one))
}

/// The name length limit the four lengths show (`VolumeRules::from_facts`).
fn name_limit(l: &NameLengths, cjk: &NameAnswer) -> Result<NameLimit, Unsupported> {
    let kept = |a: &NameAnswer| *a == NameAnswer::Kept;
    let refused = |a: &NameAnswer| *a == NameAnswer::Refused;
    let two_byte_refused = refused(&l.two_byte_128) && refused(&l.two_byte_255);
    let limit = if !kept(&l.ascii_255) || !refused(&l.ascii_256) {
        None
    } else if two_byte_refused && refused(cjk) {
        // 256 bytes refused, 765 bytes refused: bytes.
        Some((Some(255), None, None))
    } else if two_byte_refused && kept(cjk) {
        // 255 units kept where they do not decompose, 256 refused where
        // they do: units of the decomposed form (HFS+).
        Some((None, None, Some(255)))
    } else if kept(&l.two_byte_128) && kept(&l.two_byte_255) && kept(cjk) {
        Some((None, Some(255), None))
    } else {
        None
    };
    limit.ok_or_else(|| Unsupported {
        fact: "name_lengths",
        why: format!(
            "255 ASCII {}, 256 ASCII {}, 128 two-byte {}, 255 two-byte {}, 255 three-byte {cjk}: \
             neither 255 bytes, 255 UTF-16 units nor 255 UTF-16 units decomposed, the three limits \
             the engine knows",
            l.ascii_255, l.ascii_256, l.two_byte_128, l.two_byte_255
        ),
    })
}

/// A name limit: in bytes, in UTF-16 units, or in UTF-16 units of the
/// decomposed form (`VolumeRules`).
type NameLimit = (Option<usize>, Option<usize>, Option<usize>);

/// A sync root's volume as the engine is given it: the facts the host
/// measured and the rules built from them. Made only by `from_facts`, so
/// the rules are always the facts' own. Reads as its `VolumeRules`
/// (`Deref`): the engine's every question about names asks the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    facts: VolumeFacts,
    rules: VolumeRules,
}

impl Volume {
    /// The volume of these facts.
    ///
    /// # Errors
    ///
    /// `Unsupported` when the engine cannot sync on such a volume
    /// (`VolumeRules::from_facts`).
    pub fn from_facts(facts: VolumeFacts) -> Result<Volume, Unsupported> {
        let rules = VolumeRules::from_facts(&facts)?;
        Ok(Volume { facts, rules })
    }

    /// The facts it was built from.
    #[must_use]
    pub fn facts(&self) -> &VolumeFacts {
        &self.facts
    }

    /// The rules built from them.
    #[must_use]
    pub fn rules(&self) -> &VolumeRules {
        &self.rules
    }
}

// Reading a `Volume` as its rules keeps every question about a name
// (`name_key`, `hold_refusal`, the planner's) as it was written against
// `VolumeRules`; the facts are read only where the engine stores and
// compares them.
impl Deref for Volume {
    type Target = VolumeRules;

    fn deref(&self) -> &VolumeRules {
        &self.rules
    }
}

// ---------------------------------------------------------------------
// The questions.
// ---------------------------------------------------------------------

/// The name of the probe's scratch folder, made in the folder the host
/// probes (the sync root) and removed after: one of the engine's own
/// names (it ends `.hearthtmp`), so sync never reads or sends it, and one
/// a probe killed midway leaves for the next probe to recognise and remove.
pub const SCRATCH_NAME: &str = ".volume-probe.hearthtmp";

const _: () = assert!(SCRATCH_NAME.len() > TEMP_SUFFIX.len());

/// A failure of the disk the probe could not take as an answer (no right
/// to make the scratch folder, a disk that fails, an answer that
/// contradicts itself), in words. The probe stops: a volume half measured
/// is not measured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeError(pub String);

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProbeError {}

/// What making a name came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    /// A new item was made.
    Created,
    /// Something already answers to that name.
    Exists,
    /// The volume refused the name itself (too long, a character it does
    /// not take).
    Refused,
}

/// What a rename that refuses a taken name, or a swap, came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Done.
    Done,
    /// Refused because the target is taken.
    Taken,
    /// The volume does not offer the call.
    NotAvailable,
    /// This layer cannot ask it safely, with the reason.
    NotAsked(String),
}

/// The calls the probe asks its questions through: a scratch folder of
/// the volume, empty when the probe begins, every name a plain name in it.
/// The real disk's (hearth-sync-fs) and the test kit's fake disk's answer
/// the same questions, so a test can hold one to the other.
///
/// Every call answers `ProbeError` for a failure that is no answer to the
/// question; the probe then stops.
pub trait ProbeDisk {
    /// Makes an empty file under `name`, refusing a taken name.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn make_file(&mut self, name: &str) -> Result<Made, ProbeError>;
    /// Makes an empty folder under `name`, refusing a taken name.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn make_folder(&mut self, name: &str) -> Result<Made, ProbeError>;
    /// The names in the scratch folder, as the volume hands them back.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn list(&mut self) -> Result<Vec<String>, ProbeError>;
    /// What the volume reports of the item at `name`, or none.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn look(&mut self, name: &str) -> Result<Option<Meta>, ProbeError>;
    /// Writes a few bytes at the end of the file at `name`.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn append(&mut self, name: &str) -> Result<(), ProbeError>;
    /// Renames, the target being free.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), ProbeError>;
    /// Renames, refusing a taken target, through the call the engine's
    /// `Fs::rename_noreplace` is to use.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn rename_noreplace(&mut self, from: &str, to: &str) -> Result<Moved, ProbeError>;
    /// Swaps two items, through the call the engine's `Fs::exchange` is
    /// to use.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn exchange(&mut self, a: &str, b: &str) -> Result<Moved, ProbeError>;
    /// Sets the modification time of the item at `name`.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn set_mtime(&mut self, name: &str, ns: i64) -> Result<(), ProbeError>;
    /// Removes the file or empty folder at `name`.
    ///
    /// # Errors
    ///
    /// `ProbeError` for a failure that is no answer.
    fn remove(&mut self, name: &str) -> Result<(), ProbeError>;
}

/// Asks a volume every question, through a scratch folder of it.
///
/// Cost: a fixed number of calls, all in the scratch folder (about 130 on
/// a volume that hands no number out again; fewer on one that does), and
/// no wait: the probe never needs the volume's clock to step.
///
/// # Errors
///
/// `ProbeError` when the disk fails or contradicts itself.
pub fn probe(disk: &mut impl ProbeDisk) -> Result<VolumeFacts, ProbeError> {
    let ascii_case_one_name = Fact::Measured(one_name(disk, "case-a", "CASE-A")?);
    let accented_case_one_name = Fact::Measured(one_name(disk, "case-\u{e9}", "case-\u{c9}")?);
    let forms_one_name = Fact::Measured(one_name(disk, "form-\u{e9}", "form-e\u{301}")?);
    let angstrom_one_name = Fact::Measured(one_name(disk, "sign-\u{212b}", "sign-\u{c5}")?);
    let long_s_one_name = Fact::Measured(one_name(disk, "fold-\u{17f}", "fold-s")?);
    let sharp_s_one_name = Fact::Measured(one_name(disk, "fold-\u{df}", "fold-ss")?);
    let listed_composed = Fact::Measured(listed_form(disk, "listed-c-\u{e9}")?);
    let listed_decomposed = Fact::Measured(listed_form(disk, "listed-d-e\u{301}")?);
    let trailing_dot = Fact::Measured(name_answer(disk, "dot.")?);
    let trailing_space = Fact::Measured(name_answer(disk, "space ")?);
    let mut chars = Vec::new();
    for c in WINDOWS_CHARACTERS {
        chars.push((c, name_answer(disk, &format!("w{c}w"))?));
    }
    let windows_characters = Fact::Measured(chars);
    let name_lengths = Fact::Measured(NameLengths {
        ascii_255: name_answer(disk, &"a".repeat(255))?,
        ascii_256: name_answer(disk, &"a".repeat(256))?,
        two_byte_128: name_answer(disk, &"\u{e9}".repeat(128))?,
        two_byte_255: name_answer(disk, &"\u{e9}".repeat(255))?,
    });
    let three_byte_255 = Fact::Measured(name_answer(disk, &"\u{4e00}".repeat(255))?);
    let (births, stable) = births_and_renames(disk)?;
    let numbers = Fact::Measured(Numbers {
        stable_through_rename: stable,
        reuse: reuse(disk)?,
    });
    Ok(VolumeFacts {
        ascii_case_one_name,
        accented_case_one_name,
        forms_one_name,
        angstrom_one_name,
        long_s_one_name,
        sharp_s_one_name,
        listed_composed,
        listed_decomposed,
        trailing_dot,
        trailing_space,
        windows_characters,
        name_lengths,
        three_byte_255,
        births: Fact::Measured(births),
        numbers,
        time_grain_ns: time_grain(disk)?,
        rename_noreplace: rename_noreplace(disk)?,
        exchange: exchange(disk)?,
    })
}

/// The item at a name the probe just made: it must be there.
fn looked(disk: &mut impl ProbeDisk, name: &str) -> Result<Meta, ProbeError> {
    disk.look(name)?.ok_or_else(|| {
        ProbeError(format!(
            "the item just made at {} is not there",
            code_points(name)
        ))
    })
}

/// A name the probe makes, which the volume must take.
fn make(disk: &mut impl ProbeDisk, name: &str, folder: bool) -> Result<(), ProbeError> {
    let made = if folder {
        disk.make_folder(name)?
    } else {
        disk.make_file(name)?
    };
    if made == Made::Created {
        Ok(())
    } else {
        Err(ProbeError(format!(
            "making {} in the empty scratch folder answered {made:?}",
            code_points(name)
        )))
    }
}

/// Whether two spellings are one name: the first is made, the second made
/// with a taken name refused; "one" if it is refused as taken, or made and
/// found to be the first item. Both are removed after.
fn one_name(disk: &mut impl ProbeDisk, first: &str, second: &str) -> Result<bool, ProbeError> {
    make(disk, first, false)?;
    let one = match disk.make_file(second)? {
        Made::Exists => true,
        Made::Created => {
            let a = looked(disk, first)?.file_id;
            let b = looked(disk, second)?.file_id;
            disk.remove(second)?;
            a == b
        }
        Made::Refused => {
            return Err(ProbeError(format!(
                "the volume took {} but refused {}",
                code_points(first),
                code_points(second)
            )));
        }
    };
    disk.remove(first)?;
    Ok(one)
}

/// How a listing hands back a name made in one form.
fn listed_form(disk: &mut impl ProbeDisk, name: &str) -> Result<ListedForm, ProbeError> {
    make(disk, name, false)?;
    let nfc: String = unicode_normalization::UnicodeNormalization::nfc(name).collect();
    let stored = disk
        .list()?
        .into_iter()
        .find(|n| unicode_normalization::UnicodeNormalization::nfc(n.as_str()).eq(nfc.chars()))
        .ok_or_else(|| {
            ProbeError(format!(
                "{} was made but no listed name is it in any form",
                code_points(name)
            ))
        })?;
    disk.remove(&stored)?;
    Ok(if stored == name {
        ListedForm::AsGiven
    } else if is_nfc(&stored) {
        ListedForm::Composed
    } else if is_nfd(&stored) {
        ListedForm::Decomposed
    } else {
        ListedForm::Other(code_points(&stored))
    })
}

/// What the volume does with one name: kept, refused, or listed under
/// another. Whatever was made is removed.
fn name_answer(disk: &mut impl ProbeDisk, name: &str) -> Result<NameAnswer, ProbeError> {
    let before = disk.list()?;
    match disk.make_file(name)? {
        Made::Refused => return Ok(NameAnswer::Refused),
        Made::Exists => {
            return Err(ProbeError(format!(
                "{} is taken in the scratch folder",
                code_points(name)
            )));
        }
        Made::Created => {}
    }
    let new: Vec<String> = disk
        .list()?
        .into_iter()
        .filter(|n| !before.contains(n))
        .collect();
    match new.as_slice() {
        [one] => {
            disk.remove(one)?;
            Ok(if one == name {
                NameAnswer::Kept
            } else {
                NameAnswer::StoredAs(code_points(one))
            })
        }
        _ => Err(ProbeError(format!(
            "making {} added {} names to the listing",
            code_points(name),
            new.len()
        ))),
    }
}

/// Birth times (reported, and what renames, writes and set modification
/// times do to them) and whether numbers survive a rename: one file and
/// one folder, each renamed, the file written into, then each given a
/// modification time an hour after its birth and one a day before it.
fn births_and_renames(disk: &mut impl ProbeDisk) -> Result<(Births, bool), ProbeError> {
    const HOUR_NS: i64 = 3_600_000_000_000;
    const DAY_NS: i64 = 24 * HOUR_NS;
    let mut answers = Vec::new();
    let mut stable = true;
    for (made, renamed, folder) in [
        ("birth-f", "birth-f2", false),
        ("birth-d", "birth-d2", true),
    ] {
        make(disk, made, folder)?;
        let first = looked(disk, made)?;
        disk.rename(made, renamed)?;
        if !folder {
            disk.append(renamed)?;
        }
        let after = looked(disk, renamed)?;
        stable &= after.file_id == first.file_id;
        let answer = match first.birth_ns {
            None if after.birth_ns.is_none() => Births::NotKept,
            None => {
                return Err(ProbeError(
                    "an item had no birth time when made and one after a rename".into(),
                ));
            }
            Some(born) => {
                let through = after.birth_ns == Some(born);
                let mut moved = |to: i64| -> Result<BirthMove, ProbeError> {
                    let before = looked(disk, renamed)?.birth_ns;
                    disk.set_mtime(renamed, to)?;
                    let now = looked(disk, renamed)?.birth_ns;
                    Ok(if now == before {
                        BirthMove::Unchanged
                    } else if now == Some(to) {
                        BirthMove::ToTheTimeSet
                    } else {
                        BirthMove::Elsewhere
                    })
                };
                let later = moved(born + HOUR_NS)?;
                let earlier = moved(born - DAY_NS)?;
                Births::Kept {
                    through_rename_and_write: through,
                    earlier_mtime: earlier,
                    later_mtime: later,
                }
            }
        };
        disk.remove(renamed)?;
        answers.push(answer);
    }
    let births = if answers[0] == answers[1] {
        answers[0]
    } else {
        // A file and a folder that answer differently: recorded as the
        // file's with the moves the two disagree on as `Elsewhere`, which
        // `from_facts` refuses (no rule of the engine tells them apart).
        match (answers[0], answers[1]) {
            (Births::Kept { .. }, Births::Kept { .. }) => Births::Kept {
                through_rename_and_write: false,
                earlier_mtime: BirthMove::Elsewhere,
                later_mtime: BirthMove::Elsewhere,
            },
            _ => {
                return Err(ProbeError(
                    "a file has a birth time and a folder has none, or the reverse".into(),
                ));
            }
        }
    };
    Ok((births, stable))
}

/// Whether a freed number comes back: a file, then a folder, deleted and
/// made again at once, `REUSE_TRIES` times each, stopping at the first
/// number seen again.
fn reuse(disk: &mut impl ProbeDisk) -> Result<Reuse, ProbeError> {
    for folder in [false, true] {
        let name = if folder { "reuse-d" } else { "reuse-f" };
        for _ in 0..REUSE_TRIES {
            make(disk, name, folder)?;
            let was = looked(disk, name)?.file_id;
            disk.remove(name)?;
            make(disk, name, folder)?;
            let is = looked(disk, name)?.file_id;
            disk.remove(name)?;
            if is == was {
                return Ok(Reuse::Seen);
            }
        }
    }
    Ok(Reuse::NotSeen { tries: REUSE_TRIES })
}

/// The grain of a stored modification time: a time with every digit of
/// its nanoseconds set, on an odd second, is set and read back; the grain
/// is the smallest of the usual ones that cuts it to what was read.
fn time_grain(disk: &mut impl ProbeDisk) -> Result<Fact<u64>, ProbeError> {
    /// 2023-11-14, an odd second, and 987,654,321 nanoseconds.
    const SET: i64 = 1_700_000_001_987_654_321;
    const GRAINS: [i64; 7] = [
        1,
        100,
        1_000,
        1_000_000,
        10_000_000,
        1_000_000_000,
        2_000_000_000,
    ];
    make(disk, "grain", false)?;
    disk.set_mtime("grain", SET)?;
    let read = looked(disk, "grain")?.mtime_ns;
    disk.remove("grain")?;
    Ok(
        match GRAINS
            .into_iter()
            .find(|g| SET - SET.rem_euclid(*g) == read)
        {
            Some(g) => Fact::Measured(g.unsigned_abs()),
            None => Fact::NotMeasured(format!(
                "{SET} was set and {read} read back: no grain of 1 ns to 2 s cuts one to the other"
            )),
        },
    )
}

/// Whether the rename that refuses a taken name works: refused onto a
/// taken name with nothing moved, done onto a free one.
fn rename_noreplace(disk: &mut impl ProbeDisk) -> Result<Fact<bool>, ProbeError> {
    make(disk, "nr-a", false)?;
    make(disk, "nr-b", false)?;
    let a = looked(disk, "nr-a")?.file_id;
    let answer = match disk.rename_noreplace("nr-a", "nr-b")? {
        Moved::Taken => {
            let left = disk.look("nr-a")?.map(|m| m.file_id) == Some(a);
            let free = disk.rename_noreplace("nr-a", "nr-c")?;
            let moved = disk.look("nr-c")?.map(|m| m.file_id) == Some(a);
            Fact::Measured(left && free == Moved::Done && moved)
        }
        // Done onto a taken name: the call replaced, which is no refusal.
        Moved::Done | Moved::NotAvailable => Fact::Measured(false),
        Moved::NotAsked(why) => Fact::NotMeasured(why),
    };
    for name in ["nr-a", "nr-b", "nr-c"] {
        if disk.look(name)?.is_some() {
            disk.remove(name)?;
        }
    }
    Ok(answer)
}

/// Whether the atomic swap works: after it, each name holds the other's
/// item.
fn exchange(disk: &mut impl ProbeDisk) -> Result<Fact<bool>, ProbeError> {
    make(disk, "ex-a", false)?;
    make(disk, "ex-b", false)?;
    let a = looked(disk, "ex-a")?.file_id;
    let b = looked(disk, "ex-b")?.file_id;
    let answer = match disk.exchange("ex-a", "ex-b")? {
        Moved::Done => Fact::Measured(
            disk.look("ex-a")?.map(|m| m.file_id) == Some(b)
                && disk.look("ex-b")?.map(|m| m.file_id) == Some(a),
        ),
        Moved::Taken | Moved::NotAvailable => Fact::Measured(false),
        Moved::NotAsked(why) => Fact::NotMeasured(why),
    };
    disk.remove("ex-a")?;
    disk.remove("ex-b")?;
    Ok(answer)
}

// ---------------------------------------------------------------------
// What each file system is expected to answer, from the measurements on
// real disks (crates/fs/tests/real_disk_probe.rs holds each to it). The
// facts not yet measured there are marked in docs/core-design.md.
// ---------------------------------------------------------------------

/// The facts every probe of a volume these functions describe shares.
pub mod expected {
    use super::{
        BirthMove, Births, Fact, ListedForm, NameAnswer, NameLengths, Numbers, REUSE_TRIES, Reuse,
        VolumeFacts, WINDOWS_CHARACTERS,
    };

    /// Every Windows character answered the same way.
    fn all_characters(a: &NameAnswer) -> Fact<Vec<(char, NameAnswer)>> {
        Fact::Measured(WINDOWS_CHARACTERS.iter().map(|c| (*c, a.clone())).collect())
    }

    /// A volume with POSIX names: every name kept as given, case and form
    /// as told, 255 bytes, both renames there.
    fn posix(one_name: bool, births: Births, reuse: Reuse, grain: u64) -> VolumeFacts {
        VolumeFacts {
            ascii_case_one_name: Fact::Measured(one_name),
            accented_case_one_name: Fact::Measured(one_name),
            forms_one_name: Fact::Measured(one_name),
            angstrom_one_name: Fact::Measured(one_name),
            long_s_one_name: Fact::Measured(one_name),
            sharp_s_one_name: Fact::Measured(one_name),
            listed_composed: Fact::Measured(ListedForm::AsGiven),
            listed_decomposed: Fact::Measured(ListedForm::AsGiven),
            trailing_dot: Fact::Measured(NameAnswer::Kept),
            trailing_space: Fact::Measured(NameAnswer::Kept),
            windows_characters: all_characters(&NameAnswer::Kept),
            name_lengths: Fact::Measured(NameLengths {
                ascii_255: NameAnswer::Kept,
                ascii_256: NameAnswer::Refused,
                two_byte_128: NameAnswer::Refused,
                two_byte_255: NameAnswer::Refused,
            }),
            three_byte_255: Fact::Measured(NameAnswer::Refused),
            births: Fact::Measured(births),
            numbers: Fact::Measured(Numbers {
                stable_through_rename: true,
                reuse,
            }),
            time_grain_ns: Fact::Measured(grain),
            rename_noreplace: Fact::Measured(true),
            exchange: Fact::Measured(true),
        }
    }

    /// Births as ext4 and NTFS keep them: never moved.
    const STEADY_BIRTHS: Births = Births::Kept {
        through_rename_and_write: true,
        earlier_mtime: BirthMove::Unchanged,
        later_mtime: BirthMove::Unchanged,
    };

    /// ext4 (with the 256-byte inodes `mkfs.ext4` makes): names as bytes,
    /// births kept, numbers handed out again, nanosecond times.
    #[must_use]
    pub fn ext4() -> VolumeFacts {
        posix(false, STEADY_BIRTHS, Reuse::Seen, 1)
    }

    /// btrfs: as ext4, but a freed number was not seen handed out again
    /// (measured on a build machine's disk, 2026-12-06: the record of
    /// `real_disk_probe` there, "a freed number handed out again: not seen
    /// in 4 tries"; btrfs gives object ids in rising order).
    #[must_use]
    pub fn btrfs() -> VolumeFacts {
        posix(
            false,
            STEADY_BIRTHS,
            Reuse::NotSeen { tries: REUSE_TRIES },
            1,
        )
    }

    /// An ext2 volume with 128-byte inodes (`mkfs.ext2 -I 128`), the
    /// volume without birth times the tests use: as ext4, with no birth
    /// times and times in whole seconds.
    #[must_use]
    pub fn ext2_without_births() -> VolumeFacts {
        posix(false, Births::NotKept, Reuse::Seen, 1_000_000_000)
    }

    /// APFS as macOS formats it by default: case and form are one name,
    /// case by Unicode's full folding (GitHub run 47503601807: `ß`, `ẞ`
    /// and `ss` one name, the long s one with `s`), names kept as given, a birth time pulled back by a modification
    /// time set before it, numbers never seen again.
    #[must_use]
    pub fn apfs() -> VolumeFacts {
        let mut f = posix(
            true,
            Births::Kept {
                through_rename_and_write: true,
                earlier_mtime: BirthMove::ToTheTimeSet,
                later_mtime: BirthMove::Unchanged,
            },
            Reuse::NotSeen { tries: REUSE_TRIES },
            1,
        );
        f.name_lengths = Fact::Measured(NameLengths {
            ascii_255: NameAnswer::Kept,
            ascii_256: NameAnswer::Refused,
            two_byte_128: NameAnswer::Kept,
            two_byte_255: NameAnswer::Kept,
        });
        f.three_byte_255 = Fact::Measured(NameAnswer::Kept);
        f
    }

    /// HFS+ (Mac OS Extended, case-insensitive as formatted by default):
    /// case and form are one name, names listed decomposed, 255 UTF-16
    /// units of the decomposed form (Apple's TN1150), and the characters
    /// U+2000 to U+2FFF left undecomposed, so the Angstrom sign (U+212B)
    /// and a composed `Å` are two names while a composed and a decomposed
    /// `é` are one. Not measured on a real disk here (no HFS+ volume on the
    /// test machines); the answers follow the format's documentation, and
    /// its case answers are APFS's, unasked (the Angstrom answer refuses
    /// the volume before they are read).
    #[must_use]
    pub fn hfs_plus() -> VolumeFacts {
        let mut f = apfs();
        f.angstrom_one_name = Fact::Measured(false);
        f.listed_composed = Fact::Measured(ListedForm::Decomposed);
        f.listed_decomposed = Fact::Measured(ListedForm::Decomposed);
        f.name_lengths = Fact::Measured(NameLengths {
            ascii_255: NameAnswer::Kept,
            ascii_256: NameAnswer::Refused,
            two_byte_128: NameAnswer::Refused,
            two_byte_255: NameAnswer::Refused,
        });
        f.three_byte_255 = Fact::Measured(NameAnswer::Kept);
        f
    }

    /// NTFS through Windows' own path rules (the standard library's
    /// calls: `CreateFileW` with `CREATE_NEW` for a name, `MoveFileExW`
    /// for a rename), as measured on two drives (GitHub run 47488572474):
    /// case is one name, ASCII and accented; Unicode forms are two names;
    /// a trailing dot or space is dropped; every Windows character is
    /// refused, `:` too (the open the probe makes, the one a Windows layer
    /// built on the standard library makes, does not create a stream for
    /// `w:w`; the real-disk scene `a_colon_in_a_name_on_windows` prints
    /// the system's answer); 255 UTF-16 units; times in 100 ns; numbers
    /// never seen again. The swap is not measured: no Windows layer has
    /// chosen its call yet.
    #[must_use]
    pub fn ntfs() -> VolumeFacts {
        VolumeFacts {
            ascii_case_one_name: Fact::Measured(true),
            accented_case_one_name: Fact::Measured(true),
            forms_one_name: Fact::Measured(false),
            angstrom_one_name: Fact::Measured(false),
            long_s_one_name: Fact::Measured(false),
            sharp_s_one_name: Fact::Measured(false),
            listed_composed: Fact::Measured(ListedForm::AsGiven),
            listed_decomposed: Fact::Measured(ListedForm::AsGiven),
            trailing_dot: Fact::Measured(NameAnswer::StoredAs("U+0064 U+006F U+0074".into())),
            trailing_space: Fact::Measured(NameAnswer::StoredAs(
                "U+0073 U+0070 U+0061 U+0063 U+0065".into(),
            )),
            windows_characters: all_characters(&NameAnswer::Refused),
            name_lengths: Fact::Measured(NameLengths {
                ascii_255: NameAnswer::Kept,
                ascii_256: NameAnswer::Refused,
                two_byte_128: NameAnswer::Kept,
                two_byte_255: NameAnswer::Kept,
            }),
            three_byte_255: Fact::Measured(NameAnswer::Kept),
            births: Fact::Measured(STEADY_BIRTHS),
            numbers: Fact::Measured(Numbers {
                stable_through_rename: true,
                reuse: Reuse::NotSeen { tries: REUSE_TRIES },
            }),
            time_grain_ns: Fact::Measured(100),
            rename_noreplace: Fact::Measured(true),
            exchange: Fact::NotMeasured(super::WINDOWS_EXCHANGE_NOT_ASKED.into()),
        }
    }
}

/// Why the Windows layer does not ask the swap (`expected::ntfs`, and the
/// real disk's `ProbeDisk::exchange` there).
pub const WINDOWS_EXCHANGE_NOT_ASKED: &str = "Windows has no atomic swap of two names, and no layer of this engine has chosen the call \
     that stands for it yet";

#[cfg(test)]
mod tests;
