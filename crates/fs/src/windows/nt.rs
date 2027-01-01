//! The system's own file calls (the NT layer under Win32), wrapped so the
//! rest of the Windows module needs no `unsafe`: opening an entry by one
//! name relative to an open folder, reading and setting an open item's
//! information, listing an open folder, and the one table that turns the
//! system's status codes into the engine's `FsError` kinds.
//!
//! Why this layer and not Win32's path calls: every Win32 path call
//! (`CreateFileW`, `MoveFileExW`, `CreateHardLinkW`) takes a whole path
//! and rewrites it first (device names such as `CON`, trailing dots and
//! spaces dropped, a length limit of 260 without `\\?\`), and none can
//! start from an open folder. The NT calls take a folder's handle and one
//! name, as Linux's `openat` does, so the module resolves every path below
//! the held root one folder at a time and no link in between is followed
//! (module `resolve`), whatever its length.
//!
//! Invariants:
//!
//! - Every `unsafe` block here is one system call, or the reading of one
//!   record the system wrote into a buffer of ours, and says why it is
//!   sound. No pointer handed to the system outlives the call.
//! - Every open asks `FILE_OPEN_REPARSE_POINT`: a link, a junction or a
//!   mount point is opened itself, never what it points at; the caller
//!   decides from its reparse tag (`Info::reparse_tag`).
//! - Every open asks `OBJ_CASE_INSENSITIVE`, so a name is found as Win32
//!   finds it (and as the probe, which asks through Win32, measured).
//! - A status this table does not name becomes `FsError::Io` with its
//!   number, never a kind that would let the engine conclude something the
//!   disk did not say.

#![allow(unsafe_code)] // Each block below says why it is sound.

use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};

use hearth_sync_core::fs::FsError;
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_DISPOSITION_INFORMATION_EX, FILE_DISPOSITION_POSIX_SEMANTICS,
    FILE_ID_EXTD_DIR_INFORMATION, FILE_INFORMATION_CLASS, FILE_LINK_INFORMATION,
    FILE_OPEN_REPARSE_POINT, FILE_RENAME_INFORMATION, FILE_SYNCHRONOUS_IO_NONALERT,
    FileDispositionInformationEx, FileFsFullSizeInformation, FileIdExtdDirectoryInformation,
    FileLinkInformationEx, FileRenameInformationEx, NTCREATEFILE_CREATE_DISPOSITION,
    NTCREATEFILE_CREATE_OPTIONS, NtCreateFile, NtFlushBuffersFile, NtQueryDirectoryFile,
    NtQueryInformationFile, NtQueryVolumeInformationFile, NtSetInformationFile,
};
use windows_sys::Win32::Foundation::{HANDLE, NTSTATUS, OBJ_CASE_INSENSITIVE, UNICODE_STRING};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ACCESS_RIGHTS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

/// A status of the system's file calls. Negative values are failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Status(pub(crate) NTSTATUS);

// The status codes this module names (ntstatus.h). Written as the u32 the
// documentation prints, reinterpreted as the signed NTSTATUS.
macro_rules! status {
    ($($name:ident = $v:literal,)*) => {
        $(
            #[allow(clippy::cast_possible_wrap)] // The documented bit pattern, read as NTSTATUS.
            pub(crate) const $name: Status = Status($v as u32 as i32);
        )*
    };
}

status! {
    NO_MORE_FILES = 0x8000_0006,
    UNSUCCESSFUL = 0xC000_0001,
    INVALID_PARAMETER = 0xC000_000D,
    INVALID_DEVICE_REQUEST = 0xC000_0010,
    ACCESS_DENIED = 0xC000_0022,
    OBJECT_NAME_INVALID = 0xC000_0033,
    OBJECT_NAME_NOT_FOUND = 0xC000_0034,
    OBJECT_NAME_COLLISION = 0xC000_0035,
    OBJECT_PATH_INVALID = 0xC000_0039,
    OBJECT_PATH_NOT_FOUND = 0xC000_003A,
    OBJECT_PATH_SYNTAX_BAD = 0xC000_003B,
    SHARING_VIOLATION = 0xC000_0043,
    QUOTA_EXCEEDED = 0xC000_0044,
    FILE_LOCK_CONFLICT = 0xC000_0054,
    LOCK_NOT_GRANTED = 0xC000_0055,
    DELETE_PENDING = 0xC000_0056,
    DISK_FULL = 0xC000_007F,
    MEDIA_WRITE_PROTECTED = 0xC000_00A2,
    FILE_IS_A_DIRECTORY = 0xC000_00BA,
    NOT_SUPPORTED = 0xC000_00BB,
    NOT_SAME_DEVICE = 0xC000_00D4,
    DIRECTORY_NOT_EMPTY = 0xC000_0101,
    NOT_A_DIRECTORY = 0xC000_0103,
    NAME_TOO_LONG = 0xC000_0106,
    CANNOT_DELETE = 0xC000_0121,
    FILE_DELETED = 0xC000_0123,
    VOLUME_DISMOUNTED = 0xC000_026E,
    NO_SUCH_DEVICE = 0xC000_000E,
    DEVICE_NOT_READY = 0xC000_00A3,
    FILE_INVALID = 0xC000_0098,
    INVALID_INFO_CLASS = 0xC000_0003,
    NOT_IMPLEMENTED = 0xC000_0002,
}

