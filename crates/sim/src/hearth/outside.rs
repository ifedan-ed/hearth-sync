//! Storage outside the primary store: mounts of kind `external` and
//! `remote` (sync-api.md 4), which the contract treats alike everywhere.
//!
//! What the contract says of them, and where each is built:
//!
//! - The far side is the truth, and "the server learns of changes on the
//!   far side only by scanning, so they arrive late and renames look like
//!   delete plus create" (4, `prompt`). A backend act on such a storage is
//!   held here (`far`) and reaches Hearth's entries only when Hearth scans
//!   (`scan_outside`: the operator's `admin scan`, and every settle). Until
//!   then Hearth answers from what it last saw. A rename on the far side is
//!   found as a removal and a new entry (`backend_rename`).
//! - Its hashing job is off (18.2; 20, "not done" 8): what the scan finds
//!   has `hash: null` for good, unless this API wrote it with its hash.
//! - No trash and no versions (4; plan 3.17, R52): the scenario reader
//!   refuses a header that says otherwise, so the ordinary commit steps
//!   remove for good and keep no version.
//! - A move of the sync API into or out of it is refused 409
//!   `cross_storage` (9.5), and so is a copy touching it (9.6): the client
//!   does such a move itself, a copy there and a delete here. The web
//!   app's own move across the edge is done by Hearth as a copy and a
//!   removal, and the feed shows it so: gone `deleted` on the side it
//!   left, upserts with new ids on the side it reached (6.10).
//!
//! Invariants:
//!
//! - A held far-side act changes nothing of `state` until the scan, and
//!   the scan applies the held acts in the order they were made, each by
//!   the same steps as a backend act on the primary store, unhashed.
//! - `far` is outside `state`: a restore of Hearth's database does not
//!   undo what happened on another server.
//! - No entry id crosses the edge: everything that crosses is a new entry.

use hearth_sync_core::ids::Kind;

use super::{Ent, Hearth, MountDef};

/// A change made on an outside storage's far side, waiting for Hearth's
/// scan of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FarAct {
    /// A file's bytes changed (`admin backend-change`, `backend-edit`).
    Change(String, Vec<u8>),
    /// A file or folder removed (`admin backend-delete`).
    Delete(String),
    /// A file became a folder, or the reverse (`admin backend-retype`).
    Retype(String, Vec<u8>),
    /// Renamed or moved on the far side (`admin backend-rename`).
    Rename(String, String),
}

impl Hearth {
    /// Whether a storage is outside the primary store: one of its mounts,
    /// present or not, is `external` or `remote`.
    pub(crate) fn storage_is_outside(&self, storage: &str) -> bool {
        self.state
            .mounts
            .iter()
            .any(|m| m.storage == storage && m.is_outside())
    }

    /// Whether a move or copy between these storages crosses the edge of
    /// the primary store (9.5, 9.6). Inside one outside storage a move is
    /// an ordinary move; a copy is refused there all the same (9.6 asks
    /// for the primary store on both sides), which `copy` checks itself.
    pub(crate) fn across_the_edge(&self, from: &str, to: &str) -> bool {
        from != to && (self.storage_is_outside(from) || self.storage_is_outside(to))
    }

    /// The present outside mount a path of the person's tree is in (at
    /// its top or below), if it is in one.
    #[must_use]
    pub fn outside_mount_at(&self, path: &str) -> Option<&MountDef> {
        self.split_path(path)
            .map(|(m, _)| m)
            .filter(|m| m.is_outside())
    }

    /// Whether moving an item from one path of the person's tree to
    /// another crosses the edge of the primary store: the two lie in
    /// different mounts and one of them is `external` or `remote` (9.5).
    #[must_use]
    pub fn crosses_the_edge(&self, from: &str, to: &str) -> bool {
        match (self.split_path(from), self.split_path(to)) {
            (Some((a, _)), Some((b, _))) => a.id != b.id && (a.is_outside() || b.is_outside()),
            _ => false,
        }
    }

    /// Whether a path lies below the top of an outside mount, where a
    /// backend act happens on the far side and waits for the scan.
    fn on_the_far_side(&self, path: &str) -> bool {
        self.split_path(path)
            .is_some_and(|(m, rest)| m.is_outside() && !rest.is_empty())
    }

