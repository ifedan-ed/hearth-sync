//! The writing half of the contract: the rules every write obeys
//! (sync-api.md 8), the write operations (9), names (13), and the web
//! user's changes, which go through the same commit steps (8.6: every
//! door ends in one place) without the sync API's conditions.
//!
//! Invariants:
//!
//! - Each operation checks, then commits in one go: a refused write
//!   changes nothing (no number taken, no version made, no marker left),
//!   which is 8.2's "atomic, each one" in a single-threaded server.
//! - A commit step takes its numbers from the storage the change lands
//!   in, gives a file a new etag whenever its content, name or place
//!   changes (1.7, 18.3), and leaves exactly the markers 6.2 and 6.3 ask
//!   for: one per departing entry, one for a move inside a mount.
//! - The checks of one operation run in the order the contract's error
//!   table gives them; where the contract gives no order, "already there"
//!   and the conditions come before rights and standing refusals.
//! - Rights are per mount (5.2). There is no refusal of rights on one
//!   path: a revoked right is a mount whose `perms` changed, with the
//!   tag (`Hearth::revoke_rights`).
//! - A content removed for good (no trash or versions on that mount) is
//!   noted in `gone_for_good`, whoever removed it.
//! - A content a write puts into an entry's versions or its trash is
//!   recorded under that entry's id in `HearthState::kept`, at the commit
//!   step, whichever door the write came through; nothing else writes
//!   that record.

use hearth_sync_core::ids::{Cursor, Hash, Kind, RemoteId};
use hearth_sync_core::remote::{
    Details, Entry, FileCondition, GoneReason, Lock, MoveCondition, MoveRequest, RemoteError,
    RemoteResult,
};
use unicode_normalization::{UnicodeNormalization, is_nfc};

use super::{Ent, FarAct, Hearth, Refusal, refuse, refuse0, removal_reason, rid};

/// The rights bits (sync-api.md 5.2; reading, 1, is never refused here):
/// replace content.
pub(crate) const UPDATE: u32 = 2;
/// Create, be a move's target.
pub(crate) const CREATE: u32 = 4;
/// Delete, be a move's source.
pub(crate) const DELETE: u32 = 8;

/// Section 13: why Hearth refuses a name, if it does.
pub fn name_refusal(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("empty");
    }
    if !is_nfc(name) {
        return Some("not_nfc");
    }
    if name == "." || name == ".." {
        return Some("dot");
    }
    if name.len() > super::sim_limits().name_bytes_max {
        return Some("too_long");
    }
    if name.contains('/') || name.contains('\\') {
        return Some("separator");
    }
    if name.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}') {
        return Some("control");
    }
    if name.chars().all(char::is_whitespace) {
        return Some("blank");
    }
    let lower = name.to_lowercase();
    if lower == ".htaccess" || lower == ".part" {
        return Some("reserved");
    }
    None
}

fn name_error(reason: &str) -> RemoteError {
    refuse(
        422,
        "name_refused",
        Details {
            reason: Some(reason.to_owned()),
            ..Details::default()
        },
    )
}

/// What a write is: the refusals that apply to it differ.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteKind {
    /// New bytes arrive (create, replace, copy, an upload's finish).
    Content,
    /// A name or place only, of one entry (mkdir, a file's move or
    /// delete).
    Place,
    /// A folder is moved or deleted with all it holds: a lock anywhere
    /// below it stands in the way too (9.5 and 9.7: "the entry or
    /// anything below it").
    Subtree,
}

fn locked() -> RemoteError {
    refuse(
        423,
        "locked",
        Details {
            lock: Some(Lock {
                kind: "webdav".into(),
                by: "ada".into(),
                until_us: None,
            }),
            ..Details::default()
        },
    )
}

/// How a move judges which storage a folder's number is of
/// (`Hearth::number_of_its_storage`).
pub(crate) enum Numbers<'a> {
    /// By the epochs its header names, if it has one: a request through the
    /// door.
    Of(Option<&'a [String]>),
    /// Not at all: the server's own tests, which have no door.
    #[cfg(test)]
    NotAsked,
}

impl Hearth {
    /// The refusal standing in the way of a write at a path, if any: one
    /// on the path or on a folder above it, and for a folder's move or
    /// delete a lock anywhere below it.
    pub(crate) fn refusal_at(&self, path: &str, kind: WriteKind) -> Option<RemoteError> {
        for (p, r) in &self.refused {
            let covers = path == p || path.starts_with(&format!("{p}/"));
            let below = kind == WriteKind::Subtree && p.starts_with(&format!("{path}/"));
            match r {
                Refusal::Locked if covers || below => return Some(locked()),
                Refusal::Infected if covers && kind == WriteKind::Content => {
                    return Some(refuse0(422, "infected"));
                }
                Refusal::ScanUnavailable if covers && kind == WriteKind::Content => {
                    let mut e = refuse0(503, "scan_unavailable");
                    if let RemoteError::Api(a) = &mut e {
                        a.retry_after_s = Some(60);
                    }
                    return Some(e);
                }
                Refusal::Quota if covers && kind == WriteKind::Content => {
                    let storage = self
                        .split_path(path)
                        .map_or("home:1", |(m, _)| m.storage.as_str());
                    return Some(super::over_quota(storage));
                }
                _ => {}
            }
        }
        None
    }

    /// Bytes the home mount holds (what the quota counts).
    fn used(&self) -> u64 {
        self.state
            .entries
            .values()
            .filter(|e| e.storage == "home:1" && e.kind == Kind::File)
            .map(|e| e.bytes.len() as u64)
            .sum()
    }

