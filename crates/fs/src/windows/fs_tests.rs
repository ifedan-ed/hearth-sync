//! Tests of `WindowsFs` on a real NTFS folder (the GitHub Windows
//! runner's): each call, the root guard, the refusals that keep the engine
//! inside the root and its names reachable by every Windows program, long
//! paths, files in use, and the repair of a swap at the first call.
//!
//! These tests call the disk's two moving calls themselves: they are the
//! calls under test (clippy.toml forbids them in the engine outside its
//! looks, not in the layer that implements them).
#![allow(clippy::disallowed_methods)]

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::process::Command;

use hearth_sync_core::fs::{EntryKind, Fs, FsError};
use hearth_sync_core::names::{LocalName, LocalPath};

use super::WindowsFs;
use super::names;

fn p(parts: &[&str]) -> LocalPath {
    LocalPath::from_strs(parts)
}

/// A scratch folder holding the root `root` and, beside it, `outside`.
fn scratch() -> (tempfile::TempDir, WindowsFs) {
    let dir = tempfile::tempdir().expect("a scratch folder");
    std::fs::create_dir(dir.path().join("root")).unwrap();
    std::fs::create_dir(dir.path().join("outside")).unwrap();
    let fs = WindowsFs::new(&dir.path().join("root")).unwrap();
    (dir, fs)
}

fn write(fs: &mut WindowsFs, path: &LocalPath, bytes: &[u8]) {
    fs.create(path).unwrap();
    fs.write_at(path, 0, bytes).unwrap();
}

/// Runs a command of the system and asserts it worked.
fn run(cmd: &str, args: &[&str]) {
    let out = Command::new(cmd).args(args).output().unwrap();
    assert!(out.status.success(), "{cmd} {args:?}: {out:?}");
}

#[test]
fn a_relative_root_is_refused() {
    assert!(WindowsFs::new(Path::new("relative\\root")).is_err());
}

#[test]
fn files_are_made_written_read_and_listed() {
    let (_d, mut fs) = scratch();
    fs.mkdir(&p(&["docs"])).unwrap();
    write(&mut fs, &p(&["docs", "a.txt"]), b"hello world");
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 6, 100).unwrap(), b"world");
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 0, 5).unwrap(), b"hello");
    assert_eq!(fs.read(&p(&["docs", "a.txt"]), 50, 5).unwrap(), b"");
    let list = fs.list_dir(&p(&["docs"])).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name.0, b"a.txt");
    assert_eq!(list[0].meta.kind, EntryKind::File);
    assert_eq!(list[0].meta.size, 11);
    let st = fs.stat(&p(&["docs", "a.txt"])).unwrap().unwrap();
    assert_eq!(st, list[0].meta, "a listing and a look say the same");
    assert!(st.birth_ns.is_some());
    fs.truncate(&p(&["docs", "a.txt"]), 5).unwrap();
    assert_eq!(fs.stat(&p(&["docs", "a.txt"])).unwrap().unwrap().size, 5);
    fs.sync_file(&p(&["docs", "a.txt"])).unwrap();
    fs.sync_dir(&p(&["docs"])).unwrap();
    fs.sync_dir(&p(&[])).unwrap();
    assert!(fs.stat(&p(&["docs", "missing"])).unwrap().is_none());
    assert!(fs.stat(&p(&["docs", "a.txt", "below"])).unwrap().is_none());
    assert_eq!(fs.list_dir(&p(&["nope"])), Err(FsError::NotFound));
    assert_eq!(fs.create(&p(&["docs", "a.txt"])), Err(FsError::Exists));
    assert_eq!(fs.mkdir(&p(&["docs"])), Err(FsError::Exists));
}

#[test]
fn names_are_compared_as_ntfs_compares_them_and_kept_as_given() {
    let (_d, mut fs) = scratch();
    write(&mut fs, &p(&["Report.TXT"]), b"x");
    assert_eq!(fs.create(&p(&["report.txt"])), Err(FsError::Exists));
    assert!(fs.stat(&p(&["REPORT.txt"])).unwrap().is_some());
    let list = fs.list_dir(&p(&[])).unwrap();
    assert_eq!(list[0].name.0, b"Report.TXT", "the case is kept as given");
    write(&mut fs, &p(&["other"]), b"y");
    assert_eq!(
        fs.rename_noreplace(&p(&["other"]), &p(&["REPORT.txt"])),
        Err(FsError::Exists)
    );
    // Two Unicode forms are two names on NTFS (the probe's fact).
    write(&mut fs, &p(&["caf\u{e9}"]), b"composed");
    write(&mut fs, &p(&["cafe\u{301}"]), b"decomposed");
    assert_eq!(fs.list_dir(&p(&[])).unwrap().len(), 4);
}

