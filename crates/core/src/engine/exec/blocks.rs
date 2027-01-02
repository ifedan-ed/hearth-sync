//! Block transfer (contract section 21; Hearth's
//! docs/plans/sync-real-folders.md, phase 2): a large file moves as the
//! chunks the other side lacks, cut by content with `cdc1`.
//!
//! Upload (21.5, 21.7). The file is cut while it is read, a piece of
//! `range_size` a step; the whole-file hash that cut gives must be the one
//! the scan recorded, else the file changed and is hashed again (10.4).
//! The manifest goes to Hearth, which names the chunks it cannot find in
//! the target's mount; only those are sent, each read and hashed again
//! as it is sent, and the finish builds the file and commits it as every
//! write is committed. The session is a row like 10.1's (`TransferRow::
//! blocks`), so a restart asks its status (the chunks still needed) and
//! sends the rest; the manifest, kept in memory only, is cut again.
//!
//! Download (21.8). For a file the device holds an earlier version of,
//! the manifest of Hearth's version is asked for and checked (step 0);
//! the old version is cut, and each chunk of the new one is taken from
//! it when its bytes, read and hashed at that moment, are the chunk's;
//! the others are fetched as ranges, neighbours joined. Everything is
//! written in order into the download's temporary file, so the transfer
//! row's `done` and the resume of a cut download are as for ranges, and
//! the whole-file check before the swap (I5) is the guarantee: a wrong
//! manifest or a wrong local chunk costs a transfer, never a wrong byte.
//!
//! Invariants:
//!
//! - Nothing here decides what syncs: the planner's operations are moved
//!   by other means only. Every outcome of a block transfer is one of the
//!   outcomes the whole transfer has (done, refused, planned again).
//! - The feature only ever saves bytes (21.7): every refusal that is
//!   block transfer's own sends the file whole (`OpRuntime::whole`) and
//!   lists nothing.
//! - A chunk is used only after its bytes were hashed at the moment of
//!   use: Hearth's `need`, the manifest and the local index are hints.

use std::collections::{BTreeMap, VecDeque};

use hearth_sync_chunk::cdc1::MAX;
use hearth_sync_chunk::{Chunker, Manifest};

use super::group::{Answer, Ask};
use super::{Fail, Outcome, Transferred, fail, not_there};
use crate::engine::{Engine, EngineResult, OpRuntime};
use crate::env::Env;
use crate::failure::Failure;
use crate::ids::{Etag, Hash};
use crate::names::LocalPath;
use crate::remote::{
    BlocksLimits, BlocksStart, ChunkSend, ErrorCode, FinishAnswer, ManifestAnswer, ReadAsk,
    RemoteError, UploadState,
};
use crate::store::{Store, Write};
use crate::tree::{LocalRow, NodeRecord, OpRow, OpState, RemoteRow, TransferRow};

/// What one operation's block transfer holds in memory.
#[derive(Clone, Debug, Default)]
pub(crate) struct BlockRun {
    /// A cut under way: the bytes fed so far and the chunker. For an
    /// upload, of the file being sent; for a download, of the old local
    /// version.
    cut: Option<(u64, Chunker)>,
    /// The manifest: the device's own of the file it sends, or Hearth's
    /// (checked) of the version it downloads.
    manifest: Option<Manifest>,
    /// An upload's chunks Hearth still needs, by index; none until a
    /// start or a status said.
    need: Option<VecDeque<u64>>,
    /// How many finishes of this session were answered `blocks_missing`.
    missing_answers: u8,
    /// A download's index of the old local version: each chunk hash's
    /// offset and length there. A hint, read and hashed again at use.
    local: Option<BTreeMap<Hash, (u64, u64)>>,
    /// Fetched ranges whose chunks did not hash as the manifest says.
    fetch_mismatches: u8,
}

/// A hash of the chunk crate as the engine's.
fn hash_of(h: hearth_sync_chunk::Sha256Hash) -> Hash {
    Hash(*h.as_bytes())
}

