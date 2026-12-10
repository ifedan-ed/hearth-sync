//! A watch over the requests an engine sends, for the property tests:
//! the same request with the same condition and the same epochs never
//! goes out twice in a row after Hearth refused it for the state it
//! assumed (E23). "In a row" means with no news about it in between: a feed
//! or tree page, or a read of one entry, that names an entry the request
//! names (its target, the folder it goes into, an entry in that folder).
//! A read about other entries, another mount's feed, or the mounts list is
//! no news about it (review 2026-11-29 finding 10).
//!
//! The refusals watched are those for the state a request assumed: 412
//! `precondition` and `epoch`, 404, 409 for a place taken, of the wrong
//! kind or into itself, 409 `hash_unknown`, and 423 `locked` (a lock's
//! end comes with no number, 6.2, so only a read of the entry may make the
//! request right again). Every write is watched, `upload_finish` included. The watch
//! keeps its own list (`WATCHED_CODES`), written from the contract's
//! table of write errors (sync-api.md 14.2), and not the engine's: an
//! outside check that asked the engine which codes count would drop a code
//! with it (review 2026-11-30 delta, G3). A test holds the two lists equal
//! (`watched_codes_are_the_engines`), so a drift fails it and is seen.
//!
//! R46's slow retry is the one exception the plan makes: a write refused
//! 423 `locked` may go out again unchanged, with no news, once a whole
//! slow period has passed since it was refused, and once more at the
//! lock's `until` where the refusal gave one ("each listed item at most
//! once per period of the slow timer, and once more at a lock's until").
//! The watch is told the time by the world at each step (`World::env`)
//! and holds the engine's period (`slow_period_ns`); a repeat of a locked
//! write sooner than that is a repeat. The other codes of R46's slow
//! retry, 507 `quota` and 503 `scan_unavailable`, assume nothing of the
//! state, so they are not watched here; their once a period is tested by
//! the r46 tests.
//!
//! `Watched` wraps a `Remote` and is that remote for every other purpose
//! (it dereferences to it), so a test reaches the fake Hearth through it
//! as before.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use crate::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use crate::remote::{
    Change, ChangesPage, ChunkSend, Entry, EntryInfo, Epochs, ErrorCode, FileCondition,
    FinishAnswer, GoneReason, HaveHash, Hello, Mounts, MoveRequest, ReadAnswer, ReadAsk, Remote,
    RemoteError, RemoteResult, TreePage, UploadRequest, UploadSession, UploadStart, UploadTarget,
    WaitAnswer,
};

/// The refusals for the state a request assumed, as the contract words
/// them (sync-api.md 14.2: each says the request was planned on a state
/// Hearth no longer has, so the same request with no news between can
/// only be refused again): 412 `precondition` and `epoch`, 404
/// `not_found`, 409 `exists`, `is_folder`, `not_folder`, `into_itself`
/// and `hash_unknown`, and 423 `locked`.
pub const WATCHED_CODES: [&str; 9] = [
    "precondition",
    "epoch",
    "not_found",
    "exists",
    "is_folder",
    "not_folder",
    "into_itself",
    "hash_unknown",
    "locked",
];

/// Whether a refusal with this code is one the watch counts a repeat of
/// (`WATCHED_CODES`).
fn watched(code: &ErrorCode) -> bool {
    // The status does not matter for these words: each names one code.
    WATCHED_CODES
        .iter()
        .any(|w| ErrorCode::parse(w, 0) == *code)
}

