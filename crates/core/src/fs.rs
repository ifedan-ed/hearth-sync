//! The file system as the core sees it: the `Fs` trait.
//!
//! The real implementation is `hearth-sync-fs` (one per operating system);
//! the simulator's is a fake disk with faults. The core does nothing to a
//! disk except through these calls, so a simulated run exercises exactly
//! the code a real one does.
//!
//! Why these calls and no others:
//!
//! - Paths are `LocalPath`s under the sync root, never strings: no code
//!   here joins or splits separators.
//! - There is no "delete a file" call for a synced place. A file leaves
//!   its real name only by a rename to one of the engine's temporary
//!   names, where the engine examines it (I2); from there it is removed
//!   with `remove_temp`, which refuses a path outside the temporary
//!   places, so no code of the engine can remove a file at a real name.
//!   The engine never uses the computer's trash (docs/sync.md 3.7;
//!   docs/decisions.md, 2026-12-06).
//! - Replacing a file is `exchange`: the old file ends up under the temp
//!   name, so the engine examines what it replaced after the fact with no
//!   gap (docs/sync.md 3.7, I2). Creating is `rename_noreplace`, which
//!   fails loudly if the name was taken meanwhile.
//! - `list_dir` returns metadata with names in one call, as the scanner's
//!   fast paths do on every OS (3.3).

use std::fmt;

use crate::ids::FileId;
use crate::names::{LocalName, LocalPath};

/// What a directory entry is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A folder.
    Folder,
    /// A symbolic link (not followed, not synced: 3.9), with its target as
    /// text for the problem list.
    Symlink(String),
    /// A socket, FIFO, device or mount point (skipped: 3.9).
    Special,
    /// An item of Windows that stands at its name while another program, or
    /// another place, holds its content: a file data deduplication took
    /// over, a junction, a cloud drive's placeholder where Windows shows it
    /// as one. Not synced. A synced item can become one where it stands,
    /// and back: it is then held, not taken for deleted
    /// (`Engine::settle_missing`).
    Placeholder,
}

/// Metadata of one item, as one `stat` (or one directory entry) shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// What it is.
    pub kind: EntryKind,
    /// Its identity.
    pub file_id: FileId,
    /// Bytes (0 for folders).
    pub size: u64,
    /// Modification time, nanoseconds since 1970.
    pub mtime_ns: i64,
    /// Status change time, nanoseconds (0 where the OS has none).
    pub ctime_ns: i64,
    /// The execute bit (Unix; false on Windows).
    pub exec: bool,
    /// When the item was made, nanoseconds since 1970, where the system
    /// keeps it (statx's `btime` on Linux, the creation time on macOS,
    /// Windows and FAT); none where it does not, never a guess. It
    /// moves for one item only on APFS, and there only back (a
    /// modification time set before it), and an item made again under
    /// its number has a later birth time unless both were made within one
    /// step of the volume's clock (measured on ext4: a few milliseconds),
    /// so a folder found at a new place with the same file id and the
    /// same or an earlier birth time is the same folder (3.4 rule 3, E36;
    /// `scan::same_birth`, limit 7). An item the engine has known
    /// across a look cannot be met as a remade one with its number and
    /// birth time unless it was made, read, removed and made again within
    /// that step (docs/core-design.md, "A folder's identity", limit 6;
    /// `crates/fs/tests/real_disk_identity.rs` holds real disks to it).
    pub birth_ns: Option<i64>,
}

/// One entry of a directory listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    /// The name as the disk holds it.
    pub name: LocalName,
    /// Its metadata.
    pub meta: Meta,
}

/// What went wrong on the disk. The engine decides from the kind; the text
/// is for logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsError {
    /// Nothing at that path.
    NotFound,
    /// Something is already at the target.
    Exists,
    /// A folder that is not empty.
    NotEmpty,
    /// A path component is not a folder.
    NotAFolder,
    /// Refused by the system's permissions.
    PermissionDenied,
    /// The volume is full.
    NoSpace,
    /// The file is open elsewhere in a way that blocks this (Windows).
    InUse,
    /// The sync root itself is not there or not the same volume (3.11).
    RootUnavailable,
    /// The volume cannot hold this name.
    NameNotHoldable,
    /// A rename whose two names are on different volumes (a volume mounted
    /// inside the sync root): the system would have to copy, which the
    /// engine never asks for (3.7). Nothing was moved.
    CrossVolume,
    /// Any other failure, with the system's words.
    Io(String),
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for FsError {}

/// Shorthand for disk results.
pub type FsResult<T> = Result<T, FsError>;

