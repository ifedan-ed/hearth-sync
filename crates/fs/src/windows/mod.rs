//! Windows: the core's `Fs` on a real folder (`WindowsFs`), the swap that
//! puts a download in place (`swap`), the watcher (`watch`), over the
//! system's own file calls (`nt`), with the engine's names turned into
//! Windows' (`names`). docs/client.md, "crates/fs on Windows".
//!
//! How a path is reached. The root folder is opened by its path (the one
//! place a path is handed to Win32, and a link at it followed: the person
//! chose that path) and then held open. Every folder below it is opened
//! one name at a time relative to the folder above (`nt::open` with that
//! folder's handle), each name opened itself and never followed: a folder
//! that turns out to be a reparse point (a symbolic link, a junction, a
//! mount point) or to be on another volume ends the walk as "not a
//! folder", as Linux's `RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV` does. The
//! last name is acted on relative to its folder's handle. No path is
//! rewritten by Win32's rules (device names, trailing dots and spaces)
//! and none is limited in length (Win32's 260 units, `\\?\`'s 32,767).
//!
//! What no flag closes, said plainly (as on Linux): a folder's handle is
//! held from its resolution to the act; if the person moves that very
//! folder out of the root in that instant, the act lands in the folder
//! where it now is.
//!
//! Invariants:
//!
//! - `held` is the root folder itself, open for as long as this value
//!   lives (from the first call, or the last `write_marker` or
//!   `look_again`), sharing everything so the person can still move or
//!   remove it. Every call checks that the root's path still leads to
//!   that folder (the same volume serial and file id) and that it is not
//!   being removed; otherwise every call answers `RootUnavailable` (I6)
//!   until `write_marker` or `look_again`.
//! - Before any other call after the root is taken (and after a swap whose
//!   undoing failed), the engine's temporary folder is repaired
//!   (`swap::repair`): the engine never sees a half-made swap.
//! - Nothing is unlinked except by `remove_temp` (only `.hearthsync/tmp/*`
//!   or a `*.hearthtmp` name; a folder only when empty) and
//!   `remove_empty_dir` (an empty folder only); both refuse anything else
//!   without touching it. The swap removes only a second name it made
//!   itself, or its own download (`swap`).
//! - No single name is made that a Win32 program cannot reach (`CON`,
//!   `CONIN$`, `name.`, `a:b`): `create`, `mkdir` and the target of
//!   `rename_noreplace` refuse it (`NameNotHoldable`). Such a name made by
//!   another program is listed as it is. Whole paths are another matter:
//!   a tree deeper than Win32's 260 units is made (Hearth's trees can be),
//!   and Explorer, or a program without Windows' long-path setting, cannot
//!   open what lies beyond (docs/client.md).
//! - No name reaches an item only as its short (8.3) name: such a name is
//!   nothing at all to `stat`, `read` and the walk through folders, and
//!   cannot be made (`alias`).
//! - A download leaving the engine's temporary folder (a new file's
//!   rename, the swap) takes the access list a file made in its new folder
//!   gets there, before it takes its name (`inherit_in`).
//! - While the repair fails, every call fails with it (it is tried again
//!   at the next call): the engine never runs past a half-made swap.
//! - Entries that are reparse points or on another volume are reported
//!   as links or `Special` (`identity::from_windows`), so the engine skips
//!   them (3.9).

pub(crate) mod names;
pub(crate) mod nt;
pub(crate) mod swap;
pub mod watch;

pub use crate::watch::{Timing, WatchEvent};
pub use watch::Watcher;

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt as _, OpenOptionsExt as _};
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use hearth_sync_core::fs::{DirEntry, EntryKind, Fs, FsError, FsResult, Meta};
use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath, TEMP_SUFFIX};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_TRAVERSE, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA,
};

use crate::identity::{WinItem, from_windows, item_of};
use nt::{ATTR_REPARSE_POINT, Disposition, Kind, Replace, Share, Status};

/// The name of the root marker inside `.hearthsync` (docs/sync.md 3.11).
const MARKER: &str = "root";

