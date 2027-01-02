//! Transfers advanced together: one step takes many files' transfers one
//! step on each, and the calls to the outside those steps come to are
//! made once for all of them. That is where a first sync of many small
//! files gets its time: one request carries many files (a batch,
//! sync-api.md 22), several requests are under way at once
//! (`Config::parallel_transfers`), and the flushes of the files and
//! folders the downloads wrote wait together (`Fs::sync_many`), instead
//! of one request and several flushes for every file in turn.
//!
//! How. `Engine::op_work` takes the operation the scheduler chose. When
//! it is a file's transfer in a state that groups (`Engine::groups`), the
//! step also takes the other such transfers that are ready, in the
//! journal's order: every small file's up to `Config::group_ops`, and
//! larger files' up to `Config::parallel_transfers` (`companions`). Each
//! member takes its ordinary step (`run_op`). Where that step's code
//! reaches one of the four grouped calls (a read of content, a whole
//! file sent, a chunk sent, a flush for a download) it parks: the ask is
//! kept here and the step returns `Outcome::Parked`, having committed
//! nothing. When every member has had its turn the asks are sent
//! (`dispatch`), and each parked member's step is run again from its
//! beginning, now finding its answer in hand where it asked.
//!
//! What this module keeps true:
//!
//! - A member's step is the step it takes alone: the same code, the same
//!   checks before the call and the same handling of its answer. A
//!   transfer that steps alone goes the same way, as a group of one;
//!   there is no other way to make these four calls.
//! - A step that parks has changed nothing it will not find again: the
//!   only effects before a park are on the download's own temporary file
//!   (its times) and, for a new file's landing, the rename whose
//!   `Swapping` row was durable before it. Its second run reads the
//!   answer before it would repeat either.
//! - Only transfers of file content group. Everything that has an order
//!   to keep is one operation a step, as before: folders, moves,
//!   removals, conflict steps, an abort, and the swap of a file that
//!   replaces another with the check that
//!   follows it (R24). A member whose step leaves its download in that
//!   window ends the group's step at once, before any grouped call: no
//!   request and no other operation comes before the check (R24 (b)). The members are different items, each with its
//!   own condition on Hearth (I3); what one does says nothing of another,
//!   and Hearth may take the files of a batch in any order.
//! - What Hearth refuses for more than one item is learnt once. The
//!   transfers of the step that first meets such a refusal went together
//!   and are each refused (a mount whose storage is down, R31: one hold,
//!   not one for each; an owner's full quota, R35: each listed). From
//!   then on the holds work as for single steps: a held mount is tried
//!   again by one request, since no companion is taken from a mount that
//!   was refused and not served since, and uploads against a full quota
//!   are not sent.
//! - An ask is sent, and an answer used, only for the operation whose
//!   row in the journal is still the one that parked. An operation that
//!   left meanwhile (another member's refusal resynced its mount, R22)
//!   has its ask dropped unsent, or its answer unread.
//! - No whole upload that was sent leaves a step unrecorded. An answer
//!   left unread (its operation's row changed after it parked, or the
//!   second pass stopped at a landing in R24's window) raises its
//!   operation's `attempt`, as a lost answer does, so its next step
//!   settles the write Hearth may have made (8.5) before anything else
//!   (`record_unread_writes`; review of 2026-12-10, B1).
//! - Every batch committed is durable before the grouped calls of a
//!   group's step are made (the boundary's rule 1: the calls name many
//!   items), unless every call is on a download's own temporary file
//!   whose row is durable (rule 4, as for one download). The calls go
//!   through the boundary's gate (`Engine::outside`), so a transfer that
//!   asks alone, inside its own step, is judged by its footprint (rule
//!   2) as its single call was.
//! - A step puts at most `Config::placements_a_step` downloads in place:
//!   that many changes a person could see in the synced folder, and no
//!   more, happen in one step.
//! - What the asks hold of file content, to send or to be answered, is
//!   at most `Config::group_bytes`, or one ask.
//! - The group is empty between two steps: nothing here outlives the
//!   step, and a stop in the middle loses only answers, which is a lost
//!   answer for each.

