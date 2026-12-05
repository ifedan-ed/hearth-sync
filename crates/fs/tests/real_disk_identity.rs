//! A real disk held to what the engine's rules assume of an item's
//! identity.
//!
//! The engine decides whether an item on the disk "is the one it knew" by
//! its file number and its birth time, with one rule of its own for a
//! volume that keeps no birth times (docs/core-design.md, "A folder's
//! identity"). Every scene of the engine runs on a simulated disk, so
//! these tests are the only proof of what ext4, APFS and NTFS really
//! answer. Each test names the rule that leans on the fact it checks; a
//! system that answers otherwise fails here, in a test run, and not on a
//! person's files. One scene holds the volume's comparison of names to
//! the engine's `VolumeRules` for the system (two Unicode forms, two
//! cases of one name: one name or two).
//!
//! How they run:
//!
//! - Every look goes through `hearth_sync_fs::identity::read`, the reading
//!   the engine's `fs::Meta` is built from. What the person's programs do
//!   (write, rename, copy, delete) is done with the standard library, as
//!   any program would.
//! - Each scene runs on the volume of the build directory, which must
//!   keep birth times (ext4, APFS and NTFS do), in `with_birth_times`.
//! - On Linux each scene runs again in `without_birth_times`, on a volume
//!   that keeps none: the folder named by `HEARTH_FS_NOBIRTH_DIR`, which
//!   the workflow prepares (.github/workflows/ci.yml: an ext2 image with
//!   128-byte inodes). Those tests are marked ignored, so a run that does
//!   not ask for them reports them as ignored, never as passed; they run
//!   with `-- --ignored` (or `--include-ignored`), and then the variable
//!   unset, or a folder that does report birth times, fails them.
//! - On Windows each scene runs again in `on_the_system_drive`, in a
//!   folder of the drive Windows is on: the build directory of a runner
//!   may be on another drive with another file system, and NTFS's own
//!   answers are wanted whatever that one is.
//! - Every line of the log names the run and the volume: its file
//!   system's name as the system gives it, and on Windows its drive.
//! - Where the three systems rightly differ, the expected answer of each
//!   is asserted for that system. Nothing is asserted as "either".
//!
//! Timestamps have a grain (a kernel tick on ext4, a second on ext2). A
//! scene that needs "later" waits for the volume's own clock to step
//! (`Volume::clock_step`) and never sleeps a guessed time.
#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hearth_sync_core::fs::{EntryKind, Meta};
use hearth_sync_core::ids::FileId;
use hearth_sync_core::names::{VolumeRules, key_of_str};
use hearth_sync_fs::identity;

mod common;
use common::{say, volume_type};

/// The variable naming a folder on a volume without birth times (Linux).
const NOBIRTH_DIR: &str = "HEARTH_FS_NOBIRTH_DIR";

/// How many times an item is deleted and made again at once.
const REMAKES: usize = 200;

/// Whether the volumes these tests run on take two names that differ only
/// in case for one name: APFS and NTFS as the runners have them do, ext4
/// and ext2 do not.
const CASE_BLIND: bool = cfg!(any(target_os = "macos", windows));

/// Whether the volume under test keeps birth times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Births {
    /// Every item has one.
    Kept,
    /// No item has one. Only Linux has such a volume to test on, so the
    /// other systems never make this value.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    NotKept,
}

/// What the engine knows an item by: its number and its birth time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Who {
    /// Volume and file number.
    number: FileId,
    /// The birth time, where the volume keeps one.
    birth: Option<i64>,
}

/// A scratch folder on a real volume, removed with the value.
struct Volume {
    /// The scratch folder.
    scratch: tempfile::TempDir,
    /// What the volume must answer for a birth time.
    births: Births,
    /// Which run this is and what the volume is (its file system's name
    /// as the system gives it, and on Windows its drive), for every line
    /// of the log.
    label: String,
}

impl Volume {
    /// A scratch folder in `dir` for the run called `role`, said once in
    /// the log with the folder and its volume.
    fn in_folder(dir: &Path, births: Births, role: &str) -> std::io::Result<Volume> {
        static SAID: std::sync::Mutex<BTreeSet<String>> = std::sync::Mutex::new(BTreeSet::new());
        let scratch = tempfile::tempdir_in(dir)?;
        let label = format!("{role} [{}]", volume_type(dir));
        if SAID.lock().unwrap().insert(label.clone()) {
            say(&format!("{label}: {}", dir.display()));
        }
        Ok(Volume {
            scratch,
            births,
            label,
        })
    }

    /// The birth time the volume reports for a file made now.
    fn probe_birth(&self) -> Option<i64> {
        let probe = self.path("probe");
        fs::write(&probe, b"x").unwrap();
        let birth = self.look(&probe).birth_ns;
        fs::remove_file(&probe).unwrap();
        birth
    }

    /// A scratch folder under the build directory, whose volume must keep
    /// birth times.
    fn of_the_build() -> Volume {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let v = Volume::in_folder(dir, Births::Kept, "with birth times")
            .expect("a scratch folder under the build directory");
        assert!(
            v.probe_birth().is_some(),
            "the build directory ({}) is on a volume that reports no birth time ({}): these \
             tests need ext4, btrfs or xfs (Linux), APFS (macOS) or NTFS (Windows) under it; \
             the scenes without birth times run on the folder {NOBIRTH_DIR} names",
            dir.display(),
            v.label,
        );
        v
    }

    /// A scratch folder on the volume without birth times that
    /// `HEARTH_FS_NOBIRTH_DIR` names. The variable unset is a failure, as
    /// is a folder that reports a birth time: these tests run only when
    /// asked for (they are ignored otherwise), and a test asked for that
    /// cannot test its rule must not pass.
    #[cfg(target_os = "linux")]
    fn without_birth_times(test: &str) -> Volume {
        let Some(dir) = std::env::var_os(NOBIRTH_DIR) else {
            panic!(
                "without_birth_times::{test}: {NOBIRTH_DIR} is not set (it names a folder on a \
                 volume that keeps no birth times, such as an ext2 image made with \
                 `mkfs.ext2 -I 128`; .github/workflows/ci.yml prepares one)"
            );
        };
        let dir = PathBuf::from(dir);
        let v =
            Volume::in_folder(&dir, Births::NotKept, "without birth times").unwrap_or_else(|e| {
                panic!(
                    "{NOBIRTH_DIR} is set to {}, where no folder can be made: {e}",
                    dir.display()
                )
            });
        assert_eq!(
            v.probe_birth(),
            None,
            "{NOBIRTH_DIR} is set to {}, but that volume reports birth times ({})",
            dir.display(),
            v.label,
        );
        v
    }

    /// A scratch folder on the system drive (Windows), so that every
    /// scene is also answered by the drive Windows itself is on, whatever
    /// the build directory's drive is: in the temporary folder when that
    /// is on the system drive, else in the drive's root. None, said
    /// aloud, when the drive is not named or no folder can be made there.
    #[cfg(windows)]
    fn on_the_system_drive(test: &str) -> Option<Volume> {
        let not_run = |why: String| {
            say(&format!("NOT RUN: on_the_system_drive::{test}: {why}"));
            None
        };
        let Some(drive) = std::env::var_os("SystemDrive") else {
            return not_run(String::from("the variable SystemDrive is not set"));
        };
        let drive = drive.to_string_lossy().into_owned();
        let temp = std::env::temp_dir();
        let on_drive = temp
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with(&drive.to_ascii_lowercase());
        let dir = if on_drive {
            temp
        } else {
            PathBuf::from(format!("{drive}\\"))
        };
        let v = match Volume::in_folder(&dir, Births::Kept, "on the system drive") {
            Ok(v) => v,
            Err(e) => {
                return not_run(format!("no folder can be made in {}: {e}", dir.display()));
            }
        };
        assert!(
            v.probe_birth().is_some(),
            "the system drive reports no birth time ({})",
            v.label
        );
        Some(v)
    }

