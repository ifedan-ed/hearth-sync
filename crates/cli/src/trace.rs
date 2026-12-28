//! A trace of everything the engine did to the disk and asked of Hearth,
//! for finding the cause of a fault seen in an end-to-end run.
//!
//! Off unless `HEARTH_SYNC_TRACE` names a file (a slow step of the engine
//! is written too, with how much of it was planning: E136): then `run` wraps the real
//! disk and the real Hearth in the two decorators below, and the watcher's
//! hints are written too. Every line is one call with its arguments and
//! its result, stamped with the wall clock in milliseconds, so it can be
//! laid beside the e2e script's `acts.log` and the server's log.
//!
//! What this keeps true:
//!
//! - The decorators forward every call unchanged and return exactly what
//!   the wrapped one returned: a traced run decides as an untraced one.
//! - Reads of the disk that only look (`stat`, `list_dir`, `read`) and the
//!   bytes of transfers are not written: the trace says what changed and
//!   what was asked, not every look (that would bury the story).
//! - A failure to write the trace never reaches the engine: the line is
//!   lost, the sync is not.
//! - Every write to Hearth is written twice: `send ...` before the request
//!   and the call with its answer after, so a request whose answer was
//!   lost to a kill still shows.

use std::fs::File;
use std::io::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use hearth_sync_core::fs::{DirEntry, Fs, FsResult, Meta};
use hearth_sync_core::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use hearth_sync_core::names::LocalPath;
use hearth_sync_core::remote::{
    BlocksSession, BlocksStart, ChangesPage, ChunkSend, Entry, EntryInfo, Epochs, FileCondition,
    FinishAnswer, GoneReason, HaveHash, Hello, ManifestAnswer, Mounts, MoveRequest, ReadAnswer,
    ReadAsk, Remote, RemoteResult, TreePage, UploadRequest, UploadSession, UploadStart,
    UploadTarget, WaitAnswer,
};
use hearth_sync_core::volume::VolumeFacts;

use crate::host::{HostDisk, HostRemote};

/// The environment variable that turns the trace on and names its file.
pub(crate) const TRACE_VAR: &str = "HEARTH_SYNC_TRACE";

/// The trace file, shared by the disk, Hearth and the watcher's callback.
#[derive(Clone)]
pub(crate) struct Trace {
    out: Arc<Mutex<File>>,
}

impl Trace {
    /// The trace named by `HEARTH_SYNC_TRACE`, appended to; none when the
    /// variable is not set. A file that cannot be opened is an error: a
    /// run asked to be traced must not quietly run without.
    pub(crate) fn from_env() -> std::io::Result<Option<Trace>> {
        let Some(path) = std::env::var_os(TRACE_VAR) else {
            return Ok(None);
        };
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        Ok(Some(Trace {
            out: Arc::new(Mutex::new(file)),
        }))
    }

    /// Writes one line: the time in milliseconds since 1970, a word for
    /// the side (disk, hearth, watch), and the text.
    pub(crate) fn line(&self, side: &str, text: &str) {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        if let Ok(mut f) = self.out.lock() {
            // A lost trace line must never stop the sync (see above).
            let _ = writeln!(f, "{ms} {side} {text}");
        }
    }
}

/// The real disk with every change written to the trace.
pub(crate) struct TracedDisk<D> {
    inner: D,
    trace: Trace,
}

impl<D> TracedDisk<D> {
    /// Wraps a disk.
    pub(crate) fn new(inner: D, trace: Trace) -> Self {
        TracedDisk { inner, trace }
    }

    /// Writes a call and its result, and hands the result back.
    fn note<T: std::fmt::Debug>(&self, call: &str, r: FsResult<T>) -> FsResult<T> {
        self.trace.line("disk", &format!("{call} -> {r:?}"));
        r
    }
}