use std::collections::BTreeMap;

use super::super::noting::Noting;
use super::super::{Engine, EngineResult};
use crate::env::Env;
use crate::fs::FsResult;
use crate::ids::{Hash, OpId};
use crate::names::LocalPath;
use crate::remote::{
    BatchLimits, ChunkSend, Entry, Epochs, ReadAnswer, ReadAsk, Remote, RemoteError, RemoteResult,
    UploadRequest, WholeUpload,
};
use crate::store::{Store, Write};
use crate::tree::{LocalRow, OpKind, OpRow, OpState};

/// What a step asks of the outside together with other steps.
pub(in crate::engine) enum Ask {
    /// A range of a file's content.
    Read(ReadAsk),
    /// A whole file to send.
    Upload(Box<WholeAsk>),
    /// A chunk of a session.
    Chunk(ChunkSend),
    /// A download's flushes: its temporary file, or the folders its
    /// landing changed. `hash` is what the step read of the file before
    /// it asked, kept for its second half.
    Flush {
        /// Files to flush.
        files: Vec<LocalPath>,
        /// Folders to flush.
        dirs: Vec<LocalPath>,
        /// The file's hash as the step read it.
        hash: Option<Hash>,
    },
}

/// A whole file to send, as its step prepared it.
pub(in crate::engine) struct WholeAsk {
    /// The epochs its write carries.
    pub(in crate::engine) epochs: Epochs,
    /// The file.
    pub(in crate::engine) file: WholeUpload,
    /// The local picture its bytes were read from.
    pub(in crate::engine) local: LocalRow,
}

/// One download's flushes, as `dispatch_flushes` takes them.
struct Flushes {
    /// The download.
    op: OpId,
    /// Files to flush.
    files: Vec<LocalPath>,
    /// Folders to flush.
    dirs: Vec<LocalPath>,
    /// The hash its step kept.
    hash: Option<Hash>,
}

/// A grouped call's answer, with what the step that asked needs of its
/// ask.
pub(in crate::engine) enum Answer {
    /// The range asked, and what came.
    Read(ReadAsk, RemoteResult<ReadAnswer>),
    /// The local picture the bytes were read from, and Hearth's answer.
    Upload(Box<(LocalRow, RemoteResult<Entry>)>),
    /// The chunk sent, and Hearth's answer.
    Chunk(ChunkSend, RemoteResult<()>),
    /// The hash kept, and the first flush that failed, if any.
    Flush(Option<Hash>, FsResult<()>),
}

/// A grouped call gave fewer answers than it was asked for: the one
/// missing is a lost answer (the request may have happened).
fn not_answered() -> RemoteError {
    RemoteError::Lost("a grouped request gave no answer for this file".into())
}

impl Ask {
    /// The bytes of file content this ask holds or will be answered with.
    fn bytes(&self) -> u64 {
        match self {
            Ask::Read(a) => a.len,
            Ask::Upload(w) => w.file.body.len() as u64,
            Ask::Chunk(c) => c.body.len() as u64,
            Ask::Flush { .. } => 0,
        }
    }
}

/// The transfers one step advances together (the module's text).
#[derive(Default)]
pub(in crate::engine) struct Group {
    /// A group step is taking its members' steps: a grouped call parks.
    /// Otherwise it is made at once, for the one step that asks.
    gathering: bool,
    /// The operations parked, each with its row as it parked.
    parked: BTreeMap<OpId, OpRow>,
    /// Their asks.
    asks: BTreeMap<OpId, Ask>,
    /// The answers not yet read by the steps that asked.
    answers: BTreeMap<OpId, Answer>,
    /// The bytes of content the asks hold or will be answered with.
    bytes: u64,
    /// How many members of the step under way were let put a download in
    /// place (`Config::placements_a_step`).
    placed: usize,
    /// An ask found no room for its bytes (`Config::group_bytes`): no
    /// further member steps before the calls are made, since its step
    /// could only read a file's bytes to find the same.
    full: bool,
    /// A write among the grouped calls was refused for the state it
    /// assumed, or for R46's slow retry (`noting`): the step ends with
    /// everything durable.
    refused: bool,
}