    /// A path in the scratch folder.
    fn path(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    /// What the disk reports of the item at `path`, which must be there.
    fn look(&self, path: &Path) -> Meta {
        identity::read(path)
            .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
            .unwrap_or_else(|| panic!("nothing at {}", path.display()))
    }

    /// The identity of the item at `path`, held to what this volume must
    /// answer for a birth time: one, after 1970, where it keeps them; none
    /// at all where it does not (`fs::Meta::birth_ns`: "none where it does
    /// not, never a guess": not zero, not the modification time).
    fn who(&self, path: &Path) -> Who {
        let m = self.look(path);
        match self.births {
            Births::Kept => {
                let birth = m.birth_ns.unwrap_or_else(|| {
                    panic!(
                        "{} has no birth time on a volume that keeps them",
                        path.display()
                    )
                });
                assert!(birth > 0, "a birth time of {birth} at {}", path.display());
            }
            Births::NotKept => assert_eq!(
                m.birth_ns,
                None,
                "{} has a birth time on a volume that keeps none",
                path.display()
            ),
        }
        Who {
            number: m.file_id,
            birth: m.birth_ns,
        }
    }

    /// The volume's clock now: the modification time it gives a file
    /// written at this moment. It is the clock birth times are taken
    /// from, so an item made after this call is not born before it.
    fn clock_now(&self) -> i64 {
        let probe = self.path(".clock");
        fs::write(&probe, b"now").unwrap();
        self.look(&probe).mtime_ns
    }

    /// Returns once the volume's clock has stepped: a file written now
    /// has a later modification time than one written before the call
    /// (and, the clock being one, an item made now a later birth time).
    fn clock_step(&self) {
        let first = self.clock_now();
        let started = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(1));
            if self.clock_now() > first {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the volume's clock did not step in 10 seconds"
            );
        }
    }
}

/// Nanoseconds since 1970 now, by the computer's clock.
fn now_ns() -> i64 {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(d.as_nanos()).unwrap()
}

/// Appends bytes to a file that exists, in place.
fn append(path: &Path, bytes: &[u8]) {
    let mut f = OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(bytes).unwrap();
}

/// Writes bytes over the start of a file that exists, in place, keeping
/// its length.
fn overwrite(path: &Path, bytes: &[u8]) {
    let mut f = OpenOptions::new().write(true).open(path).unwrap();
    f.write_all(bytes).unwrap();
}

/// Sets an item's modification time, as `touch -d`, `rsync -t`, an
/// archive tool or the engine's own `Fs::set_meta` does.
fn set_mtime(path: &Path, to_ns: i64) {
    let to = UNIX_EPOCH + Duration::from_nanos(u64::try_from(to_ns).unwrap());
    #[cfg(unix)]
    let file = fs::File::open(path).unwrap();
    // Windows opens a folder only with the backup flag
    // (FILE_FLAG_BACKUP_SEMANTICS, 0x0200_0000), and changing a time
    // needs the right to write attributes (FILE_WRITE_ATTRIBUTES, 0x100).
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt as _;
        OpenOptions::new()
            .access_mode(0x100)
            .custom_flags(0x0200_0000)
            .open(path)
            .unwrap()
    };
    file.set_modified(to).unwrap();
}

/// Makes an empty folder or a small file at a free name.
fn make(path: &Path, is_folder: bool) {
    if is_folder {
        fs::create_dir(path).unwrap();
    } else {
        fs::write(path, b"content").unwrap();
    }
}

/// Removes what `make` made.
fn unmake(path: &Path, is_folder: bool) {
    if is_folder {
        fs::remove_dir(path).unwrap();
    } else {
        fs::remove_file(path).unwrap();
    }
}

/// Changes an item's permissions and puts them back: the owner's execute
/// bit on Linux and macOS (`chmod`), the read-only attribute on Windows.
fn change_permissions(path: &Path) {
    let was = fs::metadata(path).unwrap().permissions();
    let mut other = was.clone();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        other.set_mode(was.mode() ^ 0o100);
    }
    #[cfg(windows)]
    other.set_readonly(true);
    fs::set_permissions(path, other).unwrap();
    fs::set_permissions(path, was).unwrap();
}

/// Sets an extended attribute on an item, as a tagging or download tool
/// does; false where the volume takes none. Linux: `setxattr` in the
/// `user` namespace. macOS: the system's `xattr` tool (std has no call).
/// Windows: a second data stream of a file, the nearest thing it has;
/// nothing for a folder.
fn set_attribute(path: &Path, is_folder: bool) -> bool {
    #[cfg(target_os = "linux")]
    {
        let _ = is_folder;
        match rustix::fs::setxattr(
            path,
            "user.hearth.test",
            b"1",
            rustix::fs::XattrFlags::empty(),
        ) {
            Ok(()) => true,
            Err(rustix::io::Errno::OPNOTSUPP) => false,
            Err(e) => panic!("setxattr on {}: {e}", path.display()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = is_folder;
        let done = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "org.hearth.test", "1"])
            .arg(path)
            .status()
            .expect("running /usr/bin/xattr");
        assert!(done.success(), "xattr -w on {}", path.display());
        true
    }
    #[cfg(windows)]
    {
        if is_folder {
            return false;
        }
        let mut stream = path.as_os_str().to_owned();
        stream.push(":hearth.test");
        fs::write(&stream, b"1").unwrap();
        true
    }
}

// ---------------------------------------------------------------------
// The scenes. Each runs on a volume with birth times and, on Linux, on
// one without (the list at the end of the file).
// ---------------------------------------------------------------------

/// A birth time is reported exactly where the volume keeps one, and it is
/// a time of making: near now for an item made now, by the same clock as
/// the modification time.
///
/// Rule: `fs::Meta::birth_ns` (crates/core/src/fs.rs: "none where it does
/// not, never a guess"); every `(l.birth_ns, meta.birth_ns)` match in
/// crates/core/src/engine/scan.rs (`folder_known_here`, `same_folder`,
/// `same_file`) takes "none" for "this volume keeps none" and goes to the
/// rule without birth times. A zero or a copy of the modification time
/// there would be compared as a birth time and decide alone.
fn a_birth_time_is_reported_only_where_the_volume_keeps_one(v: &Volume) {
    let day_ns: i64 = 24 * 3600 * 1_000_000_000;
    let file = v.path("made-now.txt");
    let folder = v.path("made-now");
    fs::write(&file, b"content").unwrap();
    fs::create_dir(&folder).unwrap();
    for path in [&file, &folder] {
        let who = v.who(path);
        let m = v.look(path);
        assert!(
            (m.mtime_ns - now_ns()).abs() < day_ns,
            "the modification time of an item made now is not near now: {m:?}"
        );
        match v.births {
            Births::Kept => {
                let birth = who.birth.unwrap();
                assert!(
                    (birth - now_ns()).abs() < day_ns,
                    "the birth time of an item made now is not near now: {m:?}"
                );
            }
            Births::NotKept => assert_eq!(who.birth, None),
        }
    }
    // Not the modification time in disguise: a later write moves the one
    // and not the other.
    let born = v.who(&file);
    v.clock_step();
    append(&file, b" and more");
    let after = v.look(&file);
    assert_eq!(v.who(&file), born);
    if let Some(birth) = born.birth {
        assert!(
            after.mtime_ns > birth,
            "a file written after a clock step has a modification time ({}) not later than \
             its birth time ({birth})",
            after.mtime_ns
        );
    }
}

/// An item's number and birth time never change while it lives: not by a
/// write into a file, a rename of it or of its folder, nor, for a folder,
/// by items added to it or removed from it.
///
/// Rule: `Engine::folder_known_here` and `Engine::same_folder`
/// (crates/core/src/engine/scan.rs): "with a birth time on both readings
/// it decides alone", so a birth time that moved would make a share's
/// folder read as made again (`mount_root_missing`), and `same_file`
/// would read a moved file as a delete and a creation.
fn an_items_number_and_birth_time_never_change_while_it_lives(v: &Volume) {
    let folder = v.path("album");
    let file = folder.join("photo.jpg");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, b"first").unwrap();
    let the_folder = v.who(&folder);
    let the_file = v.who(&file);

    // A write into the file, later by the volume's clock.
    v.clock_step();
    append(&file, b", then more");
    assert_eq!(v.who(&file), the_file, "after a write into the file");
    assert_eq!(v.who(&folder), the_folder, "after a write into its file");

    // The folder gains and loses children.
    v.clock_step();
    fs::write(folder.join("new.txt"), b"new").unwrap();
    fs::create_dir(folder.join("sub")).unwrap();
    assert_eq!(v.who(&folder), the_folder, "after children were added");
    fs::remove_file(folder.join("new.txt")).unwrap();
    fs::remove_dir(folder.join("sub")).unwrap();
    assert_eq!(v.who(&folder), the_folder, "after children were removed");

    // The file renamed in its folder.
    let renamed = folder.join("picture.jpg");
    fs::rename(&file, &renamed).unwrap();
    assert_eq!(v.who(&renamed), the_file, "after a rename of the file");
    assert_eq!(v.who(&folder), the_folder, "after a rename inside it");

    // The folder renamed: itself and what it holds stay who they were
    // (E36: "a known child still inside").
    let moved = v.path("pictures");
    fs::rename(&folder, &moved).unwrap();
    assert_eq!(v.who(&moved), the_folder, "after a rename of the folder");
    assert_eq!(
        v.who(&moved.join("picture.jpg")),
        the_file,
        "the file, after a rename of its folder"
    );
    assert_eq!(identity::read(&folder).unwrap(), None);
}

