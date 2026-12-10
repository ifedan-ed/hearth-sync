//! Linux: the core's `Fs` on a real folder and the inotify watcher. (The
//! volume probe is the crate's `probe`, the same on every system.)
#![forbid(unsafe_code)]
//!
//! How a path is reached. The root folder is opened by its path (the one
//! place a symbolic link is followed: the person chose that path) and
//! then held open. Every folder below it is resolved with `openat2` and
//! `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS |
//! RESOLVE_NO_XDEV` from the root's descriptor (module `resolve`). The
//! last name is then acted on relative to its folder's descriptor: a file
//! is opened with `openat2` and the same flags, everything else (create,
//! rename, remove, stat) names the entry in that folder and follows
//! nothing. So a link or a mount that appears inside the root can never
//! lead a read, write, rename or removal through it: the kernel refuses
//! the path instead (docs/sync.md 3.9).
//!
//! What no kernel flag closes, said plainly:
//!
//! - A folder's descriptor is held from its resolution to the act. If the
//!   person moves that very folder out of the root in that instant, the
//!   act (a create, a rename) lands in the folder where it now is.
//! - A file is looked at (`statx`) before it is opened, and a name that is
//!   not a regular file is not opened. A device node or FIFO swapped in
//!   between the look and the open is opened (without blocking) and then
//!   refused by a second look at the open descriptor; it is never read or
//!   written.
//!
//! Invariants:
//!
//! - `held` is the root folder itself, open for as long as this value
//!   lives (from the first call, or the last `write_marker` or
//!   `look_again`). An inode number is not given out again while a
//!   descriptor of it is open, so "the path leads to the same device and
//!   inode as `held`, and `held` is still linked" is true of the root
//!   folder alone: a folder removed and made again, another folder moved
//!   there, an empty mount point or nothing at all answer
//!   `RootUnavailable` to every call (I6). Only `write_marker` (set-up,
//!   or the person's `confirm-root`) and `look_again` (the host, together
//!   with `Engine::resume`, whose start-up guard then compares the marker
//!   and the volume with the database) make whatever stands at the path
//!   the root.
//! - Nothing is unlinked except by `remove_temp` (only `.hearthsync/tmp/*`
//!   or a `*.hearthtmp` name; a folder only when empty) and
//!   `remove_empty_dir` (an empty folder only); both refuse anything else
//!   without touching it.
//! - `exchange` and `rename_noreplace` are single `renameat2` calls: the
//!   kernel makes them atomic, and neither ever replaces what is at the
//!   target.
//! - Entries on another mounted file system (a mount point inside the
//!   root) are reported as `Special`, so the engine skips them (3.9). The
//!   root itself is a folder also when it is a mount point: a disk
//!   mounted as the synced folder is the usual case on a server.

mod errno;
mod resolve;
pub mod watch;

use std::ffi::{CStr, OsStr};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use hearth_sync_core::fs::{DirEntry, EntryKind, Fs, FsError, FsResult, Meta};
use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath, TEMP_SUFFIX};
use rustix::fs::{
    Access, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, Statx, StatxAttributes, StatxFlags,
    Timespec, Timestamps,
};
use rustix::io::Errno;

pub use watch::{WatchEvent, Watcher};

use errno::{map_errno, map_resolve_errno};
use resolve::{beneath, component, components};

use crate::identity::{STATX_FIELDS, from_statx};

/// The name of the root marker inside `.hearthsync` (docs/sync.md 3.11).
const MARKER: &str = "root";

/// Which folder a descriptor is: its device and inode, and whether it
/// is still linked into the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    dev: (u32, u32),
    ino: u64,
    linked: bool,
}

impl Identity {
    /// The identity of an open folder; none if it cannot be read (its
    /// disk is gone).
    fn of(fd: &OwnedFd) -> Option<Identity> {
        let st = rustix::fs::statx(
            fd,
            "",
            AtFlags::EMPTY_PATH,
            StatxFlags::INO | StatxFlags::NLINK,
        )
        .ok()?;
        Some(Identity {
            dev: (st.stx_dev_major, st.stx_dev_minor),
            ino: st.stx_ino,
            linked: st.stx_nlink > 0,
        })
    }
}

/// The sync root on a Linux file system, as the core's `Fs`.
#[derive(Debug)]
pub struct LinuxFs {
    /// The root's path as the person gave it (absolute).
    root: PathBuf,
    /// The root folder, held open; see the module's invariants.
    held: Option<OwnedFd>,
}