impl Status {
    /// Whether the call failed (severity "error" or "warning" with no
    /// data, as the system's `NT_SUCCESS` reads it).
    pub(crate) fn failed(self) -> bool {
        self.0 < 0
    }

    /// The volume or the system does not offer the call or the flag asked
    /// for: FAT and exFAT have no hard links, a network share may not take
    /// the POSIX forms of rename and delete, an older Windows no `Ex`
    /// information class. The probe reads these as "not available".
    pub(crate) fn is_not_offered(self) -> bool {
        [
            NOT_SUPPORTED,
            INVALID_DEVICE_REQUEST,
            INVALID_PARAMETER,
            INVALID_INFO_CLASS,
            NOT_IMPLEMENTED,
        ]
        .contains(&self)
    }

    /// The engine's kind for this failure (crates/fs: "one table").
    pub(crate) fn to_fs(self) -> FsError {
        match self {
            OBJECT_NAME_NOT_FOUND | OBJECT_PATH_NOT_FOUND | DELETE_PENDING | FILE_DELETED => {
                FsError::NotFound
            }
            OBJECT_NAME_COLLISION => FsError::Exists,
            DIRECTORY_NOT_EMPTY => FsError::NotEmpty,
            NOT_A_DIRECTORY => FsError::NotAFolder,
            ACCESS_DENIED | CANNOT_DELETE | MEDIA_WRITE_PROTECTED => FsError::PermissionDenied,
            DISK_FULL | QUOTA_EXCEEDED => FsError::NoSpace,
            SHARING_VIOLATION | FILE_LOCK_CONFLICT | LOCK_NOT_GRANTED => FsError::InUse,
            NOT_SAME_DEVICE => FsError::CrossVolume,
            OBJECT_NAME_INVALID | OBJECT_PATH_INVALID | OBJECT_PATH_SYNTAX_BAD | NAME_TOO_LONG => {
                FsError::NameNotHoldable
            }
            VOLUME_DISMOUNTED | NO_SUCH_DEVICE | DEVICE_NOT_READY | FILE_INVALID => {
                FsError::RootUnavailable
            }
            Status(s) => FsError::Io(format!("the system answered status 0x{s:08X}")),
        }
    }
}

/// What to do when the name exists or not (`NtCreateFile`'s disposition).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    /// Open what is there; fail if nothing is.
    Open,
    /// Make a new item; fail if the name is taken.
    Create,
}

/// Whether the item to open must be a folder, must not be one, or may be
/// either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A folder only (`FILE_DIRECTORY_FILE`).
    Folder,
    /// Anything but a folder (`FILE_NON_DIRECTORY_FILE`).
    NotFolder,
    /// Either.
    Any,
}

/// `FILE_DIRECTORY_FILE` and `FILE_NON_DIRECTORY_FILE`.
const FILE_DIRECTORY_FILE: NTCREATEFILE_CREATE_OPTIONS = 0x1;
const FILE_NON_DIRECTORY_FILE: NTCREATEFILE_CREATE_OPTIONS = 0x40;

/// A name as the counted UTF-16 string the system reads, pointing into
/// `name` (which must outlive every use of the result).
fn counted(name: &[u16]) -> Result<UNICODE_STRING, Status> {
    // A name of more than 32,767 units cannot be a file name on any
    // volume (NTFS takes 255): refused before any call.
    let bytes = u16::try_from(name.len() * 2).map_err(|_| NAME_TOO_LONG)?;
    Ok(UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: name.as_ptr().cast_mut(),
    })
}