/// Setting an item's modification time to a time before it was made, as
/// `touch -d`, `rsync -t`, `cp -p` and archive tools do to files and
/// folders that exist, and the engine's own `Fs::set_meta` to a download:
/// what becomes of the birth time. Set back twice (to 2001, then to
/// 1999), then forward (to 2010). Every value read is logged before
/// anything is asserted.
///
/// Rule: `fs::Meta::birth_ns` ("it never changes for one item"), which
/// `Engine::folder_known_here`, `Engine::same_folder` and `same_file`
/// (scan.rs) lean on: "with a birth time on both readings it decides
/// alone".
///
/// Asserted for each system:
///
/// - Linux (ext4) and Windows (NTFS): the number and the birth time are
///   unchanged by all three.
/// - macOS (APFS): the rule's assumption does not hold. Measured on
///   CI's runner (2026-12-05), for a file and for a folder: a
///   modification time set before the birth time moves the birth time
///   back to it, as HFS+ did, and one set after it leaves it (2001,
///   then 1999, then 2010 leaves 1999). Asserted exactly so: the number
///   is unchanged, and the birth time is the earlier of what it was and
///   the modification time set, so it never moves forward.
fn a_modification_time_set_back_and_the_birth_time(v: &Volume) {
    const YEAR_2001: i64 = 978_307_200 * 1_000_000_000;
    const YEAR_1999: i64 = 915_148_800 * 1_000_000_000;
    const YEAR_2010: i64 = 1_262_304_000 * 1_000_000_000;
    let folder = v.path("touched");
    let file = folder.join("touched.txt");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, b"content").unwrap();
    for (what, path) in [("a file", &file), ("a folder", &folder)] {
        let made = v.who(path);
        // Each reading with the modification time set just before it
        // (the first: none was set, so a time no birth time is before).
        let mut seen = vec![("as made", i64::MAX, made)];
        for (label, to) in [
            ("set to 2001", YEAR_2001),
            ("set to 1999", YEAR_1999),
            ("set to 2010", YEAR_2010),
        ] {
            set_mtime(path, to);
            assert_eq!(v.look(path).mtime_ns, to, "the time {label} on {what}");
            seen.push((label, to, v.who(path)));
        }
        let births: Vec<String> = seen
            .iter()
            .map(|(label, _, who)| format!("{label}: {:?}", who.birth))
            .collect();
        say(&format!(
            "{what}, its modification time set back, {}: birth time {}",
            v.label,
            births.join("; ")
        ));
        for pair in seen.windows(2) {
            let ((_, _, before), (label, set_to, after)) = (pair[0], pair[1]);
            assert_eq!(
                after.number, before.number,
                "the number of {what} after its modification time was {label}"
            );
            if cfg!(target_os = "macos") {
                assert_eq!(
                    after.birth,
                    before.birth.map(|born| born.min(set_to)),
                    "APFS: the birth time of {what} after its modification time was {label} is \
                     not the earlier of the birth time it had ({:?}) and that time",
                    before.birth
                );
            } else {
                assert_eq!(
                    after.birth, before.birth,
                    "the birth time of {what} moved when its modification time was {label}"
                );
            }
        }
    }
}

/// A birth time moves by no other act on the item: a change of its
/// permissions, an extended attribute (on Windows a second stream), a
/// write, a rename, children added, and a modification time set later
/// than the birth time. Each act is logged with what was read after it,
/// then all are asserted. (The one act that does move it, on APFS, is
/// the scene above.)
///
/// Rule: as above, `fs::Meta::birth_ns` and the identity rules of
/// scan.rs; a rule that is to stand on APFS's birth time, with the
/// exception above, needs every other act to leave it alone.
fn a_birth_time_moves_by_no_other_act(v: &Volume) {
    let folder = v.path("acted on");
    let file = folder.join("acted on.txt");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, b"content").unwrap();
    let hour_ns: i64 = 3600 * 1_000_000_000;
    let mut wrong = Vec::new();
    for (what, start, is_folder) in [("a file", &file, false), ("a folder", &folder, true)] {
        let mut path = start.clone();
        let made = v.who(&path);
        let mut log = vec![format!("as made: {:?}", made.birth)];
        let mut check = |act: &str, path: &Path| {
            let now = v.who(path);
            log.push(format!("{act}: {:?}", now.birth));
            if now != made {
                wrong.push(format!("{what}, {act}: {now:?}, made as {made:?}"));
            }
        };
        v.clock_step();

        change_permissions(&path);
        check("permissions changed and put back", &path);

        if set_attribute(&path, is_folder) {
            check("an attribute set", &path);
        } else {
            say(&format!(
                "NOT RUN: an attribute set on {what}, {}: this volume takes none",
                v.label
            ));
        }

        if is_folder {
            fs::write(path.join("child.txt"), b"child").unwrap();
            fs::create_dir(path.join("child")).unwrap();
            check("children added", &path);
        } else {
            append(&path, b" and more");
            check("written into", &path);
        }

        set_mtime(&path, now_ns() + hour_ns);
        check("modification time set an hour ahead", &path);

        // The folder is renamed last of the two, so the file's path
        // (inside it) holds while the file is acted on.
        let renamed = path.with_file_name(if is_folder { "renamed" } else { "renamed.txt" });
        fs::rename(&path, &renamed).unwrap();
        path = renamed;
        check("renamed", &path);

        say(&format!(
            "{what}, acts that must not move a birth time, {}: {}",
            v.label,
            log.join("; ")
        ));
    }
    assert!(
        wrong.is_empty(),
        "an act moved an item's number or birth time: {}",
        wrong.join(" | ")
    );
}

/// Over two thousand lives of a file and of a folder under one name,
/// with the folder that holds them removed and made again every hundred
/// lives: how often a number is handed out a second time. Counted and
/// logged for every system.
///
/// Rule: none of the engine's yet. On APFS the birth time moves (the
/// scene above the last), and on NTFS a remade item can carry the old
/// creation time (tunnelling), so a rule there would have to stand on
/// the number alone, and can only if neither ever hands one out again.
///
/// Asserted for each system:
///
/// - macOS (APFS) and Windows (NTFS): no number is ever seen twice
///   (measured 2026-12-05: 0 of 4,021 on both).
/// - Linux (ext4, ext2): numbers come back (the count is logged: nearly
///   every time); the engine's rule already assumes so.
fn a_number_handed_out_again_over_two_thousand_lives(v: &Volume) {
    const LIVES: usize = 2000;
    let holder = v.path("holder");
    fs::create_dir(&holder).unwrap();
    let mut seen = BTreeSet::new();
    let mut again = 0;
    let mut holders = 1;
    let mut note = |m: Meta| {
        if !seen.insert(m.file_id) {
            again += 1;
        }
    };
    note(v.look(&holder));
    for life in 1..=LIVES {
        for is_folder in [false, true] {
            let path = holder.join(if is_folder { "lives" } else { "lives.txt" });
            make(&path, is_folder);
            note(v.look(&path));
            unmake(&path, is_folder);
        }
        if life % 100 == 0 {
            fs::remove_dir(&holder).unwrap();
            fs::create_dir(&holder).unwrap();
            note(v.look(&holder));
            holders += 1;
        }
    }
    let made = 2 * LIVES + holders;
    say(&format!(
        "{made} items made one after another at three names ({LIVES} files, {LIVES} folders, \
         their folder {holders} times), {}: a number seen before was handed out {again} times",
        v.label
    ));
    if cfg!(any(target_os = "macos", windows)) {
        assert_eq!(
            again, 0,
            "a number handed out before was handed out again, {again} times in {made} items; \
             APFS and NTFS were expected never to"
        );
    }
}