/// Flushes every descriptor given, all at the same time, one thread for
/// each; the answers in the order given. A descriptor that could not be
/// opened answers with its error.
fn flush_together(opened: Vec<FsResult<OwnedFd>>) -> Vec<FsResult<()>> {
    let flush = |fd: FsResult<OwnedFd>| fd.and_then(|fd| rustix::fs::fsync(&fd).map_err(map_errno));
    if opened.len() <= 1 {
        return opened.into_iter().map(flush).collect();
    }
    std::thread::scope(|scope| {
        let waiting: Vec<_> = opened
            .into_iter()
            .map(|fd| scope.spawn(move || flush(fd)))
            .collect();
        waiting
            .into_iter()
            .map(|w| {
                w.join()
                    .unwrap_or_else(|_| Err(FsError::Io("a flush ended without an answer".into())))
            })
            .collect()
    })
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
            held: None,
        })
    }

    /// The root's path.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Forgets which folder was the root, so that the next call takes
    /// whatever folder stands at the root's path now.
    ///
    /// This decides nothing by itself and must not be called alone: the
    /// host calls it only together with `Engine::resume()` after the
    /// engine stopped with `RootUnavailable` (a disk plugged in again
    /// comes back as another device; a folder restored comes back as
    /// another inode). The engine's start-up guard then reads the marker
    /// and the volume through this value and compares them with its
    /// database, and stops again unless the folder is the root that was
    /// set up.
    pub fn look_again(&mut self) {
        self.held = None;
    }

    /// The root folder, checked to be the one held (see the module's
    /// invariants); held from here on if none was.
    fn open_root(&mut self) -> FsResult<&OwnedFd> {
        let now = rustix::fs::open(
            &self.root,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| FsError::RootUnavailable)?;
        let at_path = Identity::of(&now).ok_or(FsError::RootUnavailable)?;
        match &self.held {
            Some(held) => {
                // A held folder that cannot be read is on a disk that
                // left; one that is no longer linked was removed.
                let ours = Identity::of(held).ok_or(FsError::RootUnavailable)?;
                if !ours.linked || ours.dev != at_path.dev || ours.ino != at_path.ino {
                    return Err(FsError::RootUnavailable);
                }
            }
            None => self.held = Some(now),
        }
        self.held.as_ref().ok_or(FsError::RootUnavailable)
    }

    /// Opens a folder below the root (none: the root itself) with `flags`,
    /// resolved beneath the root without links or mount crossings.
    fn open_dir(root: &OwnedFd, parts: &[LocalName], flags: OFlags) -> FsResult<OwnedFd> {
        let names = components(parts)?;
        resolve::open_dir(root, &names, flags).map_err(map_resolve_errno)
    }

    /// The folder holding a path's last name, opened for `*at` calls, and
    /// that name.
    fn parent_of(&mut self, path: &LocalPath) -> FsResult<(OwnedFd, Vec<u8>)> {
        let (dir, name) = split(path)?;
        let name = name.to_vec();
        let root = self.open_root()?;
        let parent = Self::open_dir(root, dir, OFlags::PATH)?;
        Ok((parent, name))
    }

    /// Opens a regular file below the root. Its name is resolved like the
    /// folders above it (no link, no other file system, nothing outside),
    /// and only a regular file is opened: see the module's text for the
    /// one instant this cannot close.
    fn open_file(&mut self, path: &LocalPath, flags: OFlags) -> FsResult<OwnedFd> {
        let (parent, name) = self.parent_of(path)?;
        let name = OsStr::from_bytes(&name);
        let seen = rustix::fs::statx(
            &parent,
            name,
            AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
            StatxFlags::TYPE,
        )
        .map_err(map_errno)?;
        match FileType::from_raw_mode(u32::from(seen.stx_mode)) {
            FileType::RegularFile => {}
            FileType::Symlink => {
                return Err(FsError::Io("a symbolic link stands at this name".into()));
            }
            _ => return Err(FsError::Io("not a regular file".into())),
        }
        // Never blocking, should a FIFO have taken the name since the look.
        let fd = rustix::fs::openat2(
            &parent,
            name,
            flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
            beneath(),
        )
        .map_err(|e| match e {
            Errno::LOOP => FsError::Io("a symbolic link stands at this name".into()),
            Errno::XDEV => FsError::Io("another file system is mounted at this name".into()),
            e => map_errno(e),
        })?;
        let st = rustix::fs::fstat(&fd).map_err(map_errno)?;
        if FileType::from_raw_mode(st.st_mode) != FileType::RegularFile {
            return Err(FsError::Io("not a regular file".into()));
        }
        Ok(fd)
    }

    /// What kind of entry a statx describes, relative to the root's
    /// device: anything on another device, or the root of a mount, is
    /// `Special`.
    fn entry_kind(st: &Statx, root_dev: (u32, u32), link_target: Option<String>) -> EntryKind {
        let mount_root = st.stx_attributes_mask.contains(StatxAttributes::MOUNT_ROOT)
            && st.stx_attributes.contains(StatxAttributes::MOUNT_ROOT);
        if (st.stx_dev_major, st.stx_dev_minor) != root_dev || mount_root {
            return EntryKind::Special;
        }
        match FileType::from_raw_mode(u32::from(st.stx_mode)) {
            FileType::RegularFile => EntryKind::File,
            FileType::Directory => EntryKind::Folder,
            FileType::Symlink => EntryKind::Symlink(link_target.unwrap_or_default()),
            _ => EntryKind::Special,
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
            STATX_FIELDS,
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
        let kind = Self::entry_kind(&st, root_dev, target);
        Ok(Some(from_statx(&st, kind)))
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
        // The file system's id. ext4 and btrfs derive it from the volume's
        // UUID, so it stays the same when a disk comes back under another
        // device number. xfs and some others derive it from the device
        // number: there a disk that comes back under another number is
        // another volume to the engine, which then stops and waits for
        // the person (the safe side).
        let vfs = rustix::fs::fstatvfs(root).map_err(map_errno)?;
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
        self.held = None;
        let root = self.open_root()?;
        match rustix::fs::mkdirat(root, ENGINE_DIR, Mode::from_raw_mode(0o700)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Err(map_errno(e)),
        }
        let dir = Self::open_dir(
            root,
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
        let root_rd = Self::open_dir(root, &[], OFlags::RDONLY)?;
        rustix::fs::fsync(&root_rd).map_err(map_errno)
    }

    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        let root = self.open_root()?;
        let root_dev = Self::root_dev(root)?;
        let fd = Self::open_dir(root, &dir.0, OFlags::RDONLY)?;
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
        let root_dev = Self::root_dev(root)?;
        let Some((last, dir)) = path.0.split_last() else {
            let st = rustix::fs::statx(root, "", AtFlags::EMPTY_PATH, STATX_FIELDS)
                .map_err(|_| FsError::RootUnavailable)?;
            // The root is the folder the person named, whatever it is
            // mounted as: only entries inside it are told apart by their
            // device or by being a mount's root.
            return Ok(Some(from_statx(&st, EntryKind::Folder)));
        };
        let name = component(last)?;
        let parent = match Self::open_dir(root, dir, OFlags::PATH) {
            Ok(p) => p,
            // Nothing there, or no folder on the way: nothing at the path.
            Err(FsError::NotFound | FsError::NotAFolder) => return Ok(None),
            Err(e) => return Err(e),
        };
        Self::stat_at(&parent, name, root_dev)
    }

    fn may_write_in(&mut self, dir: &LocalPath) -> FsResult<bool> {
        let root = self.open_root()?;
        // The folder itself, resolved as every folder is (no link, no
        // other file system); then the system's own access rules on it,
        // ACLs and a read-only mount included, as `access(2)` with
        // `W_OK | X_OK` reads them. The kernel takes no `AT_EMPTY_PATH`
        // for this call (EINVAL, measured), so the folder is named by its
        // open descriptor's entry in `/proc/self/fd`, which leads to that
        // very folder and no other (as the watcher names folders). Nothing
        // is written to find out.
        let fd = Self::open_dir(root, &dir.0, OFlags::PATH)?;
        let by_fd = format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&fd));
        match rustix::fs::accessat(
            rustix::fs::CWD,
            by_fd.as_str(),
            Access::WRITE_OK | Access::EXEC_OK,
            AtFlags::EACCESS,
        ) {
            Ok(()) => Ok(true),
            Err(Errno::ACCESS | Errno::PERM | Errno::ROFS) => Ok(false),
            Err(e) => Err(map_errno(e)),
        }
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
        let fd = Self::open_dir(root, &path.0, OFlags::RDONLY)?;
        rustix::fs::fsync(&fd).map_err(map_errno)
    }

    fn sync_many(
        &mut self,
        files: &[LocalPath],
        dirs: &[LocalPath],
        at_once: usize,
    ) -> Vec<FsResult<()>> {
        // Each file and folder is opened as `sync_file` and `sync_dir`
        // open it (beneath the root's descriptor, by `resolve`), here on
        // the caller's thread; only the flushes wait together. They go
        // `at_once` at a time, so no more descriptors than that are open
        // for them: the flushes of one round reach the volume together
        // and share its commits (a journal's group commit, a log tree's
        // one write for all who wait).
        let round = at_once.max(1);
        let mut out = Vec::with_capacity(files.len() + dirs.len());
        let all: Vec<(&LocalPath, bool)> = files
            .iter()
            .map(|f| (f, false))
            .chain(dirs.iter().map(|d| (d, true)))
            .collect();
        for part in all.chunks(round) {
            let mut opened = Vec::with_capacity(part.len());
            for (path, is_dir) in part {
                opened.push(if *is_dir {
                    self.open_root()
                        .and_then(|root| Self::open_dir(root, &path.0, OFlags::RDONLY))
                } else {
                    self.open_file(path, OFlags::RDONLY)
                });
            }
            out.extend(flush_together(opened));
        }
        out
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

    fn free_space(&mut self) -> FsResult<u64> {
        let root = self.open_root()?;
        let vfs = rustix::fs::fstatvfs(root).map_err(map_errno)?;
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