/// Opens `name`, one name relative to the open folder `dir` (or, with no
/// folder, a whole NT path such as `\??\C:\Users`), with the access asked,
/// sharing what `share` says, never following a reparse point at the
/// last name (the folders above it are the caller's: `resolve`).
///
/// # Errors
///
/// The system's status.
pub(crate) fn open(
    dir: Option<&OwnedHandle>,
    name: &[u16],
    access: FILE_ACCESS_RIGHTS,
    share: Share,
    disposition: Disposition,
    kind: Kind,
) -> Result<OwnedHandle, Status> {
    let us = counted(name)?;
    let attrs = OBJECT_ATTRIBUTES {
        Length: u32::try_from(size_of::<OBJECT_ATTRIBUTES>()).unwrap_or(u32::MAX),
        RootDirectory: dir.map_or(
            std::ptr::null_mut(),
            std::os::windows::io::AsRawHandle::as_raw_handle,
        ),
        ObjectName: &raw const us,
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: std::ptr::null(),
        SecurityQualityOfService: std::ptr::null(),
    };
    let mut io = IO_STATUS_BLOCK::default();
    let mut handle: HANDLE = std::ptr::null_mut();
    let disposition: NTCREATEFILE_CREATE_DISPOSITION = match disposition {
        Disposition::Open => 1,   // FILE_OPEN
        Disposition::Create => 2, // FILE_CREATE
    };
    let kind = match kind {
        Kind::Folder => FILE_DIRECTORY_FILE,
        Kind::NotFolder => FILE_NON_DIRECTORY_FILE,
        Kind::Any => 0,
    };
    // SYNCHRONIZE (0x0010_0000) with FILE_SYNCHRONOUS_IO_NONALERT: reads,
    // writes and listings on the handle finish before the call returns,
    // as the rest of the module assumes.
    let access = access | 0x0010_0000;
    // SAFETY: every pointer handed in (`handle`, `attrs` and through it
    // `us` and `name`, `io`) is to a live value of ours that outlives the
    // call; the attributes' length is their size; no extended attributes
    // are passed (null with length 0). On success the system wrote one
    // new handle into `handle`, which we then own.
    let st = unsafe {
        NtCreateFile(
            &raw mut handle,
            access,
            &raw const attrs,
            &raw mut io,
            std::ptr::null(),
            0x80, // FILE_ATTRIBUTE_NORMAL for an item made here
            share.bits(),
            disposition,
            kind | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            std::ptr::null(),
            0,
        )
    };
    let st = Status(st);
    if st.failed() {
        return Err(st);
    }
    // SAFETY: the call succeeded, so `handle` is a new handle that nothing
    // else owns; it is closed when the `OwnedHandle` drops.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// What other programs may do with an item while a handle of ours is
/// open on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Share {
    /// Read, write and delete: the handle never makes another program's
    /// open, rename or removal fail. Every look and every act of the
    /// engine's asks this, so no program sees a sharing violation because
    /// of the engine, but one: the swap's hold of the person's file.
    All,
    /// Read and write, not deletion: while the handle is open nobody can
    /// rename, remove or replace the item (the swap's hold, `swap`).
    ReadWrite,
}

impl Share {
    fn bits(self) -> u32 {
        match self {
            Share::All => FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            Share::ReadWrite => FILE_SHARE_READ | FILE_SHARE_WRITE,
        }
    }
}

/// Reads one information class of an open item into `T`, a plain
/// record of integers.
///
/// # Errors
///
/// The system's status.
pub(crate) fn query<T: Default + Copy + Plain>(
    h: &OwnedHandle,
    class: FILE_INFORMATION_CLASS,
) -> Result<T, Status> {
    let mut out = T::default();
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open for the call; the buffer is a live `T` of ours
    // and its size is passed, so the system writes nothing outside it;
    // `T: Plain` is a record of integers, for which any bytes written are
    // a valid value.
    let st = Status(unsafe {
        NtQueryInformationFile(
            h.as_raw_handle(),
            &raw mut io,
            (&raw mut out).cast(),
            u32::try_from(size_of::<T>()).unwrap_or(u32::MAX),
            class,
        )
    });
    if st.failed() { Err(st) } else { Ok(out) }
}

/// Marker of a record made of integers only, which the system may fill
/// with any bytes.
///
/// # Safety
///
/// Implemented only for `#[repr(C)]` records whose every field is an
/// integer, a bool the system writes as 0 or 1, or an array of those.
pub(crate) unsafe trait Plain {}

/// `FILE_STANDARD_INFORMATION` (class 5): sizes, links, folder or not.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct StandardInfo {
    pub(crate) allocation_size: i64,
    pub(crate) end_of_file: i64,
    pub(crate) number_of_links: u32,
    pub(crate) delete_pending: u8,
    pub(crate) directory: u8,
}
// SAFETY: integers only; the system writes 0 or 1 into the two flags,
// and a `u8` takes any byte.
unsafe impl Plain for StandardInfo {}
/// The information class of `StandardInfo`.
pub(crate) const FILE_STANDARD_INFORMATION: FILE_INFORMATION_CLASS = 5;

