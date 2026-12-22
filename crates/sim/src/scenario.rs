//! Scenarios: what happens in one simulated run, as data and as text.
//!
//! The text is the reference model's format (docs/model.md, "The scenario
//! format": `hearth-sync-scenario 2` (version 1 still read), a header of devices and mounts, `---`,
//! one op per line), read and written here independently of the model's
//! own reader, so a scenario the model generates runs here and a scenario
//! saved here can be read by the model. On top of the model's ops the
//! simulator understands its own world-level words, which the model has
//! no words for; those are listed in docs/sim.md and marked `sim:` below.
//!
//! Invariants:
//!
//! - `Scenario::parse(&sc.to_text())` gives `sc` back, for every scenario
//!   and every name (the round-trip test).
//! - The reader refuses what it does not know: an unknown word, a device
//!   the header does not name, a refusal code, a number that is not one.
//!   Nothing misspelt runs as something else or as nothing.
//! - A content token (`c17`) stands for the same bytes everywhere; `c0` is
//!   the empty file. Most tokens are a few hundred bytes; some are larger
//!   than the simulated Hearth's one-request limit, so they travel through
//!   upload sessions and ranged downloads.

use std::fmt::Write as _;

use crate::volume::VolumeKind;

/// The first line of every scenario.
pub const HEADER: &str = "hearth-sync-scenario 2";

/// The first line of version 1, still read: its mounts carry no `kind=`
/// and are all shares of the primary store (the model's format, which
/// moved to version 2 to name each mount's kind).
pub const HEADER_V1: &str = "hearth-sync-scenario 1";

/// One device taking part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSpec {
    /// Its name (also in conflict copies' names).
    pub name: String,
    /// The sync root's volume.
    pub volume: VolumeKind,
    /// Offset from UTC, seconds.
    pub utc_offset: i64,
}

/// What a mount besides home is (sync-api.md 4, `kind`): a share in
/// Hearth's primary store, or a storage outside it, whose far side is the
/// truth (1.6, 6.10, 9.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    /// Somebody's folder shared with this person (`share`): the primary
    /// store, with ids kept across moves between storages.
    Share,
    /// An outside storage mounted into Hearth (`external`): no trash, no
    /// versions, moves into or out of it refused `cross_storage`, changes
    /// on its far side seen only when Hearth scans it.
    External,
    /// A team folder (`team`): the primary store, as a share.
    Team,
    /// A site library (`library`): the primary store, as a share.
    Library,
    /// Another server's storage (`remote`): the contract treats it as
    /// `external` in every rule (4, 6.10, 9.5, 18.2), and so does this
    /// Hearth.
    Remote,
}

impl StorageKind {
    /// The contract's word for it, as the mounts answer carries it.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            StorageKind::Share => "share",
            StorageKind::Team => "team",
            StorageKind::Library => "library",
            StorageKind::External => "external",
            StorageKind::Remote => "remote",
        }
    }

    /// Outside the primary store (`external` or `remote`).
    #[must_use]
    pub fn is_outside(self) -> bool {
        matches!(self, StorageKind::External | StorageKind::Remote)
    }

    fn from_word(w: &str) -> Option<StorageKind> {
        [
            StorageKind::Share,
            StorageKind::Team,
            StorageKind::Library,
            StorageKind::External,
            StorageKind::Remote,
        ]
        .into_iter()
        .find(|k| k.word() == w)
    }
}

/// A mount besides home: a share, or an outside storage, each on a
/// storage of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountSpec {
    /// Where it sits in the person's tree.
    pub path: String,
    /// What it is; `share` unless the header says `kind=`.
    pub kind: StorageKind,
    /// Deletes go to the trash.
    pub trash: bool,
    /// Replaced content is kept as a version.
    pub versions: bool,
    /// Rights bits.
    pub perms: u32,
    /// Present from the start (else it arrives by `admin share-arrive`).
    pub at_start: bool,
}

impl MountSpec {
    /// A share at `path`, present from the start (the table tests' form).
    #[must_use]
    pub fn share(path: &str, perms: u32, trash: bool, versions: bool) -> MountSpec {
        MountSpec {
            path: path.to_owned(),
            kind: StorageKind::Share,
            trash,
            versions,
            perms,
            at_start: true,
        }
    }
}

/// Who acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Side {
    /// A person on a device, in its synced folder.
    Device(String),
    /// A person in Hearth's web app.
    Web,
}

/// What a person does (the model's acts, plus `symlink`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A new file.
    Create {
        /// Where.
        path: String,
        /// Content token.
        content: String,
    },
    /// New content for a file.
    Edit {
        /// Which.
        path: String,
        /// Content token.
        content: String,
    },
    /// A new folder.
    Mkdir {
        /// Where.
        path: String,
    },
    /// Rename or move.
    Rename {
        /// From.
        from: String,
        /// To.
        to: String,
    },
    /// Delete a file or a folder with all it holds.
    Delete {
        /// Which.
        path: String,
    },
    /// A second file with the same content.
    Copy {
        /// From.
        from: String,
        /// To.
        to: String,
    },
    /// A file becomes a folder of the same name, or the reverse.
    Retype {
        /// Which.
        path: String,
        /// The new file's content.
        content: String,
    },
    /// sim: a person's program sets a file's modification time without
    /// changing its content: `zero` (1970), `future` (decades ahead),
    /// `past` (a year back). The "invalid modification time" class.
    Touch {
        /// Which file.
        path: String,
        /// `zero`, `future` or `past`.
        when: String,
    },
    /// sim: a symbolic link (never followed, never synced: 3.9).
    Symlink {
        /// Where.
        path: String,
        /// Its target text.
        target: String,
    },
    /// sim: the web user restores from Hearth's trash what was deleted at
    /// this path (sync-api.md 6.10: an upsert of the same id).
    Restore {
        /// Where it was.
        path: String,
    },
}

/// What the operator (or another person) does to Hearth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admin {
    /// A share arrives.
    ShareArrive(String),
    /// A share leaves.
    ShareLeave(String),
    /// Restore from the backup taken at the last `settle`, new epochs.
    Restore,
    /// A restart.
    Restart,
    /// Every cursor expires by retention.
    CursorExpire,
    /// The trash is emptied.
    EmptyTrash,
    /// Writes to a path are refused with a code (`locked`, `quota`,
    /// `virus`), or (`forbidden`) the rights of the share holding it are
    /// taken back to reading only.
    Refuse(String, RefuseCode),
    /// sim: a refusal set by `refuse` is lifted (the lock released, the
    /// right given back).
    Unrefuse(String),
    /// sim: the instance is rebuilt (a new instance id) with the same
    /// files.
    NewInstance,
    /// sim: the instance is rebuilt empty: the mounts are there, no file
    /// is.
    NewInstanceEmpty,
    /// sim: the database is put back from the last backup by hand,
    /// without new epochs (sync-api.md 6.8: cursors are `ahead`).
    RestoreByHand,
    /// sim: the database is put back from the last backup in a way the
    /// guard never finds (contract 6.8: a backup under 60 seconds old
    /// restored after a crash, or the machine put back from an image):
    /// the old lineage is served for good, so an id or a number may be
    /// given twice and stay so (review N10; R22 parts 3 and 4 are the
    /// device's only net).
    RestoreUnseen,
    /// sim: the person moves or renames a share in their tree.
    ShareMove(String, String),
    /// sim: a share's rights are set (bits of sync-api.md 5.2).
    SharePerms(String, u32),
    /// sim: the operator takes the instance out of service (503
    /// `maintenance`), or puts it back.
    Maintenance(bool),
    /// sim: this many seconds of world time pass (days, for what waits
    /// for days: the holding area, an upload session's life, the slow
    /// timers).
    Wait(u64),
    /// sim: the account's quota, in bytes.
    Quota(u64),
    /// The person moves a mount to another place in home's root (contract
    /// (o)), named by the scenario's name of it; nothing changes where the
    /// place is taken (`Hearth::mount_move`).
    MountMove(String, String),
    /// The person's organisation requires new top folders end to end
    /// encrypted (contract (p)), or no longer does: `POST /sync/folders`
    /// directly in home's root is 403 `e2ee_required` while it stands.
    E2eeRequired(bool),
    /// The person's effective policy becomes `default` (changelog (q),
    /// 6.3: end to end unless they turn it off): a value that refuses
    /// nothing, so a plain top folder is made, and the home feed carries a
    /// `policy` item saying `default` (review 2026-12-01 P10). Back to
    /// `off` or on to `required` with `e2ee-required`.
    E2eeDefault,
    /// sim: a file changed on the storage behind Hearth's back (hash
    /// unknown until `hash-all`).
    BackendChange(String, String),
    /// sim: the hashing job runs.
    HashAll,
    /// A file's content is replaced on the storage behind Hearth's back
    /// and the scanner announces it as an edit, its hash known (R37,
    /// R52): what it replaced was never a version. The model's word.
    BackendEdit(String, String),
    /// sim: a file or folder is removed on the storage behind Hearth's
    /// back (a `deleted` marker, also where there is a trash: R37).
    BackendDelete(String),
    /// sim: the storage is found to hold a folder where a file was, or a
    /// file with this content where a folder was (a new id: R37).
    BackendRetype(String, String),
    /// sim: something is renamed or moved on the storage behind Hearth's
    /// back: the scanner finds a removal and a new entry (sync-api.md 4,
    /// `prompt`; 6.10).
    BackendRename(String, String),
    /// sim: Hearth scans its outside storages, and what changed on their
    /// far side reaches its entries (4, `prompt`: they arrive late). Every
    /// settle scans first.
    Scan,
    /// sim: a folder under a present mount's own name in the folder that
    /// holds it, as data made before changelog (o) let it be (sync-api.md
    /// 4, "A mount's name"); Hearth moves the mount off the name at its
    /// next start (`admin restart`).
    LegacyName(String),
    /// sim: the storage of the share at this path (`""`: home) is down:
    /// the mount stays listed, contents are answered 503 (R31).
    StorageDown(String),
    /// sim: it answers again.
    StorageUp(String),
    /// sim: the owner of the share at this path renames its top folder
    /// to this name, or with the same name moves it (R30).
    ShareTopRename(String, String),
}