impl Group {
    /// Whether this operation's step parked in the step under way.
    fn is_parked(&self, op: OpId) -> bool {
        self.parked.contains_key(&op)
    }

    /// Whether the answer to this operation's grouped call is in hand, not
    /// yet read by its step: that step takes it in and sends nothing.
    pub(in crate::engine) fn has_answer(&self, op: OpId) -> bool {
        self.answers.contains_key(&op)
    }

    /// Whether nothing is held (between steps, always).
    pub(in crate::engine) fn is_empty(&self) -> bool {
        !self.gathering && self.parked.is_empty() && self.asks.is_empty() && self.answers.is_empty()
    }
}

impl<S: Store> Engine<S> {
    /// Whether an operation's next step may be taken together with
    /// others': a download before its swap, a new file's landing, an
    /// upload before its finish. Everything else steps alone.
    pub(in crate::engine) fn groups(&self, op: &OpRow) -> bool {
        match (op.kind, op.state) {
            (OpKind::Download, OpState::Planned | OpState::Transferring | OpState::Verified)
            | (OpKind::Upload | OpKind::UploadNew, OpState::Planned | OpState::Transferring) => {
                true
            }
            (OpKind::Download, OpState::Swapping) => self.lands_next(op),
            _ => false,
        }
    }

    /// Whether this download's next step is a new file's landing: its
    /// `Swapping` row was written in this run and the rename not yet
    /// tried (`OpRuntime::landing`).
    fn lands_next(&self, op: &OpRow) -> bool {
        op.kind == OpKind::Download
            && op.state == OpState::Swapping
            && self
                .runtime
                .get(&op.id)
                .is_some_and(|rt| rt.landing.is_some())
    }

    /// The size below which a file is small for a group: it may share a
    /// batch, and any number of such files (up to `Config::group_ops`)
    /// step together. It is the size from which a new file is first
    /// looked for on Hearth by its hash (`Config::copy_check_min`), so a
    /// small file's only request is the one a batch can carry; and never
    /// above what goes in one request.
    pub(in crate::engine) fn light_max(&self) -> u64 {
        let body_max = self
            .hello
            .as_ref()
            .map_or(self.cfg.small_file_max, |h| h.limits.body_max);
        self.cfg
            .copy_check_min
            .min(self.cfg.small_file_max)
            .min(body_max)
    }

    /// Whether an operation moves a small file (`light_max`), by the size
    /// of the side it reads.
    fn light(&self, op: &OpRow) -> EngineResult<bool> {
        let Some(rec) = self.store.node(op.node)? else {
            return Ok(false);
        };
        let size = match op.kind {
            OpKind::Download => rec.remote.map(|r| r.size),
            _ => rec.local.map(|l| l.size),
        };
        Ok(size.is_some_and(|s| s < self.light_max()))
    }

    /// The other transfers that step with `head`: the ready ones that
    /// group, in the journal's order, small files' up to
    /// `Config::group_ops` in all and larger files' up to
    /// `Config::parallel_transfers` (the head counted in both).
    fn companions(&self, head: &OpRow, now: i64) -> EngineResult<Vec<OpId>> {
        let mut heavy = usize::from(!self.light(head)?);
        let mut out = Vec::new();
        for op in self.ready_ops(now)? {
            if out.len() + 1 >= self.cfg.group_ops {
                break;
            }
            if op.id == head.id || !self.groups(&op) {
                continue;
            }
            // A mount whose storage Hearth said is down (R31) is tried
            // again by one request, not by everything that waits for it:
            // until an operation of the mount is served, only the
            // scheduler's own choice goes there, alone.
            if !self.mount_holds.is_empty()
                && self
                    .store
                    .node(op.node)?
                    .is_some_and(|rec| self.mount_holds.contains_key(&rec.mount))
            {
                continue;
            }
            if !self.light(&op)? {
                if heavy >= self.cfg.parallel_transfers {
                    continue;
                }
                heavy += 1;
            }
            out.push(op.id);
        }
        Ok(out)
    }