    /// 507 when `adding` more bytes would exceed the quota of `storage`.
    pub(crate) fn quota_check(&self, storage: &str, adding: u64) -> RemoteResult<()> {
        match self.quota {
            Some(q) if storage == "home:1" && self.used().saturating_add(adding) > q => {
                Err(super::over_quota(storage))
            }
            _ => Ok(()),
        }
    }

    /// The mount's rights allow `bits` for the entry's storage.
    pub(crate) fn rights(&self, storage: &str, bits: u32) -> RemoteResult<()> {
        let ok = self
            .state
            .mounts
            .iter()
            .any(|m| m.storage == storage && m.present && m.perms & bits == bits);
        if ok {
            Ok(())
        } else {
            Err(refuse0(403, "no_permission"))
        }
    }

    fn precondition(&self, failed: &str, e: &Ent) -> RemoteError {
        refuse(
            412,
            "precondition",
            Details {
                failed: Some(failed.to_owned()),
                entry: Some(self.wire(e)),
                ..Details::default()
            },
        )
    }

    /// Checks a file condition against the file as it is now (8.1).
    pub(crate) fn file_condition(&self, e: &Ent, c: &FileCondition) -> RemoteResult<()> {
        match c {
            FileCondition::IfMatch(t) => {
                if e.etag.as_deref() == Some(t.0.as_str()) {
                    Ok(())
                } else {
                    Err(self.precondition("ifMatch", e))
                }
            }
            FileCondition::IfHash(h) => match e.hash {
                None => Err(refuse(
                    409,
                    "hash_unknown",
                    Details {
                        entry: Some(self.wire(e)),
                        ..Details::default()
                    },
                )),
                Some(x) if x == *h => Ok(()),
                Some(_) => Err(self.precondition("ifHash", e)),
            },
        }
    }

    /// The folder a create or move puts something in, checked.
    pub(crate) fn target_folder(&self, parent: &RemoteId) -> RemoteResult<Ent> {
        let p = self.live(parent).ok_or_else(|| refuse0(404, "not_found"))?;
        if p.kind != Kind::Folder {
            return Err(refuse(
                409,
                "not_folder",
                Details {
                    entry: Some(self.wire(p)),
                    ..Details::default()
                },
            ));
        }
        Ok(p.clone())
    }

    /// The live entry named exactly `name` in a folder.
    pub(crate) fn child_named(&self, folder: u64, name: &str) -> Option<&Ent> {
        self.children(folder)
            .into_iter()
            .map(|c| &self.state.entries[&c])
            .find(|e| e.name == name)
    }

    /// What holds `name` in a folder (13, and 4 since changelog (o)): the
    /// live entry of that name, or else the root entry of a mount placed
    /// in that folder under that name. Files, folders and the mounts placed
    /// in a folder share one namespace; a write onto a mount's name is
    /// refused 409 `exists` with the mount's root as `details.entry`.
    /// Names compare exactly after NFC, the form a mount's name is stored
    /// in (the sync API refuses any other; the web normalises to it).
    pub(crate) fn name_holder(&self, folder: u64, name: &str) -> Option<&Ent> {
        self.child_named(folder, name).or_else(|| {
            self.mount_placed(folder, name)
                .map(|m| &self.state.entries[&m.root])
        })
    }

    /// Whether the entry is the root of the person's home mount (contract
    /// (p): where an "end-to-end required" policy refuses a plain folder).
    pub(crate) fn is_home_root(&self, e: &Ent) -> bool {
        self.mount_of(e)
            .is_some_and(|m| m.kind == "home" && m.root == e.id)
    }

    /// The present mount placed in `folder` under `name`, if any
    /// (changelog (o): a mount's path is a name in the folder that holds
    /// it).
    pub(crate) fn mount_placed(&self, folder: u64, name: &str) -> Option<&super::MountDef> {
        let name: String = name.nfc().collect();
        self.state
            .mounts
            .iter()
            .filter(|m| m.present && !m.path.is_empty())
            .find(|m| {
                let (holder, own) = split_last(&m.path);
                own == name && self.at_path(holder) == Some(folder)
            })
    }

    fn exists_error(&self, e: &Ent) -> RemoteError {
        refuse(
            409,
            "exists",
            Details {
                entry: Some(self.wire(e)),
                ..Details::default()
            },
        )
    }

    /// Everything a create in `parent` under `name` must pass before any
    /// byte counts (9.1, 9.4, 10.1).
    pub(crate) fn create_checks(
        &self,
        parent: &RemoteId,
        name: &str,
        kind: WriteKind,
        size: u64,
    ) -> RemoteResult<Ent> {
        let p = self.target_folder(parent)?;
        if let Some(r) = name_refusal(name) {
            return Err(name_error(r));
        }
        self.rights(&p.storage, CREATE)?;
        if let Some(e) = self.name_holder(p.id, name) {
            return Err(self.exists_error(e));
        }
        let path = format!("{}/{name}", self.path_of(p.id).unwrap_or_default());
        if let Some(err) = self.refusal_at(path.trim_start_matches('/'), kind) {
            return Err(err);
        }
        if kind == WriteKind::Content {
            self.quota_check(&p.storage, size)?;
        }
        Ok(p)
    }