/// A remote whose conditioned requests are watched for repeats.
#[derive(Debug)]
pub struct Watched<R> {
    inner: R,
    /// The requests refused with no news about them since.
    refused: BTreeMap<String, Refused>,
    /// Every request sent again in a row after its refusal.
    pub repeated: Vec<String>,
    /// The wall clock at the present step (ns), as `World::env` gives it.
    now_ns: i64,
    /// The engine's slow period (ns), `Config::problem_retry_s` of the
    /// test kit's settings (`World::config`); a test that runs its engine
    /// with another sets this to match.
    pub slow_period_ns: i64,
    /// Every request the engine grouped several files or chunks into, or
    /// sent at once with others: what it was (`upload`, `read`: one
    /// request of that many files; `chunks`: that many requests at once)
    /// and how many. The files themselves then go through the single
    /// calls below, one by one, so every check of the watch and of the
    /// fake Hearth sees each of them as its own request, which is what a
    /// batch means (sync-api.md 22).
    pub grouped: Vec<(&'static str, usize)>,
}

/// One refused request, as the watch keeps it.
#[derive(Debug)]
struct Refused {
    /// The entries it names: news about one of them may make it right.
    names: BTreeSet<RemoteId>,
    /// For a 423 `locked`: when it was refused (ns), and the lock's end
    /// (ns) if the refusal gave one still ahead: R46's slow retry.
    locked: Option<(i64, Option<i64>)>,
}

impl<R: Default> Default for Watched<R> {
    fn default() -> Watched<R> {
        Watched::new(R::default())
    }
}

impl<R> Watched<R> {
    /// Watches a remote.
    pub fn new(inner: R) -> Watched<R> {
        // The period of the test kit's settings, which its engines run
        // with (the slow timer's does not depend on the volume's rules).
        let period_s = super::World::config(crate::names::VolumeRules::LINUX).problem_retry_s;
        Watched {
            inner,
            refused: BTreeMap::new(),
            repeated: Vec::new(),
            grouped: Vec::new(),
            now_ns: 0,
            slow_period_ns: i64::try_from(period_s)
                .unwrap_or(i64::MAX)
                .saturating_mul(1_000_000_000),
        }
    }

    /// The wall clock at the step about to run (`World::env`).
    pub fn at(&mut self, now_ns: i64) {
        self.now_ns = now_ns;
    }

    /// Whether a refused request may go again with no news: only R46's
    /// slow retry of a locked write, a whole period after its refusal or
    /// at the lock's end (or after the clock was set back before the
    /// refusal: a listing written by an earlier run, at a wall clock since
    /// set back, is due at a start, `slow_retries_due`).
    fn slow_retry(&self, r: &Refused) -> bool {
        let Some((at, until)) = r.locked else {
            return false;
        };
        let now = self.now_ns;
        now < at || now >= at.saturating_add(self.slow_period_ns) || until.is_some_and(|u| now >= u)
    }

    /// Sends one conditioned request, named by `key` (its kind, target,
    /// condition and epochs), naming the entries `names`, and keeps what
    /// its answer means for the watch.
    fn sent<T>(
        &mut self,
        key: String,
        names: &[&RemoteId],
        call: impl FnOnce(&mut R) -> RemoteResult<T>,
    ) -> RemoteResult<T> {
        if let Some(r) = self.refused.get(&key)
            && !self.slow_retry(r)
        {
            self.repeated.push(key.clone());
        }
        let answer = call(&mut self.inner);
        match &answer {
            Ok(_) => {
                self.refused.remove(&key);
            }
            Err(e) if e.code().is_some_and(watched) => {
                // A lock's end already past brings no further retry.
                let locked = match e {
                    RemoteError::Api(a) if a.code == ErrorCode::Locked => Some((
                        self.now_ns,
                        a.details
                            .lock
                            .as_ref()
                            .and_then(|l| l.until_us)
                            .map(|u| u.saturating_mul(1_000))
                            .filter(|u| *u > self.now_ns),
                    )),
                    _ => None,
                };
                self.refused.insert(
                    key,
                    Refused {
                        names: names.iter().map(|&n| n.clone()).collect(),
                        locked,
                    },
                );
            }
            Err(_) => {}
        }
        answer
    }

