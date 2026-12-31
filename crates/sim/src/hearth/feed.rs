//! The reading half of the contract: the change feed (sync-api.md 6.3),
//! listings (6.4), waiting (6.7), cursors and their expiry (6.8), file
//! contents (7) and the hash check (12).
//!
//! Invariants:
//!
//! - Nothing here changes an entry, a number or a marker: reading the
//!   feed twice from one cursor gives the same changes (F2), and the only
//!   state a read touches is the world's time while a wait is open.
//! - A page of changes is in ascending `seq`, a marker before an entry of
//!   the same number, and never ends between two changes of equal number
//!   (6.3).
//! - A page that is not the last leaves the client with no entry whose
//!   folder it is only told of later, and with none at a place the entry
//!   left by a move the page passes: such folders and entries come at the
//!   page's end, numbered with it (6.3, 6.4, changelog (y) and (bb)).
//! - F1: every change of the storage with a number at or below a cursor
//!   handed out was in that answer or an earlier one; so every cursor
//!   handed out is at most the storage's head.
//! - A cursor is sealed: one the client altered, or of another mount or
//!   instance, is `cursor_invalid`, never read on (6.8).

use std::collections::BTreeSet;

use hearth_sync_core::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use hearth_sync_core::remote::{
    Change, ChangesPage, Details, Entry, GoneReason, HaveHash, ReadAnswer, RemoteResult, TreePage,
    WaitAnswer,
};

use super::{Answer, Ent, Hearth, Marker, refuse, refuse0, rid};

/// A cursor's sealed content (sync-api.md 6.8): instance, mount, storage,
/// epoch and number. "Sealed" here is a checksum: a cursor the client
/// altered, or one of another mount, is `cursor_invalid`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CursorFacts {
    pub instance: String,
    pub mount: String,
    pub storage: String,
    pub epoch: String,
    pub seq: u64,
}