    /// Makes a new entry (the commit step every door shares).
    pub(crate) fn commit_create(
        &mut self,
        parent: &Ent,
        name: &str,
        kind: Kind,
        bytes: Vec<u8>,
        mtime_us: i64,
        exec: bool,
    ) -> Entry {
        let id = self.new_id();
        let seq = self.next_seq(&parent.storage);
        let etag = (kind == Kind::File).then(|| self.new_etag(&bytes));
        let e = Ent {
            id,
            storage: parent.storage.clone(),
            parent: Some(parent.id),
            name: name.to_owned(),
            kind,
            hash: (kind == Kind::File).then(|| Hash::of(&bytes)),
            bytes,
            etag,
            mtime_us,
            exec,
            seq,
            placed_seq: None,
            trashed: false,
            trash_top: false,
        };
        self.state.entries.insert(id, e);
        self.touch(id);
        self.wire(&self.state.entries[&id])
    }

    /// Replaces a file's bytes (the commit step every door shares). The
    /// replaced content becomes a version where the mount keeps them. A
    /// write that changes nothing changes nothing (9.2).
    pub(crate) fn commit_replace(
        &mut self,
        id: u64,
        bytes: Vec<u8>,
        mtime_us: i64,
        exec: Option<bool>,
    ) -> Entry {
        let e = self.state.entries[&id].clone();
        let hash = Hash::of(&bytes);
        let exec = exec.unwrap_or(e.exec);
        if e.hash == Some(hash) && e.mtime_us == mtime_us && e.exec == exec {
            return self.wire(&e);
        }
        let content_changed = e.hash != Some(hash) || e.bytes != bytes;
        let keeps = self.mount_of(&e).is_some_and(|m| m.versions);
        if content_changed && keeps {
            self.state.versions.insert(Hash::of(&e.bytes));
            self.state
                .kept
                .entry(id)
                .or_default()
                .insert(Hash::of(&e.bytes));
        } else if content_changed {
            self.gone_for_good.push(Hash::of(&e.bytes));
        }
        let seq = self.next_seq(&e.storage);
        let etag = self.new_etag(&bytes);
        self.touch(id);
        let n = self.state.entries.get_mut(&id).expect("checked above");
        n.bytes = bytes;
        n.hash = Some(hash);
        n.mtime_us = mtime_us;
        n.exec = exec;
        n.seq = seq;
        n.etag = Some(etag);
        self.wire(&self.state.entries[&id])
    }

    /// Moves or renames, keeping the id, also into another storage of the
    /// primary store (9.5): the old mount is given one `moved` marker, the
    /// new one an upsert; a move inside a mount leaves an inner marker
    /// with the entry's new number (6.2, 6.3).
    pub(crate) fn commit_move(&mut self, id: u64, parent: &Ent, name: &str) -> Entry {
        let e = self.state.entries[&id].clone();
        let cross = e.storage != parent.storage;
        if cross {
            let ids = self.subtree(id);
            let old = self.next_seq(&e.storage);
            self.mark(&e.storage, id, old, GoneReason::Moved, false);
            for i in &ids {
                if let Some(x) = self.state.entries.get_mut(i) {
                    x.storage.clone_from(&parent.storage);
                }
            }
        }
        let seq = self.next_seq(&parent.storage);
        if !cross {
            self.mark(&e.storage, id, seq, GoneReason::Moved, true);
        }
        let etag = (e.kind == Kind::File).then(|| self.new_etag(&e.bytes));
        // Into another folder: what it brings is put there (plan 3.5:
        // "a node moved into a folder that the other side deleted
        // survives"); a rename in its own folder changes nothing it holds.
        if e.parent != Some(parent.id) {
            for i in self.subtree(id) {
                self.touch(i);
            }
        }
        let n = self.state.entries.get_mut(&id).expect("checked above");
        n.parent = Some(parent.id);
        name.clone_into(&mut n.name);
        n.seq = seq;
        if etag.is_some() {
            n.etag = etag;
        }
        if n.kind == Kind::Folder {
            n.placed_seq = Some(seq);
        }
        if cross {
            // R23: numbers never cross storages. Everything the move
            // carries takes new numbers in the new storage, consecutive
            // (which entry gets which is not specified: here in id
            // order), so the arrivals come through the feed above every
            // cursor made before the move. `list` is still set on the
            // folder.
            let below: Vec<u64> = self.subtree(id).into_iter().skip(1).collect();
            for i in below {
                let n = self.next_seq(&parent.storage);
                if let Some(x) = self.state.entries.get_mut(&i) {
                    x.seq = n;
                }
            }
        }
        self.wire(&self.state.entries[&id])
    }

    /// Removes an entry with everything below it: to the trash where the
    /// mount has one, else for good (9.7). One number, one marker (for the
    /// entry itself; 6.10).
    pub(crate) fn commit_remove(&mut self, id: u64) -> GoneReason {
        let e = self.state.entries[&id].clone();
        let trash = self.mount_of(&e).is_some_and(|m| m.trash);
        let reason = removal_reason(trash);
        let ids = self.subtree(id);
        let seq = self.next_seq(&e.storage);
        self.mark(&e.storage, id, seq, reason, false);
        for i in &ids {
            if trash {
                if let Some(x) = self.state.entries.get_mut(i) {
                    x.trashed = true;
                    x.trash_top = *i == id;
                    if x.kind == Kind::File {
                        let hash = Hash::of(&x.bytes);
                        self.state.kept.entry(*i).or_default().insert(hash);
                    }
                }
            } else if let Some(x) = self.state.entries.remove(i)
                && x.kind == Kind::File
            {
                self.gone_for_good.push(Hash::of(&x.bytes));
            }
        }
        reason
    }