    /// News about the entries `about` (and what is in them): every refused
    /// request naming one of them may be right again.
    fn news(&mut self, about: &BTreeSet<RemoteId>) {
        self.refused.retain(|_, r| r.names.is_disjoint(about));
    }
}

/// The entries a page names: each entry and the folder it is in, and each
/// marker's entry.
fn named_by_changes(changes: &[Change]) -> BTreeSet<RemoteId> {
    let mut out = BTreeSet::new();
    for c in changes {
        match c {
            Change::Upsert(e) => out.extend(named_by_entry(e)),
            Change::Gone { id, .. } => {
                out.insert(id.clone());
            }
            // It names no entry (changelog (q)).
            Change::Policy { .. } => {}
        }
    }
    out
}

/// An entry and the folder it is in.
fn named_by_entry(e: &Entry) -> BTreeSet<RemoteId> {
    let mut out = BTreeSet::from([e.id.clone()]);
    out.extend(e.parent.clone());
    out
}

impl<R> Deref for Watched<R> {
    type Target = R;
    fn deref(&self) -> &R {
        &self.inner
    }
}

impl<R> DerefMut for Watched<R> {
    fn deref_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R: Remote> Remote for Watched<R> {
    fn hello(&mut self) -> RemoteResult<Hello> {
        self.inner.hello()
    }

    // The grouped calls: noted (`grouped`), then each file or chunk as its
    // own request through the single calls of this watch, as the trait's
    // own forms send them.
    fn upload_many(
        &mut self,
        requests: &[UploadRequest],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<Entry>>> {
        let _ = at_once;
        let mut out = Vec::with_capacity(requests.len());
        for r in requests {
            if r.files.len() > 1 {
                self.grouped.push(("upload", r.files.len()));
            }
            out.push(
                r.files
                    .iter()
                    .map(|f| self.upload_whole(f, &r.epochs))
                    .collect(),
            );
        }
        out
    }

    fn read_many(
        &mut self,
        requests: &[Vec<ReadAsk>],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<ReadAnswer>>> {
        let _ = at_once;
        let mut out = Vec::with_capacity(requests.len());
        for asks in requests {
            if asks.len() > 1 {
                self.grouped.push(("read", asks.len()));
            }
            out.push(
                asks.iter()
                    .map(|a| self.read(&a.id, &a.etag, a.offset, a.len))
                    .collect(),
            );
        }
        out
    }

    fn send_chunks(&mut self, chunks: &[ChunkSend], at_once: usize) -> Vec<RemoteResult<()>> {
        if chunks.len() > 1 {
            self.grouped.push(("chunks", chunks.len().min(at_once)));
        }
        chunks
            .iter()
            .map(|c| {
                if c.blocks {
                    self.blocks_chunk(&c.session, c.index, &c.body, c.hash)
                } else {
                    self.upload_chunk(&c.session, c.index, &c.body, c.hash)
                }
            })
            .collect()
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
        let a = self.inner.changes(mount, cursor, limit);
        if let Ok(p) = &a {
            self.news(&named_by_changes(&p.changes));
        }
        a
    }

    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        let a = self.inner.tree(mount, root, page, limit);
        if let Ok(p) = &a {
            let mut about = BTreeSet::new();
            for e in &p.entries {
                about.extend(named_by_entry(e));
            }
            self.news(&about);
        }
        a
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        let a = self.inner.entry(id);
        // Its present state, or that it is not there (a 404 is an answer
        // about it too).
        if a.is_ok() || a.as_ref().err().and_then(|e| e.code()) == Some(&ErrorCode::NotFound) {
            self.news(&BTreeSet::from([id.clone()]));
        }
        a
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
        // The range is not part of the request's assumption: a read of
        // another range at the same etag assumes the same.
        self.sent(format!("read {id:?} {etag:?}"), &[id], |r| {
            r.read(id, etag, offset, len)
        })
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
        self.sent(
            format!("create_file {parent:?} {name:?} {hash:?} {epochs:?}"),
            &[parent],
            |r| r.create_file(parent, name, body, hash, mtime_us, exec, epochs),
        )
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
        self.sent(
            format!("replace_content {id:?} {condition:?} {hash:?} {epochs:?}"),
            &[id],
            |r| r.replace_content(id, condition, body, hash, mtime_us, epochs),
        )
    }

    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.sent(
            format!("make_folder {parent:?} {name:?} {epochs:?}"),
            &[parent],
            |r| r.make_folder(parent, name, epochs),
        )
    }

    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.sent(
            format!("move_entry {id:?} {req:?} {epochs:?}"),
            &[id, &req.parent],
            |r| r.move_entry(id, req, epochs),
        )
    }

    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.sent(
            format!("copy {id:?} {parent:?} {name:?} {if_hash:?} {epochs:?}"),
            &[id, parent],
            |r| r.copy(id, parent, name, if_hash, epochs),
        )
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        self.sent(
            format!("delete_file {id:?} {condition:?} {epochs:?}"),
            &[id],
            |r| r.delete_file(id, condition, epochs),
        )
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        self.sent(
            format!("delete_folder {id:?} {unchanged_since:?} {epochs:?}"),
            &[id],
            |r| r.delete_folder(id, unchanged_since, epochs),
        )
    }

    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        let target = match &start.target {
            UploadTarget::Create { parent, .. } => parent.clone(),
            UploadTarget::Replace { file, .. } => file.clone(),
        };
        self.sent(
            format!("upload_start {start:?} {epochs:?}"),
            &[&target],
            |r| r.upload_start(start, epochs),
        )
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.inner.upload_chunk(id, n, body, hash)
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        self.inner.upload_status(id)
    }

    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        // A finish refused for the state it assumed ends its session
        // (10.5, R26): no news makes the same finish right again.
        self.sent(format!("upload_finish {id:?} {epochs:?}"), &[], |r| {
            r.upload_finish(id, epochs)
        })
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.inner.upload_abort(id)
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        self.inner.hashes_have(mount, hashes)
    }

    fn blocks_start(
        &mut self,
        start: &crate::remote::BlocksStart,
        epochs: &Epochs,
    ) -> RemoteResult<crate::remote::BlocksSession> {
        let target = match &start.target {
            UploadTarget::Create { parent, .. } => parent.clone(),
            UploadTarget::Replace { file, .. } => file.clone(),
        };
        self.sent(
            format!(
                "blocks_start {} {:?} {:?} {epochs:?}",
                start.id,
                start.target,
                start.manifest.hash()
            ),
            &[&target],
            |r| r.blocks_start(start, epochs),
        )
    }

    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.inner.blocks_chunk(id, index, body, hash)
    }

    fn blocks_status(&mut self, id: &str) -> RemoteResult<crate::remote::BlocksSession> {
        self.inner.blocks_status(id)
    }

    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        self.sent(format!("blocks_finish {id:?} {epochs:?}"), &[], |r| {
            r.blocks_finish(id, epochs)
        })
    }

    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.inner.blocks_abort(id)
    }

    fn manifest(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
    ) -> RemoteResult<crate::remote::ManifestAnswer> {
        self.inner.manifest(id, etag)
    }
}

