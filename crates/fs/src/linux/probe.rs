//! The probe of a sync root's volume (docs/sync.md 3.7, 3.8): what it does
//! with names, and whether it has the calls the engine's guarantees rest
//! on. Run at set-up and again at every start; a change between the two
//! stops the client (the folder moved to another disk).
//!
//! It makes a folder of its own at the root, `.<n>.probe.hearthtmp` (an
//! engine temp name, so a running engine never syncs it), tries the calls
//! inside it, and removes it again. Nothing the person has is touched.
//!
//! Invariants: a volume without `RENAME_EXCHANGE` or `RENAME_NOREPLACE`,
//! or a kernel without `openat2`, is refused with its reason; nothing is
//! weakened silently (docs/sync.md 3.7: the plain rename is a separate,
//! explicit choice, not offered yet).

use std::ffi::OsStr;
use std::fmt;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use hearth_sync_core::names::VolumeRules;
use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, ResolveFlags, StatxFlags};
use rustix::io::Errno;

/// What the probe found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeProbe {
    /// The rules the engine is configured with.
    pub rules: VolumeRules,
    /// Whether a composed name finds its decomposed form (a case-folding
    /// ext4 folder does). For the record only: the engine compares names
    /// in NFC on every volume (3.8).
    pub folds_normalisation: bool,
    /// The file system's magic number (statfs `f_type`), for the record.
    pub fs_type: u64,
    /// The file system's id, as `Fs::volume` reports it.
    pub volume: u64,
}