/// Why Hearth refuses writes at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefuseCode {
    /// 423 `locked`.
    Locked,
    /// 507 `quota`.
    Quota,
    /// 422 `infected`.
    Virus,
    /// The share's rights are taken back (403 `no_permission` by the
    /// mount's `perms`, with a changed `mountsTag`).
    Forbidden,
    /// 503 `scan_unavailable`: the virus scanner is down, uploads there
    /// are refused with `Retry-After` and downloads go on (14.1). A word
    /// of the model's generator too.
    ScanUnavailable,
    /// 403 `kept_folder` (changelog (v)): the folder at the path is kept
    /// where it is, its delete and its move refused whatever the rights;
    /// what is inside stays free. For as long as the run lasts (an
    /// `unrefuse` does not lift it). Named scenarios only: the model has
    /// no word for it yet.
    Kept,
}

impl RefuseCode {
    /// The word in a scenario.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            RefuseCode::Locked => "locked",
            RefuseCode::Quota => "quota",
            RefuseCode::Virus => "virus",
            RefuseCode::Forbidden => "forbidden",
            RefuseCode::ScanUnavailable => "scan_unavailable",
            RefuseCode::Kept => "kept_folder",
        }
    }

    fn from_word(w: &str) -> Option<RefuseCode> {
        [
            RefuseCode::Locked,
            RefuseCode::Quota,
            RefuseCode::Virus,
            RefuseCode::Forbidden,
            RefuseCode::ScanUnavailable,
            RefuseCode::Kept,
        ]
        .into_iter()
        .find(|c| c.word() == w)
    }
}

/// A fault on one device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// No network.
    Offline,
    /// Network back.
    Online,
    /// Reset at the n-th request.
    Drop(u32),
    /// Stall at the n-th request.
    Stall(u32),
    /// Answer lost at the n-th request.
    LoseAnswer(u32),
    /// The process is killed at the n-th disk call.
    Crash(u32),
    /// The disk is full from the n-th write.
    DiskFull(u32),
    /// Permission denied below a path.
    Deny(String),
    /// The denial of `deny` at this path is lifted (the model's word,
    /// docs/model-needs.md; a settle lifts every denial and records one
    /// of these for each).
    DenyEnd(String),
    /// sim: nothing at or below a path may be changed; it may be read (a
    /// folder without write permission). Lifted at settle, as `deny`.
    ReadOnly(String),
    /// The clock moves by seconds.
    Skew(i64),
    /// The machine shuts down cleanly (the engine stops between steps,
    /// everything on the disk is flushed), stays off for this many
    /// seconds while the world goes on, and boots again: a new boot id,
    /// its monotonic clock from zero (R1's quiet day counts time on only).
    Reboot(u32),
    /// The next item made on the disk takes the number of the item
    /// removed last, as a reused inode (plan 3.4 rule 3: only a new birth
    /// time tells it from the old one).
    ReuseNumber,
    /// The disk refuses the next flush of a folder the engine asks for
    /// (an I/O error), once: a failing or removable disk. A download's
    /// landing then stays in R24's window beside whatever its step sent
    /// (review of fast-first-sync, 2026-12-10, B1).
    FlushRefused,
    /// The n-th download is altered in flight.
    Corrupt(u32),
    /// Right after the engine's n-th rename of a file from now, a program
    /// that holds the file open writes these contents into it at its new
    /// name (between the move to a temporary name and the compare).
    EditAfterRename(u32, String),
    /// The root disappears.
    RootVanish,
    /// The root disappears at the device's n-th disk call from now: in
    /// the middle of an engine step, after the step's own check of the
    /// root (a disk pulled while the engine reads it).
    RootVanishAt(u32),
    /// It comes back.
    RootBack,
    /// An empty folder without the marker takes its place.
    RootReplaced,
    /// The state database is deleted.
    DbDeleted,
    /// sim: the power is cut at the n-th disk call (unflushed data and
    /// renames kept or lost at random).
    PowerCut(u32),
    /// sim: the power is cut inside the n-th write of the state database.
    StoreCut(u32),
    /// sim: the power is cut just after the n-th batch the engine commits
    /// without waiting for it to be durable, before its next `sync` or
    /// call to the outside (`SimStore::cut_after_commit`).
    DbCut(u32),
    /// sim: the process is killed at the n-th request (half the time
    /// after Hearth acted).
    KillAtRequest(u32),
    /// sim: the power is cut at the n-th request (half the time after
    /// Hearth acted): a kill whose death takes what was not durable.
    PowerCutAtRequest(u32),
    /// sim: 429 at the n-th request.
    Throttle(u32),
    /// sim: 500 at the n-th request, after Hearth acted.
    ServerError(u32),
    /// sim: 503 at the n-th request.
    Unavailable(u32),
    /// sim: the n-th request reaches Hearth twice.
    Duplicate(u32),
    /// sim: the n-th local read returns other bytes than were written.
    Bitrot(u32),
    /// sim: another program holds a file open (Windows).
    InUse(String),
    /// The other program closes the file (a settle closes every one).
    InUseEnd(String),
    /// sim: the watcher overflows (the engine must rescan everything).
    WatcherOverflow,
    /// sim: the watcher misses the next change (found by the next scan).
    WatcherMiss,
    /// sim: the watcher tells the folder the next moved item left, and
    /// never the one it entered (that folder is not watched, or its hint
    /// is lost).
    WatcherMissEntered,
    /// sim: the device's host is one with a real watcher: it tells every
    /// engine, from now on, that only a full scan confirms an item gone
    /// (`Event::OnlyAFullScanConfirms`), as the client's host does.
    ScansConfirm,
    /// sim: the host reports that the network changed, and nothing else
    /// did.
    NetworkChange,
    /// Hearth is restored from its last backup, as by `admin restore`,
    /// between the device's plan of a write and that write's arrival: at
    /// the device's next request that carries the epoch header (a write,
    /// or an upload session's start, whose epochs its finish is judged
    /// by), which was built before the restore (contract (l), 8.1; the
    /// simulator's E30). Armed until that request or the end of the next
    /// `settle`, which ends it unused (the model's word).
    RestoreUnderWrite,
    /// sim: Hearth answers every request of this device 401
    /// `unauthorized` (signed out), until `served`.
    SignedOut,
    /// sim: 401 `device_revoked`, until `served`.
    Revoked,
    /// sim: 403 `client_refused`, until `served`.
    ClientRefused,
    /// sim: 403 `account_disabled`, until `served`.
    AccountDisabled,
    /// sim: 400 `sync_api_unsupported`, until `served`.
    ApiUnsupported,
    /// sim: Hearth serves this device again.
    Served,
    /// sim: 503 `draining` at the n-th request.
    Draining(u32),
    /// sim: the n-th upload is altered in flight.
    CorruptUpload(u32),
    /// sim: another program saves this content over a file between two
    /// reads of it by the engine.
    ChangeDuringRead(String, String),
    /// sim: another volume with the same files answers at the root's
    /// path, until `root-back`.
    VolumeChanged,
    /// The computer has no trash for the root from now on (R52 as first
    /// ruled). The engine no longer reaches the computer's trash
    /// (docs/decisions.md, 2026-12-06), so the simulated disk is not
    /// changed by it; the word stays for the archived seeds that hold it
    /// and is told to the model, whose word it is.
    NoTrash,
    /// sim: as `NoTrash`, for anything at or below this path. Changes
    /// nothing on the simulated disk; kept for the archived seeds.
    NoTrashBelow(String),
    /// sim: the process is killed at the n-th disk call and the state
    /// database is lost before it starts again (the double fault of the
    /// plan's 3.17, R24 (e)).
    CrashDbLost(u32),
    /// sim: at the n-th engine step that starts with an operation in
    /// flight on an item of the disk, a person changes that item just
    /// before the step (review N35: a change between the planning pass
    /// and an operation's execution). When the engine hears of it is the
    /// `RaceOrder`.
    Race(RaceKind, u32, RaceOrder),
    /// `place file|folder "<path>" <n>`: just before the n-th engine step
    /// that has an operation in flight on the item Hearth has at this
    /// path while nothing stands there on the disk (a folder about to be
    /// made, a download about to land, a rename about to arrive), the
    /// person puts a file (the race's content, `race_content`) or an
    /// empty folder at the path, and the watcher's word of it is held
    /// back as for `race`. The question it asks: can an operation that
    /// makes an item replace what the person just put at its name. For
    /// named scenarios (`races/place-*`); the generator does not draw
    /// it.
    Place(bool, String, u32),
    /// `place-at-copy file|folder "<path>"`: as `place`, at the name the
    /// conflict copy of the device's file at this path is about to get,
    /// just before the step of the operation that renames the file to
    /// it. The engine chooses that name in the step itself, so the
    /// runner works it out as the engine will (the plan's 3.5.1 name,
    /// from the device's picture of the file). Named scenarios only.
    PlaceAtCopy(bool, String),
    /// `after-crash <n> edit|remake|remake-full "<old>" "<new>"`: when
    /// the device's process dies for the n-th time from now (2: inside
    /// the recovery from a first crash), its person acts on the item before
    /// the engine's first step after the restart, with no word from a
    /// watcher (none was running). The item is where the death left it:
    /// at the first of the two paths that is there, or at neither (in
    /// one of the engine's own places, between the two renames of a
    /// local operation). `edit` saves new content into the file, or
    /// makes the file at `<old>` when it is at neither path; `remake`
    /// deletes the file if it is there and makes a new one at `<old>`;
    /// `remake-full` does so with a folder, which then holds
    /// `private.txt`. The content is the race's (`race_content`). With
    /// `fault crash <n>` it cuts a local operation at each of its disk
    /// calls (`races/crash-*`). Named scenarios only.
    AfterCrash(u32, RaceKind, String, String),
}