/// A rename, in the folder or into another, keeps the number and the
/// birth time of a file and of a folder; a copy is another item, with its
/// own number and its own birth time.
///
/// Rule: 3.4 rule 3, `Engine::find_moved` with `same_file` and
/// `Engine::same_folder` (crates/core/src/engine/scan.rs): an item found
/// at a new place under a known number with the known birth time is that
/// item, moved; a copy must never pair with its original.
fn a_rename_keeps_the_number_and_birth_time_and_a_copy_has_its_own(v: &Volume) {
    let here = v.path("here");
    let there = v.path("there");
    fs::create_dir(&here).unwrap();
    fs::create_dir(&there).unwrap();
    let file = here.join("letter.txt");
    let folder = here.join("box");
    fs::write(&file, b"dear reader").unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("inside.txt"), b"inside").unwrap();
    let the_file = v.who(&file);
    let the_folder = v.who(&folder);
    let before = v.look(&file);

    // A copy, made later by the volume's clock, as a program writes one:
    // a new file with the same bytes. (A system's own copy call may clone
    // times; the engine's rule needs only the number to be new.)
    v.clock_step();
    let copy = here.join("letter copy.txt");
    fs::write(&copy, fs::read(&file).unwrap()).unwrap();
    let the_copy = v.who(&copy);
    assert_ne!(the_copy.number, the_file.number, "a copy's number");
    if let (Some(copied), Some(original)) = (the_copy.birth, the_file.birth) {
        assert!(
            copied > original,
            "a copy made after a clock step is not born later: {copied} against {original}"
        );
    }
    let system_copy = here.join("letter system copy.txt");
    fs::copy(&file, &system_copy).unwrap();
    // On APFS this call clones the file (`fclonefileat`).
    say(&format!(
        "a copy by the system's copy call, {}: the original {the_file:?}; the copy {:?}",
        v.label,
        v.who(&system_copy)
    ));
    assert_ne!(
        v.who(&system_copy).number,
        the_file.number,
        "the number of a copy made by the system's copy call"
    );
    // Measured on APFS (2026-12-05): the clone carries the original's
    // birth time, so there a birth time alone does not tell a copy from
    // its original; the number does.
    if cfg!(target_os = "macos") {
        assert_eq!(
            v.who(&system_copy).birth,
            the_file.birth,
            "APFS: a clone was expected to carry the original's birth time"
        );
    }
    let folder_copy = here.join("box copy");
    fs::create_dir(&folder_copy).unwrap();
    assert_ne!(v.who(&folder_copy).number, the_folder.number);

    // Renames: in the folder, then into another folder.
    let renamed = here.join("note.txt");
    fs::rename(&file, &renamed).unwrap();
    assert_eq!(v.who(&renamed), the_file, "a file renamed in its folder");
    let moved = there.join("note.txt");
    fs::rename(&renamed, &moved).unwrap();
    assert_eq!(v.who(&moved), the_file, "a file moved to another folder");
    // The rename is no edit: size and modification time are the file's
    // own (`hash_only_for_what_it_was_read_from`, exec.rs, keeps a hash
    // across the engine's rename exactly when these two are unchanged).
    let after = v.look(&moved);
    assert_eq!(
        (after.size, after.mtime_ns),
        (before.size, before.mtime_ns),
        "a rename changed the size or the modification time"
    );

    let folder_renamed = here.join("case");
    fs::rename(&folder, &folder_renamed).unwrap();
    assert_eq!(v.who(&folder_renamed), the_folder, "a folder renamed");
    let folder_moved = there.join("case");
    fs::rename(&folder_renamed, &folder_moved).unwrap();
    assert_eq!(v.who(&folder_moved), the_folder, "a folder moved");
    assert_eq!(v.look(&folder_moved.join("inside.txt")).size, 6);

    // The copies are still themselves.
    assert_eq!(v.who(&copy), the_copy);
}

/// An editor's save by replacement (a new file written beside the target
/// and renamed over it) leaves another item at the name: a new number. A
/// save in place keeps the number and the birth time and shows in the
/// size or the modification time.
///
/// Rule: 3.4 rules 1 and 2 (scan.rs, the module's "Matching": "same
/// folder and name key is the same node, whatever its file id: editors
/// save by rename"); `LocalRow::same_metadata` (crates/core/src/tree.rs)
/// sees either save as a change, by the number or by the size and time;
/// `has_known_name` (scan.rs) exists because a save by replacement
/// changes a child's number, and `is_known_child` because a save in place
/// changes its size and time.
///
/// The birth time at the name after a replacement:
///
/// - Linux, macOS: the new file's own birth time (it is the item now at
///   the name), asserted.
/// - Windows: logged, not asserted. NTFS may give the next file to take
///   a name the creation time of the file that had it within the last 15
///   seconds ("tunnelling"), depending on the volume and on the calls a
///   program saves with; CI's runner gave the new file's own time. The
///   rule needs neither answer: the number at the name is another, and
///   that is asserted on every system.
fn a_save_by_replacement_gives_the_name_another_item_and_a_save_in_place_keeps_it(v: &Volume) {
    let target = v.path("report.txt");
    fs::write(&target, b"first draft").unwrap();
    let old = v.who(&target);

    // By replacement: the temporary file is made later by the volume's
    // clock, so "the new file's birth time" and "the old one's" differ
    // where there are birth times.
    v.clock_step();
    let temp = v.path("report.txt.tmp~");
    fs::write(&temp, b"second draft, saved by replacement").unwrap();
    let new = v.who(&temp);
    assert_ne!(new.number, old.number, "two files that both exist");
    fs::rename(&temp, &target).unwrap();
    let at_name = v.who(&target);
    say(&format!(
        "a save by replacement, {}: the old file {old:?}; the new file {new:?}; at the name \
         after the rename {at_name:?}{}",
        v.label,
        if at_name.birth.is_some() && at_name.birth == old.birth {
            " (the old file's birth time: tunnelled)"
        } else {
            ""
        }
    ));
    assert_eq!(
        at_name.number, new.number,
        "the name does not hold the file that was renamed onto it"
    );
    if !cfg!(windows) {
        assert_eq!(
            at_name.birth, new.birth,
            "the name does not carry the birth time of the file renamed onto it"
        );
        if let (Some(now), Some(before)) = (at_name.birth, old.birth) {
            assert!(now > before, "the new file is not born after the old one");
        }
    }
    assert_eq!(identity::read(&temp).unwrap(), None);

    // In place, a longer content: the same item, another size.
    let before = v.look(&target);
    v.clock_step();
    append(&target, b"; third draft, saved in place");
    let after = v.look(&target);
    assert_eq!(v.who(&target), at_name, "after a save in place");
    assert_ne!(after.size, before.size);
    assert!(
        after.mtime_ns > before.mtime_ns,
        "a save in place after a clock step did not move the modification time"
    );

    // In place, the same length: only the time says so.
    let before = after;
    v.clock_step();
    overwrite(&target, b"SECOND");
    let after = v.look(&target);
    assert_eq!(v.who(&target), at_name, "after a save of the same length");
    assert_eq!(after.size, before.size);
    assert!(
        after.mtime_ns > before.mtime_ns,
        "a save of the same length after a clock step did not move the modification time"
    );
}

