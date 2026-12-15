//! Windows: the swap that puts a download in place (`swap`), over the
//! system's own file calls (`nt`), with the engine's names turned into
//! Windows' (`names`).
//!
//! Every act on an item below a folder names one entry relative to that
//! folder's open handle (`nt::open` with a root folder), the way Linux's
//! `*at` calls do, so no path is rewritten by Win32's rules (device names,
//! trailing dots and spaces, 260 units) and none is limited in length.

// Until `WindowsFs` (the next piece of the Windows layer) uses them, the
// names, the listing and the information records stand ready unused.
#![allow(dead_code)]

pub(crate) mod names;
pub(crate) mod nt;
pub(crate) mod swap;

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::OwnedHandle;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_TRAVERSE,
};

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
        .access_mode(FILE_LIST_DIRECTORY | FILE_TRAVERSE | 0x0010_0000) // SYNCHRONIZE
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    Ok(OwnedHandle::from(f))
}

#[cfg(test)]
mod tests;