/// What a person does to the item of an operation in flight
/// (`Fault::Race`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RaceKind {
    /// A file is saved with new bytes.
    Edit,
    /// The item is renamed in its folder.
    Rename,
    /// The item is moved into another folder.
    Move,
    /// The item is deleted.
    Delete,
    /// The item is deleted and made again under the same name: a new
    /// file with new bytes, or a new empty folder (a new file id either
    /// way).
    Remake,
    /// As `Remake`, and a new folder holds a file of the person's
    /// (`private.txt`, the race's content): what an engine that takes
    /// the new folder for the old one would send into Hearth's folder.
    /// Written by named scenarios only (`races/local-*`); the generator
    /// does not draw it, so earlier readings of seeds stay comparable.
    RemakeFull,
}

/// When the engine hears of a race's change (`Fault::Race`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RaceOrder {
    /// The watcher tells the engine only after the raced operation's
    /// step has run (`race <kind> <n>`): the step meets the change with
    /// the engine's picture of the item out of date.
    Late,
    /// The watcher tells the engine at once, the engine reads the folder
    /// (its scan records the change in the item's local picture), and
    /// only then does the raced operation's step run (`race <kind> <n>
    /// then-scan`): the order the end-to-end kill stage met, where the
    /// local row already says the new place when the upload planned for
    /// the old one finishes (the lead, on N35). A race of this order
    /// happened only once that order was seen: the operation still at
    /// the point it was raced at, its item's picture changed.
    ThenScan,
}

/// The content token the `k`-th race of a scenario (counted from 0 in
/// the order of its ops) saves, where its kind saves bytes (`edit`, and
/// `remake` of a file). Fixed by the scenario, so the model's adapter
/// can name the content before the run (docs/model-needs.md: contents
/// are named by their tokens), and far above the tokens scenarios use.
#[must_use]
pub fn race_content(k: usize) -> String {
    format!("c{}", 90_000 + k)
}

impl RaceKind {
    /// Every kind, in the order the generator draws from.
    pub const ALL: [RaceKind; 5] = [
        RaceKind::Edit,
        RaceKind::Rename,
        RaceKind::Move,
        RaceKind::Delete,
        RaceKind::Remake,
    ];

    /// Every kind a scenario's text may name: the drawn ones and
    /// `remake-full`.
    const WORDS: [RaceKind; 6] = [
        RaceKind::Edit,
        RaceKind::Rename,
        RaceKind::Move,
        RaceKind::Delete,
        RaceKind::Remake,
        RaceKind::RemakeFull,
    ];

    /// The scenario word.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            RaceKind::Edit => "edit",
            RaceKind::Rename => "rename",
            RaceKind::Move => "move",
            RaceKind::Delete => "delete",
            RaceKind::Remake => "remake",
            RaceKind::RemakeFull => "remake-full",
        }
    }

    fn parse(w: &str) -> Result<RaceKind, String> {
        RaceKind::WORDS
            .into_iter()
            .find(|k| k.word() == w)
            .ok_or_else(|| format!("unknown race {w:?}"))
    }
}

impl Fault {
    /// The word of a fault that happens once, at a numbered point, and
    /// must have happened by the end of a run that requires its faults
    /// (`RunConfig::require_faults`); none for a standing condition.
    #[must_use]
    pub fn once(&self) -> Option<&'static str> {
        Some(match self {
            Fault::Drop(_) => "drop",
            Fault::Stall(_) => "stall",
            Fault::LoseAnswer(_) => "lose-answer",
            Fault::Crash(_) | Fault::CrashDbLost(_) => "crash",
            Fault::DiskFull(_) => "disk-full",
            Fault::RootVanishAt(_) => "root-vanish-at",
            Fault::EditAfterRename(..) => "edit-after-rename",
            Fault::Corrupt(_) => "corrupt",
            Fault::PowerCut(_) => "power-cut",
            Fault::StoreCut(_) => "store-cut",
            Fault::DbCut(_) => "db-cut",
            Fault::KillAtRequest(_) => "kill-at-request",
            Fault::PowerCutAtRequest(_) => "power-cut-at-request",
            Fault::Throttle(_) => "throttle",
            Fault::ServerError(_) => "server-error",
            Fault::Unavailable(_) => "unavailable",
            Fault::Duplicate(_) => "duplicate",
            Fault::Bitrot(_) => "bitrot",
            Fault::WatcherMiss => "watcher-miss",
            Fault::WatcherMissEntered => "watcher-miss-entered",
            Fault::Draining(_) => "draining",
            Fault::CorruptUpload(_) => "corrupt-upload",
            Fault::ChangeDuringRead(..) => "change-during-read",
            Fault::Race(_, _, RaceOrder::Late) => "race",
            Fault::Race(_, _, RaceOrder::ThenScan) => "race-then-scan",
            Fault::Place(..) => "place",
            Fault::PlaceAtCopy(..) => "place-at-copy",
            Fault::AfterCrash(..) => "after-crash",
            Fault::FlushRefused => "flush-refused",
            _ => return None,
        })
    }
}

