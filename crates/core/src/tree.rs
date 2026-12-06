//! The rows of the state database (docs/sync.md 3.2), as plain values.
//!
//! The three pictures of an item are three rows keyed by its node: what
//! Hearth last reported (`RemoteRow`), what the disk last showed
//! (`LocalRow`), and the base both sides last agreed on (`SyncedRow`).
//! Rows hold no path strings: a path is the chain of parents, so a rename
//! of a folder with a hundred thousand files changes one row.
//!
//! These types are shared by both store implementations and by the core;
//! they carry no behaviour beyond small accessors, so the store crate can
//! map them to columns one to one.

use crate::ids::{
    ConflictId, Cursor, Etag, FileId, Hash, Kind, MountId, NodeId, OpId, Perms, RecoveredId,
    RemoteId,
};
use crate::names::{LocalName, LocalPath, NameKey};

/// The kind of mount (sync-api.md 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MountKind {
    /// The person's own files.
    Home,
    /// A share they received.
    Share,
    /// A team folder.
    Team,
    /// A site library.
    Library,
    /// External storage (a delete there is final; renames may look like
    /// delete plus create).
    External,
    /// A share from another server.
    Remote,
}

impl MountKind {
    /// The contract's word for it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            MountKind::Home => "home",
            MountKind::Share => "share",
            MountKind::Team => "team",
            MountKind::Library => "library",
            MountKind::External => "external",
            MountKind::Remote => "remote",
        }
    }

    /// From the contract's word; none for a word this version does not
    /// know (the engine then leaves the mount alone and lists it).
    #[must_use]
    pub fn parse(s: &str) -> Option<MountKind> {
        Some(match s {
            "home" => MountKind::Home,
            "share" => MountKind::Share,
            "team" => MountKind::Team,
            "library" => MountKind::Library,
            "external" => MountKind::External,
            "remote" => MountKind::Remote,
            _ => return None,
        })
    }
}

/// Why a mount is being listed from the start (sync-api.md 6.4, 6.8). The
/// reason decides what an entry the engine holds but the listing lacks
/// means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ListReason {
    /// The first sync of the mount: nothing is held yet.
    First,
    /// `cursor_expired` with reason `retention`: a missing entry was
    /// removed on Hearth while the device was away.
    Retention,
    /// The mounts list changed so that entries may have passed between
    /// mounts of one storage (sync-api.md 4): an entry the listing lacks
    /// may have moved to another mount, so it is held as departed and
    /// resolved by contract 6.6 rule 7.
    Relist,
    /// `epoch`, `ahead` or `invalid`, a database without state, or a new
    /// instance the person confirmed: Hearth's past cannot be trusted, so
    /// a missing entry means nothing and the base is forgotten; local
    /// files are uploaded again, never deleted (sync-api.md 6.8).
    Untrusted,
}

/// A whole-mount listing in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// Why it runs.
    pub reason: ListReason,
    /// The page to ask for next; none for the first page.
    pub page: Option<String>,
    /// The cursor the first page gave (the same on every page).
    pub cursor: Option<Cursor>,
    /// The mark put on every remote row this listing delivers, so rows it
    /// did not deliver can be found at the end.
    pub generation: u64,
}

/// One mount the person has (sync-api.md 4), as the engine keeps it.
// A mount's flags as the contract gives them (4), and the engine's own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountRow {
    /// Hearth's id of the mount.
    pub id: MountId,
    /// Home, share, team folder...
    pub kind: MountKind,
    /// The storage key; sequence numbers are per storage.
    pub storage: String,
    /// The storage's restore epoch.
    pub epoch: String,
    /// The id of the entry at the mount's top.
    pub root_remote: RemoteId,
    /// The node of that entry.
    pub root_node: NodeId,
    /// Where the mount sits under the sync root (empty for home).
    pub local_path: Vec<String>,
    /// The person's rights in the mount.
    pub perms: Perms,
    /// The key of whoever a write here counts against (sync-api.md 4,
    /// R35): compared for equality only, with another mount's or with a
    /// 507's `details.owner`.
    pub owner: String,
    /// The owner's name for showing; never compared.
    pub owner_name: String,
    /// Deletes go to Hearth's trash.
    pub trash: bool,
    /// Replaced content is kept as a version.
    pub versions: bool,
    /// Hearth says to ask before syncing (external and remote mounts).
    pub prompt_ask: bool,
    /// The person chose to sync it (true for `always` mounts).
    pub selected: bool,
    /// The cursor durably applied; none before the first full listing.
    pub cursor: Option<Cursor>,
    /// A whole-mount listing in progress, if any.
    pub listing: Option<Listing>,
    /// The last feed answer said `more: false` (contract 6.6 rule 7).
    pub caught_up: bool,
    /// The feed round counter at the last request that answered
    /// `more: false`; departed entries are resolved against it.
    pub caught_up_round: u64,
}

impl MountRow {
    /// Whether this is a mount that left Hearth's list (R6): its folder
    /// stays on disk, shut out of sync, and the row is kept so that the
    /// same mount coming back is recognised. (A mount Hearth said to ask
    /// about, not chosen yet, still has its first listing pending.)
    #[must_use]
    pub fn has_left(&self) -> bool {
        !self.selected && self.cursor.is_none() && self.listing.is_none()
    }
}

