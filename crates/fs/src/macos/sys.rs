//! What `unix` asks of macOS, one function each. `linux::sys` has the
//! same functions.
//!
//! How a path is kept below the root, and where that is weaker than on
//! Linux:
//!
//! - A symbolic link anywhere on a path is refused by the kernel
//!   (`O_NOFOLLOW_ANY`, macOS 11), as on Linux.
//! - macOS has no flag against entering another mounted file system. The
//!   folder reached is asked for its device instead, and given back to
//!   nobody when it is not the device the walk began on. So a mount inside
//!   the root is opened for a moment, and never read, listed or written.
//! - An open folder keeps its volume from being ejected, as on Linux.

use std::ffi::{CStr, OsStr};
use std::os::fd::{BorrowedFd, OwnedFd};

use hearth_sync_core::fs::{EntryKind, FsError, FsResult, Meta};
use rustix::fs::{Access, AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;

use crate::identity::from_stat;
use crate::unix::{link_target, map_errno};

/// The system's limit for one path, its closing NUL included.
pub(crate) const PATH_LIMIT: usize = 1024;

/// How a folder is opened that is only passed through or named in a call:
/// `O_SEARCH`, which needs the right to enter it and none to list it.
pub(crate) const WAY: OFlags = OFlags::from_bits_retain(libc::O_SEARCH.cast_unsigned());

/// The root's volume.
#[derive(Debug)]
pub(crate) struct Volume {
    /// Its device number while it is mounted, for telling mount points
    /// apart.
    dev: libc::dev_t,
    /// Its own id, made of its UUID. The device number is given out anew
    /// at every start of the machine and every time a disk is plugged in,
    /// so it says nothing of which volume this is.
    id: u64,
}

/// Opens `path` below `from`: `LOOP` for a link on it, `XDEV` for another
/// mounted file system.
pub(crate) fn open_beneath(
    from: BorrowedFd<'_>,
    path: &OsStr,
    flags: OFlags,
) -> Result<OwnedFd, Errno> {
    let fd = rustix::fs::openat(from, path, flags | OFlags::NOFOLLOW_ANY, Mode::empty())?;
    if rustix::fs::fstat(&fd)?.st_dev != rustix::fs::fstat(from)?.st_dev {
        return Err(Errno::XDEV);
    }
    Ok(fd)
}

/// Opens the entry `name` of an open folder, never through a link.
pub(crate) fn open_entry(dir: &OwnedFd, name: &OsStr, flags: OFlags) -> Result<OwnedFd, Errno> {
    rustix::fs::openat(dir, name, flags | OFlags::NOFOLLOW, Mode::empty())
}

/// Whether `held` is the folder just opened as `now`. (That it is still
/// linked follows: a path led to it a moment ago. APFS does not say it in
/// a removed folder's link count, so it is not asked.)
pub(crate) fn is_still(held: &OwnedFd, now: &OwnedFd) -> bool {
    match (rustix::fs::fstat(held), rustix::fs::fstat(now)) {
        (Ok(a), Ok(b)) => (a.st_dev, a.st_ino) == (b.st_dev, b.st_ino),
        _ => false,
    }
}

/// The volume an open folder is on.
pub(crate) fn volume_of(dir: &OwnedFd) -> FsResult<Volume> {
    let dev = rustix::fs::fstat(dir)
        .map_err(|_| FsError::RootUnavailable)?
        .st_dev;
    let uuid = volume_uuid(dir, dev).map_err(map_errno)?;
    if uuid == 0 {
        return Err(FsError::Io("this volume has no id of its own".into()));
    }
    // Both halves of the UUID: 64 of its 122 random bits are as good as
    // all to tell a person's volumes apart.
    let (high, low) = (uuid >> 64, uuid & u128::from(u64::MAX));
    let id = u64::try_from(high ^ low).unwrap_or(u64::MAX);
    Ok(Volume { dev, id })
}

/// The volume's id, the same at every mount.
// The signature is Linux's, whose call can fail.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn volume_id(_root: &OwnedFd, volume: &Volume) -> FsResult<u64> {
    Ok(volume.id)
}

