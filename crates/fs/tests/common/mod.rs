//! What the real-disk tests share: the log line and the name of the
//! volume a folder is on.
// Each test file uses what it needs of this module.
#![allow(dead_code)]

use std::io::Write as _;
use std::path::Path;

/// One line on the error stream, written past the test harness's capture
/// so that it shows in the log of a passing run too.
pub(crate) fn say(line: &str) {
    let mut err = std::io::stderr().lock();
    writeln!(err, "real-disk: {line}").expect("the error stream");
}

/// The volume a folder is on, for the log, as the system names it: the
/// file system's magic number on Linux (with its usual name), its type
/// name on macOS, and on Windows the volume's root, its file system's
/// name, its serial number and its flags.
#[cfg(target_os = "linux")]
pub(crate) fn volume_type(dir: &Path) -> String {
    let magic = rustix::fs::statfs(dir).expect("statfs").f_type;
    let name = match u64::try_from(magic).unwrap_or(0) {
        0xEF53 => "ext2/ext3/ext4",
        0x9123_683E => "btrfs",
        0x5846_5342 => "xfs",
        0x0102_1994 => "tmpfs",
        0x794C_7630 => "overlayfs",
        _ => "another file system",
    };
    format!("{name}, statfs type {magic:#x}")
}

/// See the Linux one: `statfs`'s type name (`apfs`, `hfs`, `msdos`).
#[cfg(target_os = "macos")]
pub(crate) fn volume_type(dir: &Path) -> String {
    let st = rustix::fs::statfs(dir).expect("statfs");
    // The name is ASCII in a fixed array, ended by a zero.
    let name: String = st
        .f_fstypename
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| char::from(c.unsigned_abs()))
        .collect();
    format!("{name}, statfs type {:#x}", st.f_type)
}

/// See the Linux one: `GetVolumePathNameW` for the root of the volume
/// the folder is on, `GetVolumeInformationW` for what that volume is.
#[cfg(windows)]
pub(crate) fn volume_type(dir: &Path) -> String {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};

    /// Room for any volume root and any file system name (`MAX_PATH`
    /// and one more, as the documentation of both calls asks).
    const ROOM: u32 = 261;
    /// The text in a buffer up to its ending zero.
    fn text(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut root = [0u16; ROOM as usize];
    // SAFETY: `path` is a live buffer ending in a zero, as the call
    // reads a string; `root` is a live, writable buffer of exactly the
    // `ROOM` characters the call is told it may write.
    let ok = unsafe { GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), ROOM) };
    assert!(
        ok != 0,
        "the volume of {}: {}",
        dir.display(),
        std::io::Error::last_os_error()
    );
    let mut name = [0u16; ROOM as usize];
    let (mut serial, mut longest_name, mut flags) = (0u32, 0u32, 0u32);
    // SAFETY: `root` holds the zero-ended string the call above wrote;
    // no volume label is asked for (a null buffer of length 0, which the
    // call allows); the three numbers are live, writable `u32`s; `name`
    // is a live, writable buffer of exactly the `ROOM` characters the
    // call is told it may write.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &raw mut serial,
            &raw mut longest_name,
            &raw mut flags,
            name.as_mut_ptr(),
            ROOM,
        )
    };
    assert!(
        ok != 0,
        "what the volume {} is: {}",
        text(&root),
        std::io::Error::last_os_error()
    );
    format!(
        "{} {}, serial {serial:08x}, flags {flags:#x}",
        text(&root),
        text(&name)
    )
}