/// `FILE_BASIC_INFORMATION` (class 4): the four times and the attributes.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct BasicInfo {
    pub(crate) creation_time: i64,
    pub(crate) last_access_time: i64,
    pub(crate) last_write_time: i64,
    pub(crate) change_time: i64,
    pub(crate) file_attributes: u32,
}
// SAFETY: integers only.
unsafe impl Plain for BasicInfo {}
/// The information class of `BasicInfo`.
pub(crate) const FILE_BASIC_INFORMATION: FILE_INFORMATION_CLASS = 4;

/// `FILE_ATTRIBUTE_TAG_INFORMATION` (class 35): the attributes and the
/// reparse tag, which says what kind of link a reparse point is.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct TagInfo {
    pub(crate) file_attributes: u32,
    pub(crate) reparse_tag: u32,
}
// SAFETY: integers only.
unsafe impl Plain for TagInfo {}
/// The information class of `TagInfo`.
pub(crate) const FILE_ATTRIBUTE_TAG_INFORMATION: FILE_INFORMATION_CLASS = 35;

/// `FILE_ID_INFORMATION` (class 59): the volume's serial number and the
/// 128-bit file id (the 64-bit index is not unique on `ReFS`).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct IdInfo {
    pub(crate) volume_serial_number: u64,
    pub(crate) file_id: [u8; 16],
}
// SAFETY: integers only.
unsafe impl Plain for IdInfo {}
/// The information class of `IdInfo`.
pub(crate) const FILE_ID_INFORMATION: FILE_INFORMATION_CLASS = 59;

/// `FILE_ATTRIBUTE_READONLY`.
pub(crate) const ATTR_READONLY: u32 = 0x1;
/// `FILE_ATTRIBUTE_DIRECTORY`.
pub(crate) const ATTR_DIRECTORY: u32 = 0x10;
/// `FILE_ATTRIBUTE_REPARSE_POINT`.
pub(crate) const ATTR_REPARSE_POINT: u32 = 0x400;

/// Sets one information class whose record is a fixed head followed by
/// a name (rename and link): the record is built in a buffer of `u64`s,
/// so it is aligned for the head's handle field, and the name is copied
/// in after the head.
fn set_named(
    h: &OwnedHandle,
    class: FILE_INFORMATION_CLASS,
    flags: u32,
    root: Option<&OwnedHandle>,
    name: &[u16],
) -> Result<(), Status> {
    // The rename and link records have the same layout: a 4-byte flags
    // field (padded to the handle's alignment), the folder's handle, the
    // name's length in bytes, then the name. One layout, checked here.
    const _: () = assert!(
        std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName)
            == std::mem::offset_of!(FILE_LINK_INFORMATION, FileName)
    );
    let head = std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName);
    let name_bytes = name.len() * 2;
    // The system refuses a record shorter than the structure itself
    // (`STATUS_INFO_LENGTH_MISMATCH`), which a one-letter name would give:
    // the record is padded to at least that size.
    let total = (head + name_bytes).max(size_of::<FILE_RENAME_INFORMATION>());
    let mut buf = vec![0u64; total.div_ceil(8)];
    let rec = FILE_RENAME_INFORMATION {
        Anonymous: windows_sys::Wdk::Storage::FileSystem::FILE_RENAME_INFORMATION_0 {
            Flags: flags,
        },
        RootDirectory: root.map_or(
            std::ptr::null_mut(),
            std::os::windows::io::AsRawHandle::as_raw_handle,
        ),
        FileNameLength: u32::try_from(name_bytes).map_err(|_| NAME_TOO_LONG)?,
        FileName: [0],
    };
    // SAFETY: `buf` holds at least `total` bytes and is aligned for the
    // record (u64, the alignment of its handle field); the head is
    // written whole at its start, and the name's bytes after the head,
    // within `total`. Source and destination do not overlap.
    unsafe {
        let base = buf.as_mut_ptr().cast::<u8>();
        std::ptr::copy_nonoverlapping((&raw const rec).cast::<u8>(), base, head);
        std::ptr::copy_nonoverlapping(name.as_ptr().cast::<u8>(), base.add(head), name_bytes);
    }
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open; the record is `total` bytes of `buf`, a live
    // buffer of ours, and that length is passed; the system reads it
    // during the call only.
    let st = Status(unsafe {
        NtSetInformationFile(
            h.as_raw_handle(),
            &raw mut io,
            buf.as_ptr().cast(),
            u32::try_from(total).map_err(|_| NAME_TOO_LONG)?,
            class,
        )
    });
    if st.failed() { Err(st) } else { Ok(()) }
}

