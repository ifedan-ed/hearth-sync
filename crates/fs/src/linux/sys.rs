//! What `unix` asks of Linux, one function each. `macos::sys` has the
//! same functions.
//!
//! Every path below the root is resolved by the kernel with `openat2` and
//! `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS |
//! RESOLVE_NO_XDEV`: a path that would leave the folder it starts from,
//! pass through a symbolic link or enter another mounted file system is
//! refused before anything there is opened.

use std::ffi::OsStr;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};

use hearth_sync_core::fs::{EntryKind, FsError, FsResult, Meta};
use rustix::fs::{
    Access, AtFlags, FileType, Mode, OFlags, ResolveFlags, Statx, StatxAttributes, StatxFlags,
};
use rustix::io::Errno;

use crate::identity::{STATX_FIELDS, from_statx};
use crate::unix::{link_target, map_errno};

/// The system's limit for one path, its closing NUL included.
pub(crate) const PATH_LIMIT: usize = 4096;

/// How a folder is opened that is only passed through or named in a call.
pub(crate) const WAY: OFlags = OFlags::PATH;

/// The root's volume: its device, for telling mount points apart.
#[derive(Debug)]
pub(crate) struct Volume((u32, u32));

/// The flags every path below the root is resolved with.
fn beneath() -> ResolveFlags {
    ResolveFlags::BENEATH
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_XDEV
}

/// Opens `path` below `from`: `LOOP` for a link on it, `XDEV` for another
/// mounted file system.
pub(crate) fn open_beneath(
    from: BorrowedFd<'_>,
    path: &OsStr,
    flags: OFlags,
) -> Result<OwnedFd, Errno> {
    rustix::fs::openat2(from, path, flags, Mode::empty(), beneath())
}

/// Opens the entry `name` of an open folder, never through a link.
pub(crate) fn open_entry(dir: &OwnedFd, name: &OsStr, flags: OFlags) -> Result<OwnedFd, Errno> {
    rustix::fs::openat2(
        dir,
        name,
        flags | OFlags::NOFOLLOW,
        Mode::empty(),
        beneath(),
    )
}

/// Whether `held` is the folder just opened as `now`, and still linked
/// into the tree.
pub(crate) fn is_still(held: &OwnedFd, now: &OwnedFd) -> bool {
    let seen = |fd: &OwnedFd| {
        let fields = StatxFlags::INO | StatxFlags::NLINK;
        rustix::fs::statx(fd, "", AtFlags::EMPTY_PATH, fields).ok()
    };
    match (seen(held), seen(now)) {
        (Some(a), Some(b)) => {
            a.stx_nlink > 0
                && (a.stx_dev_major, a.stx_dev_minor, a.stx_ino)
                    == (b.stx_dev_major, b.stx_dev_minor, b.stx_ino)
        }
        _ => false,
    }
}

/// The volume an open folder is on.
pub(crate) fn volume_of(dir: &OwnedFd) -> FsResult<Volume> {
    let st = rustix::fs::statx(dir, "", AtFlags::EMPTY_PATH, StatxFlags::BASIC_STATS)
        .map_err(|_| FsError::RootUnavailable)?;
    Ok(Volume((st.stx_dev_major, st.stx_dev_minor)))
}

/// The file system's id. ext4 and btrfs derive it from the volume's UUID,
/// so it stays the same when a disk comes back under another device
/// number. xfs and some others derive it from the device number: there a
/// disk that comes back under another number is another volume to the
/// engine, which then stops and waits for the person (the safe side).
pub(crate) fn volume_id(root: &OwnedFd, _volume: &Volume) -> FsResult<u64> {
    let vfs = rustix::fs::fstatvfs(root).map_err(map_errno)?;
    Ok(vfs.f_fsid)
}

/// Free bytes for this user on the volume.
pub(crate) fn free_space(root: &OwnedFd) -> Result<u64, Errno> {
    let vfs = rustix::fs::fstatvfs(root)?;
    Ok(vfs.f_bavail.saturating_mul(vfs.f_frsize))
}

/// Flushes an open file or folder to stable storage.
pub(crate) fn flush(fd: &OwnedFd) -> Result<(), Errno> {
    rustix::fs::fsync(fd)
}

/// Whether this process may make, rename and remove entries in an open
/// folder, as `access(2)` with `W_OK | X_OK` reads its rules. The kernel
/// takes no `AT_EMPTY_PATH` for this call (EINVAL, measured), so the
/// folder is named by its open descriptor's entry in `/proc/self/fd`,
/// which leads to that very folder and no other (as the watcher names
/// folders).
pub(crate) fn access_to_change(dir: &OwnedFd) -> Result<(), Errno> {
    rustix::fs::accessat(
        rustix::fs::CWD,
        format!("/proc/self/fd/{}", dir.as_raw_fd()),
        Access::WRITE_OK | Access::EXEC_OK,
        AtFlags::EACCESS,
    )
}

/// Whether an error says that the volume or the kernel has no such call.
pub(crate) fn is_not_offered(e: Errno) -> bool {
    e == Errno::OPNOTSUPP
}

/// What kind of item stands at `name` in an open folder.
pub(crate) fn kind_at(dir: &OwnedFd, name: &OsStr) -> Result<FileType, Errno> {
    let st = statx(dir, name, StatxFlags::TYPE)?;
    Ok(FileType::from_raw_mode(u32::from(st.stx_mode)))
}

/// The entry `name` of an open folder, from one `statx`.
pub(crate) fn look(dir: &OwnedFd, name: &OsStr, volume: &Volume) -> Result<Meta, Errno> {
    let st = statx(dir, name, STATX_FIELDS)?;
    let kind = entry_kind(&st, volume, || link_target(dir, name));
    Ok(from_statx(&st, kind))
}

/// The root folder itself.
pub(crate) fn look_at_root(root: &OwnedFd, _volume: &Volume) -> Result<Meta, Errno> {
    let st = rustix::fs::statx(root, "", AtFlags::EMPTY_PATH, STATX_FIELDS)?;
    Ok(from_statx(&st, EntryKind::Folder))
}

/// One look at an entry, nothing followed or mounted for it.
fn statx(dir: &OwnedFd, name: &OsStr, fields: StatxFlags) -> Result<Statx, Errno> {
    let how = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    rustix::fs::statx(dir, name, how, fields)
}

/// What kind of entry a statx describes, relative to the root's device:
/// anything on another device, or the root of a mount, is `Special`.
fn entry_kind(st: &Statx, volume: &Volume, link: impl FnOnce() -> String) -> EntryKind {
    let mount_root = st.stx_attributes_mask.contains(StatxAttributes::MOUNT_ROOT)
        && st.stx_attributes.contains(StatxAttributes::MOUNT_ROOT);
    if (st.stx_dev_major, st.stx_dev_minor) != volume.0 || mount_root {
        return EntryKind::Special;
    }
    match FileType::from_raw_mode(u32::from(st.stx_mode)) {
        FileType::RegularFile => EntryKind::File,
        FileType::Directory => EntryKind::Folder,
        FileType::Symlink => EntryKind::Symlink(link()),
        _ => EntryKind::Special,
    }
}