fn seal(text: &str) -> u64 {
    let mut h: u64 = 0x1234_5678_9abc_def1;
    for b in text.as_bytes() {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Why a cursor cannot be read on.
pub(crate) enum CursorFault {
    /// 400 `cursor_invalid`.
    Invalid,
    /// 410 with this reason.
    Expired(&'static str),
}

impl Hearth {
    /// Makes a cursor for a mount at a number.
    pub(crate) fn cursor(&self, mount: &str, seq: u64) -> Cursor {
        let storage = self.mount(mount).map_or_default(|m| m.storage.clone());
        let epoch = self
            .state
            .storages
            .get(&storage)
            .map_or_default(|s| s.epoch.clone());
        let body = format!("{}|{mount}|{storage}|{epoch}|{seq}", self.instance);
        Cursor(format!("c1.{body}.{:016x}", seal(&body)))
    }

    /// Reads a cursor of a mount and checks it is still good.
    pub(crate) fn check_cursor(&self, mount: &str, c: &Cursor) -> Result<CursorFacts, CursorFault> {
        let f = parse_cursor(&c.0).ok_or(CursorFault::Invalid)?;
        if f.instance != self.instance || f.mount != mount {
            return Err(CursorFault::Invalid);
        }
        let s = self
            .state
            .storages
            .get(&f.storage)
            .ok_or(CursorFault::Invalid)?;
        if s.epoch != f.epoch {
            return Err(CursorFault::Expired("epoch"));
        }
        if f.seq > s.head {
            return Err(CursorFault::Expired("ahead"));
        }
        if f.seq < s.floor {
            return Err(CursorFault::Expired("retention"));
        }
        Ok(f)
    }

    /// The refusal of a cursor (6.8, 14.3). `details.epoch` is not sent:
    /// the engine's `Details` has no place for it, and no rule of the
    /// contract reads it (the client lists again and takes the listing's
    /// epoch).
    fn cursor_error(fault: &CursorFault) -> hearth_sync_core::remote::RemoteError {
        match fault {
            CursorFault::Invalid => refuse0(400, "cursor_invalid"),
            CursorFault::Expired(reason) => refuse(
                410,
                "cursor_expired",
                Details {
                    reason: Some((*reason).to_owned()),
                    ..Details::default()
                },
            ),
        }
    }

    /// A page size as the contract allows it (6.3, 6.4: 1 to `pageMax`);
    /// anything else is 422 `invalid` (14.1, "a field is wrong").
    fn page_limit(&self, limit: u32) -> RemoteResult<usize> {
        if limit == 0 || limit > self.page_max {
            return Err(refuse0(422, "invalid"));
        }
        Ok(limit as usize)
    }

    /// Adds a marker in a storage: an entry left it (`inner` false), or
    /// moved inside it (`inner` true: delivered only if the entry has left
    /// by the time the feed is read).
    pub(crate) fn mark(
        &mut self,
        storage: &str,
        id: u64,
        seq: u64,
        reason: GoneReason,
        inner: bool,
    ) {
        let s = self
            .state
            .storages
            .get_mut(storage)
            .expect("every storage has a feed row");
        s.markers.push(Marker {
            seq,
            id,
            reason,
            inner,
        });
    }

    /// `GET /sync/changes` (6.3).
    pub(crate) fn changes(
        &self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        let m = self
            .mount(&mount.0)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        let limit = self.page_limit(limit)?;
        let facts = self
            .check_cursor(&m.id, cursor)
            .map_err(|f| Hearth::cursor_error(&f))?;
        let s = &self.state.storages[&m.storage];
        // (seq, marker first, change)
        let mut all: Vec<(u64, u8, Change)> = Vec::new();
        let in_mount = |id: u64| {
            self.state
                .entries
                .get(&id)
                .is_some_and(|e| !e.trashed && e.storage == m.storage)
        };
        for mk in s
            .markers
            .iter()
            .filter(|mk| mk.seq > facts.seq && (!mk.inner || !in_mount(mk.id)))
        {
            all.push((
                mk.seq,
                0,
                Change::Gone {
                    id: rid(mk.id),
                    seq: mk.seq,
                    reason: mk.reason,
                },
            ));
        }
        // 6.3, changelog (q): `policy` items ride the person's own home
        // mount only; a share of one of their folders on the same storage
        // passes their numbers as changes outside its mount.
        if m.kind == "home" {
            for (seq, e2ee) in s.policies.iter().filter(|(q, _)| *q > facts.seq) {
                all.push((
                    *seq,
                    0,
                    Change::Policy {
                        seq: *seq,
                        e2ee: e2ee.clone(),
                    },
                ));
            }
        }
        for e in self.state.entries.values() {
            if e.storage != m.storage || e.trashed || e.seq <= facts.seq {
                continue;
            }
            all.push((e.seq, 1, Change::Upsert(self.feed_wire(e))));
        }
        all.sort_by_key(|a| (a.0, a.1));
        let mut take = all.len().min(limit);
        // A page never ends between two changes of equal number.
        while take > 0 && take < all.len() && all[take].0 == all[take - 1].0 {
            take += 1;
        }
        let more = take < all.len();
        let next = if more { all[take - 1].0 } else { s.head };
        let mut changes: Vec<Change> = all.into_iter().take(take).map(|c| c.2).collect();
        if more {
            let told: Vec<u64> = changes
                .iter()
                .filter_map(|c| match c {
                    Change::Upsert(e) => self.live(&e.id).map(|e| e.id),
                    _ => None,
                })
                .collect();
            let moved: Vec<u64> = s
                .markers
                .iter()
                .filter(|mk| mk.inner && mk.seq > facts.seq && mk.seq <= next && in_mount(mk.id))
                .map(|mk| mk.id)
                .collect();
            for id in self.told_ahead(m.root, &told, &moved) {
                let e = &self.state.entries[&id];
                if e.seq > next {
                    // As it is now, with the page's number: its own change
                    // comes in a later page and counts as newer.
                    let mut w = self.feed_wire(e);
                    w.seq = next;
                    changes.push(Change::Upsert(w));
                }
            }
        }
        Ok(ChangesPage {
            epoch: s.epoch.clone(),
            changes,
            cursor: self.cursor(&m.id, next),
            more,
            mounts_tag: self.tag(),
        })
    }

    /// An entry as an upsert of the feed gives it: `list` is on every
    /// folder a move or a restore ever placed, wherever the cursor stands
    /// (6.3, changelog (y)).
    fn feed_wire(&self, e: &Ent) -> Entry {
        Entry {
            list: e.placed_seq.is_some(),
            ..self.wire(e)
        }
    }

    /// What a page that is not the last may carry on top of its own
    /// entries (6.3 and 6.4, changelog (y) and (bb)): every folder above an
    /// entry in `told`, and every entry in `moved` with the folders above
    /// it, all below `root`, by path, so a folder comes before what is in
    /// it. The caller leaves out what is told already.
    fn told_ahead(&self, root: u64, told: &[u64], moved: &[u64]) -> Vec<u64> {
        let above = |id: u64| self.state.entries.get(&id).and_then(|e| e.parent);
        let folders = told
            .iter()
            .filter(|i| **i != root)
            .filter_map(|i| above(*i));
        let mut ids = BTreeSet::new();
        for start in folders.chain(moved.iter().copied()) {
            let mut cur = Some(start);
            while let Some(c) = cur
                && c != root
                && ids.insert(c)
            {
                cur = above(c);
            }
        }
        let mut out: Vec<u64> = ids.into_iter().collect();
        out.sort_by_cached_key(|i| {
            let mut path = Vec::new();
            let mut cur = Some(*i);
            while let Some(c) = cur
                && c != root
            {
                path.push(self.state.entries[&c].name.as_str());
                cur = above(c);
            }
            path.reverse();
            path
        });
        out
    }

    /// `GET /sync/tree` (6.4): pages by id, no order promised; the cursor
    /// is the mount's as it stood at the first page. A page that is not the
    /// last also carries the folders above its entries, below the root,
    /// that the paging reaches later (changelog (y)).
    pub(crate) fn tree(
        &self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        let m = self
            .mount(&mount.0)
            .ok_or_else(|| refuse0(404, "not_found"))?
            .clone();
        let root_id = match root {
            None => m.root,
            Some(r) => {
                let e = self.live(r).ok_or_else(|| refuse0(404, "not_found"))?;
                if e.storage != m.storage {
                    return Err(refuse0(404, "not_found"));
                }
                if e.kind != Kind::Folder {
                    return Err(refuse0(409, "not_folder"));
                }
                e.id
            }
        };
        let limit = self.page_limit(limit)?;
        let now = self.time.now_us();
        let (after, cursor_seq) = match page {
            None => (0, self.state.storages[&m.storage].head),
            Some(p) => {
                let token = parse_page(p).ok_or_else(|| refuse0(400, "page_invalid"))?;
                // A page value belongs to the listing it came from: the
                // same mount and root, within the hour, in the same epoch.
                if now - token.issued > 3_600_000_000
                    || token.epoch != self.state.storages[&m.storage].epoch
                    || token.mount != m.id
                    || token.root != root_id
                {
                    return Err(refuse0(400, "page_invalid"));
                }
                (token.after, token.seq)
            }
        };
        let mut ids = self.subtree(root_id);
        ids.sort_unstable();
        // 6.4 `rootSize`: the bytes of everything below the root, counted
        // now (the real server may lag; advice only).
        let root_size = ids
            .iter()
            .map(|i| self.state.entries[i].bytes.len() as u64)
            .sum();
        let rest: Vec<u64> = ids.into_iter().filter(|i| *i > after).collect();
        let mut this: Vec<u64> = rest.iter().take(limit).copied().collect();
        let epoch = self.state.storages[&m.storage].epoch.clone();
        let next = (rest.len() > this.len()).then(|| {
            format!(
                "p1.{now}.{}.{cursor_seq}.{root_id}.{epoch}.{}",
                this.last().copied().unwrap_or(after),
                m.id
            )
        });
        if next.is_some() {
            let last = this.last().copied().unwrap_or(after);
            let ahead = self.told_ahead(root_id, &this, &[]);
            this.extend(ahead.into_iter().filter(|i| *i > last));
        }
        Ok(TreePage {
            epoch,
            root_size: Some(root_size),
            entries: this
                .iter()
                .map(|i| self.wire(&self.state.entries[i]))
                .collect(),
            page: next,
            cursor: self.cursor(&m.id, cursor_seq),
            mounts_tag: self.tag(),
        })
    }

    /// `POST /sync/ack` (6.7): advice only, answered 204 (`Answer::Unit`), and nothing a
    /// client reads depends on it ("correctness never depends on it"). This
    /// server keeps every marker its `goneDays` (it may drop them earlier
    /// once every device acknowledged a later cursor; it does not), so an
    /// ack changes nothing. The contract names no refusal of an ack, so
    /// none is made up here.
    pub(crate) fn ack(_cursors: &[(MountId, Cursor)]) -> Answer {
        Answer::Unit
    }

    /// `POST /sync/wait` (6.7). Simulated time has no other request in
    /// flight, so the answer is immediate: with news when there is any,
    /// otherwise empty after `wait_s` seconds of world time.
    pub(crate) fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        // 6.7: 1 to 200 cursors, a wait of at most `waitMax` seconds.
        if cursors.is_empty() || cursors.len() > 200 || wait_s > super::sim_limits().wait_max {
            return Err(refuse0(422, "invalid"));
        }
        let mut changed = Vec::new();
        for (m, c) in cursors {
            let news = match (self.mount(&m.0), self.check_cursor(&m.0, c)) {
                (Some(def), Ok(f)) => {
                    let s = &self.state.storages[&def.storage];
                    s.head > f.seq
                }
                _ => true,
            };
            if news {
                changed.push(m.clone());
            }
        }
        let mounts_changed = tag != self.tag();
        if changed.is_empty() && !mounts_changed {
            self.time.advance(i64::from(wait_s) * 1_000_000_000);
        }
        Ok(WaitAnswer {
            changed,
            mounts_changed,
            mounts_tag: self.tag(),
        })
    }

    /// `GET /sync/files/{id}/content` (7).
    pub(crate) fn read(
        &self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer> {
        let e = self.live(id).ok_or_else(|| refuse0(404, "not_found"))?;
        if e.kind == Kind::Folder {
            return Err(refuse0(409, "is_folder"));
        }
        if e.etag.as_deref() != Some(etag.0.as_str()) {
            return Err(refuse(
                412,
                "precondition",
                Details {
                    failed: Some("ifMatch".into()),
                    entry: Some(self.wire(e)),
                    ..Details::default()
                },
            ));
        }
        let size = e.bytes.len() as u64;
        if offset > 0 && offset >= size {
            return Err(refuse0(416, "range"));
        }
        let end = offset.saturating_add(len).min(size);
        Ok(ReadAnswer {
            bytes: e.bytes[crate::index_of(offset)..crate::index_of(end)].to_vec(),
            total: size,
            hash: e.hash,
            // The answer's `ETag`: the version the bytes are of, the one
            // the `If-Match` named (checked above).
            etag: etag.clone(),
        })
    }

    /// `POST /sync/hashes/have` (12): within the mount only, the lowest id.
    pub(crate) fn hashes_have(
        &self,
        mount: &MountId,
        hashes: &[Hash],
    ) -> RemoteResult<Vec<HaveHash>> {
        let m = self
            .mount(&mount.0)
            .ok_or_else(|| refuse0(404, "not_found"))?;
        if hashes.len() > super::sim_limits().hashes_max {
            return Err(refuse0(422, "invalid"));
        }
        let mut out = Vec::new();
        for h in hashes {
            if let Some(e) = self.state.entries.values().find(|e| {
                e.storage == m.storage && !e.trashed && e.kind == Kind::File && e.hash == Some(*h)
            }) {
                out.push(HaveHash {
                    hash: *h,
                    id: rid(e.id),
                    size: e.bytes.len() as u64,
                });
            }
        }
        Ok(out)
    }
}

fn parse_cursor(s: &str) -> Option<CursorFacts> {
    let rest = s.strip_prefix("c1.")?;
    let (body, mac) = rest.rsplit_once('.')?;
    if format!("{:016x}", seal(body)) != mac {
        return None;
    }
    let mut p = body.split('|');
    let f = CursorFacts {
        instance: p.next()?.to_owned(),
        mount: p.next()?.to_owned(),
        storage: p.next()?.to_owned(),
        epoch: p.next()?.to_owned(),
        seq: p.next()?.parse().ok()?,
    };
    p.next().is_none().then_some(f)
}

/// What a listing's page value holds.
struct PageToken {
    /// When the listing began (world microseconds).
    issued: i64,
    /// The last id of the page before.
    after: u64,
    /// The mount's number when the listing began (the cursor it gives).
    seq: u64,
    /// The folder listed.
    root: u64,
    /// The storage's epoch then.
    epoch: String,
    /// The mount listed.
    mount: String,
}

fn parse_page(s: &str) -> Option<PageToken> {
    let mut p = s.strip_prefix("p1.")?.splitn(6, '.');
    Some(PageToken {
        issued: p.next()?.parse().ok()?,
        after: p.next()?.parse().ok()?,
        seq: p.next()?.parse().ok()?,
        root: p.next()?.parse().ok()?,
        epoch: p.next()?.to_owned(),
        mount: p.next()?.to_owned(),
    })
}
