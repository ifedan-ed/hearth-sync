//! The conflict copies other devices made that arrived here, for
//! `status`'s list of conflict copies.
//!
//! The engine lists the copies it made itself (`Engine::conflict_copies`).
//! A copy another device made reaches this device as an ordinary new file
//! (the contract has no mark for it: sync-api.md, I9), so the person on
//! this device would not see it listed. The host notes each download whose
//! name is a conflict copy's (`names::looks_like_conflict_copy`, the name
//! `conflict_name` makes) when it finishes, by its node, and lists those
//! still on this device beside the engine's own. The name is used to tell
//! the person, never to decide anything about sync.
//!
//! Invariants:
//!
//! - The set is kept in the home beside the state database
//!   (`received-conflicts.json`, mode 0600) and goes with it: a fresh
//!   state, a disconnect or a `connect` forget it as they forget the
//!   database (home.rs, `STATE_FILES`), so a node id here is always one of
//!   that database's.
//! - It is written whole, through a temporary file and a rename, only
//!   when it changed; a write that fails leaves the old file and is
//!   tried again at the next change.
//! - A node whose file is no longer on this device (resolved, removed,
//!   moved out) leaves the set at the next listing.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use hearth_sync_core::ids::NodeId;
use hearth_sync_core::store::{Store, StoreResult};
use hearth_sync_core::view;

/// The file's name in the home.
pub(crate) const FILE: &str = "received-conflicts.json";

/// The received conflict copies, by node.
pub(crate) struct Received {
    file: PathBuf,
    nodes: BTreeSet<u64>,
}

impl Received {
    /// The set kept in `home`; empty when there is none yet, or when the
    /// file cannot be read as one (it is only a list for showing, and the
    /// next change writes it anew).
    pub(crate) fn load(home: &Path) -> Received {
        let file = home.join(FILE);
        let nodes = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Received { file, nodes }
    }

    /// Notes a finished download of `node` named `name`; true when it is a
    /// conflict copy that was not noted yet.
    pub(crate) fn note(&mut self, node: NodeId, name: &str) -> bool {
        hearth_sync_core::names::looks_like_conflict_copy(name) && self.nodes.insert(node.0)
    }

    /// The paths, from the root, of the noted copies on this device now.
    ///
    /// # Errors
    ///
    /// The store's, from its reads.
    pub(crate) fn listed(&self, store: &dyn Store) -> StoreResult<Vec<String>> {
        let mut paths = Vec::new();
        for &n in &self.nodes {
            if let Some(p) = view::local_path(store, NodeId(n))? {
                paths.push(p.display());
            }
        }
        Ok(paths)
    }

    /// Drops the noted copies no longer on this device; true when any was.
    ///
    /// # Errors
    ///
    /// The store's, from its reads; the set is left as it was then.
    pub(crate) fn prune(&mut self, store: &dyn Store) -> StoreResult<bool> {
        let mut gone = Vec::new();
        for &n in &self.nodes {
            if view::local_path(store, NodeId(n))?.is_none() {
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
        let tmp = self.file.with_extension("json.tmp");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_conflict_copys_name_is_noted_once_and_the_set_is_kept() {
        let home = tempfile::tempdir().unwrap();
        let mut r = Received::load(home.path());
        assert!(!r.note(NodeId(7), "report.txt"));
        assert!(r.note(
            NodeId(8),
            "report (conflict laptop, 2026-12-14 23.50.41).txt"
        ));
        assert!(!r.note(
            NodeId(8),
            "report (conflict laptop, 2026-12-14 23.50.41).txt"
        ));
        r.save().unwrap();
        let again = Received::load(home.path());
        assert_eq!(again.nodes, BTreeSet::from([8]));
        // A damaged file is an empty list, never an error.
        std::fs::write(home.path().join(FILE), b"not json").unwrap();
        assert!(Received::load(home.path()).nodes.is_empty());
    }
}