/// Why a folder cannot be a sync root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeError {
    /// Nothing at the path, or not a folder.
    NotAFolder(String),
    /// The folder cannot be written (rights, a read-only mount).
    NotWritable(String),
    /// The kernel has no `openat2` (Linux 5.6 or later is needed).
    NoOpenat2,
    /// The volume cannot swap two files atomically (some FUSE and network
    /// file systems, FAT): a download could not keep what it replaces.
    NoExchange,
    /// The volume cannot rename without replacing.
    NoNoReplace,
    /// Anything else, with the system's words.
    Io(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProbeError::NotAFolder(p) => write!(f, "{p} is not a folder"),
            ProbeError::NotWritable(p) => write!(f, "{p} cannot be written"),
            ProbeError::NoOpenat2 => {
                write!(f, "this kernel is too old (Linux 5.6 or later is needed)")
            }
            ProbeError::NoExchange => write!(
                f,
                "this file system cannot swap two files atomically, so a download could not keep what it replaces"
            ),
            ProbeError::NoNoReplace => {
                write!(f, "this file system cannot rename without replacing")
            }
            ProbeError::Io(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for ProbeError {}

/// statfs magic numbers of the file systems that refuse Windows' names.
const MSDOS_SUPER_MAGIC: u64 = 0x4d44;
const EXFAT_SUPER_MAGIC: u64 = 0x2011_bab0;
const NTFS_SB_MAGIC: u64 = 0x5346_544e;
const NTFS3_SUPER_MAGIC: u64 = 0x7366_746e;

fn io(e: Errno) -> ProbeError {
    ProbeError::Io(e.to_string())
}

/// Probes the volume of the folder at `root`.
///
/// # Errors
///
/// A `ProbeError` saying why the folder cannot be a sync root.
pub fn probe(root: &Path) -> Result<VolumeProbe, ProbeError> {
    let shown = root.display().to_string();
    let fd = rustix::fs::open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| ProbeError::NotAFolder(shown.clone()))?;
    match rustix::fs::openat2(
        &fd,
        ".",
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    ) {
        Ok(_) => {}
        Err(Errno::NOSYS) => return Err(ProbeError::NoOpenat2),
        Err(e) => return Err(io(e)),
    }
    let name = format!(
        ".{}-{}.probe{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos()),
        hearth_sync_core::names::TEMP_SUFFIX
    );
    match rustix::fs::mkdirat(&fd, name.as_str(), Mode::from_raw_mode(0o700)) {
        Ok(()) => {}
        Err(Errno::ACCESS | Errno::PERM | Errno::ROFS) => {
            return Err(ProbeError::NotWritable(shown));
        }
        Err(e) => return Err(io(e)),
    }
    let dir = rustix::fs::openat(
        &fd,
        name.as_str(),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io);
    let result = dir.and_then(|d| inside(&fd, &d));
    let cleaned = clean(&fd, &name);
    let found = result?;
    cleaned?;
    Ok(found)
}

/// The tests, in the probe's own folder.
fn inside(root: &OwnedFd, dir: &OwnedFd) -> Result<VolumeProbe, ProbeError> {
    touch(dir, b"a")?;
    let case_insensitive = exists(dir, b"A")?;
    // U+00E9 composed, then looked up as e + U+0301.
    touch(dir, "\u{e9}".as_bytes())?;
    let folds_normalisation = exists(dir, "e\u{301}".as_bytes())?;
    touch(dir, b"b")?;
    match rustix::fs::renameat_with(dir, "a", dir, "b", RenameFlags::EXCHANGE) {
        Ok(()) => {}
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => return Err(ProbeError::NoExchange),
        Err(e) => return Err(io(e)),
    }
    match rustix::fs::renameat_with(dir, "a", dir, "c", RenameFlags::NOREPLACE) {
        Ok(()) => {}
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            return Err(ProbeError::NoNoReplace);
        }
        Err(e) => return Err(io(e)),
    }
    match rustix::fs::renameat_with(dir, "c", dir, "b", RenameFlags::NOREPLACE) {
        Err(Errno::EXIST) => {}
        Ok(()) => return Err(ProbeError::NoNoReplace),
        Err(e) => return Err(io(e)),
    }
    let vfs = rustix::fs::fstatvfs(root).map_err(io)?;
    let sfs = rustix::fs::fstatfs(root).map_err(io)?;
    #[allow(clippy::cast_sign_loss)] // reason: f_type is a magic number, read as its bits
    let fs_type = sfs.f_type as u64;
    let windows_names = matches!(
        fs_type,
        MSDOS_SUPER_MAGIC | EXFAT_SUPER_MAGIC | NTFS_SB_MAGIC | NTFS3_SUPER_MAGIC
    );
    Ok(VolumeProbe {
        rules: VolumeRules {
            case_insensitive,
            windows_names,
            max_name_bytes: usize::try_from(vfs.f_namemax).ok(),
            max_name_utf16: None,
        },
        folds_normalisation,
        fs_type,
        volume: vfs.f_fsid,
    })
}

fn touch(dir: &OwnedFd, name: &[u8]) -> Result<(), ProbeError> {
    rustix::fs::openat(
        dir,
        OsStr::from_bytes(name),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )
    .map(drop)
    .map_err(io)
}

fn exists(dir: &OwnedFd, name: &[u8]) -> Result<bool, ProbeError> {
    match rustix::fs::statx(
        dir,
        OsStr::from_bytes(name),
        AtFlags::SYMLINK_NOFOLLOW,
        StatxFlags::TYPE,
    ) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(e) => Err(io(e)),
    }
}

/// Removes the probe's folder and what the tests left in it.
fn clean(root: &OwnedFd, name: &str) -> Result<(), ProbeError> {
    let dir = match rustix::fs::openat(
        root,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(d) => d,
        Err(Errno::NOENT) => return Ok(()),
        Err(e) => return Err(io(e)),
    };
    let mut names = Vec::new();
    for e in rustix::fs::Dir::read_from(&dir).map_err(io)? {
        let e = e.map_err(io)?;
        let b = e.file_name().to_bytes().to_vec();
        if b != b"." && b != b".." {
            names.push(b);
        }
    }
    for n in names {
        rustix::fs::unlinkat(&dir, OsStr::from_bytes(&n), AtFlags::empty()).map_err(io)?;
    }
    rustix::fs::unlinkat(root, name, AtFlags::REMOVEDIR).map_err(io)
}
