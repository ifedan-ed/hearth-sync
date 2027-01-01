//! A small disk in memory, enough for the core's own tests: folders,
//! files with inodes, times that move on every change, case-insensitive
//! volumes, atomic exchange, one injectable failure, and the one part of
//! power loss the engine's renames and removals depend on: an engine's
//! rename or exchange is durable only once both folders it changed are
//! flushed (the one an entry left and the one it entered; review
//! 2026-11-29 findings 2 and 14), its removal of a file only once the
//! folder it left is flushed, and `power_cut` undoes the ones that are not
//! (the strictest reading of what the systems promise, so that every
//! flush the engine makes is one a test needs). It also has folders
//! that stand for another volume mounted inside the root. The simulator's disk (hearth-sync-sim) is the
//! full one, with every kind of power loss and per-OS behaviour.

use std::collections::{BTreeMap, BTreeSet};

use crate::fs::{DirEntry, EntryKind, Fs, FsError, FsResult, Meta};
use crate::guarantees::DiskFile;
use crate::ids::{FileId, Hash};
use crate::names::{LocalName, LocalPath, NameKey, VolumeRules, name_key};

#[derive(Clone, Debug)]
enum Content {
    File(Vec<u8>),
    Dir(BTreeMap<Vec<u8>, u128>),
    Link(String),
}

/// A change of the engine's to a folder not yet durable, because a folder
/// that commits it was not flushed since. A power cut undoes it.
#[derive(Clone, Debug)]
enum Unflushed {
    /// A rename, committed once both folders are flushed (`from_dir` and
    /// `to_dir`, one folder for a rename within it): the cut puts the
    /// item back at the name it left.
    Rename {
        item: u128,
        from_dir: u128,
        from_name: Vec<u8>,
        to_dir: u128,
        to_name: Vec<u8>,
    },
    /// An exchange of the items at two names, committed once both folders
    /// are flushed: the cut gives each name its item back (finding 2: a
    /// replace recorded as swapped while its swap could still be undone).
    Exchange {
        a_dir: u128,
        a_name: Vec<u8>,
        a_item: u128,
        b_dir: u128,
        b_name: Vec<u8>,
        b_item: u128,
    },
    /// A file's removal (`remove_temp`) or an empty folder's
    /// (`remove_empty_dir`), committed with the folder it left: the cut puts
    /// it back at its name (E29, and the E28 family for folders).
    Unlink {
        item: u128,
        dir: u128,
        name: Vec<u8>,
    },
    /// A folder made (`mkdir`), committed with the folder it is in: the
    /// cut takes it away again, with whatever was put in it (E33).
    Made {
        item: u128,
        dir: u128,
        name: Vec<u8>,
    },
}

/// A change not yet durable, with the folders whose flush it still waits
/// for: it is durable once none is left.
#[derive(Clone, Debug)]
struct Pending {
    change: Unflushed,
    waits_for: Vec<u128>,
}

impl Unflushed {
    /// The folders whose flushes make this change durable.
    fn committed_by(&self) -> Vec<u128> {
        let mut dirs = match self {
            Unflushed::Rename {
                from_dir, to_dir, ..
            } => vec![*from_dir, *to_dir],
            Unflushed::Exchange { a_dir, b_dir, .. } => vec![*a_dir, *b_dir],
            Unflushed::Unlink { dir, .. } | Unflushed::Made { dir, .. } => vec![*dir],
        };
        dirs.dedup();
        dirs
    }

    /// The change, waiting for each of its folders' flushes.
    fn pending(self) -> Pending {
        Pending {
            waits_for: self.committed_by(),
            change: self,
        }
    }
}

#[derive(Clone, Debug)]
struct Inode {
    content: Content,
    mtime_ns: i64,
    ctime_ns: i64,
    exec: bool,
    /// When it was made: set once, at creation (a reused number gets a
    /// new one, `mkdir_reusing_id`).
    birth_ns: i64,
}

/// How a case-insensitive fake volume compares two names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameCompare {
    /// As APFS compares, by the kit's own reading of it (`apfs_fold`, not
    /// the engine's key): the decomposed name, each character by Unicode's
    /// full case folding, so two Unicode forms of one name are one name,
    /// and `ß`, `ẞ` and `ss` are one (measured on APFS, 2026-12-05).
    Folded,
    /// By code points, each character put through an upper-case table one
    /// to one, with no normalisation, as NTFS and FAT compare (docs/sync.md
    /// 3.8: "different code points are different names"). The Angstrom
    /// sign and a composed `A` with its ring stand side by side here, as
    /// they do on NTFS (measured on two drives, 2026-12-05). What `new`
    /// makes for a volume with Windows' rules; set `Key` on one to build a
    /// volume that holds one form (none of the measured systems with
    /// Windows' rules does).
    ///
    /// The upper-case table is the one Windows 7 writes when it formats
    /// a volume (`windows_7_upcase`), not the engine's key: no letter
    /// outside ASCII is upper-cased into it, and none beyond the Basic
    /// Multilingual Plane, as measured on two NTFS drives (2026-12-05).
    CodePoints,
}

/// Something the person does on the fake disk (`FakeFs::person_acts_at`).
pub type PersonsAct = fn(&mut FakeFs);

