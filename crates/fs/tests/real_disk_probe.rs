//! The set-up probe (`hearth_sync_fs::probe`) on each system's real disk:
//! what it measures is printed, fact by fact, and then held to the facts
//! the engine expects of that file system
//! (`hearth_sync_core::volume::expected`). A volume that answers otherwise
//! fails here, naming each fact, and the expected facts (with the rules
//! the engine builds from them) are then for a ruling, not for this test
//! to bend to.
//!
//! How they run, as `real_disk_identity.rs` does:
//!
//! - On the volume of the build directory: ext4 on Linux, APFS on macOS,
//!   NTFS on Windows. A build directory on any other file system fails the
//!   test, naming it: no facts are expected of it.
//! - On Linux again, ignored unless asked for (`-- --ignored`), on the
//!   volume without birth times that `HEARTH_FS_NOBIRTH_DIR` names (an
//!   ext2 image with 128-byte inodes, which the workflow prepares), and on
//!   a full volume that `HEARTH_FS_FULL_DIR` names.
//! - On Windows again, on the system drive; and, ignored unless asked for,
//!   in the folders `HEARTH_FS_NO_SWAP_DIRS` names (FAT, exFAT, a network
//!   share, which the workflow prepares), where sync must not start.
//!
//! Every probe is followed by a check that its scratch folder is gone:
//! after a probe that ended well, one that failed, one that panicked
//! midway, and one killed midway (the next probe removes what it left).
#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use hearth_sync_core::fs::Meta;
use hearth_sync_core::volume::{
    self, Made, Moved, ProbeDisk, ProbeError, SCRATCH_NAME, VolumeFacts, expected,
};
use hearth_sync_fs::probe::{Scratch, probe};

mod common;
use common::{say, volume_type};

/// The variable naming a folder on a volume without birth times (Linux).
#[cfg(target_os = "linux")]
const NOBIRTH_DIR: &str = "HEARTH_FS_NOBIRTH_DIR";

/// The variable naming a folder on a volume with no free space (Linux).
#[cfg(target_os = "linux")]
const FULL_DIR: &str = "HEARTH_FS_FULL_DIR";

/// Which volume a test probes, for the facts expected of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Where {
    /// The build directory's volume.
    Build,
    /// The volume without birth times (Linux).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    NoBirths,
    /// The system drive (Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    SystemDrive,
}

/// A fresh, empty folder for one test, under `dir`, removed with the
/// value.
fn folder_in(dir: &Path) -> tempfile::TempDir {
    tempfile::tempdir_in(dir)
        .unwrap_or_else(|e| panic!("a scratch folder in {}: {e}", dir.display()))
}

/// The build directory's volume.
fn build_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

/// The folder a variable names; the variable unset is a failure: these
/// tests run only when asked for.
#[cfg(target_os = "linux")]
fn named_by(var: &str, test: &str) -> PathBuf {
    std::env::var_os(var).map_or_else(
        || panic!("{test}: {var} is not set (.github/workflows/ci.yml prepares it)"),
        PathBuf::from,
    )
}

/// The system drive's temporary folder, or its root (Windows), as
/// `real_disk_identity.rs` finds it.
#[cfg(windows)]
fn system_drive() -> PathBuf {
    let drive = std::env::var("SystemDrive").expect("SystemDrive is set on Windows");
    let temp = std::env::temp_dir();
    if temp
        .to_string_lossy()
        .to_ascii_lowercase()
        .starts_with(&drive.to_ascii_lowercase())
    {
        temp
    } else {
        PathBuf::from(format!("{drive}\\"))
    }
}

/// The facts the engine expects of the file system `kind` names
/// (`volume_type`), for this system and this volume.
fn expected_for(kind: &str, place: Where) -> VolumeFacts {
    if cfg!(target_os = "linux") {
        // The build directory of a build machine may be on btrfs.
        if kind.starts_with("btrfs") && place != Where::NoBirths {
            return expected::btrfs();
        }
        assert!(
            kind.starts_with("ext2/ext3/ext4"),
            "no facts are expected of this file system: {kind}"
        );
        if place == Where::NoBirths {
            expected::ext2_without_births()
        } else {
            expected::ext4()
        }
    } else if cfg!(target_os = "macos") {
        assert!(
            kind.starts_with("apfs"),
            "no facts are expected of this file system: {kind}"
        );
        expected::apfs()
    } else {
        assert!(
            kind.contains(" NTFS,"),
            "no facts are expected of this file system: {kind}"
        );
        expected::ntfs()
    }
}