#[test]
fn rename_never_replaces_and_exchange_keeps_both() {
    let (_d, mut fs) = scratch();
    fs.mkdir(&p(&[".hearthsync"])).unwrap();
    fs.mkdir(&p(&[".hearthsync", "tmp"])).unwrap();
    write(&mut fs, &p(&["a"]), b"A");
    write(&mut fs, &p(&["b"]), b"B");
    assert_eq!(
        fs.rename_noreplace(&p(&["a"]), &p(&["b"])),
        Err(FsError::Exists)
    );
    fs.rename_noreplace(&p(&["a"]), &p(&[".hearthsync", "tmp", "7"]))
        .unwrap();
    let ia = fs
        .stat(&p(&[".hearthsync", "tmp", "7"]))
        .unwrap()
        .unwrap()
        .file_id;
    let ib = fs.stat(&p(&["b"])).unwrap().unwrap().file_id;
    fs.exchange(&p(&[".hearthsync", "tmp", "7"]), &p(&["b"]))
        .unwrap();
    assert_eq!(fs.read(&p(&["b"]), 0, 9).unwrap(), b"A");
    assert_eq!(
        fs.read(&p(&[".hearthsync", "tmp", "7"]), 0, 9).unwrap(),
        b"B"
    );
    assert_eq!(fs.stat(&p(&["b"])).unwrap().unwrap().file_id, ia);
    assert_eq!(
        fs.stat(&p(&[".hearthsync", "tmp", "7"]))
            .unwrap()
            .unwrap()
            .file_id,
        ib
    );
    // The swap's first file must be in the engine's temporary folder.
    write(&mut fs, &p(&["c"]), b"C");
    assert!(matches!(
        fs.exchange(&p(&["c"]), &p(&["b"])),
        Err(FsError::Io(_))
    ));
    // A folder moves too, and never into itself.
    fs.mkdir(&p(&["d"])).unwrap();
    fs.rename_noreplace(&p(&["d"]), &p(&["e"])).unwrap();
    assert!(fs.stat(&p(&["e"])).unwrap().is_some());
    assert!(fs.rename_noreplace(&p(&["e"]), &p(&["e", "f"])).is_err());
}

#[test]
fn the_modification_time_is_set_to_the_volumes_grain() {
    let (_d, mut fs) = scratch();
    write(&mut fs, &p(&["t"]), b"x");
    fs.set_meta(&p(&["t"]), 1_700_000_001_987_654_321, true)
        .unwrap();
    let m = fs.stat(&p(&["t"])).unwrap().unwrap();
    assert_eq!(m.mtime_ns, 1_700_000_001_987_654_300, "100 ns steps");
    assert!(!m.exec, "Windows keeps no execute bit");
    // A time before 1970.
    fs.set_meta(&p(&["t"]), -1_000_000_000, false).unwrap();
    assert_eq!(
        fs.stat(&p(&["t"])).unwrap().unwrap().mtime_ns,
        -1_000_000_000
    );
}

#[test]
fn links_and_junctions_are_reported_and_never_followed() {
    let (d, mut fs) = scratch();
    std::fs::write(d.path().join("outside").join("secret"), b"s").unwrap();
    let root = d.path().join("root");
    // A junction (no privilege needed) and a symbolic link to a folder
    // outside the root (the runner's account may make one).
    run(
        "cmd",
        &[
            "/c",
            "mklink",
            "/J",
            root.join("junction").to_str().unwrap(),
            d.path().join("outside").to_str().unwrap(),
        ],
    );
    let list = fs.list_dir(&p(&[])).unwrap();
    let j = list.iter().find(|e| e.name.0 == b"junction").unwrap();
    assert_eq!(j.meta.kind, EntryKind::Placeholder);
    assert!(fs.stat(&p(&["junction", "secret"])).unwrap().is_none());
    assert_eq!(fs.list_dir(&p(&["junction"])), Err(FsError::NotAFolder));
    assert!(fs.read(&p(&["junction", "secret"]), 0, 1).is_err());
    assert!(fs.create(&p(&["junction", "new"])).is_err());
    if std::os::windows::fs::symlink_dir(d.path().join("outside"), root.join("link")).is_ok() {
        let m = fs.stat(&p(&["link"])).unwrap().unwrap();
        assert!(matches!(m.kind, EntryKind::Symlink(_)), "{:?}", m.kind);
        assert_eq!(fs.list_dir(&p(&["link"])), Err(FsError::NotAFolder));
    } else {
        println!("no right to make a symbolic link here: that scene is not run");
    }
    // The junction itself is never removed as a folder of the engine's.
    assert_eq!(
        fs.remove_empty_dir(&p(&["junction"])),
        Err(FsError::NotAFolder)
    );
    assert!(d.path().join("outside").join("secret").exists());
}