/// The remote picture of one entry: what Hearth last reported (sync-api.md
/// 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRow {
    /// The node it belongs to.
    pub node: NodeId,
    /// Hearth's id.
    pub id: RemoteId,
    /// The mount it was delivered through.
    pub mount: MountId,
    /// The holding folder's id; none for a mount's root.
    pub parent: Option<RemoteId>,
    /// The name as stored: NFC, exact case.
    pub name: String,
    /// File or folder.
    pub kind: Kind,
    /// Bytes, for files.
    pub size: u64,
    /// Modification time in microseconds (people and other tools only).
    pub mtime_us: i64,
    /// The etag; none for folders.
    pub etag: Option<Etag>,
    /// The content hash; none for folders and for files Hearth has not
    /// hashed yet.
    pub hash: Option<Hash>,
    /// The execute bit.
    pub exec: bool,
    /// The sequence number of the entry's last change.
    pub seq: u64,
    /// The top of an encrypted folder: none, at rest, or end to end.
    pub crypt: Crypt,
    /// Set when a `gone` with reason `moved` arrived: the round of the
    /// feed at that moment. Resolved by contract 6.6 rule 7.
    pub departed: Option<u64>,
    /// The listing generation that last delivered it (0: none).
    pub listed: u64,
    /// Which reading of Hearth last set it: a marker is judged against
    /// it (contract 6.6 rules 5 and 6; docs/core-design.md, "Which
    /// reading set a remote row").
    pub source: RowSource,
}

/// Which reading of Hearth last set a remote row. A sequence number alone
/// cannot order a marker against a listing, because a folder moved into a
/// mount brings its contents with the numbers they had (6.2); and a row an
/// answer set was never waiting for its parent in a feed (rule 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowSource {
    /// An upsert of the mount's feed (6.3).
    Feed,
    /// A listing of the mount, whole or of one folder (6.4): it shows the
    /// mount after every marker at or below its own number.
    Listing,
    /// The answer to one of the device's own writes, or the entry a
    /// refusal carried (8.4): the row names the mount its parent is in.
    Answer,
}

/// Encryption of a folder's subtree (sync-api.md 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Crypt {
    /// Not the top of an encrypted folder.
    None,
    /// Encrypted at rest: an ordinary folder for sync.
    Rest,
    /// End to end: not synced by this version (listed once).
    E2ee,
}

/// The local picture of one item: what the last scan or the engine's own
/// last write saw on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRow {
    /// The node it belongs to.
    pub node: NodeId,
    /// The holding folder's node; none for the sync root itself.
    pub parent: Option<NodeId>,
    /// The name as the disk holds it.
    pub name: LocalName,
    /// Its comparison form on this volume; unique per folder.
    pub key: NameKey,
    /// File or folder.
    pub kind: Kind,
    /// The file system's identity of it.
    pub file_id: FileId,
    /// Bytes.
    pub size: u64,
    /// Modification time, nanoseconds.
    pub mtime_ns: i64,
    /// Status change time, nanoseconds (0 where the OS has none).
    pub ctime_ns: i64,
    /// The execute bit.
    pub exec: bool,
    /// The content hash, once hashed at rest; none until then.
    pub hash: Option<Hash>,
    /// When the item was made, as the disk reported it (`fs::Meta::
    /// birth_ns`); none where the system keeps no such time, or before it
    /// was first read with it. Not compared as a change: it is how the
    /// scanner tells the same folder from a reused inode (3.4 rule 3).
    pub birth_ns: Option<i64>,
}

impl LocalRow {
    /// Whether the metadata the scanner compares (docs/sync.md 3.3) equals
    /// another observation's.
    #[must_use]
    pub fn same_metadata(&self, m: &crate::fs::Meta) -> bool {
        // An item of another kind is never the same, whatever its
        // number and times say (a volume hands a freed number out
        // again, to a folder as to a file).
        let same_kind = matches!(
            (self.kind, &m.kind),
            (Kind::File, crate::fs::EntryKind::File) | (Kind::Folder, crate::fs::EntryKind::Folder)
        );
        same_kind
            && self.file_id == m.file_id
            && self.size == m.size
            && self.mtime_ns == m.mtime_ns
            && self.ctime_ns == m.ctime_ns
            && self.exec == m.exec
    }
}

/// The base: the last state both sides were known to agree on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedRow {
    /// The node it belongs to.
    pub node: NodeId,
    /// The holding folder's node then.
    pub parent: Option<NodeId>,
    /// The name then, NFC.
    pub name: String,
    /// File or folder.
    pub kind: Kind,
    /// Bytes.
    pub size: u64,
    /// The content then.
    pub hash: Option<Hash>,
    /// Hearth's etag then (used to see a change of a file whose hash
    /// Hearth does not know yet).
    pub remote_etag: Option<Etag>,
    /// The local file's identity then.
    pub local_file_id: FileId,
    /// The local modification time then.
    pub local_mtime_ns: i64,
    /// The execute bit then.
    pub exec: bool,
    /// Set when Hearth's entry left by a marker whose reason was
    /// `trashed`: the id it had, so that a restore from the trash finds
    /// this node again (R37). It takes no part in where the device's copy
    /// goes: that is the mount's kind and its `versions` or `trash` alone
    /// (R56). Cleared when that id comes back (a restore from the trash is an
    /// upsert of the same id, sync-api.md 6.10), which also gives the
    /// entry back to this node; gone with the base.
    pub trashed: Option<RemoteId>,
    /// Set when Hearth's entry left by a removal marker of its own
    /// (`trashed` or `deleted` naming its id), not only because a folder
    /// above it left: the web deleted this item by itself. R8 keeps an
    /// item the device moved out of a folder Hearth deleted only when the
    /// item has no such marker; one deleted by itself stays cell D, the
    /// delete applied (review 2026-11-29 delta, F6). Cleared when that id
    /// comes back, as `trashed` is; gone with the base.
    pub removed_alone: bool,
}