/// The person's move in the moment between the engine's last look and its
/// rename (`FakeFs::at_rename`).
#[derive(Clone, Debug)]
pub struct AtRename {
    /// The item whose rename by the engine this waits for.
    pub of: LocalPath,
    /// What the person moves right before it, from and to.
    pub carried: (LocalPath, LocalPath),
    /// The call that then fails once after it (`FakeFs::fail_call`).
    pub then_fails: Option<(&'static str, FsError)>,
}

/// The fake disk.
// Each switch is one way a real disk differs from another (it reports
// birth times or not, change times or not, ...), set alone by the tests
// that need it: they are not states of one machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct FakeFs {
    inodes: BTreeMap<u128, Inode>,
    /// The bytes of every file reachable from the root, kept at every
    /// change of a file's content and of what a folder holds (`link`,
    /// `unlink_name`, `set_file`): the answer of `used_bytes`, which free
    /// space is measured from at every write.
    used: u64,
    root: u128,
    root_present: bool,
    next: u128,
    tick: i64,
    rules: VolumeRules,
    /// How a case-insensitive volume compares two names (`NameCompare`):
    /// `new` makes `CodePoints` for a volume with Windows' rules (NTFS)
    /// and the engine's own key for any other. Set it before the first file is
    /// made. A case-sensitive volume compares bytes whatever this says.
    pub names: NameCompare,
    /// The volume id it reports.
    pub volume: u64,
    /// The bytes the volume holds. Its free space is this less the bytes
    /// of the files reachable from the root, and an engine's write that
    /// would grow past it fails with `NoSpace` (the person's writes are
    /// never refused: they may fill it).
    pub capacity: u64,
    /// The next call fails with this error, once.
    pub fail_next: Option<FsError>,
    /// Every call the engine made, by name, in order (for tests that
    /// fail or crash at one exact call).
    pub calls: Vec<&'static str>,
    /// The call with this index in `calls` fails with this error, once.
    pub fail_at: Option<(usize, FsError)>,
    /// The next call of this name fails with this error, once.
    pub fail_call: Option<(&'static str, FsError)>,
    /// Every call of these names fails with its error, for as long as it
    /// is listed: a disk refusing two kinds of call at once, which one
    /// `fail_call` re-armed between steps cannot give within one step.
    pub refuse_calls: Vec<(&'static str, FsError)>,
    /// Paths the engine may not read: a listing, a look at or a read of
    /// one of them or anything below is refused `PermissionDenied`, as a
    /// system's access rules refuse it, until it is taken out again.
    pub denied: Vec<LocalPath>,
    /// Folders the engine may not list (`chmod u-r` with search left): a
    /// listing of one of them is refused `PermissionDenied`, while a look
    /// at an item in it by its name, and everything below it, still
    /// works, until it is taken out again.
    pub unlistable: Vec<LocalPath>,
    /// Folders whose entries the system will not let the engine change, as
    /// a folder without write permission (`chmod a-w`): making, renaming or
    /// removing an entry directly in one of them is refused
    /// `PermissionDenied`, and `may_write_in` answers false for it, while
    /// listing, looking at and reading still work, until it is taken out
    /// again. Only the folder itself: one below it has its own rights.
    pub read_only: Vec<LocalPath>,
    /// Paths open elsewhere in a way that blocks moving them (a Windows
    /// sharing violation): a rename or exchange of one of them, or of
    /// anything below, is refused `InUse` until it is taken out again, and
    /// so is a rename onto one of them that does not exist yet (a name
    /// another program holds, as the simulator's disk refuses it).
    /// Reads still work, as they do for a file opened for writing.
    pub in_use: Vec<LocalPath>,
    /// Paths open elsewhere in a way that blocks reading them too (a file
    /// opened without sharing, as some programs keep their data files): a
    /// read of one of them, or of anything below, is refused `InUse`, as
    /// are its renames and exchanges, until it is taken out again.
    pub locked: Vec<LocalPath>,
    /// Whether a file held open (`in_use`, `locked`) also pins every folder
    /// above it: a rename or exchange of such a folder is refused `InUse`,
    /// as NTFS refuses it with a sharing violation (a file opened without
    /// `FILE_SHARE_DELETE`). Set by `new` for a volume with Windows' rules;
    /// other systems move a folder whatever is open in it.
    pub open_files_pin_folders: bool,
    /// Whether the volume reports birth times (`Meta::birth_ns`): true,
    /// as on the usual systems; false for one that keeps none, where the
    /// engine falls back to the known-child test (3.4 rule 3).
    pub birth_times: bool,
    /// Whether the volume reports a change time: true, as Linux and macOS
    /// do; false for a disk layer that reports none (`Meta::ctime_ns` 0,
    /// as the Windows layer does), where a rename leaves no trace in a
    /// file's readings.
    pub change_times: bool,
    /// The items that are placeholders now (`set_placeholder`), or that
    /// something not synced stands over (`set_covered`), as their reader
    /// tells them.
    placeholders: BTreeMap<u128, EntryKind>,
    /// The numbers a volume that reuses them has free, lowest first; none
    /// for a volume that never gives a number twice (NTFS and APFS in
    /// practice), which is what `new` makes. `reuse_freed_ids` turns the
    /// volume into one that hands a freed number out again, as ext4 does.
    freed: Option<BTreeSet<u128>>,
    /// The engine's renames and removals whose committing folder is not
    /// flushed yet, oldest first.
    unflushed: Vec<Pending>,
    /// The files whose bytes the engine wrote and has not flushed
    /// (`sync_file`), each with the content it had at its last flush
    /// (none for a file the engine made since): what a power cut leaves
    /// of it. Only the engine's own writes through `Fs`: what a test puts
    /// on the disk as the person is taken as saved.
    unflushed_content: BTreeMap<u128, Vec<u8>>,
    /// Folders that stand for another volume mounted inside the root: a
    /// rename or an exchange between a name at or below one of them and a
    /// name outside it answers `CrossVolume`, as EXDEV does.
    pub other_volume: Vec<LocalPath>,
    /// Changes a file's bytes in place as a program that held it open
    /// would, right after the engine's call of this name succeeded (for a
    /// rename or an exchange: the item now at its target), once. The times
    /// move, as with any write. For tests of an edit that lands between
    /// the engine's look at a file and its rename to a temporary name (I2).
    pub edit_after_call: Option<(&'static str, Vec<u8>)>,
    /// What the person does just before the engine's call of this number
    /// (counted in `calls`, as `fail_at`), once: a change that lands
    /// between two calls of one step.
    pub person_acts_at: Option<(usize, PersonsAct)>,
    /// What the person does, and what the disk refuses after it, at the
    /// engine's next rename of one item, once.
    pub at_rename: Option<AtRename>,
    /// Folders whose flush (`sync_dir`) fails, for as long as they are
    /// listed: the engine is told that a power cut may still undo what it
    /// changed in them.
    pub unflushable: Vec<LocalPath>,
    /// The next read of a file at or below this path returns its first
    /// byte altered, once; the file itself keeps its bytes (a fault of
    /// the disk or its driver on the way to the engine, as the
    /// simulator's `bitrot`).
    pub bitrot_next_read_under: Option<LocalPath>,
    /// The mask the altered read's first byte is xored with (the
    /// eighteenth review: a disk that alters every read differently).
    pub bitrot_mask: u8,
    /// When set, every call is checked against the store's durability
    /// (docs/core-design.md, "The durability boundary"): a call made while
    /// a batch is not yet durable panics, unless it is a download's step on
    /// its own temporary file whose row is durable.
    pub durability: Option<crate::memstore::DurabilityWitness>,
}

impl FakeFs {
    /// An empty sync root on a volume with these rules.
    #[must_use]
    pub fn new(rules: VolumeRules) -> FakeFs {
        let mut inodes = BTreeMap::new();
        inodes.insert(
            1,
            Inode {
                content: Content::Dir(BTreeMap::new()),
                mtime_ns: 1,
                ctime_ns: 1,
                exec: false,
                birth_ns: 1,
            },
        );
        FakeFs {
            inodes,
            used: 0,
            root: 1,
            root_present: true,
            next: 2,
            tick: 1_000_000_000,
            rules,
            names: if rules.windows_names {
                NameCompare::CodePoints
            } else {
                NameCompare::Folded
            },
            volume: 7,
            capacity: 1 << 40,
            fail_next: None,
            calls: Vec::new(),
            fail_at: None,
            fail_call: None,
            refuse_calls: Vec::new(),
            denied: Vec::new(),
            unlistable: Vec::new(),
            read_only: Vec::new(),
            in_use: Vec::new(),
            locked: Vec::new(),
            open_files_pin_folders: rules.windows_names,
            birth_times: true,
            freed: None,
            change_times: true,
            placeholders: BTreeMap::new(),
            unflushed: Vec::new(),
            unflushed_content: BTreeMap::new(),
            other_volume: Vec::new(),
            edit_after_call: None,
            person_acts_at: None,
            at_rename: None,
            unflushable: Vec::new(),
            bitrot_next_read_under: None,
            bitrot_mask: 0x5a,
            durability: None,
        }
    }

    /// Applies `edit_after_call` when `call` just succeeded and moved the
    /// item now at `at`.
    fn edit_after(&mut self, call: &'static str, at: &LocalPath) {
        if self
            .edit_after_call
            .as_ref()
            .is_none_or(|(c, _)| *c != call)
        {
            return;
        }
        let Some((_, bytes)) = self.edit_after_call.take() else {
            return;
        };
        if let Ok(Some(i)) = self.resolve(at) {
            let t = self.now();
            self.set_file(i, bytes);
            let n = self.inodes.get_mut(&i).expect("resolved");
            n.mtime_ns = t;
            n.ctime_ns = t;
        }
    }

    /// Which volume a path is on, as `other_volume` says: the index of the
    /// folder it is at or below, or none for the root's own volume.
    fn volume_of(&self, path: &LocalPath) -> Option<usize> {
        self.other_volume
            .iter()
            .position(|v| path.0.starts_with(&v.0))
    }

    /// `CrossVolume` when two names are on different volumes.
    fn check_same_volume(&self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        if self.volume_of(a) == self.volume_of(b) {
            Ok(())
        } else {
            Err(FsError::CrossVolume)
        }
    }

    /// Whether a path is one of the engine's temporary places, the only
    /// paths `remove_temp` accepts:
    /// `.hearthsync/tmp/...` or a `.hearthtmp` name.
    fn is_engine_temp(path: &LocalPath) -> bool {
        let in_tmp = path.0.len() > 2
            && path.0[0].0 == crate::names::ENGINE_DIR.as_bytes()
            && path.0[1].0 == b"tmp";
        in_tmp
            || path
                .file_name()
                .is_some_and(|n| n.0.ends_with(crate::names::TEMP_SUFFIX.as_bytes()))
    }

    /// Records a change of the engine's that a power cut undoes until its
    /// folders are flushed.
    fn push_unflushed(&mut self, change: Unflushed) {
        self.unflushed.push(change.pending());
    }

    /// A folder was flushed: what waited for it no longer does, and what
    /// waits for nothing more is durable.
    fn flushed(&mut self, dir: u128) {
        for p in &mut self.unflushed {
            p.waits_for.retain(|d| *d != dir);
        }
        self.unflushed.retain(|p| !p.waits_for.is_empty());
    }

    /// A power cut: every rename or exchange of the engine whose two
    /// folders were not both flushed since is undone, and every removal of
    /// a file whose folder was not flushed since, newest first (the item goes back to
    /// the name it left, if that name is free); and every file the engine
    /// wrote into and did not flush since has the content of its last
    /// flush again (empty for one made since: the bytes never reached the
    /// platter, the worst a disk may do with them). Returns how many
    /// changes of names were undone.
    ///
    /// Its limits, which a test that leans on it should know: the names
    /// are undone all or none, never some of them; and a file loses all
    /// it was given since its flush, never a part.
    pub fn power_cut(&mut self) -> usize {
        for (i, flushed) in std::mem::take(&mut self.unflushed_content) {
            if matches!(
                self.inodes.get(&i).map(|n| &n.content),
                Some(Content::File(_))
            ) {
                self.set_file(i, flushed);
            }
        }
        let mut undone = 0;
        for p in std::mem::take(&mut self.unflushed).into_iter().rev() {
            match p.change {
                Unflushed::Exchange {
                    a_dir,
                    a_name,
                    a_item,
                    b_dir,
                    b_name,
                    b_item,
                } => {
                    if self.dir_holds(a_dir, &a_name) == Some(b_item)
                        && self.dir_holds(b_dir, &b_name) == Some(a_item)
                    {
                        self.link(a_dir, a_name, a_item);
                        self.link(b_dir, b_name, b_item);
                        undone += 1;
                    }
                }
                Unflushed::Rename {
                    item,
                    from_dir,
                    from_name,
                    to_dir,
                    to_name,
                } => {
                    let here = self.dir_holds(to_dir, &to_name) == Some(item);
                    if here && self.name_free(from_dir, &from_name) {
                        self.unlink_name(to_dir, &to_name);
                        self.link(from_dir, from_name, item);
                        undone += 1;
                    }
                }
                Unflushed::Unlink { item, dir, name } => {
                    if self.inodes.contains_key(&item) && self.name_free(dir, &name) {
                        self.link(dir, name, item);
                        undone += 1;
                    }
                }
                Unflushed::Made { item, dir, name } => {
                    if self.dir_holds(dir, &name) == Some(item) {
                        self.unlink_name(dir, &name);
                        undone += 1;
                    }
                }
            }
        }
        undone
    }

    /// The item a folder holds under this exact name, if the folder is
    /// there.
    fn dir_holds(&self, dir: u128, name: &[u8]) -> Option<u128> {
        match self.inodes.get(&dir).map(|n| &n.content) {
            Some(Content::Dir(m)) => m.get(name).copied(),
            _ => None,
        }
    }

    /// Whether a folder is there, still reachable from the root, and
    /// holds nothing under this exact name. A folder the person removed
    /// since keeps its number here and is not a place a power cut can put
    /// anything back into: a disk that kept the later removal kept the
    /// earlier change of the name too (found by E96's window stopped at
    /// every write: a file's rename out of a folder was undone into the
    /// folder the person had removed, and the file was nowhere).
    fn name_free(&self, dir: u128, name: &[u8]) -> bool {
        match self.inodes.get(&dir).map(|n| &n.content) {
            Some(Content::Dir(m)) => !m.contains_key(name) && self.reachable(dir),
            _ => false,
        }
    }

    /// Whether a folder is the root or below it.
    fn reachable(&self, dir: u128) -> bool {
        let mut stack = vec![self.root];
        while let Some(d) = stack.pop() {
            if d == dir {
                return true;
            }
            if let Some(Content::Dir(m)) = self.inodes.get(&d).map(|n| &n.content) {
                stack.extend(m.values().copied().filter(|i| {
                    matches!(
                        self.inodes.get(i).map(|n| &n.content),
                        Some(Content::Dir(_))
                    )
                }));
            }
        }
        false
    }

    fn now(&mut self) -> i64 {
        self.tick += 1_000_000;
        self.tick
    }

    fn key(&self, name: &[u8]) -> Option<NameKey> {
        name_key(&LocalName(name.to_vec()), &self.rules)
    }

    /// `NameNotHoldable` for a name the volume refuses (`refuses_name`), in
    /// the engine's calls that make or rename an item. The person's
    /// helpers (`write`, `mkdir_all`) make any name, so a test can stand
    /// for a disk another system wrote.
    fn check_name(&self, path: &LocalPath) -> FsResult<()> {
        match path.file_name() {
            Some(n) if self.refuses_name(&n.0) => Err(FsError::NameNotHoldable),
            _ => Ok(()),
        }
    }

    /// Whether this volume refuses to make an item under `name`, as its
    /// rules say a real one would: longer than its limit in bytes or in
    /// UTF-16 units, and on a volume with Windows' rules a character
    /// Windows refuses or a trailing dot or space. (The device names,
    /// `CON` and its kin, are taken: no probe asks for them, and the
    /// engine refuses them by its rules before it ever makes one.)
    fn refuses_name(&self, name: &[u8]) -> bool {
        if self.rules.max_name_bytes.is_some_and(|m| name.len() > m) {
            return true;
        }
        let Ok(text) = std::str::from_utf8(name) else {
            return false;
        };
        if self
            .rules
            .max_name_utf16
            .is_some_and(|m| text.encode_utf16().count() > m)
        {
            return true;
        }
        if self
            .rules
            .max_name_nfd_utf16
            .is_some_and(|m| crate::names::nfd_utf16_len(text) > m)
        {
            return true;
        }
        self.rules.windows_names
            && (text.ends_with('.')
                || text.ends_with(' ')
                || text.chars().any(|c| {
                    (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*')
                }))
    }

    /// What this fake volume answers to the probe's questions
    /// (`crate::volume::probe`), worked out from how it is set up: its
    /// rules, how it compares names (`names`), whether it keeps birth
    /// times (`birth_times`) and hands numbers out again
    /// (`reuse_freed_ids`). The test
    /// `kit_volumes_answer_the_probe_as_their_facts_say` (`testkit::probe`)
    /// asks the questions of the fake itself and compares.
    ///
    /// Where the fake is not the real system it stands for, it says what
    /// the fake does: no kit volume moves a birth time when a modification
    /// time is set (APFS moves it back; `touch_before_birth` makes that
    /// happen where a test wants it), and every kit volume keeps times to
    /// the nanosecond.
    #[must_use]
    pub fn facts(&self) -> crate::volume::VolumeFacts {
        use crate::volume::{
            BirthMove, Births, Fact, ListedForm, NameAnswer, NameLengths, Numbers, REUSE_TRIES,
            Reuse, VolumeFacts, WINDOWS_CHARACTERS,
        };
        let answer = |name: &str| {
            if self.refuses_name(name.as_bytes()) {
                NameAnswer::Refused
            } else {
                NameAnswer::Kept
            }
        };
        let folds = self.rules.case_insensitive();
        // Also a volume that keeps case and compares names normalised
        // (APFS formatted case-sensitive).
        let forms_one = (folds && self.names == NameCompare::Folded) || !self.rules.forms_distinct;
        VolumeFacts {
            ascii_case_one_name: Fact::Measured(folds),
            accented_case_one_name: Fact::Measured(folds),
            long_s_one_name: Fact::Measured(self.one_name("\u{17f}", "s")),
            sharp_s_one_name: Fact::Measured(self.one_name("\u{df}", "ss")),
            forms_one_name: Fact::Measured(forms_one),
            angstrom_one_name: Fact::Measured(forms_one),
            listed_composed: Fact::Measured(ListedForm::AsGiven),
            listed_decomposed: Fact::Measured(ListedForm::AsGiven),
            trailing_dot: Fact::Measured(answer("dot.")),
            trailing_space: Fact::Measured(answer("space ")),
            windows_characters: Fact::Measured(
                WINDOWS_CHARACTERS
                    .iter()
                    .map(|c| (*c, answer(&format!("w{c}w"))))
                    .collect(),
            ),
            name_lengths: Fact::Measured(NameLengths {
                ascii_255: answer(&"a".repeat(255)),
                ascii_256: answer(&"a".repeat(256)),
                two_byte_128: answer(&"\u{e9}".repeat(128)),
                two_byte_255: answer(&"\u{e9}".repeat(255)),
            }),
            three_byte_255: Fact::Measured(answer(&"\u{4e00}".repeat(255))),
            births: Fact::Measured(if self.birth_times {
                Births::Kept {
                    through_rename_and_write: true,
                    earlier_mtime: BirthMove::Unchanged,
                    later_mtime: BirthMove::Unchanged,
                }
            } else {
                Births::NotKept
            }),
            numbers: Fact::Measured(Numbers {
                stable_through_rename: true,
                reuse: if self.freed.is_some() {
                    Reuse::Seen
                } else {
                    Reuse::NotSeen { tries: REUSE_TRIES }
                },
            }),
            time_grain_ns: Fact::Measured(1),
            rename_noreplace: Fact::Measured(true),
            exchange: Fact::Measured(true),
        }
    }

    /// The bytes of every file reachable from the root (an unlinked
    /// inode holds none, as on a real volume once it is closed): the
    /// running counter, so a measure of free space costs nothing.
    #[must_use]
    pub fn used_bytes(&self) -> u64 {
        self.used
    }

    /// `used_bytes` counted by walking every file reachable from the root,
    /// for the test that the counter is kept right.
    #[must_use]
    pub fn used_bytes_walked(&self) -> u64 {
        self.subtree_bytes(self.root)
    }

    /// The bytes of the files at and below an inode.
    fn subtree_bytes(&self, top: u128) -> u64 {
        let mut used: u64 = 0;
        let mut stack = vec![top];
        while let Some(i) = stack.pop() {
            match self.inodes.get(&i).map(|n| &n.content) {
                Some(Content::File(b)) => used = used.saturating_add(b.len() as u64),
                Some(Content::Dir(m)) => stack.extend(m.values().copied()),
                _ => {}
            }
        }
        used
    }

    /// `PermissionDenied` for a path at or below one of `denied`.
    fn check_denied(&self, path: &LocalPath) -> FsResult<()> {
        if self.denied.iter().any(|d| path.0.starts_with(&d.0)) {
            return Err(FsError::PermissionDenied);
        }
        Ok(())
    }

    /// `PermissionDenied` for a change of the entry at `path` when the
    /// folder holding it is one of `read_only`.
    fn check_writable(&self, path: &LocalPath) -> FsResult<()> {
        if path.parent().is_some_and(|p| self.read_only.contains(&p)) {
            return Err(FsError::PermissionDenied);
        }
        Ok(())
    }

    /// `InUse` for a path at or below one of `in_use` or `locked`.
    fn check_in_use(&self, path: &LocalPath) -> FsResult<()> {
        if self
            .in_use
            .iter()
            .chain(&self.locked)
            .any(|d| path.0.starts_with(&d.0))
        {
            return Err(FsError::InUse);
        }
        Ok(())
    }

    /// `check_in_use` for a rename or an exchange of `path`: also refused
    /// when a file held open lies below it and open files pin their
    /// folders (`open_files_pin_folders`, NTFS).
    fn check_move_in_use(&self, path: &LocalPath) -> FsResult<()> {
        self.check_in_use(path)?;
        if self.open_files_pin_folders
            && self
                .in_use
                .iter()
                .chain(&self.locked)
                .any(|d| d.0.starts_with(&path.0))
        {
            return Err(FsError::InUse);
        }
        Ok(())
    }

    /// The durability boundary (`durability`): the call named, on these
    /// paths, `temp` its path when it may be a download's step on its
    /// temporary file, `changes` when it changes the disk, `folder` when
    /// it moves or removes a folder.
    fn check_call(
        &self,
        name: &str,
        paths: &[&LocalPath],
        temp: Option<&LocalPath>,
        changes: bool,
        folder: bool,
    ) {
        if let Some(w) = &self.durability {
            let call = crate::memstore::DiskCall {
                paths,
                temp,
                changes,
                folder,
            };
            assert!(
                w.allows_disk(&call, &|n| self.key(&n.0)),
                "the disk's `{name}` was called on {paths:?} with a batch not yet durable \
                 that it may depend on"
            );
        }
    }

    /// Whether a folder is at a path now.
    fn is_folder(&self, path: &LocalPath) -> bool {
        matches!(
            self.resolve(path),
            Ok(Some(i)) if matches!(self.inodes[&i].content, Content::Dir(_))
        )
    }

    fn check_fault(&mut self, name: &'static str) -> FsResult<()> {
        self.calls.push(name);
        if self
            .person_acts_at
            .is_some_and(|(at, _)| at + 1 == self.calls.len())
            && let Some((_, act)) = self.person_acts_at.take()
        {
            act(self);
        }
        if let Some((at, _)) = &self.fail_at
            && *at + 1 == self.calls.len()
            && let Some((_, e)) = self.fail_at.take()
        {
            return Err(e);
        }
        if self.fail_call.as_ref().is_some_and(|(n, _)| *n == name)
            && let Some((_, e)) = self.fail_call.take()
        {
            return Err(e);
        }
        if let Some((_, e)) = self.refuse_calls.iter().find(|(n, _)| *n == name) {
            return Err(e.clone());
        }
        match self.fail_next.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Whether the volume takes two names as one, as `lookup` compares.
    fn one_name(&self, a: &str, b: &str) -> bool {
        if !self.rules.case_insensitive() {
            return a == b;
        }
        match self.names {
            NameCompare::CodePoints => {
                upcase_code_points(a.as_bytes()) == upcase_code_points(b.as_bytes())
            }
            NameCompare::Folded => apfs_fold(a.as_bytes()) == apfs_fold(b.as_bytes()),
        }
    }

    /// The entry of a folder under a name, as the volume compares names.
    fn lookup(&self, dir: u128, name: &[u8]) -> Option<(Vec<u8>, u128)> {
        let Content::Dir(entries) = &self.inodes.get(&dir)?.content else {
            return None;
        };
        if let Some(i) = entries.get(name) {
            return Some((name.to_vec(), *i));
        }
        // A case-sensitive volume that keeps names as bytes (ext4): two
        // normalisations of one name are two files there. One that
        // compares names normalised with case kept (APFS formatted
        // case-sensitive) finds either form by the other.
        if !self.rules.case_insensitive() {
            if self.rules.forms_distinct {
                return None;
            }
            let asked = std::str::from_utf8(name).ok().map(crate::names::to_nfc)?;
            return entries
                .iter()
                .find(|(n, _)| {
                    std::str::from_utf8(n)
                        .ok()
                        .map(crate::names::to_nfc)
                        .as_ref()
                        == Some(&asked)
                })
                .map(|(n, i)| (n.clone(), *i));
        }
        if self.names == NameCompare::CodePoints {
            // NTFS and FAT: one upper-case table, no normalisation. A name
            // that is not UTF-8 is found by its bytes alone.
            let up = upcase_code_points(name)?;
            return entries
                .iter()
                .find(|(n, _)| upcase_code_points(n).as_ref() == Some(&up))
                .map(|(n, i)| (n.clone(), *i));
        }
        let k = apfs_fold(name)?;
        entries
            .iter()
            .find(|(n, _)| apfs_fold(n).as_ref() == Some(&k))
            .map(|(n, i)| (n.clone(), *i))
    }

    fn resolve(&self, path: &LocalPath) -> FsResult<Option<u128>> {
        if !self.root_present {
            return Err(FsError::RootUnavailable);
        }
        let mut cur = self.root;
        for c in &path.0 {
            match &self.inodes.get(&cur).map(|i| &i.content) {
                Some(Content::Dir(_)) if !self.placeholders.contains_key(&cur) => {}
                _ => return Err(FsError::NotAFolder),
            }
            match self.lookup(cur, &c.0) {
                Some((_, i)) => cur = i,
                None => return Ok(None),
            }
        }
        Ok(Some(cur))
    }

    fn parent_of(&self, path: &LocalPath) -> FsResult<(u128, Vec<u8>)> {
        let parent = path.parent().ok_or(FsError::Exists)?;
        let name = path.file_name().ok_or(FsError::Exists)?.0.clone();
        let p = self.resolve(&parent)?.ok_or(FsError::NotFound)?;
        match self.inodes.get(&p).map(|i| &i.content) {
            Some(Content::Dir(_)) => Ok((p, name)),
            _ => Err(FsError::NotAFolder),
        }
    }

    fn meta_of(&self, i: u128) -> Meta {
        let n = &self.inodes[&i];
        let (kind, size) = match &n.content {
            Content::File(b) => (EntryKind::File, b.len() as u64),
            Content::Dir(_) => (EntryKind::Folder, 0),
            Content::Link(t) => (EntryKind::Symlink(t.clone()), 0),
        };
        let (kind, size) = match self.placeholders.get(&i) {
            Some(told) => (told.clone(), 0),
            None => (kind, size),
        };
        Meta {
            kind,
            file_id: FileId {
                volume: self.volume,
                id: i,
            },
            size,
            mtime_ns: n.mtime_ns,
            ctime_ns: if self.change_times { n.ctime_ns } else { 0 },
            exec: n.exec,
            birth_ns: self.birth_times.then_some(n.birth_ns),
        }
    }

    /// Puts `item` in folder `dir` under `name`; what was there leaves.
    /// Every folder the fake changes is reachable, so the counter gains
    /// what `item` holds and loses what it replaced.
    fn link(&mut self, dir: u128, name: Vec<u8>, item: u128) {
        if let Some(old) = self.dir_mut(dir).insert(name, item) {
            self.used = self.used.saturating_sub(self.subtree_bytes(old));
        }
        self.used = self.used.saturating_add(self.subtree_bytes(item));
    }

    /// Takes `name` out of folder `dir`; the counter loses what it held.
    fn unlink_name(&mut self, dir: u128, name: &[u8]) -> Option<u128> {
        let item = self.dir_mut(dir).remove(name)?;
        self.used = self.used.saturating_sub(self.subtree_bytes(item));
        Some(item)
    }

    /// Gives the file at inode `i`, reached by a path, new bytes.
    fn set_file(&mut self, i: u128, bytes: Vec<u8>) {
        let Some(n) = self.inodes.get_mut(&i) else {
            return;
        };
        let old = match &n.content {
            Content::File(b) => b.len() as u64,
            _ => 0,
        };
        let new = bytes.len() as u64;
        n.content = Content::File(bytes);
        self.used = self.used.saturating_sub(old).saturating_add(new);
    }

    fn dir_mut(&mut self, d: u128) -> &mut BTreeMap<Vec<u8>, u128> {
        match &mut self.inodes.get_mut(&d).expect("a folder").content {
            Content::Dir(m) => m,
            _ => unreachable!("checked to be a folder"),
        }
    }

    /// An engine's removal of the item at `path`, durable only once its
    /// folder is flushed (`power_cut` brings it back before that). The
    /// item's inode is kept, so a cut can put it back whole.
    /// Unlinks one file, as `unlink(2)` does: a folder is refused, never
    /// removed with what it holds, and the folder it was in changes its
    /// time (review note 36: the fake is no kinder than a disk).
    fn unlink(&mut self, path: &LocalPath) -> FsResult<()> {
        let (p, name) = self.parent_of(path)?;
        let (real, item) = self.lookup(p, &name).ok_or(FsError::NotFound)?;
        if matches!(self.inodes[&item].content, Content::Dir(_)) {
            return Err(FsError::Io("is a folder".into()));
        }
        self.unlink_name(p, &real);
        self.touch_dir(p);
        self.push_unflushed(Unflushed::Unlink {
            item,
            dir: p,
            name: real,
        });
        Ok(())
    }

    fn touch_dir(&mut self, d: u128) {
        let t = self.now();
        if let Some(n) = self.inodes.get_mut(&d) {
            n.mtime_ns = t;
            n.ctime_ns = t;
        }
    }

    fn insert(&mut self, path: &LocalPath, content: Content) -> FsResult<u128> {
        let (p, name) = self.parent_of(path)?;
        if self.lookup(p, &name).is_some() {
            return Err(FsError::Exists);
        }
        // A volume that reuses numbers gives the lowest free one, as ext4's
        // allocator does within a group; any other a number never used.
        let i = if let Some(i) = self.freed.as_mut().and_then(BTreeSet::pop_first) {
            i
        } else {
            self.next += 1;
            self.next - 1
        };
        let t = self.now();
        self.inodes.insert(
            i,
            Inode {
                content,
                mtime_ns: t,
                ctime_ns: t,
                exec: false,
                birth_ns: t,
            },
        );
        self.link(p, name, i);
        self.touch_dir(p);
        Ok(i)
    }

    // ----- what the person does -----

    /// Writes a file in place (same inode), making folders as needed.
    ///
    /// # Panics
    ///
    /// When the path is empty, or a folder on it is a file.
    pub fn write(&mut self, parts: &[&str], bytes: &[u8]) {
        let path = LocalPath::from_strs(parts);
        self.mkdir_all(&parts[..parts.len() - 1]);
        match self.resolve(&path) {
            Ok(Some(i)) => {
                let t = self.now();
                self.set_file(i, bytes.to_vec());
                let n = self.inodes.get_mut(&i).expect("exists");
                n.mtime_ns = t;
                n.ctime_ns = t;
            }
            _ => {
                let _ = self.insert(&path, Content::File(bytes.to_vec()));
            }
        }
    }

    /// Writes content of the same size in place and puts the old
    /// modification time back, as tools that restore an mtime do (the
    /// change time still moves, which is how the scanner sees it: 3.3).
    ///
    /// # Panics
    ///
    /// When nothing is at the path, or a folder on it is a file.
    pub fn write_keeping_mtime(&mut self, parts: &[&str], bytes: &[u8]) {
        let path = LocalPath::from_strs(parts);
        if let Ok(Some(i)) = self.resolve(&path) {
            let t = self.now();
            self.set_file(i, bytes.to_vec());
            let n = self.inodes.get_mut(&i).expect("exists");
            n.ctime_ns = t;
        }
    }

    /// Sets an item's modification time to `ns_back` before its birth
    /// time, as `touch -t` or a tool that restores times does. As APFS
    /// does (measured on a real volume), the birth time moves back to
    /// that time with it; the number stays, and the change time moves.
    ///
    /// # Panics
    ///
    /// When nothing is at the path: the test that asks is wrong.
    pub fn touch_before_birth(&mut self, parts: &[&str], ns_back: i64) {
        let path = LocalPath::from_strs(parts);
        let i = self
            .resolve(&path)
            .ok()
            .flatten()
            .expect("an item at the path");
        let t = self.now();
        let n = self.inodes.get_mut(&i).expect("exists");
        n.mtime_ns = n.birth_ns - ns_back;
        n.birth_ns = n.mtime_ns;
        n.ctime_ns = t;
    }

    /// Saves as editors do: a new file renamed over the old (new inode).
    pub fn save_by_rename(&mut self, parts: &[&str], bytes: &[u8]) {
        let path = LocalPath::from_strs(parts);
        self.remove(parts);
        let _ = self.insert(&path, Content::File(bytes.to_vec()));
    }

    /// Makes folders down a path.
    pub fn mkdir_all(&mut self, parts: &[&str]) {
        for i in 1..=parts.len() {
            let p = LocalPath::from_strs(&parts[..i]);
            if let Ok(None) = self.resolve(&p) {
                let _ = self.insert(&p, Content::Dir(BTreeMap::new()));
            }
        }
    }

    /// Removes an item and everything below it.
    pub fn remove(&mut self, parts: &[&str]) {
        let path = LocalPath::from_strs(parts);
        if let Ok((p, name)) = self.parent_of(&path)
            && let Some((real, _)) = self.lookup(p, &name)
        {
            let item = self.unlink_name(p, &real);
            self.touch_dir(p);
            if let Some(item) = item {
                self.free_ids(item);
            }
        }
    }

    /// Makes the volume one that hands a freed number out again, as ext4
    /// does: from now on what the person removes (`remove`) frees its
    /// number and those below it, and the next new item, whoever makes it,
    /// takes the lowest free one, with a new birth time. Only the person's
    /// removals free numbers: an engine's removal keeps its inode until its
    /// folder is flushed, so that a power cut can put it back.
    pub fn reuse_freed_ids(&mut self) {
        self.freed.get_or_insert_with(BTreeSet::new);
    }

    /// Frees the number of a removed item and of everything below it, on
    /// a volume that reuses numbers (`reuse_freed_ids`); nothing on any
    /// other.
    fn free_ids(&mut self, item: u128) {
        if self.freed.is_none() {
            return;
        }
        let mut below = vec![item];
        let mut all = Vec::new();
        while let Some(i) = below.pop() {
            if let Some(Content::Dir(m)) = self.inodes.get(&i).map(|n| &n.content) {
                below.extend(m.values().copied());
            }
            all.push(i);
        }
        if let Some(freed) = self.freed.as_mut() {
            freed.extend(all);
        }
    }

    /// A number a test hands out itself (`mkdir_reusing_id`,
    /// `write_reusing_id`) is no longer free on a volume that reuses
    /// numbers: left among the free ones, the next new item would take it
    /// too and stand in place of the item just made.
    fn take_freed(&mut self, id: u128) {
        if let Some(freed) = self.freed.as_mut() {
            freed.remove(&id);
        }
    }

    /// Renames or moves an item (the person's own rename, durable at
    /// once: the tests' power cuts are about the engine's).
    pub fn rename(&mut self, from: &[&str], to: &[&str]) {
        self.rename_path(&LocalPath::from_strs(from), &LocalPath::from_strs(to));
    }

    /// `rename` by paths, for a name that is not valid UTF-8 or not known
    /// to the test beforehand.
    // The person's act on the fake disk, not the engine's (clippy.toml).
    #[allow(clippy::disallowed_methods)]
    pub fn rename_path(&mut self, from: &LocalPath, to: &LocalPath) {
        let pending = self.unflushed.len();
        // The person's rename, not the engine's: not held to the engine's
        // durability boundary.
        let witness = self.durability.take();
        let _ = Fs::rename_noreplace(self, from, to);
        self.durability = witness;
        self.unflushed.truncate(pending);
    }

    /// Makes an empty folder under the inode number of an item that was
    /// removed (`id`, from `file_id_at` before the removal), with a new
    /// birth time: the number reuse of ext4 and others. Panics if that
    /// number is still linked somewhere: a test that asks for it is wrong.
    ///
    /// # Panics
    ///
    /// When the number is still linked, its folder is missing or the name is
    /// taken: the test that asks is wrong.
    pub fn mkdir_reusing_id(&mut self, parts: &[&str], id: u128) {
        assert!(!self.linked(id), "inode {id} is still in use");
        let path = LocalPath::from_strs(parts);
        let (p, name) = self.parent_of(&path).expect("its folder exists");
        assert!(self.lookup(p, &name).is_none(), "the name is free");
        self.take_freed(id);
        let t = self.now();
        self.inodes.insert(
            id,
            Inode {
                content: Content::Dir(BTreeMap::new()),
                mtime_ns: t,
                ctime_ns: t,
                exec: false,
                birth_ns: t,
            },
        );
        self.link(p, name, id);
        self.touch_dir(p);
    }

    /// Makes a file at `parts` under the inode number `id` of a file that
    /// was deleted (ext4 hands numbers out again), with a new birth time:
    /// the test of the reuse half of 3.4 rule 3 for files (E67).
    ///
    /// # Panics
    ///
    /// When the number is still linked, its folder is missing or the name is
    /// taken: the test that asks is wrong.
    pub fn write_reusing_id(&mut self, parts: &[&str], id: u128, bytes: &[u8]) {
        assert!(!self.linked(id), "inode {id} is still in use");
        let path = LocalPath::from_strs(parts);
        let (p, name) = self.parent_of(&path).expect("its folder exists");
        assert!(self.lookup(p, &name).is_none(), "the name is free");
        self.take_freed(id);
        let t = self.now();
        self.inodes.insert(
            id,
            Inode {
                content: Content::File(bytes.to_vec()),
                mtime_ns: t,
                ctime_ns: t,
                exec: false,
                birth_ns: t,
            },
        );
        self.link(p, name, id);
        self.touch_dir(p);
    }

    /// The inode number of what is at a path.
    #[must_use]
    pub fn file_id_at(&self, parts: &[&str]) -> Option<u128> {
        self.resolve(&LocalPath::from_strs(parts)).ok().flatten()
    }

    /// Whether an inode number is linked in any folder.
    fn linked(&self, id: u128) -> bool {
        self.inodes.values().any(|n| match &n.content {
            Content::Dir(m) => m.values().any(|c| *c == id),
            _ => false,
        })
    }

    /// Gives the file at `from` a second name `to` (a hard link): one
    /// item, one file id, two names in the folders. The person's act, as
    /// `rename`. Used by the look before a delete on Hearth, which must
    /// judge the name asked for and not another name of the same file
    /// (the review of E89, finding 1).
    ///
    /// # Panics
    ///
    /// When `from` is no file or `to`'s folder is missing or its name
    /// taken: the test that asks is wrong.
    pub fn hard_link(&mut self, from: &[&str], to: &[&str]) {
        let id = self
            .resolve(&LocalPath::from_strs(from))
            .ok()
            .flatten()
            .expect("the file exists");
        assert!(
            matches!(
                self.inodes.get(&id).map(|n| &n.content),
                Some(Content::File(_))
            ),
            "only a file is linked"
        );
        let path = LocalPath::from_strs(to);
        let (p, name) = self.parent_of(&path).expect("its folder exists");
        assert!(self.lookup(p, &name).is_none(), "the name is free");
        self.link(p, name, id);
        self.touch_dir(p);
    }

    /// Another program turns the item into a placeholder where it stands
    /// (a cloud drive, data deduplication), or back: the same item, with
    /// its identity, times and content.
    ///
    /// # Panics
    ///
    /// When nothing is at the path.
    pub fn set_placeholder(&mut self, parts: &[&str], on: bool) {
        self.set_told_as(parts, on.then_some(EntryKind::Placeholder));
    }

    /// Something that does not sync stands over the item (a disk mounted on
    /// the folder), which is there again, unchanged, once it is taken away.
    ///
    /// # Panics
    ///
    /// When nothing is at the path: the test that asks is wrong.
    pub fn set_covered(&mut self, parts: &[&str], on: bool) {
        self.set_told_as(parts, on.then_some(EntryKind::Special));
    }

    fn set_told_as(&mut self, parts: &[&str], kind: Option<EntryKind>) {
        let i = self
            .resolve(&LocalPath::from_strs(parts))
            .ok()
            .flatten()
            .expect("the item exists");
        match kind {
            Some(kind) => self.placeholders.insert(i, kind),
            None => self.placeholders.remove(&i),
        };
    }

    /// Makes a symbolic link.
    pub fn symlink(&mut self, parts: &[&str], target: &str) {
        let _ = self.insert(&LocalPath::from_strs(parts), Content::Link(target.into()));
    }

    /// The bytes of a file, if it is one.
    #[must_use]
    pub fn read_file(&self, parts: &[&str]) -> Option<Vec<u8>> {
        let i = self.resolve(&LocalPath::from_strs(parts)).ok()??;
        match &self.inodes[&i].content {
            Content::File(b) => Some(b.clone()),
            _ => None,
        }
    }

    /// Whether something is at a path.
    #[must_use]
    pub fn exists(&self, parts: &[&str]) -> bool {
        matches!(self.resolve(&LocalPath::from_strs(parts)), Ok(Some(_)))
    }

    /// Takes the sync root away (an unplugged disk) or brings it back.
    pub fn set_root_present(&mut self, present: bool) {
        self.root_present = present;
    }

    /// Every file under the root, the engine's own places included.
    #[must_use]
    pub fn files(&self) -> Vec<DiskFile> {
        let mut out = Vec::new();
        let mut stack = vec![(self.root, LocalPath::root())];
        while let Some((i, p)) = stack.pop() {
            match &self.inodes[&i].content {
                Content::Dir(m) => {
                    for (n, c) in m {
                        stack.push((*c, p.join(&LocalName(n.clone()))));
                    }
                }
                Content::File(b) => {
                    let m = self.meta_of(i);
                    out.push(DiskFile {
                        path: p,
                        hash: Hash::of(b),
                        file_id: m.file_id,
                        size: m.size,
                        mtime_ns: m.mtime_ns,
                    });
                }
                Content::Link(_) => {}
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Folders outside the engine's own places, as text paths: what
    /// `user_files` cannot show, an empty folder among them.
    #[must_use]
    pub fn user_folders(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut stack = vec![(self.root, LocalPath::root())];
        while let Some((i, p)) = stack.pop() {
            if let Content::Dir(m) = &self.inodes[&i].content {
                if !p.0.is_empty() {
                    if crate::guarantees::is_engine_path(&p) {
                        continue;
                    }
                    out.insert(p.display());
                }
                for (n, c) in m {
                    stack.push((*c, p.join(&LocalName(n.clone()))));
                }
            }
        }
        out
    }

    /// Files outside the engine's own places, as text paths and contents.
    #[must_use]
    pub fn user_files(&self) -> BTreeMap<String, Vec<u8>> {
        self.files()
            .into_iter()
            .filter(|f| !crate::guarantees::is_engine_path(&f.path))
            .map(|f| {
                let parts: Vec<String> = f.path.0.iter().map(LocalName::display).collect();
                let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
                (f.path.display(), self.read_file(&refs).unwrap_or_default())
            })
            .collect()
    }
}

impl Fs for FakeFs {
    fn volume(&mut self) -> FsResult<u64> {
        self.check_call("volume", &[], None, false, false);
        self.check_fault("volume")?;
        if !self.root_present {
            return Err(FsError::RootUnavailable);
        }
        Ok(self.volume)
    }

    fn read_marker(&mut self) -> FsResult<Option<String>> {
        self.check_call("read_marker", &[], None, false, false);
        self.check_fault("read_marker")?;
        let p = LocalPath::from_strs(&[crate::names::ENGINE_DIR, "root"]);
        match self.resolve(&p)? {
            Some(i) => match &self.inodes[&i].content {
                Content::File(b) => Ok(Some(String::from_utf8_lossy(b).into_owned())),
                _ => Ok(None),
            },
            None => Ok(None),
        }
    }

    fn write_marker(&mut self, marker: &str) -> FsResult<()> {
        self.check_call("write_marker", &[], None, true, false);
        self.check_fault("write_marker")?;
        self.mkdir_all(&[crate::names::ENGINE_DIR]);
        self.write(&[crate::names::ENGINE_DIR, "root"], marker.as_bytes());
        Ok(())
    }

    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        self.check_call("list_dir", &[dir], None, false, false);
        self.check_fault("list_dir")?;
        self.check_denied(dir)?;
        if self.unlistable.contains(dir) {
            return Err(FsError::PermissionDenied);
        }
        let i = self.resolve(dir)?.ok_or(FsError::NotFound)?;
        let Content::Dir(m) = &self.inodes[&i].content else {
            return Err(FsError::NotAFolder);
        };
        if self.placeholders.contains_key(&i) {
            return Err(FsError::NotAFolder);
        }
        Ok(m.iter()
            .map(|(n, c)| DirEntry {
                name: LocalName(n.clone()),
                meta: self.meta_of(*c),
            })
            .collect())
    }

    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>> {
        self.check_call("stat", &[path], Some(path), false, false);
        self.check_fault("stat")?;
        self.check_denied(path)?;
        match self.resolve(path) {
            Ok(Some(i)) => Ok(Some(self.meta_of(i))),
            Ok(None) | Err(FsError::NotAFolder) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn may_write_in(&mut self, dir: &LocalPath) -> FsResult<bool> {
        self.check_call("may_write_in", &[dir], None, false, false);
        self.check_fault("may_write_in")?;
        self.check_denied(dir)?;
        let i = self.resolve(dir)?.ok_or(FsError::NotFound)?;
        if !matches!(self.inodes[&i].content, Content::Dir(_)) {
            return Err(FsError::NotAFolder);
        }
        Ok(!self.read_only.contains(dir))
    }

    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        self.check_call("read", &[path], Some(path), false, false);
        self.check_fault("read")?;
        self.check_denied(path)?;
        if self.locked.iter().any(|d| path.0.starts_with(&d.0)) {
            return Err(FsError::InUse);
        }
        let i = self.resolve(path)?.ok_or(FsError::NotFound)?;
        if self.placeholders.contains_key(&i) {
            return Err(FsError::Io("not a plain file".into()));
        }
        match &self.inodes[&i].content {
            Content::File(b) => {
                let start = usize::try_from(offset).unwrap_or(usize::MAX).min(b.len());
                let end = start
                    .saturating_add(usize::try_from(len).unwrap_or(usize::MAX))
                    .min(b.len());
                let mut out = b[start..end].to_vec();
                if self
                    .bitrot_next_read_under
                    .as_ref()
                    .is_some_and(|d| path.0.starts_with(&d.0))
                    && let Some(first) = out.first_mut()
                {
                    self.bitrot_next_read_under = None;
                    *first ^= self.bitrot_mask;
                }
                Ok(out)
            }
            _ => Err(FsError::Io("not a file".into())),
        }
    }

    fn create(&mut self, path: &LocalPath) -> FsResult<()> {
        self.check_call("create", &[path], None, true, false);
        self.check_fault("create")?;
        self.check_writable(path)?;
        self.check_name(path)?;
        let i = self.insert(path, Content::File(Vec::new()))?;
        self.unflushed_content.insert(i, Vec::new());
        Ok(())
    }

    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()> {
        self.check_call("write_at", &[path], Some(path), true, false);
        self.check_fault("write_at")?;
        let i = self.resolve(path)?.ok_or(FsError::NotFound)?;
        let free = self.capacity.saturating_sub(self.used_bytes());
        let t = self.now();
        let n = self.inodes.get_mut(&i).ok_or(FsError::NotFound)?;
        let Content::File(b) = &mut n.content else {
            return Err(FsError::Io("not a file".into()));
        };
        let off = usize::try_from(offset).map_err(|_| FsError::NoSpace)?;
        let growth = (off + data.len()).saturating_sub(b.len()) as u64;
        if growth > free {
            return Err(FsError::NoSpace);
        }
        self.unflushed_content.entry(i).or_insert_with(|| b.clone());
        if b.len() < off + data.len() {
            b.resize(off + data.len(), 0);
        }
        b[off..off + data.len()].copy_from_slice(data);
        n.mtime_ns = t;
        n.ctime_ns = t;
        self.used = self.used.saturating_add(growth);
        Ok(())
    }

    fn truncate(&mut self, path: &LocalPath, len: u64) -> FsResult<()> {
        self.check_call("truncate", &[path], None, true, false);
        self.check_fault("truncate")?;
        let i = self.resolve(path)?.ok_or(FsError::NotFound)?;
        let t = self.now();
        let n = self.inodes.get_mut(&i).ok_or(FsError::NotFound)?;
        let mut sizes = (0, 0);
        if let Content::File(b) = &mut n.content {
            self.unflushed_content.entry(i).or_insert_with(|| b.clone());
            let old = b.len() as u64;
            b.resize(usize::try_from(len).unwrap_or(0), 0);
            sizes = (old, b.len() as u64);
        }
        // A change of size is a change of content: both times move, as
        // `ftruncate(2)` moves them (review note 36).
        n.mtime_ns = t;
        n.ctime_ns = t;
        self.used = self.used.saturating_sub(sizes.0).saturating_add(sizes.1);
        Ok(())
    }

    fn set_meta(&mut self, path: &LocalPath, mtime_ns: i64, exec: bool) -> FsResult<()> {
        self.check_call("set_meta", &[path], Some(path), true, false);
        self.check_fault("set_meta")?;
        let i = self.resolve(path)?.ok_or(FsError::NotFound)?;
        let t = self.now();
        let n = self.inodes.get_mut(&i).ok_or(FsError::NotFound)?;
        n.mtime_ns = mtime_ns;
        n.exec = exec;
        n.ctime_ns = t;
        Ok(())
    }

    fn sync_file(&mut self, path: &LocalPath) -> FsResult<()> {
        self.check_call("sync_file", &[path], Some(path), false, false);
        self.check_fault("sync_file")?;
        let i = self.resolve(path)?.ok_or(FsError::NotFound)?;
        self.unflushed_content.remove(&i);
        Ok(())
    }

    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.check_call("sync_dir", &[path], None, false, false);
        self.check_fault("sync_dir")?;
        if self.unflushable.contains(path) {
            return Err(FsError::Io("the flush failed".into()));
        }
        // It is opened as a folder and for reading, as a real one is.
        self.check_denied(path)?;
        let d = self.resolve(path)?.ok_or(FsError::NotFound)?;
        if !matches!(self.inodes[&d].content, Content::Dir(_)) {
            return Err(FsError::NotAFolder);
        }
        self.flushed(d);
        Ok(())
    }

    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        self.check_call(
            "rename_noreplace",
            &[from, to],
            None,
            true,
            self.is_folder(from),
        );
        self.check_fault("rename_noreplace")?;
        if let Some(a) = self.at_rename.take_if(|a| a.of == *from) {
            self.rename_path(&a.carried.0, &a.carried.1);
            self.fail_call = a.then_fails;
        }
        self.check_writable(from)?;
        self.check_writable(to)?;
        self.check_move_in_use(from)?;
        self.check_in_use(to)?;
        self.check_same_volume(from, to)?;
        let (fp, fname) = self.parent_of(from)?;
        let (real, i) = self.lookup(fp, &fname).ok_or(FsError::NotFound)?;
        let (tp, tname) = self.parent_of(to)?;
        if let Some((_, other)) = self.lookup(tp, &tname)
            && other != i
        {
            return Err(FsError::Exists);
        }
        self.check_name(to)?;
        // Never into itself: the item is neither the folder it goes into
        // nor any folder above that, found through the target path's own
        // folders. (A search of every inode for each folder's parent made
        // every rename cost the whole disk: the million-file benchmark's
        // downloads grew slower with every file.)
        let folders = to.0.len().saturating_sub(1);
        for k in (0..=folders).rev() {
            let above = LocalPath(to.0[..k].to_vec());
            if self.resolve(&above).ok().flatten() == Some(i) {
                return Err(FsError::Io("into itself".into()));
            }
        }
        self.unlink_name(fp, &real);
        self.link(tp, tname.clone(), i);
        self.push_unflushed(Unflushed::Rename {
            item: i,
            from_dir: fp,
            from_name: real,
            to_dir: tp,
            to_name: tname,
        });
        let t = self.now();
        if let Some(n) = self.inodes.get_mut(&i) {
            n.ctime_ns = t;
        }
        self.touch_dir(fp);
        self.touch_dir(tp);
        self.edit_after("rename_noreplace", to);
        Ok(())
    }

    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        self.check_call(
            "exchange",
            &[a, b],
            None,
            true,
            self.is_folder(a) || self.is_folder(b),
        );
        self.check_fault("exchange")?;
        self.check_writable(a)?;
        self.check_writable(b)?;
        self.check_move_in_use(a)?;
        self.check_move_in_use(b)?;
        self.check_same_volume(a, b)?;
        let (ap, an) = self.parent_of(a)?;
        let (bp, bn) = self.parent_of(b)?;
        let (ar, ai) = self.lookup(ap, &an).ok_or(FsError::NotFound)?;
        let (br, bi) = self.lookup(bp, &bn).ok_or(FsError::NotFound)?;
        self.link(ap, ar.clone(), bi);
        self.link(bp, br.clone(), ai);
        self.push_unflushed(Unflushed::Exchange {
            a_dir: ap,
            a_name: ar,
            a_item: ai,
            b_dir: bp,
            b_name: br,
            b_item: bi,
        });
        // Both folders' entries changed (review note 36).
        self.touch_dir(ap);
        self.touch_dir(bp);
        let t = self.now();
        for i in [ai, bi] {
            if let Some(n) = self.inodes.get_mut(&i) {
                n.ctime_ns = t;
            }
        }
        self.edit_after("exchange", a);
        Ok(())
    }

    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.check_call("mkdir", &[path], None, true, false);
        self.check_fault("mkdir")?;
        self.check_writable(path)?;
        self.check_name(path)?;
        let (dir, name) = self.parent_of(path)?;
        let item = self.insert(path, Content::Dir(BTreeMap::new()))?;
        self.push_unflushed(Unflushed::Made { item, dir, name });
        Ok(())
    }

    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.check_call("remove_empty_dir", &[path], None, true, true);
        self.check_fault("remove_empty_dir")?;
        self.check_writable(path)?;
        let (p, name) = self.parent_of(path)?;
        let (real, i) = self.lookup(p, &name).ok_or(FsError::NotFound)?;
        match &self.inodes[&i].content {
            Content::Dir(m) if m.is_empty() => {}
            Content::Dir(_) => return Err(FsError::NotEmpty),
            _ => return Err(FsError::NotAFolder),
        }
        self.unlink_name(p, &real);
        self.touch_dir(p);
        self.push_unflushed(Unflushed::Unlink {
            item: i,
            dir: p,
            name: real,
        });
        Ok(())
    }

    fn remove_temp(&mut self, path: &LocalPath) -> FsResult<()> {
        self.check_call("remove_temp", &[path], None, true, false);
        self.check_fault("remove_temp")?;
        self.check_writable(path)?;
        assert!(
            Self::is_engine_temp(path),
            "remove_temp on a path not the engine's temporary places: {path:?}"
        );
        self.unlink(path)
    }

    fn free_space(&mut self) -> FsResult<u64> {
        self.check_call("free_space", &[], None, false, false);
        self.check_fault("free_space")?;
        Ok(self.capacity.saturating_sub(self.used_bytes()))
    }
}

/// A name as a volume with an upper-case table compares it (NTFS, FAT;
/// `NameCompare::CodePoints`): each UTF-16 unit replaced by its entry in
/// Windows 7's table (`windows_7_upcase`), and nothing normalised, so two
/// forms of one name stay two, and a character beyond the Basic
/// Multilingual Plane (two units, which the table leaves as they are)
/// stays itself. None for a name that is not UTF-8.
fn upcase_code_points(name: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(name).ok()?;
    Some(
        s.chars()
            .map(|c| match u16::try_from(u32::from(c)) {
                Ok(unit) => char::from_u32(u32::from(windows_7_upcase(unit))).unwrap_or(c),
                Err(_) => c,
            })
            .collect(),
    )
}

/// One UTF-16 unit as the upper-case table Windows 7 writes into an NTFS
/// volume maps it (crates/core/data/ntfs-upcase-windows-7.txt, read once):
/// the kit's NTFS compares names by it, a reading of a real table and not
/// of the engine's key, so a scene shows where the two differ (the ninth
/// review's F1: by the kit's own former reading, which upper-cased as the
/// key did, `ᾳ` and `ᾼ` were two names, and the loop the engine made on a
/// real volume could not be seen). Windows 8 and later write another
/// table; this one is the floor of what a Windows volume maps.
///
/// # Panics
///
/// When the data file kept in the repository is not a list of
/// `unit;upper case` lines in hexadecimal (it is checked in, so never
/// at a test's run).
#[must_use]
pub fn windows_7_upcase(unit: u16) -> u16 {
    static TABLE: std::sync::OnceLock<BTreeMap<u16, u16>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let hex = |h: &str| u16::from_str_radix(h, 16).expect("a unit in hexadecimal");
        include_str!("../../data/ntfs-upcase-windows-7.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                let (from, to) = l.split_once(';').expect("unit;upper case");
                (hex(from), hex(to))
            })
            .collect()
    });
    table.get(&unit).copied().unwrap_or(unit)
}

