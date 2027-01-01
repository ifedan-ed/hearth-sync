//! What a real disk reports of one item: its kind, its file number, its
//! birth time, its size and its times, as the core's `fs::Meta`.
//!
//! This is the one place that turns a system's answer into the facts the
//! engine knows an item by (docs/core-design.md, "A folder's identity"):
//! every `Fs::stat` and `Fs::list_dir` of a real file system is to build
//! its `Meta` from here, so that what `tests/real_disk_identity.rs` proves
//! of a real volume is proved of what the engine reads.
//!
//! Invariants:
//!
//! - One call, one look: every field comes from a single answer of the
//!   system about a single item (one `statx`, one `lstat`, one open
//!   handle), never from two looks a rename could fall between.
//! - A link is reported as a link; nothing is followed.
//! - `birth_ns` is none exactly where the system says it keeps no birth
//!   time for the item. It is never zero, never the modification time and
//!   never a guess.
//! - The file number is the whole number the system has: device and inode
//!   on Linux and macOS, the volume serial number and the 128-bit file id
//!   on Windows (the 64-bit index is not unique on `ReFS`).
//!
//! What this does not do, because it needs the sync root: an item on
//! another device than the root, or the root of a mount, is `Special` to
//! the engine; the `Fs` implementation decides that from the kind and the
//! volume returned here.

use std::io;
use std::path::Path;

use hearth_sync_core::fs::Meta;

/// The metadata of the item at `path`, or none if nothing is there (also
/// when a part of the path is not a folder).
///
/// # Errors
///
/// The system's error when the item cannot be looked at for any other
/// reason (no right to search its folder, a disk that fails).
pub fn read(path: &Path) -> io::Result<Option<Meta>> {
    imp::read(path)
}

/// Nanoseconds since 1970 from seconds and nanoseconds, saturating far
/// outside the range a file can have (year 2262).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn ns(sec: i64, nsec: i64) -> i64 {
    sec.saturating_mul(1_000_000_000).saturating_add(nsec)
}

/// A link's target as text, for the problem list; empty when it cannot be
/// read (the link went away since the look).
fn link_target(path: &Path) -> String {
    std::fs::read_link(path).map_or_else(|_| String::new(), |t| t.to_string_lossy().into_owned())
}

/// The one conversion of a Linux statx answer into `Meta`, for
/// `LinuxFs` (`linux`), which looks relative to its held folders.
#[cfg(target_os = "linux")]
pub(crate) use imp::{STATX_FIELDS, from_statx};

/// The one conversion of a macOS stat answer into `Meta`, for `MacFs`
/// (`macos`), which looks relative to its held folders.
#[cfg(target_os = "macos")]
pub(crate) use imp::from_stat;

/// The one conversion of what Windows says of an item into `Meta`, for
/// `WindowsFs`, which looks relative to its held folders.
#[cfg(windows)]
pub(crate) use imp::{WinItem, from_windows, item_of};

#[cfg(target_os = "linux")]
mod imp {
    use std::io;
    use std::path::Path;

    use hearth_sync_core::fs::{EntryKind, Meta};
    use hearth_sync_core::ids::FileId;
    use rustix::fs::{AtFlags, CWD, FileType, Statx, StatxFlags};
    use rustix::io::Errno;

    use super::{link_target, ns};