/// `DELETE`.
const DELETE: u32 = 0x0001_0000;
/// `FILE_ATTRIBUTE_HIDDEN`.
const ATTR_HIDDEN: u32 = 0x2;

/// A folder opened by its whole path (the one place a path is handed to
/// Win32: the folder the person chose, or the probe's scratch folder),
/// for listing and for naming entries relative to it. Sharing everything,
/// so the folder can still be renamed or removed by anyone.
///
/// # Errors
///
/// The system's error.
pub(crate) fn open_folder(path: &Path) -> io::Result<OwnedHandle> {
    let f = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | 0x0010_0000) // SYNCHRONIZE
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    Ok(OwnedHandle::from(f))
}

/// The engine's kind for an error of a call std made for us on an open
/// handle (a read, a write, a size, a time): Win32's error numbers.
fn from_io(e: &io::Error) -> FsError {
    match e.raw_os_error() {
        Some(2 | 3) => FsError::NotFound,
        Some(5 | 19) => FsError::PermissionDenied, // ACCESS_DENIED, WRITE_PROTECT
        Some(32 | 33) => FsError::InUse,           // SHARING_VIOLATION, LOCK_VIOLATION
        Some(39 | 112 | 1295) => FsError::NoSpace, // HANDLE_DISK_FULL, DISK_FULL, QUOTA
        Some(21 | 1006) => FsError::RootUnavailable, // NOT_READY, FILE_INVALID (volume gone)
        _ => FsError::Io(e.to_string()),
    }
}

/// Whether a path is one of the engine's own temporary files: anything in
/// `.hearthsync/tmp`, or a name ending in `.hearthtmp` (docs/sync.md 3.7).
fn is_engine_temp(path: &LocalPath) -> bool {
    in_tmp(path)
        || path
            .file_name()
            .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()))
}

/// Whether a path is directly in `.hearthsync/tmp`.
fn in_tmp(path: &LocalPath) -> bool {
    path.0.len() == 3 && path.0[0].0 == ENGINE_DIR.as_bytes() && path.0[1].0 == b"tmp"
}

/// A path's folder components and its last name, as Windows' units. The
/// root itself has no name and cannot be created, renamed or removed
/// through this interface.
fn split(path: &LocalPath) -> FsResult<(&[LocalName], Vec<u16>)> {
    match path.0.split_last() {
        Some((last, dir)) => Ok((dir, names::to_wide(last)?)),
        None => Err(FsError::Io("the sync root itself has no name".into())),
    }
}

/// Refuses a name that Win32 programs cannot reach (module invariants).
fn reachable(name: Vec<u16>) -> FsResult<Vec<u16>> {
    if names::win32_reachable(&name) {
        Ok(name)
    } else {
        Err(FsError::NameNotHoldable)
    }
}

/// The root folder's identity: its volume serial and file id.
type Identity = (u64, [u8; 16]);

/// The sync root on a Windows volume, as the core's `Fs`.
#[derive(Debug)]
pub struct WindowsFs {
    /// The root's path as the person gave it (absolute).
    root: PathBuf,
    /// The root folder, held open, and its identity; see the module's
    /// invariants.
    held: Option<(OwnedHandle, Identity)>,
    /// A swap's undoing failed: the temporary folder is repaired before
    /// the next call (`swap::Failed::LeftForRepair`).
    repair_due: bool,
}

impl WindowsFs {
    /// The sync root at `root`, which must be an absolute path. Nothing is
    /// opened until the first call; the volume should have passed
    /// [`crate::probe::probe`] at set-up.
    ///
    /// # Errors
    ///
    /// `FsError::Io` when `root` is not absolute: a relative root would
    /// mean a different folder whenever the working directory changed.
    pub fn new(root: &Path) -> FsResult<WindowsFs> {
        if !root.is_absolute() {
            return Err(FsError::Io(format!(
                "the sync root must be an absolute path: {}",
                root.display()
            )));
        }
        Ok(WindowsFs {
            root: root.to_path_buf(),
            held: None,
            repair_due: false,
        })
    }