impl<D: Fs> Fs for TracedDisk<D> {
    fn volume(&mut self) -> FsResult<u64> {
        self.inner.volume()
    }
    fn read_marker(&mut self) -> FsResult<Option<String>> {
        let r = self.inner.read_marker();
        self.note("read_marker", r)
    }
    fn write_marker(&mut self, marker: &str) -> FsResult<()> {
        let r = self.inner.write_marker(marker);
        self.note("write_marker", r)
    }
    fn list_dir(&mut self, dir: &LocalPath) -> FsResult<Vec<DirEntry>> {
        self.inner.list_dir(dir)
    }
    fn stat(&mut self, path: &LocalPath) -> FsResult<Option<Meta>> {
        self.inner.stat(path)
    }
    fn read(&mut self, path: &LocalPath, offset: u64, len: u64) -> FsResult<Vec<u8>> {
        self.inner.read(path, offset, len)
    }
    fn create(&mut self, path: &LocalPath) -> FsResult<()> {
        let r = self.inner.create(path);
        self.note(&format!("create {path:?}"), r)
    }
    fn write_at(&mut self, path: &LocalPath, offset: u64, data: &[u8]) -> FsResult<()> {
        let r = self.inner.write_at(path, offset, data);
        self.note(&format!("write_at {path:?} @{offset} +{}", data.len()), r)
    }
    fn truncate(&mut self, path: &LocalPath, len: u64) -> FsResult<()> {
        let r = self.inner.truncate(path, len);
        self.note(&format!("truncate {path:?} {len}"), r)
    }
    fn set_meta(&mut self, path: &LocalPath, mtime_ns: i64, exec: bool) -> FsResult<()> {
        self.inner.set_meta(path, mtime_ns, exec)
    }
    fn sync_file(&mut self, path: &LocalPath) -> FsResult<()> {
        self.inner.sync_file(path)
    }
    fn sync_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        self.inner.sync_dir(path)
    }
    // Passed on as it is: the disk's own form flushes them together.
    fn sync_many(
        &mut self,
        files: &[LocalPath],
        dirs: &[LocalPath],
        at_once: usize,
    ) -> Vec<FsResult<()>> {
        self.inner.sync_many(files, dirs, at_once)
    }
    // The trace passes the engine's own call on to the disk, which is where
    // its look was made (clippy.toml forbids the call elsewhere).
    #[allow(clippy::disallowed_methods)]
    fn rename_noreplace(&mut self, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
        let r = self.inner.rename_noreplace(from, to);
        self.note(&format!("rename {from:?} -> {to:?}"), r)
    }
    // As `rename_noreplace`: the engine's own call, passed on.
    #[allow(clippy::disallowed_methods)]
    fn exchange(&mut self, a: &LocalPath, b: &LocalPath) -> FsResult<()> {
        let r = self.inner.exchange(a, b);
        self.note(&format!("exchange {a:?} <-> {b:?}"), r)
    }
    fn mkdir(&mut self, path: &LocalPath) -> FsResult<()> {
        let r = self.inner.mkdir(path);
        self.note(&format!("mkdir {path:?}"), r)
    }
    fn remove_empty_dir(&mut self, path: &LocalPath) -> FsResult<()> {
        let r = self.inner.remove_empty_dir(path);
        self.note(&format!("rmdir {path:?}"), r)
    }
    fn remove_temp(&mut self, path: &LocalPath) -> FsResult<()> {
        let r = self.inner.remove_temp(path);
        self.note(&format!("remove_temp {path:?}"), r)
    }
    fn may_write_in(&mut self, dir: &LocalPath) -> FsResult<bool> {
        self.inner.may_write_in(dir)
    }
    fn free_space(&mut self) -> FsResult<u64> {
        self.inner.free_space()
    }
}

impl<D: HostDisk> HostDisk for TracedDisk<D> {
    fn look_again(&mut self) {
        self.trace.line("disk", "look_again");
        self.inner.look_again();
    }
    fn probe(&mut self) -> Result<VolumeFacts, String> {
        self.trace.line("disk", "probe");
        self.inner.probe()
    }
}

/// The real Hearth with every request and its answer written to the
/// trace (bodies of transfers by length only).
pub(crate) struct TracedRemote<R> {
    inner: R,
    trace: Trace,
}

impl<R> TracedRemote<R> {
    /// Wraps a remote.
    pub(crate) fn new(inner: R, trace: Trace) -> Self {
        TracedRemote { inner, trace }
    }

    fn note<T: std::fmt::Debug>(&self, call: &str, r: RemoteResult<T>) -> RemoteResult<T> {
        self.trace.line("hearth", &format!("{call} -> {r:?}"));
        r
    }

    /// Writes a write's request before it is sent: a process killed while
    /// the request is in flight leaves this line and no answer, which is
    /// exactly the case of a lost answer (contract 8.5).
    fn sending(&self, call: &str) {
        self.trace.line("hearth", &format!("send {call}"));
    }
}