/// One step of a scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// A person acts.
    Person {
        /// Where.
        side: Side,
        /// What.
        act: Act,
    },
    /// The operator acts.
    Admin(Admin),
    /// A fault on a device.
    Fault {
        /// Which device.
        device: String,
        /// What.
        fault: Fault,
    },
    /// The person answers a pause with "go on".
    Confirm {
        /// Which device.
        device: String,
    },
    /// sim: the person says yes to syncing a mount Hearth said to ask
    /// about (sync-api.md 4, `prompt: ask`: external and remote mounts),
    /// on this device, from now on.
    AllowMount {
        /// Which device.
        device: String,
        /// The mount's path in the person's tree.
        path: String,
    },
    /// The person presses "Remove" on an item the device lists
    /// `no_trash` (sync.md 3.7, R52): from then to the next settled point
    /// the engine may remove that file for good.
    Remove {
        /// Which device.
        device: String,
        /// The listed item's path, as on disk.
        path: String,
    },
    /// Faults stop; everything settles; convergence is checked.
    Settle,
    /// sim: the engines run this many steps before the next op (in place
    /// of a random number).
    Run(u32),
    /// sim: something that must be so at this point of the run, checked
    /// against the world; if it is not, the run has a finding
    /// (`expect[Run]`). For the outcomes a ruling's test names.
    Expect(Expect),
}

/// What an item at a path must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A file with this content token.
    File(String),
    /// A folder.
    Folder,
    /// Nothing there.
    Absent,
}

/// One expectation of a scenario (`Op::Expect`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    /// Hearth's tree, as the person sees it, at a path.
    Hearth(String, Item),
    /// Hearth's trash holds (true) or does not hold this content.
    Trash(String, bool),
    /// A device's synced folder at a path.
    Device(String, String, Item),
    /// What a device's computer trash took from its root holds (true) or
    /// does not hold this content (R52).
    ComputerTrash(String, String, bool),
    /// A device's `.hearthsync/recovered/` holds (true) or does not hold
    /// this content.
    Recovered(String, String, bool),
    /// A device's `.hearthsync/` holds nothing but the root marker (R52:
    /// no copies, nothing recovered, no temporary file left).
    EngineFolderClean(String),
    /// A device lists this path with this kind of problem (the engine's
    /// `ProblemKind`, as its name is written).
    Listed(String, String, String),
    /// A device lists nothing.
    ListsNothing(String),
    /// Hearth has never given one entry id twice (true), or has given one
    /// twice (false): the premise or the promise of a restore's scenario
    /// (1.4, 6.8; review N16, N36).
    HearthIdsUnique(bool),
    /// Every storage's epoch differs from the one it had before the last
    /// restore (6.8: a restore found makes new epochs; review N36).
    EpochsRenewed,
    /// A device's engine is paused now, for this reason (the runner's
    /// word of a pause: `root`, `instance`, `mass_change`, `signed_out`,
    /// `client_refused`, `api_version`; a full disk is no pause since F4,
    /// its items are listed `NoSpace`). That an engine
    /// pauses when it must is stated by the scenario, not taken from the
    /// engine's own counts (review N9).
    Paused(String, String),
    /// A device has sent (true) or has not sent a request of this name
    /// in the whole run so far.
    Sent(String, String, bool),
    /// The same, counting only the requests since the settled point before
    /// the last one: what the device sent in the last round, its settle
    /// included (`expect sent-in-round|never-sent-in-round`). A device that
    /// synced in an earlier round has its first downloads behind it.
    SentInRound(String, String, bool),
    /// Some current file on Hearth holds this content, under any name
    /// (a conflict copy's name carries a time, so it cannot be written).
    HearthHolds(String),
    /// What Hearth's own writes put into an entry's versions or trash
    /// holds this content, whatever its retention did since (R52: where
    /// a device's removal may count on Hearth).
    HearthKept(String),
    /// Some file at a real name on a device holds this content.
    DeviceHolds(String, String),
}

/// A whole scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    /// The seed (0 for a hand-written one): it also seeds every choice the
    /// runner makes that the ops leave open.
    pub seed: u64,
    /// The devices.
    pub devices: Vec<DeviceSpec>,
    /// The mounts besides home.
    pub mounts: Vec<MountSpec>,
    /// What happens.
    pub ops: Vec<Op>,
    /// Its acts are attempts that may rightly find nothing to act on (a
    /// name a volume or Hearth refuses to the person as well): set only
    /// by the names corpus's family, in code, never by a scenario's text.
    /// Every other named scenario must carry out each act it names
    /// (`RunConfig::require_acts`, review N25).
    pub acts_may_fail: bool,
    /// Hearth offers block transfer (contract 21; the header's `hearth
    /// blocks`). Off in every scenario written before it existed, so each
    /// replays as it did.
    pub blocks: bool,
    /// Hearth offers batches of small files (contract 22; the header's
    /// `hearth batch`). Off in every scenario written before it existed,
    /// so each replays with one request a file as it did.
    pub batch: bool,
}

/// Quotes a name: printable ASCII as is, `\\`, `\"`, everything else as
/// `\u{hex}`, so any name survives a round trip and is readable.
#[must_use]
pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            ' '..='~' => out.push(c),
            _ => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
        }
    }
    out.push('"');
    out
}

/// Reads one quoted name back (the reverse of `quote`).
///
/// # Errors
///
/// When the text is not exactly one quoted word.
pub fn unquote(s: &str) -> Result<String, String> {
    let s = s.trim();
    if !s.starts_with('"') {
        return Err(format!("not quoted: {s:?}"));
    }
    let mut ws = words(s)?;
    match (ws.pop(), ws.is_empty()) {
        (Some(w), true) => Ok(w),
        _ => Err(format!("more than one word: {s:?}")),
    }
}

/// Splits a line into words; quoted words are unquoted.
fn words(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cs = line.trim().chars().peekable();
    while let Some(&c) = cs.peek() {
        if c.is_whitespace() {
            cs.next();
            continue;
        }
        let mut w = String::new();
        if c == '"' {
            cs.next();
            loop {
                match cs.next() {
                    None => return Err("unclosed quote".into()),
                    Some('"') => break,
                    Some('\\') => match cs.next() {
                        Some('\\') => w.push('\\'),
                        Some('"') => w.push('"'),
                        Some('u') => {
                            if cs.next() != Some('{') {
                                return Err("bad \\u escape".into());
                            }
                            let hex: String = cs.by_ref().take_while(|c| *c != '}').collect();
                            let v = u32::from_str_radix(&hex, 16)
                                .map_err(|_| format!("bad hex {hex:?}"))?;
                            w.push(char::from_u32(v).ok_or(format!("not a character: {hex}"))?);
                        }
                        other => return Err(format!("bad escape {other:?}")),
                    },
                    Some(x) => w.push(x),
                }
            }
        } else {
            while let Some(&x) = cs.peek() {
                if x.is_whitespace() {
                    break;
                }
                w.push(x);
                cs.next();
            }
        }
        out.push(w);
    }
    Ok(out)
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

impl Scenario {
    /// The scenario as text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "{HEADER}");
        let _ = writeln!(out, "seed {}", self.seed);
        if self.blocks {
            let _ = writeln!(out, "hearth blocks");
        }
        if self.batch {
            let _ = writeln!(out, "hearth batch");
        }
        for d in &self.devices {
            let _ = writeln!(
                out,
                "device {} {} {:+}",
                quote(&d.name),
                d.volume.code(),
                d.utc_offset
            );
        }
        for m in &self.mounts {
            let _ = writeln!(
                out,
                "mount {} trash={} versions={} perms={} at-start={} kind={}",
                quote(&m.path),
                yes(m.trash),
                yes(m.versions),
                m.perms,
                yes(m.at_start),
                m.kind.word()
            );
        }
        let _ = writeln!(out, "---");
        for op in &self.ops {
            let _ = writeln!(out, "{}", op_text(op));
        }
        out
    }

    /// Reads the text form.
    ///
    /// # Errors
    ///
    /// The first line that is not of the format, with its number: an
    /// unknown word, a device the header does not name, a number that is
    /// not one.
    pub fn parse(text: &str) -> Result<Scenario, String> {
        let mut sc = Scenario {
            seed: 0,
            devices: Vec::new(),
            mounts: Vec::new(),
            ops: Vec::new(),
            acts_may_fail: false,
            blocks: false,
            batch: false,
        };
        let mut lines = text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty() && !l.trim().starts_with('#'));
        let version = match lines.next() {
            Some((_, l)) if l.trim() == HEADER => 2,
            Some((_, l)) if l.trim() == HEADER_V1 => 1,
            _ => return Err(format!("line 1: expected {HEADER:?} or {HEADER_V1:?}")),
        };
        let mut body = false;
        for (n, line) in lines {
            let at = |e: String| format!("line {}: {e}", n + 1);
            let ws = words(line).map_err(at)?;
            let w: Vec<&str> = ws.iter().map(String::as_str).collect();
            if body {
                sc.ops.push(parse_op(&w, &sc).map_err(at)?);
            } else {
                match w.as_slice() {
                    ["---"] => body = true,
                    ["seed", s] => {
                        sc.seed = s.parse().map_err(|_| at(format!("bad seed {s:?}")))?;
                    }
                    // Two devices of one name would be one in every act,
                    // and `web` is the web person's word (review N27).
                    ["device", name, ..]
                        if *name == "web" || sc.devices.iter().any(|d| d.name == *name) =>
                    {
                        return Err(at(format!("device name {name:?} is taken")));
                    }
                    ["device", name, vol, off] => sc.devices.push(DeviceSpec {
                        name: (*name).to_owned(),
                        volume: VolumeKind::from_code(vol)
                            .ok_or_else(|| at(format!("unknown volume {vol:?}")))?,
                        utc_offset: utc_offset(off).map_err(at)?,
                    }),
                    ["hearth", "blocks"] => sc.blocks = true,
                    ["hearth", "batch"] => sc.batch = true,
                    ["mount", path, rest @ ..] => {
                        sc.mounts
                            .push(parse_mount(path, rest, version).map_err(at)?);
                    }
                    _ => return Err(at(format!("unexpected {line:?} before ---"))),
                }
            }
        }
        if !body {
            return Err("no --- line".into());
        }
        Ok(sc)
    }

    /// Whether a device of this name takes part.
    #[must_use]
    pub fn has_device(&self, name: &str) -> bool {
        self.devices.iter().any(|d| d.name == name)
    }
}