    /// The root's path.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Forgets which folder was the root, so that the next call takes
    /// whatever folder stands at the root's path now. As `LinuxFs`'s: the
    /// host calls it only together with `Engine::resume()` after a stop
    /// for the root, and the engine's start-up guard then decides.
    pub fn look_again(&mut self) {
        self.held = None;
    }

    /// The identity of an open folder, and whether it is being removed.
    fn identity_of(h: &OwnedHandle) -> Option<(Identity, bool)> {
        let id: nt::IdInfo = nt::query(h, nt::FILE_ID_INFORMATION).ok()?;
        let std: nt::StandardInfo = nt::query(h, nt::FILE_STANDARD_INFORMATION).ok()?;
        Some((
            (id.volume_serial_number, id.file_id),
            std.delete_pending != 0,
        ))
    }

    /// The root folder, checked to be the one held (see the module's
    /// invariants); held from here on if none was, and then the engine's
    /// temporary folder repaired before anything else is done.
    fn open_root(&mut self) -> FsResult<&OwnedHandle> {
        let now = open_folder(&self.root).map_err(|_| FsError::RootUnavailable)?;
        let (at_path, _) = Self::identity_of(&now).ok_or(FsError::RootUnavailable)?;
        if let Some((held, id)) = &self.held {
            let (ours, removing) = Self::identity_of(held).ok_or(FsError::RootUnavailable)?;
            if removing || ours != *id || at_path != *id {
                return Err(FsError::RootUnavailable);
            }
        } else {
            self.held = Some((now, at_path));
            // A root newly taken is repaired before anything else is
            // done; only a repair that finished clears this (finding 2 of
            // the review of 2026-12-15: one that failed was never tried
            // again).
            self.repair_due = true;
        }
        if self.repair_due {
            self.repair_tmp()?;
        }
        Ok(&self.held.as_ref().ok_or(FsError::RootUnavailable)?.0)
    }

    /// `swap::repair` on `.hearthsync/tmp`, if there is one.
    fn repair_tmp(&mut self) -> FsResult<()> {
        let Some((root, _)) = &self.held else {
            return Err(FsError::RootUnavailable);
        };
        let tmp = [
            LocalName(ENGINE_DIR.as_bytes().to_vec()),
            LocalName(b"tmp".to_vec()),
        ];
        match Self::open_dir(root, &tmp, false) {
            Ok(dir) => {
                swap::repair(&dir)?;
                // The repair's renames and removals durable before the
                // engine reads the folder.
                if let Ok(w) = Self::open_dir(root, &tmp, true) {
                    nt::flush(&w).map_err(Status::to_fs)?;
                }
            }
            Err(FsError::NotFound | FsError::NotAFolder) => {}
            Err(e) => return Err(e),
        }
        self.repair_due = false;
        Ok(())
    }

    /// Opens a folder below the root (none: the root itself), one name at
    /// a time, never through a reparse point and never onto another
    /// volume (the module's text). `write` asks the rights to add and
    /// remove entries and to flush.
    fn open_dir(root: &OwnedHandle, parts: &[LocalName], write: bool) -> FsResult<OwnedHandle> {
        let access = FILE_LIST_DIRECTORY
            | FILE_TRAVERSE
            | FILE_READ_ATTRIBUTES
            | if write {
                FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY
            } else {
                0
            };
        let (root_serial, _) = Self::identity_of(root).ok_or(FsError::RootUnavailable)?.0;
        // The root itself: a second handle on it, with the rights asked.
        let mut dir = nt::open(
            Some(root),
            &[],
            access,
            Share::All,
            Disposition::Open,
            Kind::Folder,
        )
        .map_err(Status::to_fs)?;
        for part in parts {
            let name = names::to_wide(part)?;
            // A file on the way answers `NotAFolder`: nothing below it.
            let next = nt::open(
                Some(&dir),
                &name,
                access,
                Share::All,
                Disposition::Open,
                Kind::Folder,
            )
            .map_err(Status::to_fs)?;
            // A folder reached by its short name is not the folder the
            // engine named (finding 6): nothing is there.
            if names::may_be_short_name(&name)
                && !names::same_name(&nt::own_name(&next).map_err(Status::to_fs)?, &name)
            {
                return Err(FsError::NotFound);
            }
            let tag: nt::TagInfo =
                nt::query(&next, nt::FILE_ATTRIBUTE_TAG_INFORMATION).map_err(Status::to_fs)?;
            let id: nt::IdInfo =
                nt::query(&next, nt::FILE_ID_INFORMATION).map_err(Status::to_fs)?;
            if tag.file_attributes & ATTR_REPARSE_POINT != 0
                || id.volume_serial_number != root_serial
            {
                // A link, a junction or a mount point on the way: for the
                // engine the path does not lead through folders.
                return Err(FsError::NotAFolder);
            }
            dir = next;
        }
        Ok(dir)
    }