/// Whether the probe's scratch folder is in `dir`.
fn scratch_left(dir: &Path) -> bool {
    dir.join(SCRATCH_NAME).symlink_metadata().is_ok()
}

/// Probes a fresh folder in `dir`, prints every fact the probe measured
/// with the volume it measured, then asserts the facts are the ones
/// expected of that file system, naming each that differs, and that the
/// probe left nothing.
fn the_probe_measures_the_expected_facts(dir: &Path, place: Where, role: &str) {
    let folder = folder_in(dir);
    let kind = volume_type(folder.path());
    let label = format!("{role} [{kind}]");
    let began = Instant::now();
    let facts = probe(folder.path()).unwrap_or_else(|e| panic!("{label}: the probe failed: {e}"));
    say(&format!(
        "{label}: the probe took {} ms",
        began.elapsed().as_millis()
    ));
    for line in facts.record().lines() {
        say(&format!("{label}: probe: {}", line.replace('\t', " = ")));
    }
    assert!(!scratch_left(folder.path()), "{label}: the scratch folder");
    let expected = expected_for(&kind, place);
    let changes = facts.changes_from(&expected.record());
    assert!(
        changes.is_empty(),
        "{label}: the volume answers otherwise than the facts expected of it:\n{}",
        changes
            .iter()
            .map(|c| format!("  {}: expected {}, measured {}", c.fact, c.was, c.now))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(facts, expected, "{label}");
    say(&format!(
        "{label}: the engine's rules from these facts: {:?}",
        hearth_sync_core::names::VolumeRules::from_facts(&facts)
    ));
}

mod with_birth_times {
    /// The build directory's volume answers as its file system is
    /// expected to.
    #[test]
    fn the_probe_measures_this_file_systems_facts() {
        super::the_probe_measures_the_expected_facts(
            &super::build_dir(),
            super::Where::Build,
            "with birth times",
        );
    }
}

#[cfg(windows)]
mod on_the_system_drive {
    /// The system drive answers as NTFS is expected to.
    #[test]
    fn the_probe_measures_this_file_systems_facts() {
        super::the_probe_measures_the_expected_facts(
            &super::system_drive(),
            super::Where::SystemDrive,
            "on the system drive",
        );
    }
}

#[cfg(windows)]
mod on_volumes_that_cannot_swap {
    use super::{folder_in, probe, say, scratch_left, volume_type};

    /// Each volume is refused, whether the probe cannot finish there or
    /// the engine finds no rules in what it measured; the words are
    /// printed.
    #[test]
    #[ignore = "needs HEARTH_FS_NO_SWAP_DIRS, folders on FAT, exFAT or a share, `;` between them; run with -- --ignored"]
    fn sync_does_not_start_there() {
        let dirs = std::env::var_os("HEARTH_FS_NO_SWAP_DIRS")
            .expect("HEARTH_FS_NO_SWAP_DIRS is not set (.github/workflows/ci.yml prepares it)");
        for dir in std::env::split_paths(&dirs) {
            let folder = folder_in(&dir);
            let label = volume_type(folder.path());
            match probe(folder.path()) {
                Err(e) => {
                    say(&format!("{label}: the probe stopped: {e}"));
                    assert!(
                        e.0.contains("NTFS"),
                        "{label}: the person is told what to do"
                    );
                }
                Ok(facts) => {
                    for line in facts.record().lines() {
                        say(&format!("{label}: probe: {}", line.replace('\t', " = ")));
                    }
                    match hearth_sync_core::names::VolumeRules::from_facts(&facts) {
                        Ok(rules) => panic!("{label}: sync would start: {rules:?}"),
                        Err(e) => say(&format!("{label}: refused for `{}`: {}", e.fact, e.why)),
                    }
                }
            }
            assert!(!scratch_left(folder.path()), "{label}: the scratch folder");
        }
    }
}

#[cfg(target_os = "linux")]
mod without_birth_times {
    /// The volume without birth times answers as ext2 with 128-byte
    /// inodes is expected to.
    #[test]
    #[ignore = "needs HEARTH_FS_NOBIRTH_DIR, a folder on a volume without birth times; run with -- --ignored"]
    fn the_probe_measures_this_file_systems_facts() {
        let dir = super::named_by(super::NOBIRTH_DIR, "without_birth_times");
        super::the_probe_measures_the_expected_facts(
            &dir,
            super::Where::NoBirths,
            "without birth times",
        );
    }
}

/// A `ProbeDisk` that counts the calls made through it to the real
/// scratch folder, and panics at one of them when asked to.
struct Counting<'a> {
    disk: &'a mut Scratch,
    calls: usize,
    panic_at: Option<usize>,
}