/// Where a download by blocks stands before its next piece
/// (`blocks_download_prepared`).
enum Prepared {
    /// It goes by plain ranges.
    Plain,
    /// This step went to the manifest or the cut: its outcome.
    Step(Outcome),
    /// Ready: the earlier version's path, to take chunks from.
    Ready(LocalPath),
}

/// What the next step of a cut came to.
enum Cut {
    /// The cut goes on: one more piece was read.
    Going,
    /// The cut is done: the file as cut.
    Done(hearth_sync_chunk::ChunkedFile),
    /// The file is shorter than it was: it changed under the cut.
    Changed,
}

impl<S: Store> Engine<S> {
    /// Block transfer's limits when a file of `size` bytes may move by
    /// blocks: Hearth offers the feature (`Limits::blocks`), the file is
    /// at least `blocksMinFile`, and its manifest can stay within
    /// `blocksChunksMax` (every chunk is at most `MAX`, so a larger file
    /// may not, and goes whole).
    pub(super) fn blocks_limits_for(&self, size: u64) -> Option<BlocksLimits> {
        let b = self.hello.as_ref()?.limits.blocks?;
        let most = (b.chunks_max as u64).saturating_mul(MAX as u64);
        (size >= b.min_file && size <= most).then_some(b)
    }

    /// The operation's block run, made when it has none.
    fn block_run(&mut self, op: &OpRow) -> &mut BlockRun {
        self.runtime
            .entry(op.id)
            .or_default()
            .blocks
            .get_or_insert_with(Box::default)
    }

    /// Whether this operation gave block transfer up in this run.
    pub(super) fn goes_whole(&self, op: &OpRow) -> bool {
        self.runtime.get(&op.id).is_some_and(|rt| rt.whole)
    }

    /// Gives block transfer up for this operation: the file goes whole
    /// (21.7: the feature only ever saves bytes; nothing is listed).
    fn give_up_blocks(&mut self, op: &OpRow) {
        let rt: &mut OpRuntime = self.runtime.entry(op.id).or_default();
        rt.whole = true;
        rt.blocks = None;
    }

    /// One step of a cut of `path`, `size` bytes long: a piece of
    /// `range_size` read and fed to the operation's chunker.
    fn cut_step(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        path: &LocalPath,
        size: u64,
    ) -> EngineResult<Result<Cut, crate::fs::FsError>> {
        let step = self.cfg.range_size.max(1);
        let (offset, mut chunker) = self.block_run(op).cut.take().unwrap_or_default();
        if offset < size {
            let len = step.min(size - offset);
            let bytes = match self.outside(env)?.fs.read(path, offset, len) {
                Ok(b) => b,
                Err(e) => return Ok(Err(e)),
            };
            if bytes.len() as u64 != len {
                self.block_run(op).cut = None;
                return Ok(Ok(Cut::Changed));
            }
            chunker.update(&bytes);
            self.block_run(op).cut = Some((offset + len, chunker));
            return Ok(Ok(Cut::Going));
        }
        Ok(Ok(Cut::Done(chunker.finish())))
    }

    // ----- upload -----