#[cfg(test)]
mod tests {
    use super::{WATCHED_CODES, watched};
    use crate::remote::ErrorCode;

    /// Every error word of the contract's tables (sync-api.md 14.1 to
    /// 14.4), with the status it comes with.
    const CONTRACT_CODES: [(u16, &str); 48] = [
        (400, "bad_request"),
        (400, "sync_api_required"),
        (400, "sync_api_unsupported"),
        (400, "device_required"),
        (400, "cursor_invalid"),
        (400, "page_invalid"),
        (401, "unauthorized"),
        (401, "device_revoked"),
        (403, "forbidden"),
        (403, "client_refused"),
        (403, "account_disabled"),
        (403, "no_permission"),
        (403, "mount_root"),
        (403, "e2ee_required"),
        (404, "not_found"),
        (404, "upload_gone"),
        (409, "exists"),
        (409, "is_folder"),
        (409, "not_folder"),
        (409, "into_itself"),
        (409, "cross_storage"),
        (409, "hash_unknown"),
        (409, "crypt_boundary"),
        (409, "crypt_counter"),
        (409, "upload_mismatch"),
        (409, "upload_incomplete"),
        (409, "upload_finished"),
        (410, "cursor_expired"),
        (411, "length_required"),
        (412, "precondition"),
        (412, "epoch"),
        (413, "too_large"),
        (416, "range"),
        (422, "invalid"),
        (422, "name_refused"),
        (422, "hash_mismatch"),
        (422, "chunk_range"),
        (422, "chunk_size"),
        (422, "infected"),
        (423, "locked"),
        (428, "precondition_required"),
        (429, "throttled"),
        (500, "error"),
        (503, "maintenance"),
        (503, "draining"),
        (503, "unavailable"),
        (503, "scan_unavailable"),
        (507, "quota"),
    ];

    /// G3 (review 2026-11-30 delta): the watch's own list and the engine's
    /// (`failure::refuses_the_assumed_state`) name the same codes, word by
    /// word over the whole contract, and every word of the watch's list is
    /// one of the contract's. A code taken off either list fails here,
    /// where before it was taken off the check along with the engine.
    #[test]
    fn watched_codes_are_the_engines() {
        for w in WATCHED_CODES {
            assert!(
                CONTRACT_CODES.iter().any(|(_, c)| *c == w),
                "{w} is not a word of the contract"
            );
        }
        for (status, word) in CONTRACT_CODES {
            let code = ErrorCode::parse(word, status);
            assert!(
                !matches!(code, ErrorCode::Unknown(_)),
                "{word}: a word of the contract the engine does not know"
            );
            assert_eq!(
                watched(&code),
                crate::failure::refuses_the_assumed_state(&code),
                "{status} {word}: the watch and the engine disagree"
            );
        }
    }
}