impl Counting<'_> {
    /// One more call; the panic, if this is the one.
    fn call(&mut self) {
        self.calls += 1;
        assert!(
            self.panic_at != Some(self.calls),
            "a probe stopped midway (call {})",
            self.calls
        );
    }
}

impl ProbeDisk for Counting<'_> {
    fn make_file(&mut self, name: &str) -> Result<Made, ProbeError> {
        self.call();
        self.disk.make_file(name)
    }
    fn make_folder(&mut self, name: &str) -> Result<Made, ProbeError> {
        self.call();
        self.disk.make_folder(name)
    }
    fn list(&mut self) -> Result<Vec<String>, ProbeError> {
        self.call();
        self.disk.list()
    }
    fn look(&mut self, name: &str) -> Result<Option<Meta>, ProbeError> {
        self.call();
        self.disk.look(name)
    }
    fn append(&mut self, name: &str) -> Result<(), ProbeError> {
        self.call();
        self.disk.append(name)
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<(), ProbeError> {
        self.call();
        self.disk.rename(from, to)
    }
    fn rename_noreplace(&mut self, from: &str, to: &str) -> Result<Moved, ProbeError> {
        self.call();
        self.disk.rename_noreplace(from, to)
    }
    fn exchange(&mut self, a: &str, b: &str) -> Result<Moved, ProbeError> {
        self.call();
        self.disk.exchange(a, b)
    }
    fn set_mtime(&mut self, name: &str, ns: i64) -> Result<(), ProbeError> {
        self.call();
        self.disk.set_mtime(name, ns)
    }
    fn remove(&mut self, name: &str) -> Result<(), ProbeError> {
        self.call();
        self.disk.remove(name)
    }
}

/// The probe's cost on this volume: its calls to the disk, each one
/// system call or a few (a listing reads the folder whole), and its time.
/// The engine pays it once per start (docs/performance.md).
#[test]
fn the_probes_cost_in_calls() {
    let folder = folder_in(&build_dir());
    let label = volume_type(folder.path());
    let mut scratch = Scratch::make(folder.path()).expect("the scratch folder");
    let mut counting = Counting {
        disk: &mut scratch,
        calls: 0,
        panic_at: None,
    };
    let began = Instant::now();
    volume::probe(&mut counting).expect("the probe");
    let calls = counting.calls;
    let took = began.elapsed();
    scratch.remove_folder().expect("removed");
    say(&format!(
        "[{label}]: the probe made {calls} calls to the disk in {} microseconds",
        took.as_micros()
    ));
    assert!(calls < 200, "{calls} calls");
    assert!(!scratch_left(folder.path()));
}

/// A probe that stops midway with a panic, at every call in turn, leaves
/// no scratch folder: the folder goes with the value that made it.
#[test]
fn a_probe_stopped_midway_by_a_panic_leaves_nothing() {
    let folder = folder_in(&build_dir());
    let mut at = 1;
    loop {
        let ended = catch_unwind(AssertUnwindSafe(|| {
            let mut scratch = Scratch::make(folder.path()).expect("the scratch folder");
            let mut counting = Counting {
                disk: &mut scratch,
                calls: 0,
                panic_at: Some(at),
            };
            volume::probe(&mut counting).map(|_| ())
        }));
        assert!(
            !scratch_left(folder.path()),
            "the scratch folder after a panic at call {at}"
        );
        if ended.is_ok() {
            break;
        }
        // Every tenth call: the calls are many, and a panic at any one
        // takes the same path out.
        at += 10;
    }
}