/// An item deleted and made again under its name, at once and many
/// times. Where the volume keeps birth times, the number and the birth
/// time together are the pair the item had only while the volume's
/// clock has not stepped since the first was made; once it has, never.
/// How often the number alone comes back, the pair within one step, and
/// the old birth time under another number, is counted and logged
/// before anything is asserted.
///
/// Rule: `Engine::folder_known_here` (scan.rs): "a volume hands a freed
/// number to the next new item (ext4), so a folder deleted and made
/// again can come back with the number it had ... The identity is the
/// number and the birth time"; `same_file` and
/// `Engine::is_the_pictured_item_after_its_rename` (exec.rs) for a file;
/// docs/core-design.md, "A folder's identity", limit 6, which is this
/// answer of ext4 written down: a birth time has the grain of the
/// volume's clock, so an item made, removed and made again within one
/// step has the pair it had, and is the old item to all of them.
///
/// Asserted for each system:
///
/// - Every system with birth times: a pair that comes back after the
///   volume's clock, read just before the delete, had stepped past the
///   first item's birth time fails.
/// - Linux (ext4): the number may come back, and with it the pair
///   within one step.
/// - macOS (APFS): the number is never handed out again.
/// - Windows (NTFS): the number is never the same. Whether the remade
///   item carries the old creation time (tunnelling) is logged and not
///   asserted: it depends on the volume and the calls, and the rule
///   compares the number first.
/// - A volume without birth times: nothing to assert of a pair; the
///   count shows that the number comes back, which is why the engine has
///   its other rule there.
fn an_item_made_again_at_once_has_its_old_pair_only_within_one_clock_step(v: &Volume) {
    for (what, is_folder) in [("a file", false), ("a folder", true)] {
        let path = v.path(if is_folder { "remade" } else { "remade.txt" });
        make(&path, is_folder);
        let mut was = v.who(&path);
        // Lives that came back under the old number; with the old pair;
        // with the old pair after a clock step (the first such life is
        // kept for the message); with the old birth time under another
        // number.
        let (mut reused, mut pairs, mut tunnelled) = (0, 0, 0);
        let mut pairs_after_a_step = Vec::new();
        for life in 1..=REMAKES {
            // Whether this life has outlived a step of the clock its
            // birth time was read from.
            let stepped = was.birth.is_some_and(|born| v.clock_now() > born);
            unmake(&path, is_folder);
            make(&path, is_folder);
            let is = v.who(&path);
            if is.number == was.number {
                reused += 1;
            } else if is.birth.is_some() && is.birth == was.birth {
                tunnelled += 1;
            }
            if is == was && v.births == Births::Kept {
                pairs += 1;
                if stepped {
                    pairs_after_a_step.push(format!("life {life}: {is:?}"));
                }
            }
            was = is;
        }
        unmake(&path, is_folder);
        say(&format!(
            "{what} deleted and made again at once, {REMAKES} times, {}: the old number \
             came back {reused} times; the old number and birth time together {pairs} times, \
             {} of them after a step of the volume's clock; the old birth time under another \
             number {tunnelled} times",
            v.label,
            pairs_after_a_step.len()
        ));
        assert!(
            pairs_after_a_step.is_empty(),
            "{what} made again has the number and the birth time it had, though the volume's \
             clock had stepped since it was first made: the engine would take it for the item \
             it knew ({})",
            pairs_after_a_step.join("; ")
        );
        if cfg!(any(target_os = "macos", windows)) {
            assert_eq!(
                reused, 0,
                "{what} made again got the number it had, {reused} times in {REMAKES}; APFS \
                 and NTFS were expected never to hand one out again"
            );
        }
    }
}

/// The other half of the scene above, made certain: an item that has
/// lived through one step of the volume's clock, deleted and made again
/// at once, never has the pair it had. This is what the engine's rule
/// needs of a birth time (limit 6): an item it has known for longer
/// than a step cannot be met again as a remade one. On Linux and macOS
/// the remade item is born later. (Windows may give the old creation
/// time to the name for 15 seconds; there only the number is asserted
/// to be another.)
///
/// Rule: as above, `Engine::folder_known_here` and `same_file`.
fn an_item_that_lived_a_clock_step_is_never_the_pair_it_was_when_made_again(v: &Volume) {
    // On a volume without birth times there is no pair to hold, and its
    // clock may step once a second: once is enough to run the code.
    let lives = if v.births == Births::Kept { 40 } else { 1 };
    for is_folder in [false, true] {
        let path = v.path(if is_folder { "later" } else { "later.txt" });
        make(&path, is_folder);
        for life in 1..=lives {
            let was = v.who(&path);
            v.clock_step();
            unmake(&path, is_folder);
            make(&path, is_folder);
            let is = v.who(&path);
            if cfg!(windows) {
                assert_ne!(is.number, was.number, "life {life}");
            } else if let (Some(now), Some(before)) = (is.birth, was.birth) {
                assert!(
                    now > before,
                    "an item made again after a clock step is not born later (life {life}): \
                     {is:?} after {was:?}"
                );
            }
        }
    }
}

/// A rename that changes only the case of a name, done in two steps
/// through a temporary name beside it as the engine does it
/// (`fs::layout::beside`, crates/core/src/fs.rs), keeps the identity of a
/// file and of a folder at each step.
///
/// Rule: `Engine::is_the_pictured_item_after_its_rename`
/// (crates/core/src/engine/exec.rs): after each of the two renames the
/// item at the name must be the pictured one by number and birth time,
/// or the step is not finished and the folder is read again.
///
/// Whether the old spelling still reaches the item is asserted for each
/// system: it does on APFS and NTFS (one name to them), it does not on
/// ext4.
fn a_case_only_rename_in_two_steps_keeps_the_identity(v: &Volume) {
    let folder = v.path("letters");
    fs::create_dir(&folder).unwrap();
    for (lower, upper, is_folder) in [
        ("report.txt", "Report.txt", false),
        ("drafts", "Drafts", true),
    ] {
        let from = folder.join(lower);
        let middle = folder.join(format!(".17{}", hearth_sync_core::names::TEMP_SUFFIX));
        let to = folder.join(upper);
        if is_folder {
            fs::create_dir(&from).unwrap();
            fs::write(from.join("inside.txt"), b"inside").unwrap();
        } else {
            fs::write(&from, b"content").unwrap();
        }
        let it = v.who(&from);
        fs::rename(&from, &middle).unwrap();
        assert_eq!(v.who(&middle), it, "{lower} at the temporary name");
        assert_eq!(identity::read(&from).unwrap(), None);
        fs::rename(&middle, &to).unwrap();
        assert_eq!(v.who(&to), it, "{lower} at {upper}");
        assert_eq!(identity::read(&middle).unwrap(), None);
        if is_folder {
            assert_eq!(v.look(&to.join("inside.txt")).kind, EntryKind::File);
        }
        // The old spelling.
        let by_old_name = identity::read(&from).unwrap();
        if CASE_BLIND {
            let m = by_old_name.expect("the old spelling reaches the item on this volume");
            assert_eq!(m.file_id, it.number);
        } else {
            assert_eq!(by_old_name, None, "the old spelling is another name here");
        }
        // The folder holds one entry of that name, spelled the new way.
        let names: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.eq_ignore_ascii_case(lower))
            .collect();
        assert_eq!(names, [upper]);
    }
}

/// A file and a folder that take one name in turn are never confused: the
/// reading says what is there now, a folder has no size, and a link is a
/// link, never what it points at. Whether the number passes from the one
/// to the other is logged, not relied on.
///
/// Rule: `LocalRow::same_metadata` (crates/core/src/tree.rs: "an item of
/// another kind is never the same, whatever its number and times say: a
/// volume hands a freed number out again, to a folder as to a file");
/// `Engine::is_the_pictured_item` (exec.rs) and `is_known_child`
/// (scan.rs) match on the kind before anything else; `has_known_name`'s
/// "retype".
fn a_file_and_a_folder_under_one_name_are_never_confused(v: &Volume) {
    let name = v.path("thing");
    fs::write(&name, b"a file").unwrap();
    let as_file = v.look(&name);
    assert_eq!(as_file.kind, EntryKind::File);
    assert_eq!(as_file.size, 6);

    fs::remove_file(&name).unwrap();
    fs::create_dir(&name).unwrap();
    let as_folder = v.look(&name);
    assert_eq!(as_folder.kind, EntryKind::Folder);
    assert_eq!(as_folder.size, 0, "a folder's size is reported as 0");
    fs::write(name.join("child"), b"x").unwrap();
    assert_eq!(v.look(&name).size, 0);
    fs::remove_file(name.join("child")).unwrap();

    fs::remove_dir(&name).unwrap();
    fs::write(&name, b"a file again").unwrap();
    let again = v.look(&name);
    assert_eq!(again.kind, EntryKind::File);
    say(&format!(
        "a name retyped file, folder, file, {}: the folder {} the file's number; the second \
         file {} the folder's",
        v.label,
        if as_folder.file_id == as_file.file_id {
            "got"
        } else {
            "did not get"
        },
        if again.file_id == as_folder.file_id {
            "got"
        } else {
            "did not get"
        },
    ));

    // A file and a folder side by side: two numbers, one volume.
    let beside = v.path("thing beside");
    fs::create_dir(&beside).unwrap();
    let folder_beside = v.look(&beside);
    assert_ne!(folder_beside.file_id.id, again.file_id.id);
    assert_eq!(folder_beside.file_id.volume, again.file_id.volume);

    // Links: reported as links with their target, not followed.
    for (link, target, is_folder) in [
        ("link to folder", "thing beside", true),
        ("link to file", "thing", false),
    ] {
        let link = v.path(link);
        #[cfg(unix)]
        {
            let _ = is_folder;
            std::os::unix::fs::symlink(target, &link).unwrap();
        }
        #[cfg(windows)]
        {
            let made = if is_folder {
                std::os::windows::fs::symlink_dir(target, &link)
            } else {
                std::os::windows::fs::symlink_file(target, &link)
            };
            // ERROR_PRIVILEGE_NOT_HELD: Windows lets only an
            // administrator, or anyone in developer mode, make a link.
            if made.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
                say("NOT RUN: the look at a link: this account may not make links");
                return;
            }
            made.unwrap();
        }
        let m = v.look(&link);
        assert_eq!(m.kind, EntryKind::Symlink(String::from(target)));
        assert_ne!(m.file_id, folder_beside.file_id);
        assert_ne!(m.file_id, again.file_id);
    }
}

