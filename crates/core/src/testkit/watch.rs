//! A watch over the requests an engine sends, for the property tests:
//! the same request with the same condition never goes out twice in a row
//! after Hearth refused it for the state it assumed (E23). "In a row"
//! means with no read of Hearth's state answered in between (a feed page,
//! a tree page, one entry): only news can make the same request right
//! again.
//!
//! `Watched` wraps a `Remote` and is that remote for every other purpose
//! (it dereferences to it), so a test reaches the fake Hearth through it
//! as before.

use std::collections::BTreeSet;
use std::ops::{Deref, DerefMut};

use crate::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use crate::remote::{
    ChangesPage, Entry, EntryInfo, Epochs, ErrorCode, FileCondition, FinishAnswer, GoneReason,
    HaveHash, Hello, Mounts, MoveRequest, ReadAnswer, Remote, RemoteResult, TreePage,
    UploadSession, UploadStart, WaitAnswer,
};

/// A remote whose conditioned requests are watched for repeats.
#[derive(Debug, Default)]
pub struct Watched<R> {
    inner: R,
    /// The requests refused since Hearth's state was last read.
    refused: BTreeSet<String>,
    /// Every request sent again in a row after its refusal.
    pub repeated: Vec<String>,
}

impl<R> Watched<R> {
    /// Watches a remote.
    pub fn new(inner: R) -> Watched<R> {
        Watched {
            inner,
            refused: BTreeSet::new(),
            repeated: Vec::new(),
        }
    }

    /// Sends one conditioned request, named by `key` (its kind, target
    /// and condition), and keeps what its answer means for the watch.
    fn sent<T>(
        &mut self,
        key: String,
        call: impl FnOnce(&mut R) -> RemoteResult<T>,
    ) -> RemoteResult<T> {
        if self.refused.contains(&key) {
            self.repeated.push(key.clone());
        }
        let answer = call(&mut self.inner);
        match &answer {
            Ok(_) => {
                self.refused.remove(&key);
            }
            Err(e) if e.code().is_some_and(refuses_the_assumed_state) => {
                self.refused.insert(key);
            }
            Err(_) => {}
        }
        answer
    }

    /// A read of Hearth's state: once answered, every refused request may
    /// be right again.
    fn news<T>(&mut self, answer: RemoteResult<T>) -> RemoteResult<T> {
        if answer.is_ok() {
            self.refused.clear();
        }
        answer
    }
}

/// The codes of a refusal for the state a request assumed (as the
/// executor reads them).
fn refuses_the_assumed_state(code: &ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::Precondition
            | ErrorCode::NotFound
            | ErrorCode::Exists
            | ErrorCode::IsFolder
            | ErrorCode::NotFolder
            | ErrorCode::IntoItself
            | ErrorCode::HashUnknown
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
        let a = self.inner.mounts();
        self.news(a)
    }

    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        let a = self.inner.changes(mount, cursor, limit);
        self.news(a)
    }

    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        let a = self.inner.tree(mount, root, page, limit);
        self.news(a)
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        let a = self.inner.entry(id);
        self.news(a)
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
        self.sent(format!("read {id:?} {etag:?}"), |r| {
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
        self.sent(format!("create_file {parent:?} {name:?} {hash:?}"), |r| {
            r.create_file(parent, name, body, hash, mtime_us, exec, epochs)
        })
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
            format!("replace_content {id:?} {condition:?} {hash:?}"),
            |r| r.replace_content(id, condition, body, hash, mtime_us, epochs),
        )
    }

    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.sent(format!("make_folder {parent:?} {name:?}"), |r| {
            r.make_folder(parent, name, epochs)
        })
    }

    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.sent(format!("move_entry {id:?} {req:?}"), |r| {
            r.move_entry(id, req, epochs)
        })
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
            format!("copy {id:?} {parent:?} {name:?} {if_hash:?}"),
            |r| r.copy(id, parent, name, if_hash, epochs),
        )
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        self.sent(format!("delete_file {id:?} {condition:?}"), |r| {
            r.delete_file(id, condition, epochs)
        })
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        self.sent(format!("delete_folder {id:?} {unchanged_since:?}"), |r| {
            r.delete_folder(id, unchanged_since, epochs)
        })
    }

    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        self.sent(format!("upload_start {start:?}"), |r| {
            r.upload_start(start, epochs)
        })
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.inner.upload_chunk(id, n, body, hash)
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        self.inner.upload_status(id)
    }

    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        self.inner.upload_finish(id, epochs)
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.inner.upload_abort(id)
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        self.inner.hashes_have(mount, hashes)
    }
}