/// The disk under the sync root.
pub trait Fs {
    /// The id of the volume the sync root is on.
    ///
    /// # Errors
    ///
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `Io` with the system's words otherwise.
    fn volume(&mut self) -> FsResult<u64>;
    /// The content of `.hearthsync/root`, the root marker (3.11): none if
    /// the root is there but the marker is not; `RootUnavailable` if the
    /// root itself is missing.
    ///
    /// # Errors
    ///
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `PermissionDenied`, `Io` when the marker cannot be read.
    fn read_marker(&mut self) -> FsResult<Option<String>>;
    /// Writes the root marker durably (set-up only).
    ///
    /// # Errors
    ///
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `PermissionDenied`, `NoSpace`, `Io` when it cannot be written;
    /// the marker is then not there.
    fn write_marker(&mut self, marker: &str) -> FsResult<()>;
    /// Every entry of a folder, with metadata, in no promised order.
    ///
    /// # Errors
    ///
    /// `NotFound` when the folder is gone, `NotAFolder`, `PermissionDenied`;
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `Io` otherwise.
    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>>;
    /// The metadata at a path, or none if nothing is there. Symbolic links
    /// are reported as links, never followed.
    ///
    /// # Errors
    ///
    /// `PermissionDenied`; `RootUnavailable` when the sync root is gone or no
    /// longer on its volume; `Io`. Nothing at the path is `Ok(None)`, not an
    /// error.
    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>>;
    /// Whether the system's access rules let this process make, rename
    /// and remove entries in the folder `dir`, read from its permissions
    /// alone, never by writing a probe: `access(2)` with `W_OK | X_OK` on
    /// Unix (which honours ACLs and a volume mounted read-only), the
    /// folder's effective rights to add a file and to delete a child on
    /// Windows.
    ///
    /// The engine asks it only for a download the disk refused for its
    /// access rules (E39): on the slow timer it looks at the folder this
    /// way before it fetches the file again, so a folder still closed costs
    /// no request (R46). A wrong `true` costs one download refused again; a
    /// wrong `false` leaves the item listed until its folder is read.
    ///
    /// # Errors
    ///
    /// `NotFound`, `NotAFolder`, `PermissionDenied` as `stat`;
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume.
    fn may_write_in(&mut self, dir: &LocalPath) -> FsResult<bool>;
    /// Up to `len` bytes from `offset` (fewer only at the end of the file).
    ///
    /// # Errors
    ///
    /// `NotFound`, `PermissionDenied`, `InUse` when the file is locked
    /// against reading; `RootUnavailable` when the sync root is gone or no
    /// longer on its volume; `Io`.
    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>>;
    /// Creates an empty file; fails with `Exists` if something is there.
    ///
    /// # Errors
    ///
    /// `Exists` when something is at the path, `NotFound` when its folder is
    /// gone, `PermissionDenied`, `NoSpace`, `NameNotHoldable`;
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `Io`.
    fn create(&mut self, path: &LocalPath) -> FsResult<()>;
    /// Writes bytes at an offset of an existing file.
    ///
    /// # Errors
    ///
    /// `NotFound`, `PermissionDenied`, `NoSpace`; `RootUnavailable` when the
    /// sync root is gone or no longer on its volume; `Io`.
    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()>;
    /// Cuts or extends a file to a length.
    ///
    /// # Errors
    ///
    /// `NotFound`, `PermissionDenied`, `NoSpace`; `RootUnavailable` when the
    /// sync root is gone or no longer on its volume; `Io`.
    fn truncate(&mut self, path: &LocalPath, len: u64) -> FsResult<()>;
    /// Sets the modification time and the execute bit.
    ///
    /// # Errors
    ///
    /// `NotFound`, `PermissionDenied`; `RootUnavailable` when the sync root
    /// is gone or no longer on its volume; `Io`.
    fn set_meta(&mut self, path: &LocalPath, mtime_ns: i64, exec: bool) -> FsResult<()>;
    /// Flushes a file's content and metadata to stable storage (fsync,
    /// `F_FULLFSYNC`, `FlushFileBuffers`).
    ///
    /// # Errors
    ///
    /// `NotFound`; `RootUnavailable` when the sync root is gone or no longer
    /// on its volume; `Io` when the flush fails, reported, never swallowed.
    fn sync_file(&mut self, path: &LocalPath) -> FsResult<()>;
    /// Flushes a folder's entries (fsync of the directory where the OS has
    /// it; nothing to do on Windows).
    ///
    /// # Errors
    ///
    /// `NotFound`; `RootUnavailable` when the sync root is gone or no longer
    /// on its volume; `Io` when the flush fails.
    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()>;
    /// Flushes several files and folders, up to `at_once` flushes under
    /// way together: each as `sync_file` or `sync_dir` alone, in any
    /// order. The answers come as given, the files' first, then the
    /// folders'; one that fails says nothing of the others. Flushes that
    /// wait together share the volume's commits, which is why a step that
    /// finishes many downloads asks for them at once.
    ///
    /// This form flushes them one after another.
    fn sync_many(
        &mut self,
        files: &[LocalPath],
        dirs: &[LocalPath],
        at_once: usize,
    ) -> Vec<FsResult<()>> {
        let _ = at_once;
        let mut out = Vec::with_capacity(files.len() + dirs.len());
        for f in files {
            out.push(self.sync_file(f));
        }
        for d in dirs {
            out.push(self.sync_dir(d));
        }
        out
    }
    /// Renames, failing with `Exists` if the target is taken (in any case
    /// or normalisation the volume treats as the same name).
    ///
    /// Not durable by itself: a file system commits a rename with the
    /// folder it enters, so until that folder is flushed a power cut may
    /// undo it. The engine records a rename across folders as done only
    /// after `sync_dir` of the folder it entered and of the folder it left
    /// (`engine::exec::flush_rename`, E28); an implementation must not
    /// make either flush a no-op where the system has one.
    ///
    /// `CrossVolume` when the two names are on different volumes (EXDEV):
    /// never a copy.
    ///
    /// # Errors
    ///
    /// `Exists` when the target is taken, `NotFound` when the source or the
    /// target's folder is missing, `PermissionDenied`, `InUse`,
    /// `NameNotHoldable`, `CrossVolume`; `RootUnavailable` when the sync root
    /// is gone or no longer on its volume; `Io`. Nothing moved on any error.
    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()>;
    /// Swaps two existing items atomically (`RENAME_EXCHANGE`, `RENAME_SWAP`;
    /// on Windows a hard link and a POSIX replace, during which the first
    /// name, the engine's temporary file, is free for a moment:
    /// docs/core-design.md, "The swap on Windows"). `CrossVolume` when the two are on
    /// different volumes: never a copy. Not durable by itself, as a rename
    /// is not: the engine flushes both folders (`sync_dir`) before it
    /// records the exchange, and a power cut before that may undo it.
    ///
    /// # Errors
    ///
    /// `NotFound`, `PermissionDenied`, `InUse`, `CrossVolume`;
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `Io`. Nothing moved on any error.
    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()>;
    /// Makes a folder; fails with `Exists` if something is there.
    ///
    /// # Errors
    ///
    /// `Exists`, `NotFound` when its folder is gone, `PermissionDenied`,
    /// `NoSpace`, `NameNotHoldable`; `RootUnavailable` when the sync root is
    /// gone or no longer on its volume; `Io`.
    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()>;
    /// Removes an empty folder; fails with `NotEmpty` otherwise.
    ///
    /// # Errors
    ///
    /// `NotEmpty`, `NotFound`, `PermissionDenied`, `InUse`; `RootUnavailable`
    /// when the sync root is gone or no longer on its volume; `Io`.
    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()>;
    /// Removes one of the engine's own temp files. Never called on a path
    /// outside `.hearthsync/tmp` or a `.hearthtmp` name.
    ///
    /// Not durable by itself: a file system commits a removal with the
    /// folder it leaves, so until that folder is flushed a power cut may
    /// bring the file back. The engine lets an operation leave the journal
    /// only after `sync_dir` of that folder (`engine::exec::
    /// remove_temp_durably`, E29).
    ///
    /// # Errors
    ///
    /// `NotFound`, `PermissionDenied`, `InUse`; `RootUnavailable` when the
    /// sync root is gone or no longer on its volume; `Io`.
    fn remove_temp(&mut self, path: &LocalPath) -> FsResult<()>;
    /// Free bytes on the sync root's volume.
    ///
    /// # Errors
    ///
    /// `RootUnavailable` when the sync root is gone or no longer on its
    /// volume; `Io`.
    fn free_space(&mut self) -> FsResult<u64>;
}