    /// One step of a group: `head`, which the scheduler chose, and its
    /// companions (the module's text). The group is empty again when this
    /// returns, whatever it returns.
    pub(in crate::engine) fn run_group(
        &mut self,
        env: &mut Env<'_>,
        head: &OpRow,
        now: i64,
    ) -> EngineResult<()> {
        let mut members = vec![head.id];
        members.extend(self.companions(head, now)?);
        self.group.gathering = true;
        let done = self.group_passes(env, &members, now);
        // A write sent and left unread is recorded as tried before the
        // group lets its answer go (the module's text; review of
        // 2026-12-10, B1).
        let unread = if done.is_ok() {
            self.record_unread_writes(env)
        } else {
            Ok(())
        };
        let refused = self.group.refused;
        self.group = Group::default();
        done?;
        unread?;
        if refused {
            self.make_durable()?;
        }
        Ok(())
    }

    /// Records every whole upload whose answer is left unread as tried,
    /// as a lost answer is (`attempt` raised): the second pass stopped at
    /// a landing in R24's window, or the operation's row changed after it
    /// parked. Hearth may have made the write; with `attempt` above 0 the
    /// operation's next step settles it as the device's own write (8.5,
    /// E84) before anything else, where at 0 it would be taken for a
    /// write never sent: a changed file then became a false conflict
    /// copy, and a file removed came back (review of 2026-12-10, B1;
    /// `tests::rffs_scenes`). An operation that left the journal has
    /// nothing to record: its mount is synced again by content. A chunk
    /// left unread is no write of the file: its session's next step asks
    /// Hearth what it holds.
    fn record_unread_writes(&mut self, env: &Env<'_>) -> EngineResult<()> {
        let unread: Vec<(OpId, Option<LocalRow>)> = self
            .group
            .answers
            .iter()
            .filter_map(|(id, a)| match a {
                Answer::Upload(x) => {
                    let (sent, answer) = &**x;
                    let lost = matches!(answer, Err(RemoteError::Lost(_)));
                    Some((*id, lost.then(|| sent.clone())))
                }
                _ => None,
            })
            .collect();
        let now = self.timeline.now(env.clock);
        for (id, lost) in unread {
            if let Some(mut op) = self.store.op(id)?
                && matches!(op.kind, OpKind::Upload | OpKind::UploadNew)
            {
                op.attempt = op.attempt.saturating_add(1);
                self.settled_ops.remove(&op.id);
                self.awaiting_echo.remove(&op.id);
                if let Some(sent) = lost {
                    self.note_unanswered(&mut op, Some(&sent), now);
                }
                self.commit(vec![Write::PutOp(op)])?;
            }
        }
        Ok(())
    }