#[test]
fn another_folder_at_the_roots_path_is_not_the_root() {
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    assert!(fs.stat(&p(&[])).unwrap().is_some());
    let v = fs.volume().unwrap();
    // Moved away: nothing at the path, then another folder there.
    std::fs::rename(&root, d.path().join("moved")).unwrap();
    assert_eq!(fs.stat(&p(&[])), Err(FsError::RootUnavailable));
    std::fs::create_dir(&root).unwrap();
    assert_eq!(fs.stat(&p(&[])), Err(FsError::RootUnavailable));
    assert_eq!(fs.list_dir(&p(&[])), Err(FsError::RootUnavailable));
    // The root moved back is the root again.
    std::fs::remove_dir(&root).unwrap();
    std::fs::rename(d.path().join("moved"), &root).unwrap();
    assert!(fs.stat(&p(&[])).unwrap().is_some());
    // Only `look_again` takes another folder.
    std::fs::rename(&root, d.path().join("moved")).unwrap();
    std::fs::create_dir(&root).unwrap();
    assert_eq!(fs.stat(&p(&[])), Err(FsError::RootUnavailable));
    fs.look_again();
    assert!(fs.stat(&p(&[])).unwrap().is_some());
    assert_eq!(fs.volume().unwrap(), v, "the same volume");
}

#[test]
fn a_root_that_was_removed_is_gone() {
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    assert!(fs.stat(&p(&[])).unwrap().is_some());
    std::fs::remove_dir(&root).unwrap();
    assert_eq!(fs.stat(&p(&[])), Err(FsError::RootUnavailable));
}

#[test]
fn the_marker_is_written_read_and_hidden() {
    let (d, mut fs) = scratch();
    assert_eq!(fs.read_marker().unwrap(), None);
    fs.write_marker("first").unwrap();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("first"));
    fs.write_marker("second").unwrap();
    assert_eq!(fs.read_marker().unwrap().as_deref(), Some("second"));
    let attrs = std::os::windows::fs::MetadataExt::file_attributes(
        &std::fs::metadata(d.path().join("root").join(".hearthsync")).unwrap(),
    );
    assert_ne!(attrs & 0x2, 0, "the engine's folder is hidden");
}

/// The item at `path` opened as another program opens it to turn it into a
/// placeholder.
fn to_convert(path: &Path) -> std::fs::File {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .unwrap()
}

