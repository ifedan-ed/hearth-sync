//! The swap on a real NTFS volume (the GitHub Windows runner's): what it
//! keeps, what another program's open does to it, and the repair after a
//! process killed between any two of its steps (docs/decisions.md,
//! 2026-12-15, "The swap on Windows").

use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hearth_sync_core::fs::FsError;
use hearth_sync_core::ids::FileId;

use super::swap::{self, Failed, SWAP_SUFFIX};
use super::{nt, open_folder};
use crate::identity;

/// `FILE_SHARE_READ`, `FILE_SHARE_WRITE`, `FILE_SHARE_DELETE`.
const SHARE_READ: u32 = 1;
const SHARE_WRITE: u32 = 2;
const SHARE_DELETE: u32 = 4;

/// A scratch folder with the download `a` (holding `new`) and the
/// person's file `b` (holding `old`).
struct Scene {
    dir: tempfile::TempDir,
}

impl Scene {
    fn new(new: &[u8], old: &[u8]) -> Scene {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), new).unwrap();
        fs::write(dir.path().join("b"), old).unwrap();
        Scene { dir }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn id(&self, name: &str) -> Option<FileId> {
        identity::read(&self.at(name)).unwrap().map(|m| m.file_id)
    }

    fn content(&self, name: &str) -> Vec<u8> {
        fs::read(self.at(name)).unwrap()
    }

    fn swap(&self) -> Result<(), Failed> {
        let dir = open_folder(self.dir.path()).unwrap();
        swap::exchange(&dir, &w("a"), &dir, &w("b"))
    }

    fn repair(&self) -> usize {
        swap::repair(&open_folder(self.dir.path()).unwrap()).unwrap()
    }

    /// Every name in the folder, sorted.
    fn names(&self) -> Vec<String> {
        let mut n: Vec<String> = fs::read_dir(self.dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        n.sort();
        n
    }
}

fn w(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().collect()
}

fn in_use(r: Result<(), Failed>) -> bool {
    matches!(r, Err(f) if f.to_fs() == FsError::InUse)
}

#[test]
fn the_swap_keeps_each_file_whole_with_its_identity() {
    let s = Scene::new(b"downloaded", b"the person's");
    let (ia, ib) = (s.id("a"), s.id("b"));
    s.swap().unwrap();
    assert_eq!(s.content("a"), b"the person's");
    assert_eq!(s.content("b"), b"downloaded");
    assert_eq!(s.id("a"), ib, "the replaced file keeps its identity");
    assert_eq!(s.id("b"), ia, "the download keeps its identity");
    assert_eq!(s.names(), ["a", "b"], "no swap name is left");
}

#[test]
fn the_swap_works_between_two_folders() {
    let s = Scene::new(b"N", b"O");
    fs::create_dir(s.at("tmp")).unwrap();
    fs::rename(s.at("a"), s.at("tmp").join("a")).unwrap();
    let tmp = open_folder(&s.at("tmp")).unwrap();
    let dir = open_folder(s.dir.path()).unwrap();
    swap::exchange(&tmp, &w("a"), &dir, &w("b")).unwrap();
    assert_eq!(fs::read(s.at("tmp").join("a")).unwrap(), b"O");
    assert_eq!(s.content("b"), b"N");
}

#[test]
fn the_name_of_the_persons_file_is_never_missing_nor_half_written() {
    // A reader that shares everything (as most programs and Explorer do)
    // looks at `b` as fast as it can while the two files are swapped back
    // and forth 500 times: every look finds one of the two whole.
    let (n, o) = (vec![b'N'; 65536], vec![b'O'; 65536]);
    let s = Arc::new(Scene::new(&n, &o));
    let stop = Arc::new(AtomicBool::new(false));
    let reader = {
        let (s, stop) = (Arc::clone(&s), Arc::clone(&stop));
        let (n, o) = (n.clone(), o.clone());
        std::thread::spawn(move || {
            let mut looks = 0u64;
            while !stop.load(Ordering::Relaxed) {
                match fs::read(s.at("b")) {
                    Ok(c) => {
                        assert!(c == n || c == o, "a look found neither file whole");
                        looks += 1;
                    }
                    Err(e) => panic!("b was not there: {e}"),
                }
            }
            looks
        })
    };
    let mut swapped = 0;
    for _ in 0..500 {
        // The reader's own open shares deletion, so the swap never waits
        // for it; a scanner-like refusal is not expected here.
        s.swap().unwrap();
        swapped += 1;
    }
    stop.store(true, Ordering::Relaxed);
    let looks = reader.join().unwrap();
    assert_eq!(swapped, 500);
    assert!(looks > 0);
    println!("500 swaps, {looks} looks at b, none missing or partial");
}