    /// The passes of a group's step: every member's step, the landing of
    /// the new files whose names were just looked at, the grouped calls,
    /// and the parked steps again with their answers.
    fn group_passes(&mut self, env: &mut Env<'_>, members: &[OpId], now: i64) -> EngineResult<()> {
        for id in members {
            if self.group.full {
                break;
            }
            if !self.member_step(env, *id, now, true)? {
                return Ok(());
            }
        }
        // A new file's look at its name and its landing are one step for
        // the file alone (`download_swap`); here the looks of all come
        // first, so that one flush of the journal covers every `Swapping`
        // row before the first rename.
        for id in members {
            let lands = !self.group.is_parked(*id)
                && self.store.op(*id)?.is_some_and(|op| self.lands_next(&op));
            // Its place among the step's placements was counted at its
            // look.
            if lands && !self.member_step(env, *id, now, false)? {
                return Ok(());
            }
        }
        self.group.gathering = false;
        self.dispatch(env)?;
        let parked: Vec<OpId> = self.group.parked.keys().copied().collect();
        for id in parked {
            // Only the operation that parked reads the answer: one that
            // left or changed meanwhile leaves it unread (the module's
            // text).
            let Some(row) = self.group.parked.remove(&id) else {
                continue;
            };
            if self.store.op(id)?.as_ref() != Some(&row) {
                continue;
            }
            self.run_op(env, row)?;
            // A landing that failed leaves its download for the file ids
            // to speak for: as in `member_step`, nothing else runs before
            // that operation's next step, the other answers unread.
            let in_window = self
                .store
                .op(id)?
                .is_some_and(|op| matches!(op.state, OpState::Swapping | OpState::Swapped));
            if in_window {
                break;
            }
        }
        Ok(())
    }

    /// One member's step, if its operation is still there, still groups
    /// and is not waiting for a retry. False when the step left its
    /// download between a swap and the check of what it replaced, or
    /// with a rename the file ids must now speak for (R24's window:
    /// `Swapping` or `Swapped`, and not a landing under way): nothing
    /// else may run before that operation's next step, so the group's
    /// step ends there, its asks unsent.
    ///
    /// A member about to put its download in place (a verified download:
    /// the look at a new file's name, which its landing follows in this
    /// step, or the swap of a replaced file; or a landing left from an
    /// earlier step) steps only while the step has placed fewer than
    /// `Config::placements_a_step`; `count` is false for the landing of a
    /// member whose look was counted.
    fn member_step(
        &mut self,
        env: &mut Env<'_>,
        id: OpId,
        now: i64,
        count: bool,
    ) -> EngineResult<bool> {
        let Some(op) = self.store.op(id)? else {
            return Ok(true);
        };
        if !self.groups(&op) || op.next_try_ns.is_some_and(|t| t > now) {
            return Ok(true);
        }
        let places =
            op.kind == OpKind::Download && (op.state == OpState::Verified || self.lands_next(&op));
        if places && count {
            if self.group.placed >= self.cfg.placements_a_step {
                return Ok(true);
            }
            self.group.placed += 1;
        }
        self.run_op(env, op)?;
        let landing = self.runtime.get(&id).is_some_and(|rt| rt.landing.is_some());
        let in_window = !landing
            && self
                .store
                .op(id)?
                .is_some_and(|op| matches!(op.state, OpState::Swapping | OpState::Swapped));
        Ok(!in_window)
    }

    /// A grouped call for one step. In a group's step the ask parks, when
    /// the group has room for its bytes, and nothing is answered: the
    /// caller returns `Outcome::Parked` (without room it does the same,
    /// and asks again at its next step). Otherwise the call is made now,
    /// for this ask alone, and its answer returned.
    pub(in crate::engine) fn grouped(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        ask: Ask,
    ) -> EngineResult<Option<Answer>> {
        let bytes = ask.bytes();
        if self.group.gathering {
            let room = self.group.asks.is_empty()
                || self.group.bytes.saturating_add(bytes) <= self.cfg.group_bytes;
            if room {
                self.group.bytes = self.group.bytes.saturating_add(bytes);
                self.group.parked.insert(op.id, op.clone());
                self.group.asks.insert(op.id, ask);
            } else {
                self.group.full = true;
            }
            return Ok(None);
        }
        self.group.parked.insert(op.id, op.clone());
        self.group.asks.insert(op.id, ask);
        self.dispatch(env)?;
        self.group.parked.remove(&op.id);
        Ok(self.group.answers.remove(&op.id))
    }