/// No two items that exist at once share a number, files and folders
/// alike, and all of one folder tree are on one volume; a second name
/// for one file (a hard link) is the same item under both names.
///
/// Rule: `ids::FileId` (crates/core/src/ids.rs: "two different files
/// never share one while both exist"), which the store's (volume, file
/// id) index and `Engine::find_moved` rest on; `find_moved` takes the
/// old place for empty when what stands there has another number
/// (`m.file_id != meta.file_id`), which a hard link left at the old
/// place is not.
fn no_two_items_share_a_number_while_both_exist(v: &Volume) {
    let top = v.path("many");
    fs::create_dir(&top).unwrap();
    let mut numbers = BTreeSet::new();
    let mut volumes = BTreeSet::new();
    let mut made = 0;
    for d in 0..20 {
        let dir = top.join(format!("folder {d}"));
        fs::create_dir(&dir).unwrap();
        let m = v.look(&dir);
        numbers.insert(m.file_id.id);
        volumes.insert(m.file_id.volume);
        made += 1;
        for f in 0..25 {
            let file = dir.join(format!("file {f}"));
            // Some empty, some with content: an empty file has a number
            // of its own too.
            fs::write(&file, if f % 2 == 0 { &b""[..] } else { &b"x"[..] }).unwrap();
            let m = v.look(&file);
            numbers.insert(m.file_id.id);
            volumes.insert(m.file_id.volume);
            made += 1;
        }
    }
    assert_eq!(numbers.len(), made, "two items share a number");
    assert_eq!(volumes.len(), 1, "one folder tree on more than one volume");

    let first = top.join("folder 0").join("file 1");
    let second = top.join("folder 1").join("second name");
    fs::hard_link(&first, &second).unwrap();
    assert_eq!(v.who(&second), v.who(&first), "two names of one file");
    let it = v.who(&first);
    fs::remove_file(&first).unwrap();
    assert_eq!(v.who(&second), it, "the file under its remaining name");
}

/// What the change time says. On Linux and macOS a rename moves the
/// change time of the renamed file and leaves its modification time; and
/// a save in place whose modification time is put back still shows in
/// the change time. Windows keeps a change time too, but this layer
/// reports none (0), so there such a save is invisible to the metadata
/// the scanner compares: asserted as it is, a known limit.
///
/// Rule: `LocalRow::same_metadata` (crates/core/src/tree.rs) compares
/// the change time, the one field a program cannot set, to catch the
/// second case; `Engine::is_the_pictured_item_after_its_rename` (exec.rs:
/// "the rename moved the change time, so a file is known by its number
/// and, where the volume keeps one, its birth time") drops that
/// comparison after the engine's own rename because of the first.
fn the_change_time_moves_with_a_rename_and_with_a_hidden_edit(v: &Volume) {
    let file = v.path("ledger.txt");
    fs::write(&file, b"1234567890").unwrap();
    let before = v.look(&file);

    v.clock_step();
    let renamed = v.path("ledger-2.txt");
    fs::rename(&file, &renamed).unwrap();
    let after_rename = v.look(&renamed);
    assert_eq!(after_rename.mtime_ns, before.mtime_ns);
    if cfg!(windows) {
        assert_eq!((before.ctime_ns, after_rename.ctime_ns), (0, 0));
    } else {
        assert!(
            after_rename.ctime_ns > before.ctime_ns,
            "a rename after a clock step did not move the change time"
        );
    }

    // The same length written in place, and the time put back.
    v.clock_step();
    overwrite(&renamed, b"0987654321");
    set_mtime(&renamed, after_rename.mtime_ns);
    let after_edit = v.look(&renamed);
    assert_eq!(after_edit.file_id, after_rename.file_id);
    assert_eq!(after_edit.size, after_rename.size);
    assert_eq!(
        after_edit.mtime_ns, after_rename.mtime_ns,
        "the modification time was not put back exactly"
    );
    if cfg!(windows) {
        assert_eq!(
            after_edit, after_rename,
            "Windows: with no change time read, an edit of the same length with its time put \
             back was expected to read as no change"
        );
    } else {
        assert!(
            after_edit.ctime_ns > after_rename.ctime_ns,
            "an edit with its modification time put back does not show in the change time"
        );
    }
}

/// The engine's own swap (`Fs::exchange`: `RENAME_EXCHANGE`) and its
/// rename that replaces nothing (`Fs::rename_noreplace`:
/// `RENAME_NOREPLACE`) move items whole: after a swap each name holds
/// the other item, number and birth time, and nothing else of either
/// changed. Linux only: the calls of the other two systems
/// (`renamex_np`, `ReplaceFileW`) have no layer here yet to test through.
///
/// Rule: the download's swap (crates/core/src/fs.rs: "the old file ends
/// up under the temp name, so the engine examines what it replaced");
/// `Engine::is_the_pictured_item` (exec.rs) is asked of the item at the
/// temporary name after it.
#[cfg(target_os = "linux")]
fn the_engines_swap_moves_both_items_whole(v: &Volume) {
    use rustix::fs::{CWD, RenameFlags, renameat_with};

    let target = v.path("synced.txt");
    let temp = v.path(".42.download");
    fs::write(&target, b"the person's file").unwrap();
    v.clock_step();
    fs::write(&temp, b"Hearth's newer content").unwrap();
    let (old, new) = (v.who(&target), v.who(&temp));
    let (old_meta, new_meta) = (v.look(&target), v.look(&temp));

    renameat_with(CWD, &temp, CWD, &target, RenameFlags::EXCHANGE).unwrap();
    assert_eq!(v.who(&target), new, "the target after the swap");
    assert_eq!(v.who(&temp), old, "the temporary name after the swap");
    let (at_target, at_temp) = (v.look(&target), v.look(&temp));
    assert_eq!(
        (at_target.size, at_target.mtime_ns),
        (new_meta.size, new_meta.mtime_ns)
    );
    assert_eq!(
        (at_temp.size, at_temp.mtime_ns),
        (old_meta.size, old_meta.mtime_ns)
    );

    // A rename that replaces nothing refuses a taken name and moves
    // neither item.
    let refused = renameat_with(CWD, &temp, CWD, &target, RenameFlags::NOREPLACE);
    assert_eq!(refused, Err(rustix::io::Errno::EXIST));
    assert_eq!(v.who(&target), new);
    assert_eq!(v.who(&temp), old);
    let free = v.path("free name.txt");
    renameat_with(CWD, &temp, CWD, &free, RenameFlags::NOREPLACE).unwrap();
    assert_eq!(v.who(&free), old);
}

