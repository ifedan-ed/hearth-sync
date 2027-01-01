//! The token in a file only its owner can read: the headless client's
//! store, chosen explicitly at sign-in (docs/sync.md 4.6). Unix and
//! Windows.
//!
//! Invariants:
//!
//! - The file is replaced whole (written beside itself, flushed, renamed,
//!   the folder flushed): a reader finds the old token or the new one,
//!   never part of either, and `save` returns without an error only after
//!   the new one would survive a power cut. A `save` that fails before
//!   the rename leaves the old token in the file; one that fails after it
//!   (the folder's flush) leaves the new one there, not yet safe: which
//!   of the two it was is not told apart, and the interface says so.
//! - The file is made with mode 0600, and a file that others can read is
//!   refused when loaded, not read. On Windows the file inherits the
//!   client's home's access list (the user alone), and one whose list
//!   lets another account in is refused the same way
//!   (`hearth_sync_system::private::check`).

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::token::{StoredToken, TokenStore, TokenStoreError, is_sync_token};

/// The token in a file only its owner can read.
#[derive(Clone, Debug)]
pub struct FileTokenStore {
    path: PathBuf,
}

fn io(e: &std::io::Error) -> TokenStoreError {
    TokenStoreError::Io(e.to_string())
}

impl FileTokenStore {
    /// The store at `path`. Nothing is read or made yet.
    #[must_use]
    pub fn new(path: &Path) -> FileTokenStore {
        FileTokenStore {
            path: path.to_path_buf(),
        }
    }

    /// The name the new file is written under before it replaces the old.
    fn fresh_path(&self) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".new");
        self.path.with_file_name(name)
    }

    /// Flushes the folder holding the file, so a rename or removal in it
    /// survives a power cut.
    fn sync_folder(&self) -> Result<(), TokenStoreError> {
        let folder = match self.path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        flush_folder(folder).map_err(|e| io(&e))
    }
}

impl TokenStore for FileTokenStore {
    fn load(&mut self) -> Result<StoredToken, TokenStoreError> {
        let mut file = match File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(TokenStoreError::Missing);
            }
            Err(e) => return Err(io(&e)),
        };
        if exposed(&file, &self.path).map_err(|e| io(&e))? {
            return Err(TokenStoreError::Exposed(self.path.display().to_string()));
        }
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(|e| io(&e))?;
        let stored: StoredToken = serde_json::from_str(&text)
            .map_err(|_| TokenStoreError::Unreadable("not a token file".into()))?;
        if !is_sync_token(&stored.token) {
            return Err(TokenStoreError::Unreadable("not a sync token".into()));
        }
        Ok(stored)
    }

    fn save(&mut self, token: &StoredToken) -> Result<(), TokenStoreError> {
        let fresh = self.fresh_path();
        // A leftover from a crash in the middle of an earlier save.
        match fs::remove_file(&fresh) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(&e)),
        }
        let text = serde_json::to_string(token).map_err(|e| TokenStoreError::Io(e.to_string()))?;
        let mut file = owner_only()
            .write(true)
            .create_new(true)
            .open(&fresh)
            .map_err(|e| io(&e))?;
        file.write_all(text.as_bytes()).map_err(|e| io(&e))?;
        file.sync_all().map_err(|e| io(&e))?;
        drop(file);
        fs::rename(&fresh, &self.path).map_err(|e| io(&e))?;
        self.sync_folder()
    }

    fn clear(&mut self) -> Result<(), TokenStoreError> {
        match fs::remove_file(&self.path) {
            Ok(()) => self.sync_folder(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(&e)),
        }
    }
}

/// Options that make a file only its owner can read: mode 0600 (Unix);
/// on Windows the folder's access list, which the file inherits.
fn owner_only() -> OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut o = OpenOptions::new();
        o.mode(0o600);
        o
    }
    #[cfg(windows)]
    OpenOptions::new()
}

/// Whether others than the owner may read the open file at `path`.
fn exposed(file: &File, path: &Path) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let _ = path;
        Ok(file.metadata()?.mode() & 0o077 != 0)
    }
    #[cfg(windows)]
    {
        let _ = file;
        Ok(hearth_sync_system::private::check(path)?.is_err())
    }
}

/// Flushes a folder's entries to disk (a rename or a removal in it).
fn flush_folder(folder: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        File::open(folder)?.sync_all()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // A folder is opened with the backup flag, and flushed with the
        // right to write its entries.
        OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(folder)?
            .sync_all()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    const TOKEN: &str = "hsd_Q0x0b0mVZ1o1mKf2y8cQ3n9s0W7t5u4e2r1a6d8f0gH";

    /// A scratch folder under the build directory (never /tmp: scratch
    /// stays on disk), removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let base = std::env::var_os("CARGO_TARGET_TMPDIR")
                .or_else(|| std::env::var_os("TMPDIR"))
                .map_or_else(std::env::temp_dir, PathBuf::from);
            let dir = base.join(format!("token-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_token_is_kept_readable_by_its_owner_only_and_replaced_whole() {
        let dir = Scratch::new("kept");
        let mut store = FileTokenStore::new(&dir.0.join("token"));
        assert_eq!(store.load(), Err(TokenStoreError::Missing));
        let first = StoredToken {
            token: TOKEN.into(),
            since_s: 10,
        };
        store.save(&first).unwrap();
        assert_eq!(store.load().unwrap(), first);
        let mode = fs::metadata(dir.0.join("token")).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let second = StoredToken {
            token: TOKEN.replace('Q', "R"),
            since_s: 20,
        };
        // A leftover of a save that died half way does not stand in the way.
        fs::write(dir.0.join("token.new"), "half").unwrap();
        store.save(&second).unwrap();
        assert_eq!(store.load().unwrap(), second);
        assert!(!dir.0.join("token.new").exists());
        store.clear().unwrap();
        assert_eq!(store.load(), Err(TokenStoreError::Missing));
        store.clear().unwrap();
    }

    #[test]
    fn a_file_others_can_read_is_refused() {
        let dir = Scratch::new("exposed");
        let path = dir.0.join("token");
        let mut store = FileTokenStore::new(&path);
        store
            .save(&StoredToken {
                token: TOKEN.into(),
                since_s: 1,
            })
            .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(store.load(), Err(TokenStoreError::Exposed(_))));
    }

    #[test]
    fn what_is_not_a_token_is_not_loaded() {
        let dir = Scratch::new("damaged");
        let path = dir.0.join("token");
        fs::write(&path, r#"{"token":"hello","since_s":1}"#).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let mut store = FileTokenStore::new(&path);
        assert!(matches!(store.load(), Err(TokenStoreError::Unreadable(_))));
    }
}

/// On Windows: the token kept in a folder that is the user's alone, and
/// refused once the file's access list lets another account read it.
#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    const TOKEN: &str = "hsd_Q0x0b0mVZ1o1mKf2y8cQ3n9s0W7t5u4e2r1a6d8f0gH";

    #[test]
    fn a_token_is_kept_for_its_owner_and_refused_when_others_may_read_it() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        fs::create_dir(&home).unwrap();
        hearth_sync_system::private::make(&home).unwrap();
        let path = home.join("token");
        let mut store = FileTokenStore::new(&path);
        let token = StoredToken {
            token: TOKEN.into(),
            since_s: 1_700_000_000,
        };
        store.save(&token).unwrap();
        assert_eq!(store.load().unwrap().token, TOKEN);
        let out = std::process::Command::new("icacls")
            .args([path.to_str().unwrap(), "/grant", "*S-1-1-0:(R)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(matches!(store.load(), Err(TokenStoreError::Exposed(_))));
    }
}
