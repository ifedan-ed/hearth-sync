//! The client's own folder ("home"): its settings, the device's token,
//! the state database, the lock and the control socket of one sync root.
//!
//! Invariants:
//!
//! - One home serves one sync root and one device. A second root is a
//!   second home (`--home`).
//! - The home is never inside the sync root and the root never inside the
//!   home: the client's own files are not synced, and the state database
//!   stays off the synced folder (docs/sync.md 3.2).
//! - Only one process works in a home at a time: whoever holds the lock.
//!   Two programs using one token would look to the server like a copied
//!   token after a rotation (sync-api.md 3.4), and two engines on one
//!   database would undo each other.
//! - The settings file is replaced whole (written beside itself, flushed,
//!   renamed, the folder flushed).
//! - The home is its owner's alone: mode 0700 and owned by whoever runs
//!   the client, or `connect` and `run` refuse to use it. The settings,
//!   the token, the lock, the state database (every name and hash) and
//!   the control socket are made 0600 as well, so nothing here leans on
//!   the process's mask. On Windows the same meaning is read from the
//!   access list (`system::check_private`): a home made here has the user
//!   alone in it, and every file in it inherits that.
//! - "Connected" is the settings file, written last at `connect` and
//!   removed last at `disconnect`: the state database never outlives it.
//!   A database found without settings is what a `disconnect` cut short
//!   left behind, and `connect` removes it before it does anything else,
//!   so a new device never runs on another one's state (I12: the database
//!   is a cache, and removing it is always safe).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CliError, CliResult};
use crate::system::{self, Endpoint};

/// Everything set at `connect`, and what the person chose since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// The server's origin (`https://hearth.example`).
    pub(crate) server: String,
    /// The synced folder, absolute.
    pub(crate) root: PathBuf,
    /// The device's name as given at sign-in (conflict copies carry it).
    pub(crate) device_name: String,
    /// Whose files these are, for showing.
    pub(crate) username: String,
    /// Folders the person chose not to sync that the engine has not been
    /// told of yet (they are on neither side so far), as paths from the
    /// root with `/` between names.
    pub(crate) exclude_pending: Vec<String>,
    /// The person paused syncing; kept across restarts.
    pub(crate) paused: bool,
    /// The upload limit, KiB a second; none: no limit. A settings file
    /// without it has none (`serde(default)`: no limit is what the
    /// absence means, not a guess).
    #[serde(default)]
    pub(crate) upload_kib: Option<u64>,
    /// The download limit, KiB a second; none: no limit.
    #[serde(default)]
    pub(crate) download_kib: Option<u64>,
    /// How many requests of file content are under way at once, as the
    /// person set it (`transfers`); none: the engine's recommended number
    /// (a settings file without it was never told another). In force for
    /// an engine from its start.
    #[serde(default)]
    pub(crate) transfers: Option<usize>,
}

/// One home folder.
#[derive(Clone, Debug)]
pub(crate) struct Home {
    dir: PathBuf,
}

/// The lock of a home, held while this value lives.
#[derive(Debug)]
pub(crate) struct HomeLock {
    _file: File,
}

fn io(what: &str, path: &Path, e: &std::io::Error) -> CliError {
    CliError::new(format!("{what} {}: {e}", path.display()))
}

impl Home {
    /// The home at `dir`, or the default one: `.local/share/hearth-sync`
    /// in the person's home folder (Linux, macOS), `hearth-sync` in the person's
    /// local application data (Windows, `%LOCALAPPDATA%`).
    pub(crate) fn locate(dir: Option<&Path>) -> CliResult<Home> {
        let dir = match dir {
            Some(d) if d.is_absolute() => d.to_path_buf(),
            Some(d) => std::env::current_dir()
                .map_err(|e| CliError::new(format!("no working folder: {e}")))?
                .join(d),
            #[cfg(unix)]
            None => {
                let base = std::env::var_os("HOME")
                    .filter(|h| !h.is_empty())
                    .ok_or_else(|| CliError::new("HOME is not set; name a folder with --home"))?;
                PathBuf::from(base).join(".local/share/hearth-sync")
            }
            #[cfg(windows)]
            None => {
                let base = std::env::var_os("LOCALAPPDATA")
                    .filter(|h| !h.is_empty())
                    .ok_or_else(|| {
                        CliError::new("LOCALAPPDATA is not set; name a folder with --home")
                    })?;
                PathBuf::from(base).join("hearth-sync")
            }
        };
        Ok(Home { dir })
    }

    /// The folder itself.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The settings file.
    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    /// The device's token (a file its owner alone can read).
    pub(crate) fn token_path(&self) -> PathBuf {
        self.dir.join("token")
    }