/// A name as APFS compares it (`NameCompare::Folded`): decomposed, each
/// character by Unicode's full case folding (CaseFolding.txt, status C
/// and F, read here from the file the repository keeps), composed again.
/// The kit's own reading, apart from the engine's key, so a scene shows
/// where the engine's key and the volume differ. None for a name that is
/// not UTF-8.
fn apfs_fold(name: &[u8]) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    static FOLD: std::sync::OnceLock<BTreeMap<char, String>> = std::sync::OnceLock::new();
    let fold = FOLD.get_or_init(|| {
        let mut m = BTreeMap::new();
        for line in include_str!("../../data/CaseFolding-18.0.0.txt").lines() {
            let fields: Vec<&str> = line
                .split('#')
                .next()
                .unwrap_or("")
                .split(';')
                .map(str::trim)
                .collect();
            if fields.len() < 3 || !(fields[1] == "C" || fields[1] == "F") {
                continue;
            }
            let ch =
                |h: &str| char::from_u32(u32::from_str_radix(h, 16).expect("hex")).expect("a char");
            m.insert(
                ch(fields[0]),
                fields[2].split(' ').map(ch).collect::<String>(),
            );
        }
        m
    });
    let s = std::str::from_utf8(name).ok()?;
    let folded: String = s
        .nfd()
        .map(|c| fold.get(&c).cloned().unwrap_or_else(|| c.to_string()))
        .collect();
    Some(folded.nfc().collect())
}