/// A device's time zone in seconds from UTC, as the header writes it:
/// refused outside what any zone is (UTC-12 to UTC+14), so that no
/// offset is ever taken for another (review N21).
fn utc_offset(text: &str) -> Result<i64, String> {
    const ZONES: std::ops::RangeInclusive<i64> = -12 * 3600..=14 * 3600;
    match text.parse::<i64>() {
        Ok(s) if ZONES.contains(&s) => Ok(s),
        _ => Err(format!(
            "bad offset {text:?}: seconds from UTC, -43200 to +50400"
        )),
    }
}

fn parse_mount(path: &str, rest: &[&str], version: u8) -> Result<MountSpec, String> {
    let mut m = MountSpec {
        path: path.to_owned(),
        kind: StorageKind::Share,
        trash: true,
        versions: true,
        perms: 31,
        at_start: true,
    };
    let mut seen = Vec::new();
    for kv in rest {
        let (k, v) = kv
            .split_once('=')
            .ok_or(format!("expected key=value, got {kv:?}"))?;
        let flag = || match v {
            "yes" => Ok(true),
            "no" => Ok(false),
            _ => Err(format!("{k} must be yes or no")),
        };
        match k {
            "trash" => m.trash = flag()?,
            "versions" => m.versions = flag()?,
            "perms" => m.perms = v.parse().map_err(|_| format!("bad perms {v:?}"))?,
            "at-start" => m.at_start = flag()?,
            "kind" if version >= 2 => {
                m.kind = StorageKind::from_word(v).ok_or(format!(
                    "kind must be share, team, library, external or remote, not {v:?}"
                ))?;
            }
            _ => return Err(format!("unknown mount key {k:?}")),
        }
        seen.push(k);
    }
    // One explicit setting per thing: every key is written, the kind too
    // from version 2.
    let keys: &[&str] = if version >= 2 {
        &["trash", "versions", "perms", "at-start", "kind"]
    } else {
        &["trash", "versions", "perms", "at-start"]
    };
    for k in keys {
        if !seen.contains(k) {
            return Err(format!("mount needs {k}="));
        }
    }
    // An outside storage may have a trash and versions or not (R56, the
    // contract's changelog (u), 2026-12-06): the computer's trash keeps
    // what Hearth replaces there without versions or removes without a
    // trash, so both kinds of outside mount are written.
    Ok(m)
}