/// How a rename treats a taken target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Replace {
    /// A taken target is refused (`OBJECT_NAME_COLLISION`).
    Never,
    /// The target's name is taken over in the same step, POSIX style: an
    /// open handle on the replaced file (which shared deletion) keeps
    /// reading and writing that file, which no longer has this name.
    Posix,
}

/// Renames the open item `h` to `name` in the open folder `dir`, with
/// POSIX semantics (`FileRenameInformationEx`): one step, never a copy.
///
/// # Errors
///
/// The system's status: `OBJECT_NAME_COLLISION` for a taken name with
/// `Replace::Never`, `NOT_SAME_DEVICE` across volumes, `SHARING_VIOLATION`
/// when a program holds the replaced file open without sharing deletion,
/// `ACCESS_DENIED` for a read-only target.
pub(crate) fn rename(
    h: &OwnedHandle,
    dir: &OwnedHandle,
    name: &[u16],
    replace: Replace,
) -> Result<(), Status> {
    const POSIX: u32 = windows_sys::Wdk::Storage::FileSystem::FILE_RENAME_POSIX_SEMANTICS;
    const REPLACE: u32 = windows_sys::Wdk::Storage::FileSystem::FILE_RENAME_REPLACE_IF_EXISTS;
    let flags = match replace {
        Replace::Never => POSIX,
        Replace::Posix => POSIX | REPLACE,
    };
    set_named(h, FileRenameInformationEx, flags, Some(dir), name)
}

/// Gives the open file `h` a second name, `name` in the open folder
/// `dir` (`FileLinkInformationEx`, POSIX semantics, never replacing).
///
/// # Errors
///
/// The system's status: `OBJECT_NAME_COLLISION` for a taken name;
/// `NOT_SUPPORTED` or `INVALID_DEVICE_REQUEST` where the volume has no
/// hard links (FAT, exFAT); `NOT_SAME_DEVICE`; `TOO_MANY_LINKS`.
pub(crate) fn link(h: &OwnedHandle, dir: &OwnedHandle, name: &[u16]) -> Result<(), Status> {
    const POSIX: u32 = windows_sys::Wdk::Storage::FileSystem::FILE_LINK_POSIX_SEMANTICS;
    set_named(h, FileLinkInformationEx, POSIX, Some(dir), name)
}

/// Removes the name `h` was opened by, at once and POSIX style: the name
/// is free when the call returns, even while another program (which
/// shared deletion) still has the item open. The handle must have been
/// opened with `DELETE` access.
///
/// # Errors
///
/// The system's status: `DIRECTORY_NOT_EMPTY`, `CANNOT_DELETE` (read-only).
pub(crate) fn unlink(h: &OwnedHandle) -> Result<(), Status> {
    let rec = FILE_DISPOSITION_INFORMATION_EX {
        // DELETE; IGNORE_READONLY_ATTRIBUTE (0x10): the engine removes
        // only its own temporary names and empty folders through this,
        // and a read-only mark on one is no reason to keep it.
        Flags: 0x1 | FILE_DISPOSITION_POSIX_SEMANTICS | 0x10,
    };
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open; the record is a live value of ours whose size
    // is passed; the system reads it during the call only.
    let st = Status(unsafe {
        NtSetInformationFile(
            h.as_raw_handle(),
            &raw mut io,
            (&raw const rec).cast(),
            u32::try_from(size_of::<FILE_DISPOSITION_INFORMATION_EX>()).unwrap_or(u32::MAX),
            FileDispositionInformationEx,
        )
    });
    if st.failed() { Err(st) } else { Ok(()) }
}

/// One entry of a folder's listing: its name and attributes. (The rest
/// of an entry is read through its own handle: `WindowsFs::list_dir`.)
#[derive(Clone, Debug)]
pub(crate) struct Listed {
    /// The name, as the volume holds it.
    pub(crate) name: Vec<u16>,
    /// The attributes (`ATTR_*`).
    pub(crate) attributes: u32,
}