impl<R: Remote> Remote for TracedRemote<R> {
    fn hello(&mut self) -> RemoteResult<Hello> {
        let r = self.inner.hello();
        self.note("hello", r)
    }
    fn mounts(&mut self) -> RemoteResult<Mounts> {
        let r = self.inner.mounts();
        self.note("mounts", r)
    }
    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        let r = self.inner.changes(mount, cursor, limit);
        self.note(&format!("changes {mount:?} {cursor:?} {limit}"), r)
    }
    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        let r = self.inner.tree(mount, root, page, limit);
        self.note(&format!("tree {mount:?} {root:?} {page:?} {limit}"), r)
    }
    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        let r = self.inner.entry(id);
        self.note(&format!("entry {id:?}"), r)
    }
    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        mounts_tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        let r = self.inner.wait(cursors, mounts_tag, wait_s);
        self.note(&format!("wait {cursors:?} {wait_s}"), r)
    }
    fn ack(&mut self, cursors: &[(MountId, Cursor)]) -> RemoteResult<()> {
        let r = self.inner.ack(cursors);
        self.note(&format!("ack {cursors:?}"), r)
    }
    fn read(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer> {
        let r = self.inner.read(id, etag, offset, len);
        // The bytes are not written, only how many came.
        let shown = r.as_ref().map(|a| (a.bytes.len(), a.total, a.hash));
        self.trace.line(
            "hearth",
            &format!("read {id:?} {etag:?} @{offset} +{len} -> {shown:?}"),
        );
        r
    }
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
        let call = format!(
            "create_file {parent:?} {name:?} +{} {hash:?} {epochs:?}",
            body.len()
        );
        self.sending(&call);
        let r = self
            .inner
            .create_file(parent, name, body, hash, mtime_us, exec, epochs);
        self.note(&call, r)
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
        let call = format!(
            "replace_content {id:?} {condition:?} +{} {hash:?} {epochs:?}",
            body.len()
        );
        self.sending(&call);
        let r = self
            .inner
            .replace_content(id, condition, body, hash, mtime_us, epochs);
        self.note(&call, r)
    }
    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = format!("make_folder {parent:?} {name:?} {epochs:?}");
        self.sending(&call);
        let r = self.inner.make_folder(parent, name, epochs);
        self.note(&call, r)
    }
    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = format!("move {id:?} {req:?} {epochs:?}");
        self.sending(&call);
        let r = self.inner.move_entry(id, req, epochs);
        self.note(&call, r)
    }
    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        let call = format!("copy {id:?} {parent:?} {name:?} {if_hash:?} {epochs:?}");
        self.sending(&call);
        let r = self.inner.copy(id, parent, name, if_hash, epochs);
        self.note(&call, r)
    }
    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        let call = format!("delete_file {id:?} {condition:?} {epochs:?}");
        self.sending(&call);
        let r = self.inner.delete_file(id, condition, epochs);
        self.note(&call, r)
    }
    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        let call = format!("delete_folder {id:?} {unchanged_since:?} {epochs:?}");
        self.sending(&call);
        let r = self.inner.delete_folder(id, unchanged_since, epochs);
        self.note(&call, r)
    }
    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        let call = format!("upload_start {start:?} {epochs:?}");
        self.sending(&call);
        let r = self.inner.upload_start(start, epochs);
        self.note(&call, r)
    }
    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        let r = self.inner.upload_chunk(id, n, body, hash);
        self.note(&format!("upload_chunk {id} {n} +{}", body.len()), r)
    }

    // The grouped calls are passed on grouped (the trait's own forms
    // would send every file alone through the calls above). Each request
    // is one line: a file alone under the name of its single request, a
    // batch as `batch_files` or `batch_read` with how many files and
    // bytes it carried and how many of them Hearth did.
    fn upload_many(
        &mut self,
        requests: &[UploadRequest],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<Entry>>> {
        let calls: Vec<String> = requests
            .iter()
            .map(|r| match r.files.as_slice() {
                [f] => match &f.target {
                    UploadTarget::Create { parent, name } => format!(
                        "create_file {parent:?} {name:?} +{} {:?} {:?}",
                        f.body.len(),
                        f.hash,
                        r.epochs
                    ),
                    UploadTarget::Replace { file, condition } => format!(
                        "replace_content {file:?} {condition:?} +{} {:?} {:?}",
                        f.body.len(),
                        f.hash,
                        r.epochs
                    ),
                },
                files => format!(
                    "batch_files {} +{} {:?}",
                    files.len(),
                    files.iter().map(|f| f.body.len()).sum::<usize>(),
                    r.epochs
                ),
            })
            .collect();
        for call in &calls {
            self.sending(call);
        }
        let answers = self.inner.upload_many(requests, at_once);
        for (call, list) in calls.iter().zip(&answers) {
            match list.as_slice() {
                [one] => self.trace.line("hearth", &format!("{call} -> {one:?}")),
                many => {
                    let done = many.iter().filter(|a| a.is_ok()).count();
                    let refused: Vec<_> = many.iter().filter_map(|a| a.as_ref().err()).collect();
                    self.trace.line(
                        "hearth",
                        &format!("{call} -> {done} done, not done: {refused:?}"),
                    );
                }
            }
        }
        answers
    }

    fn read_many(
        &mut self,
        requests: &[Vec<ReadAsk>],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<ReadAnswer>>> {
        let answers = self.inner.read_many(requests, at_once);
        for (asks, list) in requests.iter().zip(&answers) {
            match (asks.as_slice(), list.as_slice()) {
                ([a], [r]) => {
                    // The bytes are not written, only how many came.
                    let shown = r.as_ref().map(|x| (x.bytes.len(), x.total, x.hash));
                    self.trace.line(
                        "hearth",
                        &format!(
                            "read {:?} {:?} @{} +{} -> {shown:?}",
                            a.id, a.etag, a.offset, a.len
                        ),
                    );
                }
                (asks, list) => {
                    let came: usize = list
                        .iter()
                        .filter_map(|r| r.as_ref().ok())
                        .map(|x| x.bytes.len())
                        .sum();
                    let failed: Vec<_> = list.iter().filter_map(|r| r.as_ref().err()).collect();
                    self.trace.line(
                        "hearth",
                        &format!(
                            "batch_read {} +{came} -> {} read, not read: {failed:?}",
                            asks.len(),
                            list.len() - failed.len()
                        ),
                    );
                }
            }
        }
        answers
    }

    fn send_chunks(&mut self, chunks: &[ChunkSend], at_once: usize) -> Vec<RemoteResult<()>> {
        let answers = self.inner.send_chunks(chunks, at_once);
        for (c, r) in chunks.iter().zip(&answers) {
            let name = if c.blocks {
                "blocks_chunk"
            } else {
                "upload_chunk"
            };
            self.trace.line(
                "hearth",
                &format!(
                    "{name} {} {} +{} -> {r:?}",
                    c.session,
                    c.index,
                    c.body.len()
                ),
            );
        }
        answers
    }
    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        let r = self.inner.upload_status(id);
        self.note(&format!("upload_status {id}"), r)
    }
    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        let call = format!("upload_finish {id} {epochs:?}");
        self.sending(&call);
        let r = self.inner.upload_finish(id, epochs);
        self.note(&call, r)
    }
    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        let call = format!("upload_abort {id}");
        self.sending(&call);
        let r = self.inner.upload_abort(id);
        self.note(&call, r)
    }
    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        let r = self.inner.hashes_have(mount, hashes);
        self.note(&format!("hashes_have {mount:?} {}", hashes.len()), r)
    }
    fn blocks_start(
        &mut self,
        start: &BlocksStart,
        epochs: &Epochs,
    ) -> RemoteResult<BlocksSession> {
        // The manifest by its size and count only: its hashes would fill
        // the trace.
        let call = format!(
            "blocks_start {} {:?} {} bytes in {} chunks {epochs:?}",
            start.id,
            start.target,
            start.manifest.size(),
            start.manifest.chunks().len()
        );
        self.sending(&call);
        let r = self.inner.blocks_start(start, epochs);
        let shown = r.as_ref().map(|s| s.need.len()).map_err(Clone::clone);
        let _ = self.note(&format!("{call} -> need"), shown);
        r
    }
    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        let r = self.inner.blocks_chunk(id, index, body, hash);
        self.note(&format!("blocks_chunk {id} {index} +{}", body.len()), r)
    }
    fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession> {
        let r = self.inner.blocks_status(id);
        self.note(&format!("blocks_status {id}"), r)
    }
    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        let call = format!("blocks_finish {id} {epochs:?}");
        self.sending(&call);
        let r = self.inner.blocks_finish(id, epochs);
        self.note(&call, r)
    }
    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()> {
        let call = format!("blocks_abort {id}");
        self.sending(&call);
        let r = self.inner.blocks_abort(id);
        self.note(&call, r)
    }
    fn manifest(&mut self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer> {
        let r = self.inner.manifest(id, etag);
        let shown = r.as_ref().map(|a| match a {
            ManifestAnswer::Ready { manifest, .. } => manifest.sizes.len(),
            ManifestAnswer::Computing => 0,
        });
        let _ = self.note(
            &format!("manifest {id:?} {etag:?} -> chunks"),
            shown.map_err(Clone::clone),
        );
        r
    }
}

impl<R: HostRemote> HostRemote for TracedRemote<R> {
    fn failing(&self) -> bool {
        self.inner.failing()
    }

    fn set_limits(&mut self, upload: Option<u64>, download: Option<u64>) {
        self.inner.set_limits(upload, download);
    }
}