    /// The folder holding a path's last name, and that name.
    fn parent_of(&mut self, path: &LocalPath, write: bool) -> FsResult<(OwnedHandle, Vec<u16>)> {
        let (dir, name) = split(path)?;
        let root = self.open_root()?;
        Ok((Self::open_dir(root, dir, write)?, name))
    }

    /// Opens a plain file below the root with `access`: never a link, a
    /// junction, a folder or a file another program keeps its own way (a
    /// reparse point of any kind).
    fn open_file(&mut self, path: &LocalPath, access: u32) -> FsResult<File> {
        let (parent, name) = self.parent_of(path, false)?;
        if Self::alias(&parent, &name)? {
            return Err(FsError::NotFound);
        }
        let h = nt::open(
            Some(&parent),
            &name,
            access | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::NotFolder,
        )
        .map_err(|st| match st {
            nt::FILE_IS_A_DIRECTORY => FsError::Io("not a regular file".into()),
            st => st.to_fs(),
        })?;
        let tag: nt::TagInfo =
            nt::query(&h, nt::FILE_ATTRIBUTE_TAG_INFORMATION).map_err(Status::to_fs)?;
        if tag.file_attributes & ATTR_REPARSE_POINT != 0 {
            return Err(FsError::Io(
                "a link or a file another program keeps stands at this name".into(),
            ));
        }
        Ok(File::from(h))
    }

    /// The root's volume serial, for telling items on another volume.
    fn root_serial(root: &OwnedHandle) -> FsResult<u64> {
        Ok(Self::identity_of(root).ok_or(FsError::RootUnavailable)?.0.0)
    }

    /// `Meta` of an item, `Special` when it is on another volume than the
    /// root.
    fn meta(w: &WinItem, root_serial: u64) -> Meta {
        let mut m = from_windows(w, String::new);
        if w.volume_serial != root_serial {
            m.kind = EntryKind::Special;
        }
        m
    }

    /// The metadata of `name` in an open folder, or none if nothing is
    /// there.
    fn stat_at(dir: &OwnedHandle, name: &[u16], root_serial: u64) -> FsResult<Option<Meta>> {
        match nt::open(
            Some(dir),
            name,
            FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Any,
        ) {
            Ok(h) => {
                // A name that reaches an item only as its short name is no
                // name of the engine's: nothing is there (finding 6).
                if names::may_be_short_name(name)
                    && !names::same_name(&nt::own_name(&h).map_err(Status::to_fs)?, name)
                {
                    return Ok(None);
                }
                let w = item_of(&h).map_err(Status::to_fs)?;
                Ok(Some(Self::meta(&w, root_serial)))
            }
            Err(st) => match st.to_fs() {
                FsError::NotFound => Ok(None),
                e => Err(e),
            },
        }
    }
}

impl Fs for WindowsFs {
    fn volume(&mut self) -> FsResult<u64> {
        let root = self.open_root()?;
        // The volume's serial number: kept with the volume, so a disk
        // plugged in again under another letter is the same volume.
        Self::root_serial(root)
    }

