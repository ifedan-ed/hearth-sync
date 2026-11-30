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
//! `precondition` and `epoch`, 404, 409 for a place taken or of the wrong
//! kind, 422 `hash_unknown`, and 423 `locked` (a lock's end comes with no
//! number, 6.2, so only a read of the entry may make the request right
//! again). Every write is watched, `upload_finish` included.
//!
//! `Watched` wraps a `Remote` and is that remote for every other purpose
//! (it dereferences to it), so a test reaches the fake Hearth through it
//! as before.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};

use crate::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use crate::remote::{
    Change, ChangesPage, Entry, EntryInfo, Epochs, ErrorCode, FileCondition, FinishAnswer,
    GoneReason, HaveHash, Hello, Mounts, MoveRequest, ReadAnswer, Remote, RemoteResult, TreePage,
    UploadSession, UploadStart, UploadTarget, WaitAnswer,
};

/// A remote whose conditioned requests are watched for repeats.
#[derive(Debug, Default)]
pub struct Watched<R> {
    inner: R,
    /// The requests refused with no news about them since, each with the
    /// entries it names.
    refused: BTreeMap<String, BTreeSet<RemoteId>>,
    /// Every request sent again in a row after its refusal.
    pub repeated: Vec<String>,
}

impl<R> Watched<R> {
    /// Watches a remote.
    pub fn new(inner: R) -> Watched<R> {
        Watched {
            inner,
            refused: BTreeMap::new(),
            repeated: Vec::new(),
        }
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
        if self.refused.contains_key(&key) {
            self.repeated.push(key.clone());
        }
        let answer = call(&mut self.inner);
        match &answer {
            Ok(_) => {
                self.refused.remove(&key);
            }
            Err(e) if e.code().is_some_and(refuses_the_assumed_state) => {
                self.refused
                    .insert(key, names.iter().map(|&n| n.clone()).collect());
            }
            Err(_) => {}
        }
        answer
    }

    /// News about the entries `about` (and what is in them): every refused
    /// request naming one of them may be right again.
    fn news(&mut self, about: &BTreeSet<RemoteId>) {
        self.refused.retain(|_, names| names.is_disjoint(about));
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

/// The codes of a refusal for the state a request assumed (as the
/// executor reads them).
fn refuses_the_assumed_state(code: &ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::Precondition
            | ErrorCode::Epoch
            | ErrorCode::NotFound
            | ErrorCode::Exists
            | ErrorCode::IsFolder
            | ErrorCode::NotFolder
            | ErrorCode::IntoItself
            | ErrorCode::HashUnknown
            | ErrorCode::Locked
    )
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
}