#[cfg(test)]
// The fake disk's own calls, tried directly (clippy.toml).
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::{FakeFs, NameCompare};
    use crate::fs::Fs;
    use crate::names::{LocalPath, VolumeRules};

    /// A folder never goes into itself, nor into a folder below it, at
    /// any depth; next to itself or above, it goes.
    #[test]
    fn a_rename_into_itself_is_refused() {
        let mut fs = FakeFs::new(VolumeRules::LINUX);
        let p = |s: &[&str]| LocalPath::from_strs(s);
        fs.mkdir_all(&["a", "b", "c"]);
        assert!(fs.rename_noreplace(&p(&["a"]), &p(&["a", "x"])).is_err());
        assert!(
            fs.rename_noreplace(&p(&["a"]), &p(&["a", "b", "c", "x"]))
                .is_err()
        );
        assert!(
            fs.rename_noreplace(&p(&["a", "b"]), &p(&["a", "b", "c", "x"]))
                .is_err()
        );
        fs.rename_noreplace(&p(&["a", "b", "c"]), &p(&["c"]))
            .expect("up");
        fs.rename_noreplace(&p(&["a", "b"]), &p(&["c", "b"]))
            .expect("aside");
        assert!(fs.exists(&["c", "b"]));
    }

    /// The running count of used bytes is the walk's after every kind of
    /// change: the person's writes and removals, the engine's creations,
    /// writes, truncations, renames over a name, exchanges, unlinks, and a
    /// power cut that puts renames and removals back.
    #[test]
    fn the_used_bytes_counter_is_the_walk() {
        let mut fs = FakeFs::new(VolumeRules::LINUX);
        let same = |fs: &FakeFs, what: &str| {
            assert_eq!(fs.used_bytes(), fs.used_bytes_walked(), "after {what}");
        };
        let p = |s: &[&str]| LocalPath::from_strs(s);
        fs.write(&["d", "a.txt"], b"aaaa");
        fs.write(&["d", "b.txt"], b"bb");
        same(&fs, "the person's writes");
        fs.write(&["d", "a.txt"], b"a");
        same(&fs, "a smaller content");
        fs.create(&p(&["t"])).expect("ok");
        fs.write_at(&p(&["t"]), 0, b"0123456789").expect("ok");
        fs.write_at(&p(&["t"]), 4, b"xy").expect("ok");
        same(&fs, "writes into a file");
        fs.truncate(&p(&["t"]), 3).expect("ok");
        same(&fs, "a truncation");
        fs.exchange(&p(&["t"]), &p(&["d", "b.txt"])).expect("ok");
        same(&fs, "an exchange");
        fs.mkdir_all(&[".hearthsync", "tmp"]);
        fs.rename_noreplace(&p(&["t"]), &p(&[".hearthsync", "tmp", "9"]))
            .expect("ok");
        same(&fs, "a rename");
        fs.remove_temp(&p(&[".hearthsync", "tmp", "9"]))
            .expect("ok");
        same(&fs, "an unlink");
        fs.rename(&["d"], &["moved"]);
        same(&fs, "a folder moved with what it holds");
        fs.power_cut();
        same(&fs, "a power cut");
        fs.remove(&["moved"]);
        same(&fs, "a folder removed with what it holds");
    }

    /// A volume that compares by code points (`NameCompare::CodePoints`, as
    /// NTFS and FAT): two Unicode forms of one name are two files, while
    /// two cases of one spelling, ASCII or not, are one; the default
    /// case-insensitive volume takes both pairs as one name.
    #[test]
    fn a_code_point_volume_keeps_two_forms_and_merges_case() {
        for by_code_point in [false, true] {
            let mut fs = FakeFs::new(VolumeRules::WINDOWS);
            assert_eq!(fs.names, NameCompare::CodePoints, "Windows' default");
            if !by_code_point {
                fs.names = NameCompare::Folded;
            }
            fs.write(&["\u{212b}ngstr\u{f6}m"], b"sign");
            fs.write(&["\u{c5}ngstr\u{f6}m"], b"composed");
            fs.write(&["e\u{301}t\u{e9}"], b"nfd");
            fs.write(&["\u{e9}t\u{e9}"], b"nfc");
            fs.write(&["\u{c9}T\u{c9}"], b"upper");
            fs.write(&["a.txt"], b"lower");
            fs.write(&["A.TXT"], b"UPPER");
            let names: Vec<String> = fs.user_files().into_keys().collect();
            let want: &[&str] = if by_code_point {
                &[
                    "a.txt",
                    "e\u{301}t\u{e9}",
                    "\u{c5}ngstr\u{f6}m",
                    "\u{e9}t\u{e9}",
                    "\u{212b}ngstr\u{f6}m",
                ]
            } else {
                &["a.txt", "e\u{301}t\u{e9}", "\u{212b}ngstr\u{f6}m"]
            };
            assert_eq!(names, want, "by code point: {by_code_point}");
            assert_eq!(fs.read_file(&["a.txt"]).as_deref(), Some(&b"UPPER"[..]));
        }
    }
}