#[test]
fn a_program_holding_the_file_without_sharing_deletion_makes_it_in_use_and_nothing_moves() {
    // As Word holds an open document.
    let s = Scene::new(b"N", b"O");
    let (ia, ib) = (s.id("a"), s.id("b"));
    let held = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(SHARE_READ)
        .open(s.at("b"))
        .unwrap();
    assert!(in_use(s.swap()));
    assert_eq!((s.id("a"), s.id("b")), (ia, ib));
    assert_eq!(
        (s.content("a"), s.content("b")),
        (b"N".to_vec(), b"O".to_vec())
    );
    assert_eq!(s.names(), ["a", "b"]);
    drop(held);
    s.swap().unwrap();
    assert_eq!(s.content("b"), b"N");
}

#[test]
fn a_program_holding_the_file_sharing_deletion_keeps_the_old_file_under_the_temporary_name() {
    let s = Scene::new(b"N", b"O");
    let mut held = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(SHARE_READ | SHARE_WRITE | SHARE_DELETE)
        .open(s.at("b"))
        .unwrap();
    s.swap().unwrap();
    // The holder still has the old file, which is now at `a`, and what it
    // writes lands there, where the engine examines it (I2).
    let mut c = Vec::new();
    held.read_to_end(&mut c).unwrap();
    assert_eq!(c, b"O");
    held.seek(SeekFrom::End(0)).unwrap();
    held.write_all(b" and a later save").unwrap();
    drop(held);
    assert_eq!(s.content("a"), b"O and a later save");
    assert_eq!(s.content("b"), b"N");
}

#[test]
fn a_scanner_opening_the_download_for_a_moment_is_waited_out() {
    // An antivirus scanner opens a file just written without sharing
    // deletion, for some milliseconds.
    let s = Scene::new(b"N", b"O");
    let scanner = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(s.at("a"))
        .unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        drop(scanner);
    });
    s.swap().unwrap();
    release.join().unwrap();
    assert_eq!(
        (s.content("a"), s.content("b")),
        (b"O".to_vec(), b"N".to_vec())
    );
}

#[test]
fn a_scanner_holding_the_download_long_makes_it_in_use_and_nothing_moves() {
    let s = Scene::new(b"N", b"O");
    let scanner = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(s.at("a"))
        .unwrap();
    assert!(in_use(s.swap()));
    drop(scanner);
    assert_eq!(
        (s.content("a"), s.content("b")),
        (b"N".to_vec(), b"O".to_vec())
    );
    assert_eq!(s.names(), ["a", "b"]);
}

#[test]
fn a_scanner_opening_the_persons_file_for_a_moment_is_in_use_and_nothing_moves() {
    // The person's file is never waited for here: the engine's backoff
    // decides (`FsError::InUse`, 3.10).
    let s = Scene::new(b"N", b"O");
    let scanner = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(s.at("b"))
        .unwrap();
    assert!(in_use(s.swap()));
    drop(scanner);
    assert_eq!(s.names(), ["a", "b"]);
    s.swap().unwrap();
}

#[test]
fn a_read_only_file_is_not_replaced() {
    let s = Scene::new(b"N", b"O");
    let mut p = fs::metadata(s.at("b")).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(s.at("b"), p.clone()).unwrap();
    let r = s.swap();
    assert!(
        matches!(r, Err(f) if f.to_fs() == FsError::PermissionDenied),
        "{r:?}"
    );
    assert_eq!(
        (s.content("a"), s.content("b")),
        (b"N".to_vec(), b"O".to_vec())
    );
    assert_eq!(s.names(), ["a", "b"]);
    #[allow(clippy::permissions_set_readonly_false)]
    // The test's own file, made writable to be removed.
    p.set_readonly(false);
    fs::set_permissions(s.at("b"), p).unwrap();
}

#[test]
fn a_folder_at_either_name_is_refused_and_nothing_moves() {
    let s = Scene::new(b"N", b"O");
    fs::remove_file(s.at("b")).unwrap();
    fs::create_dir(s.at("b")).unwrap();
    assert!(s.swap().is_err());
    assert_eq!(s.content("a"), b"N");
    assert_eq!(s.names(), ["a", "b"]);
}

