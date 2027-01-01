//! The one place where the system's error numbers become the engine's
//! `FsError` kinds. The engine decides from the kind; the text is for
//! logs.
//!
//! Invariant: an error number this table does not name becomes
//! `FsError::Io` with its words, never a kind that would let the engine
//! conclude something the disk did not say (no "not found" for a refusal).

use hearth_sync_core::fs::FsError;
use rustix::io::Errno;

/// An error from a call on an entry (its folder already open).
pub(super) fn map_errno(e: Errno) -> FsError {
    match e {
        Errno::NOENT => FsError::NotFound,
        Errno::EXIST => FsError::Exists,
        Errno::NOTEMPTY => FsError::NotEmpty,
        Errno::NOTDIR => FsError::NotAFolder,
        Errno::ACCESS | Errno::PERM | Errno::ROFS => FsError::PermissionDenied,
        Errno::NOSPC | Errno::DQUOT => FsError::NoSpace,
        Errno::TXTBSY | Errno::BUSY => FsError::InUse,
        // A rename between two file systems (a volume mounted inside the
        // root): the system would have to copy, which the engine never
        // asks for (`Fs::rename_noreplace`).
        Errno::XDEV => FsError::CrossVolume,
        // Too long for this volume, or bytes a volume refuses as a name
        // (a strict case-folding one; APFS takes only UTF-8).
        Errno::NAMETOOLONG | Errno::ILSEQ => FsError::NameNotHoldable,
        e => FsError::Io(e.to_string()),
    }
}

/// An error from resolving a folder below the root. A link or a mount on
/// the way is refused (`ELOOP`, `EXDEV`: `sys::open_beneath`): for the engine the
/// path does not lead through folders, which is what it then finds when it
/// lists the folder above.
pub(super) fn map_resolve_errno(e: Errno) -> FsError {
    match e {
        Errno::LOOP | Errno::XDEV => FsError::NotAFolder,
        #[cfg(target_os = "linux")]
        Errno::NOSYS => {
            FsError::Io("this kernel has no openat2 (Linux 5.6 or later is required)".into())
        }
        e => map_errno(e),
    }
}
