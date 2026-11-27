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
//!   renamed, the folder flushed), and the home is readable by its owner
//!   only.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CliError, CliResult};

/// What the volume probe found at set-up, kept to notice a root that
/// moved to another kind of volume (docs/sync.md 3.8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VolumeSettings {
    pub(crate) case_insensitive: bool,
    pub(crate) windows_names: bool,
    pub(crate) max_name_bytes: Option<usize>,
}

/// Everything set at `connect`, and what the person chose since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// The server's origin (`https://hearth.example`).
    pub(crate) server: String,
    /// The instance connected to, for showing; the engine keeps its own
    /// record and is the one that checks it.
    pub(crate) instance_id: String,
    /// The synced folder, absolute.
    pub(crate) root: PathBuf,
    /// The device's name as given at sign-in (conflict copies carry it).
    pub(crate) device_name: String,
    /// The device's id on the server.
    pub(crate) device_id: String,
    /// Whose files these are.
    pub(crate) username: String,
    /// What the root's volume does with names.
    pub(crate) volume: VolumeSettings,
    /// Folders the person chose not to sync that the engine has not been
    /// told of yet (they are not on Hearth's listing so far), as paths
    /// from the root with `/` between names.
    pub(crate) exclude_pending: Vec<String>,
    /// The person paused syncing; kept across restarts.
    pub(crate) paused: bool,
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
    /// in the person's home folder.
    pub(crate) fn locate(dir: Option<&Path>) -> CliResult<Home> {
        let dir = match dir {
            Some(d) if d.is_absolute() => d.to_path_buf(),
            Some(d) => std::env::current_dir()
                .map_err(|e| CliError::new(format!("no working folder: {e}")))?
                .join(d),
            None => {
                let base = std::env::var_os("HOME")
                    .filter(|h| !h.is_empty())
                    .ok_or_else(|| CliError::new("HOME is not set; name a folder with --home"))?;
                PathBuf::from(base).join(".local/share/hearth-sync")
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

    /// The socket the running client listens on for commands.
    pub(crate) fn socket_path(&self) -> PathBuf {
        self.dir.join("control.sock")
    }

    /// Makes the folder, readable by its owner only.
    pub(crate) fn create(&self) -> CliResult<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)
            .map_err(|e| io("cannot make", &self.dir, &e))
    }

    /// Whether a device is connected here.
    pub(crate) fn is_connected(&self) -> bool {
        self.settings_path().exists()
    }

    /// Takes the home's lock, or says that another process has it.
    pub(crate) fn lock(&self) -> CliResult<HomeLock> {
        let path = self.dir.join("lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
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
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&fresh)
            .map_err(|e| io("cannot write", &fresh, &e))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| io("cannot write", &fresh, &e))?;
        drop(file);
        fs::rename(&fresh, &path).map_err(|e| io("cannot replace", &path, &e))?;
        File::open(&self.dir)
            .and_then(|d| d.sync_all())
            .map_err(|e| io("cannot flush", &self.dir, &e))
    }

    /// Removes the settings and the state database (after a disconnect).
    /// The synced folder is not touched.
    pub(crate) fn forget(&self) -> CliResult<()> {
        for name in [
            "settings.json",
            "state.db",
            "state.db-wal",
            "state.db-shm",
            "control.sock",
        ] {
            let p = self.dir.join(name);
            match fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io("cannot remove", &p, &e)),
            }
        }
        Ok(())
    }
}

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