/// Turns the file or folder at `path` into a reparse point where it stands,
/// with a tag of no known program (as deduplication and cloud drives do with
/// theirs), or back.
pub(super) fn set_tag(path: &Path, on: bool) {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{FSCTL_DELETE_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
    let f = to_convert(path);
    // A tag of its own (0x1000_0000: a folder that holds something may
    // have it), no data, and the identity such a tag needs.
    let mut buf = Vec::new();
    buf.extend_from_slice(&0x1000_0F0Fu32.to_le_bytes());
    buf.extend_from_slice(&[0u8; 4]);
    buf.extend_from_slice(b"hearth-sync-test");
    let code = if on {
        FSCTL_SET_REPARSE_POINT
    } else {
        FSCTL_DELETE_REPARSE_POINT
    };
    let mut n = 0u32;
    // SAFETY: the file is open; the input is ours and its length is passed;
    // no output is asked and the call is not overlapped.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            code,
            buf.as_ptr().cast(),
            u32::try_from(buf.len()).unwrap(),
            std::ptr::null_mut(),
            0,
            &raw mut n,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(ok, 0, "{path:?}: {}", std::io::Error::last_os_error());
}

/// An item turned into a placeholder where it stands is the same item under
/// the same identity, told as a placeholder in a look and in a listing,
/// never read, written, entered or replaced; and itself again afterwards.
#[test]
fn an_item_turned_into_a_placeholder_where_it_stands_is_told_so() {
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    fs.write_marker("m").unwrap();
    fs.mkdir(&p(&["docs"])).unwrap();
    write(&mut fs, &p(&["docs", "in.txt"]), b"inside");
    write(&mut fs, &p(&["a.txt"]), b"whole");
    let file = fs.stat(&p(&["a.txt"])).unwrap().unwrap();
    let folder = fs.stat(&p(&["docs"])).unwrap().unwrap();
    for name in ["a.txt", "docs"] {
        set_tag(&root.join(name), true);
    }
    for (name, was) in [("a.txt", &file), ("docs", &folder)] {
        let m = fs.stat(&p(&[name])).unwrap().expect("it stands there");
        assert_eq!(m.kind, EntryKind::Placeholder, "{name}");
        assert_eq!((m.file_id, m.birth_ns), (was.file_id, was.birth_ns));
        let list = fs.list_dir(&p(&[])).unwrap();
        let e = list.iter().find(|e| e.name.0 == name.as_bytes()).unwrap();
        assert_eq!(e.meta, m, "{name}");
    }
    assert!(fs.read(&p(&["a.txt"]), 0, 10).is_err());
    assert!(fs.write_at(&p(&["a.txt"]), 0, b"x").is_err());
    assert_eq!(fs.list_dir(&p(&["docs"])), Err(FsError::NotAFolder));
    assert_eq!(fs.stat(&p(&["docs", "in.txt"])), Ok(None));
    let temp = p(&[".hearthsync", "tmp", "1.hearthtmp"]);
    fs.mkdir(&p(&[".hearthsync", "tmp"])).unwrap();
    write(&mut fs, &temp, b"newer");
    assert!(fs.exchange(&temp, &p(&["a.txt"])).is_err());
    for name in ["a.txt", "docs"] {
        set_tag(&root.join(name), false);
    }
    assert_eq!(fs.stat(&p(&["a.txt"])).unwrap().unwrap(), file);
    assert_eq!(fs.read(&p(&["a.txt"]), 0, 10).unwrap(), b"whole");
    assert_eq!(fs.read(&p(&["docs", "in.txt"]), 0, 10).unwrap(), b"inside");
}

/// A cloud drive's own placeholders, made by the calls OneDrive makes.
///
/// Windows shows them to this program as ordinary files (its "disguise"
/// mode, 1, the one a program gets that asks for none), of the same
/// identity, size and time; to one that asks to see them (2) as reparse
/// points, which are `Placeholder`. In neither does one with no content on
/// the disk read as an empty file, and the swap moves nothing it cannot.
#[test]
fn a_cloud_drives_placeholder_is_the_file_it_was_and_never_reads_as_empty() {
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Wdk::Storage::FileSystem::{
        RtlQueryProcessPlaceholderCompatibilityMode, RtlSetThreadPlaceholderCompatibilityMode,
    };
    use windows_sys::Win32::Storage::CloudFilters as cf;
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    let bytes = vec![7u8; 64 * 1024];
    write(&mut fs, &p(&["kept.txt"]), &bytes);
    write(&mut fs, &p(&["gone.txt"]), &bytes);
    fs.write_marker("m").unwrap();
    fs.mkdir(&p(&[".hearthsync", "tmp"])).unwrap();
    let temp = p(&[".hearthsync", "tmp", "1.hearthtmp"]);
    write(&mut fs, &temp, b"newer");
    let stat = |fs: &mut WindowsFs, name: &str| fs.stat(&p(&[name])).unwrap().unwrap();
    let before = ["kept.txt", "gone.txt"].map(|n| (n, stat(&mut fs, n)));
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    let name: Vec<u16> = "hearth-sync-test\0".encode_utf16().collect();
    let registration = cf::CF_SYNC_REGISTRATION {
        StructSize: u32::try_from(size_of::<cf::CF_SYNC_REGISTRATION>()).unwrap(),
        ProviderName: name.as_ptr(),
        ProviderVersion: name.as_ptr(),
        ..Default::default()
    };
    let policies = cf::CF_SYNC_POLICIES {
        StructSize: u32::try_from(size_of::<cf::CF_SYNC_POLICIES>()).unwrap(),
        Hydration: cf::CF_HYDRATION_POLICY {
            Primary: cf::CF_HYDRATION_POLICY_FULL,
            Modifier: cf::CF_HYDRATION_POLICY_MODIFIER_NONE,
        },
        Population: cf::CF_POPULATION_POLICY {
            Primary: cf::CF_POPULATION_POLICY_ALWAYS_FULL,
            Modifier: cf::CF_POPULATION_POLICY_MODIFIER_NONE,
        },
        ..Default::default()
    };
    // SAFETY: both records and the names they point to live for the call.
    let hr = unsafe {
        cf::CfRegisterSyncRoot(
            wide.as_ptr(),
            &raw const registration,
            &raw const policies,
            cf::CF_REGISTER_FLAG_NONE,
        )
    };
    assert!(hr >= 0, "CfRegisterSyncRoot: 0x{hr:08X}");
    let convert = |file: &str, flags: i32| {
        let f = to_convert(&root.join(file));
        // SAFETY: the file is open, its identity is 4 live bytes, no change
        // number and no overlapped record are asked for.
        unsafe {
            cf::CfConvertToPlaceholder(
                f.as_raw_handle(),
                b"test".as_ptr().cast(),
                4,
                flags,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        }
    };
    let kept = convert("kept.txt", cf::CF_CONVERT_FLAG_MARK_IN_SYNC);
    let gone = convert(
        "gone.txt",
        cf::CF_CONVERT_FLAG_MARK_IN_SYNC | cf::CF_CONVERT_FLAG_DEHYDRATE,
    );
    assert!(kept >= 0 && gone >= 0, "0x{kept:08X} 0x{gone:08X}");
    // SAFETY: no argument; the mode of this process is read.
    let own = unsafe { RtlQueryProcessPlaceholderCompatibilityMode() };
    assert_eq!(own, 1, "the mode Windows gives this program");
    for (name, was) in &before {
        assert_eq!(&stat(&mut fs, name), was, "{name} looks as it did");
    }
    assert_eq!(fs.read(&p(&["kept.txt"]), 0, 1 << 20).unwrap(), bytes);
    let read = fs.read(&p(&["gone.txt"]), 0, 1 << 20);
    println!("read with no content here: {:?}", read.as_ref().map(Vec::len));
    assert!(read.is_err(), "nothing was there to read");
    let swapped = fs.exchange(&temp, &p(&["kept.txt"]));
    println!("a swap with a cloud drive's file: {swapped:?}");
    let now = fs.read(&p(&["kept.txt"]), 0, 1 << 20).unwrap();
    match swapped {
        Ok(()) => assert_eq!(now, b"newer"),
        Err(_) => {
            assert_eq!(now, bytes, "nothing moved");
            assert_eq!(fs.read(&temp, 0, 10).unwrap(), b"newer");
        }
    }
    // SAFETY: a mode of this thread alone, put back below.
    unsafe { RtlSetThreadPlaceholderCompatibilityMode(2) };
    let exposed = stat(&mut fs, "gone.txt");
    // SAFETY: as above.
    unsafe { RtlSetThreadPlaceholderCompatibilityMode(own) };
    // SAFETY: the path is zero-ended and lives for the call.
    unsafe { cf::CfUnregisterSyncRoot(wide.as_ptr()) };
    let was = &before[1].1;
    assert_eq!(exposed.kind, EntryKind::Placeholder);
    assert_eq!((exposed.file_id, exposed.birth_ns), (was.file_id, was.birth_ns));
}

/// Windows' ordinary "Modify" right on a folder is enough to sync in it: it
/// gives the deletion of each item, not the folder's "delete child".
#[test]
fn a_folder_with_the_modify_right_may_be_written_in() {
    let (d, mut fs) = scratch();
    fs.mkdir(&p(&["shared"])).unwrap();
    let shared = d.path().join("root").join("shared");
    let user = std::env::var("USERNAME").unwrap();
    run(
        "icacls",
        &[
            shared.to_str().unwrap(),
            "/inheritance:r",
            "/grant:r",
            &format!("{user}:(OI)(CI)M"),
        ],
    );
    assert!(fs.may_write_in(&p(&["shared"])).unwrap());
    write(&mut fs, &p(&["shared", "a"]), b"a");
    fs.rename_noreplace(&p(&["shared", "a"]), &p(&["shared", "b"]))
        .unwrap();
}

#[test]
fn may_write_in_reads_the_folders_rights_and_writes_nothing() {
    let (d, mut fs) = scratch();
    fs.mkdir(&p(&["open"])).unwrap();
    fs.mkdir(&p(&["closed"])).unwrap();
    assert!(fs.may_write_in(&p(&["open"])).unwrap());
    let closed = d.path().join("root").join("closed");
    let user = std::env::var("USERNAME").unwrap();
    run(
        "icacls",
        &[
            closed.to_str().unwrap(),
            "/deny",
            &format!("{user}:(WD,AD,DC)"),
        ],
    );
    assert!(!fs.may_write_in(&p(&["closed"])).unwrap());
    assert!(
        fs.list_dir(&p(&["closed"])).unwrap().is_empty(),
        "nothing written"
    );
    assert_eq!(
        fs.create(&p(&["closed", "x"])),
        Err(FsError::PermissionDenied)
    );
    run("icacls", &[closed.to_str().unwrap(), "/remove:d", &user]);
}

#[test]
fn removals_keep_to_their_places() {
    let (_d, mut fs) = scratch();
    write(&mut fs, &p(&["person.txt"]), b"x");
    assert!(matches!(
        fs.remove_temp(&p(&["person.txt"])),
        Err(FsError::Io(_))
    ));
    assert!(fs.stat(&p(&["person.txt"])).unwrap().is_some());
    write(&mut fs, &p(&["x.hearthtmp"]), b"t");
    fs.remove_temp(&p(&["x.hearthtmp"])).unwrap();
    fs.mkdir(&p(&["full"])).unwrap();
    write(&mut fs, &p(&["full", "f"]), b"f");
    assert_eq!(fs.remove_empty_dir(&p(&["full"])), Err(FsError::NotEmpty));
    fs.mkdir(&p(&["d.hearthtmp"])).unwrap();
    write(&mut fs, &p(&["d.hearthtmp", "in"]), b"i");
    assert_eq!(fs.remove_temp(&p(&["d.hearthtmp"])), Err(FsError::NotEmpty));
    assert_eq!(
        fs.remove_empty_dir(&p(&["person.txt"])),
        Err(FsError::NotAFolder)
    );
}

#[test]
fn names_win32_cannot_reach_are_never_made_and_other_names_round_trip() {
    let (d, mut fs) = scratch();
    for bad in ["CON", "nul.txt", "trailing.", "trailing ", "a:b", "a?b"] {
        assert_eq!(
            fs.create(&p(&[bad])),
            Err(FsError::NameNotHoldable),
            "{bad}"
        );
        assert_eq!(fs.mkdir(&p(&[bad])), Err(FsError::NameNotHoldable), "{bad}");
    }
    write(&mut fs, &p(&["x"]), b"x");
    assert_eq!(
        fs.rename_noreplace(&p(&["x"]), &p(&["COM1"])),
        Err(FsError::NameNotHoldable)
    );
    // A name another program made that is not valid Unicode (a lone
    // surrogate) is listed and reached as it is.
    let odd = OsString::from_wide(&[0x61, 0xD800, 0x62]);
    std::fs::write(d.path().join("root").join(&odd), b"odd").unwrap();
    let list = fs.list_dir(&p(&[])).unwrap();
    let e = list
        .iter()
        .find(|e| names::to_wide(&e.name).unwrap() == [0x61, 0xD800, 0x62])
        .unwrap();
    let path = LocalPath(vec![e.name.clone()]);
    assert_eq!(fs.read(&path, 0, 9).unwrap(), b"odd");
    // Not one name: refused.
    assert_eq!(
        fs.stat(&LocalPath(vec![LocalName(b"a\\b".to_vec())])),
        Err(FsError::NameNotHoldable)
    );
}

#[test]
fn a_path_longer_than_win32s_limits_is_reached() {
    // Folders of 120 units each, as deep as the volume lets a path go:
    // far beyond Win32's 260 units, since every call names one entry
    // relative to its folder. Where the system's own limit of a whole
    // path ends it (32,767 units, which the system and its filters keep
    // for an open file's full name), the name is refused as one the
    // volume cannot hold, which the engine lists, never anything else.
    let (_d, mut fs) = scratch();
    let name = "d".repeat(120);
    let mut parts: Vec<&str> = Vec::new();
    let mut refused = None;
    for depth in 1..=300 {
        parts.push(&name);
        if let Err(e) = fs.mkdir(&p(&parts)) {
            refused = Some((depth, e));
            parts.pop();
            break;
        }
    }
    println!(
        "folders made: {}, {} units below the root; then {refused:?}",
        parts.len(),
        parts.len() * 121
    );
    assert!(parts.len() >= 200, "beyond 24,000 units");
    if let Some((_, e)) = refused {
        assert_eq!(e, FsError::NameNotHoldable);
    }
    parts.push("deep.txt");
    if fs.create(&p(&parts)).is_ok() {
        fs.write_at(&p(&parts), 0, b"deep").unwrap();
        assert_eq!(fs.read(&p(&parts), 0, 9).unwrap(), b"deep");
        assert!(fs.stat(&p(&parts)).unwrap().is_some());
        parts.pop();
        assert_eq!(fs.list_dir(&p(&parts)).unwrap().len(), 1);
    }
}

#[test]
fn a_file_in_use_is_reported_in_use() {
    let (d, mut fs) = scratch();
    write(&mut fs, &p(&["held"]), b"held");
    let path = d.path().join("root").join("held");
    // Opened by another program sharing nothing.
    let held = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert_eq!(fs.read(&p(&["held"]), 0, 4), Err(FsError::InUse));
    assert_eq!(fs.write_at(&p(&["held"]), 0, b"x"), Err(FsError::InUse));
    // Its metadata is still read (asking only for attributes).
    assert!(fs.stat(&p(&["held"])).unwrap().is_some());
    drop(held);
    // A byte-range lock held by another program.
    let locker = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    locker.try_lock().unwrap();
    assert_eq!(fs.read(&p(&["held"]), 0, 4), Err(FsError::InUse));
    locker.unlock().unwrap();
    assert_eq!(fs.read(&p(&["held"]), 0, 4).unwrap(), b"held");
}

/// A folder whose file a program has open cannot be renamed on Windows,
/// whatever that program shares: in use, and nothing moved. Where the
/// folder it would go to may not be written, the refusal is a right's.
#[test]
fn a_folder_with_a_file_open_in_it_is_in_use() {
    let (d, mut fs) = scratch();
    for dir in [&["top"][..], &["top", "sub"], &["closed"]] {
        fs.mkdir(&p(dir)).unwrap();
    }
    write(&mut fs, &p(&["top", "sub", "open"]), b"open");
    let root = d.path().join("root");
    let held = std::fs::File::open(root.join(r"top\sub\open")).unwrap();
    assert_eq!(
        fs.rename_noreplace(&p(&["top"]), &p(&["moved"])),
        Err(FsError::InUse)
    );
    assert!(fs.stat(&p(&["top", "sub", "open"])).unwrap().is_some());
    assert_eq!(fs.stat(&p(&["moved"])).unwrap(), None);
    drop(held);
    // `S-1-1-0`: everyone, whatever the system's language.
    let closed = root.join("closed");
    let closed = closed.to_str().unwrap();
    run("icacls", &[closed, "/deny", "*S-1-1-0:(WD,AD)"]);
    assert_eq!(
        fs.rename_noreplace(&p(&["top"]), &p(&["closed", "moved"])),
        Err(FsError::PermissionDenied)
    );
    run("icacls", &[closed, "/remove:d", "*S-1-1-0"]);
    fs.rename_noreplace(&p(&["top"]), &p(&["closed", "moved"]))
        .unwrap();
}

#[test]
fn hidden_and_system_files_are_listed_as_any_file() {
    let (d, mut fs) = scratch();
    let f = d.path().join("root").join("h");
    std::fs::write(&f, b"h").unwrap();
    run("attrib", &["+h", "+s", f.to_str().unwrap()]);
    let list = fs.list_dir(&p(&[])).unwrap();
    assert_eq!(list[0].meta.kind, EntryKind::File);
    assert_eq!(fs.read(&p(&["h"]), 0, 1).unwrap(), b"h");
}

#[test]
fn free_space_is_what_the_volume_reports() {
    let (_d, mut fs) = scratch();
    assert!(fs.free_space().unwrap() > 0);
}

#[test]
fn a_half_made_swap_is_repaired_before_the_first_call() {
    let (d, mut fs) = scratch();
    let tmp = d.path().join("root").join(".hearthsync").join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    // A process died after step 1: the download only under its swap name.
    std::fs::write(tmp.join("9.swapping"), b"download").unwrap();
    let list = fs.list_dir(&p(&[".hearthsync", "tmp"])).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name.0, b"9");
    assert_eq!(
        fs.read(&p(&[".hearthsync", "tmp", "9"]), 0, 99).unwrap(),
        b"download"
    );
}

#[test]
fn finding_2_a_repair_that_fails_at_the_first_call_is_tried_again_at_the_next() {
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    let tmp = root.join(".hearthsync").join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    // A process died after step 2: the person's file `b` also named 9,
    // the download under its swap name.
    std::fs::write(root.join("b"), b"O").unwrap();
    std::fs::hard_link(root.join("b"), tmp.join("9")).unwrap();
    std::fs::write(tmp.join("9.swapping"), b"N").unwrap();
    // A scanner holds the link without sharing deletion: the repair
    // cannot remove it now.
    let scanner = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(tmp.join("9"))
        .unwrap();
    assert!(fs.stat(&p(&["b"])).is_err(), "the repair could not finish");
    drop(scanner);
    // The next call repairs, before anything else.
    assert!(fs.stat(&p(&["b"])).unwrap().is_some());
    assert_eq!(
        fs.read(&p(&[".hearthsync", "tmp", "9"]), 0, 9).unwrap(),
        b"N"
    );
    assert_eq!(std::fs::read(root.join("b")).unwrap(), b"O");
    assert!(!tmp.join("9.swapping").exists());
}

/// The text form of an item's owner and access list.
fn sddl(path: &Path) -> String {
    let f = OpenOptions::new()
        .access_mode(0x0002_0000) // READ_CONTROL
        .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
        .open(path)
        .unwrap();
    super::nt::sddl_of(&std::os::windows::io::OwnedHandle::from(f))
}

#[test]
fn finding_5_a_download_takes_the_permissions_of_the_folder_it_lands_in() {
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    fs.mkdir(&p(&[".hearthsync"])).unwrap();
    fs.mkdir(&p(&[".hearthsync", "tmp"])).unwrap();
    fs.mkdir(&p(&["narrow"])).unwrap();
    // The person narrows the folder: inheritance cut, the user alone.
    let user = std::env::var("USERNAME").unwrap();
    run(
        "icacls",
        &[
            root.join("narrow").to_str().unwrap(),
            "/inheritance:r",
            "/grant:r",
            &format!("{user}:(OI)(CI)F"),
        ],
    );
    let narrow = sddl(&root.join("narrow"));
    // A new file lands there from the temporary folder.
    write(&mut fs, &p(&[".hearthsync", "tmp", "1"]), b"new");
    fs.rename_noreplace(&p(&[".hearthsync", "tmp", "1"]), &p(&["narrow", "new.txt"]))
        .unwrap();
    // A file there is replaced by a download.
    std::fs::write(root.join("narrow").join("old.txt"), b"old").unwrap();
    write(&mut fs, &p(&[".hearthsync", "tmp", "2"]), b"replacing");
    fs.exchange(&p(&[".hearthsync", "tmp", "2"]), &p(&["narrow", "old.txt"]))
        .unwrap();
    // Each has the one entry the folder hands down, inherited, and none
    // of the root's.
    let made_there = {
        std::fs::write(root.join("narrow").join("made-there.txt"), b"x").unwrap();
        sddl(&root.join("narrow").join("made-there.txt"))
    };
    let acl = |s: &str| s.split_once("D:").map(|(_, d)| d.to_string()).unwrap();
    for f in ["new.txt", "old.txt"] {
        assert_eq!(
            acl(&sddl(&root.join("narrow").join(f))),
            acl(&made_there),
            "{f} (the folder: {narrow})"
        );
    }
}

/// A file's short (8.3) name, as Windows gives it; none when it has none.
fn short_name(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt as _;
    let long: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut buf = vec![0u16; 32_768];
    // SAFETY: `long` is a live zero-ended path; the buffer is ours and its
    // length in units is passed; the system writes within it.
    let n = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
            long.as_ptr(),
            buf.as_mut_ptr(),
            u32::try_from(buf.len()).unwrap(),
        )
    };
    let n = usize::try_from(n).unwrap();
    assert!(
        n > 0 && n < buf.len(),
        "{}",
        std::io::Error::last_os_error()
    );
    let full = String::from_utf16_lossy(&buf[..n]);
    let short = full.rsplit('\\').next().unwrap().to_string();
    let own = path.file_name().unwrap().to_string_lossy().into_owned();
    (short != own).then_some(short)
}