    /// Puts a trashed entry back where it was, with everything that went
    /// to the trash with it (6.2: one number, for itself; 6.10: an upsert
    /// of the same id, a folder with `list`).
    pub(crate) fn commit_restore(&mut self, id: u64) {
        let storage = self.state.entries[&id].storage.clone();
        let seq = self.next_seq(&storage);
        let mut ids = vec![id];
        let mut i = 0;
        while i < ids.len() {
            let parent = ids[i];
            ids.extend(
                self.state
                    .entries
                    .values()
                    .filter(|e| e.parent == Some(parent) && e.trashed && !e.trash_top)
                    .map(|e| e.id),
            );
            i += 1;
        }
        for i in ids {
            self.touch(i);
            if let Some(x) = self.state.entries.get_mut(&i) {
                x.trashed = false;
                x.trash_top = false;
            }
        }
        let n = self
            .state
            .entries
            .get_mut(&id)
            .expect("named by the caller");
        n.seq = seq;
        if n.kind == Kind::Folder {
            n.placed_seq = Some(seq);
        }
    }

    // ----- the sync API's writes -----------------------------------------

    /// 9.1.
    pub(crate) fn create_file(
        &mut self,
        parent: &RemoteId,
        name: &str,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        exec: bool,
    ) -> RemoteResult<Entry> {
        if body.len() as u64 > super::sim_limits().body_max {
            return Err(refuse0(413, "too_large"));
        }
        let p = self.create_checks(parent, name, WriteKind::Content, body.len() as u64)?;
        if Hash::of(body) != hash {
            return Err(refuse0(422, "hash_mismatch"));
        }
        Ok(self.commit_create(&p, name, Kind::File, body.to_vec(), mtime_us, exec))
    }

    /// The checks of a replace before any byte counts (9.2, 10.1).
    pub(crate) fn replace_checks(
        &self,
        id: &RemoteId,
        c: &FileCondition,
        size: u64,
    ) -> RemoteResult<Ent> {
        let e = self
            .live(id)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        if e.kind == Kind::Folder {
            return Err(refuse0(409, "is_folder"));
        }
        self.rights(&e.storage, UPDATE)?;
        self.file_condition(&e, c)?;
        if let Some(err) =
            self.refusal_at(&self.path_of(e.id).unwrap_or_default(), WriteKind::Content)
        {
            return Err(err);
        }
        self.quota_check(&e.storage, size.saturating_sub(e.bytes.len() as u64))?;
        Ok(e)
    }

    /// 9.2.
    pub(crate) fn replace(
        &mut self,
        id: &RemoteId,
        c: &FileCondition,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
    ) -> RemoteResult<Entry> {
        if body.len() as u64 > super::sim_limits().body_max {
            return Err(refuse0(413, "too_large"));
        }
        let e = self.replace_checks(id, c, body.len() as u64)?;
        if Hash::of(body) != hash {
            return Err(refuse0(422, "hash_mismatch"));
        }
        Ok(self.commit_replace(e.id, body.to_vec(), mtime_us, None))
    }

    /// 9.4: two devices making one folder make one folder.
    pub(crate) fn make_folder(&mut self, parent: &RemoteId, name: &str) -> RemoteResult<Entry> {
        let p = self.create_checks(parent, name, WriteKind::Place, 0)?;
        // Contract (p): under an "end-to-end required" policy a plain
        // folder directly in the person's home root is refused; one inside
        // another folder, or in a share, is not. Nothing changes.
        if self.e2ee_required() && self.is_home_root(&p) {
            return Err(refuse0(403, "e2ee_required"));
        }
        let now = self.time.now_us();
        Ok(self.commit_create(&p, name, Kind::Folder, Vec::new(), now, false))
    }

    /// Changelog (x): a folder's number that equals the entry's is of the
    /// storage the folder is in now only when the request names that
    /// storage's epoch. Each storage counts its own changes, so the number
    /// the folder had where it came from may be the same by chance (seed
    /// 217183).
    fn number_of_its_storage(&self, e: &Ent, numbers: &Numbers<'_>) -> RemoteResult<()> {
        match numbers {
            #[cfg(test)]
            Numbers::NotAsked => Ok(()),
            Numbers::Of(None) => Err(refuse(
                428,
                "precondition_required",
                Details {
                    condition: Some("epoch".to_owned()),
                    ..Details::default()
                },
            )),
            Numbers::Of(Some(named)) => {
                let here = self.state.storages.get(&e.storage).map(|s| &s.epoch);
                if here.is_some_and(|epoch| named.contains(epoch)) {
                    Ok(())
                } else {
                    Err(self.precondition("ifSeq", e))
                }
            }
        }
    }

    /// 9.5.
    #[cfg(test)]
    pub(crate) fn move_entry(&mut self, id: &RemoteId, req: &MoveRequest) -> RemoteResult<Entry> {
        self.move_with(id, req, None, &Numbers::NotAsked)
    }

    /// 9.5 with `replace`: the moved entry takes the place of the file
    /// `replace.id` under the occupant's condition, which goes to the trash
    /// (or is removed where there is none) in the same critical section.
    /// The engine never sends it (the core's `MoveRequest` has no
    /// `replace`), so no request of the link reaches it; it is here so the
    /// door's answers onto a mount's top are the contract's (changelog (o):
    /// `replace.id` a mount's root stays 403 `mount_root`). Built for the
    /// server's tests alone, since no request of the link can carry it.
    #[cfg(test)]
    pub(crate) fn move_replacing(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        replace: &RemoteId,
        condition: &FileCondition,
    ) -> RemoteResult<Entry> {
        self.move_with(id, req, Some((replace, condition)), &Numbers::NotAsked)
    }

