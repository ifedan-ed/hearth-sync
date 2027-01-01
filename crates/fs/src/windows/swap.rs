//! The engine's `Fs::exchange` on Windows: a download takes a file's
//! name while the replaced file is kept, whole, under the download's
//! temporary name (docs/core-design.md, "The swap on Windows";
//! docs/decisions.md, 2026-12-15).
//!
//! Windows has no call that swaps two names. What it has, on NTFS since
//! Windows 10 1809, is a POSIX-style rename that takes over a taken name
//! in one step (`FileRenameInformationEx` with `REPLACE_IF_EXISTS |
//! POSIX_SEMANTICS`), and hard links. The swap of `a` (the engine's
//! temporary file, holding the download N) and `b` (the person's file,
//! holding O) is three steps, each one call of the system:
//!
//! 1. `a` is renamed to `x`, its swap name (`a` + `.swapping`, in `a`'s
//!    folder), never replacing: x = N, a free, b = O.
//! 2. O is given the second name `a` (a hard link): x = N, a = b = O.
//! 3. `x` is renamed onto `b`, replacing it in one step: a = O, b = N.
//!
//! The end is what an atomic swap gives: each file keeps its identity,
//! content and times, only the names changed hands. Before step 0 the
//! person's file is opened asking for deletion, sharing everything, and
//! held to the end: that open fails at once (a sharing violation, `InUse`)
//! when a program holds the file without sharing deletion (Word does),
//! before anything moved; and while it is held no program can open the
//! file in a way that would make step 3 fail.
//!
//! Invariants:
//!
//! - `b` names a whole file at every instant: O until step 3, N after;
//!   step 3 is one call of the file system's own log, never a copy.
//! - At no instant is either file only under a name the engine does not
//!   know: N is at `a` or `x`, O at `b` or `a` (or both).
//! - Every failure in the call is undone before it returns (nothing
//!   moved), or, should the undoing itself fail or the process die in
//!   between, `repair` finds the swap name at the next start and puts the
//!   folder back to one of the two states the engine knows: before the
//!   swap (a = N, b = O) or after it (a = O, b = N). `WindowsFs` repairs
//!   the engine's temporary folder before any other call, so the engine
//!   never sees a half-made swap.
//!
//! Where it cannot work, the probe says so and the volume is refused
//! (`VolumeRules::from_facts`, fact `exchange`): FAT and exFAT have no
//! hard links, and a network share or an older Windows may refuse the
//! POSIX forms of rename and link.

use std::os::windows::io::OwnedHandle;

use hearth_sync_core::fs::{FsError, FsResult};
use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES};

use super::nt::{
    self, ATTR_DIRECTORY, ATTR_READONLY, ATTR_REPARSE_POINT, Disposition, FILE_ID_INFORMATION,
    FILE_STANDARD_INFORMATION, IdInfo, Kind, Replace, Share, StandardInfo, Status, TagInfo,
};

/// What the swap name adds to the temporary name it is made from.
pub(crate) const SWAP_SUFFIX: &str = ".swapping";

/// `DELETE`: the access a rename, a link's removal and a POSIX
/// replacement of the item need.
const DELETE: u32 = 0x0001_0000;

/// The swap name of a temporary name.
pub(crate) fn swap_name(a: &[u16]) -> Vec<u16> {
    a.iter()
        .copied()
        .chain(SWAP_SUFFIX.encode_utf16())
        .collect()
}

/// Why a swap failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// A step failed with the system's status, and nothing moved.
    Step(Status),
    /// A step failed and so did the undoing: the swap is half made, and
    /// only `repair` puts it back.
    LeftForRepair(Status),
}

impl Failed {
    /// The status of the step that failed.
    pub(crate) fn status(self) -> Status {
        match self {
            Failed::Step(s) | Failed::LeftForRepair(s) => s,
        }
    }

    /// The engine's kind of this failure. A call the volume does not offer
    /// is an `Io` with words that say so: the probe refuses such a volume
    /// at set-up, so meeting it here means the root moved to one since.
    pub(crate) fn to_fs(self) -> FsError {
        match self {
            Failed::LeftForRepair(s) => FsError::Io(format!(
                "a swap failed (status 0x{:08X}) and could not be undone at once; it is put \
                 back before the next call",
                s.0
            )),
            Failed::Step(s) if s.is_not_offered() => FsError::Io(
                "this volume cannot swap two files (sync needs a folder on an NTFS drive)".into(),
            ),
            Failed::Step(s) => s.to_fs(),
        }
    }
}

/// A deliberate death of the process between two steps, for the tests
/// that prove the repair (`windows::tests`): only in the crate's own test
/// build, and there only in a child process whose `HEARTH_SWAP_CRASH_AFTER`
/// names this step. A build anyone runs has no such point.
fn crash_point(step: u32) {
    #[cfg(test)]
    if std::env::var("HEARTH_SWAP_CRASH_AFTER").ok().as_deref() == Some(&step.to_string()) {
        // Ends the process at once: no further step runs and no destructor
        // of ours (the system closes the handles, as after a kill). Not
        // `abort`, whose crash report could hold up a test machine.
        std::process::exit(86);
    }
    #[cfg(not(test))]
    let _ = step;
}