/// A probe killed midway (no unwinding: here the value is forgotten, as a
/// killed process forgets it) leaves its scratch folder with items in it;
/// the next probe recognises it by its name, removes it, measures, and
/// leaves nothing.
#[test]
fn the_scratch_folder_of_a_killed_probe_is_removed_by_the_next() {
    let folder = folder_in(&build_dir());
    let mut scratch = Scratch::make(folder.path()).expect("the scratch folder");
    assert_eq!(scratch.make_file("case-a"), Ok(Made::Created));
    assert_eq!(scratch.make_folder("birth-d"), Ok(Made::Created));
    std::mem::forget(scratch);
    assert!(scratch_left(folder.path()), "the killed probe's folder");
    probe(folder.path()).expect("the next probe");
    assert!(!scratch_left(folder.path()));
}

/// A folder the probe may not write in: the probe fails with the system's
/// words, so no engine starts, and leaves nothing. Unix only, and only
/// where the account is held to permissions (an administrator is not, and
/// the test says so instead of passing).
#[cfg(unix)]
#[test]
fn a_folder_the_probe_may_not_write_in_fails_it_and_leaves_nothing() {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = folder_in(&build_dir());
    let closed = folder.path().join("closed");
    std::fs::create_dir(&closed).expect("made");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o555)).expect("closed");
    let held = std::fs::write(closed.join("try"), b"x").is_err();
    if held {
        let e = probe(&closed).expect_err("refused");
        say(&format!(
            "a folder closed to writing: the probe answered: {e}"
        ));
        assert!(e.0.contains(SCRATCH_NAME), "{e}");
    } else {
        say("NOT RUN: a folder closed to writing: this account writes in it anyway");
        std::fs::remove_file(closed.join("try")).expect("removed");
    }
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).expect("opened");
    assert!(!scratch_left(&closed));
}

/// A volume with no free space: the probe fails with the system's words,
/// so no engine starts, and leaves nothing.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs HEARTH_FS_FULL_DIR, a folder on a full volume; run with -- --ignored"]
fn a_full_volume_fails_the_probe_and_leaves_nothing() {
    let dir = named_by(FULL_DIR, "a_full_volume_fails_the_probe_and_leaves_nothing");
    let e = probe(&dir).expect_err("a full volume cannot be probed");
    say(&format!(
        "a full volume [{}]: the probe answered: {e}",
        volume_type(&dir)
    ));
    assert!(!scratch_left(&dir));
}

/// Why the probe finds `:` refused on NTFS (run 47488572474): the open the
/// probe makes for `w:w` (the standard library's create-new open,
/// `CreateFileW` with `CREATE_NEW`) is what a Windows layer built on the
/// same library meets, so the fact is of that call. This prints what the
/// system answers to it, in an empty folder and beside a file named `w`
/// (where `w:w` would name a stream of it), and what the folder holds
/// after; it asserts only what the probe relies on: in an empty folder
/// the name is refused and nothing is made.
#[cfg(windows)]
#[test]
fn a_colon_in_a_name_on_windows() {
    use std::fs::{self, OpenOptions};

    for beside_a_file in [false, true] {
        let folder = folder_in(&build_dir());
        if beside_a_file {
            fs::write(folder.path().join("w"), b"base").expect("made");
        }
        let made = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.path().join("w:w"));
        let held: Vec<String> = fs::read_dir(folder.path())
            .expect("listed")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        say(&format!(
            "a colon in a name [{}], {}: create-new of w:w answered {:?} (os error {:?}); \
             the folder holds {held:?}",
            volume_type(folder.path()),
            if beside_a_file {
                "beside a file named w"
            } else {
                "in an empty folder"
            },
            made.as_ref().map(|_| "made"),
            made.as_ref().err().and_then(std::io::Error::raw_os_error),
        ));
        if !beside_a_file {
            assert!(made.is_err(), "w:w was made in an empty folder");
            assert_eq!(held, Vec::<String>::new());
        }
    }
}