/// Every entry of the open folder `dir` but `.` and `..`, from the start.
///
/// # Errors
///
/// The system's status.
pub(crate) fn list(dir: &OwnedHandle) -> Result<Vec<Listed>, Status> {
    let mut out = Vec::new();
    // 64 KiB a call: a few hundred entries.
    let mut buf = vec![0u64; 8192];
    let mut restart = true;
    loop {
        let mut io = IO_STATUS_BLOCK::default();
        // SAFETY: `dir` is open for listing; the buffer is a live buffer
        // of ours and its length in bytes is passed; no event, routine or
        // name filter is given (null), so the call finishes synchronously
        // (the handle was opened for synchronous use).
        let st = Status(unsafe {
            NtQueryDirectoryFile(
                dir.as_raw_handle(),
                std::ptr::null_mut(),
                None,
                std::ptr::null(),
                &raw mut io,
                buf.as_mut_ptr().cast(),
                u32::try_from(buf.len() * 8).unwrap_or(u32::MAX),
                FileIdExtdDirectoryInformation,
                false,
                std::ptr::null(),
                restart,
            )
        });
        restart = false;
        if st == NO_MORE_FILES {
            return Ok(out);
        }
        if st.failed() {
            return Err(st);
        }
        let bytes = buf.len() * 8;
        let base = buf.as_ptr().cast::<u8>();
        let mut at = 0usize;
        let head = std::mem::offset_of!(FILE_ID_EXTD_DIR_INFORMATION, FileName);
        loop {
            if at + head > bytes {
                return Err(Status(INVALID_PARAMETER.0));
            }
            // SAFETY: `at + head` is within the buffer (checked above);
            // the system writes each record at an 8-byte aligned offset
            // (as `NextEntryOffset` documents) and `buf` is u64-aligned,
            // so the read is aligned; `read` copies the integers out.
            let rec = unsafe { base.add(at).cast::<FILE_ID_EXTD_DIR_INFORMATION>().read() };
            let len = rec.FileNameLength as usize;
            if at + head + len > bytes {
                return Err(Status(INVALID_PARAMETER.0));
            }
            let mut name = vec![0u16; len / 2];
            // SAFETY: the name's `len` bytes lie within the buffer
            // (checked above); they are copied into `name`, which holds
            // `len / 2` units; the two do not overlap.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    base.add(at + head),
                    name.as_mut_ptr().cast::<u8>(),
                    len / 2 * 2,
                );
            }
            let dot = name == [u16::from(b'.')] || name == [u16::from(b'.'), u16::from(b'.')];
            if !dot {
                out.push(Listed {
                    name,
                    attributes: rec.FileAttributes,
                });
            }
            if rec.NextEntryOffset == 0 {
                break;
            }
            at += rec.NextEntryOffset as usize;
        }
    }
}

/// Puts what the system holds of the open item on stable storage: a
/// file's data and its record, or, for a folder, its entries (NTFS
/// flushes its log for a folder's handle). The handle must have been
/// opened with a right to write.
///
/// # Errors
///
/// The system's status.
pub(crate) fn flush(h: &OwnedHandle) -> Result<(), Status> {
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open for the call; `io` is a live value of ours.
    let st = Status(unsafe { NtFlushBuffersFile(h.as_raw_handle(), &raw mut io) });
    if st.failed() { Err(st) } else { Ok(()) }
}

/// `FILE_FS_FULL_SIZE_INFORMATION`: the volume's units, those this user
/// may still take (quotas counted), and their size.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct FullSize {
    total_units: i64,
    caller_available_units: i64,
    actual_available_units: i64,
    sectors_per_unit: u32,
    bytes_per_sector: u32,
}

