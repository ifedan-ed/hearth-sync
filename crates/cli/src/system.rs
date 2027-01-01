//! What the host asks of the operating system, one function each, with
//! one body per system: the disk and its watcher, the
//! boot clock, the stop events, the machine's name, a browser, the home's
//! privacy and the control channel's endpoint. Everything else in the
//! client is the same on every system. What every Unix shares is under
//! `unix`; only what one of them alone has is under its own name.
//!
//! Invariants:
//!
//! - No function here decides anything about syncing; each only reaches
//!   the system.
//! - The home is private (`check_private`) on every system by the same
//!   meaning: nobody but the user (and the system's own accounts, root or
//!   `SYSTEM` and `Administrators`) may enter it.

use std::io;
use std::path::Path;

#[cfg(target_os = "linux")]
pub(crate) use hearth_sync_fs::linux::{LinuxFs as SystemFs, Watcher};
#[cfg(target_os = "macos")]
pub(crate) use hearth_sync_fs::macos::{MacFs as SystemFs, Watcher};
pub(crate) use hearth_sync_fs::watch::{Timing, WatchEvent};
#[cfg(windows)]
pub(crate) use hearth_sync_fs::windows::{Watcher, WindowsFs as SystemFs};

/// Nanoseconds since the machine started, time asleep included, never
/// set and never going back (`Clock::monotonic_ns`).
#[cfg(target_os = "linux")]
pub(crate) fn since_boot_ns() -> u64 {
    // CLOCK_BOOTTIME.
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    u64::try_from(t.tv_sec)
        .unwrap_or(0)
        .saturating_mul(1_000_000_000)
        .saturating_add(u64::try_from(t.tv_nsec).unwrap_or(0))
}

/// Nanoseconds since the machine started, time asleep included (Windows'
/// interrupt time, macOS' continuous time).
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn since_boot_ns() -> u64 {
    hearth_sync_system::clock::since_boot_ns()
}

/// This boot's id, read once by the caller; empty where it cannot be
/// read, which the engine takes as "cannot tell" (`Clock::boot_id`).
#[cfg(target_os = "linux")]
pub(crate) fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map_or_else(|_| String::new(), |s| s.trim().to_owned())
}

/// This boot's number as Windows counts them, or its id on macOS.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn boot_id() -> String {
    hearth_sync_system::clock::boot_id()
}

/// Hands every stop event to `stop` on a thread of its own, as a number
/// (a shell's signal number: 2 for Ctrl-C, 15 for every other stop):
/// SIGTERM and SIGINT on Linux and macOS; Ctrl-C, Ctrl-Break, the console closed,
/// the user signing out and the computer shutting down on Windows.
#[cfg(unix)]
pub(crate) fn on_stop(stop: impl Fn(i32) + Send + 'static) -> io::Result<()> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT])?;
    std::thread::Builder::new()
        .name("hearth-sync-signals".into())
        .spawn(move || {
            for s in signals.forever() {
                stop(s);
            }
        })
        .map(drop)
}

/// Windows' console events, as Linux's signal numbers.
#[cfg(windows)]
pub(crate) fn on_stop(stop: impl Fn(i32) + Send + 'static) -> io::Result<()> {
    let stop = std::sync::Mutex::new(stop);
    hearth_sync_system::console::on_stop(move |event| {
        // CTRL_C_EVENT is 0; CTRL_BREAK, CLOSE, LOGOFF and SHUTDOWN stop
        // the client as SIGTERM does.
        let signal = if event == 0 { 2 } else { 15 };
        if let Ok(f) = stop.lock() {
            f(signal);
        }
    })
}

/// This machine's name, for the device's name when none is given.
#[cfg(target_os = "linux")]
pub(crate) fn host_name() -> io::Result<String> {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_owned())
}

/// Refuses a macOS older than 14. There iCloud put a small file with
/// another name (`.name.icloud`) in the place of one it took off the disk,
/// and the client would take the file for deleted.
#[cfg(target_os = "macos")]
pub(crate) fn check_version() -> Result<(), String> {
    version_will_do(&rustix::system::uname().release().to_string_lossy())
}

/// The check, on the kernel's version: macOS 14 has 23.
#[cfg(target_os = "macos")]
fn version_will_do(kernel: &str) -> Result<(), String> {
    match kernel.split('.').next().and_then(|n| n.parse::<u32>().ok()) {
        Some(n) if n < 23 => Err("Hearth Sync needs macOS 14 or newer".into()),
        _ => Ok(()),
    }
}

/// This machine's name, without the `.local` it has on its network.
#[cfg(target_os = "macos")]
// The signature is the other systems', whose calls can fail.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn host_name() -> io::Result<String> {
    let name = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    Ok(name.strip_suffix(".local").unwrap_or(&name).to_owned())
}

/// This machine's name (`COMPUTERNAME`, which Windows sets for every
/// process from the computer's own name).
#[cfg(windows)]
pub(crate) fn host_name() -> io::Result<String> {
    std::env::var("COMPUTERNAME").map_err(io::Error::other)
}

/// Opens `page` in this machine's browser; true when the system said it
/// did.
pub(crate) fn open_browser(page: &str) -> bool {
    #[cfg(target_os = "linux")]
    let mut cmd = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    // Explorer hands an address to the default browser and returns.
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("explorer.exe");
    let status = cmd
        .arg(page)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    // Explorer answers 1 even when it opened the page; only a program
    // that could not be started is a failure there.
    #[cfg(windows)]
    return status.is_ok();
    #[cfg(unix)]
    return status.is_ok_and(|s| s.success());
}