    /// A read for one step: the answer in hand when this very range was
    /// asked by the step's first half, else `grouped`. None: parked.
    pub(in crate::engine) fn read_grouped(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        ask: ReadAsk,
    ) -> EngineResult<Option<RemoteResult<ReadAnswer>>> {
        if matches!(self.group.answers.get(&op.id), Some(Answer::Read(asked, _)) if *asked == ask)
            && let Some(Answer::Read(_, answer)) = self.group.answers.remove(&op.id)
        {
            return Ok(Some(answer));
        }
        Ok(match self.grouped(env, op, Ask::Read(ask))? {
            Some(Answer::Read(_, answer)) => Some(answer),
            _ => None,
        })
    }

    /// The answer in hand to this operation's whole upload, if its step
    /// parked one that was sent: the local picture its bytes were read
    /// from, and Hearth's answer.
    pub(in crate::engine) fn answered_upload(
        &mut self,
        op: OpId,
    ) -> Option<(LocalRow, RemoteResult<Entry>)> {
        if !matches!(self.group.answers.get(&op), Some(Answer::Upload(..))) {
            return None;
        }
        match self.group.answers.remove(&op) {
            Some(Answer::Upload(answered)) => Some(*answered),
            _ => None,
        }
    }

    /// The answer in hand to this operation's chunk, if its step parked
    /// one that was sent: the chunk, and Hearth's answer.
    pub(in crate::engine) fn answered_chunk(
        &mut self,
        op: OpId,
    ) -> Option<(ChunkSend, RemoteResult<()>)> {
        if !matches!(self.group.answers.get(&op), Some(Answer::Chunk(..))) {
            return None;
        }
        match self.group.answers.remove(&op) {
            Some(Answer::Chunk(sent, answer)) => Some((sent, answer)),
            _ => None,
        }
    }

    /// The answer in hand to this download's flush, if its step parked
    /// one that was made: the hash the step kept, and how the flush went.
    pub(in crate::engine) fn answered_flush(
        &mut self,
        op: OpId,
    ) -> Option<(Option<Hash>, FsResult<()>)> {
        if !matches!(self.group.answers.get(&op), Some(Answer::Flush(..))) {
            return None;
        }
        match self.group.answers.remove(&op) {
            Some(Answer::Flush(hash, flushed)) => Some((hash, flushed)),
            _ => None,
        }
    }

    /// Makes the grouped calls for every ask whose operation is still the
    /// one that parked, and keeps the answers for the steps' second
    /// halves. Everything committed is durable first.
    fn dispatch(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let mut asks = std::mem::take(&mut self.group.asks);
        self.group.bytes = 0;
        let mut live = BTreeMap::new();
        for (id, row) in &self.group.parked {
            if let Some(ask) = asks.remove(id)
                && self.store.op(*id)?.as_ref() == Some(row)
            {
                live.insert(*id, ask);
            }
        }
        if live.is_empty() {
            return Ok(());
        }
        // The boundary's rule 4 for many downloads at once: a read into a
        // download's temporary file and the flush of that file go ahead
        // of pending batches once the row that names the file is durable.
        // Every other call (a write to Hearth, the flush of the folders a
        // landing changed) is made with everything durable (rule 1).
        let on_temps_only = live.iter().all(|(id, ask)| {
            let on_temp = match ask {
                Ask::Read(_) => true,
                Ask::Flush { dirs, .. } => dirs.is_empty(),
                Ask::Upload(..) | Ask::Chunk(_) => false,
            };
            on_temp && self.temp_row_durable(*id)
        });
        if !on_temps_only {
            // Through the boundary's one gate (`Engine::outside`): in a
            // group's step no operation's step is under way, so every
            // batch is made durable; for a transfer that asks alone, in
            // its own step, its footprint decides as for any of its
            // calls.
            self.outside(env)?;
        }
        let mut reads = Vec::new();
        let mut uploads = Vec::new();
        let mut chunks = Vec::new();
        let mut flushes = Vec::new();
        for (id, ask) in live {
            match ask {
                Ask::Read(a) => reads.push((id, a)),
                Ask::Upload(whole) => uploads.push((id, *whole)),
                Ask::Chunk(c) => chunks.push((id, c)),
                Ask::Flush { files, dirs, hash } => flushes.push(Flushes {
                    op: id,
                    files,
                    dirs,
                    hash,
                }),
            }
        }
        self.dispatch_flushes(env, flushes);
        self.dispatch_reads(env, reads);
        let mut hearth = Noting::new(&mut *env.remote);
        self.dispatch_uploads(&mut hearth, uploads);
        self.dispatch_chunks(&mut hearth, chunks);
        self.group.refused |= hearth.refused;
        Ok(())
    }