/// What Hearth holds of an item, as far as a base records it: the evidence
/// for Hearth's half of `SyncedRow::of_hearth`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HearthHolds {
    /// File or folder.
    pub kind: Kind,
    /// Bytes.
    pub size: u64,
    /// The content Hearth confirmed: for a file, the hash the device sent
    /// and Hearth answered with; none for a folder.
    pub hash: Option<Hash>,
    /// Hearth's etag of that content.
    pub etag: Option<Etag>,
    /// The execute bit.
    pub exec: bool,
}

impl SyncedRow {
    /// The base of an item both sides hold alike, taken from the device's
    /// picture of it: its kind, size, content, identity and time are what
    /// was read of the disk, so the hash is one only for what it was read
    /// from (`LocalRow::hash`), and `remote_etag` is the etag of Hearth's
    /// content found equal to it.
    ///
    /// With `SyncedRow::of_hearth`, the only two ways a base is made
    /// (docs/decisions.md, 2026-12-06; `tests::looks_and_bases` holds the
    /// engine and the planner to it). A base made elsewhere with a hash
    /// nobody read is how a later version of Hearth's replaces a file as
    /// unedited.
    #[must_use]
    pub fn of_disk(
        node: NodeId,
        parent: Option<NodeId>,
        name: String,
        read: &LocalRow,
        remote_etag: Option<Etag>,
    ) -> SyncedRow {
        SyncedRow {
            node,
            parent,
            name,
            kind: read.kind,
            size: read.size,
            hash: read.hash,
            remote_etag,
            local_file_id: read.file_id,
            local_mtime_ns: read.mtime_ns,
            exec: read.exec,
            trashed: None,
            removed_alone: false,
        }
    }

    /// The base of an item whose content Hearth has just confirmed it
    /// holds (the answer to an upload, the device's own creation found in
    /// the feed): the content is Hearth's (`holds`), and `read_from` is
    /// the device's file it was read from, whose identity and time tell
    /// the scan whether it changed since; `None` when the file is no
    /// longer at its name (the person removed it before the answer came).
    #[must_use]
    pub fn of_hearth(
        node: NodeId,
        parent: Option<NodeId>,
        name: String,
        holds: HearthHolds,
        read_from: Option<&LocalRow>,
    ) -> SyncedRow {
        SyncedRow {
            node,
            parent,
            name,
            kind: holds.kind,
            size: holds.size,
            hash: holds.hash,
            remote_etag: holds.etag,
            local_file_id: read_from.map_or(FileId::NOT_ON_DISK, |l| l.file_id),
            local_mtime_ns: read_from.map_or(0, |l| l.mtime_ns),
            exec: holds.exec,
            trashed: None,
            removed_alone: false,
        }
    }
}

/// What an operation does. Each is one small state machine
/// (docs/sync.md 3.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpKind {
    /// Hearth's content to the disk, replacing or creating a file.
    Download,
    /// Make a folder on disk.
    MkdirLocal,
    /// Local content to an existing Hearth file.
    Upload,
    /// A local file to a new Hearth file (or a server-side copy).
    UploadNew,
    /// Make a folder on Hearth.
    MkdirRemote,
    /// Move or rename on disk, to where Hearth has the item.
    MoveLocal,
    /// Move or rename on Hearth, to where the disk has the item.
    MoveRemote,
    /// Take a file off the disk: renamed to the operation's temporary
    /// name, examined, then removed or moved to the computer's trash, or
    /// put back (3.7).
    DeleteLocal,
    /// Take an empty folder off the disk.
    RemoveLocalFolder,
    /// Delete a file on Hearth.
    DeleteRemote,
    /// Delete a folder on Hearth in one request.
    DeleteRemoteFolder,
    /// Rename a local item to a conflict copy's name.
    ConflictAsideLocal,
    /// Rename a Hearth file to a conflict copy's name.
    ConflictAsideRemote,
    /// Carry a circle of names the person swapped or rotated on the device
    /// through on Hearth, through one transient name (3.17, R53): one
    /// operation naming every member (`SwapMemberRow`), written before
    /// the first request. Its node is the member that steps aside first;
    /// its target is that member's transient place on Hearth.
    SwapRemote,
}

impl OpKind {
    /// Every kind, for the store's mapping and the tests.
    pub const ALL: [OpKind; 14] = [
        OpKind::Download,
        OpKind::MkdirLocal,
        OpKind::Upload,
        OpKind::UploadNew,
        OpKind::MkdirRemote,
        OpKind::MoveLocal,
        OpKind::MoveRemote,
        OpKind::DeleteLocal,
        OpKind::RemoveLocalFolder,
        OpKind::DeleteRemote,
        OpKind::DeleteRemoteFolder,
        OpKind::ConflictAsideLocal,
        OpKind::ConflictAsideRemote,
        // New kinds go last: the position is the stored code.
        OpKind::SwapRemote,
    ];