    fn read_marker(&mut self) -> FsResult<Option<String>> {
        let path = LocalPath::from_strs(&[ENGINE_DIR, MARKER]);
        match self.open_file(&path, FILE_READ_DATA) {
            Ok(f) => {
                let len = f.metadata().map_err(|e| from_io(&e))?.len();
                let bytes = Self::read_file(&f, 0, len)?;
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
            Err(FsError::NotFound | FsError::NotAFolder) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_marker(&mut self, marker: &str) -> FsResult<()> {
        // A new marker names whatever folder now stands at the root's path
        // as the root (set-up, or `confirm_replaced_root`).
        self.held = None;
        let root = self.open_root()?;
        let engine: Vec<u16> = ENGINE_DIR.encode_utf16().collect();
        match nt::open(
            Some(root),
            &engine,
            FILE_LIST_DIRECTORY | FILE_WRITE_ATTRIBUTES,
            Share::All,
            Disposition::Create,
            Kind::Folder,
        ) {
            // The engine's folder is hidden in Explorer, as a dot-folder
            // is elsewhere; a hidden folder is synced by no rule of its
            // own (it is the engine's, `names::is_engine_name`).
            Ok(h) => {
                let _ = File::from(h);
                Self::set_hidden(root, &engine)?;
            }
            Err(st) if st.to_fs() == FsError::Exists => {}
            Err(st) => return Err(st.to_fs()),
        }
        let dir = Self::open_dir(root, &[LocalName(ENGINE_DIR.as_bytes().to_vec())], true)?;
        let fresh: Vec<u16> = format!("{MARKER}.new").encode_utf16().collect();
        let marker_name: Vec<u16> = MARKER.encode_utf16().collect();
        // An earlier attempt's file goes first (the engine's own file).
        if let Ok(old) = nt::open(
            Some(&dir),
            &fresh,
            DELETE,
            Share::All,
            Disposition::Open,
            Kind::NotFolder,
        ) {
            nt::unlink(&old).map_err(Status::to_fs)?;
        }
        let h = nt::open(
            Some(&dir),
            &fresh,
            FILE_WRITE_DATA | DELETE,
            Share::All,
            Disposition::Create,
            Kind::NotFolder,
        )
        .map_err(Status::to_fs)?;
        let f = File::from(h);
        Self::write_file(&f, 0, marker.as_bytes())?;
        f.sync_all().map_err(|e| from_io(&e))?;
        // The marker is the engine's own file, never synced content: it is
        // the one rename here allowed to replace.
        let h = OwnedHandle::from(f);
        nt::rename(&h, &dir, &marker_name, Replace::Posix).map_err(Status::to_fs)?;
        drop(h);
        nt::flush(&dir).map_err(Status::to_fs)?;
        let root_w = Self::open_dir(root, &[], true)?;
        nt::flush(&root_w).map_err(Status::to_fs)
    }

    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        let root = self.open_root()?;
        let serial = Self::root_serial(root)?;
        let h = Self::open_dir(root, &dir.0, false)?;
        let mut out = Vec::new();
        for e in nt::list(&h).map_err(Status::to_fs)? {
            // Each entry is looked at through its own handle, as `stat`
            // does: a folder's record of a file being written by another
            // program can lag its size and time (NTFS updates it when the
            // file is closed), and the engine must read the file's own.
            // An entry removed between the listing and the look is gone.
            if let Some(meta) = Self::stat_at(&h, &e.name, serial)? {
                out.push(DirEntry {
                    name: names::from_wide(&e.name),
                    meta,
                });
            }
        }
        Ok(out)
    }

    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>> {
        let root = self.open_root()?;
        let serial = Self::root_serial(root)?;
        let Some((last, dir)) = path.0.split_last() else {
            // The root is the folder the person named, whatever it is.
            let w = item_of(root).map_err(|_| FsError::RootUnavailable)?;
            let mut m = from_windows(&w, String::new);
            m.kind = EntryKind::Folder;
            return Ok(Some(m));
        };
        let name = names::to_wide(last)?;
        let parent = match Self::open_dir(root, dir, false) {
            Ok(p) => p,
            // Nothing there, or no folder on the way: nothing at the path.
            Err(FsError::NotFound | FsError::NotAFolder) => return Ok(None),
            Err(e) => return Err(e),
        };
        Self::stat_at(&parent, &name, serial)
    }

    fn may_write_in(&mut self, dir: &LocalPath) -> FsResult<bool> {
        let root = self.open_root()?;
        // The folder's effective rights for this process: opening it
        // asking to add a file, add a folder and delete a child succeeds
        // exactly when its ACL (and a read-only volume) allows all three.
        // Nothing is written to find out.
        let first = Self::open_dir(root, &dir.0, false)?;
        drop(first);
        match Self::open_dir(root, &dir.0, true).and_then(|_| {
            let r = Self::open_dir(root, &dir.0, false)?;
            nt::open(
                Some(&r),
                &[],
                FILE_DELETE_CHILD,
                Share::All,
                Disposition::Open,
                Kind::Folder,
            )
            .map(drop)
            .map_err(Status::to_fs)
        }) {
            Ok(()) => Ok(true),
            Err(FsError::PermissionDenied) => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        let f = self.open_file(path, FILE_READ_DATA)?;
        Self::read_file(&f, offset, len)
    }

    fn create(&mut self, path: &LocalPath) -> FsResult<()> {
        let (parent, name) = self.parent_of(path, false)?;
        let name = reachable(name)?;
        if Self::alias(&parent, &name)? {
            return Err(FsError::NameNotHoldable);
        }
        let h = nt::open(
            Some(&parent),
            &name,
            FILE_WRITE_DATA,
            Share::All,
            Disposition::Create,
            Kind::NotFolder,
        )
        .map_err(Status::to_fs)?;
        drop(h);
        Ok(())
    }

    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()> {
        let f = self.open_file(path, FILE_WRITE_DATA)?;
        Self::write_file(&f, offset, data)
    }

    fn truncate(&mut self, path: &LocalPath, len: u64) -> FsResult<()> {
        let f = self.open_file(path, FILE_WRITE_DATA)?;
        f.set_len(len).map_err(|e| from_io(&e))
    }

    fn set_meta(&mut self, path: &LocalPath, mtime_ns: i64, _exec: bool) -> FsResult<()> {
        // Windows has no execute bit: Hearth's is kept on Hearth only.
        // The time is set through the right to write attributes alone,
        // so a read-only file takes its time too.
        let f = self.open_file(path, FILE_WRITE_ATTRIBUTES)?;
        let to = if mtime_ns >= 0 {
            UNIX_EPOCH + Duration::from_nanos(mtime_ns.unsigned_abs())
        } else {
            UNIX_EPOCH - Duration::from_nanos(mtime_ns.unsigned_abs())
        };
        f.set_modified(to).map_err(|e| from_io(&e))
    }

    fn sync_file(&mut self, path: &LocalPath) -> FsResult<()> {
        let f = self.open_file(path, FILE_WRITE_DATA)?;
        f.sync_all().map_err(|e| from_io(&e))
    }

    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        let root = self.open_root()?;
        let h = Self::open_dir(root, &path.0, true)?;
        nt::flush(&h).map_err(Status::to_fs)
    }

    fn sync_many(
        &mut self,
        files: &[LocalPath],
        dirs: &[LocalPath],
        _at_once: usize,
    ) -> Vec<FsResult<()>> {
        // One after another: NTFS's flush of a file's data and of its log
        // is taken by the volume as it comes. (Flushing in parallel, as
        // Linux does, is to be measured: docs/performance.md.)
        let mut out = Vec::with_capacity(files.len() + dirs.len());
        for f in files {
            out.push(self.sync_file(f));
        }
        for d in dirs {
            out.push(self.sync_dir(d));
        }
        out
    }

    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        let (fdir, fname) = self.parent_of(from, false)?;
        let (tdir, tname) = self.parent_of(to, false)?;
        let tname = reachable(tname)?;
        if Self::alias(&tdir, &tname)? {
            return Err(FsError::NameNotHoldable);
        }
        // A download leaving the engine's temporary folder for its place
        // takes the permissions a file made there gets (finding 5).
        if in_tmp(from) && !in_tmp(to) {
            Self::inherit_in(&fdir, &fname, &tdir).map_err(Status::to_fs)?;
        }
        let h = nt::open(
            Some(&fdir),
            &fname,
            DELETE | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Any,
        )
        .map_err(Status::to_fs)?;
        nt::rename(&h, &tdir, &tname, Replace::Never).map_err(|st| match st {
            // A folder with a file open anywhere below it is refused as
            // "access denied", the answer a missing right gets too. The
            // right to remove its old name is in the handle, so where the
            // folder it goes to may be written it is in use.
            nt::ACCESS_DENIED if Self::is_folder(&h) && Self::takes_folders(&tdir) => {
                FsError::InUse
            }
            // A folder moved into itself or below itself.
            nt::INVALID_PARAMETER => FsError::Io("a folder cannot move into itself".into()),
            st => st.to_fs(),
        })
    }

    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        // The swap makes its swap name beside `a`, in the folder `repair`
        // looks in: the engine's temporary folder, where its downloads are.
        if !in_tmp(a) {
            return Err(FsError::Io(format!(
                "refused: on Windows a swap's first file must be in the engine's temporary \
                 folder, not {}",
                a.display()
            )));
        }
        let (adir, aname) = self.parent_of(a, false)?;
        let (bdir, bname) = self.parent_of(b, false)?;
        if Self::alias(&bdir, &bname)? {
            return Err(FsError::NotFound);
        }
        // The download takes the permissions a file made in `b`'s folder
        // gets there, before it takes any other name (finding 5).
        let inherit = || Self::inherit_in(&adir, &aname, &bdir);
        swap::exchange(&adir, &aname, &bdir, &bname, Some(&inherit)).map_err(|f| {
            if matches!(f, swap::Failed::LeftForRepair(_)) {
                self.repair_due = true;
            }
            f.to_fs()
        })
    }

    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        let (parent, name) = self.parent_of(path, false)?;
        let name = reachable(name)?;
        if Self::alias(&parent, &name)? {
            return Err(FsError::NameNotHoldable);
        }
        let h = nt::open(
            Some(&parent),
            &name,
            FILE_LIST_DIRECTORY,
            Share::All,
            Disposition::Create,
            Kind::Folder,
        )
        .map_err(Status::to_fs)?;
        drop(h);
        Ok(())
    }

    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        let (parent, name) = self.parent_of(path, false)?;
        let h = nt::open(
            Some(&parent),
            &name,
            DELETE | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Folder,
        )
        .map_err(Status::to_fs)?;
        let tag: nt::TagInfo =
            nt::query(&h, nt::FILE_ATTRIBUTE_TAG_INFORMATION).map_err(Status::to_fs)?;
        if tag.file_attributes & ATTR_REPARSE_POINT != 0 {
            return Err(FsError::NotAFolder);
        }
        nt::unlink(&h).map_err(Status::to_fs)
    }

    fn remove_temp(&mut self, path: &LocalPath) -> FsResult<()> {
        if !is_engine_temp(path) {
            return Err(FsError::Io(format!(
                "refused: {} is not one of the engine's temporary files",
                path.display()
            )));
        }
        let (parent, name) = self.parent_of(path, false)?;
        let h = nt::open(
            Some(&parent),
            &name,
            DELETE | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Any,
        )
        .map_err(Status::to_fs)?;
        // A temporary name used for a folder's middle step is removed only
        // when empty: never recursively (the system refuses a folder that
        // is not empty: `NotEmpty`).
        nt::unlink(&h).map_err(Status::to_fs)
    }

    fn free_space(&mut self) -> FsResult<u64> {
        let root = self.open_root()?;
        nt::free_bytes(root).map_err(Status::to_fs)
    }
}