    /// `move_entry` and `move_replacing`: one set of checks, one commit.
    #[allow(clippy::too_many_lines)] // 9.5's checks in the contract's order, then the commit
    pub(super) fn move_with(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        replace: Option<(&RemoteId, &FileCondition)>,
        numbers: &Numbers<'_>,
    ) -> RemoteResult<Entry> {
        // 403 `mount_root`: the entry, or `replace.id`, is a mount's root.
        if let Some((r, _)) = replace
            && let Some(x) = self.live(r)
            && self.mount_of(x).is_some_and(|m| m.root == x.id)
        {
            return Err(refuse0(403, "mount_root"));
        }
        let e = self
            .live(id)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        if self.mount_of(&e).is_some_and(|m| m.root == e.id) {
            return Err(refuse0(403, "mount_root"));
        }
        // Changelog (v): a kept folder is neither moved nor renamed,
        // judged before the target, the conditions and the locks.
        if self.kept.contains(&e.id) {
            return Err(refuse0(403, "kept_folder"));
        }
        let target = self
            .live(&req.parent)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        // Already there: done, whatever the conditions say (8.5).
        if e.parent == Some(target.id) && e.name == req.name {
            return Ok(self.wire(&e));
        }
        if target.kind != Kind::Folder {
            return Err(refuse0(409, "not_folder"));
        }
        match (&req.condition, e.kind) {
            (MoveCondition::File(c), Kind::File) => self.file_condition(&e, c)?,
            (MoveCondition::Folder(seq), Kind::Folder) => {
                if *seq != e.seq {
                    return Err(self.precondition("ifSeq", &e));
                }
                self.number_of_its_storage(&e, numbers)?;
            }
            _ => return Err(refuse0(428, "precondition_required")),
        }
        if e.kind == Kind::Folder && self.subtree(e.id).contains(&target.id) {
            return Err(refuse0(409, "into_itself"));
        }
        // To or from external or remote storage the client does the move
        // itself, as a copy there and a delete here (9.5).
        if self.across_the_edge(&e.storage, &target.storage) {
            return Err(refuse0(409, "cross_storage"));
        }
        if let Some(r) = name_refusal(&req.name) {
            return Err(name_error(r));
        }
        self.rights(&e.storage, DELETE)?;
        self.rights(&target.storage, CREATE)?;
        let occupant = match replace {
            None => {
                if let Some(x) = self.name_holder(target.id, &req.name) {
                    return Err(self.exists_error(x));
                }
                None
            }
            Some((r, c)) => Some(self.replace_checks_of_move(&e, &target, &req.name, r, c)?),
        };
        let from = self.path_of(e.id).unwrap_or_default();
        let moved = if e.kind == Kind::Folder {
            WriteKind::Subtree
        } else {
            WriteKind::Place
        };
        // 9.5's 423: "the entry, the occupant, or for a folder anything
        // below it". A lock counts at the target only through the entry
        // that holds the name there (`replace`); a lock the operator set
        // on a name nothing holds stops no move to it (quick seed 20387 on
        // 2f0eff8: a refusal set at the name a device's rename was about
        // to give, answered 423 to that move).
        let at_occupant = |o: u64| {
            self.path_of(o)
                .and_then(|p| self.refusal_at(p.trim_start_matches('/'), WriteKind::Place))
        };
        if let Some(err) = self
            .refusal_at(&from, moved)
            .or_else(|| occupant.and_then(at_occupant))
        {
            return Err(err);
        }
        if e.kind == Kind::File && e.storage != target.storage {
            self.quota_check(&target.storage, e.bytes.len() as u64)?;
        }
        if let Some(o) = occupant {
            self.commit_remove(o);
        }
        Ok(self.commit_move(e.id, &target, &req.name))
    }

    /// 9.5's checks of `replace`: the occupant of the name must be the file
    /// `replace.id` and its condition must hold. Returns the occupant.
    fn replace_checks_of_move(
        &self,
        e: &Ent,
        target: &Ent,
        name: &str,
        replace: &RemoteId,
        c: &FileCondition,
    ) -> RemoteResult<u64> {
        let failed = |what: &str, x: Option<&Ent>| {
            refuse(
                412,
                "precondition",
                Details {
                    failed: Some(what.to_owned()),
                    entry: x.map(|x| self.wire(x)),
                    ..Details::default()
                },
            )
        };
        // Changelog (o): any move that would put an entry under a mount's
        // name is 409 `exists` naming the mount's root, `replace` or not
        // (review 2026-12-01 P10; `replace.id` the root itself is 403
        // `mount_root`, above).
        if let Some(m) = self.mount_placed(target.id, name) {
            return Err(self.exists_error(&self.state.entries[&m.root]));
        }
        // The name free after all: 412 `replace.id` with no entry.
        let Some(o) = self.child_named(target.id, name) else {
            return Err(failed("replace.id", None));
        };
        if rid(o.id) != *replace {
            return Err(failed("replace.id", Some(o)));
        }
        // Folders merge, they do not overwrite.
        if o.kind == Kind::Folder || e.kind == Kind::Folder {
            return Err(refuse0(409, "is_folder"));
        }
        self.file_condition(o, c).map_err(|err| match c {
            FileCondition::IfMatch(_) => failed("replace.ifMatch", Some(o)),
            FileCondition::IfHash(_) if matches!(&err, RemoteError::Api(a) if a.status == 412) => {
                failed("replace.ifHash", Some(o))
            }
            FileCondition::IfHash(_) => err,
        })?;
        Ok(o.id)
    }

