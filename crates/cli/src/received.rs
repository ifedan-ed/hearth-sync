//! The conflict copies other devices made that arrived here, for
//! `status`'s list of conflict copies.
//!
//! The engine lists the copies it made itself (`Engine::conflict_copies`).
//! A copy another device made reaches this device as an ordinary new file
//! (the contract has no mark for it: sync-api.md, I9), so the person on
//! this device would not see it listed. The host notes, by node, each
//! item a finished download or move put in place whose name is a
//! conflict copy's (`names::looks_like_conflict_copy`: the exact marker
//! `conflict_name` writes; a copy can also arrive as a move, when a synced
//! file was set aside on another device, R11), and lists those whose
//! present name is still a copy's beside the engine's own. A home without
//! the file (this version's first start, a new state) reads the store
//! whole once, so copies already here, and any whose download the
//! engine's recovery finished before the host's first look, are listed
//! too. The name is used to tell the person, never to decide anything
//! about sync.
//!
//! Invariants:
//!
//! - The set is kept in the home beside the state database
//!   (`received-conflicts.json`, mode 0600) and goes with it: a fresh
//!   state, a disconnect or a `connect` forget it as they forget the
//!   database (home.rs, `STATE_FILES`), so a node id here is always one of
//!   that database's.
//! - It is written whole, through a temporary file (`FILE_TMP`, also a
//!   state file) and a rename, only when it changed; a write that fails
//!   leaves the old file and is tried again at the next change. The
//!   folder is not flushed after the rename: a power cut may bring back
//!   the list before, which the next change writes anew.
//! - A node is listed only while its present name on this device is a
//!   conflict copy's; one gone or renamed (resolved) leaves the set at
//!   the next look. So a number that names another item after the
//!   database was deleted by hand is never listed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use hearth_sync_core::ids::NodeId;
use hearth_sync_core::store::{Store, StoreResult};
use hearth_sync_core::view;

/// The file's name in the home.
pub(crate) const FILE: &str = "received-conflicts.json";
/// The name it is written under before the rename (a state file too, so
/// one a crash left goes with the database).
pub(crate) const FILE_TMP: &str = "received-conflicts.json.tmp";

/// The received conflict copies, by node.
pub(crate) struct Received {
    file: PathBuf,
    nodes: BTreeSet<u64>,
    /// Whether the store was read whole for copies already here: done
    /// once for a home without the file (this version's first start, a
    /// new state), so that copies that came before it, or that the
    /// engine's recovery finished before the first look, are listed too.
    scanned: bool,
}

impl Received {
    /// The set kept in `home`; empty when there is none yet, or when the
    /// file cannot be read as one (it is only a list for showing, and the
    /// next change writes it anew).
    pub(crate) fn load(home: &Path) -> Received {
        let file = home.join(FILE);
        let kept: Option<BTreeSet<u64>> = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        Received {
            file,
            scanned: kept.is_some(),
            nodes: kept.unwrap_or_default(),
        }
    }

    /// Whether the one read of the whole store is still to be made.
    pub(crate) fn needs_scan(&self) -> bool {
        !self.scanned
    }

    /// Notes every node on this device whose name is a conflict copy's:
    /// the one read of the whole store (`needs_scan`). Its cost grows with
    /// the number of items (one record read each), once per home.
    ///
    /// # Errors
    ///
    /// The store's, from its reads; it is made again at the next look.
    pub(crate) fn scan(&mut self, store: &dyn Store) -> StoreResult<()> {
        for node in store.all_nodes()? {
            if copy_path(store, node)?.is_some() {
                self.nodes.insert(node.0);
            }
        }
        self.scanned = true;
        Ok(())
    }

    /// Notes `node`, which a finished download or move put in place;
    /// true when its name on this device is a conflict copy's and it was
    /// not noted yet.
    ///
    /// # Errors
    ///
    /// The store's, from its reads.
    pub(crate) fn note(&mut self, store: &dyn Store, node: NodeId) -> StoreResult<bool> {
        Ok(copy_path(store, node)?.is_some() && self.nodes.insert(node.0))
    }

    /// The paths, from the root, of the noted copies on this device now.
    ///
    /// # Errors
    ///
    /// The store's, from its reads.
    pub(crate) fn listed(&self, store: &dyn Store) -> StoreResult<Vec<String>> {
        let mut paths = Vec::new();
        for &n in &self.nodes {
            if let Some(p) = copy_path(store, NodeId(n))? {
                paths.push(p);
            }
        }
        Ok(paths)
    }

    /// Drops the noted nodes that are no longer a conflict copy on this
    /// device (gone, or renamed to resolve it); true when any was.
    ///
    /// # Errors
    ///
    /// The store's, from its reads; the set is left as it was then.
    pub(crate) fn prune(&mut self, store: &dyn Store) -> StoreResult<bool> {
        let mut gone = Vec::new();
        for &n in &self.nodes {
            if copy_path(store, NodeId(n))?.is_none() {
                gone.push(n);
            }
        }
        for n in &gone {
            self.nodes.remove(n);
        }
        Ok(!gone.is_empty())
    }

    /// Writes the set (see the module's invariants).
    pub(crate) fn save(&self) -> std::io::Result<()> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let tmp = self.file.with_file_name(FILE_TMP);
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&serde_json::to_vec(&self.nodes).map_err(std::io::Error::other)?)?;
        f.sync_all()?;
        std::fs::rename(&tmp, &self.file)
    }
}

/// The path from the root of `node` while its present name on this device
/// is a conflict copy's (`names::looks_like_conflict_copy`, the exact
/// marker); none otherwise. Read anew at every use, so a copy renamed to
/// resolve it, or a number that names another item (a database deleted
/// by hand, I12), is never listed.
pub(crate) fn copy_path(store: &dyn Store, node: NodeId) -> StoreResult<Option<String>> {
    let named = store
        .node(node)?
        .and_then(|r| r.local)
        .and_then(|l| {
            l.name
                .as_str()
                .map(hearth_sync_core::names::looks_like_conflict_copy)
        })
        .unwrap_or(false);
    if !named {
        return Ok(None);
    }
    Ok(view::local_path(store, node)?.map(|p| p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_set_is_kept_and_a_damaged_file_is_read_as_none() {
        let home = tempfile::tempdir().unwrap();
        let mut r = Received::load(home.path());
        assert!(r.needs_scan());
        r.nodes.insert(8);
        r.save().unwrap();
        let again = Received::load(home.path());
        assert_eq!(again.nodes, BTreeSet::from([8]));
        assert!(!again.needs_scan());
        assert!(!home.path().join(FILE_TMP).exists());
        // A damaged file is an empty list, read the store whole again.
        std::fs::write(home.path().join(FILE), b"not json").unwrap();
        let damaged = Received::load(home.path());
        assert!(damaged.nodes.is_empty() && damaged.needs_scan());
    }
}