#[allow(clippy::too_many_lines)] // the reader: one arm per word of the scenario format
fn parse_op(w: &[&str], sc: &Scenario) -> Result<Op, String> {
    let device = |d: &str| {
        if sc.has_device(d) {
            Ok(d.to_owned())
        } else {
            Err(format!("unknown device {d:?}"))
        }
    };
    let num = |s: &str| s.parse::<u32>().map_err(|_| format!("bad number {s:?}"));
    Ok(match w {
        ["settle"] => Op::Settle,
        ["run", n] => Op::Run(num(n)?),
        // Time passing is the world's act (`Admin::Wait`), written as the
        // model's format writes it, so one text serves both readers.
        ["wait", n] => Op::Admin(Admin::Wait(
            n.parse().map_err(|_| format!("bad seconds {n:?}"))?,
        )),
        ["expect", rest @ ..] => {
            let item = |w: &[&str]| match w {
                ["file", c] => Ok(Item::File(content_token(c)?)),
                ["folder"] => Ok(Item::Folder),
                ["absent"] => Ok(Item::Absent),
                _ => Err(format!(
                    "expected file <content>, folder or absent, got {w:?}"
                )),
            };
            let s = |x: &str| x.to_owned();
            Op::Expect(match rest {
                ["hearth", p, what @ ..] => Expect::Hearth(s(p), item(what)?),
                ["trash", c] => Expect::Trash(content_token(c)?, true),
                ["no-trash", c] => Expect::Trash(content_token(c)?, false),
                ["computer-trash", d, c] => {
                    Expect::ComputerTrash(device(d)?, content_token(c)?, true)
                }
                ["not-computer-trash", d, c] => {
                    Expect::ComputerTrash(device(d)?, content_token(c)?, false)
                }
                ["recovered", d, c] => Expect::Recovered(device(d)?, content_token(c)?, true),
                ["not-recovered", d, c] => Expect::Recovered(device(d)?, content_token(c)?, false),
                ["engine-folder-clean", d] => Expect::EngineFolderClean(device(d)?),
                ["listed", d, p, kind] => Expect::Listed(device(d)?, s(p), s(kind)),
                ["lists-nothing", d] => Expect::ListsNothing(device(d)?),
                ["hearth-ids-unique"] => Expect::HearthIdsUnique(true),
                ["hearth-id-reused"] => Expect::HearthIdsUnique(false),
                ["epochs-renewed"] => Expect::EpochsRenewed,
                ["paused", d, why] => Expect::Paused(device(d)?, s(why)),
                ["never-sent", d, name] => Expect::Sent(device(d)?, s(name), false),
                ["sent", d, name] => Expect::Sent(device(d)?, s(name), true),
                ["never-sent-in-round", d, name] => Expect::SentInRound(device(d)?, s(name), false),
                ["sent-in-round", d, name] => Expect::SentInRound(device(d)?, s(name), true),
                ["hearth-holds", c] => Expect::HearthHolds(content_token(c)?),
                ["hearth-kept", c] => Expect::HearthKept(content_token(c)?),
                ["device-holds", d, c] => Expect::DeviceHolds(device(d)?, content_token(c)?),
                ["device", d, p, what @ ..] => Expect::Device(device(d)?, s(p), item(what)?),
                _ => return Err(format!("unknown expectation {rest:?}")),
            })
        }
        ["confirm", d] => Op::Confirm { device: device(d)? },
        [d, "allow-mount", p] => Op::AllowMount {
            device: device(d)?,
            path: (*p).to_owned(),
        },
        ["remove", d, p] => Op::Remove {
            device: device(d)?,
            path: (*p).to_owned(),
        },
        ["admin", rest @ ..] => Op::Admin(match rest {
            ["share-arrive", p] => Admin::ShareArrive((*p).to_owned()),
            ["share-leave", p] => Admin::ShareLeave((*p).to_owned()),
            ["restore"] => Admin::Restore,
            ["restart"] => Admin::Restart,
            ["cursor-expire"] => Admin::CursorExpire,
            ["empty-trash"] => Admin::EmptyTrash,
            ["refuse", p, code] => Admin::Refuse(
                (*p).to_owned(),
                RefuseCode::from_word(code).ok_or(format!("unknown refusal {code:?}"))?,
            ),
            ["unrefuse", p] => Admin::Unrefuse((*p).to_owned()),
            ["new-instance"] => Admin::NewInstance,
            ["new-instance", "empty"] => Admin::NewInstanceEmpty,
            ["restore-by-hand"] => Admin::RestoreByHand,
            ["restore-unseen"] => Admin::RestoreUnseen,
            ["share-move", a, b] => Admin::ShareMove((*a).to_owned(), (*b).to_owned()),
            ["share-perms", p, n] => Admin::SharePerms(
                (*p).to_owned(),
                n.parse().map_err(|_| format!("bad perms {n:?}"))?,
            ),
            ["maintenance", "on"] => Admin::Maintenance(true),
            ["maintenance", "off"] => Admin::Maintenance(false),
            ["quota", n] => Admin::Quota(n.parse().map_err(|_| format!("bad quota {n:?}"))?),
            ["mount-move", m, to] => Admin::MountMove((*m).to_owned(), (*to).to_owned()),
            ["e2ee-required", "on"] => Admin::E2eeRequired(true),
            ["e2ee-required", "off"] => Admin::E2eeRequired(false),
            ["e2ee-default"] => Admin::E2eeDefault,
            ["backend-change", p, c] => Admin::BackendChange((*p).to_owned(), content_token(c)?),
            ["hash-all"] => Admin::HashAll,
            ["backend-edit", p, c] => Admin::BackendEdit((*p).to_owned(), content_token(c)?),
            ["backend-delete", p] => Admin::BackendDelete((*p).to_owned()),
            ["backend-retype", p, c] => Admin::BackendRetype((*p).to_owned(), content_token(c)?),
            ["backend-rename", a, b] => Admin::BackendRename((*a).to_owned(), (*b).to_owned()),
            ["scan"] => Admin::Scan,
            ["legacy-name", p] => Admin::LegacyName((*p).to_owned()),
            ["storage-down", p] => Admin::StorageDown((*p).to_owned()),
            ["storage-up", p] => Admin::StorageUp((*p).to_owned()),
            ["share-top-rename", p, n] => Admin::ShareTopRename((*p).to_owned(), (*n).to_owned()),
            _ => return Err(format!("unknown admin op {rest:?}")),
        }),
        ["fault", d, rest @ ..] => Op::Fault {
            device: device(d)?,
            fault: match rest {
                ["offline"] => Fault::Offline,
                ["online"] => Fault::Online,
                ["drop", n] => Fault::Drop(num(n)?),
                ["stall", n] => Fault::Stall(num(n)?),
                ["lose-answer", n] => Fault::LoseAnswer(num(n)?),
                ["crash", n] => Fault::Crash(num(n)?),
                ["disk-full", n] => Fault::DiskFull(num(n)?),
                ["deny", p] => Fault::Deny((*p).to_owned()),
                ["deny-end", p] => Fault::DenyEnd((*p).to_owned()),
                ["read-only", p] => Fault::ReadOnly((*p).to_owned()),
                ["skew", s] => Fault::Skew(s.parse().map_err(|_| format!("bad skew {s:?}"))?),
                ["reboot", n] => {
                    Fault::Reboot(n.parse().map_err(|_| format!("bad seconds {n:?}"))?)
                }
                ["reuse-number"] => Fault::ReuseNumber,
                ["flush-refused"] => Fault::FlushRefused,
                ["corrupt", n] => Fault::Corrupt(num(n)?),
                ["root-vanish"] => Fault::RootVanish,
                ["edit-after-rename", n, c] => Fault::EditAfterRename(num(n)?, content_token(c)?),
                ["root-vanish-at", n] => Fault::RootVanishAt(num(n)?),
                ["root-back"] => Fault::RootBack,
                ["root-replaced"] => Fault::RootReplaced,
                ["db-deleted"] => Fault::DbDeleted,
                ["power-cut", n] => Fault::PowerCut(num(n)?),
                ["store-cut", n] => Fault::StoreCut(num(n)?),
                ["db-cut", n] => Fault::DbCut(num(n)?),
                ["kill-at-request", n] => Fault::KillAtRequest(num(n)?),
                ["power-cut-at-request", n] => Fault::PowerCutAtRequest(num(n)?),
                ["throttle", n] => Fault::Throttle(num(n)?),
                ["server-error", n] => Fault::ServerError(num(n)?),
                ["unavailable", n] => Fault::Unavailable(num(n)?),
                ["duplicate", n] => Fault::Duplicate(num(n)?),
                ["bitrot", n] => Fault::Bitrot(num(n)?),
                ["in-use", p] => Fault::InUse((*p).to_owned()),
                ["in-use-end", p] => Fault::InUseEnd((*p).to_owned()),
                ["watcher-overflow"] => Fault::WatcherOverflow,
                ["watcher-miss"] => Fault::WatcherMiss,
                ["watcher-miss-entered"] => Fault::WatcherMissEntered,
                ["scans-confirm"] => Fault::ScansConfirm,
                ["network-change"] => Fault::NetworkChange,
                ["restore-under-write"] => Fault::RestoreUnderWrite,
                ["signed-out"] => Fault::SignedOut,
                ["revoked"] => Fault::Revoked,
                ["client-refused"] => Fault::ClientRefused,
                ["account-disabled"] => Fault::AccountDisabled,
                ["api-unsupported"] => Fault::ApiUnsupported,
                ["served"] => Fault::Served,
                ["draining", n] => Fault::Draining(num(n)?),
                ["corrupt-upload", n] => Fault::CorruptUpload(num(n)?),
                ["change-during-read", p, c] => {
                    Fault::ChangeDuringRead((*p).to_owned(), content_token(c)?)
                }
                ["after-crash", n, k, old, new] => {
                    let kind = RaceKind::parse(k)?;
                    if !matches!(
                        kind,
                        RaceKind::Edit | RaceKind::Remake | RaceKind::RemakeFull
                    ) {
                        return Err(format!("after-crash does not take {k:?}"));
                    }
                    Fault::AfterCrash(num(n)?, kind, (*old).to_owned(), (*new).to_owned())
                }
                ["place-at-copy", "file", p] => Fault::PlaceAtCopy(false, (*p).to_owned()),
                ["place-at-copy", "folder", p] => Fault::PlaceAtCopy(true, (*p).to_owned()),
                ["place", "file", p, n] => Fault::Place(false, (*p).to_owned(), num(n)?),
                ["place", "folder", p, n] => Fault::Place(true, (*p).to_owned(), num(n)?),
                ["volume-changed"] => Fault::VolumeChanged,
                ["no-trash"] => Fault::NoTrash,
                ["no-trash", p] => Fault::NoTrashBelow((*p).to_owned()),
                ["crash-db-lost", n] => Fault::CrashDbLost(num(n)?),
                ["race", k, n] => Fault::Race(RaceKind::parse(k)?, num(n)?, RaceOrder::Late),
                ["race", k, n, "then-scan"] => {
                    Fault::Race(RaceKind::parse(k)?, num(n)?, RaceOrder::ThenScan)
                }
                _ => return Err(format!("unknown fault {rest:?}")),
            },
        },
        [who, verb, args @ ..] => {
            let side = if *who == "web" {
                Side::Web
            } else {
                Side::Device(device(who)?)
            };
            let s = |x: &str| x.to_owned();
            let act = match (*verb, args) {
                ("create", [p, c]) => Act::Create {
                    path: s(p),
                    content: content_token(c)?,
                },
                ("edit", [p, c]) => Act::Edit {
                    path: s(p),
                    content: content_token(c)?,
                },
                ("mkdir", [p]) => Act::Mkdir { path: s(p) },
                ("rename", [a, b]) => Act::Rename {
                    from: s(a),
                    to: s(b),
                },
                ("delete", [p]) => Act::Delete { path: s(p) },
                ("copy", [a, b]) => Act::Copy {
                    from: s(a),
                    to: s(b),
                },
                ("retype", [p, c]) => Act::Retype {
                    path: s(p),
                    content: content_token(c)?,
                },
                ("symlink", [p, t]) => Act::Symlink {
                    path: s(p),
                    target: s(t),
                },
                ("touch", [p, w]) if ["zero", "future", "past"].contains(w) => Act::Touch {
                    path: s(p),
                    when: s(w),
                },
                ("restore", [p]) if side == Side::Web => Act::Restore { path: s(p) },
                _ => return Err(format!("unknown act {verb:?} {args:?}")),
            };
            Op::Person { side, act }
        }
        _ => return Err(format!("unknown op {w:?}")),
    })
}