/// The swap killed in a child process after `step`: the child is this
/// test binary running `child_swap` alone.
fn killed_after(step: u32, dir: &Path) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "windows::tests::child_swap",
            "--ignored",
            "--test-threads=1",
        ])
        .env("HEARTH_SWAP_CRASH_AFTER", step.to_string())
        .env("HEARTH_SWAP_DIR", dir)
        .status()
        .unwrap();
    assert!(!status.success(), "the child was to die after step {step}");
}

/// Run only as the child of `killed_after`.
#[test]
#[ignore = "the child process of the crash tests"]
fn child_swap() {
    let dir = PathBuf::from(std::env::var_os("HEARTH_SWAP_DIR").unwrap());
    let folder = open_folder(&dir).unwrap();
    let _ = swap::exchange(&folder, &w("a"), &folder, &w("b"));
    // Not reached when the crash point fired.
    std::process::exit(0);
}

#[test]
fn a_process_killed_between_any_two_steps_is_repaired_to_before_or_after() {
    for step in 1..=3 {
        let s = Scene::new(b"N", b"O");
        let (ia, ib) = (s.id("a"), s.id("b"));
        killed_after(step, s.dir.path());
        // The person's file was at its name throughout: O before step 3
        // was made, N after.
        let at_b = s.content("b");
        assert!(at_b == b"O" || at_b == b"N", "step {step}");
        let left = s.names().iter().any(|n| n.ends_with(SWAP_SUFFIX));
        assert_eq!(left, step < 3, "a swap name after step {step}");
        let repaired = s.repair();
        assert_eq!(repaired, usize::from(step < 3), "step {step}");
        assert_eq!(s.names(), ["a", "b"], "step {step}");
        if step < 3 {
            // Before: as if the swap had not begun; the engine's recovery
            // of `Swapping` finds its download at the temporary name.
            assert_eq!((s.id("a"), s.id("b")), (ia, ib), "step {step}");
            assert_eq!(
                (s.content("a"), s.content("b")),
                (b"N".to_vec(), b"O".to_vec())
            );
            // And the swap then goes through.
            s.swap().unwrap();
        }
        assert_eq!((s.id("a"), s.id("b")), (ib, ia), "step {step}");
        assert_eq!(
            (s.content("a"), s.content("b")),
            (b"O".to_vec(), b"N".to_vec())
        );
    }
}

#[test]
fn a_kill_after_the_link_then_a_save_over_the_persons_file_keeps_the_taken_out_file() {
    // Killed after step 2 (a and b are one file, O); before the next
    // start the person saves over b with a new file. What is at a is then
    // the only copy of O: it stays, as after a swap, for the engine to
    // examine, and the download under the swap name goes.
    let s = Scene::new(b"N", b"O");
    let ib = s.id("b");
    killed_after(2, s.dir.path());
    fs::write(s.at("saved"), b"the person's save").unwrap();
    fs::rename(s.at("saved"), s.at("b")).unwrap();
    assert_eq!(s.repair(), 1);
    assert_eq!(s.names(), ["a", "b"]);
    assert_eq!(s.id("a"), ib);
    assert_eq!(s.content("a"), b"O");
    assert_eq!(s.content("b"), b"the person's save");
}

#[test]
fn a_kill_after_the_link_while_the_person_holds_the_file_open_is_repaired() {
    // Repair removes one name of the person's file while a program has it
    // open sharing deletion: the program keeps its file, which keeps its
    // name b.
    let s = Scene::new(b"N", b"O");
    killed_after(2, s.dir.path());
    let mut held = File::open(s.at("b")).unwrap();
    assert_eq!(s.repair(), 1);
    let mut c = Vec::new();
    held.read_to_end(&mut c).unwrap();
    assert_eq!(c, b"O");
    assert_eq!(
        (s.content("a"), s.content("b")),
        (b"N".to_vec(), b"O".to_vec())
    );
}

#[test]
fn the_status_table_names_what_the_engine_acts_on() {
    assert_eq!(nt::SHARING_VIOLATION.to_fs(), FsError::InUse);
    assert_eq!(nt::OBJECT_NAME_COLLISION.to_fs(), FsError::Exists);
    assert_eq!(nt::NOT_SAME_DEVICE.to_fs(), FsError::CrossVolume);
    assert!(nt::NOT_SUPPORTED.is_not_offered());
    assert!(matches!(nt::Status(-1).to_fs(), FsError::Io(_)));
}