    /// The engine's state database.
    pub(crate) fn state_path(&self) -> PathBuf {
        self.dir.join("state.db")
    }

    /// Where the running client listens for commands (a socket in the
    /// home, or the home's named pipe on Windows).
    pub(crate) fn endpoint(&self) -> Endpoint {
        Endpoint::of_home(&self.dir)
    }

    /// Makes the folder if it is not there, for its owner only, and
    /// checks that it is (`check_private`).
    pub(crate) fn create(&self) -> CliResult<()> {
        system::make_private_dir(&self.dir).map_err(|e| io("cannot make", &self.dir, &e))?;
        self.check_private()
    }

    /// Refuses a home that others can enter or that is someone else's: a
    /// folder made earlier and named with `--home` is used with the mode
    /// it has, and everything in it would be open to whoever can enter.
    pub(crate) fn check_private(&self) -> CliResult<()> {
        let meta = match fs::metadata(&self.dir) {
            Ok(m) => m,
            // Not there: nothing is connected here, and whoever needs the
            // settings says so.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io("cannot look at", &self.dir, &e)),
        };
        if !meta.is_dir() {
            return Err(CliError::new(format!(
                "{} is not a folder",
                self.dir.display()
            )));
        }
        match system::check_private(&self.dir, &meta) {
            Some(why) => Err(CliError::new(why)),
            None => Ok(()),
        }
    }

    /// Makes sure the state database is a file only its owner can read
    /// before the store opens it: an empty file with mode 0600 if there
    /// is none (the store then fills it, and gives its journal files the
    /// same mode), and the mode set right on files that are there.
    pub(crate) fn prepare_state(&self) -> CliResult<()> {
        let path = self.state_path();
        system::private_file()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| io("cannot open", &path, &e))?;
        for name in STATE_FILES {
            let p = self.dir.join(name);
            match system::make_file_private(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io("cannot set the mode of", &p, &e)),
            }
        }
        Ok(())
    }

    /// Whether a device is connected here.
    pub(crate) fn is_connected(&self) -> bool {
        self.settings_path().exists()
    }

    /// Takes the home's lock, or says that another process has it.
    pub(crate) fn lock(&self) -> CliResult<HomeLock> {
        let path = self.dir.join("lock");
        let file = system::private_file()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| io("cannot open", &path, &e))?;
        match file.try_lock() {
            Ok(()) => Ok(HomeLock { _file: file }),
            Err(fs::TryLockError::WouldBlock) => Err(CliError::new(format!(
                "hearth-sync is running for {} (stop it first, or ask it: status, pause, folders)",
                self.dir.display()
            ))),
            Err(fs::TryLockError::Error(e)) => Err(io("cannot lock", &path, &e)),
        }
    }

    /// The settings, or an error saying the device is not connected.
    pub(crate) fn load(&self) -> CliResult<Settings> {
        let path = self.settings_path();
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CliError::new(format!(
                    "no device is connected in {} (run: hearth-sync connect)",
                    self.dir.display()
                )));
            }
            Err(e) => return Err(io("cannot read", &path, &e)),
        };
        serde_json::from_str(&text)
            .map_err(|e| CliError::new(format!("{} cannot be read: {e}", path.display())))
    }

    /// Stores the settings durably, in place of the old ones.
    pub(crate) fn save(&self, settings: &Settings) -> CliResult<()> {
        let path = self.settings_path();
        let fresh = self.dir.join("settings.json.new");
        let text = serde_json::to_string_pretty(settings)
            .map_err(|e| CliError::new(format!("settings cannot be written: {e}")))?;
        match fs::remove_file(&fresh) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io("cannot remove", &fresh, &e)),
        }
        let mut file = system::private_file()
            .write(true)
            .create_new(true)
            .open(&fresh)
            .map_err(|e| io("cannot write", &fresh, &e))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| io("cannot write", &fresh, &e))?;
        drop(file);
        fs::rename(&fresh, &path).map_err(|e| io("cannot replace", &path, &e))?;
        system::flush_dir(&self.dir).map_err(|e| io("cannot flush", &self.dir, &e))
    }

    /// Removes the state database and whatever else a running client
    /// left (never the settings or the token). The synced folder is not
    /// touched.
    pub(crate) fn remove_state(&self) -> CliResult<()> {
        for name in STATE_FILES.iter().chain(&["control.sock"]) {
            let p = self.dir.join(name);
            match fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io("cannot remove", &p, &e)),
            }
        }
        Ok(())
    }

    /// Forgets the device here (after a disconnect): the state database
    /// first, the settings last, so that whatever cuts this short leaves
    /// either a connected device with a database to rebuild or nothing
    /// that says "connected", never a database without its device. The
    /// synced folder is not touched.
    pub(crate) fn forget(&self) -> CliResult<()> {
        self.remove_state()?;
        let p = self.settings_path();
        match fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io("cannot remove", &p, &e)),
        }
        system::flush_dir(&self.dir).map_err(|e| io("cannot flush", &self.dir, &e))
    }
}