    /// Hearth's limits of a batch, for `small` small files that are to
    /// travel now: the bytes as hello gives them, the files a batch at
    /// most hello's and at most the files' share of
    /// `Config::parallel_transfers` requests, so that several batches are
    /// under way together instead of one full one after another. None
    /// where Hearth offers no batches.
    fn batches_of(&self, small: usize) -> Option<BatchLimits> {
        let limits = self.hello.as_ref().and_then(|h| h.limits.batch)?;
        let share = small.div_ceil(self.cfg.parallel_transfers.max(1)).max(1);
        Some(BatchLimits {
            files_max: limits.files_max.min(share),
            bytes_max: limits.bytes_max,
        })
    }

    /// The flushes of every download that asked, each path once.
    fn dispatch_flushes(&mut self, env: &mut Env<'_>, flushes: Vec<Flushes>) {
        if flushes.is_empty() {
            return;
        }
        let mut files: Vec<LocalPath> = Vec::new();
        let mut dirs: Vec<LocalPath> = Vec::new();
        for f in &flushes {
            files.extend(f.files.iter().cloned());
            dirs.extend(f.dirs.iter().cloned());
        }
        files.sort();
        files.dedup();
        dirs.sort();
        dirs.dedup();
        let results = env.fs.sync_many(&files, &dirs, self.cfg.flushes_at_once);
        let (of_files, of_dirs) = results.split_at(files.len().min(results.len()));
        for Flushes {
            op: id,
            files: f,
            dirs: d,
            hash,
        } in flushes
        {
            // The first flush of this download's that failed, files
            // before folders (the order a step alone flushes in); a flush
            // without an answer did not happen.
            let mut outcome = Ok(());
            let named = f
                .iter()
                .map(|p| (p, &files, of_files))
                .chain(d.iter().map(|p| (p, &dirs, of_dirs)));
            for (path, all, answers) in named {
                let answer = all
                    .binary_search(path)
                    .ok()
                    .and_then(|i| answers.get(i))
                    .cloned()
                    .unwrap_or(Err(crate::fs::FsError::NotFound));
                if answer.is_err() {
                    outcome = answer;
                    break;
                }
            }
            self.group.answers.insert(id, Answer::Flush(hash, outcome));
        }
    }

    /// The reads: whole small files share requests where Hearth offers
    /// batches, within its limits; every other range has a request of its
    /// own.
    fn dispatch_reads(&mut self, env: &mut Env<'_>, reads: Vec<(OpId, ReadAsk)>) {
        if reads.is_empty() {
            return;
        }
        let light = self.light_max();
        let small = reads
            .iter()
            .filter(|(_, a)| a.whole && a.len < light)
            .count();
        let batch = self.batches_of(small);
        let mut requests: Vec<Vec<ReadAsk>> = Vec::new();
        // The request still open for whole small files, with its bytes;
        // and where each ask went.
        let mut open: Option<(usize, u64)> = None;
        let mut places = Vec::with_capacity(reads.len());
        for (id, ask) in reads {
            let fits = batch
                .filter(|_| ask.whole && ask.len < light)
                .and_then(|b| {
                    open.filter(|(at, bytes)| {
                        requests[*at].len() < b.files_max && bytes + ask.len <= b.bytes_max
                    })
                });
            let at = if let Some((at, bytes)) = fits {
                open = Some((at, bytes + ask.len));
                requests[at].push(ask.clone());
                at
            } else {
                requests.push(vec![ask.clone()]);
                let at = requests.len() - 1;
                if batch.is_some() && ask.whole && ask.len < light {
                    open = Some((at, ask.len));
                }
                at
            };
            places.push((id, ask, at, requests[at].len() - 1));
        }
        let mut answers: Vec<Vec<Option<RemoteResult<ReadAnswer>>>> = env
            .remote
            .read_many(&requests, self.cfg.parallel_transfers)
            .into_iter()
            .map(|list| list.into_iter().map(Some).collect())
            .collect();
        for (id, ask, at, i) in places {
            // An answer that is not there was not given: a lost answer.
            let answer = answers
                .get_mut(at)
                .and_then(|list| list.get_mut(i))
                .and_then(Option::take)
                .unwrap_or(Err(not_answered()));
            self.group.answers.insert(id, Answer::Read(ask, answer));
        }
    }