    /// One step of an upload by blocks, in any state from `Planned` to
    /// `Finishing` (the caller sends a file by blocks when
    /// `blocks_limits_for` allows it and the run has not given blocks up,
    /// and goes on by blocks while its transfer row says so).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blocks_upload(
        &mut self,
        env: &mut Env<'_>,
        op: OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        path: &LocalPath,
        expect: Hash,
        session: &str,
        limits: Option<BlocksLimits>,
    ) -> EngineResult<Outcome> {
        // The manifest first, in every state: after a restart it is cut
        // again (kept in memory only).
        let have_manifest = self
            .runtime
            .get(&op.id)
            .and_then(|rt| rt.blocks.as_ref())
            .is_some_and(|b| b.manifest.is_some());
        if !have_manifest {
            match self.cut_step(env, &op, path, l.size)? {
                Ok(Cut::Going) => return Ok(Outcome::Continue(Vec::new())),
                Ok(Cut::Changed) => {
                    self.runtime.remove(&op.id);
                    let mut f = Fail::replan();
                    f.rehash = true;
                    return fail(f);
                }
                Ok(Cut::Done(file)) => {
                    if hash_of(file.hash) != expect || file.size != l.size {
                        // The file changed since its scan (10.4): hashed
                        // again, planned again (a session is aborted by
                        // `fail_op` first).
                        self.runtime.remove(&op.id);
                        let mut f = Fail::replan();
                        f.rehash = true;
                        return fail(f);
                    }
                    let limits = limits.or_else(|| self.blocks_limits_for(l.size));
                    let built = limits.map(|b| Manifest::build(file, b.manifest_limits()));
                    match built {
                        Some(Ok(m)) => self.block_run(&op).manifest = Some(m),
                        _ if op.state == OpState::Planned => {
                            // Too many chunks, or Hearth no longer offers
                            // blocks: whole, from the start.
                            self.give_up_blocks(&op);
                            return Ok(Outcome::Continue(Vec::new()));
                        }
                        _ => return self.blocks_abandon(env, op),
                    }
                }
                Err(e) if not_there(&e) => {
                    self.runtime.remove(&op.id);
                    return fail(Fail::fs(&e).rescan(l.parent));
                }
                Err(e) => {
                    self.runtime.remove(&op.id);
                    return fail(Fail::fs(&e));
                }
            }
        }
        match op.state {
            OpState::Planned => self.blocks_upload_start(env, op, rec, l, expect, session),
            OpState::Transferring => {
                self.blocks_upload_send(env, op, rec, l, path, expect, session)
            }
            OpState::Finishing => self.blocks_upload_finish(env, op, rec, l, expect, session, true),
            _ => fail(Fail::replan()),
        }
    }

    /// The start (21.5): the manifest goes to Hearth, which says what it
    /// needs. A refusal that is block transfer's own sends the file whole.
    fn blocks_upload_start(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        expect: Hash,
        session: &str,
    ) -> EngineResult<Outcome> {
        let Some(target) = self.upload_target(&op, rec)? else {
            return fail(Fail::replan());
        };
        let Some(manifest) = self
            .runtime
            .get(&op.id)
            .and_then(|rt| rt.blocks.as_ref())
            .and_then(|b| b.manifest.clone())
        else {
            return fail(Fail::replan());
        };
        let start = BlocksStart {
            id: session.to_owned(),
            target,
            manifest,
            mtime_us: l.mtime_ns.div_euclid(1000),
            exec: l.exec,
        };
        let Some(epochs) = self.write_epochs(&op)? else {
            return fail(Fail::replan());
        };
        match self.outside(env)?.remote.blocks_start(&start, &epochs) {
            Ok(s) => {
                self.block_run(&op).need = Some(s.need.into_iter().collect());
                op.state = OpState::Transferring;
                let t = TransferRow {
                    op: op.id,
                    temp: None,
                    upload_id: Some(session.to_owned()),
                    total: l.size,
                    chunk_size: 0,
                    done: 0,
                    expect_etag: rec.remote.as_ref().and_then(|r| r.etag.clone()),
                    new_file_id: None,
                    aside: None,
                    blocks: true,
                };
                Ok(Outcome::Continue(vec![
                    Write::PutOp(op),
                    Write::PutTransfer(t),
                ]))
            }
            Err(e)
                if matches!(
                    e.code(),
                    Some(ErrorCode::BlocksUnsupported | ErrorCode::ManifestInvalid)
                ) =>
            {
                // No session was made: whole, under the same id (21.7).
                self.give_up_blocks(&op);
                Ok(Outcome::Continue(Vec::new()))
            }
            Err(e) => self.upload_refused(env, &op, rec, &e, expect),
        }
    }

    /// Sends the next chunk Hearth needs, or, with none left, finishes.
    /// After a restart Hearth's status says what it still needs (21.7).
    #[allow(clippy::too_many_arguments)]
    fn blocks_upload_send(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        path: &LocalPath,
        expect: Hash,
        session: &str,
    ) -> EngineResult<Outcome> {
        let Some(mut t) = self.store.transfer(op.id)? else {
            op.state = OpState::Planned;
            return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
        };
        let need_known = self
            .runtime
            .get(&op.id)
            .and_then(|rt| rt.blocks.as_ref())
            .is_some_and(|b| b.need.is_some());
        if !need_known {
            match self.outside(env)?.remote.blocks_status(session) {
                Ok(s) => match s.state {
                    UploadState::Finished(entry) => {
                        return self.upload_answered_again(env, &op, rec, Some(l), &entry, expect);
                    }
                    UploadState::Finishing => {
                        op.state = OpState::Finishing;
                        return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                    }
                    UploadState::Open => {
                        self.block_run(&op).need = Some(s.need.into_iter().collect());
                    }
                },
                Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {
                    return Ok(self.blocks_session_gone(op));
                }
                Err(e) => return fail(Fail::remote(&e)),
            }
        }
        let next = self
            .runtime
            .get(&op.id)
            .and_then(|rt| rt.blocks.as_ref())
            .and_then(|b| {
                let k = *b.need.as_ref()?.front()?;
                let c = *b
                    .manifest
                    .as_ref()?
                    .chunks()
                    .get(usize::try_from(k).ok()?)?;
                Some((k, c))
            });
        let Some((k, chunk)) = next else {
            // Nothing more to send (an index outside the manifest is not
            // ours to send either: the finish says what is missing).
            op.state = OpState::Finishing;
            self.commit(vec![Write::PutOp(op.clone())])?;
            return self.blocks_upload_finish(env, op, rec, l, expect, session, false);
        };
        // The step's second half: this chunk was sent with the group's
        // (`group`), and Hearth's answer is in hand.
        let held = self
            .answered_chunk(op.id)
            .filter(|(c, _)| c.blocks && c.session == session && c.index == k);
        let sent = if let Some((_, answer)) = held {
            answer
        } else {
            let bytes = match self.outside(env)?.fs.read(path, chunk.offset, chunk.size) {
                Ok(b) => b,
                Err(e) if not_there(&e) => return fail(Fail::fs(&e).rescan(l.parent)),
                Err(e) => return fail(Fail::fs(&e)),
            };
            let hash = Hash::of(&bytes);
            if bytes.len() as u64 != chunk.size || hash != hash_of(chunk.hash) {
                // The file changed under the upload (10.4): the session is
                // aborted (`fail_op`) and the file hashed again.
                self.runtime.remove(&op.id);
                let mut f = Fail::replan();
                f.rehash = true;
                return fail(f);
            }
            let send = ChunkSend {
                session: session.to_owned(),
                index: k,
                body: bytes,
                hash,
                blocks: true,
            };
            match self.grouped(env, &op, Ask::Chunk(send))? {
                None => return Ok(Outcome::Parked),
                Some(Answer::Chunk(_, answer)) => answer,
                Some(_) => return fail(Fail::replan()),
            }
        };
        match sent {
            Ok(()) => {}
            Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {
                return Ok(self.blocks_session_gone(op));
            }
            Err(e) if e.code() == Some(&ErrorCode::HashMismatch) => {
                // The chunk arrived altered (E13): sent again, as a
                // whole upload's chunk would be.
                return self.hash_mismatch(
                    env,
                    &op,
                    Transferred::Upload(expect),
                    "Hearth received a chunk with other bytes than were sent",
                );
            }
            Err(e) => return fail(Fail::remote(&e)),
        }
        if let Some(need) = self.block_run(&op).need.as_mut() {
            need.pop_front();
        }
        t.done += 1;
        Ok(Outcome::Continue(vec![Write::PutTransfer(t)]))
    }

    /// The finish (21.7). `blocks_missing` once sends what it names; a
    /// second time, or a whole that is not the manifest's hash, gives
    /// block transfer up: the session is aborted and the file goes whole.
    // As `upload_finish`.
    #[allow(clippy::too_many_arguments)]
    fn blocks_upload_finish(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        expect: Hash,
        session: &str,
        again: bool,
    ) -> EngineResult<Outcome> {
        let Some(epochs) = self.write_epochs(&op)? else {
            return fail(Fail::replan());
        };
        match self.outside(env)?.remote.blocks_finish(session, &epochs) {
            Ok(FinishAnswer::Done(entry)) if again => {
                self.upload_answered_again(env, &op, rec, Some(l), &entry, expect)
            }
            Ok(FinishAnswer::Done(entry)) => {
                self.upload_answered(&op, rec, Some(l), &entry, expect)
            }
            Ok(FinishAnswer::Finishing(after)) => {
                let wait = i64::try_from(after.max(1)).unwrap_or(60);
                op.next_try_ns = Some(
                    self.timeline
                        .now(env.clock)
                        .saturating_add(wait * 1_000_000_000),
                );
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            }
            Err(e) if e.code() == Some(&ErrorCode::BlocksMissing) => {
                let run = self.block_run(&op);
                run.missing_answers = run.missing_answers.saturating_add(1);
                if run.missing_answers >= 2 {
                    return self.blocks_abandon(env, op);
                }
                run.need = Some(missing_of(&e).into_iter().collect());
                op.state = OpState::Transferring;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            }
            Err(e) if e.code() == Some(&ErrorCode::HashMismatch) => {
                // Every chunk right and the whole not the manifest's: the
                // manifest is wrong (21.7). Whole, after an abort.
                self.blocks_abandon(env, op)
            }
            Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {
                // Finished more than a session's life ago, or never: for
                // a replace, the file says (3.10); else start again and
                // let 8.5 tell.
                if let Some(r) = &rec.remote
                    && let Ok(info) = self.outside(env)?.remote.entry(&r.id)
                    && info.entry.hash == Some(expect)
                    && info.entry.kind == crate::ids::Kind::File
                {
                    return self.upload_done(&op, rec, Some(l), &info.entry, &info.entry, expect);
                }
                Ok(self.blocks_session_gone(op))
            }
            Err(e) => self.upload_refused(env, &op, rec, &e, expect),
        }
    }

    /// Hearth no longer has the session: the upload starts again from its
    /// plan (a new start; the manifest is kept).
    fn blocks_session_gone(&mut self, mut op: OpRow) -> Outcome {
        if let Some(b) = self
            .runtime
            .get_mut(&op.id)
            .and_then(|rt| rt.blocks.as_mut())
        {
            b.need = None;
            b.missing_answers = 0;
        }
        op.state = OpState::Planned;
        Outcome::Continue(vec![Write::PutOp(op)])
    }

    /// Gives a started block session up: it is aborted (one namespace of
    /// ids, 21.7: else the whole upload under the same id is refused
    /// `upload_mismatch`), and the file goes whole from its plan. An abort
    /// that is not answered is tried again by the backoff.
    fn blocks_abandon(&mut self, env: &mut Env<'_>, mut op: OpRow) -> EngineResult<Outcome> {
        let session = self.session_id(&op)?;
        match self.outside(env)?.remote.blocks_abort(&session) {
            Ok(()) => {}
            Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {}
            Err(e) => return fail(Fail::remote(&e)),
        }
        self.give_up_blocks(&op);
        op.state = OpState::Planned;
        Ok(Outcome::Continue(vec![Write::PutOp(op)]))
    }

    // ----- download -----

    /// Steps 0 and 1 of 21.8 for a download by blocks: Hearth's manifest
    /// asked for and checked, and the device's earlier version cut into
    /// its chunks (a piece a step). `Plain` when this download goes by
    /// plain ranges: Hearth does not offer blocks, the file is outside
    /// their limits, its hash is not known, the device holds no earlier
    /// version to take chunks from, or the run gave blocks up.
    fn blocks_download_prepared(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        r: &RemoteRow,
        etag: &Etag,
        total: u64,
    ) -> EngineResult<Prepared> {
        let Some(limits) = self.blocks_limits_for(total) else {
            return Ok(Prepared::Plain);
        };
        let Some(want) = r.hash else {
            return Ok(Prepared::Plain);
        };
        if self.goes_whole(op) || op.target_name.is_some() {
            return Ok(Prepared::Plain);
        }
        // The earlier version: the node's own file on the device.
        let Some(old) = rec
            .local
            .as_ref()
            .filter(|l| l.kind == crate::ids::Kind::File && l.size > 0)
        else {
            return Ok(Prepared::Plain);
        };
        let Some(old_path) = self.path(op.node)? else {
            return Ok(Prepared::Plain);
        };
        // Step 0 of 21.8: Hearth's manifest, checked before any use.
        let manifest_known = self
            .runtime
            .get(&op.id)
            .and_then(|rt| rt.blocks.as_ref())
            .is_some_and(|b| b.manifest.is_some());
        if !manifest_known {
            let answer = self.outside(env)?.remote.manifest(&r.id, etag);
            let parts = match answer {
                Ok(ManifestAnswer::Ready {
                    id,
                    etag: e,
                    manifest,
                }) if id == r.id && e == *etag => manifest,
                // Not cut yet, refused for this file, or an answer about
                // another file or version: whole (21.8).
                Ok(_) => {
                    self.give_up_blocks(op);
                    return Ok(Prepared::Plain);
                }
                Err(RemoteError::Api(a)) if a.code == ErrorCode::BlocksUnsupported => {
                    self.give_up_blocks(op);
                    return Ok(Prepared::Plain);
                }
                Err(e) => return fail(Fail::remote(&e)).map(Prepared::Step),
            };
            let checked = Manifest::validate(&parts, limits.manifest_limits())
                .ok()
                .filter(|m| m.size() == total && m.size() == r.size && hash_of(m.hash()) == want);
            let Some(m) = checked else {
                // The server's fault: whole, nothing of it kept.
                self.give_up_blocks(op);
                return Ok(Prepared::Plain);
            };
            self.block_run(op).manifest = Some(m);
        }
        // The old version cut into its chunks (step 1's index).
        let have_index = self
            .runtime
            .get(&op.id)
            .and_then(|rt| rt.blocks.as_ref())
            .is_some_and(|b| b.local.is_some());
        if !have_index {
            match self.cut_step(env, op, &old_path, old.size)? {
                Ok(Cut::Going) => return Ok(Prepared::Step(Outcome::Continue(Vec::new()))),
                Ok(Cut::Done(file)) => {
                    let index = file
                        .chunks
                        .iter()
                        .map(|c| (hash_of(c.hash), (c.offset, c.size)))
                        .collect();
                    self.block_run(op).local = Some(index);
                }
                Ok(Cut::Changed) | Err(_) => {
                    // The old version could not be read through (moved,
                    // changed, refused): fetched whole, by ranges.
                    self.give_up_blocks(op);
                    return Ok(Prepared::Plain);
                }
            }
        }
        Ok(Prepared::Ready(old_path))
    }

    /// One step of a download by blocks while bytes are still to come
    /// (`done < total`), or `None` when this download goes by plain
    /// ranges (`blocks_download_prepared`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blocks_download(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        r: &RemoteRow,
        etag: &Etag,
        t: &mut TransferRow,
        temp: &LocalPath,
    ) -> EngineResult<Option<Outcome>> {
        let old_path = match self.blocks_download_prepared(env, op, rec, r, etag, t.total)? {
            Prepared::Plain => return Ok(None),
            Prepared::Step(outcome) => return Ok(Some(outcome)),
            Prepared::Ready(path) => path,
        };
        // What this step does, read under one borrow of the run (the
        // manifest and index of a large file are not copied each step):
        // the chunk where the bytes written so far end, where the old
        // version may hold it, and how far a fetch from it would reach.
        let plan = {
            let Some(run) = self.runtime.get(&op.id).and_then(|rt| rt.blocks.as_deref()) else {
                return Ok(None);
            };
            let (Some(manifest), Some(local)) = (run.manifest.as_ref(), run.local.as_ref()) else {
                return Ok(None);
            };
            let chunks = manifest.chunks();
            let at = chunks.partition_point(|c| c.offset + c.size <= t.done);
            match chunks.get(at) {
                // A resume from plain ranges that ended inside a chunk:
                // its rest comes as a range (the whole-file check is the
                // guarantee).
                Some(first) if first.offset != t.done => return Ok(None),
                None => return Ok(None),
                Some(first) => {
                    let here = local
                        .get(&hash_of(first.hash))
                        .copied()
                        .filter(|&(_, size)| size == first.size);
                    // This chunk and the missing ones after it, joined
                    // into one range up to `range_size` (at least one).
                    let mut wanted = vec![*first];
                    let mut len = first.size;
                    for next in &chunks[at + 1..] {
                        if local.contains_key(&hash_of(next.hash))
                            || len + next.size > self.cfg.range_size
                        {
                            break;
                        }
                        len += next.size;
                        wanted.push(*next);
                    }
                    (*first, here, wanted, len)
                }
            }
        };
        let (chunk, here, wanted, len) = plan;
        // Taken from the old version when its bytes are the chunk's now.
        if let Some((offset, size)) = here
            && let Ok(bytes) = self.outside(env)?.fs.read(&old_path, offset, size)
            && bytes.len() as u64 == size
            && Hash::of(&bytes) == hash_of(chunk.hash)
        {
            if let Err(e) = self
                .outside_for_temp(env, op.id)?
                .fs
                .write_at(temp, t.done, &bytes)
            {
                return fail(Fail::fs(&e)).map(Some);
            }
            t.done += size;
            return Ok(Some(Outcome::Continue(vec![Write::PutTransfer(t.clone())])));
        }
        // Never the whole file: a download by blocks keeps what the
        // device holds, and its ranges have requests of their own.
        let ask = ReadAsk {
            id: r.id.clone(),
            etag: etag.clone(),
            offset: t.done,
            len,
            whole: false,
        };
        let ans = match self.read_grouped(env, op, ask)? {
            None => return Ok(Some(Outcome::Parked)),
            Some(Ok(a)) => a,
            Some(Err(e)) => return fail(Fail::remote(&e)).map(Some),
        };
        if ans.bytes.len() as u64 != len || ans.total != t.total || ans.etag != *etag {
            return fail(Fail::new(Failure::Retry { after_s: None })).map(Some);
        }
        // Each fetched chunk must be the manifest's (step 2): a mismatch
        // is tried once more, then the file is fetched whole.
        let mut at = 0usize;
        for want in &wanted {
            let size = usize::try_from(want.size).unwrap_or(usize::MAX);
            let piece = ans
                .bytes
                .get(at..at.saturating_add(size))
                .unwrap_or_default();
            if Hash::of(piece) != hash_of(want.hash) {
                let run = self.block_run(op);
                run.fetch_mismatches = run.fetch_mismatches.saturating_add(1);
                if run.fetch_mismatches >= 2 {
                    self.give_up_blocks(op);
                    return Ok(None);
                }
                return fail(Fail::new(Failure::Retry { after_s: None })).map(Some);
            }
            at += size;
        }
        if let Err(e) = self
            .outside_for_temp(env, op.id)?
            .fs
            .write_at(temp, t.done, &ans.bytes)
        {
            return fail(Fail::fs(&e)).map(Some);
        }
        t.done += len;
        Ok(Some(Outcome::Continue(vec![Write::PutTransfer(t.clone())])))
    }
}

/// The chunk indexes a `blocks_missing` refusal names (its `need`).
fn missing_of(e: &RemoteError) -> Vec<u64> {
    match e {
        RemoteError::Api(a) => a.details.missing.clone(),
        _ => Vec::new(),
    }
}