    /// A stable small number for storage.
    #[must_use]
    // A position in `ALL`, which has far fewer than 256 entries.
    #[allow(clippy::cast_possible_truncation)]
    pub fn code(self) -> u8 {
        OpKind::ALL.iter().position(|k| *k == self).unwrap_or(0) as u8
    }

    /// The inverse of `code`.
    #[must_use]
    pub fn from_code(c: u8) -> Option<OpKind> {
        OpKind::ALL.get(c as usize).copied()
    }
}

/// The durable point an operation has reached. Only the points recovery
/// needs to tell apart are kept (docs/sync.md 3.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpState {
    /// Written, nothing done yet.
    Planned,
    /// Bytes are moving (download ranges or upload chunks).
    Transferring,
    /// A download's temp file is whole and verified and flushed.
    Verified,
    /// A download is about to swap or rename into place; a removal from
    /// the disk is about to rename the file to its temporary name.
    Swapping,
    /// The swap happened, or a removal's rename: the old file is under the
    /// temporary name, to be examined (3.7 step 5, R24).
    Swapped,
    /// An upload's finish was sent and answered 202 (Hearth is joining).
    Finishing,
    /// An upload given up after its session was started: the session is
    /// aborted on Hearth before the operation leaves the journal, so no
    /// late or repeated finish can land after the node is planned again
    /// (sync-api.md 10.5 and 10.6, R26).
    Aborting,
    /// The file under the temporary name was examined and is the synced
    /// content, and Hearth keeps nothing of it: it is being moved into the
    /// computer's trash (`Fs::move_to_system_trash`; 3.7, R52). After a
    /// crash, the file still at the temporary name is moved again; one no
    /// longer there went to the trash.
    Trashing,
    /// The computer's trash refused the examined file: the step is being
    /// undone, so nothing is removed (3.7, R52). A removal renames the file
    /// back to its name (`TransferRow::aside` says where, written before
    /// the rename); a replace swaps the two files back and drops the
    /// downloaded one. The file ids say after a crash how far it got.
    /// For a `SwapRemote`: Hearth refused a move after the first, and the
    /// moves already answered are being undone in reverse order (R53
    /// point 4).
    Restoring,
    /// A `SwapRemote` whose way back was itself refused while its first
    /// member was still under the transient name as the operation left it
    /// (R53 point 6): only that member is the operation's now. It is listed
    /// `swap_interrupted` and moved by its condition to the place it has on
    /// the device as soon as that place is free on Hearth.
    Interrupted,
}

impl OpState {
    /// Every state, for storage.
    pub const ALL: [OpState; 10] = [
        OpState::Planned,
        OpState::Transferring,
        OpState::Verified,
        OpState::Swapping,
        OpState::Swapped,
        OpState::Finishing,
        OpState::Aborting,
        // New states go last: the position is the stored code.
        OpState::Trashing,
        OpState::Restoring,
        OpState::Interrupted,
    ];

    /// A stable small number for storage.
    #[must_use]
    // A position in `ALL`, which has far fewer than 256 entries.
    #[allow(clippy::cast_possible_truncation)]
    pub fn code(self) -> u8 {
        OpState::ALL.iter().position(|k| *k == self).unwrap_or(0) as u8
    }

    /// The inverse of `code`.
    #[must_use]
    pub fn from_code(c: u8) -> Option<OpState> {
        OpState::ALL.get(c as usize).copied()
    }
}

/// The condition a remote write carries (sync-api.md 8.1). There is no
/// variant for "none": a write without a condition cannot be expressed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    /// The file's etag is exactly this.
    IfMatch(Etag),
    /// The file's stored hash is exactly this.
    IfHash(Hash),
    /// Nothing has this name in the parent (creates).
    IfNoneMatch,
    /// The folder's own sequence number is exactly this (folder moves).
    IfSeq(u64),
    /// Nothing at or below the folder changed after this cursor (folder
    /// deletes).
    UnchangedSince(Cursor),
}

/// One operation of the journal (`op` table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpRow {
    /// Its id.
    pub id: OpId,
    /// What it does.
    pub kind: OpKind,
    /// The node it acts on.
    pub node: NodeId,
    /// The durable point reached.
    pub state: OpState,
    /// How many times it was tried.
    pub attempt: u32,
    /// Not before this time (ns), after a failure.
    pub next_try_ns: Option<i64>,
    /// The condition its remote write carries, when it writes to Hearth.
    pub condition: Option<Condition>,
    /// The folder it moves or creates into (a node), when it does.
    pub target_parent: Option<NodeId>,
    /// The name it gives, when it names something.
    pub target_name: Option<String>,
    /// The content it expects (the hash it downloads or uploads).
    pub expect_hash: Option<Hash>,
    /// When it was written (ns).
    pub created_ns: i64,
    /// For an operation of a kind the mass-change guard counts: the mount
    /// whose count its change was planned in (the node's mount when it was
    /// journaled). The ruling on the R1 property's case e2 moves a change
    /// whose item has since been heard in another mount to that mount's
    /// count before it runs; this says which count holds the change, so a
    /// mark of an older change of the same file, already carried out in
    /// the mount it is in now, is not taken for it (the eleventh review,
    /// F3). None for other kinds, and for operations journaled before
    /// schema 19 (`counted_in_a_mount_left` then reads the marks alone).
    pub counted_in: Option<MountId>,
}