impl WindowsFs {
    /// Whether an open item is a folder.
    fn is_folder(h: &OwnedHandle) -> bool {
        nt::query::<nt::TagInfo>(h, nt::FILE_ATTRIBUTE_TAG_INFORMATION)
            .is_ok_and(|t| t.file_attributes & nt::ATTR_DIRECTORY != 0)
    }

    /// Whether this process may make a folder in an open folder.
    fn takes_folders(dir: &OwnedHandle) -> bool {
        nt::open(
            Some(dir),
            &[],
            FILE_ADD_SUBDIRECTORY,
            Share::All,
            Disposition::Open,
            Kind::Folder,
        )
        .is_ok()
    }

    /// Gives the file `name` in the open folder `dir` the access list a
    /// file made in the open folder `to` gets there (`nt::take_folders_inheritance`).
    fn inherit_in(dir: &OwnedHandle, name: &[u16], to: &OwnedHandle) -> Result<(), Status> {
        let file = nt::open(
            Some(dir),
            name,
            nt::WRITE_DAC | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::NotFolder,
        )?;
        let folder = nt::open(
            Some(to),
            &[],
            nt::READ_CONTROL | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Folder,
        )?;
        nt::take_folders_inheritance(&file, &folder)
    }

    /// Whether `name` in the open folder `dir` reaches an item only as
    /// that item's short (8.3) name: NTFS opens an item by either name,
    /// and the engine knows items by their long names alone (finding 6
    /// of the review of 2026-12-15). False when nothing is there.
    fn alias(dir: &OwnedHandle, name: &[u16]) -> FsResult<bool> {
        if !names::may_be_short_name(name) {
            return Ok(false);
        }
        let h = match nt::open(
            Some(dir),
            name,
            FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Any,
        ) {
            Ok(h) => h,
            Err(st) => {
                return match st.to_fs() {
                    FsError::NotFound | FsError::NotAFolder => Ok(false),
                    e => Err(e),
                };
            }
        };
        let long = nt::own_name(&h).map_err(Status::to_fs)?;
        Ok(!names::same_name(&long, name))
    }

