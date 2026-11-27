//! Linux: the core's `Fs` on a real folder, the volume probe and the
//! inotify watcher.
//!
//! How a path is reached. The root folder is opened by its path (the one
//! place a symbolic link is followed: the person chose that path). Every
//! path below it is resolved with `openat2` and `RESOLVE_BENEATH |
//! RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV` from the
//! root's descriptor, and the last name is then acted on relative to its
//! folder's descriptor with "do not follow" flags. So a link or a mount
//! that appears inside the root, even in the middle of a call, can never
//! lead a read, write, rename or removal outside it: the kernel refuses
//! the path instead (docs/sync.md 3.9).
//!
//! Invariants:
//!
//! - `identity` is the device and inode of the root folder found at the
//!   first call (or at the last `write_marker`). A different folder at the
//!   root's path, or none, answers `RootUnavailable` to every call (I6).
//! - Nothing is unlinked except by `remove_temp` (only `.hearthsync/tmp/*`
//!   or a `*.hearthtmp` name) and `remove_held` (only below
//!   `.hearthsync/held/`); both refuse anything else without touching it.
//! - `exchange` and `rename_noreplace` are single `renameat2` calls: the
//!   kernel makes them atomic, and neither ever replaces what is at the
//!   target.
//! - Entries on another mounted file system (a mount point inside the
//!   root) are reported as `Special`, so the engine skips them (3.9).

mod errno;
pub mod probe;
pub mod watch;

use std::ffi::{CStr, OsStr};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use hearth_sync_core::fs::{DirEntry, EntryKind, Fs, FsError, FsResult, Meta};
use hearth_sync_core::ids::FileId;
use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath, TEMP_SUFFIX};
use rustix::fs::{
    AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, ResolveFlags, Statx, StatxAttributes,
    StatxFlags, Timespec, Timestamps,
};
use rustix::io::Errno;

pub use probe::{ProbeError, VolumeProbe, probe};
pub use watch::{WatchEvent, Watcher};

use errno::{map_errno, map_resolve_errno};

/// The name of the root marker inside `.hearthsync` (docs/sync.md 3.11).
const MARKER: &str = "root";

/// The root folder's identity: which folder the engine is syncing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RootIdentity {
    dev_major: u32,
    dev_minor: u32,
    ino: u64,
}

/// The sync root on a Linux file system, as the core's `Fs`.
#[derive(Debug)]
pub struct LinuxFs {
    /// The root's path as the person gave it (absolute).
    root: PathBuf,
    /// The folder found at `root` first; see the module's invariants.
    identity: Option<RootIdentity>,
}

/// The flags every path below the root is resolved with.
fn beneath() -> ResolveFlags {
    ResolveFlags::BENEATH
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_XDEV
}

/// The statx fields the engine reads: type, mode, inode, size and times.
fn statx_mask() -> StatxFlags {
    StatxFlags::TYPE
        | StatxFlags::MODE
        | StatxFlags::INO
        | StatxFlags::SIZE
        | StatxFlags::MTIME
        | StatxFlags::CTIME
}

/// Nanoseconds since 1970 from a statx time, saturating far outside the
/// range a file can have (year 2262).
fn ns(t: rustix::fs::StatxTimestamp) -> i64 {
    t.tv_sec
        .saturating_mul(1_000_000_000)
        .saturating_add(i64::from(t.tv_nsec))
}

/// One path component as the bytes the kernel takes, refusing what is not
/// a single name (empty, `.`, `..`, or holding `/` or NUL). Such a
/// component cannot come from a disk listing, and Hearth refuses such
/// names (sync-api.md 13); a path holding one is a fault upstream, and it
/// is refused here rather than misread as two components.
fn component(name: &LocalName) -> FsResult<&[u8]> {
    let b = name.0.as_slice();
    if b.is_empty() || b == b"." || b == b".." || b.contains(&b'/') || b.contains(&0) {
        return Err(FsError::NameNotHoldable);
    }
    Ok(b)
}