impl OpRow {
    /// Whether it may run at `now_ns`: it has no retry time, or one not
    /// after `now_ns`. The one definition of "runnable" for the stores'
    /// `count_runnable_ops` and `runnable_ops` and the executor.
    #[must_use]
    pub fn runnable_at(&self, now_ns: i64) -> bool {
        self.next_try_ns.is_none_or(|t| t <= now_ns)
    }
}

/// What one member of a `SwapRemote` does (R53).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SwapStep {
    /// A move by id on Hearth, from where the base has the item to where
    /// the device has it.
    Move,
    /// A folder the person made on the device, made on Hearth at its place
    /// (a circle of a folder moved into a new folder of its old name: the
    /// new folder waits for the old one to leave the name, the old one for
    /// the new folder to exist). Made folders are kept on the way back:
    /// they are the person's, at their real places.
    Make,
}

impl SwapStep {
    /// A stable small number for storage.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            SwapStep::Move => 0,
            SwapStep::Make => 1,
        }
    }

    /// The inverse of `code`.
    #[must_use]
    pub fn from_code(c: u8) -> Option<SwapStep> {
        match c {
            0 => Some(SwapStep::Move),
            1 => Some(SwapStep::Make),
            _ => None,
        }
    }
}

/// Where a member of a `SwapRemote` is on Hearth, as far as the operation
/// knows from Hearth's answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SwapAt {
    /// At the place it had before the operation (not moved yet, moved
    /// back, or a folder not made yet).
    From,
    /// Under the transient name (the first member only).
    Aside,
    /// At its place at the end (moved, or made).
    To,
    /// Somewhere this operation did not put it (a fetch by id found it
    /// moved, changed or gone): nothing more is sent for it (R53 point 4).
    Elsewhere,
}

impl SwapAt {
    /// A stable small number for storage.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            SwapAt::From => 0,
            SwapAt::Aside => 1,
            SwapAt::To => 2,
            SwapAt::Elsewhere => 3,
        }
    }

    /// The inverse of `code`.
    #[must_use]
    pub fn from_code(c: u8) -> Option<SwapAt> {
        match c {
            0 => Some(SwapAt::From),
            1 => Some(SwapAt::Aside),
            2 => Some(SwapAt::To),
            3 => Some(SwapAt::Elsewhere),
            _ => None,
        }
    }
}

/// One member of a `SwapRemote` operation (`swap_member` table, R53 point
/// 3), written in the batch that journals the operation. The members are
/// in the order of their steps: the first steps aside to the transient
/// name, each next one goes to the place the one before it left, and the
/// first goes last from the transient name to its place. Bases are written
/// only by the last answer: the transient name is never a synced place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwapMemberRow {
    /// The operation.
    pub op: OpId,
    /// Its position in the order of steps (0 steps aside first).
    pub ord: u32,
    /// The member.
    pub node: NodeId,
    /// A move or a folder made.
    pub step: SwapStep,
    /// Its place on Hearth before the operation (none for a folder made).
    pub from_parent: Option<NodeId>,
    /// The name there.
    pub from_name: Option<String>,
    /// Its place at the end: where the device has it.
    pub to_parent: Option<NodeId>,
    /// The name there.
    pub to_name: String,
    /// The condition its next move carries: from the entry the device
    /// held, then from the answer to its last move (`ifSeq` for a folder,
    /// the etag for a file). None for a folder not made yet.
    pub condition: Option<Condition>,
    /// Where it is on Hearth, as the operation knows it.
    pub at: SwapAt,
    /// Its place is to be fetched by id before its next move: an answer
    /// to it may have been lost, or the engine stopped (R53 point 5).
    pub verify: bool,
}

/// Resumable state of a transfer (`transfer` table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferRow {
    /// The operation it belongs to.
    pub op: OpId,
    /// The temp file of a download, under the sync root.
    pub temp: Option<LocalPath>,
    /// The upload session id.
    pub upload_id: Option<String>,
    /// The whole size.
    pub total: u64,
    /// Chunk or range size.
    pub chunk_size: u64,
    /// Bytes known to be written in order from the start (downloads), or
    /// the number of chunks sent (uploads; Hearth's status is trusted over
    /// it after a restart).
    pub done: u64,
    /// The etag being read or replaced.
    pub expect_etag: Option<Etag>,
    /// The temp file's file id once written, to see whether a swap
    /// happened before a crash.
    pub new_file_id: Option<FileId>,
    /// Where the old file is being put (a conflict copy's name, or for a
    /// removal put back, its own name), written before the rename so
    /// recovery can find it.
    pub aside: Option<LocalPath>,
}