    /// Up to `len` bytes from `offset` of an open file; fewer only at its
    /// end.
    fn read_file(f: &File, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        // The buffer grows with what is read, never by what is asked.
        let mut out = Vec::new();
        let mut buf = vec![0u8; usize::try_from(len.min(1 << 20)).unwrap_or(1 << 20)];
        let mut at = offset;
        let end = offset.saturating_add(len);
        while at < end {
            let want = usize::try_from((end - at).min(buf.len() as u64)).unwrap_or(buf.len());
            let n = match f.seek_read(&mut buf[..want], at) {
                Ok(n) => n,
                // Reading at or past the end.
                Err(e) if e.raw_os_error() == Some(38) => 0, // ERROR_HANDLE_EOF
                Err(e) => return Err(from_io(&e)),
            };
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            at += n as u64;
        }
        Ok(out)
    }

    /// Writes all of `data` at `offset` of an open file.
    fn write_file(f: &File, mut offset: u64, mut data: &[u8]) -> FsResult<()> {
        while !data.is_empty() {
            let n = f.seek_write(data, offset).map_err(|e| from_io(&e))?;
            if n == 0 {
                return Err(FsError::Io("the disk took no bytes".into()));
            }
            data = &data[n..];
            offset += n as u64;
        }
        Ok(())
    }

    /// Marks the entry `name` of the open folder `dir` hidden.
    fn set_hidden(dir: &OwnedHandle, name: &[u16]) -> FsResult<()> {
        let h = nt::open(
            Some(dir),
            name,
            FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::Any,
        )
        .map_err(Status::to_fs)?;
        let w = item_of(&h).map_err(Status::to_fs)?;
        nt::set_attributes(&h, w.attributes | ATTR_HIDDEN).map_err(Status::to_fs)
    }
}

#[cfg(test)]
mod fs_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod watch_tests;