/// The relative path of components, joined with `/`, or `.` for none.
fn relative(parts: &[LocalName]) -> FsResult<Vec<u8>> {
    if parts.is_empty() {
        return Ok(b".".to_vec());
    }
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(component(p)?);
    }
    Ok(out)
}

/// A path's folder components and its last name. The root itself has no
/// name and cannot be created, renamed or removed through this interface.
fn split(path: &LocalPath) -> FsResult<(&[LocalName], &[u8])> {
    match path.0.split_last() {
        Some((last, dir)) => Ok((dir, component(last)?)),
        None => Err(FsError::Io("the sync root itself has no name".into())),
    }
}

/// Whether a path is one of the engine's own temporary files: anything in
/// `.hearthsync/tmp`, or a name ending in `.hearthtmp` (docs/sync.md 3.7).
fn is_engine_temp(path: &LocalPath) -> bool {
    let in_tmp = path.0.len() > 2 && path.0[0].0 == ENGINE_DIR.as_bytes() && path.0[1].0 == b"tmp";
    let beside = path
        .file_name()
        .is_some_and(|n| n.0.ends_with(TEMP_SUFFIX.as_bytes()));
    in_tmp || beside
}

/// Whether a path is below the holding area `.hearthsync/held/`.
fn is_held(path: &LocalPath) -> bool {
    path.0.len() > 2 && path.0[0].0 == ENGINE_DIR.as_bytes() && path.0[1].0 == b"held"
}

impl LinuxFs {
    /// The sync root at `root`, which must be an absolute path. Nothing is
    /// opened until the first call; the volume should have passed
    /// [`probe`] at set-up.
    ///
    /// # Errors
    ///
    /// `FsError::Io` when `root` is not absolute: a relative root would
    /// mean a different folder whenever the working directory changed.
    pub fn new(root: &Path) -> FsResult<LinuxFs> {
        if !root.is_absolute() {
            return Err(FsError::Io(format!(
                "the sync root must be an absolute path: {}",
                root.display()
            )));
        }
        Ok(LinuxFs {
            root: root.to_path_buf(),
            identity: None,
        })
    }

    /// The root's path.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Opens the root folder and checks that it is the one first found.
    fn open_root(&mut self) -> FsResult<OwnedFd> {
        let fd = rustix::fs::open(
            &self.root,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| FsError::RootUnavailable)?;
        let st = rustix::fs::statx(&fd, "", AtFlags::EMPTY_PATH, StatxFlags::INO)
            .map_err(|_| FsError::RootUnavailable)?;
        let now = RootIdentity {
            dev_major: st.stx_dev_major,
            dev_minor: st.stx_dev_minor,
            ino: st.stx_ino,
        };
        match self.identity {
            None => self.identity = Some(now),
            Some(was) if was != now => return Err(FsError::RootUnavailable),
            Some(_) => {}
        }
        Ok(fd)
    }

    /// Opens a folder below the root (none: the root itself) with `flags`,
    /// resolved beneath the root without links or mount crossings.
    fn open_dir(root: &OwnedFd, parts: &[LocalName], flags: OFlags) -> FsResult<OwnedFd> {
        let rel = relative(parts)?;
        rustix::fs::openat2(
            root,
            OsStr::from_bytes(&rel),
            flags | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            beneath(),
        )
        .map_err(map_resolve_errno)
    }

    /// The root and the folder holding a path's last name, opened for
    /// `*at` calls.
    fn parent_of(&mut self, path: &LocalPath) -> FsResult<(OwnedFd, Vec<u8>)> {
        let (dir, name) = split(path)?;
        let name = name.to_vec();
        let root = self.open_root()?;
        let parent = Self::open_dir(&root, dir, OFlags::PATH)?;
        Ok((parent, name))
    }