/// The UUID of the volume `dir` is on, `dev` being its device number;
/// zero where the volume has none.
fn volume_uuid(dir: &OwnedFd, dev: libc::dev_t) -> Result<u128, Errno> {
    /// What the system writes for this one attribute: the length of the
    /// whole answer, then the 16 bytes (sys/attr.h, `uuid_t`).
    #[repr(C)]
    struct Answer {
        length: u32,
        uuid: [u8; 16],
    }
    // The system answers for a volume only at its mount point, by path.
    let mount = rustix::fs::fstatfs(dir)?.f_mntonname;
    let mount: Vec<u8> = mount.iter().map(|c| c.cast_unsigned()).collect();
    let mount = CStr::from_bytes_until_nul(&mount).map_err(|_| Errno::INVAL)?;
    let mut asked = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut answer = Answer {
        length: 0,
        uuid: [0; 16],
    };
    // SAFETY: `mount` is a live C string and `asked` a live `attrlist`,
    // both only read; `answer` is writable and the size given is its own,
    // so nothing is written outside it, and it is plain integers, of which
    // any bytes are a valid value. Nothing is kept past the call.
    let done = unsafe {
        libc::getattrlist(
            mount.as_ptr(),
            (&raw mut asked).cast(),
            (&raw mut answer).cast(),
            size_of::<Answer>(),
            0,
        )
    };
    if done != 0 {
        return Err(Errno::from_io_error(&std::io::Error::last_os_error()).unwrap_or(Errno::IO));
    }
    // Another volume may have been mounted there since the folder said
    // where its own is.
    if rustix::fs::stat(mount)?.st_dev != dev {
        return Err(Errno::XDEV);
    }
    Ok(u128::from_be_bytes(answer.uuid))
}

/// Free bytes for this user on the volume. (`statfs`: the counts of
/// `statvfs` are 32 bits wide here, too few for a large disk.)
pub(crate) fn free_space(root: &OwnedFd) -> Result<u64, Errno> {
    let fs = rustix::fs::fstatfs(root)?;
    Ok(fs.f_bavail.saturating_mul(u64::from(fs.f_bsize)))
}

/// Flushes an open file or folder to stable storage. `fsync` here only
/// hands the bytes to the drive, which may keep them in its own memory;
/// `F_FULLFSYNC` has the drive write them as well.
pub(crate) fn flush(fd: &OwnedFd) -> Result<(), Errno> {
    rustix::fs::fcntl_fullfsync(fd)
}

/// Whether this process may make, rename and remove entries in an open
/// folder, as `access(2)` with `W_OK | X_OK` reads its rules (ACLs, a
/// locked folder and a read-only volume included).
pub(crate) fn access_to_change(dir: &OwnedFd) -> Result<(), Errno> {
    rustix::fs::accessat(
        dir,
        ".",
        Access::WRITE_OK | Access::EXEC_OK,
        AtFlags::EACCESS,
    )
}

/// Whether an error says that the volume has no such call.
pub(crate) fn is_not_offered(e: Errno) -> bool {
    e == Errno::NOTSUP || e == Errno::OPNOTSUPP
}

/// What kind of item stands at `name` in an open folder.
pub(crate) fn kind_at(dir: &OwnedFd, name: &OsStr) -> Result<FileType, Errno> {
    let st = rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(FileType::from_raw_mode(st.st_mode))
}

/// The entry `name` of an open folder, from one `fstatat`. An item on
/// another device than the root's is `Special`: the root of a mount.
pub(crate) fn look(dir: &OwnedFd, name: &OsStr, volume: &Volume) -> Result<Meta, Errno> {
    let st = rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let kind = if st.st_dev == volume.dev {
        match FileType::from_raw_mode(st.st_mode) {
            FileType::RegularFile => EntryKind::File,
            FileType::Directory => EntryKind::Folder,
            FileType::Symlink => EntryKind::Symlink(link_target(dir, name)),
            _ => EntryKind::Special,
        }
    } else {
        EntryKind::Special
    };
    Ok(from_stat(&st, kind, volume.id))
}

/// The root folder itself.
pub(crate) fn look_at_root(root: &OwnedFd, volume: &Volume) -> Result<Meta, Errno> {
    let st = rustix::fs::fstat(root)?;
    Ok(from_stat(&st, EntryKind::Folder, volume.id))
}
