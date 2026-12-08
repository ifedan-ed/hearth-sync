//! Upload sessions (sync-api.md 10): a fixed chunk size, a hash per chunk
//! and for the whole, conditions fixed at the start and checked again at
//! the finish, a finish that may answer 202 and can be asked again with
//! the same answer, expiry from the last activity, and a restart that puts
//! a finishing session back to open with its chunks once the dead join's
//! hold has run out (changelog 2026-11-26 (g)).
//!
//! Invariants:
//!
//! - A session's file becomes visible in one commit step, the same one a
//!   one-request write uses, and only after every chunk is there, the
//!   whole hash equals the announced one and the target's conditions hold
//!   at that moment (10.5, 8.2).
//! - A join answered 202 does not depend on the client asking again: it
//!   is carried out when the server next does anything, after the number
//!   of requests its generator drew (10.5: "the join does not depend on
//!   the request staying open").
//! - Only success is remembered: a finished session answers the same
//!   entry again. After a refused finish the session is open (removed
//!   after `infected`) and the next finish is judged afresh (R26).
//! - A chunk is stored whole or not at all (10.2).
//! - A finish checks the target and the conditions before it joins
//!   (10.5, changelog (g)): one bound to be refused is refused at once,
//!   never answered 202 first.
//! - A join cut by a restart is indistinguishable from a slow one for
//!   `DEAD_JOIN_HOLD_US` (30 s of world time): finish answers 202 and the
//!   status `finishing`; after that the session is open with its chunks.
//! - An abort that meets a join still joining makes nothing; one that
//!   meets a join already making the file visible waits for it, so that
//!   no file of the session appears after the abort has answered 204. A
//!   wait longer than 50 s is answered 503 `unavailable` instead, and the
//!   file then appears with the server's next act (10.6).
//! - A block session (21.5) is a session like these whose start carries a
//!   manifest: its chunks are kept by index, its file is built at the
//!   join from them and from the chunks found in live files of the
//!   target's storage at that moment, and from there on it is the same
//!   join, commit and record as any session's. A finish that would miss a
//!   chunk is refused `blocks_missing` at once.

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_chunk::{Chunker, Manifest};
use hearth_sync_core::ids::Etag;
use hearth_sync_core::ids::{Hash, Kind, RemoteId};
use hearth_sync_core::remote::{
    BlocksSession, Details, Entry, ErrorCode, FinishAnswer, ManifestAnswer, RemoteResult,
    UploadSession, UploadStart, UploadState, UploadTarget,
};

use super::write::WriteKind;
use super::{Hearth, refuse, refuse0};

/// Where a session stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Accepting chunks.
    Open,
    /// Joining: done after this many more requests reach the server. At
    /// 0 the join is making the file visible (10.6: an abort waits for
    /// it).
    Finishing(u32),
    /// A join the server's restart cut: answered as joining until this
    /// world time (µs), then open (10.5, changelog (g)).
    Dead(i64),
    /// Done: the same answer again for `uploadTtl`.
    Finished(Entry),
}

/// One session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    start: UploadStart,
    chunks: BTreeMap<u64, Vec<u8>>,
    pub(crate) stage: Stage,
    last_us: i64,
    /// The epochs its first start carried (8.1, 10.1), kept for its life.
    start_epochs: Option<Vec<String>>,
    /// The epochs its latest finish carried, judged with the start's at
    /// that finish and at the commit of a join it began (10.5).
    finish_epochs: Option<Vec<String>>,
    /// A block session's manifest (21.5); its chunks are then kept by
    /// their index in it, from 0.
    blocks: Option<Manifest>,
}

