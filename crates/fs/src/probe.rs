//! The probe of a real volume (docs/sync.md 3.8): the questions of
//! `hearth_sync_core::volume::probe`, asked in a scratch folder of the
//! folder the host names (the sync root), with each system's calls.
//!
//! Invariants:
//!
//! - Everything the probe makes is inside one folder,
//!   `<dir>/.volume-probe.hearthtmp` (`volume::SCRATCH_NAME`): one of the
//!   engine's own names, which sync never reads or sends.
//! - That folder is gone when `probe` returns, whatever it returns, and
//!   when a `Scratch` is dropped (a panic midway included). A probe killed
//!   with no chance to clean up leaves it; the next probe recognises it by
//!   its exact name and removes it before it begins.
//! - Every look at an item goes through `identity::read`, the reading the
//!   engine's `fs::Meta` is built from, so what the probe measures is what
//!   the engine will be told.
//! - A failure the questions cannot take as an answer (no right to make
//!   the folder, a full disk, a disk error) ends the probe with the
//!   system's words. A host that gets no facts starts no engine.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use hearth_sync_core::fs::Meta;
use hearth_sync_core::volume::{
    self, Made, Moved, ProbeDisk, ProbeError, SCRATCH_NAME, VolumeFacts,
};

use crate::identity;

/// Measures the volume `dir` is on, in a scratch folder made in `dir` and
/// removed after.
///
/// # Errors
///
/// `ProbeError` with the system's words when the scratch folder cannot be
/// made or removed, or the disk fails during a question: the facts are
/// then unknown, and the engine must not start.
pub fn probe(dir: &Path) -> Result<VolumeFacts, ProbeError> {
    let mut scratch = Scratch::make(dir)?;
    let facts = volume::probe(&mut scratch);
    let removed = scratch.remove_folder();
    let facts = facts?;
    removed?;
    Ok(facts)
}

/// The probe's scratch folder on a real volume, and the `ProbeDisk` that
/// asks questions in it. Removed with everything in it when dropped.
pub struct Scratch {
    /// The folder.
    path: PathBuf,
    /// Whether it was removed already (`remove_folder`).
    removed: bool,
}

/// The system's words for a failure, with what was being done.
fn failed(doing: &str, path: &Path, e: &io::Error) -> ProbeError {
    ProbeError(format!("{doing} {}: {e}", path.display()))
}