/// What kind of problem keeps an item from syncing (I10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProblemKind {
    /// The device cannot hold Hearth's name.
    NameNotHoldable,
    /// Hearth refuses the local name.
    NameRefused,
    /// Two names are one name on this device.
    NameClash,
    /// The mount does not allow the change.
    ReadOnly,
    /// A lock stands in the way.
    Locked,
    /// Over quota.
    Quota,
    /// The virus scanner refused it.
    Infected,
    /// The bytes did not match their hash twice.
    HashMismatch,
    /// It keeps changing while being read.
    StillChanging,
    /// A symbolic link: not synced in this version.
    Symlink,
    /// A socket, device or other special file.
    Special,
    /// Inside an end-to-end encrypted folder, not supported yet.
    E2eeUnsupported,
    /// A mount's root folder is missing on disk.
    MountRootMissing,
    /// A mount disappeared; its local folder is left alone.
    MountGone,
    /// A folder kept because ignored files remain in it.
    KeptForIgnored,
    /// A local item where the person chose not to sync.
    NotSelected,
    /// The engine found no way forward (a bug; listed so it is seen).
    Stuck,
    /// Hearth refused for another reason (its code is in the text).
    Refused,
    /// A file found in the engine's temp folder after a restart that no
    /// operation of the journal names, or in an older engine's holding
    /// area: moved to `.hearthsync/recovered/`, never unlinked (R14, R17,
    /// R52), listed once.
    Recovered,
    /// Waiting for space: the device's disk has too little room for this
    /// item (a download that does not fit beside the reserve, or a disk
    /// call refused for lack of space). It is the one item held back,
    /// never the engine (I10): it is planned again when its entry changes
    /// or goes, and when the engine measures enough free space for it
    /// (`Config::space_check_s`).
    NoSpace,
    /// The computer has no trash for this place, and Hearth keeps nothing
    /// of what would leave (3.7, R52): the item stays where it is, and for
    /// a replace the new content is not put in place. Ends when the item
    /// or Hearth's side changes, or when the person chooses Remove
    /// (`Engine::remove_without_trash`); the engine never removes it by
    /// itself.
    NoTrash,
    /// The item is on another volume than the engine's temporary folder
    /// (a volume mounted inside the sync root): taking it away or putting
    /// a file in its place would need a copy across volumes, which the
    /// engine never makes (3.7). Left where it is (I10).
    OtherVolume,
    /// A circle of names swapped on the device could not be carried
    /// through on Hearth, and the way back was refused too: the item is
    /// on Hearth under a transient name of this device's making (R53 point
    /// 6). Listed for as long as that lasts; it moves to its place on the
    /// device as soon as Hearth's place is free.
    SwapInterrupted,
    /// A folder Hearth deleted that stays on the device because it holds
    /// an item sync cannot take (R44): a path the disk denies, a symbolic
    /// link or special file, a name Hearth refuses, the second of two
    /// names that are one on Hearth (R4), an item kept here under its own
    /// name by R10 or R42 while its entry lives elsewhere on Hearth. The
    /// folder holds just that, is never uploaded nor made again on Hearth,
    /// and goes once it is empty. The item keeps its own listing.
    HoldsListed,
    /// The device's file system denied the engine access to the item (its
    /// permissions). A refused read is read again on the slow timer and on
    /// a read of its folder (E22: that costs no request); anything else
    /// waits for a change the disk reports. Never Hearth's refusal, which
    /// is `Refused`.
    Denied,
    /// Hearth's virus scanner is down and it takes no upload (503
    /// `scan_unavailable`): the upload waits, listed, and the slow timer
    /// tries it again (R46); downloads go on.
    ScanUnavailable,
    /// In use: the disk refused a step of this item because another
    /// program holds it open (a sharing violation), twice in a row (3.10,
    /// at Hearth c609e721). Tried again on the slow timer and on any read
    /// of its folder; nothing else waits for it (I10). A download waits
    /// with its bytes in the engine's temporary folder and is never
    /// written into the file while it is in use (I2).
    InUse,
    /// A folder of the person's own, holding what they made, stands where
    /// a mount the device does not hold yet would go (the lead's ruling on
    /// E49). It is never taken as the mount's root, so nothing of it goes
    /// into a share where others see it: the folder is left untouched and
    /// sends nothing, the mount is not made, and both are listed. Ends
    /// when the person moves or renames the folder away; the mount is
    /// then made at its place.
    MountPlaceTaken,
    /// Hearth refused a plain folder at the top of the home mount for the
    /// person's encryption policy (403 `e2ee_required`, contract (p)). The
    /// local folder stays, listed once with Hearth's words (what it holds
    /// is held by the listing), and is sent again once at each `policy`
    /// item of the home mount's feed and after a listing of the home
    /// mount (contract (q), 6.6 rule 10); never by a timer.
    E2eeRequired,
}

impl ProblemKind {
    /// Every kind, for storage.
    pub const ALL: [ProblemKind; 29] = [
        ProblemKind::NameNotHoldable,
        ProblemKind::NameRefused,
        ProblemKind::NameClash,
        ProblemKind::ReadOnly,
        ProblemKind::Locked,
        ProblemKind::Quota,
        ProblemKind::Infected,
        ProblemKind::HashMismatch,
        ProblemKind::StillChanging,
        ProblemKind::Symlink,
        ProblemKind::Special,
        ProblemKind::E2eeUnsupported,
        ProblemKind::MountRootMissing,
        ProblemKind::MountGone,
        ProblemKind::KeptForIgnored,
        ProblemKind::NotSelected,
        ProblemKind::Stuck,
        ProblemKind::Refused,
        ProblemKind::Recovered,
        // New kinds go last: the position is the stored code.
        ProblemKind::NoSpace,
        ProblemKind::NoTrash,
        ProblemKind::OtherVolume,
        ProblemKind::SwapInterrupted,
        ProblemKind::HoldsListed,
        ProblemKind::Denied,
        ProblemKind::ScanUnavailable,
        ProblemKind::InUse,
        ProblemKind::MountPlaceTaken,
        ProblemKind::E2eeRequired,
    ];