/// One op as one line.
#[allow(clippy::too_many_lines)] // the writer: one arm per word of the scenario format
#[must_use]
pub fn op_text(op: &Op) -> String {
    match op {
        Op::Person { side, act } => {
            let who = match side {
                Side::Device(d) => quote(d),
                Side::Web => "web".into(),
            };
            match act {
                Act::Create { path, content } => format!("{who} create {} {content}", quote(path)),
                Act::Edit { path, content } => format!("{who} edit {} {content}", quote(path)),
                Act::Mkdir { path } => format!("{who} mkdir {}", quote(path)),
                Act::Rename { from, to } => format!("{who} rename {} {}", quote(from), quote(to)),
                Act::Delete { path } => format!("{who} delete {}", quote(path)),
                Act::Copy { from, to } => format!("{who} copy {} {}", quote(from), quote(to)),
                Act::Retype { path, content } => format!("{who} retype {} {content}", quote(path)),
                Act::Symlink { path, target } => {
                    format!("{who} symlink {} {}", quote(path), quote(target))
                }
                Act::Touch { path, when } => format!("{who} touch {} {when}", quote(path)),
                Act::Restore { path } => format!("{who} restore {}", quote(path)),
            }
        }
        Op::Admin(a) => match a {
            Admin::ShareArrive(p) => format!("admin share-arrive {}", quote(p)),
            Admin::ShareLeave(p) => format!("admin share-leave {}", quote(p)),
            Admin::Restore => "admin restore".into(),
            Admin::Restart => "admin restart".into(),
            Admin::CursorExpire => "admin cursor-expire".into(),
            Admin::EmptyTrash => "admin empty-trash".into(),
            Admin::Refuse(p, c) => format!("admin refuse {} {}", quote(p), c.word()),
            Admin::Unrefuse(p) => format!("admin unrefuse {}", quote(p)),
            Admin::NewInstance => "admin new-instance".into(),
            Admin::NewInstanceEmpty => "admin new-instance empty".into(),
            Admin::RestoreByHand => "admin restore-by-hand".into(),
            Admin::RestoreUnseen => "admin restore-unseen".into(),
            Admin::ShareMove(a, b) => format!("admin share-move {} {}", quote(a), quote(b)),
            Admin::SharePerms(p, n) => format!("admin share-perms {} {n}", quote(p)),
            Admin::Maintenance(on) => {
                format!("admin maintenance {}", if *on { "on" } else { "off" })
            }
            Admin::Wait(n) => format!("wait {n}"),
            Admin::Quota(n) => format!("admin quota {n}"),
            Admin::E2eeRequired(on) => {
                format!("admin e2ee-required {}", if *on { "on" } else { "off" })
            }
            Admin::E2eeDefault => "admin e2ee-default".to_owned(),
            Admin::MountMove(m, to) => format!("admin mount-move {} {}", quote(m), quote(to)),
            Admin::BackendChange(p, c) => format!("admin backend-change {} {c}", quote(p)),
            Admin::HashAll => "admin hash-all".into(),
            Admin::BackendDelete(p) => format!("admin backend-delete {}", quote(p)),
            Admin::BackendEdit(p, c) => format!("admin backend-edit {} {c}", quote(p)),
            Admin::BackendRetype(p, c) => format!("admin backend-retype {} {c}", quote(p)),
            Admin::BackendRename(a, b) => {
                format!("admin backend-rename {} {}", quote(a), quote(b))
            }
            Admin::Scan => "admin scan".into(),
            Admin::LegacyName(p) => format!("admin legacy-name {}", quote(p)),
            Admin::StorageDown(p) => format!("admin storage-down {}", quote(p)),
            Admin::StorageUp(p) => format!("admin storage-up {}", quote(p)),
            Admin::ShareTopRename(p, n) => {
                format!("admin share-top-rename {} {}", quote(p), quote(n))
            }
        },
        Op::Fault { device, fault } => {
            let d = quote(device);
            match fault {
                Fault::Offline => format!("fault {d} offline"),
                Fault::Online => format!("fault {d} online"),
                Fault::Drop(n) => format!("fault {d} drop {n}"),
                Fault::Stall(n) => format!("fault {d} stall {n}"),
                Fault::LoseAnswer(n) => format!("fault {d} lose-answer {n}"),
                Fault::Crash(n) => format!("fault {d} crash {n}"),
                Fault::DiskFull(n) => format!("fault {d} disk-full {n}"),
                Fault::Deny(p) => format!("fault {d} deny {}", quote(p)),
                Fault::DenyEnd(p) => format!("fault {d} deny-end {}", quote(p)),
                Fault::ReadOnly(p) => format!("fault {d} read-only {}", quote(p)),
                Fault::Skew(s) => format!("fault {d} skew {s:+}"),
                Fault::Reboot(n) => format!("fault {d} reboot {n}"),
                Fault::ReuseNumber => format!("fault {d} reuse-number"),
                Fault::FlushRefused => format!("fault {d} flush-refused"),
                Fault::Corrupt(n) => format!("fault {d} corrupt {n}"),
                Fault::RootVanish => format!("fault {d} root-vanish"),
                Fault::EditAfterRename(n, c) => format!("fault {d} edit-after-rename {n} {c}"),
                Fault::RootVanishAt(n) => format!("fault {d} root-vanish-at {n}"),
                Fault::RootBack => format!("fault {d} root-back"),
                Fault::RootReplaced => format!("fault {d} root-replaced"),
                Fault::DbDeleted => format!("fault {d} db-deleted"),
                Fault::PowerCut(n) => format!("fault {d} power-cut {n}"),
                Fault::StoreCut(n) => format!("fault {d} store-cut {n}"),
                Fault::DbCut(n) => format!("fault {d} db-cut {n}"),
                Fault::KillAtRequest(n) => format!("fault {d} kill-at-request {n}"),
                Fault::PowerCutAtRequest(n) => format!("fault {d} power-cut-at-request {n}"),
                Fault::Throttle(n) => format!("fault {d} throttle {n}"),
                Fault::ServerError(n) => format!("fault {d} server-error {n}"),
                Fault::Unavailable(n) => format!("fault {d} unavailable {n}"),
                Fault::Duplicate(n) => format!("fault {d} duplicate {n}"),
                Fault::Bitrot(n) => format!("fault {d} bitrot {n}"),
                Fault::InUse(p) => format!("fault {d} in-use {}", quote(p)),
                Fault::InUseEnd(p) => format!("fault {d} in-use-end {}", quote(p)),
                Fault::WatcherOverflow => format!("fault {d} watcher-overflow"),
                Fault::WatcherMiss => format!("fault {d} watcher-miss"),
                Fault::WatcherMissEntered => format!("fault {d} watcher-miss-entered"),
                Fault::ScansConfirm => format!("fault {d} scans-confirm"),
                Fault::NetworkChange => format!("fault {d} network-change"),
                Fault::RestoreUnderWrite => format!("fault {d} restore-under-write"),
                Fault::SignedOut => format!("fault {d} signed-out"),
                Fault::Revoked => format!("fault {d} revoked"),
                Fault::ClientRefused => format!("fault {d} client-refused"),
                Fault::AccountDisabled => format!("fault {d} account-disabled"),
                Fault::ApiUnsupported => format!("fault {d} api-unsupported"),
                Fault::Served => format!("fault {d} served"),
                Fault::Draining(n) => format!("fault {d} draining {n}"),
                Fault::CorruptUpload(n) => format!("fault {d} corrupt-upload {n}"),
                Fault::ChangeDuringRead(p, c) => {
                    format!("fault {d} change-during-read {} {c}", quote(p))
                }
                Fault::AfterCrash(n, k, old, new) => format!(
                    "fault {d} after-crash {n} {} {} {}",
                    k.word(),
                    quote(old),
                    quote(new)
                ),
                Fault::PlaceAtCopy(folder, p) => format!(
                    "fault {d} place-at-copy {} {}",
                    if *folder { "folder" } else { "file" },
                    quote(p)
                ),
                Fault::Place(folder, p, n) => format!(
                    "fault {d} place {} {} {n}",
                    if *folder { "folder" } else { "file" },
                    quote(p)
                ),
                Fault::VolumeChanged => format!("fault {d} volume-changed"),
                Fault::NoTrash => format!("fault {d} no-trash"),
                Fault::NoTrashBelow(p) => format!("fault {d} no-trash {}", quote(p)),
                Fault::CrashDbLost(n) => format!("fault {d} crash-db-lost {n}"),
                Fault::Race(k, n, RaceOrder::Late) => format!("fault {d} race {} {n}", k.word()),
                Fault::Race(k, n, RaceOrder::ThenScan) => {
                    format!("fault {d} race {} {n} then-scan", k.word())
                }
            }
        }
        Op::Confirm { device } => format!("confirm {}", quote(device)),
        Op::AllowMount { device, path } => {
            format!("{} allow-mount {}", quote(device), quote(path))
        }
        Op::Remove { device, path } => format!("remove {} {}", quote(device), quote(path)),
        Op::Settle => "settle".into(),
        Op::Run(n) => format!("run {n}"),
        Op::Expect(e) => {
            let item = |i: &Item| match i {
                Item::File(c) => format!("file {c}"),
                Item::Folder => "folder".to_owned(),
                Item::Absent => "absent".to_owned(),
            };
            match e {
                Expect::Hearth(p, i) => format!("expect hearth {} {}", quote(p), item(i)),
                Expect::Trash(c, true) => format!("expect trash {c}"),
                Expect::Trash(c, false) => format!("expect no-trash {c}"),
                Expect::Device(d, p, i) => {
                    format!("expect device {} {} {}", quote(d), quote(p), item(i))
                }
                Expect::ComputerTrash(d, c, true) => {
                    format!("expect computer-trash {} {c}", quote(d))
                }
                Expect::ComputerTrash(d, c, false) => {
                    format!("expect not-computer-trash {} {c}", quote(d))
                }
                Expect::Recovered(d, c, true) => format!("expect recovered {} {c}", quote(d)),
                Expect::Recovered(d, c, false) => {
                    format!("expect not-recovered {} {c}", quote(d))
                }
                Expect::EngineFolderClean(d) => format!("expect engine-folder-clean {}", quote(d)),
                Expect::Listed(d, p, k) => format!("expect listed {} {} {k}", quote(d), quote(p)),
                Expect::ListsNothing(d) => format!("expect lists-nothing {}", quote(d)),
                Expect::HearthIdsUnique(true) => "expect hearth-ids-unique".into(),
                Expect::HearthIdsUnique(false) => "expect hearth-id-reused".into(),
                Expect::EpochsRenewed => "expect epochs-renewed".into(),
                Expect::Paused(d, why) => format!("expect paused {} {why}", quote(d)),
                Expect::Sent(d, n, false) => format!("expect never-sent {} {n}", quote(d)),
                Expect::SentInRound(d, n, false) => {
                    format!("expect never-sent-in-round {} {n}", quote(d))
                }
                Expect::SentInRound(d, n, true) => format!("expect sent-in-round {} {n}", quote(d)),
                Expect::Sent(d, n, true) => format!("expect sent {} {n}", quote(d)),
                Expect::HearthHolds(c) => format!("expect hearth-holds {c}"),
                Expect::HearthKept(c) => format!("expect hearth-kept {c}"),
                Expect::DeviceHolds(d, c) => format!("expect device-holds {} {c}", quote(d)),
            }
        }
    }
}

