//! Reaching a folder below the sync root: the one place where names are
//! handed to the kernel as a path. `UnixFs` and the watchers go through
//! it.
//!
//! Invariants:
//!
//! - Every open here is the system's `open_beneath` (`linux::sys`,
//!   `macos::sys`), which refuses a path that would pass through a
//!   symbolic link or enter another mounted file system; and no name
//!   given to it is `..` or holds a `/` (`component`), so none leads out
//!   of the folder it starts from.
//! - A path is walked in pieces shorter than the system's limit for one
//!   path (`sys::PATH_LIMIT`), each piece from the descriptor the piece
//!   before it gave. Every piece starts beneath a folder that is itself
//!   beneath the root, so the whole walk is; and an item is reachable
//!   however deep it lies, as long as each single name fits the volume.

use std::ffi::OsStr;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;

use hearth_sync_core::fs::{FsError, FsResult};
use hearth_sync_core::names::LocalName;
use rustix::fs::OFlags;
use rustix::io::Errno;

use super::sys;

/// The most bytes of path given to the kernel in one call: the system's
/// limit, less the closing NUL and some room. A piece ends before a name
/// that would take it past this.
const WALK_BYTES: usize = sys::PATH_LIMIT - 96;

/// One path component as the bytes the kernel takes, refusing what is not
/// a single name (empty, `.`, `..`, or holding `/` or NUL). Such a
/// component cannot come from a disk listing, and Hearth refuses such
/// names (sync-api.md 13); a path holding one is a fault upstream, and it
/// is refused here rather than misread as two components.
pub(super) fn component(name: &LocalName) -> FsResult<&[u8]> {
    let b = name.0.as_slice();
    if b.is_empty() || b == b"." || b == b".." || b.contains(&b'/') || b.contains(&0) {
        return Err(FsError::NameNotHoldable);
    }
    Ok(b)
}

/// The components of a path as checked names.
pub(super) fn components(parts: &[LocalName]) -> FsResult<Vec<&[u8]>> {
    parts.iter().map(component).collect()
}

/// The pieces a path is walked in: relative paths joined with `/`, each
/// at most `WALK_BYTES` long unless one name alone is longer (the kernel
/// then refuses that name as too long). No names: the one piece `.`.
fn pieces(names: &[&[u8]]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut piece: Vec<u8> = Vec::new();
    for name in names {
        if !piece.is_empty() && piece.len() + 1 + name.len() > WALK_BYTES {
            out.push(std::mem::take(&mut piece));
        }
        if !piece.is_empty() {
            piece.push(b'/');
        }
        piece.extend_from_slice(name);
    }
    if piece.is_empty() {
        piece.push(b'.');
    }
    out.push(piece);
    out
}

/// Opens the folder at `names` below `from` with `flags` (the folders on
/// the way are opened as `sys::WAY`). `names` must be checked names
/// (`components`); none means `from` itself, opened anew.
pub(crate) fn open_dir<Fd: AsFd>(
    from: Fd,
    names: &[&[u8]],
    flags: OFlags,
) -> Result<OwnedFd, Errno> {
    let pieces = pieces(names);
    let last = pieces.len() - 1;
    let mut at: Option<OwnedFd> = None;
    for (i, piece) in pieces.iter().enumerate() {
        let how = if i == last { flags } else { sys::WAY };
        let how = how | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let path = OsStr::from_bytes(piece);
        let next = match &at {
            Some(dir) => sys::open_beneath(dir.as_fd(), path, how)?,
            None => sys::open_beneath(from.as_fd(), path, how)?,
        };
        at = Some(next);
    }
    // `pieces` is never empty, so the loop ran.
    at.ok_or(Errno::INVAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_cut_into_pieces_below_the_systems_limit() {
        assert_eq!(pieces(&[]), vec![b".".to_vec()]);
        assert_eq!(pieces(&[b"a", b"b"]), vec![b"a/b".to_vec()]);
        let long = vec![b'n'; 250];
        let names: Vec<&[u8]> = (0..40).map(|_| long.as_slice()).collect();
        let cut = pieces(&names);
        assert!(cut.len() > 1);
        assert!(cut.iter().all(|p| p.len() <= WALK_BYTES));
        let joined: Vec<u8> = cut.join(&b'/');
        assert_eq!(joined, names.join(&b'/'));
    }
}