    /// One `statx`, not following a link. The birth time is asked for and
    /// taken only when the answer's mask says the volume filled it in:
    /// a volume that keeps none (ext2 and ext4 with 128-byte inodes, NFS
    /// before 4.2, many FUSE and network file systems) leaves the bit
    /// clear and the field zero.
    pub(super) fn read(path: &Path) -> io::Result<Option<Meta>> {
        let st = match rustix::fs::statx(
            CWD,
            path,
            AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
            STATX_FIELDS,
        ) {
            Ok(st) => st,
            Err(Errno::NOENT | Errno::NOTDIR) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let kind = match FileType::from_raw_mode(u32::from(st.stx_mode)) {
            FileType::RegularFile => EntryKind::File,
            FileType::Directory => EntryKind::Folder,
            FileType::Symlink => EntryKind::Symlink(link_target(path)),
            _ => EntryKind::Special,
        };
        Ok(Some(from_statx(&st, kind)))
    }

    /// The statx fields `from_statx` reads: asked for by every look of
    /// this crate on Linux (`read` here, `LinuxFs`'s `stat` and
    /// `list_dir`), so all build their `Meta` from the same answer.
    pub(crate) const STATX_FIELDS: StatxFlags = StatxFlags::BASIC_STATS.union(StatxFlags::BTIME);

    /// The engine's `Meta` of one statx answer (asked with
    /// `STATX_FIELDS`), with the kind the caller decided (`LinuxFs` makes
    /// an item on another device `Special`, which this reading cannot
    /// know). The one conversion of a Linux answer into what the engine
    /// knows an item by (the module's invariants).
    pub(crate) fn from_statx(st: &Statx, kind: EntryKind) -> Meta {
        let mode = u32::from(st.stx_mode);
        let has_birth = StatxFlags::from_bits_retain(st.stx_mask).contains(StatxFlags::BTIME);
        Meta {
            size: if kind == EntryKind::File {
                st.stx_size
            } else {
                0
            },
            kind,
            file_id: FileId {
                volume: (u64::from(st.stx_dev_major) << 32) | u64::from(st.stx_dev_minor),
                id: u128::from(st.stx_ino),
            },
            mtime_ns: ns(st.stx_mtime.tv_sec, i64::from(st.stx_mtime.tv_nsec)),
            ctime_ns: ns(st.stx_ctime.tv_sec, i64::from(st.stx_ctime.tv_nsec)),
            // The owner's execute bit is the one Hearth keeps (3.9).
            exec: mode & 0o100 != 0,
            birth_ns: has_birth.then(|| ns(st.stx_btime.tv_sec, i64::from(st.stx_btime.tv_nsec))),
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::io;
    use std::path::Path;

    use hearth_sync_core::fs::{EntryKind, Meta};
    use hearth_sync_core::ids::FileId;
    use rustix::fs::{FileType, Stat};
    use rustix::io::Errno;

    use super::{link_target, ns};

    /// One `lstat`.
    pub(super) fn read(path: &Path) -> io::Result<Option<Meta>> {
        let st = match rustix::fs::lstat(path) {
            Ok(st) => st,
            Err(Errno::NOENT | Errno::NOTDIR) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let kind = match FileType::from_raw_mode(st.st_mode) {
            FileType::RegularFile => EntryKind::File,
            FileType::Directory => EntryKind::Folder,
            FileType::Symlink => EntryKind::Symlink(link_target(path)),
            _ => EntryKind::Special,
        };
        Ok(Some(from_stat(&st, kind, device(&st))))
    }

    /// The device an item is on, as the number `read` tells volumes apart
    /// by.
    fn device(st: &Stat) -> u64 {
        u64::from(st.st_dev.cast_unsigned())
    }

    /// The engine's `Meta` of one stat answer, with the kind and the
    /// volume the caller decided: `MacFs` makes an item on another device
    /// `Special`, and names its volume by the volume's own id, since the
    /// device number changes from one start of the machine to the next.
    ///
    /// macOS has a birth time field for every item; a volume that keeps
    /// none answers zero there, which is reported as none (no file was
    /// made in the first nanosecond of 1970). Not proven on a real volume
    /// without birth times: the test runners have none.
    pub(crate) fn from_stat(st: &Stat, kind: EntryKind, volume: u64) -> Meta {
        let birth = (st.st_birthtime, st.st_birthtime_nsec);
        Meta {
            size: if kind == EntryKind::File {
                u64::try_from(st.st_size).unwrap_or(0)
            } else {
                0
            },
            kind,
            file_id: FileId {
                volume,
                id: u128::from(st.st_ino),
            },
            mtime_ns: ns(st.st_mtime, st.st_mtime_nsec),
            ctime_ns: ns(st.st_ctime, st.st_ctime_nsec),
            // The owner's execute bit is the one Hearth keeps (3.9).
            exec: st.st_mode & 0o100 != 0,
            birth_ns: (birth != (0, 0)).then(|| ns(birth.0, birth.1)),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::fs::OpenOptions;
    use std::io;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::os::windows::io::OwnedHandle;
    use std::path::Path;

    use hearth_sync_core::fs::{EntryKind, Meta};
    use hearth_sync_core::ids::FileId;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    use super::link_target;
    use crate::windows::nt::{self, ATTR_DIRECTORY, ATTR_REPARSE_POINT};

    /// 1601-01-01 to 1970-01-01 in the 100-nanosecond steps Windows counts
    /// file times in.
    const EPOCH_1970: i128 = 116_444_736_000_000_000;

    /// `IO_REPARSE_TAG_SYMLINK`.
    const TAG_SYMLINK: u32 = 0xA000_000C;

    /// Nanoseconds since 1970 from a Windows file time, saturating.
    fn ns(filetime: i64) -> i64 {
        let ns = (i128::from(filetime) - EPOCH_1970) * 100;
        i64::try_from(ns).unwrap_or(if ns < 0 { i64::MIN } else { i64::MAX })
    }

    /// `ERROR_FILE_NOT_FOUND` and `ERROR_PATH_NOT_FOUND` (a folder of the
    /// path is missing) and `ERROR_DIRECTORY` (a part of it is a file):
    /// nothing is at the path.
    fn nothing_there(e: &io::Error) -> bool {
        matches!(e.raw_os_error(), Some(2 | 3 | 267))
    }

    /// What Windows says of one item, from one handle or one record of a
    /// folder's listing: the fields `Meta` is made of.
    #[derive(Clone, Debug)]
    pub(crate) struct WinItem {
        /// `FILE_ATTRIBUTE_*`.
        pub(crate) attributes: u32,
        /// The reparse tag when the item is a reparse point.
        pub(crate) reparse_tag: u32,
        /// Creation, last write: the system's 100 ns steps since 1601.
        pub(crate) creation_time: i64,
        pub(crate) last_write_time: i64,
        /// The size in bytes.
        pub(crate) end_of_file: i64,
        /// The volume's serial number and the 128-bit file id.
        pub(crate) volume_serial: u64,
        pub(crate) file_id: [u8; 16],
    }

    /// What one open handle says of its item (four questions of the same
    /// handle: one item, even if its name is taken by another meanwhile).
    pub(crate) fn item_of(h: &OwnedHandle) -> Result<WinItem, nt::Status> {
        let basic: nt::BasicInfo = nt::query(h, nt::FILE_BASIC_INFORMATION)?;
        let std: nt::StandardInfo = nt::query(h, nt::FILE_STANDARD_INFORMATION)?;
        let tag: nt::TagInfo = nt::query(h, nt::FILE_ATTRIBUTE_TAG_INFORMATION)?;
        let id: nt::IdInfo = nt::query(h, nt::FILE_ID_INFORMATION)?;
        Ok(WinItem {
            attributes: basic.file_attributes,
            reparse_tag: tag.reparse_tag,
            creation_time: basic.creation_time,
            last_write_time: basic.last_write_time,
            end_of_file: std.end_of_file,
            volume_serial: id.volume_serial_number,
            file_id: id.file_id,
        })
    }

    /// The one conversion of what Windows says of an item into `Meta`,
    /// for `identity::read` and `WindowsFs` alike. `link` is the target's
    /// text of a symbolic link, when the caller can read it.
    ///
    /// - A symbolic link is `Symlink`. Any other reparse point (a cloud
    ///   file's placeholder, a deduplicated file, a junction) is a
    ///   `Placeholder`: its bytes are another program's, or another
    ///   folder's, to hand out, and an item can become one where it stands.
    /// - The change time Windows keeps is not read: `ctime_ns` is 0
    ///   (`fs::Meta`: "0 where the OS has none"); a hard link or a rename
    ///   moves it, and the engine's own swap makes both.
    /// - The birth time is the creation time; a volume that keeps none
    ///   answers zero, reported as none.
    pub(crate) fn from_windows(w: &WinItem, link: impl FnOnce() -> String) -> Meta {
        let kind = if w.attributes & ATTR_REPARSE_POINT != 0 {
            if w.reparse_tag == TAG_SYMLINK {
                EntryKind::Symlink(link())
            } else {
                EntryKind::Placeholder
            }
        } else if w.attributes & ATTR_DIRECTORY != 0 {
            EntryKind::Folder
        } else {
            EntryKind::File
        };
        Meta {
            size: if kind == EntryKind::File {
                u64::try_from(w.end_of_file).unwrap_or(0)
            } else {
                0
            },
            kind,
            file_id: FileId {
                volume: w.volume_serial,
                id: u128::from_le_bytes(w.file_id),
            },
            mtime_ns: ns(w.last_write_time),
            ctime_ns: 0,
            exec: false,
            birth_ns: (w.creation_time != 0).then(|| ns(w.creation_time)),
        }
    }

    /// One handle on the item itself (a link or a junction is opened, not
    /// what it points at; a folder needs the backup flag to be opened at
    /// all), asking only to read its attributes (which no other program's
    /// open can refuse), sharing everything, so the look never
    /// makes another program's open, rename or delete fail; then
    /// `item_of` and `from_windows`.
    pub(super) fn read(path: &Path) -> io::Result<Option<Meta>> {
        let file = match OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if nothing_there(&e) => return Ok(None),
            Err(e) => return Err(e),
        };
        let h = OwnedHandle::from(file);
        let w = item_of(&h).map_err(|st| {
            // FAT and exFAT keep no file number, and refuse the question:
            // the set-up probe meets that here, before it comes to the
            // swap, and the person reads these words.
            io::Error::other(if st.is_not_offered() {
                "this drive keeps no lasting number for a file: sync needs a folder on an NTFS \
                 drive"
                    .to_owned()
            } else {
                format!("status 0x{:08X}", st.0)
            })
        })?;
        Ok(Some(from_windows(&w, || link_target(path))))
    }
}