/// A content token as the format writes it, `c` and a number (`c0` is the
/// empty file); any other word is refused, never read as a content
/// (review N27: `c1O` was one).
fn content_token(c: &str) -> Result<String, String> {
    let digits = c.strip_prefix('c').unwrap_or_default();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{c:?} is not a content (c and a number)"));
    }
    Ok(c.to_owned())
}

/// The bytes a content token stands for: deterministic, distinct per
/// token; `c0` is empty; about one token in eight is larger than the
/// simulated Hearth's one-request limit.
#[must_use]
pub fn content_bytes(token: &str) -> Vec<u8> {
    if token == "c0" {
        return Vec::new();
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in token.as_bytes() {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let size = if h.is_multiple_of(8) {
        20_000 + (h >> 8) % 30_000
    } else {
        1 + (h >> 8) % 1500
    };
    let mut out = format!("{token}\n").into_bytes();
    let mut x = h;
    while (out.len() as u64) < size {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        out.push(b'a' + (x >> 59) as u8);
    }
    out.truncate(crate::index_of(size.max(token.len() as u64 + 1)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::assert_none;

    #[test]
    fn text_round_trips_with_nasty_names() {
        let text = format!(
            "{HEADER_V1}\nseed 9\ndevice \"Lap\" ntfs +3600\nmount \"Team\" trash=no versions=yes perms=1 at-start=yes\n---\n\
             \"Lap\" create {} c1\nweb rename \"a\" \"b\"\nfault \"Lap\" power-cut 3\nadmin quota 100\nrun 4\n\
             web restore \"a\"\nadmin refuse \"Team/x\" forbidden\nadmin new-instance empty\nadmin restore-by-hand\n\
             admin share-move \"Team\" \"Crew\"\nadmin share-perms \"Crew\" 1\nadmin maintenance on\nwait 604800\n\
             fault \"Lap\" network-change\nfault \"Lap\" signed-out\nfault \"Lap\" served\nfault \"Lap\" draining 2\n\
             fault \"Lap\" corrupt-upload 1\nfault \"Lap\" change-during-read \"a b\" c7\nfault \"Lap\" volume-changed\nfault \"Lap\" crash-db-lost 3\nfault \"Lap\" race remake 2\nfault \"Lap\" race rename 3 then-scan\n\
             admin backend-delete \"a\"\nadmin backend-retype \"a b\" c9\nadmin storage-down \"Crew\"\nadmin storage-up \"\"\n\
             admin share-top-rename \"Crew\" \"Their name\"\nadmin backend-edit \"a\" c8\nfault \"Lap\" no-trash\nfault \"Lap\" no-trash \"Team/old\"\n\
             remove \"Lap\" \"a b\"\nsettle\n\
             expect hearth \"a b\" file c7\nexpect hearth \"d\" folder\nexpect hearth \"x\" absent\nexpect trash c1\n\
             expect no-trash c2\nexpect device \"Lap\" \"a\" absent\nexpect computer-trash \"Lap\" c1\nexpect not-computer-trash \"Lap\" c2\nexpect recovered \"Lap\" c1\nexpect not-recovered \"Lap\" c2\nexpect engine-folder-clean \"Lap\"\n\
             expect listed \"Lap\" \"x.hearthtmp\" NameNotHoldable\nexpect lists-nothing \"Lap\"\nexpect paused \"Lap\" root\nexpect hearth-ids-unique\nexpect hearth-id-reused\nexpect epochs-renewed\nadmin restore-unseen\n\
             expect never-sent \"Lap\" delete-folder\nexpect never-sent-in-round \"Lap\" read\nexpect sent-in-round \"Lap\" move\nexpect sent \"Lap\" upload-abort\nexpect hearth-holds c3\nexpect hearth-kept c3\n\
             expect device-holds \"Lap\" c3\n",
            quote("Cafe\u{301} \"x\"\\.txt")
        );
        let sc = Scenario::parse(&text).unwrap();
        assert_eq!(Scenario::parse(&sc.to_text()).unwrap(), sc);
        assert_eq!(
            sc.ops[0],
            Op::Person {
                side: Side::Device("Lap".into()),
                act: Act::Create {
                    path: "Cafe\u{301} \"x\"\\.txt".into(),
                    content: "c1".into()
                }
            }
        );
    }

    /// Finding 24: nothing misspelt runs as something else.
    #[test]
    fn the_reader_refuses_what_it_does_not_know() {
        let head = format!("{HEADER}\ndevice \"Lap\" ext4 +0\n---\n");
        for line in [
            "admin refuse \"a\" forbiden",
            "fault \"Desk\" offline",
            "\"Desk\" create \"a\" c1",
            "fault \"Lap\" power-cut many",
            "\"Lap\" restore \"a\"",
            "admin maintenance perhaps",
            "fault \"Lap\" sleep",
            "expect hearth \"a\" file",
            "expect computer-trash \"Desk\" c1",
            "expect held \"Lap\" c1",
            "expect nothing",
            // Review N27: a misspelt content is no content.
            "\"Lap\" create \"a\" c1O",
            "web edit \"a\" x",
            "expect hearth-holds c",
        ] {
            assert!(
                Scenario::parse(&format!("{head}{line}\n")).is_err(),
                "{line} must be refused"
            );
        }
        // Review N27: two devices of one name, and a device named `web`.
        for devices in [
            "device \"Lap\" ext4 +0\ndevice \"Lap\" ntfs +0\n",
            "device \"web\" ext4 +0\n",
        ] {
            assert!(
                Scenario::parse(&format!("{HEADER}\n{devices}---\n")).is_err(),
                "{devices} must be refused"
            );
        }
        // A time zone no zone has (review N21).
        let far = format!("{HEADER}\ndevice \"Lap\" ext4 +90000\n---\n");
        assert!(
            Scenario::parse(&far).is_err(),
            "an offset of 25 hours must be refused"
        );
        assert_eq!(unquote("\"a\\u{e9} b\"").unwrap(), "a\u{e9} b");
        assert!(unquote("plain").is_err());
        assert!(unquote("\"a\" \"b\"").is_err());
    }

    #[test]
    fn contents_are_stable_and_some_are_large() {
        assert_eq!(content_bytes("c5"), content_bytes("c5"));
        assert_none(&content_bytes("c0"));
        assert!((1..200).any(|i| content_bytes(&format!("c{i}")).len() > 16 << 10));
    }
}