/// A test's own act at a step of the swap, given the step.
#[cfg(test)]
pub(crate) type PauseAct = Box<dyn Fn(u32)>;

// A test's own act at a step of the swap (`windows::tests`): only in the
// crate's test build, set by a test for its own thread.
#[cfg(test)]
thread_local! {
    pub(crate) static PAUSE: std::cell::RefCell<Option<PauseAct>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs the test's act for `step`, if one is set (test build only).
fn pause_point(step: u32) {
    #[cfg(test)]
    PAUSE.with(|p| {
        if let Some(f) = p.borrow().as_ref() {
            f(step);
        }
    });
    #[cfg(not(test))]
    let _ = step;
}

/// How long a sharing violation on the engine's own temporary file is
/// waited out before it is reported (`InUse`): an antivirus scanner opens
/// a file just written for a few milliseconds, without sharing deletion.
/// The person's file is never waited for here; the engine's own backoff
/// decides about it.
const OWN_FILE_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// Calls `f` until it answers anything but a sharing violation, or until
/// `OWN_FILE_WAIT` has passed (pausing 20 ms between tries).
fn waiting_out_scanners<T>(mut f: impl FnMut() -> Result<T, Failed>) -> Result<T, Failed> {
    let start = std::time::Instant::now();
    loop {
        match f() {
            Err(Failed::Step(st))
                if st == nt::SHARING_VIOLATION && start.elapsed() < OWN_FILE_WAIT =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            r => return r,
        }
    }
}

/// Opens an item of a swap by its name in its folder, for renaming or
/// linking it, and checks that it is a plain file.
fn open_file(
    dir: &OwnedHandle,
    name: &[u16],
    share: Share,
) -> Result<(OwnedHandle, TagInfo), Failed> {
    let h = nt::open(
        Some(dir),
        name,
        DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES,
        share,
        Disposition::Open,
        Kind::Any,
    )
    .map_err(Failed::Step)?;
    let tag: TagInfo = nt::query(&h, nt::FILE_ATTRIBUTE_TAG_INFORMATION).map_err(Failed::Step)?;
    if tag.file_attributes & (ATTR_DIRECTORY | ATTR_REPARSE_POINT) != 0 {
        // Not a plain file: the engine swaps files only, and never a
        // link or a folder that took the name since its look.
        return Err(Failed::Step(nt::FILE_IS_A_DIRECTORY));
    }
    Ok((h, tag))
}

/// The file id of an open item.
fn id_of(h: &OwnedHandle) -> Result<IdInfo, Failed> {
    nt::query(h, FILE_ID_INFORMATION).map_err(Failed::Step)
}

/// Swaps the files at `a` (in folder `adir`) and `b` (in folder `bdir`):
/// afterwards `a` holds the file that was at `b` and `b` the one that was
/// at `a`, each the same file as before (the module's text says how).
/// `a` must be a temporary name of the engine's: its swap name is made
/// beside it. `before_name`, when given, is done to the download (at `a`,
/// opened and waited for) before it takes any name but `a`: the
/// permissions it is to have at `b` (`WindowsFs::exchange`).
///
/// # Errors
///
/// `Failed::Step` with the system's status, nothing moved; or
/// `Failed::LeftForRepair` when the undoing failed too.
pub(crate) fn exchange(
    adir: &OwnedHandle,
    a: &[u16],
    bdir: &OwnedHandle,
    b: &[u16],
    before_name: Option<&dyn Fn() -> Result<(), Status>>,
) -> Result<(), Failed> {
    let x = swap_name(a);
    // The download first, with the scanners' waits: no wait falls inside
    // the time the person's file is held (below).
    let (ha, _) = waiting_out_scanners(|| open_file(adir, a, Share::All))?;
    if let Some(f) = before_name {
        f().map_err(Failed::Step)?;
    }

    // 1. a -> x.
    waiting_out_scanners(|| nt::rename(&ha, adir, &x, Replace::Never).map_err(Failed::Step))?;
    crash_point(1);

    // The person's file, held asking for deletion and sharing everything
    // but deletion (finding 1 of the review of 2026-12-15): the open
    // fails at once, before anything of the person's moved, if a program
    // holds the file without sharing deletion; and while it is held, no
    // program can rename, remove or replace `b` (each needs deletion of
    // its name), so the file step 3 takes the name from is the one looked
    // at. A program that holds it sharing deletion goes on undisturbed.
    let (hb, tag) = match open_file(bdir, b, Share::ReadWrite) {
        Ok(opened) => opened,
        Err(f) => return Err(undo_to_start(&ha, adir, a, None, f.status())),
    };
    if tag.file_attributes & ATTR_READONLY != 0 {
        // A read-only file is not replaced, as Windows itself would not
        // (the rename refuses it): the engine lists it as refused.
        drop(hb);
        return Err(undo_to_start(&ha, adir, a, None, nt::ACCESS_DENIED));
    }
    let b_id = match id_of(&hb) {
        Ok(id) => id,
        Err(f) => return Err(undo_to_start(&ha, adir, a, None, f.status())),
    };

    // 2. O gets the second name a.
    if let Err(st) = nt::link(&hb, adir, a) {
        drop(hb);
        return Err(undo_to_start(&ha, adir, a, None, st));
    }
    crash_point(2);
    pause_point(2);

    // The hold ends here: a POSIX replace of a file held without shared
    // deletion is refused, ours included. From the close to step 3 is one
    // call, the one moment a program could put another file at `b`; Linux
    // has none (`RENAME_EXCHANGE` takes whatever is there). A file put
    // there then would lose its name to the download (docs/core-design.md,
    // "The swap on Windows", says so plainly).
    drop(hb);

    // 3. x -> b, replacing O's name b in one step.
    if let Err(st) = nt::rename(&ha, bdir, b, Replace::Posix) {
        return Err(undo_to_start(&ha, adir, a, Some(b_id), st));
    }
    crash_point(3);
    Ok(())
}

/// Puts a swap that failed after step 1 back as it began: the link made
/// at `a` (when `linked` names its file) removed, then the download moved
/// from its swap name back to `a`. Returns the failure to report: the
/// step's own when the undoing worked, else an `Io` saying what is left
/// for `repair`.
fn undo_to_start(
    ha: &OwnedHandle,
    adir: &OwnedHandle,
    a: &[u16],
    linked: Option<IdInfo>,
    failed: Status,
) -> Failed {
    let undone = (|| -> Result<(), Failed> {
        if let Some(id) = linked {
            let (h, _) = open_file(adir, a, Share::All)?;
            // Only the link this call made: the same file as the person's,
            // and only while it has another name. Its last name is the
            // only copy, which `repair` keeps.
            let std: StandardInfo =
                nt::query(&h, FILE_STANDARD_INFORMATION).map_err(Failed::Step)?;
            if id_of(&h)?.file_id != id.file_id || std.number_of_links < 2 {
                return Err(Failed::Step(nt::OBJECT_NAME_COLLISION));
            }
            nt::unlink(&h).map_err(Failed::Step)?;
        }
        nt::rename(ha, adir, a, Replace::Never).map_err(Failed::Step)
    })();
    match undone {
        Ok(()) => Failed::Step(failed),
        Err(_) => Failed::LeftForRepair(failed),
    }
}

/// Puts back every swap in folder `dir` that a dead process or a failed
/// undoing left half made, by its swap name (`SWAP_SUFFIX`):
///
/// - nothing at `a` (the process died after step 1): the download goes
///   back from its swap name to `a`: before the swap.
/// - a file at `a` that has another name too (after step 2: the link to
///   the person's file): that link is removed and the download goes back
///   to `a`: before the swap. Removing one name of a file that keeps
///   another loses nothing.
/// - a file at `a` with no other name: the person's file was replaced or
///   removed since step 2, so what is at `a` is the only copy of the file
///   the swap took out. It stays at `a`, as after a swap, for the engine
///   to examine (its recovery of a `Swapping` operation reads exactly
///   this), and the download under the swap name, the engine's own bytes
///   and never a person's file, is removed.
///
/// Returns how many swaps it put back.
///
/// # Errors
///
/// The first failure; what is left is tried again at the next start.
pub(crate) fn repair(dir: &OwnedHandle) -> FsResult<usize> {
    let suffix: Vec<u16> = SWAP_SUFFIX.encode_utf16().collect();
    let mut done = 0;
    for entry in nt::list(dir).map_err(Status::to_fs)? {
        let Some(a) = entry.name.strip_suffix(suffix.as_slice()) else {
            continue;
        };
        if a.is_empty() || entry.attributes & ATTR_DIRECTORY != 0 {
            continue;
        }
        let (hx, _) = open_file(dir, &entry.name, Share::All).map_err(Failed::to_fs)?;
        match nt::open(
            Some(dir),
            a,
            DELETE | FILE_READ_ATTRIBUTES,
            Share::All,
            Disposition::Open,
            Kind::NotFolder,
        ) {
            Err(st) if st.to_fs() == FsError::NotFound => {
                nt::rename(&hx, dir, a, Replace::Never).map_err(Status::to_fs)?;
            }
            Err(st) => return Err(st.to_fs()),
            Ok(ha) => {
                let std: StandardInfo =
                    nt::query(&ha, FILE_STANDARD_INFORMATION).map_err(Status::to_fs)?;
                if std.number_of_links >= 2 {
                    nt::unlink(&ha).map_err(Status::to_fs)?;
                    drop(ha);
                    nt::rename(&hx, dir, a, Replace::Never).map_err(Status::to_fs)?;
                } else {
                    nt::unlink(&hx).map_err(Status::to_fs)?;
                }
            }
        }
        done += 1;
    }
    Ok(done)
}