    /// Opens a regular file below the root, never following a link at its
    /// name and never blocking on a FIFO put there meanwhile.
    fn open_file(&mut self, path: &LocalPath, flags: OFlags) -> FsResult<OwnedFd> {
        let (parent, name) = self.parent_of(path)?;
        let fd = rustix::fs::openat(
            &parent,
            OsStr::from_bytes(&name),
            flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| match e {
            Errno::LOOP => FsError::Io("a symbolic link stands at this name".into()),
            e => map_errno(e),
        })?;
        let st = rustix::fs::fstat(&fd).map_err(map_errno)?;
        if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
            return Err(FsError::Io("not a regular file".into()));
        }
        Ok(fd)
    }

    /// The metadata of one entry, from its statx, relative to the root's
    /// device (another device, or a mount's root, is `Special`).
    fn meta(st: &Statx, root_dev: (u32, u32), link_target: Option<String>) -> Meta {
        let mode = u32::from(st.stx_mode);
        let kind = match FileType::from_raw_mode(mode) {
            _ if (st.stx_dev_major, st.stx_dev_minor) != root_dev => EntryKind::Special,
            _ if st.stx_attributes_mask.contains(StatxAttributes::MOUNT_ROOT)
                && st.stx_attributes.contains(StatxAttributes::MOUNT_ROOT) =>
            {
                EntryKind::Special
            }
            FileType::RegularFile => EntryKind::File,
            FileType::Directory => EntryKind::Folder,
            FileType::Symlink => EntryKind::Symlink(link_target.unwrap_or_default()),
            _ => EntryKind::Special,
        };
        let size = if kind == EntryKind::File {
            st.stx_size
        } else {
            0
        };
        Meta {
            kind,
            file_id: FileId {
                volume: (u64::from(st.stx_dev_major) << 32) | u64::from(st.stx_dev_minor),
                id: u128::from(st.stx_ino),
            },
            size,
            mtime_ns: ns(st.stx_mtime),
            ctime_ns: ns(st.stx_ctime),
            // The owner's execute bit is the one Hearth keeps (3.9).
            exec: mode & 0o100 != 0,
        }
    }

    /// The root folder's device, for telling mount points apart.
    fn root_dev(root: &OwnedFd) -> FsResult<(u32, u32)> {
        let st = rustix::fs::statx(root, "", AtFlags::EMPTY_PATH, StatxFlags::BASIC_STATS)
            .map_err(|_| FsError::RootUnavailable)?;
        Ok((st.stx_dev_major, st.stx_dev_minor))
    }

    /// The metadata of `name` in an open folder, or none if nothing is
    /// there.
    fn stat_at(dir: &OwnedFd, name: &[u8], root_dev: (u32, u32)) -> FsResult<Option<Meta>> {
        let name = OsStr::from_bytes(name);
        let st = match rustix::fs::statx(
            dir,
            name,
            AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
            statx_mask(),
        ) {
            Ok(st) => st,
            Err(Errno::NOENT) => return Ok(None),
            Err(e) => return Err(map_errno(e)),
        };
        let target = if FileType::from_raw_mode(u32::from(st.stx_mode)) == FileType::Symlink {
            rustix::fs::readlinkat(dir, name, Vec::new())
                .ok()
                .map(|t| t.to_string_lossy().into_owned())
        } else {
            None
        };
        Ok(Some(Self::meta(&st, root_dev, target)))
    }

    /// Removes an entry of the holding area and everything below it,
    /// without following links (a link inside is unlinked, never its
    /// target).
    fn remove_tree(dir: &OwnedFd, name: &[u8]) -> FsResult<()> {
        let os = OsStr::from_bytes(name);
        match rustix::fs::unlinkat(dir, os, AtFlags::empty()) {
            // Gone already is removed.
            Ok(()) | Err(Errno::NOENT) => return Ok(()),
            Err(Errno::ISDIR | Errno::PERM) => {}
            Err(e) => return Err(map_errno(e)),
        }
        let sub = rustix::fs::openat2(
            dir,
            os,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            beneath(),
        )
        .map_err(map_resolve_errno)?;
        let names = Self::names(&sub)?;
        for n in names {
            Self::remove_tree(&sub, &n)?;
        }
        rustix::fs::unlinkat(dir, os, AtFlags::REMOVEDIR).map_err(map_errno)
    }

    /// The names in an open folder, without `.` and `..`.
    fn names(dir: &OwnedFd) -> FsResult<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        for e in Dir::read_from(dir).map_err(map_errno)? {
            let e = e.map_err(map_errno)?;
            let n: &CStr = e.file_name();
            let b = n.to_bytes();
            if b != b"." && b != b".." {
                out.push(b.to_vec());
            }
        }
        Ok(out)
    }

    /// Writes all of `data` at `offset` of an open file.
    fn pwrite_all(fd: &OwnedFd, mut offset: u64, mut data: &[u8]) -> FsResult<()> {
        while !data.is_empty() {
            let n = rustix::io::pwrite(fd, data, offset).map_err(map_errno)?;
            if n == 0 {
                return Err(FsError::Io("the disk took no bytes".into()));
            }
            data = &data[n..];
            offset += n as u64;
        }
        Ok(())
    }
}

