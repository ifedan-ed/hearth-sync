//! Hearth as one operation's step sees it: every request and answer passes
//! through unchanged, and a write that Hearth refused for the state it
//! assumed (the codes of E23, `failure::refuses_the_assumed_state`), or for
//! a cause R46's slow retry waits out (a lock, a full quota, a scan Hearth
//! could not make: `failure::waits_for_the_slow_retry`), is noted, so that
//! the step ends with what it made of the refusal durable.
//!
//! Why: batches commit unsynced (docs/core-design.md, "The durability
//! boundary"), and the engine's promise not to send a refused request
//! again before Hearth's state is read lives in memory and in the batches
//! that answered the refusal. A power cut that took those batches away
//! made the next start send the same request again with no news between
//! (the power-cut property, 2026-11-29: a `create_file` answered 409
//! `exists` with its own bytes, settled by 8.5, the settling lost, sent a
//! third time). A refusal is rare; one flush after it costs nothing that
//! counts. The same holds for R46's listing of a quota or a scan refusal:
//! lost in a power cut, the next start sent the same write again at once,
//! where R46 allows one a period (review 2026-11-30 delta, G5).
//!
//! What it keeps true: `refused` is true exactly when a write of this step
//! was refused for the state it assumed or for R46's slow retry.

use crate::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use crate::remote::{
    BlocksSession, BlocksStart, ChangesPage, ChunkSend, Entry, EntryInfo, Epochs, FileCondition,
    FinishAnswer, GoneReason, HaveHash, Hello, ManifestAnswer, Mounts, MoveRequest, ReadAnswer,
    ReadAsk, Remote, RemoteResult, TreePage, UploadRequest, UploadSession, UploadStart, WaitAnswer,
};

/// Hearth for one step, noting refused writes.
pub(super) struct Noting<'r> {
    /// The host's Hearth.
    inner: &'r mut dyn Remote,
    /// A write of this step was refused for the state it assumed, or for
    /// R46's slow retry.
    pub(super) refused: bool,
}

impl<'r> Noting<'r> {
    /// Hearth for a step.
    pub(super) fn new(inner: &'r mut dyn Remote) -> Noting<'r> {
        Noting {
            inner,
            refused: false,
        }
    }

    /// Notes a write's answer.
    fn note<T>(&mut self, answer: RemoteResult<T>) -> RemoteResult<T> {
        if let Err(e) = &answer
            && e.code().is_some_and(|c| {
                crate::failure::refuses_the_assumed_state(c)
                    || crate::failure::waits_for_the_slow_retry(c)
            })
        {
            self.refused = true;
        }
        answer
    }
}

impl Remote for Noting<'_> {
    fn hello(&mut self) -> RemoteResult<Hello> {
        self.inner.hello()
    }

    fn mounts(&mut self) -> RemoteResult<Mounts> {
        self.inner.mounts()
    }

    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        self.inner.changes(mount, cursor, limit)
    }

    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        self.inner.tree(mount, root, page, limit)
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        self.inner.entry(id)
    }

    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        mounts_tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        self.inner.wait(cursors, mounts_tag, wait_s)
    }

    fn ack(&mut self, cursors: &[(MountId, Cursor)]) -> RemoteResult<()> {
        self.inner.ack(cursors)
    }

    fn read(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer> {
        self.inner.read(id, etag, offset, len)
    }

    // The trait's shape (9.1).
    #[allow(clippy::too_many_arguments)]
    fn create_file(
        &mut self,
        parent: &RemoteId,
        name: &str,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        exec: bool,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let a = self
            .inner
            .create_file(parent, name, body, hash, mtime_us, exec, epochs);
        self.note(a)
    }

    fn replace_content(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let a = self
            .inner
            .replace_content(id, condition, body, hash, mtime_us, epochs);
        self.note(a)
    }

    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let a = self.inner.make_folder(parent, name, epochs);
        self.note(a)
    }

    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let a = self.inner.move_entry(id, req, epochs);
        self.note(a)
    }

    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let a = self.inner.copy(id, parent, name, if_hash, epochs);
        self.note(a)
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        let a = self.inner.delete_file(id, condition, epochs);
        self.note(a)
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        let a = self.inner.delete_folder(id, unchanged_since, epochs);
        self.note(a)
    }

    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        let a = self.inner.upload_start(start, epochs);
        self.note(a)
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.inner.upload_chunk(id, n, body, hash)
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        self.inner.upload_status(id)
    }

    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        let a = self.inner.upload_finish(id, epochs);
        self.note(a)
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.inner.upload_abort(id)
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        self.inner.hashes_have(mount, hashes)
    }

    // Block transfer (21): the start and the finish are noted as the
    // whole-file session's are (each may make the file); a chunk, a
    // status, an abort and a manifest change no mount.
    fn blocks_start(
        &mut self,
        start: &BlocksStart,
        epochs: &Epochs,
    ) -> RemoteResult<BlocksSession> {
        let a = self.inner.blocks_start(start, epochs);
        self.note(a)
    }

    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.inner.blocks_chunk(id, index, body, hash)
    }

    fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession> {
        self.inner.blocks_status(id)
    }

    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        let a = self.inner.blocks_finish(id, epochs);
        self.note(a)
    }

    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.inner.blocks_abort(id)
    }

    fn manifest(&mut self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer> {
        self.inner.manifest(id, etag)
    }

    // The grouped calls go on as they are, grouped (the trait's own form
    // would send each file alone through this decorator's single calls);
    // every write among their answers is noted like a single one's.
    fn upload_many(
        &mut self,
        requests: &[UploadRequest],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<Entry>>> {
        self.inner
            .upload_many(requests, at_once)
            .into_iter()
            .map(|list| list.into_iter().map(|a| self.note(a)).collect())
            .collect()
    }

    fn read_many(
        &mut self,
        requests: &[Vec<ReadAsk>],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<ReadAnswer>>> {
        self.inner.read_many(requests, at_once)
    }

    fn send_chunks(&mut self, chunks: &[ChunkSend], at_once: usize) -> Vec<RemoteResult<()>> {
        self.inner
            .send_chunks(chunks, at_once)
            .into_iter()
            .map(|a| self.note(a))
            .collect()
    }
}