/// The engine's rules for names on the volumes of this system, as the
/// constants give them: Linux's (ext4, btrfs, xfs), macOS's (APFS) or
/// Windows' (NTFS). On a real host the engine's rules are built from the
/// facts the set-up probe measures (`hearth_sync_fs::probe`,
/// `tests/real_disk_probe.rs`); the constants are what the tests compare
/// those with, and what the scene of names below holds the disk to.
const RULES: VolumeRules = if cfg!(target_os = "macos") {
    VolumeRules::MACOS
} else if cfg!(windows) {
    VolumeRules::WINDOWS
} else {
    VolumeRules::LINUX
};

/// How two spellings of a name differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Differ {
    /// In Unicode form only: one name in NFC, two by code points.
    Form,
    /// In the case of a letter only: both in NFC.
    Case,
}

/// The pairs of spellings the scene of names makes, each with what it
/// differs by and a word for the log.
const SPELLINGS: [(&str, &str, &str, Differ); 4] = [
    (
        "the Angstrom sign and a composed A with its ring",
        "\u{212b}ngstr\u{f6}m",
        "\u{c5}ngstr\u{f6}m",
        Differ::Form,
    ),
    (
        "NFC and NFD of one name",
        "\u{e9}t\u{e9}.txt",
        "e\u{301}te\u{301}.txt",
        Differ::Form,
    ),
    (
        "case of ASCII letters",
        "report.txt",
        "REPORT.txt",
        Differ::Case,
    ),
    (
        "case of a non-ASCII letter",
        "\u{e9}t\u{e9}.txt",
        "\u{c9}t\u{c9}.txt",
        Differ::Case,
    ),
];