    /// Holds a backend act made on an outside storage for the scan, and
    /// says so; false when the path is not on one (or the scan itself is
    /// applying the act, which then goes ahead).
    pub(crate) fn held_for_the_scan(&mut self, path: &str, act: impl FnOnce() -> FarAct) -> bool {
        if self.scanning || !self.on_the_far_side(path) {
            return false;
        }
        self.far.push(act());
        true
    }

    /// Whether the scanner would hash what it finds in this entry's
    /// storage: never on an outside storage (18.2: its job is off).
    pub(crate) fn scanner_hashes(&self, e: &Ent) -> bool {
        !self.storage_is_outside(&e.storage)
    }

    /// A rename or move made on the storage behind Hearth's back: the
    /// scanner finds the old place gone and something new at the new
    /// place, so it is a `deleted` marker and new entries with unknown
    /// hashes (4, `prompt`: "renames look like delete plus create"; 6.10).
    /// On an outside storage it waits for the scan. False when nothing is
    /// at `from`, it is a mount's root, or `to` has no folder or is taken.
    pub fn backend_rename(&mut self, from: &str, to: &str) -> bool {
        if self.held_for_the_scan(from, || FarAct::Rename(from.to_owned(), to.to_owned())) {
            return true;
        }
        let Some(id) = self.at_path(from) else {
            return false;
        };
        if self
            .mount_of(&self.state.entries[&id])
            .is_some_and(|m| m.root == id)
        {
            return false;
        }
        let (parent_path, name) = super::write::split_last(to);
        let Some(pid) = self.at_path(parent_path) else {
            return false;
        };
        let parent = self.state.entries[&pid].clone();
        if parent.kind != Kind::Folder
            || self.child_named(pid, name).is_some()
            || self.subtree(id).contains(&pid)
        {
            return false;
        }
        let hashed = false;
        self.copy_tree(id, &parent, name, hashed);
        self.remove_for_good(id);
        true
    }

    /// Hearth scans its outside storages: every far-side act since the
    /// last scan reaches its entries, in order. Returns how many could be
    /// carried out (one whose path the far side no longer had, because an
    /// earlier act took it, does nothing).
    pub fn scan_outside(&mut self) -> usize {
        let acts = std::mem::take(&mut self.far);
        self.scanning = true;
        let mut done = 0;
        for act in acts {
            let ok = match act {
                FarAct::Change(p, b) => self.backend_change(&p, b),
                FarAct::Delete(p) => self.backend_delete(&p),
                FarAct::Retype(p, b) => self.backend_retype(&p, b),
                FarAct::Rename(a, b) => self.backend_rename(&a, &b),
            };
            done += usize::from(ok);
        }
        self.scanning = false;
        done
    }

    /// How many far-side acts wait for the scan.
    #[must_use]
    pub fn far_side_waiting(&self) -> usize {
        self.far.len()
    }

    /// The web app's move of an entry across the edge of the primary
    /// store, which Hearth carries out itself as a copy and a removal
    /// (6.10: "gone `deleted` there, upserts with new ids here").
    pub(crate) fn web_move_across(&mut self, id: u64, parent: &Ent, name: &str) {
        // The web app copies what Hearth holds: a known hash goes with it.
        let hashed = true;
        self.copy_tree(id, parent, name, hashed);
        self.remove_for_good(id);
    }

    /// Makes a copy of an entry and everything below it in `parent`
    /// under `name`, every one a new entry with a new id. A file's hash is
    /// the source's when `hashed` (Hearth knew the bytes it copied), else
    /// unknown (the scanner found it, 18.2).
    fn copy_tree(&mut self, id: u64, parent: &Ent, name: &str, hashed: bool) {
        let src = self.state.entries[&id].clone();
        let made = self.commit_create(
            parent,
            name,
            src.kind,
            src.bytes.clone(),
            src.mtime_us,
            src.exec,
        );
        let Some(new) = made.id.0.parse::<u64>().ok() else {
            return;
        };
        if let Some(n) = self.state.entries.get_mut(&new)
            && n.kind == Kind::File
        {
            n.hash = if hashed { src.hash } else { None };
        }
        if src.kind == Kind::Folder {
            let into = self.state.entries[&new].clone();
            let mut kids = self.children(id);
            kids.sort_unstable();
            for k in kids {
                let child_name = self.state.entries[&k].name.clone();
                self.copy_tree(k, &into, &child_name, hashed);
            }
        }
    }
}