/// A join the server carried out while its client was away (after a
/// 202): a write nobody was answered for yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinDone {
    /// The session.
    pub session: String,
    /// The file's path in the person's tree.
    pub path: Option<String>,
    /// The content it now has.
    pub content: Hash,
    /// Whether it replaced a file (else it made one).
    pub replaced: bool,
    /// The id of the file it replaced.
    pub replaced_entry: Option<String>,
    /// What the file held before, when it replaced one.
    pub before: Option<Hash>,
    /// Contents the join removed from Hearth for good.
    pub gone: Vec<Hash>,
    /// The `X-Hearth-Epoch` header of the finish answered 202, as the set
    /// of epochs it named (none: it carried no header). The model's
    /// `Write::epochs` of the join is the request's that made it.
    pub epochs: Option<BTreeSet<String>>,
    /// Hearth right after the join, before the request during which it
    /// went on is handled: what a recorder shows at the join's step.
    pub after: super::Picture,
}

impl Upload {
    /// A restart of the server at world time `now_us`: a join in
    /// progress died, and its session is open again once the dead join's
    /// hold has run out.
    pub(crate) fn restart(&mut self, now_us: i64) {
        if matches!(self.stage, Stage::Finishing(_)) {
            self.stage = Stage::Dead(now_us + DEAD_JOIN_HOLD_US);
        }
    }

    fn count(&self) -> u64 {
        match &self.blocks {
            Some(m) => m.chunks().len() as u64,
            None => self.start.size.div_ceil(self.start.chunk_size),
        }
    }

    fn view(&self) -> UploadSession {
        UploadSession {
            id: self.start.id.clone(),
            state: match &self.stage {
                Stage::Open => UploadState::Open,
                Stage::Finishing(_) | Stage::Dead(_) => UploadState::Finishing,
                Stage::Finished(e) => UploadState::Finished(e.clone()),
            },
            chunks: self.chunks.keys().copied().collect(),
        }
    }
}

impl Hearth {
    fn session(&mut self, id: &str) -> RemoteResult<&mut Upload> {
        let now = self.time.now_us();
        let ttl = i64::try_from(super::sim_limits().upload_ttl)
            .unwrap_or(i64::MAX)
            .saturating_mul(1_000_000);
        let expired = self
            .state
            .uploads
            .get(id)
            .is_none_or(|u| now - u.last_us > ttl);
        if expired {
            self.state.uploads.remove(id);
            return Err(refuse0(404, "upload_gone"));
        }
        let u = self.state.uploads.get_mut(id).expect("checked above");
        // A dead join's hold has run out: the session is open again.
        if let Stage::Dead(until) = u.stage
            && now >= until
        {
            u.stage = Stage::Open;
        }
        Ok(u)
    }

    /// The checks of a session's target that can be known before any byte
    /// (10.1), and again for good at the finish (10.5).
    fn target_checks(&self, s: &UploadStart) -> RemoteResult<()> {
        match &s.target {
            UploadTarget::Create { parent, name } => self
                .create_checks(parent, name, WriteKind::Content, s.size)
                .map(|_| ()),
            UploadTarget::Replace { file, condition } => {
                self.replace_checks(file, condition, s.size).map(|_| ())
            }
        }
    }

    /// 10.1.
    pub(crate) fn upload_start(&mut self, s: &UploadStart) -> RemoteResult<UploadSession> {
        let l = super::sim_limits();
        let id_ok = (8..=64).contains(&s.id.len())
            && s.id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !id_ok
            || s.chunk_size < l.chunk_min
            || s.chunk_size > l.chunk_max
            || s.size.div_ceil(s.chunk_size) > l.chunks_max
        {
            return Err(refuse0(422, "invalid"));
        }
        let now = self.time.now_us();
        if let Ok(u) = self.session(&s.id) {
            if u.start == *s {
                u.last_us = now;
                return Ok(u.view());
            }
            return Err(refuse0(409, "upload_mismatch"));
        }
        self.target_checks(s)?;
        let u = Upload {
            start: s.clone(),
            chunks: BTreeMap::new(),
            stage: Stage::Open,
            last_us: now,
            start_epochs: None,
            finish_epochs: None,
            blocks: None,
        };
        let view = u.view();
        self.state.uploads.insert(s.id.clone(), u);
        Ok(view)
    }

