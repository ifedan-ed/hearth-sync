//! The reading half of the contract: the change feed (sync-api.md 6.3),
//! listings (6.4), waiting (6.7), cursors and their expiry (6.8), file
//! contents (7) and the hash check (12).

use hearth_sync_core::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use hearth_sync_core::remote::{
    Change, ChangesPage, Details, GoneReason, HaveHash, ReadAnswer, RemoteResult, TreePage,
    WaitAnswer,
};

use super::{Hearth, Marker, refuse, refuse0, rid};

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
        let storage = self
            .mount(mount)
            .map(|m| m.storage.clone())
            .unwrap_or_default();
        let epoch = self
            .state
            .storages
            .get(&storage)
            .map(|s| s.epoch.clone())
            .unwrap_or_default();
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

    fn cursor_error(
        &self,
        fault: CursorFault,
        storage: &str,
    ) -> hearth_sync_core::remote::RemoteError {
        match fault {
            CursorFault::Invalid => refuse0(400, "cursor_invalid"),
            CursorFault::Expired(reason) => {
                let _ = &self.state.storages.get(storage);
                refuse(
                    410,
                    "cursor_expired",
                    Details {
                        reason: Some(reason.to_owned()),
                        ..Details::default()
                    },
                )
            }
        }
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
        let facts = self
            .check_cursor(&m.id, cursor)
            .map_err(|f| self.cursor_error(f, &m.storage))?;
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
        for e in self.state.entries.values() {
            if e.storage != m.storage || e.trashed || e.seq <= facts.seq {
                continue;
            }
            let mut w = self.wire(e);
            w.list = e.kind == Kind::Folder && e.placed_seq.is_some_and(|p| p > facts.seq);
            all.push((e.seq, 1, Change::Upsert(w)));
        }
        all.sort_by_key(|a| (a.0, a.1));
        let limit = limit.clamp(1, super::sim_limits().page_max) as usize;
        let mut take = all.len().min(limit);
        // A page never ends between two changes of equal number.
        while take > 0 && take < all.len() && all[take].0 == all[take - 1].0 {
            take += 1;
        }
        let more = take < all.len();
        let next = if more { all[take - 1].0 } else { s.head };
        Ok(ChangesPage {
            epoch: s.epoch.clone(),
            changes: all.into_iter().take(take).map(|c| c.2).collect(),
            cursor: self.cursor(&m.id, next),
            more,
            mounts_tag: self.tag(),
        })
    }

    /// `GET /sync/tree` (6.4): pages by id, no order promised; the cursor
    /// is the mount's as it stood at the first page.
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
        let now = self.time.now_us();
        let (after, cursor_seq) = match page {
            None => (0, self.state.storages[&m.storage].head),
            Some(p) => {
                let (issued, after, seq, epoch) =
                    parse_page(p).ok_or_else(|| refuse0(400, "page_invalid"))?;
                if now - issued > 3_600_000_000 || epoch != self.state.storages[&m.storage].epoch {
                    return Err(refuse0(400, "page_invalid"));
                }
                (after, seq)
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
        let limit = limit.clamp(1, super::sim_limits().page_max) as usize;
        let rest: Vec<u64> = ids.into_iter().filter(|i| *i > after).collect();
        let this: Vec<u64> = rest.iter().take(limit).copied().collect();
        let epoch = self.state.storages[&m.storage].epoch.clone();
        let next = (rest.len() > this.len()).then(|| {
            format!(
                "p1.{now}.{}.{cursor_seq}.{epoch}",
                this.last().copied().unwrap_or(after)
            )
        });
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

    /// `POST /sync/wait` (6.7). Simulated time has no other request in
    /// flight, so the answer is immediate: with news when there is any,
    /// otherwise empty after `wait_s` seconds of world time.
    pub(crate) fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        tag: &str,
        wait_s: u32,
    ) -> WaitAnswer {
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
        WaitAnswer {
            changed,
            mounts_changed,
            mounts_tag: self.tag(),
        }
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
            bytes: e.bytes[offset as usize..end as usize].to_vec(),
            total: size,
            hash: e.hash,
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

/// (issued, after id, cursor number, epoch).
fn parse_page(s: &str) -> Option<(i64, u64, u64, String)> {
    let mut p = s.strip_prefix("p1.")?.splitn(4, '.');
    Some((
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.to_owned(),
    ))
}