/// Makes the home folder (and its parents), the user's alone.
#[cfg(unix)]
pub(crate) fn make_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

/// Makes the home folder (and its parents); the home itself, when made
/// here, gets an access list with the user alone, which every file made
/// in it inherits.
#[cfg(windows)]
pub(crate) fn make_private_dir(dir: &Path) -> io::Result<()> {
    let existed = dir.is_dir();
    std::fs::create_dir_all(dir)?;
    if existed {
        Ok(())
    } else {
        hearth_sync_system::private::make(dir)
    }
}

/// Why the home folder is not the user's alone, if it is not.
#[cfg(unix)]
pub(crate) fn check_private(dir: &Path, meta: &std::fs::Metadata) -> Option<String> {
    use std::os::unix::fs::MetadataExt as _;
    if meta.uid() != rustix::process::getuid().as_raw() {
        return Some(format!(
            "{} belongs to another user; the client's own folder must be yours",
            dir.display()
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Some(format!(
            "{} can be entered by others (mode {:o}); make it yours alone: chmod 700 {}",
            dir.display(),
            meta.mode() & 0o777,
            dir.display()
        ));
    }
    None
}

/// Why the home folder is not the user's alone, if it is not: its access
/// list read and judged (`hearth_sync_system::private::check`).
#[cfg(windows)]
pub(crate) fn check_private(dir: &Path, _meta: &std::fs::Metadata) -> Option<String> {
    match hearth_sync_system::private::check(dir) {
        Ok(Ok(())) => None,
        Ok(Err(why)) => Some(format!(
            "{} is not yours alone: {why}. Use a folder in your own profile, or remove the \
             other entries of its access list",
            dir.display()
        )),
        Err(e) => Some(format!(
            "{}: its access list cannot be read: {e}",
            dir.display()
        )),
    }
}

/// `OpenOptions` for a file of the home that only its owner may read:
/// mode 0600 on Linux and macOS; on Windows the home's access list, which it
/// inherits.
pub(crate) fn private_file() -> std::fs::OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut o = std::fs::OpenOptions::new();
        o.mode(0o600);
        o
    }
    #[cfg(windows)]
    std::fs::OpenOptions::new()
}

/// Gives a file that exists the owner-only mode (Linux, macOS); on Windows the
/// file has the home's access list already.
pub(crate) fn make_file_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(windows)]
    {
        // Only checks that it is there, as the Linux call does.
        std::fs::metadata(path).map(drop)
    }
}

/// Flushes a folder's entries (a rename or a removal in it) to disk.
pub(crate) fn flush_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)?.sync_all()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // A folder is opened with the backup flag, and flushed with the
        // right to write its entries (NTFS then flushes its log).
        std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(dir)?
            .sync_all()
    }
}

/// Where the running client listens for commands: a Unix socket in the
/// home (Linux, macOS), or a named pipe whose name is the home's (Windows:
/// `\\.\pipe\hearth-sync-<the home's folder name>-<FNV-1a of its path>`,
/// as hearth-native's desktop app computes it, `link::pipe_name`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Endpoint {
    /// A Unix socket.
    #[cfg(unix)]
    Socket(std::path::PathBuf),
    /// A named pipe.
    #[cfg(windows)]
    Pipe(String),
}

impl Endpoint {
    /// The endpoint of the client whose home is `home`.
    pub(crate) fn of_home(home: &Path) -> Endpoint {
        #[cfg(unix)]
        return Endpoint::Socket(home.join("control.sock"));
        #[cfg(windows)]
        return Endpoint::Pipe(pipe_name(home));
    }
}

/// The pipe's name for a home: pipe names are one namespace for the whole
/// computer, so the home's path (each person's own) makes it theirs; its
/// folder's name keeps it readable. The same function as the desktop
/// app's (hearth-native, core/crates/desktop/src/link.rs), with the
/// home's folder name as the account.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pipe_name(home: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in home.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let account = home
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    format!(r"\\.\pipe\hearth-sync-{account}-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn the_pipe_name_is_the_desktop_apps() {
        // The desktop app's own test case (hearth-native link.rs), its
        // account being the home's folder name.
        let ada = pipe_name(Path::new(r"C:\Users\ada\AppData\Local\Hearth\accounts\a1"));
        let ben = pipe_name(Path::new(r"C:\Users\ben\AppData\Local\Hearth\accounts\a1"));
        assert!(ada.starts_with(r"\\.\pipe\hearth-sync-a1-"), "{ada}");
        assert_eq!(ada.len(), r"\\.\pipe\hearth-sync-a1-".len() + 16);
        assert_ne!(ada, ben);
    }

    #[test]
    fn the_pipe_names_hash_is_fnv_1a() {
        // FNV-1a of the empty string is its offset basis; of "a",
        // 0xaf63dc4c8601ec8c (the published test vector).
        assert_eq!(
            pipe_name(Path::new("")),
            r"\\.\pipe\hearth-sync--cbf29ce484222325"
        );
        assert_eq!(
            pipe_name(Path::new("a")),
            r"\\.\pipe\hearth-sync-a-af63dc4c8601ec8c"
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::version_will_do;

    #[test]
    fn macos_14_is_the_oldest_that_will_do() {
        assert!(version_will_do("22.6.0").is_err());
        assert!(version_will_do("9.8.0").is_err());
        assert_eq!(version_will_do("23.0.0"), Ok(()));
        assert_eq!(version_will_do("25.6.0"), Ok(()));
        assert_eq!(super::check_version(), Ok(()));
    }
}