    /// A stable small number for storage.
    #[must_use]
    // A position in `ALL`, which has far fewer than 256 entries.
    #[allow(clippy::cast_possible_truncation)]
    pub fn code(self) -> u8 {
        ProblemKind::ALL
            .iter()
            .position(|k| *k == self)
            .unwrap_or(0) as u8
    }

    /// The inverse of `code`.
    #[must_use]
    pub fn from_code(c: u8) -> Option<ProblemKind> {
        ProblemKind::ALL.get(c as usize).copied()
    }

    /// Whether the slow timer tries such an item again (3.10, R25): only
    /// one that waits for something no change announces: on Hearth a
    /// lock, a full quota or a scanner that is down (R46); on the device a
    /// file another program holds open (3.10's "in use": the program's
    /// closing it tells no watcher); and a transfer whose
    /// bytes failed their hash check again and again (E13: the fault may
    /// be on the way and pass, with no change to tell). Every other listed
    /// item is planned again when it, or what it waits for, changes; an
    /// upload refused as `infected` is never sent again unchanged, and a
    /// name Hearth refuses never again (sync-api.md 14.2).
    #[must_use]
    pub fn retried_by_slow_timer(self) -> bool {
        matches!(
            self,
            ProblemKind::Locked
                | ProblemKind::Quota
                | ProblemKind::ScanUnavailable
                | ProblemKind::InUse
                | ProblemKind::HashMismatch
        )
    }

    /// Whether the item's write was refused by Hearth for a reason only
    /// time ends, and only R46's slow retry sends it again: a lock, a full
    /// quota, a scan Hearth could not make. A start does not plan such an
    /// item again (E23).
    #[must_use]
    pub fn waits_for_the_slow_retry(self) -> bool {
        matches!(
            self,
            ProblemKind::Locked | ProblemKind::Quota | ProblemKind::ScanUnavailable
        )
    }
}

/// What a problem is about: a node, or (for items the engine keeps no node
/// for, such as a name that is not UTF-8) a path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// A linked item.
    Node(NodeId),
    /// An item with no node, by its path.
    Path(LocalPath),
}

impl Subject {
    /// The node, for a linked item.
    #[must_use]
    pub fn node(&self) -> Option<NodeId> {
        match self {
            Subject::Node(n) => Some(*n),
            Subject::Path(_) => None,
        }
    }
}

/// One row of "needs attention" (`problem` table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemRow {
    /// What it is about.
    pub subject: Subject,
    /// The kind.
    pub kind: ProblemKind,
    /// Words for people (and Hearth's code where it refused).
    pub reason: String,
    /// When first seen (ns).
    pub first_ns: i64,
    /// When last seen (ns).
    pub last_ns: i64,
    /// How often seen.
    pub count: u32,
}

/// One file the engine keeps in `.hearthsync/recovered/` (`recovered`
/// table): what a crash and a lost database left in the temporary places
/// that no operation names, which may be the person's newest work (R17,
/// R24 (e)), and what an older engine's holding area held (R52). Listed
/// `recovered`, never removed by the engine; the row and its listing go
/// when the person has taken the file away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveredRow {
    /// Its id.
    pub id: RecoveredId,
    /// Where it was found (a temporary place, or the original path an
    /// older engine's holding area recorded), for the person.
    pub original: LocalPath,
    /// Where it is now, under `.hearthsync/recovered/<date>/`.
    pub place: LocalPath,
    /// Its content, when it could be read.
    pub hash: Option<Hash>,
    /// Bytes.
    pub size: u64,
    /// When (ns).
    pub at_ns: i64,
}

/// One conflict copy the engine made (I9 counts these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictRow {
    /// Its id.
    pub id: ConflictId,
    /// The node whose name both versions wanted.
    pub node: NodeId,
    /// The node the losing version became.
    pub copy: NodeId,
    /// The losing version's content.
    pub hash: Option<Hash>,
    /// The copy's name.
    pub name: String,
    /// When (ns).
    pub at_ns: i64,
}

/// A folder whose listing Hearth asked for (`list: true` on its upsert,
/// sync-api.md 6.3; or a folder that crossed from another mount, 6.6 rule
/// 4) and that is not yet listed to its last page. Kept as a row, written
/// in the batch that applies the upsert and removed in the batch that
/// applies the listing's last page, so that a stop between the two cannot
/// lose the duty: what is inside such a folder keeps numbers the feed will
/// not send again, and only the listing brings it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderListRow {
    /// The mount the folder is listed in.
    pub mount: MountId,
    /// The folder's id on Hearth.
    pub folder: RemoteId,
    /// Where the listing continues; `None` before its first page.
    pub page: Option<String>,
}