/// Bytes this user may still write on the volume of the open item.
///
/// # Errors
///
/// The system's status.
pub(crate) fn free_bytes(h: &OwnedHandle) -> Result<u64, Status> {
    let mut out = FullSize::default();
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open; the buffer is a live record of ours (integers
    // only) whose size is passed, so the system writes nothing outside it.
    let st = Status(unsafe {
        NtQueryVolumeInformationFile(
            h.as_raw_handle(),
            &raw mut io,
            (&raw mut out).cast(),
            u32::try_from(size_of::<FullSize>()).unwrap_or(u32::MAX),
            FileFsFullSizeInformation,
        )
    });
    if st.failed() {
        return Err(st);
    }
    let unit = u64::from(out.sectors_per_unit) * u64::from(out.bytes_per_sector);
    Ok(u64::try_from(out.caller_available_units)
        .unwrap_or(0)
        .saturating_mul(unit))
}

/// Sets the attributes of the open item (`FILE_BASIC_INFORMATION` with
/// every time 0, which the system reads as "leave as it is"). The handle
/// must have been opened with the right to write attributes.
///
/// # Errors
///
/// The system's status.
pub(crate) fn set_attributes(h: &OwnedHandle, attributes: u32) -> Result<(), Status> {
    let rec = BasicInfo {
        file_attributes: attributes,
        ..BasicInfo::default()
    };
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open; the record is a live value of ours whose size
    // is passed; the system reads it during the call only.
    let st = Status(unsafe {
        NtSetInformationFile(
            h.as_raw_handle(),
            &raw mut io,
            (&raw const rec).cast(),
            u32::try_from(size_of::<BasicInfo>()).unwrap_or(u32::MAX),
            FILE_BASIC_INFORMATION,
        )
    });
    if st.failed() { Err(st) } else { Ok(()) }
}

/// `READ_CONTROL` and `WRITE_DAC`: the rights to read an item's security
/// descriptor and to set its access list.
pub(crate) const READ_CONTROL: u32 = 0x0002_0000;
pub(crate) const WRITE_DAC: u32 = 0x0004_0000;

/// Gives the open file `file` the access list a file made in the open
/// folder `folder` gets there (that folder's inheritable entries, marked
/// inherited), in place of the one it has. `folder` needs `READ_CONTROL`,
/// `file` `WRITE_DAC`. The owner and the rest of the file's descriptor
/// stay as they are.
///
/// Why: NTFS keeps a file's descriptor through a rename, so a download
/// made in the engine's temporary folder would carry that folder's list
/// (the root's) into a folder whose list the person narrowed (finding 5
/// of the review of 2026-12-15).
///
/// # Errors
///
/// The system's status (`ACCESS_DENIED` when either right is missing).
pub(crate) fn take_folders_inheritance(
    file: &OwnedHandle,
    folder: &OwnedHandle,
) -> Result<(), Status> {
    use windows_sys::Win32::Security::{
        CreatePrivateObjectSecurityEx, DestroyPrivateObjectSecurity, GENERIC_MAPPING,
        GetKernelObjectSecurity, SEF_AVOID_OWNER_CHECK, SEF_AVOID_PRIVILEGE_CHECK,
        SEF_DACL_AUTO_INHERIT, SEF_DEFAULT_GROUP_FROM_PARENT, SEF_DEFAULT_OWNER_FROM_PARENT,
        SetKernelObjectSecurity,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ALL_ACCESS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    };
    /// `OWNER_`, `GROUP_` and `DACL_SECURITY_INFORMATION`.
    const PARENT_PARTS: u32 = 0x1 | 0x2 | 0x4;
    const DACL: u32 = 0x4;
    /// `SE_DACL_AUTO_INHERITED`, set with `SE_DACL_AUTO_INHERIT_REQ`.
    const AUTO: u16 = 0x0100 | 0x0400;
    // These calls answer Win32's error numbers: a refusal is told as the
    // status the engine reads as one, anything else as a failure of its own.
    let last = || match std::io::Error::last_os_error().raw_os_error() {
        Some(5) => ACCESS_DENIED,
        _ => UNSUCCESSFUL,
    };
    let mut need = 0u32;
    // SAFETY: asking the size only (no buffer, length 0); `folder` is open.
    unsafe {
        GetKernelObjectSecurity(
            folder.as_raw_handle(),
            PARENT_PARTS,
            std::ptr::null_mut(),
            0,
            &raw mut need,
        )
    };
    if need == 0 {
        return Err(ACCESS_DENIED);
    }
    let mut parent = vec![0u64; (need as usize).div_ceil(8)];
    // SAFETY: the buffer is ours, aligned and at least `need` bytes; its
    // size is passed; `folder` is open.
    let ok = unsafe {
        GetKernelObjectSecurity(
            folder.as_raw_handle(),
            PARENT_PARTS,
            parent.as_mut_ptr().cast(),
            u32::try_from(parent.len() * 8).unwrap_or(u32::MAX),
            &raw mut need,
        )
    };
    if ok == 0 {
        return Err(last());
    }
    let mapping = GENERIC_MAPPING {
        GenericRead: FILE_GENERIC_READ,
        GenericWrite: FILE_GENERIC_WRITE,
        GenericExecute: FILE_GENERIC_EXECUTE,
        GenericAll: FILE_ALL_ACCESS,
    };
    let mut made: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `parent` holds a valid descriptor (the call above
    // succeeded); no creator descriptor or object type (null); the owner
    // and group are taken from the parent, so no token is read (null);
    // `mapping` lives for the call. On success the system allocates the
    // new descriptor and gives it to us, freed below.
    let ok = unsafe {
        CreatePrivateObjectSecurityEx(
            parent.as_mut_ptr().cast(),
            std::ptr::null_mut(),
            &raw mut made,
            std::ptr::null(),
            0,
            SEF_DACL_AUTO_INHERIT
                | SEF_DEFAULT_OWNER_FROM_PARENT
                | SEF_DEFAULT_GROUP_FROM_PARENT
                | SEF_AVOID_OWNER_CHECK
                | SEF_AVOID_PRIVILEGE_CHECK,
            std::ptr::null_mut(),
            &raw const mapping,
        )
    };
    if ok == 0 {
        return Err(last());
    }
    // The list is marked as one that inherits (`AUTO`), as a file made in
    // the folder has it: a later change of the folder's list reaches it.
    // SAFETY: `made` is the valid, self-relative descriptor just made; the
    // two control bits are the ones the call may set.
    unsafe { windows_sys::Win32::Security::SetSecurityDescriptorControl(made, AUTO, AUTO) };
    // SAFETY: `made` is the valid descriptor just made; only its access
    // list is set on the open file.
    let set = unsafe { SetKernelObjectSecurity(file.as_raw_handle(), DACL, made) };
    let result = if set == 0 { Err(last()) } else { Ok(()) };
    // SAFETY: `made` came from `CreatePrivateObjectSecurityEx` and is
    // freed once, here.
    unsafe { DestroyPrivateObjectSecurity(&raw mut made) };
    result
}

/// The owner and the access list of the open item in their text form
/// (`O:...D:...`), for the tests. The handle needs `READ_CONTROL`.
#[cfg(test)]
pub(crate) fn sddl_of(h: &OwnedHandle) -> String {
    use windows_sys::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
    use windows_sys::Win32::Security::GetKernelObjectSecurity;
    let mut buf = vec![0u64; 1024];
    let mut need = 0u32;
    // SAFETY: the buffer is ours and its size is passed; `h` is open.
    let ok = unsafe {
        GetKernelObjectSecurity(
            h.as_raw_handle(),
            0x1 | 0x4,
            buf.as_mut_ptr().cast(),
            8192,
            &raw mut need,
        )
    };
    assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: a valid descriptor (above); the system allocates the text.
    let ok = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            buf.as_mut_ptr().cast(),
            1,
            0x1 | 0x4,
            &raw mut text,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(ok, 0);
    let mut len = 0;
    // SAFETY: the system wrote a zero-ended string at `text`.
    while unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` units of the string, then the buffer freed once.
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    // SAFETY: allocated by the system for us with LocalAlloc.
    unsafe { windows_sys::Win32::Foundation::LocalFree(text.cast()) };
    s
}

/// Whether an open item is on an NTFS volume.
///
/// # Errors
///
/// The system's error.
pub(crate) fn is_ntfs(h: &OwnedHandle) -> std::io::Result<bool> {
    let mut name = [0u16; 32];
    let none = std::ptr::null_mut();
    // SAFETY: `h` is open; the name's buffer is ours and its length in
    // units is passed; nothing else is asked (null, as documented).
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW(
            h.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            none,
            none,
            none,
            name.as_mut_ptr(),
            32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(name.starts_with(&"NTFS\0".encode_utf16().collect::<Vec<u16>>()))
}

/// The open item's own name in its folder, as the volume holds it (the
/// last part of its normalized path, `FileNormalizedNameInformation`):
/// the long name, also when it was opened by its short (8.3) name.
///
/// # Errors
///
/// The system's status.
pub(crate) fn own_name(h: &OwnedHandle) -> Result<Vec<u16>, Status> {
    /// `FileNormalizedNameInformation`.
    const NORMALIZED_NAME: FILE_INFORMATION_CLASS = 48;
    // A length in bytes, then the path: 64 KiB holds any path NTFS has.
    let mut buf = vec![0u32; 16 * 1024 + 1];
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: `h` is open; the buffer is ours, u32-aligned as the record's
    // length field needs, and its size in bytes is passed.
    let st = Status(unsafe {
        NtQueryInformationFile(
            h.as_raw_handle(),
            &raw mut io,
            buf.as_mut_ptr().cast(),
            u32::try_from(buf.len() * 4).unwrap_or(u32::MAX),
            NORMALIZED_NAME,
        )
    });
    if st.failed() {
        return Err(st);
    }
    let len = (buf[0] as usize / 2).min((buf.len() - 1) * 2);
    // SAFETY: the system wrote `len` units after the length field, within
    // the buffer (bounded above); they are copied out.
    let units: Vec<u16> =
        unsafe { std::slice::from_raw_parts(buf.as_ptr().add(1).cast::<u16>(), len) }.to_vec();
    let last = units
        .rsplit(|&u| u == u16::from(b'\\'))
        .next()
        .unwrap_or(&[]);
    Ok(last.to_vec())
}