/// A name's code points, for the log: `U+00E9 U+0074 ...`.
fn code_points(name: &str) -> String {
    name.chars()
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a folder holds after a first spelling is made and then a second
/// with create-new semantics: every observed value, before any judgement.
struct TwoSpellings {
    /// The second create was made (not refused as existing).
    made: bool,
    /// The names the folder lists, as stored.
    stored: Vec<String>,
    /// The content each spelling opens, if any.
    by_first: Option<String>,
    by_second: Option<String>,
    /// One file answers to both spellings.
    as_one: bool,
    /// Two files stand side by side, each under its own spelling.
    as_two: bool,
}

impl TwoSpellings {
    /// Makes `first`, then `second` with `create_new`, in a new folder
    /// `folder` of the volume, and looks.
    fn make(v: &Volume, folder: &str, first: &str, second: &str) -> TwoSpellings {
        let folder = v.path(folder);
        fs::create_dir(&folder).unwrap();
        let (a, b) = (folder.join(first), folder.join(second));
        fs::write(&a, b"first").unwrap();
        let made = match OpenOptions::new().write(true).create_new(true).open(&b) {
            Ok(mut f) => {
                f.write_all(b"second").unwrap();
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(e) => panic!("{}: making {} failed otherwise: {e}", v.label, b.display()),
        };
        let stored: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        // Which file answers to each spelling: its content and number.
        let answer = |p: &Path| {
            fs::read(p)
                .ok()
                .map(|c| (String::from_utf8_lossy(&c).into_owned(), v.look(p).file_id))
        };
        let (by_a, by_b) = (answer(&a), answer(&b));
        let first_file = by_a.as_ref().map(|x| x.1);
        let as_one = stored.len() == 1
            && by_a.as_ref().map(|x| x.0.as_str()) == Some("first")
            && by_b.as_ref().map(|x| x.1) == first_file;
        let as_two = made
            && stored.len() == 2
            && stored.iter().any(|n| n == first)
            && stored.iter().any(|n| n == second)
            && by_a.as_ref().map(|x| x.0.as_str()) == Some("first")
            && by_b.as_ref().map(|x| x.0.as_str()) == Some("second")
            && by_b.as_ref().map(|x| x.1) != first_file;
        TwoSpellings {
            made,
            stored,
            by_first: by_a.map(|x| x.0),
            by_second: by_b.map(|x| x.0),
            as_one,
            as_two,
        }
    }

    /// The observation, for the log.
    fn shown(&self) -> String {
        format!(
            "second create {}; stored {:?}; the first spelling opens {:?}, the second {:?}",
            if self.made {
                "made"
            } else {
                "refused as existing"
            },
            self.stored
                .iter()
                .map(|n| code_points(n))
                .collect::<Vec<_>>(),
            self.by_first,
            self.by_second,
        )
    }

    /// What is wrong, if the volume did not hold the pair as `one` says.
    fn against(&self, what: &str, one: bool, by: &str) -> Option<String> {
        let held = if self.as_one {
            "one"
        } else if self.as_two {
            "two"
        } else {
            "neither one nor two cleanly"
        };
        let right = if one { self.as_one } else { self.as_two };
        (!right).then(|| {
            format!(
                "{what}: {by} says {} name{}, the volume holds {held}",
                if one { "one" } else { "two" },
                if one { "" } else { "s" },
            )
        })
    }
}

/// Two spellings of one name, as the person's programs make them: can a
/// folder hold both at once? For each pair the first is made; the second
/// is made with create-new semantics (`create_new`: refused if anything
/// answers to that name); the folder is listed and each name it holds is
/// printed as stored, by code points; and each spelling is opened to see
/// which file answers. Every observed value is printed before anything is
/// judged.
///
/// Rule: the engine's `VolumeRules` for this system (`RULES`), which say
/// what the volume takes as one name: two forms of a name are one where
/// `forms_distinct` is false (APFS), two where it is true (ext4, and NTFS
/// as measured on 2026-12-05, the lead's ruling); two cases are one where
/// `case_insensitive` holds. Where the rules say one name, the second
/// create must be refused as existing (or reach the first file); where
/// they say two, both files must stand side by side, each under its own
/// spelling and answering to it. A system that answers otherwise fails
/// here: the engine's rules are wrong for it, and that is for a ruling,
/// not for this test to bend to.
fn two_spellings_of_a_name_are_what_the_engines_rules_say(v: &Volume) {
    let mut wrong = Vec::new();
    for (i, (what, first, second, differ)) in SPELLINGS.into_iter().enumerate() {
        let seen = TwoSpellings::make(v, &format!("names {i}"), first, second);
        let one_by_rules = match differ {
            Differ::Form => !RULES.forms_distinct,
            Differ::Case => RULES.case_insensitive(),
        };
        let one_for_sync = key_of_str(first, &RULES) == key_of_str(second, &RULES);
        say(&format!(
            "{}: names, {what}: first [{}], second [{}]: {}; the engine's rules: {} on the \
             volume (forms_distinct {}, case {:?}), {} for sync",
            v.label,
            code_points(first),
            code_points(second),
            seen.shown(),
            if one_by_rules {
                "one name"
            } else {
                "two names"
            },
            RULES.forms_distinct,
            RULES.case,
            if one_for_sync {
                "one name"
            } else {
                "two names"
            },
        ));
        wrong.extend(seen.against(what, one_by_rules, "the rules"));
    }
    assert!(
        wrong.is_empty(),
        "{}: the volume answers otherwise than the engine's rules for this system: {wrong:#?}",
        v.label
    );
}

/// An answer for each system: (Linux, macOS, Windows), true for one name.
type PerSystem = [bool; 3];

/// Letters whose case the systems compare otherwise than Unicode's
/// simple case folding, each pair with what the volume does and what the
/// engine's key says, per system. Order of each: (Linux, macOS, Windows),
/// true for one name.
///
/// The volume: the first nine as measured (GitHub run 47503601807,
/// 2026-12-05; the lead's ruling that each system's key follows the
/// measurement): ext4 two names for every pair; APFS one for the first
/// five (Unicode's full folding) and two for the dotless and dotted i;
/// NTFS two for all nine, on both drives. The rest are the ninth review's
/// (F1, F2, F7), expected from Unicode's full folding on APFS and from
/// Windows 7's upper-case table on NTFS (crates/core/data/
/// ntfs-upcase-windows-7.txt; the Windows runner's volume was formatted by
/// Windows Server, whose table is a later one, so its answer is the
/// measurement): the long s with a dot above two with `Ṡ` (the table
/// maps neither); the Greek letters with ypogegrammeni one with their
/// capitals (the table's one-letter mapping); `j` and `J` before one
/// combining caron one (the units upper-cased as held); the composed `ǰ`
/// and `J` with the caron two (no one-letter capital, nothing
/// normalised); the final sigma two with the sigmas (Windows 7 maps it to
/// itself); the ligature `ﬀ` two with `ff`; Deseret's two-unit letters
/// two; the combining ypogegrammeni two with the capital iota.
///
/// The engine's key: the volume's answer, but where the engine takes as
/// one two names the volume keeps apart, on purpose and on the safe side
/// (the second is listed, never synced over the first): the Kelvin sign
/// (canonically `K`, names one in NFC are one), `ǰ` beside `J` with the
/// caron (one with `j` and the caron in NFC, which is one with `J` and
/// the caron on NTFS), and the final sigma (Unicode's simple upper case
/// is `Σ`). Never two where the volume says one: the engine would place
/// both names for ever.
const LETTERS: [(&str, &str, &str, PerSystem, PerSystem); 20] = [
    (
        "the Kelvin sign",
        "K\u{212a}",
        "kk",
        [false, true, false],
        [false, true, true],
    ),
    (
        "the long s",
        "\u{17f}.txt",
        "s.txt",
        [false, true, false],
        [false, true, false],
    ),
    (
        "the sharp s and SS",
        "Stra\u{df}e",
        "STRASSE",
        [false, true, false],
        [false, true, false],
    ),
    (
        "the capital sharp s and ss",
        "\u{1e9e}.txt",
        "ss.txt",
        [false, true, false],
        [false, true, false],
    ),
    (
        "the capital and the small sharp s",
        "\u{1e9e}.txt",
        "\u{df}.txt",
        [false, true, false],
        [false, true, false],
    ),
    (
        "the dotless i and I",
        "\u{131}.txt",
        "I.txt",
        [false, false, false],
        [false, false, false],
    ),
    (
        "the dotless i and i",
        "\u{131}.txt",
        "i.txt",
        [false, false, false],
        [false, false, false],
    ),
    (
        "the dotted capital I and i",
        "\u{130}.txt",
        "i.txt",
        [false, false, false],
        [false, false, false],
    ),
    (
        "the dotted capital I and I",
        "\u{130}.txt",
        "I.txt",
        [false, false, false],
        [false, false, false],
    ),
    (
        "the long s with a dot above and S with a dot above",
        "\u{1e9b}.txt",
        "\u{1e60}.txt",
        [false, true, false],
        [false, true, false],
    ),
    (
        "the alpha with ypogegrammeni and its capital",
        "\u{1fb3}.txt",
        "\u{1fbc}.txt",
        [false, true, true],
        [false, true, true],
    ),
    (
        "the omega with ypogegrammeni and its capital",
        "\u{1ff3}.txt",
        "\u{1ffc}.txt",
        [false, true, true],
        [false, true, true],
    ),
    (
        "j and J before a combining caron",
        "j\u{30c}.txt",
        "J\u{30c}.txt",
        [false, true, true],
        [false, true, true],
    ),
    (
        "the composed j with caron and J before a combining caron",
        "\u{1f0}.txt",
        "J\u{30c}.txt",
        [false, true, false],
        [false, true, true],
    ),
    (
        "the final sigma and the sigma",
        "\u{3c2}.txt",
        "\u{3c3}.txt",
        [false, true, false],
        [false, true, true],
    ),
    (
        "the final sigma and the capital sigma",
        "\u{3c2}.txt",
        "\u{3a3}.txt",
        [false, true, false],
        [false, true, true],
    ),
    (
        "the sigma and the capital sigma",
        "\u{3c3}.txt",
        "\u{3a3}.txt",
        [false, true, true],
        [false, true, true],
    ),
    (
        "the ligature ff and ff",
        "\u{fb00}.txt",
        "ff.txt",
        [false, true, false],
        [false, true, false],
    ),
    (
        "a Deseret letter and its capital",
        "\u{10428}.txt",
        "\u{10400}.txt",
        [false, true, false],
        [false, true, false],
    ),
    (
        "the combining ypogegrammeni and the capital iota",
        "x\u{345}.txt",
        "x\u{399}.txt",
        [false, true, false],
        [false, true, false],
    ),
];

/// The letters above, made as two spellings each (`TwoSpellings`), held
/// to what the volume does on this system, and the engine's own answer
/// (its name key for this system, `key_of_str` with `RULES`) held to what
/// the table says of it: the regression of the keys on every system.
fn letters_systems_compare_otherwise_are_one_name_or_two_as_ruled(v: &Volume) {
    let column = if cfg!(target_os = "macos") {
        1
    } else if cfg!(windows) {
        2
    } else {
        0
    };
    let mut wrong = Vec::new();
    for (i, (what, first, second, volume, engine)) in LETTERS.into_iter().enumerate() {
        let seen = TwoSpellings::make(v, &format!("letters {i}"), first, second);
        let one_for_the_engine = key_of_str(first, &RULES) == key_of_str(second, &RULES);
        let word = |one: bool| if one { "one name" } else { "two names" };
        say(&format!(
            "{}: letters, {what}: first [{}], second [{}]: {}; expected: {}; the engine's key: {} \
             (expected {})",
            v.label,
            code_points(first),
            code_points(second),
            seen.shown(),
            word(volume[column]),
            word(one_for_the_engine),
            word(engine[column]),
        ));
        wrong.extend(seen.against(what, volume[column], "the expectation"));
        if one_for_the_engine != engine[column] {
            wrong.push(format!(
                "{what}: the engine's key says {}, expected {}",
                word(one_for_the_engine),
                word(engine[column]),
            ));
        }
        // Whatever was expected: the key never keeps apart what the
        // volume holds as one.
        if seen.as_one && !one_for_the_engine {
            wrong.push(format!(
                "{what}: the volume holds one name, the engine's key two (it would loop)"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{}: the volume or the engine's key answers otherwise than expected: {wrong:#?}",
        v.label
    );
}

/// Each scene as a test on the volume of the build directory, which
/// keeps birth times; on Linux, as a second test on the volume without
/// them that `HEARTH_FS_NOBIRTH_DIR` names; on Windows, as a second test
/// on the system drive.
macro_rules! on_real_disks {
    ($($(#[$attr:meta])* $scene:ident,)*) => {
        mod with_birth_times {
            $(
                $(#[$attr])*
                #[test]
                fn $scene() {
                    super::$scene(&super::Volume::of_the_build());
                }
            )*
        }

        #[cfg(windows)]
        mod on_the_system_drive {
            $(
                $(#[$attr])*
                #[test]
                fn $scene() {
                    if let Some(v) = super::Volume::on_the_system_drive(stringify!($scene)) {
                        super::$scene(&v);
                    }
                }
            )*
        }

        // Ignored unless asked for: a run without a volume that keeps
        // no birth times reports them as ignored, not as passed.
        #[cfg(target_os = "linux")]
        mod without_birth_times {
            $(
                $(#[$attr])*
                #[test]
                #[ignore = "needs HEARTH_FS_NOBIRTH_DIR, a folder on a volume without birth times; run with -- --ignored"]
                fn $scene() {
                    super::$scene(&super::Volume::without_birth_times(stringify!($scene)));
                }
            )*
        }
    };
}

on_real_disks! {
    a_birth_time_is_reported_only_where_the_volume_keeps_one,
    an_items_number_and_birth_time_never_change_while_it_lives,
    a_modification_time_set_back_and_the_birth_time,
    a_birth_time_moves_by_no_other_act,
    a_number_handed_out_again_over_two_thousand_lives,
    a_rename_keeps_the_number_and_birth_time_and_a_copy_has_its_own,
    a_save_by_replacement_gives_the_name_another_item_and_a_save_in_place_keeps_it,
    an_item_made_again_at_once_has_its_old_pair_only_within_one_clock_step,
    an_item_that_lived_a_clock_step_is_never_the_pair_it_was_when_made_again,
    a_case_only_rename_in_two_steps_keeps_the_identity,
    a_file_and_a_folder_under_one_name_are_never_confused,
    no_two_items_share_a_number_while_both_exist,
    the_change_time_moves_with_a_rename_and_with_a_hidden_edit,
    two_spellings_of_a_name_are_what_the_engines_rules_say,
    letters_systems_compare_otherwise_are_one_name_or_two_as_ruled,
    #[cfg(target_os = "linux")]
    the_engines_swap_moves_both_items_whole,
}