/// Which side of a mount a change hits (the mass-change guard counts each
/// separately, R1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The device.
    Local,
    /// Hearth.
    Remote,
}

/// What the mass-change guard has counted in one mount and on one side
/// since the counting began: the last time the engine settled, or the
/// last time the person approved a paused mass change of that mount and
/// side (docs/sync.md 3.11, R1). Kept as a row so that neither a stop nor
/// the operations budget, which cuts planning into passes, resets the
/// count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MassCountRow {
    /// The mount.
    pub mount: MountId,
    /// The side.
    pub side: Side,
    /// Files planned for removal or a plain overwrite since the counting
    /// began (not counting those the person approved). The line it is
    /// judged against is not kept: it is read from the store at every
    /// pass that judges it (docs/core-design.md, the mass-change guard,
    /// point 2).
    pub count: u64,
    /// The first few paths counted, for the person.
    pub examples: Vec<String>,
    /// How long the count has been quiet, as of its last reading: `None`
    /// while a question of the guard stands for it, or for a row of an
    /// older schema; such a count never ends by quiet time until its next
    /// counted change reads it again.
    pub quiet: Option<QuietStamp>,
}

/// An item counted in a mass-change count of a mount and side
/// (`Write::PutMassCounted`): the change it was counted for, and whether
/// the person's approval of the count carries it
/// (`Write::ApproveMassItem`).
///
/// An item counted since the count's last approval is counted once, for
/// whatever change (R1 counts files: a file replaced and then removed is
/// one file). An item an approval carries is skipped only for the very
/// change approved, as it was shown (the same kind of operation planned
/// again after a refusal, a restart or a resync, with the same print of
/// its entry, contents and places); any other change of it, and the same
/// change of a file whose content or place changed since, is new and
/// counts afresh (E59, MQ12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MassItem {
    /// The kind of the operation it was counted for; `None` for an item
    /// of a database older than schema 14, which recorded none.
    pub kind: Option<OpKind>,
    /// Whether the last approval of the count carries it.
    pub approved: bool,
    /// With an approval: the print of the item as the question showed it
    /// (its entry, its contents on both sides and its places on both
    /// sides; `Engine`'s `mass_print`). `None` for an item no approval
    /// carries, and for one of a database older than schema 15.
    pub shown: Option<u64>,
    /// The file the item is, by its place: its whole path within the
    /// mount as the side it was counted on names it (NFC, as Hearth
    /// compares names). R1 counts files: a file removed, put back and
    /// removed again is one file, though it comes back as a new node
    /// (the seventh review, F3); a new node counted at the place of an
    /// item the count holds is that item (`Store::mass_counted_at`).
    /// `None` for an item of a database older than schema 18.
    pub place: Option<String>,
}

/// How long a mass-change count has gone without a counted change (R1's
/// quiet period), read on the machine's elapsed time, never on the wall
/// clock: a clock that is skewed or jumps never ends a count early.
///
/// Invariant: `quiet_ns` is quiet time the engine has seen up to the
/// reading, in this boot and earlier ones; time the machine was off is
/// never in it. Within the boot `boot_id`, the quiet time at a later
/// reading is `quiet_ns` plus the elapsed time since `monotonic_ns`; in a
/// later boot it is `quiet_ns` plus that boot's elapsed time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuietStamp {
    /// The boot of the reading (`Clock::boot_id`).
    pub boot_id: String,
    /// The machine's elapsed time at the reading (`Clock::monotonic_ns`).
    pub monotonic_ns: u64,
    /// The quiet time seen up to the reading.
    pub quiet_ns: u64,
    /// The wall clock at the reading, for display only: nothing is decided
    /// by it.
    pub wall_ns: i64,
}

impl QuietStamp {
    /// A reading at a counted change: quiet from now.
    pub fn fresh(clock: &dyn crate::env::Clock) -> QuietStamp {
        QuietStamp {
            boot_id: clock.boot_id(),
            monotonic_ns: clock.monotonic_ns(),
            quiet_ns: 0,
            wall_ns: clock.now_ns(),
        }
    }

    /// The same count read again now: the quiet time grows by the elapsed
    /// time since the reading in the same boot, or by the elapsed time of
    /// this boot when the machine booted since. When the host cannot name
    /// its boot, or elapsed time reads less than at the reading (which a
    /// boot clock never does), nothing is added: in doubt, the count goes
    /// on.
    #[must_use]
    pub fn read_again(&self, clock: &dyn crate::env::Clock) -> QuietStamp {
        let boot = clock.boot_id();
        let now = clock.monotonic_ns();
        let added = if boot.is_empty() || self.boot_id.is_empty() {
            0
        } else if boot == self.boot_id {
            now.saturating_sub(self.monotonic_ns)
        } else {
            now
        };
        QuietStamp {
            boot_id: boot,
            monotonic_ns: now,
            quiet_ns: self.quiet_ns.saturating_add(added),
            wall_ns: clock.now_ns(),
        }
    }
}

/// Everything the store holds about one node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRecord {
    /// The node.
    pub node: NodeId,
    /// The mount it belongs to.
    pub mount: MountId,
    /// Hearth's picture.
    pub remote: Option<RemoteRow>,
    /// The disk's picture.
    pub local: Option<LocalRow>,
    /// The base.
    pub synced: Option<SyncedRow>,
}