    /// The whole files to send: small ones with the same epochs share
    /// requests where Hearth offers batches, within its limits; every
    /// other file has a request of its own.
    fn dispatch_uploads(&mut self, hearth: &mut Noting<'_>, uploads: Vec<(OpId, WholeAsk)>) {
        if uploads.is_empty() {
            return;
        }
        let light = self.light_max();
        let small = uploads
            .iter()
            .filter(|(_, w)| (w.file.body.len() as u64) < light)
            .count();
        let batch = self.batches_of(small);
        let mut requests: Vec<UploadRequest> = Vec::new();
        let mut sizes: Vec<u64> = Vec::new();
        // The request still open for each epochs value, and where each
        // file went.
        let mut open: BTreeMap<Vec<String>, usize> = BTreeMap::new();
        let mut places = Vec::with_capacity(uploads.len());
        let mut locals = Vec::with_capacity(uploads.len());
        for (
            id,
            WholeAsk {
                epochs,
                file,
                local,
            },
        ) in uploads
        {
            let len = file.body.len() as u64;
            let key = epochs.as_slice().to_vec();
            let fits = batch.filter(|_| len < light).and_then(|b| {
                open.get(&key).copied().filter(|at| {
                    requests[*at].files.len() < b.files_max && sizes[*at] + len <= b.bytes_max
                })
            });
            let at = if let Some(at) = fits {
                sizes[at] += len;
                requests[at].files.push(file);
                at
            } else {
                requests.push(UploadRequest {
                    epochs,
                    files: vec![file],
                });
                sizes.push(len);
                let at = requests.len() - 1;
                if batch.is_some() && len < light {
                    open.insert(key, at);
                }
                at
            };
            places.push((id, at, requests[at].files.len() - 1));
            locals.push(local);
        }
        let mut answers: Vec<Vec<Option<RemoteResult<Entry>>>> = hearth
            .upload_many(&requests, self.cfg.parallel_transfers)
            .into_iter()
            .map(|list| list.into_iter().map(Some).collect())
            .collect();
        for ((id, at, i), local) in places.into_iter().zip(locals) {
            let answer = answers
                .get_mut(at)
                .and_then(|list| list.get_mut(i))
                .and_then(Option::take)
                .unwrap_or(Err(not_answered()));
            self.group
                .answers
                .insert(id, Answer::Upload(Box::new((local, answer))));
        }
    }

    /// The chunks, each in its own request.
    fn dispatch_chunks(&mut self, hearth: &mut Noting<'_>, chunks: Vec<(OpId, ChunkSend)>) {
        if chunks.is_empty() {
            return;
        }
        let (ids, sends): (Vec<OpId>, Vec<ChunkSend>) = chunks.into_iter().unzip();
        let mut answers = hearth
            .send_chunks(&sends, self.cfg.parallel_transfers)
            .into_iter();
        for (id, send) in ids.into_iter().zip(sends) {
            let answer = answers.next().unwrap_or(Err(not_answered()));
            self.group.answers.insert(id, Answer::Chunk(send, answer));
        }
    }
}