/// Removes whatever is at `path`: a folder with all it holds, a file, a
/// link (never followed). Nothing there is no error.
fn remove_all(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

impl Scratch {
    /// Makes the scratch folder in `dir`, after removing the one a probe
    /// killed midway left there.
    ///
    /// # Errors
    ///
    /// `ProbeError` with the system's words when either fails.
    pub fn make(dir: &Path) -> Result<Scratch, ProbeError> {
        let path = dir.join(SCRATCH_NAME);
        remove_all(&path).map_err(|e| failed("removing an earlier probe's", &path, &e))?;
        fs::create_dir(&path).map_err(|e| failed("making", &path, &e))?;
        Ok(Scratch {
            path,
            removed: false,
        })
    }

    /// Removes the scratch folder now, so a failure is reported.
    ///
    /// # Errors
    ///
    /// `ProbeError` with the system's words.
    pub fn remove_folder(&mut self) -> Result<(), ProbeError> {
        self.removed = true;
        remove_all(&self.path).map_err(|e| failed("removing", &self.path, &e))
    }

    /// A name's path in the folder.
    fn at(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// The `Made` of a making that failed: taken, refused for the name, or
    /// a failure the probe cannot answer with.
    fn made_failed(&self, name: &str, e: &io::Error) -> Result<Made, ProbeError> {
        if e.kind() == io::ErrorKind::AlreadyExists {
            Ok(Made::Exists)
        } else if name_refused(e) {
            Ok(Made::Refused)
        } else {
            Err(failed("making", &self.at(name), e))
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.removed {
            // Nothing can be reported from a drop: what stays is the
            // next probe's to remove (`make`).
            let _ = remove_all(&self.path);
        }
    }
}

/// Whether a failure to make a name is the volume refusing the name
/// itself: too long, a character it does not take, or (Windows) a `\`
/// read as a folder that is not there.
fn name_refused(e: &io::Error) -> bool {
    if matches!(
        e.kind(),
        io::ErrorKind::InvalidFilename | io::ErrorKind::InvalidInput
    ) {
        return true;
    }
    #[cfg(unix)]
    {
        // EILSEQ: a name not in the volume's encoding.
        e.raw_os_error() == Some(rustix::io::Errno::ILSEQ.raw_os_error())
    }
    #[cfg(windows)]
    {
        // ERROR_PATH_NOT_FOUND (a `\` in the name read as a folder),
        // ERROR_INVALID_NAME, ERROR_BAD_PATHNAME, ERROR_FILENAME_EXCED_RANGE.
        matches!(e.raw_os_error(), Some(3 | 123 | 161 | 206))
    }
}

impl ProbeDisk for Scratch {
    fn make_file(&mut self, name: &str) -> Result<Made, ProbeError> {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.at(name))
        {
            Ok(_) => Ok(Made::Created),
            Err(e) => self.made_failed(name, &e),
        }
    }

    fn make_folder(&mut self, name: &str) -> Result<Made, ProbeError> {
        match fs::create_dir(self.at(name)) {
            Ok(()) => Ok(Made::Created),
            Err(e) => self.made_failed(name, &e),
        }
    }

    fn list(&mut self) -> Result<Vec<String>, ProbeError> {
        let mut names = Vec::new();
        let read = |e| failed("listing", &self.path, &e);
        for entry in fs::read_dir(&self.path).map_err(read)? {
            let entry = entry.map_err(|e| failed("listing", &self.path, &e))?;
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }

    fn look(&mut self, name: &str) -> Result<Option<Meta>, ProbeError> {
        let path = self.at(name);
        identity::read(&path).map_err(|e| failed("looking at", &path, &e))
    }

    fn append(&mut self, name: &str) -> Result<(), ProbeError> {
        let path = self.at(name);
        OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b"more"))
            .map_err(|e| failed("writing into", &path, &e))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), ProbeError> {
        let from = self.at(from);
        fs::rename(&from, self.at(to)).map_err(|e| failed("renaming", &from, &e))
    }

    fn rename_noreplace(&mut self, from: &str, to: &str) -> Result<Moved, ProbeError> {
        let (from, to) = (self.at(from), self.at(to));
        imp::rename_noreplace(&from, &to).map_err(|e| failed("renaming", &from, &e))
    }

    fn exchange(&mut self, a: &str, b: &str) -> Result<Moved, ProbeError> {
        let (a, b) = (self.at(a), self.at(b));
        imp::exchange(&a, &b).map_err(|e| failed("swapping", &a, &e))
    }

    fn set_mtime(&mut self, name: &str, ns: i64) -> Result<(), ProbeError> {
        let path = self.at(name);
        let to = u64::try_from(ns)
            .map(|ns| UNIX_EPOCH + Duration::from_nanos(ns))
            .map_err(|_| ProbeError(format!("a time before 1970: {ns}")))?;
        imp::open_to_set_times(&path)
            .and_then(|f| f.set_modified(to))
            .map_err(|e| failed("setting the time of", &path, &e))
    }

    fn remove(&mut self, name: &str) -> Result<(), ProbeError> {
        let path = self.at(name);
        remove_all(&path).map_err(|e| failed("removing", &path, &e))
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod imp {
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use hearth_sync_core::volume::Moved;
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;

    /// `renameat2` (Linux) or `renameatx_np` (macOS) with these flags.
    fn rename_with(from: &Path, to: &Path, flags: RenameFlags) -> io::Result<Moved> {
        match renameat_with(CWD, from, CWD, to, flags) {
            Ok(()) => Ok(Moved::Done),
            Err(Errno::EXIST) => Ok(Moved::Taken),
            // The volume or the kernel has no such rename: EINVAL from a
            // file system that takes only some flags (ext2's own driver),
            // ENOSYS and EOPNOTSUPP/ENOTSUP from the rest.
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => Ok(Moved::NotAvailable),
            #[cfg(target_os = "macos")]
            Err(Errno::NOTSUP) => Ok(Moved::NotAvailable),
            Err(e) => Err(e.into()),
        }
    }

    /// `RENAME_NOREPLACE` (Linux), `RENAME_EXCL` (macOS).
    pub(super) fn rename_noreplace(from: &Path, to: &Path) -> io::Result<Moved> {
        rename_with(from, to, RenameFlags::NOREPLACE)
    }

    /// `RENAME_EXCHANGE` (Linux), `RENAME_SWAP` (macOS).
    pub(super) fn exchange(a: &Path, b: &Path) -> io::Result<Moved> {
        rename_with(a, b, RenameFlags::EXCHANGE)
    }

    /// The item opened to set its times: a plain open reaches a folder too.
    pub(super) fn open_to_set_times(path: &Path) -> io::Result<File> {
        File::open(path)
    }
}

#[cfg(windows)]
mod imp {
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::Path;

    use hearth_sync_core::volume::Moved;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, MoveFileExW};

    /// A path as the zero-ended UTF-16 string the system's calls read.
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    /// `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`: a taken target
    /// is refused (`ERROR_ALREADY_EXISTS`, `ERROR_FILE_EXISTS`).
    pub(super) fn rename_noreplace(from: &Path, to: &Path) -> io::Result<Moved> {
        let (from, to) = (wide(from), wide(to));
        // SAFETY: both buffers are live, zero-ended UTF-16 strings for the
        // whole call, which only reads them; no flag asks the system to
        // keep a pointer past the call.
        let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
        if ok != 0 {
            return Ok(Moved::Done);
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(80 | 183) => Ok(Moved::Taken),
            _ => Err(e),
        }
    }

    /// The engine's swap on Windows (`windows::swap`, docs/core-design.md,
    /// "The swap on Windows"): the very call `Fs::exchange` makes, here on
    /// two names of the scratch folder. A volume that does not offer one
    /// of its calls (FAT and exFAT have no hard links; a share may refuse
    /// the POSIX rename) answers "not available", and the engine's rules
    /// refuse it. So does any file system but NTFS that offers them (ReFS):
    /// whether it keeps the order of the swap's renames through a power
    /// cut, and the time of a file still open for writing, was not
    /// measured.
    pub(super) fn exchange(a: &Path, b: &Path) -> io::Result<Moved> {
        let (Some(dir), Some(an), Some(bn)) = (a.parent(), a.file_name(), b.file_name()) else {
            return Err(io::Error::other("the probe's names have no folder"));
        };
        let folder = crate::windows::open_folder(dir)?;
        if !crate::windows::nt::is_ntfs(&folder)? {
            return Ok(Moved::NotAvailable);
        }
        let an: Vec<u16> = an.encode_wide().collect();
        let bn: Vec<u16> = bn.encode_wide().collect();
        match crate::windows::swap::exchange(&folder, &an, &folder, &bn, None) {
            Ok(()) => Ok(Moved::Done),
            Err(crate::windows::swap::Failed::Step(st)) if st.is_not_offered() => {
                Ok(Moved::NotAvailable)
            }
            Err(f) => Err(io::Error::other(format!("{:?}", f.to_fs()))),
        }
    }

    /// The item opened with the right to change its attributes
    /// (`FILE_WRITE_ATTRIBUTES`, 0x100), a folder with the backup flag
    /// Windows needs to open one.
    pub(super) fn open_to_set_times(path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .access_mode(0x100)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }
}