impl Fs for LinuxFs {
    fn volume(&mut self) -> FsResult<u64> {
        let root = self.open_root()?;
        // The file system's id (from its UUID on ext4, btrfs, xfs), which
        // stays the same when a disk comes back under another device
        // number; st_dev does not.
        let vfs = rustix::fs::fstatvfs(&root).map_err(map_errno)?;
        Ok(vfs.f_fsid)
    }

    fn read_marker(&mut self) -> FsResult<Option<String>> {
        let path = LocalPath::from_strs(&[ENGINE_DIR, MARKER]);
        match self.open_file(&path, OFlags::RDONLY) {
            Ok(fd) => {
                let len = rustix::fs::fstat(&fd).map_err(map_errno)?.st_size;
                let bytes = Self::read_fd(&fd, 0, u64::try_from(len).unwrap_or(0))?;
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
            Err(FsError::NotFound | FsError::NotAFolder) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write_marker(&mut self, marker: &str) -> FsResult<()> {
        // A new marker names whatever folder now stands at the root's path
        // as the root (set-up, or `confirm_replaced_root`).
        self.identity = None;
        let root = self.open_root()?;
        match rustix::fs::mkdirat(&root, ENGINE_DIR, Mode::from_raw_mode(0o700)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Err(map_errno(e)),
        }
        let dir = Self::open_dir(
            &root,
            &[LocalName(ENGINE_DIR.as_bytes().to_vec())],
            OFlags::RDONLY,
        )?;
        let fresh = format!("{MARKER}.new");
        let fd = rustix::fs::openat(
            &dir,
            fresh.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(map_errno)?;
        Self::pwrite_all(&fd, 0, marker.as_bytes())?;
        rustix::fs::fsync(&fd).map_err(map_errno)?;
        drop(fd);
        // The marker is the engine's own file, never synced content: it is
        // the one rename here allowed to replace.
        rustix::fs::renameat(&dir, fresh.as_str(), &dir, MARKER).map_err(map_errno)?;
        rustix::fs::fsync(&dir).map_err(map_errno)?;
        let root_rd = Self::open_dir(&root, &[], OFlags::RDONLY)?;
        rustix::fs::fsync(&root_rd).map_err(map_errno)
    }

    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        let root = self.open_root()?;
        let root_dev = Self::root_dev(&root)?;
        let fd = Self::open_dir(&root, &dir.0, OFlags::RDONLY)?;
        let mut out = Vec::new();
        for name in Self::names(&fd)? {
            // An entry removed between the listing and its statx is gone:
            // leaving it out is what a listing a moment later would show.
            if let Some(meta) = Self::stat_at(&fd, &name, root_dev)? {
                out.push(DirEntry {
                    name: LocalName(name),
                    meta,
                });
            }
        }
        Ok(out)
    }

    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>> {
        let root = self.open_root()?;
        let root_dev = Self::root_dev(&root)?;
        let Some((last, dir)) = path.0.split_last() else {
            let st = rustix::fs::statx(&root, "", AtFlags::EMPTY_PATH, statx_mask())
                .map_err(|_| FsError::RootUnavailable)?;
            return Ok(Some(Self::meta(&st, root_dev, None)));
        };
        let name = component(last)?;
        let parent = match Self::open_dir(&root, dir, OFlags::PATH) {
            Ok(p) => p,
            // Nothing there, or no folder on the way: nothing at the path.
            Err(FsError::NotFound | FsError::NotAFolder) => return Ok(None),
            Err(e) => return Err(e),
        };
        Self::stat_at(&parent, name, root_dev)
    }

    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        let fd = self.open_file(path, OFlags::RDONLY)?;
        Self::read_fd(&fd, offset, len)
    }

    fn create(&mut self, path: &LocalPath) -> FsResult<()> {
        let (parent, name) = self.parent_of(path)?;
        // The mode is the system's default for new files (0666 less the
        // umask): ownership and other bits are not synced (3.9).
        let fd = rustix::fs::openat(
            &parent,
            OsStr::from_bytes(&name),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o666),
        )
        .map_err(map_errno)?;
        drop(fd);
        Ok(())
    }

    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()> {
        let fd = self.open_file(path, OFlags::WRONLY)?;
        Self::pwrite_all(&fd, offset, data)
    }

    fn truncate(&mut self, path: &LocalPath, len: u64) -> FsResult<()> {
        let fd = self.open_file(path, OFlags::WRONLY)?;
        rustix::fs::ftruncate(&fd, len).map_err(map_errno)
    }

    fn set_meta(&mut self, path: &LocalPath, mtime_ns: i64, exec: bool) -> FsResult<()> {
        // Opened for reading: a read-only file (a read-only share, 3.9)
        // still takes its time and mode from its owner.
        let fd = self.open_file(path, OFlags::RDONLY)?;
        let times = Timestamps {
            last_access: Timespec {
                tv_sec: 0,
                tv_nsec: rustix::fs::UTIME_OMIT,
            },
            last_modification: Timespec {
                tv_sec: mtime_ns.div_euclid(1_000_000_000),
                tv_nsec: mtime_ns.rem_euclid(1_000_000_000),
            },
        };
        rustix::fs::futimens(&fd, &times).map_err(map_errno)?;
        let st = rustix::fs::fstat(&fd).map_err(map_errno)?;
        let mode = st.st_mode & 0o7777;
        // Execute where reading is allowed, as `chmod +x` does for the
        // usual modes; none at all when Hearth says not executable.
        let new = if exec {
            mode | ((mode & 0o444) >> 2)
        } else {
            mode & !0o111
        };
        if new != mode {
            rustix::fs::fchmod(&fd, Mode::from_raw_mode(new)).map_err(map_errno)?;
        }
        Ok(())
    }

    fn sync_file(&mut self, path: &LocalPath) -> FsResult<()> {
        let fd = self.open_file(path, OFlags::RDONLY)?;
        rustix::fs::fsync(&fd).map_err(map_errno)
    }

    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        let root = self.open_root()?;
        let fd = Self::open_dir(&root, &path.0, OFlags::RDONLY)?;
        rustix::fs::fsync(&fd).map_err(map_errno)
    }

    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        let (fdir, fname) = self.parent_of(from)?;
        let (tdir, tname) = self.parent_of(to)?;
        rustix::fs::renameat_with(
            &fdir,
            OsStr::from_bytes(&fname),
            &tdir,
            OsStr::from_bytes(&tname),
            RenameFlags::NOREPLACE,
        )
        .map_err(|e| match e {
            Errno::INVAL => FsError::Io("a folder cannot move into itself".into()),
            e => map_errno(e),
        })
    }

    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        let (adir, aname) = self.parent_of(a)?;
        let (bdir, bname) = self.parent_of(b)?;
        rustix::fs::renameat_with(
            &adir,
            OsStr::from_bytes(&aname),
            &bdir,
            OsStr::from_bytes(&bname),
            RenameFlags::EXCHANGE,
        )
        .map_err(|e| match e {
            // The probe refuses a volume without the exchange; meeting it
            // here means the root moved to one meanwhile.
            Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP => {
                FsError::Io("this volume cannot swap two files atomically".into())
            }
            e => map_errno(e),
        })
    }

    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        let (parent, name) = self.parent_of(path)?;
        rustix::fs::mkdirat(
            &parent,
            OsStr::from_bytes(&name),
            Mode::from_raw_mode(0o777),
        )
        .map_err(map_errno)
    }

    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        let (parent, name) = self.parent_of(path)?;
        rustix::fs::unlinkat(&parent, OsStr::from_bytes(&name), AtFlags::REMOVEDIR).map_err(|e| {
            match e {
                Errno::NOTEMPTY | Errno::EXIST => FsError::NotEmpty,
                e => map_errno(e),
            }
        })
    }

    fn remove_temp(&mut self, path: &LocalPath) -> FsResult<()> {
        if !is_engine_temp(path) {
            return Err(FsError::Io(format!(
                "refused: {} is not one of the engine's temporary files",
                path.display()
            )));
        }
        let (parent, name) = self.parent_of(path)?;
        let os = OsStr::from_bytes(&name);
        match rustix::fs::unlinkat(&parent, os, AtFlags::empty()) {
            // A temporary name used for a folder's middle step is removed
            // only when empty: never recursively.
            Err(Errno::ISDIR | Errno::PERM) => {
                rustix::fs::unlinkat(&parent, os, AtFlags::REMOVEDIR).map_err(|e| match e {
                    Errno::NOTEMPTY | Errno::EXIST => FsError::NotEmpty,
                    e => map_errno(e),
                })
            }
            r => r.map_err(map_errno),
        }
    }

    fn remove_held(&mut self, path: &LocalPath) -> FsResult<()> {
        if !is_held(path) {
            return Err(FsError::Io(format!(
                "refused: {} is not in the holding area",
                path.display()
            )));
        }
        let (parent, name) = self.parent_of(path)?;
        match rustix::fs::statx(
            &parent,
            OsStr::from_bytes(&name),
            AtFlags::SYMLINK_NOFOLLOW,
            StatxFlags::TYPE,
        ) {
            Ok(_) => Self::remove_tree(&parent, &name),
            Err(Errno::NOENT) => Err(FsError::NotFound),
            Err(e) => Err(map_errno(e)),
        }
    }

    fn free_space(&mut self) -> FsResult<u64> {
        let root = self.open_root()?;
        let vfs = rustix::fs::fstatvfs(&root).map_err(map_errno)?;
        Ok(vfs.f_bavail.saturating_mul(vfs.f_frsize))
    }
}

impl LinuxFs {
    /// Up to `len` bytes from `offset` of an open file; fewer only at its
    /// end.
    fn read_fd(fd: &OwnedFd, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        // The buffer grows with what is read, never by what is asked: a
        // large `len` near the end of a small file costs nothing.
        let mut out = Vec::new();
        let mut buf = vec![0u8; usize::try_from(len.min(1 << 20)).unwrap_or(1 << 20)];
        let mut at = offset;
        let end = offset.saturating_add(len);
        while at < end {
            let want = usize::try_from((end - at).min(buf.len() as u64)).unwrap_or(buf.len());
            let n = rustix::io::pread(fd, &mut buf[..want], at).map_err(map_errno)?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            at += n as u64;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