/// The state database's files: the database and SQLite's two journal
/// files beside it.
const STATE_FILES: [&str; 5] = [
    "state.db",
    "state.db-wal",
    "state.db-shm",
    crate::received::FILE,
    crate::received::FILE_TMP,
];

/// Refuses a home inside the root or a root inside the home (both as the
/// system resolves them).
pub(crate) fn check_apart(home: &Path, root: &Path) -> CliResult<()> {
    let h = fs::canonicalize(home).map_err(|e| io("cannot resolve", home, &e))?;
    let r = fs::canonicalize(root).map_err(|e| io("cannot resolve", root, &e))?;
    if h.starts_with(&r) || r.starts_with(&h) {
        return Err(CliError::new(format!(
            "the synced folder ({}) and the client's own folder ({}) must not contain each other",
            r.display(),
            h.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(root: &Path) -> Settings {
        Settings {
            server: "https://hearth.example".into(),
            root: root.to_path_buf(),
            device_name: "Laptop".into(),
            username: "ada".into(),
            exclude_pending: vec!["Photos/Raw".into()],
            paused: true,
            upload_kib: None,
            download_kib: None,
            transfers: None,
        }
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::MetadataExt as _;
        fs::metadata(path).unwrap().mode() & 0o777
    }

    #[test]
    fn settings_are_saved_whole_and_loaded_as_saved() {
        let d = tempfile::tempdir().unwrap();
        let home = Home::locate(Some(&d.path().join("home"))).unwrap();
        assert!(
            home.load()
                .unwrap_err()
                .to_string()
                .contains("no device is connected")
        );
        assert!(!home.is_connected());
        home.create().unwrap();
        let first = settings(Path::new("/srv/files"));
        // A leftover of a save that died half way does not stand in the way.
        fs::write(home.dir().join("settings.json.new"), "half").unwrap();
        home.save(&first).unwrap();
        assert!(home.is_connected());
        assert_eq!(home.load().unwrap(), first);
        assert!(!home.dir().join("settings.json.new").exists());
        #[cfg(unix)]
        assert_eq!(mode(&home.dir().join("settings.json")), 0o600);
        let mut second = first.clone();
        second.paused = false;
        second.exclude_pending.clear();
        home.save(&second).unwrap();
        assert_eq!(home.load().unwrap(), second);
        // A key of an older version (the device's id, the instance's) is
        // ignored.
        let mut json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(home.dir().join("settings.json")).unwrap())
                .unwrap();
        json["device_id"] = "d_81".into();
        fs::write(home.dir().join("settings.json"), json.to_string()).unwrap();
        assert_eq!(home.load().unwrap(), second);
        fs::write(home.dir().join("settings.json"), "{").unwrap();
        assert!(
            home.load()
                .unwrap_err()
                .to_string()
                .contains("cannot be read")
        );
    }

    #[test]
    fn the_lock_is_held_by_one_at_a_time() {
        let d = tempfile::tempdir().unwrap();
        let home = Home::locate(Some(&d.path().join("home"))).unwrap();
        home.create().unwrap();
        let held = home.lock().unwrap();
        let second = home.lock().unwrap_err().to_string();
        assert!(second.contains("is running"), "{second}");
        drop(held);
        home.lock().unwrap();
        #[cfg(unix)]
        assert_eq!(mode(&home.dir().join("lock")), 0o600);
    }

    #[test]
    fn the_home_and_the_root_must_not_contain_each_other() {
        let d = tempfile::tempdir().unwrap();
        let (home, root) = (d.path().join("home"), d.path().join("root"));
        fs::create_dir_all(home.join("inner")).unwrap();
        fs::create_dir_all(root.join("inner")).unwrap();
        check_apart(&home, &root).unwrap();
        assert!(check_apart(&home, &home).is_err());
        assert!(check_apart(&home.join("inner"), &home).is_err());
        assert!(check_apart(&root, &root.join("inner")).is_err());
        // Through a link, too: both are compared as the system resolves them.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, d.path().join("link")).unwrap();
            assert!(check_apart(&d.path().join("link/inner"), &root).is_err());
        }
        assert!(check_apart(&d.path().join("missing"), &root).is_err());
        // A name that only begins like the other is another folder.
        fs::create_dir_all(d.path().join("root-2")).unwrap();
        check_apart(&d.path().join("root-2"), &root).unwrap();
    }

    /// Finding 12 of the review of 2026-11-27: `forget` removed the
    /// settings first and stopped at the first error, so a `disconnect`
    /// cut short left a state database that the next `connect` (perhaps
    /// to another account) ran on.
    #[test]
    fn finding_12_forgetting_removes_the_database_first_and_the_settings_last() {
        let d = tempfile::tempdir().unwrap();
        let home = Home::locate(Some(&d.path().join("home"))).unwrap();
        home.create().unwrap();
        home.save(&settings(Path::new("/srv/files"))).unwrap();
        fs::write(home.state_path(), "db").unwrap();
        fs::write(home.dir().join("state.db-shm"), "shm").unwrap();
        // The received conflict copies and a temporary file a crash left
        // (the review of 2026-12-15, received conflict copies, finding 5).
        fs::write(home.dir().join(crate::received::FILE), "[]").unwrap();
        fs::write(home.dir().join(crate::received::FILE_TMP), "[").unwrap();
        // Something that cannot be removed where a journal file would be:
        // the removal fails part way.
        fs::create_dir(home.dir().join("state.db-wal")).unwrap();
        assert!(home.forget().is_err());
        // Cut short, the device is still connected: nothing claims
        // otherwise, and `disconnect` can be run again.
        assert!(home.is_connected());
        assert!(!home.state_path().exists());
        fs::remove_dir(home.dir().join("state.db-wal")).unwrap();
        home.forget().unwrap();
        assert!(!home.is_connected());
        assert!(!home.dir().join("state.db-shm").exists());
        assert!(!home.dir().join(crate::received::FILE).exists());
        assert!(!home.dir().join(crate::received::FILE_TMP).exists());
        // What `connect` does first with a database it finds and no
        // settings (a `forget` of an older version, cut short).
        fs::write(home.state_path(), "another device's").unwrap();
        fs::write(home.dir().join("state.db-wal"), "wal").unwrap();
        home.remove_state().unwrap();
        assert!(!home.state_path().exists());
        assert!(!home.dir().join("state.db-wal").exists());
        home.forget().unwrap();
    }

    /// Note 32 of the review of 2026-11-27: a home that already existed
    /// was used with the mode it had, and the state database took the
    /// process's mask.
    #[test]
    #[cfg(unix)]
    fn note_32_the_home_must_be_its_owners_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("home");
        let home = Home::locate(Some(&dir)).unwrap();
        // Not there yet: nothing to refuse.
        home.check_private().unwrap();
        home.create().unwrap();
        assert_eq!(mode(&dir), 0o700);
        for loose in [0o750, 0o705, 0o701, 0o777] {
            fs::set_permissions(&dir, fs::Permissions::from_mode(loose)).unwrap();
            let e = home.check_private().unwrap_err().to_string();
            assert!(e.contains("chmod 700"), "{e}");
            assert!(home.create().is_err());
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        home.check_private().unwrap();
        // The database: made 0600, and put right if it was looser.
        home.prepare_state().unwrap();
        assert_eq!(mode(&home.state_path()), 0o600);
        fs::set_permissions(home.state_path(), fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(dir.join("state.db-wal"), "").unwrap();
        fs::set_permissions(dir.join("state.db-wal"), fs::Permissions::from_mode(0o644)).unwrap();
        home.prepare_state().unwrap();
        assert_eq!(mode(&home.state_path()), 0o600);
        assert_eq!(mode(&dir.join("state.db-wal")), 0o600);
        // A file where the home should be.
        let file = d.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(Home::locate(Some(&file)).unwrap().check_private().is_err());
    }

    /// Note 32 on Windows: a home made here has the user alone in its
    /// access list, and one opened to others is refused with the account.
    #[test]
    #[cfg(windows)]
    fn note_32_on_windows_the_home_must_be_its_owners_alone() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("home");
        let home = Home::locate(Some(&dir)).unwrap();
        home.check_private().unwrap();
        home.create().unwrap();
        home.check_private().unwrap();
        home.prepare_state().unwrap();
        home.save(&settings(Path::new(r"C:\files"))).unwrap();
        let out = std::process::Command::new("icacls")
            .args([dir.to_str().unwrap(), "/grant", "*S-1-1-0:(R)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let e = home.check_private().unwrap_err().to_string();
        assert!(e.contains("WD") || e.contains("S-1-1-0"), "{e}");
    }
}