#[test]
fn finding_6_a_short_name_never_reaches_another_file() {
    // Short names on for this volume (the system drive has them by
    // default; the runner's work drive is set so for the test).
    let (d, mut fs) = scratch();
    let root = d.path().join("root");
    std::fs::write(root.join("Report for 2026.txt"), b"the person's").unwrap();
    std::fs::create_dir(root.join("A folder with a long name")).unwrap();
    let Some(short) = short_name(&root.join("Report for 2026.txt")) else {
        panic!("this volume makes no short names: run `fsutil 8dot3name set <drive> 0` first");
    };
    let short_dir = short_name(&root.join("A folder with a long name")).unwrap();
    println!("short names: {short}, {short_dir}");
    // Nothing is at the short name for the engine; it cannot be made.
    assert_eq!(fs.stat(&p(&[&short])).unwrap(), None);
    assert_eq!(fs.create(&p(&[&short])), Err(FsError::NameNotHoldable));
    assert_eq!(fs.mkdir(&p(&[&short])), Err(FsError::NameNotHoldable));
    assert_eq!(fs.read(&p(&[&short]), 0, 9), Err(FsError::NotFound));
    write(&mut fs, &p(&["x"]), b"x");
    assert_eq!(
        fs.rename_noreplace(&p(&["x"]), &p(&[&short])),
        Err(FsError::NameNotHoldable)
    );
    // A folder reached by its short name is not entered.
    assert_eq!(fs.stat(&p(&[&short_dir, "anything"])).unwrap(), None);
    assert_eq!(fs.list_dir(&p(&[&short_dir])), Err(FsError::NotFound));
    // The long names are as before.
    assert!(fs.stat(&p(&["Report for 2026.txt"])).unwrap().is_some());
    assert_eq!(
        std::fs::read(root.join("Report for 2026.txt")).unwrap(),
        b"the person's"
    );
}