    /// 10.2: a chunk is stored whole or not at all.
    pub(crate) fn upload_chunk(
        &mut self,
        id: &str,
        n: u64,
        body: &[u8],
        hash: Hash,
    ) -> RemoteResult<()> {
        let now = self.time.now_us();
        let u = self.session(id)?;
        if u.blocks.is_some() {
            return Err(refuse0(409, "upload_mismatch"));
        }
        if matches!(
            u.stage,
            Stage::Finishing(_) | Stage::Dead(_) | Stage::Finished(_)
        ) {
            return Err(refuse0(409, "upload_finished"));
        }
        if n == 0 || n > u.count() {
            return Err(refuse0(422, "chunk_range"));
        }
        let expected = if n == u.count() {
            u.start.size - (n - 1) * u.start.chunk_size
        } else {
            u.start.chunk_size
        };
        if body.len() as u64 != expected {
            return Err(refuse0(422, "chunk_size"));
        }
        if Hash::of(body) != hash {
            return Err(refuse0(422, "hash_mismatch"));
        }
        u.chunks.insert(n, body.to_vec());
        u.last_us = now;
        Ok(())
    }

    /// 10.3.
    pub(crate) fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        Ok(self.session(id)?.view())
    }

    /// 10.5, as the client sees it: 202 while the join goes on, the same
    /// entry after success, the refusal otherwise.
    pub(crate) fn upload_finish(&mut self, id: &str) -> RemoteResult<FinishAnswer> {
        let now = self.time.now_us();
        // How long the join takes is drawn before the session is looked
        // at, so the server's stream of draws does not depend on what the
        // client asks (I13).
        let slow = self.chance(20);
        let more = u32::from(self.chance(50));
        let u = self.session(id)?;
        u.last_us = now;
        match &u.stage {
            Stage::Finished(e) => return Ok(FinishAnswer::Done(e.clone())),
            Stage::Finishing(_) | Stage::Dead(_) => return Ok(FinishAnswer::Finishing(1)),
            Stage::Open => {}
        }
        // The epochs, the target and the conditions are checked before the
        // join, as at the start, so a finish bound to be refused is refused
        // now and the session stays open (10.5, changelog (g)). They are
        // checked again, for good, in `join`.
        let start = u.start.clone();
        let blocks = u.blocks.is_some();
        self.session_epochs_hold(id)?;
        self.target_checks(&start)?;
        // A block session missing a chunk is refused at once (21.7), the
        // session open; the client sends what is named.
        if blocks && let Err(need) = self.block_body(id) {
            return Err(blocks_missing(need));
        }
        if slow {
            if let Some(u) = self.state.uploads.get_mut(id) {
                u.stage = Stage::Finishing(1 + more);
            }
            return Ok(FinishAnswer::Finishing(1));
        }
        self.join(id).map(FinishAnswer::Done)
    }

    /// Joins that were answered 202 go on: each is one request nearer to
    /// done, and one that is due is carried out now, whoever is asking
    /// and for whatever; except the one session an arriving abort names,
    /// which that abort meets exactly as it stands: still joining (it
    /// makes nothing) or making its file visible (it is waited for;
    /// 10.6).
    pub(crate) fn joins_go_on(&mut self, aborting: Option<&str>) {
        let waiting: Vec<(String, u32)> = self
            .state
            .uploads
            .iter()
            .filter_map(|(id, u)| match u.stage {
                // A join needs its storage: while that is down it stands
                // still (R31).
                Stage::Finishing(k)
                    if Some(id.as_str()) != aborting && !self.session_storage_down(id) =>
                {
                    Some((id.clone(), k))
                }
                _ => None,
            })
            .collect();
        for (id, k) in waiting {
            if k > 0 {
                if let Some(u) = self.state.uploads.get_mut(&id) {
                    u.stage = Stage::Finishing(k - 1);
                }
            } else {
                self.join_away(&id);
            }
        }
    }

    /// Carries out the join of a session whose client is away (it was
    /// answered 202), and records it as that client's write when it made
    /// a file. A refusal leaves the session open for the client's next
    /// finish (R26); only a join that made a file is news.
    fn join_away(&mut self, id: &str) {
        let Some(start) = self.session_start(id).cloned() else {
            return;
        };
        let (replaced_entry, before) = match &start.target {
            UploadTarget::Replace { file, .. } => (
                Some(file.0.clone()),
                self.live(file).map(|e| Hash::of(&e.bytes)),
            ),
            UploadTarget::Create { .. } => (None, None),
        };
        let epochs = self
            .state
            .uploads
            .get(id)
            .and_then(|u| u.finish_epochs.clone())
            .map(|e| e.into_iter().collect());
        let mark = self.gone_for_good.len();
        if let Ok(entry) = self.join(id) {
            let gone = self.gone_for_good.split_off(mark);
            let path = entry.id.0.parse().ok().and_then(|n| self.path_of(n));
            self.joins_done.push(JoinDone {
                session: id.to_owned(),
                path,
                content: start.hash,
                replaced: replaced_entry.is_some(),
                replaced_entry,
                before,
                gone,
                epochs,
                after: self.picture(),
            });
        }
    }

    /// The join itself: the whole hash, the conditions for good, then the
    /// commit step every door shares. Leaves the session finished, or
    /// refused as 10.5's table says.
    pub(crate) fn join(&mut self, id: &str) -> RemoteResult<Entry> {
        if self
            .state
            .uploads
            .get(id)
            .is_some_and(|u| u.blocks.is_some())
        {
            return match self.block_body(id) {
                Ok(bytes) => self.join_bytes(id, bytes),
                Err(need) => {
                    if let Some(u) = self.state.uploads.get_mut(id) {
                        u.stage = Stage::Open;
                    }
                    Err(blocks_missing(need))
                }
            };
        }
        let Some(u) = self.state.uploads.get_mut(id) else {
            return Err(refuse0(404, "upload_gone"));
        };
        let missing: Vec<u64> = (1..=u.count())
            .filter(|n| !u.chunks.contains_key(n))
            .take(100)
            .collect();
        if !missing.is_empty() {
            u.stage = Stage::Open;
            return Err(refuse(
                409,
                "upload_incomplete",
                Details {
                    missing,
                    ..Details::default()
                },
            ));
        }
        let bytes: Vec<u8> = u.chunks.values().flatten().copied().collect();
        self.join_bytes(id, bytes)
    }

    /// The join once the file's bytes are together: the epochs, the whole
    /// hash and the conditions for good, then the commit step every door
    /// shares.
    fn join_bytes(&mut self, id: &str, bytes: Vec<u8>) -> RemoteResult<Entry> {
        let Some(start) = self.state.uploads.get(id).map(|u| u.start.clone()) else {
            return Err(refuse0(404, "upload_gone"));
        };
        // 10.5 and 8.2: the epochs first, then the whole hash and the
        // conditions for good, all at the commit.
        let refusal = if let Err(e) = self.session_epochs_hold(id) {
            Some(e)
        } else if Hash::of(&bytes) == start.hash {
            self.target_checks(&start).err()
        } else {
            Some(refuse0(422, "hash_mismatch"))
        };
        if let Some(e) = refusal {
            if matches!(e.code(), Some(ErrorCode::Infected)) {
                // 10.5's table: removed.
                self.state.uploads.remove(id);
            } else if let Some(u) = self.state.uploads.get_mut(id) {
                // R26: the table of 10.5 is right. The session is open
                // and the next finish is judged afresh.
                u.stage = Stage::Open;
            }
            return Err(e);
        }
        let entry = match &start.target {
            UploadTarget::Create { parent, name } => {
                let p = self.target_folder(parent)?;
                self.commit_create(&p, name, Kind::File, bytes, start.mtime_us, start.exec)
            }
            UploadTarget::Replace { file, .. } => {
                let fid = parse_id(file)?;
                // The engine's `UploadStart::exec` is a plain value, so a
                // session's replace sets the execute bit to it (10.1's
                // "keep" default cannot be asked for through `Remote`).
                self.commit_replace(fid, bytes, start.mtime_us, Some(start.exec))
            }
        };
        if let Some(u) = self.state.uploads.get_mut(id) {
            u.stage = Stage::Finished(entry.clone());
        }
        Ok(entry)
    }

    /// 10.6: 204 also when there is none. A join still joining makes
    /// nothing; one already making the file visible (`Finishing(0)`) is
    /// waited for, and answered 503 `unavailable` when the wait would be
    /// longer than 50 seconds (the file then appears with the server's
    /// next act, as the join was going to).
    pub(crate) fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        // Drawn before the session is looked at (I13).
        let long_wait = self.chance(25);
        let stage = self.state.uploads.get(id).map(|u| u.stage.clone());
        match stage {
            Some(Stage::Finishing(0)) => {
                if long_wait {
                    return Err(refuse0(503, "unavailable"));
                }
                self.join_away(id);
                self.forget(id);
            }
            Some(Stage::Finished(_)) => self.forget(id),
            _ => {
                self.state.uploads.remove(id);
            }
        }
        Ok(())
    }

    /// The epochs a new session's start carried (8.1, 10.1): kept for its
    /// life, also when the same start is repeated.
    pub(crate) fn start_carried(&mut self, id: &str, epochs: Option<Vec<String>>) {
        if let Some(u) = self.state.uploads.get_mut(id) {
            u.start_epochs = epochs;
        }
    }

    /// The epochs a finish carries (none: a client that sends no header),
    /// judged with the start's at this finish and at its join's commit.
    pub(crate) fn finish_carries(&mut self, id: &str, epochs: Option<Vec<String>>) {
        if let Some(u) = self.state.uploads.get_mut(id) {
            u.finish_epochs = epochs;
        }
    }

    /// 10.5: every epoch the start carried and every epoch the finish
    /// carries is still its storage's present one (changelog (m); a
    /// request that carried none names nothing: a client without the
    /// feature).
    fn session_epochs_hold(&self, id: &str) -> RemoteResult<()> {
        let Some(u) = self.state.uploads.get(id) else {
            return Ok(());
        };
        for named in [&u.start_epochs, &u.finish_epochs].into_iter().flatten() {
            self.epochs_hold(named)?;
        }
        Ok(())
    }

    /// A finished session is only forgotten; its file stays (10.6).
    fn forget(&mut self, id: &str) {
        match self.state.uploads.get(id).map(|u| &u.stage) {
            Some(Stage::Finished(_)) => {
                if let Some(u) = self.state.uploads.get_mut(id) {
                    u.last_us = i64::MIN / 2;
                }
            }
            // The wait ended in a refusal: nothing was made, and the
            // abort removes the session as for any open one.
            _ => {
                self.state.uploads.remove(id);
            }
        }
    }

    /// The joins carried out while clients were away, since the last
    /// call.
    pub fn take_joins(&mut self) -> Vec<JoinDone> {
        std::mem::take(&mut self.joins_done)
    }

    /// Whether a session has made its file (its finish answers the same
    /// entry again).
    #[must_use]
    pub fn session_finished(&self, id: &str) -> bool {
        matches!(
            self.state.uploads.get(id).map(|u| &u.stage),
            Some(Stage::Finished(_))
        )
    }

    // ----- block transfer (21) -----

    /// The bytes of each chunk found in the live files of a storage the
    /// person can see (21.6, as the hash check finds its files: section
    /// 12 here).
    fn chunks_on(&self, storage: &str) -> BTreeMap<Hash, Vec<u8>> {
        let mut out = BTreeMap::new();
        for e in self.state.entries.values() {
            if e.storage != storage || e.trashed || e.kind != Kind::File {
                continue;
            }
            if self.path_of(e.id).is_none() {
                continue;
            }
            let mut c = Chunker::new();
            c.update(&e.bytes);
            for ch in c.finish().chunks {
                let (a, b) = (
                    crate::index_of(ch.offset),
                    crate::index_of(ch.offset + ch.size),
                );
                out.entry(Hash(*ch.hash.as_bytes()))
                    .or_insert_with(|| e.bytes[a..b].to_vec());
            }
        }
        out
    }

    /// The storage a session's target is on.
    fn session_storage(&self, start: &UploadStart) -> Option<String> {
        let id = match &start.target {
            UploadTarget::Create { parent, .. } => parent,
            UploadTarget::Replace { file, .. } => file,
        };
        self.live(id).map(|e| e.storage.clone())
    }

    /// A block session's file, built in manifest order from its received
    /// chunks and those found now; or the indexes still needed (the
    /// first of each hash, at most 1000: 21.7).
    fn block_body(&self, id: &str) -> Result<Vec<u8>, Vec<u64>> {
        let Some(u) = self.state.uploads.get(id) else {
            return Err(Vec::new());
        };
        let Some(m) = &u.blocks else {
            return Err(Vec::new());
        };
        let found = self
            .session_storage(&u.start)
            .map_or_else(BTreeMap::new, |s| self.chunks_on(&s));
        let received: BTreeMap<Hash, &Vec<u8>> =
            u.chunks.values().map(|b| (Hash::of(b), b)).collect();
        let mut body = Vec::new();
        let mut need = Vec::new();
        let mut asked = BTreeSet::new();
        for (i, c) in (0u64..).zip(m.chunks()) {
            let h = Hash(*c.hash.as_bytes());
            match received.get(&h).copied().or_else(|| found.get(&h)) {
                Some(b) => body.extend_from_slice(b),
                None => {
                    if asked.insert(h) && need.len() < 1000 {
                        need.push(i);
                    }
                }
            }
        }
        if need.is_empty() { Ok(body) } else { Err(need) }
    }

    /// A block session as its start and status answer it.
    fn blocks_view(&self, id: &str) -> Option<BlocksSession> {
        let u = self.state.uploads.get(id)?;
        let view = u.view();
        let need = match &view.state {
            UploadState::Open => self.block_body(id).err().unwrap_or_default(),
            _ => Vec::new(),
        };
        Some(BlocksSession {
            id: id.to_owned(),
            state: view.state,
            need,
        })
    }

    /// 21.5: a session like 10.1's, with the manifest.
    pub(crate) fn blocks_start(
        &mut self,
        s: &UploadStart,
        m: &Manifest,
    ) -> RemoteResult<BlocksSession> {
        if !self.blocks {
            return Err(refuse0(404, "not_found"));
        }
        let limits = super::SIM_BLOCKS;
        let id_ok = (8..=64).contains(&s.id.len())
            && s.id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !id_ok || s.size != m.size() || s.hash != Hash(*m.hash().as_bytes()) {
            return Err(refuse0(422, "invalid"));
        }
        if m.size() < limits.min_file || m.chunks().len() > limits.chunks_max {
            let reason = if m.size() < limits.min_file {
                "small"
            } else {
                "chunks"
            };
            return Err(refuse(
                422,
                "manifest_invalid",
                Details {
                    reason: Some(reason.into()),
                    ..Details::default()
                },
            ));
        }
        let now = self.time.now_us();
        if let Ok(u) = self.session(&s.id) {
            if u.start == *s && u.blocks.as_ref() == Some(m) {
                u.last_us = now;
                return self
                    .blocks_view(&s.id)
                    .ok_or_else(|| refuse0(404, "upload_gone"));
            }
            return Err(refuse0(409, "upload_mismatch"));
        }
        self.target_checks(s)?;
        self.state.uploads.insert(
            s.id.clone(),
            Upload {
                start: s.clone(),
                chunks: BTreeMap::new(),
                stage: Stage::Open,
                last_us: now,
                start_epochs: None,
                finish_epochs: None,
                blocks: Some(m.clone()),
            },
        );
        self.blocks_view(&s.id)
            .ok_or_else(|| refuse0(404, "upload_gone"))
    }

    /// 21.7: a chunk at its index, whole or not at all.
    pub(crate) fn blocks_chunk(
        &mut self,
        id: &str,
        index: u64,
        body: &[u8],
        hash: Hash,
    ) -> RemoteResult<()> {
        let now = self.time.now_us();
        let u = self.session(id)?;
        let Some(m) = &u.blocks else {
            return Err(refuse0(409, "upload_mismatch"));
        };
        if matches!(
            u.stage,
            Stage::Finishing(_) | Stage::Dead(_) | Stage::Finished(_)
        ) {
            return Err(refuse0(409, "upload_finished"));
        }
        let Some(c) = usize::try_from(index)
            .ok()
            .and_then(|i| m.chunks().get(i))
            .copied()
        else {
            return Err(refuse0(422, "chunk_range"));
        };
        if body.len() as u64 != c.size || hash != Hash(*c.hash.as_bytes()) {
            return Err(refuse0(422, "chunk_size"));
        }
        if Hash::of(body) != hash {
            return Err(refuse0(422, "hash_mismatch"));
        }
        u.chunks.insert(index, body.to_vec());
        u.last_us = now;
        Ok(())
    }

    /// 21.7's status: what is still needed now.
    pub(crate) fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession> {
        if self.session(id)?.blocks.is_none() {
            return Err(refuse0(409, "upload_mismatch"));
        }
        self.blocks_view(id)
            .ok_or_else(|| refuse0(404, "upload_gone"))
    }

    /// 21.7's finish: as 10.5, with the chunks found or received.
    pub(crate) fn blocks_finish(&mut self, id: &str) -> RemoteResult<FinishAnswer> {
        if self
            .state
            .uploads
            .get(id)
            .is_some_and(|u| u.blocks.is_none())
        {
            return Err(refuse0(409, "upload_mismatch"));
        }
        self.upload_finish(id)
    }

    /// 21.8: the manifest of a file at the version named, cut from its
    /// bytes.
    pub(crate) fn manifest(&self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer> {
        if !self.blocks {
            return Err(refuse0(404, "not_found"));
        }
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
        let unsupported = |reason: &str| {
            refuse(
                409,
                "blocks_unsupported",
                Details {
                    reason: Some(reason.into()),
                    ..Details::default()
                },
            )
        };
        if e.hash.is_none() {
            return Err(unsupported("hash_unknown"));
        }
        let limits = super::SIM_BLOCKS;
        let mut c = Chunker::new();
        c.update(&e.bytes);
        let m = Manifest::build(
            c.finish(),
            hearth_sync_chunk::Limits {
                min_file: limits.min_file,
                chunks_max: limits.chunks_max,
            },
        )
        .map_err(|err| {
            unsupported(if err.reason() == Some("small") {
                "small"
            } else {
                "large"
            })
        })?;
        Ok(ManifestAnswer::Ready {
            id: id.clone(),
            etag: etag.clone(),
            manifest: m.to_parts(),
        })
    }

    /// What a session was started with (for the request log).
    #[must_use]
    pub fn session_start(&self, id: &str) -> Option<&UploadStart> {
        self.state.uploads.get(id).map(|u| &u.start)
    }
}

/// How long a join cut by a restart is still answered as joining (10.5,
/// changelog 2026-11-26 (g): "once the dead finish's hold of it has run
/// out, 30 seconds"), in µs of world time.
const DEAD_JOIN_HOLD_US: i64 = 30_000_000;

fn parse_id(id: &RemoteId) -> RemoteResult<u64> {
    id.0.parse().map_err(|_| refuse0(404, "not_found"))
}

/// 409 `blocks_missing` with the indexes still needed (21.7).
fn blocks_missing(need: Vec<u64>) -> hearth_sync_core::remote::RemoteError {
    refuse(
        409,
        "blocks_missing",
        Details {
            missing: need,
            ..Details::default()
        },
    )
}