/// The engine's own folders under the sync root.
pub mod layout {
    use crate::ids::OpId;
    use crate::names::{ENGINE_DIR, LocalName, LocalPath};

    /// `.hearthsync`.
    #[must_use]
    pub fn engine_dir() -> LocalPath {
        LocalPath::from_strs(&[ENGINE_DIR])
    }

    /// `.hearthsync/tmp`.
    #[must_use]
    pub fn tmp_dir() -> LocalPath {
        LocalPath::from_strs(&[ENGINE_DIR, "tmp"])
    }

    /// `.hearthsync/recovered`: what a crash and a lost database left in
    /// the temporary places, kept and listed, never removed by the engine
    /// (R17, R24 (e), R52).
    #[must_use]
    pub fn recovered_dir() -> LocalPath {
        LocalPath::from_strs(&[ENGINE_DIR, "recovered"])
    }

    /// `.hearthsync/held`: an older engine's holding area. Read once at a
    /// start, to move what it holds into `recovered_dir` (R52); never
    /// written.
    #[must_use]
    pub fn old_held_dir() -> LocalPath {
        LocalPath::from_strs(&[ENGINE_DIR, "held"])
    }

    /// `.hearthsync/tmp/<op id>`: a download's temp file, named by its
    /// operation so recovery finds it.
    #[must_use]
    pub fn temp_for(op: OpId) -> LocalPath {
        tmp_dir().join(&LocalName(format!("{op}").into_bytes()))
    }

    /// A temp name beside a target, used for a case-only rename's middle
    /// step: `.<op id>.hearthtmp` in the same folder.
    #[must_use]
    pub fn beside(folder: &LocalPath, op: OpId) -> LocalPath {
        folder.join(&LocalName(
            format!(".{op}{}", crate::names::TEMP_SUFFIX).into_bytes(),
        ))
    }
}