    /// 9.6.
    pub(crate) fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
    ) -> RemoteResult<Entry> {
        let src = self
            .live(id)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        if src.kind == Kind::Folder {
            return Err(refuse0(409, "is_folder"));
        }
        self.file_condition(&src, &FileCondition::IfHash(if_hash))?;
        let p = self.create_checks(parent, name, WriteKind::Content, src.bytes.len() as u64)?;
        // Source and target must be in the primary store (9.6).
        if self.storage_is_outside(&src.storage) || self.storage_is_outside(&p.storage) {
            return Err(refuse0(409, "cross_storage"));
        }
        Ok(self.commit_create(
            &p,
            name,
            Kind::File,
            src.bytes.clone(),
            src.mtime_us,
            src.exec,
        ))
    }

    fn removal_checks(&self, e: &Ent) -> RemoteResult<()> {
        if self.mount_of(e).is_some_and(|m| m.root == e.id) {
            return Err(refuse0(403, "mount_root"));
        }
        // Changelog (v): a kept folder, before rights, locks and the
        // conditions (Hearth's delete.go judges it first).
        if self.kept.contains(&e.id) {
            return Err(refuse0(403, "kept_folder"));
        }
        self.rights(&e.storage, DELETE)?;
        let removed = if e.kind == Kind::Folder {
            WriteKind::Subtree
        } else {
            WriteKind::Place
        };
        if let Some(err) = self.refusal_at(&self.path_of(e.id).unwrap_or_default(), removed) {
            return Err(err);
        }
        Ok(())
    }

    /// 9.7, a file.
    pub(crate) fn delete_file(
        &mut self,
        id: &RemoteId,
        c: &FileCondition,
    ) -> RemoteResult<GoneReason> {
        let e = self
            .live(id)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        if e.kind == Kind::Folder {
            return Err(refuse0(428, "precondition_required"));
        }
        self.removal_checks(&e)?;
        self.file_condition(&e, c)?;
        Ok(self.commit_remove(e.id))
    }

    /// 9.7, a folder: only if nothing at or below it has a number above the
    /// cursor's; an expired or foreign cursor is 412, never 410.
    pub(crate) fn delete_folder(
        &mut self,
        id: &RemoteId,
        cursor: &Cursor,
    ) -> RemoteResult<GoneReason> {
        let e = self
            .live(id)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        if e.kind == Kind::File {
            return Err(refuse0(428, "precondition_required"));
        }
        self.removal_checks(&e)?;
        let Some(m) = self.mount_of(&e).map(|m| m.id.clone()) else {
            return Err(refuse0(404, "not_found"));
        };
        let unchanged = match self.check_cursor(&m, cursor) {
            Ok(f) => self
                .subtree(e.id)
                .iter()
                .all(|i| self.state.entries[i].seq <= f.seq),
            Err(_) => false,
        };
        if !unchanged {
            return Err(self.precondition("unchangedSince", &e));
        }
        Ok(self.commit_remove(e.id))
    }

    // ----- the web user (a person in Hearth's web app) ---------------------

    /// The web user writes a file at a path, new or replacing (`WebDAV` and
    /// the web app normalise names to NFC: sync-api.md 16). False when it
    /// cannot be done (no folder there, a folder at the name, a name
    /// Hearth refuses).
    pub fn web_write(&mut self, path: &str, bytes: Vec<u8>, create_only: bool) -> bool {
        let path: String = path.nfc().collect();
        let now = self.time.now_us();
        if let Some(id) = self.at_path(&path) {
            if create_only || self.state.entries[&id].kind != Kind::File {
                return false;
            }
            self.commit_replace(id, bytes, now, None);
            return true;
        }
        let (parent_path, name) = split_last(&path);
        let Some(pid) = self.at_path(parent_path) else {
            return false;
        };
        let p = self.state.entries[&pid].clone();
        if self.web_refuses_in(&p, name, Kind::File) {
            return false;
        }
        self.commit_create(&p, name, Kind::File, bytes, now, false);
        true
    }

    /// The web user makes a folder.
    pub fn web_mkdir(&mut self, path: &str) -> bool {
        let path: String = path.nfc().collect();
        if self.at_path(&path).is_some() {
            return false;
        }
        let (parent_path, name) = split_last(&path);
        let Some(pid) = self.at_path(parent_path) else {
            return false;
        };
        let p = self.state.entries[&pid].clone();
        if self.web_refuses_in(&p, name, Kind::Folder) {
            return false;
        }
        let now = self.time.now_us();
        self.commit_create(&p, name, Kind::Folder, Vec::new(), now, false);
        true
    }

    /// Whether the web refuses to make an item of `kind` called `name` in
    /// the folder `p`: `p` is not a folder, Hearth refuses the name, or
    /// (contract (p)) a plain folder directly in home's root under an
    /// "end-to-end required" policy, as the sync API does.
    fn web_refuses_in(&self, p: &Ent, name: &str, kind: Kind) -> bool {
        p.kind != Kind::Folder
            || name_refusal(name).is_some()
            || (kind == Kind::Folder && self.e2ee_required() && self.is_home_root(p))
    }

    /// The web user turns a file into a folder, or a folder into a file
    /// holding `bytes`, at one path: the entry is deleted and the other
    /// kind made in its place. All or nothing: false, with nothing
    /// changed, when the deletion or the making would be refused. Done
    /// halfway, a refused making would leave the entry deleted while the
    /// act counts as not carried out, and every judge that follows the
    /// acts (the model's among them) would still expect the entry's
    /// content on Hearth (quick 20691 on c176228: a file retyped into a
    /// folder in home's root under an "end-to-end required" policy).
    pub fn web_retype(&mut self, path: &str, bytes: Vec<u8>) -> bool {
        let path: String = path.nfc().collect();
        let Some(id) = self.at_path(&path) else {
            return false;
        };
        let e = &self.state.entries[&id];
        let to = match e.kind {
            Kind::File => Kind::Folder,
            Kind::Folder => Kind::File,
        };
        let Some(p) = e.parent.map(|pid| self.state.entries[&pid].clone()) else {
            return false;
        };
        if self.web_refuses_in(&p, split_last(&path).1, to) || !self.web_delete(&path) {
            return false;
        }
        let made = match to {
            Kind::Folder => self.web_mkdir(&path),
            Kind::File => self.web_write(&path, bytes, true),
        };
        debug_assert!(made, "checked before the deletion");
        made
    }

    /// The web user renames or moves (also between mounts, keeping the id).
    /// A mount's top renamed is the person moving the mount (contract (o),
    /// `mount_move`): the same change of its path as `admin mount-move`.
    pub fn web_rename(&mut self, from: &str, to: &str) -> bool {
        let to: String = to.nfc().collect();
        let Some(id) = self.at_path(from) else {
            return false;
        };
        if let Some(m) = self
            .mount_of(&self.state.entries[&id])
            .filter(|m| m.root == id)
            .map(|m| m.name.clone())
        {
            return !from.is_empty() && self.mount_move(&m, &to);
        }
        let (parent_path, name) = split_last(&to);
        let Some(pid) = self.at_path(parent_path) else {
            return false;
        };
        let p = self.state.entries[&pid].clone();
        if p.kind != Kind::Folder
            || name_refusal(name).is_some()
            || self.subtree(id).contains(&pid)
            || self.name_holder(pid, name).is_some_and(|x| x.id != id)
        {
            return false;
        }
        if self.across_the_edge(&self.state.entries[&id].storage, &p.storage) {
            self.web_move_across(id, &p, name);
        } else {
            self.commit_move(id, &p, name);
        }
        true
    }

    /// The web user deletes a file or a folder with all it holds.
    pub fn web_delete(&mut self, path: &str) -> bool {
        let Some(id) = self.at_path(path) else {
            return false;
        };
        if self
            .mount_of(&self.state.entries[&id])
            .is_some_and(|m| m.root == id)
        {
            return false;
        }
        self.commit_remove(id);
        true
    }

    /// The web user restores from the trash the entry that was deleted at
    /// this path (the newest, if several were). False when none is in the
    /// trash or its folder is gone (the simulated web restores only into a
    /// folder that is there: docs/sim.md, "Not simulated").
    ///
    /// Contract (r), section 4: a restore whose own name is held, by an
    /// entry or by a mount, takes its restored name in the same folder
    /// (`restored_name`); if that is held too, it is refused 409 `exists`
    /// and changes nothing (false here: the web's refusal), and no further
    /// name is tried.
    pub fn web_restore(&mut self, path: &str) -> bool {
        let (parent_path, name) = split_last(path);
        let Some(pid) = self.at_path(parent_path) else {
            return false;
        };
        let Some(id) = self
            .state
            .entries
            .values()
            .filter(|e| e.trashed && e.trash_top && e.parent == Some(pid) && e.name == name)
            .map(|e| e.id)
            .max()
        else {
            return false;
        };
        if self.name_holder(pid, name).is_some() {
            let other = self.restored_name(self.state.entries[&id].kind, name);
            if self.name_holder(pid, &other).is_some() {
                return false;
            }
            if let Some(e) = self.state.entries.get_mut(&id) {
                e.name = other;
            }
        }
        self.commit_restore(id);
        true
    }

    /// The name a restore takes when its own is held (contract (r),
    /// section 4): `<stem> (restored YYYY-MM-DD HH.MM)<ext>`, `<ext>` a
    /// file's name from its last dot when that dot is not the first
    /// character (a folder's name is all stem), the time the minute the
    /// server takes the restore in the server's local time zone. The
    /// simulated server's zone is UTC (an assumption the contract leaves
    /// to the server's process; docs/sim.md), and its clock is the world's,
    /// so a seed gives the same name every run (I13).
    pub(crate) fn restored_name(&self, kind: Kind, name: &str) -> String {
        let (stem, ext) = match kind {
            Kind::Folder => (name, ""),
            Kind::File => stem_and_ext(name),
        };
        format!("{stem} (restored {}){ext}", minute_text(self.time.now_us()))
    }

    /// The web user copies a file.
    pub fn web_copy(&mut self, from: &str, to: &str) -> bool {
        let Some(id) = self.at_path(from) else {
            return false;
        };
        let src = self.state.entries[&id].clone();
        if src.kind != Kind::File {
            return false;
        }
        self.web_write(to, src.bytes, true)
    }

    /// A file changed on the storage behind Hearth's back (sync-api.md 6.10,
    /// 18.2): found by the scanner with a new etag and number, its hash
    /// unknown until the hashing job runs (`web_hash_all`).
    pub fn backend_change(&mut self, path: &str, bytes: Vec<u8>) -> bool {
        self.backend_replace(path, bytes, false)
    }

    /// A file's content is replaced on the storage behind Hearth's back
    /// and the scanner hashes it as it finds it: an edit announced with
    /// its hash, one number, a new etag (6.10; R37, R52). The content it
    /// replaced was never a version. Returns false when no file is there.
    pub fn backend_edit(&mut self, path: &str, bytes: Vec<u8>) -> bool {
        self.backend_replace(path, bytes, true)
    }

    /// The two backend edits: new bytes for the file at `path`, its hash
    /// known at once or only after the hashing job.
    fn backend_replace(&mut self, path: &str, bytes: Vec<u8>, hashed: bool) -> bool {
        if self.held_for_the_scan(path, || FarAct::Change(path.to_owned(), bytes.clone())) {
            return true;
        }
        let Some(id) = self.at_path(path) else {
            return false;
        };
        if self.state.entries[&id].kind != Kind::File {
            return false;
        }
        let e = self.state.entries[&id].clone();
        let hashed = hashed && self.scanner_hashes(&e);
        // On every mount, with versions or without: the device follows
        // Hearth and keeps no copy (the engine's docs/decisions.md,
        // 2026-12-06; before, a mount without versions had the device's
        // computer trash keep the old content).
        if e.bytes != bytes {
            self.outside_changed.push(Hash::of(&e.bytes));
        }
        let storage = e.storage;
        let seq = self.next_seq(&storage);
        let etag = self.new_etag(&bytes);
        let now = self.time.now_us();
        self.touch(id);
        let Some(n) = self.state.entries.get_mut(&id) else {
            return false;
        };
        n.hash = hashed.then(|| Hash::of(&bytes));
        n.bytes = bytes;
        n.seq = seq;
        n.etag = Some(etag);
        n.mtime_us = now;
        true
    }

    /// Something is removed on the storage behind Hearth's back, a file or
    /// a folder with all it holds (6.10; R37): the scanner finds it gone
    /// and leaves one `deleted` marker, also on a mount with a trash,
    /// because it is not in the trash. A marker's reason is the truth
    /// about that removal, whatever the mount's `trash` says. Returns
    /// false when nothing is there or it is a mount's root.
    pub fn backend_delete(&mut self, path: &str) -> bool {
        if self.held_for_the_scan(path, || FarAct::Delete(path.to_owned())) {
            return true;
        }
        let Some(id) = self.at_path(path) else {
            return false;
        };
        let e = self.state.entries[&id].clone();
        if self.mount_of(&e).is_some_and(|m| m.root == id) {
            return false;
        }
        self.remove_for_good(id);
        true
    }

    /// Removes an entry and everything below it for good, with one
    /// `deleted` marker and one number.
    pub(crate) fn remove_for_good(&mut self, id: u64) {
        let storage = self.state.entries[&id].storage.clone();
        let ids = self.subtree(id);
        let seq = self.next_seq(&storage);
        self.mark(&storage, id, seq, GoneReason::Deleted, false);
        for i in ids {
            if let Some(x) = self.state.entries.remove(&i)
                && x.kind == Kind::File
            {
                self.gone_for_good.push(Hash::of(&x.bytes));
            }
        }
    }

    /// The storage is found to hold a folder where a file was, or a file
    /// (with these bytes) where a folder was (6.10; R37): an id never
    /// changes kind, so the old entry is removed with a `deleted` marker
    /// and a new entry with a new id is made, with consecutive numbers,
    /// the marker first. A file found so has an unknown hash until the
    /// hashing job runs. Returns false when nothing is there or it is a
    /// mount's root.
    pub fn backend_retype(&mut self, path: &str, bytes: Vec<u8>) -> bool {
        if self.held_for_the_scan(path, || FarAct::Retype(path.to_owned(), bytes.clone())) {
            return true;
        }
        let Some(id) = self.at_path(path) else {
            return false;
        };
        let old = self.state.entries[&id].clone();
        if self.mount_of(&old).is_some_and(|m| m.root == id) {
            return false;
        }
        let Some(parent) = old.parent.and_then(|p| self.state.entries.get(&p)).cloned() else {
            return false;
        };
        self.remove_for_good(id);
        let now = self.time.now_us();
        let made = match old.kind {
            Kind::File => {
                self.commit_create(&parent, &old.name, Kind::Folder, Vec::new(), now, false)
            }
            Kind::Folder => self.commit_create(&parent, &old.name, Kind::File, bytes, now, false),
        };
        if made.kind == Kind::File
            && let Some(n) = made
                .id
                .0
                .parse()
                .ok()
                .and_then(|n: u64| self.state.entries.get_mut(&n))
        {
            n.hash = None;
        }
        true
    }

    /// The hashing job: every file with an unknown hash gets it, a new
    /// number and the same etag (18.2); off on outside storages.
    pub fn web_hash_all(&mut self) {
        let ids: Vec<u64> = self
            .state
            .entries
            .values()
            .filter(|e| e.kind == Kind::File && e.hash.is_none() && self.scanner_hashes(e))
            .map(|e| e.id)
            .collect();
        for id in ids {
            let storage = self.state.entries[&id].storage.clone();
            let seq = self.next_seq(&storage);
            if let Some(n) = self.state.entries.get_mut(&id) {
                n.hash = Some(Hash::of(&n.bytes));
                n.seq = seq;
            }
        }
    }
}

/// `a/b/c` gives (`a/b`, `c`); `c` alone gives the empty path and `c`.
pub(crate) fn split_last(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((a, b)) => (a, b),
        None => ("", path),
    }
}

/// A name split before its last dot, for the names Hearth makes beside it
/// ("Notes.txt" gives `Notes` and `.txt`; "Team" and ".hidden" keep all
/// in the stem): the numbered place of a mount and a restore's "restored"
/// name put their words before the extension.
/// A time in microseconds since 1970 as contract (r) writes the minute of
/// a restore, `YYYY-MM-DD HH.MM` (Go's layout "2006-01-02 15.04"), in UTC.
/// The date from the day count by the civil-calendar rule (days to year,
/// month and day of the proleptic Gregorian calendar).
pub(crate) fn minute_text(us: i64) -> String {
    let secs = us.div_euclid(1_000_000);
    let days = secs.div_euclid(86_400);
    let in_day = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}.{:02}",
        in_day / 3600,
        in_day % 3600 / 60
    )
}

pub(crate) fn stem_and_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((a, _)) if !a.is_empty() => (a, &name[a.len()..]),
        _ => (name, ""),
    }
}
