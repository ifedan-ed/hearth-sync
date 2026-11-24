//! The simulated Hearth: the sync API of docs/sync-api.md (version 1, the
//! commit `CONTRACT` pins), built from that document alone.
//!
//! One `Hearth` serves every device of a run and the "web user" who acts on
//! it directly. Requests arrive as `Request` values (`request`), one at a
//! time, and are answered as the contract says, section by section; each
//! section is named where it is implemented. Everything it does depends
//! only on the requests and their order and on its own seeded generator
//! (etags, epochs, the 202 of a slow finish), never on a real clock
//! (sync-api.md 17, I13).
//!
//! What is simulated: the feed with its numbering, markers decided when the
//! change is made, `list` flags, paging, cursor expiry by retention, epoch,
//! `ahead` and `invalid`; listings paged by id, never ordered by path;
//! conditional writes, atomic per entry; moves keeping ids also between
//! storages of the primary store; trash and versions; upload sessions with
//! chunk and whole-file hashes and a repeatable finish; the hash check;
//! name refusals (section 13); quota; refusals by path (locks, the virus
//! scanner, rights); a restart that puts finishing sessions back to open;
//! a restore from a backup with new epochs; a new instance id; shares
//! arriving and leaving; several mounts.
//!
//! Choices where the contract leaves one open, each kept here so it can be
//! changed in one place:
//!
//! - Each mount other than home is a share on a storage of its own (one
//!   mount per storage); overlapping mounts (two mounts on one storage)
//!   are not simulated (docs/sim.md).
//! - Markers follow the contract as amended on 2026-11-24 (b): a folder
//!   that leaves a mount gives one marker, for itself; every move inside
//!   a mount leaves a marker too, delivered only when, at the time the
//!   feed is read, its entry is no longer in the mount (it left later with
//!   a folder it had been moved into: docs/contract-questions.md Q6).
//! - "Which file" in the hash check is the lowest id; listing pages are in
//!   id order (sync-api.md 17, I13: made deterministic here).

mod feed;
mod uploads;
mod write;

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_core::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use hearth_sync_core::remote::{
    ApiError, Details, Entry, EntryInfo, ErrorCode, GoneReason, Hello, Limits, MountInfo, Mounts,
    MoveRequest, RemoteError, RemoteResult, UploadStart,
};

use crate::clock::WorldTime;
use crate::rng::SimRng;

pub use uploads::Upload;
pub use write::name_refusal;

/// The limits this Hearth announces (sync-api.md 2). Small on purpose:
/// upload sessions, several chunks, several pages and several ranges
/// happen with files of a few kilobytes, so a run of small scenarios
/// reaches the paths a real 10 GB file takes.
pub fn sim_limits() -> Limits {
    Limits {
        page_max: 1000,
        wait_max: 55,
        body_max: 16 << 10,
        chunk_min: 1 << 10,
        chunk_max: 8 << 10,
        chunks_max: 10_000,
        upload_ttl: 86_400,
        name_bytes_max: 250,
        hashes_max: 1000,
        gone_days: 90,
    }
}

/// One request of the sync API, as data: so the network can lose, repeat
/// or replay it, and so every request is logged the same way.
#[derive(Clone, Debug)]
pub enum Request {
    /// `GET /sync/hello`.
    Hello,
    /// `GET /sync/mounts`.
    Mounts,
    /// `GET /sync/changes`.
    Changes {
        /// The mount.
        mount: MountId,
        /// From where.
        cursor: Cursor,
        /// Page size.
        limit: u32,
    },
    /// `GET /sync/tree`.
    Tree {
        /// The mount.
        mount: MountId,
        /// A folder in it, or its root.
        root: Option<RemoteId>,
        /// The page token.
        page: Option<String>,
        /// Page size.
        limit: u32,
    },
    /// `GET /sync/files/{id}`.
    Entry(RemoteId),
    /// `POST /sync/wait`.
    Wait {
        /// Every followed mount's cursor.
        cursors: Vec<(MountId, Cursor)>,
        /// The tag the client holds.
        tag: String,
        /// Seconds.
        wait_s: u32,
    },
    /// `GET /sync/files/{id}/content`.
    Read {
        /// The file.
        id: RemoteId,
        /// `If-Match`.
        etag: Etag,
        /// Range start.
        offset: u64,
        /// Range length.
        len: u64,
    },
    /// `PUT /sync/files?parent=&name=`.
    CreateFile {
        /// The folder.
        parent: RemoteId,
        /// The name.
        name: String,
        /// The bytes.
        body: Vec<u8>,
        /// `X-Hearth-Hash`.
        hash: Hash,
        /// `X-Hearth-MTime`.
        mtime_us: i64,
        /// `X-Hearth-Exec`.
        exec: bool,
    },
    /// `PUT /sync/files/{id}/content`.
    Replace {
        /// The file.
        id: RemoteId,
        /// Its condition.
        condition: hearth_sync_core::remote::FileCondition,
        /// The bytes.
        body: Vec<u8>,
        /// `X-Hearth-Hash`.
        hash: Hash,
        /// `X-Hearth-MTime`.
        mtime_us: i64,
    },
    /// `POST /sync/folders`.
    MakeFolder {
        /// The folder.
        parent: RemoteId,
        /// The name.
        name: String,
    },
    /// `POST /sync/files/{id}/move`.
    Move {
        /// The entry.
        id: RemoteId,
        /// Where to.
        req: MoveRequest,
    },
    /// `POST /sync/files/{id}/copy`.
    Copy {
        /// The source.
        id: RemoteId,
        /// The folder.
        parent: RemoteId,
        /// The name.
        name: String,
        /// The source's hash.
        if_hash: Hash,
    },
    /// `DELETE /sync/files/{id}` of a file.
    DeleteFile {
        /// The file.
        id: RemoteId,
        /// Its condition.
        condition: hearth_sync_core::remote::FileCondition,
    },
    /// `DELETE /sync/files/{id}` of a folder.
    DeleteFolder {
        /// The folder.
        id: RemoteId,
        /// `X-Hearth-If-Unchanged-Since`.
        cursor: Cursor,
    },
    /// `POST /sync/uploads`.
    UploadStart(UploadStart),
    /// `PUT /sync/uploads/{id}/{n}`.
    UploadChunk {
        /// The session.
        id: String,
        /// The chunk's number.
        n: u64,
        /// Its bytes.
        body: Vec<u8>,
        /// Its hash.
        hash: Hash,
    },
    /// `GET /sync/uploads/{id}`.
    UploadStatus(String),
    /// `POST /sync/uploads/{id}/finish`.
    UploadFinish(String),
    /// `DELETE /sync/uploads/{id}`.
    UploadAbort(String),
    /// `POST /sync/hashes/have`.
    HashesHave {
        /// The mount.
        mount: MountId,
        /// The hashes.
        hashes: Vec<Hash>,
    },
}

impl Request {
    /// Whether the request changes something on Hearth when it succeeds
    /// (a write of sync-api.md 9 and 10).
    pub fn is_write(&self) -> bool {
        matches!(
            self,
            Request::CreateFile { .. }
                | Request::Replace { .. }
                | Request::MakeFolder { .. }
                | Request::Move { .. }
                | Request::Copy { .. }
                | Request::DeleteFile { .. }
                | Request::DeleteFolder { .. }
                | Request::UploadFinish(_)
        )
    }

    /// A short name for logs.
    pub fn name(&self) -> &'static str {
        match self {
            Request::Hello => "hello",
            Request::Mounts => "mounts",
            Request::Changes { .. } => "changes",
            Request::Tree { .. } => "tree",
            Request::Entry(_) => "entry",
            Request::Wait { .. } => "wait",
            Request::Read { .. } => "read",
            Request::CreateFile { .. } => "create",
            Request::Replace { .. } => "replace",
            Request::MakeFolder { .. } => "mkdir",
            Request::Move { .. } => "move",
            Request::Copy { .. } => "copy",
            Request::DeleteFile { .. } => "delete-file",
            Request::DeleteFolder { .. } => "delete-folder",
            Request::UploadStart(_) => "upload-start",
            Request::UploadChunk { .. } => "upload-chunk",
            Request::UploadStatus(_) => "upload-status",
            Request::UploadFinish(_) => "upload-finish",
            Request::UploadAbort(_) => "upload-abort",
            Request::HashesHave { .. } => "hashes-have",
        }
    }
}

/// An answer, typed as the `Remote` trait returns it.
#[derive(Clone, Debug)]
pub enum Answer {
    /// hello.
    Hello(Hello),
    /// mounts.
    Mounts(Mounts),
    /// changes.
    Changes(hearth_sync_core::remote::ChangesPage),
    /// tree.
    Tree(hearth_sync_core::remote::TreePage),
    /// one entry.
    Info(EntryInfo),
    /// wait.
    Wait(hearth_sync_core::remote::WaitAnswer),
    /// read.
    Read(hearth_sync_core::remote::ReadAnswer),
    /// a write's entry.
    Entry(Entry),
    /// a delete's marker reason.
    Gone(GoneReason),
    /// an upload session.
    Session(hearth_sync_core::remote::UploadSession),
    /// a chunk or an abort: nothing to say.
    Unit,
    /// a finish.
    Finish(hearth_sync_core::remote::FinishAnswer),
    /// the hash check.
    Have(Vec<hearth_sync_core::remote::HaveHash>),
}

/// One stored entry (sync-api.md 5), with what the server keeps beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ent {
    /// Its number (the id is its decimal form).
    pub id: u64,
    /// The storage it is on.
    pub storage: String,
    /// The folder holding it; none for a mount's root.
    pub parent: Option<u64>,
    /// NFC, exact case.
    pub name: String,
    /// File or folder.
    pub kind: Kind,
    /// A file's bytes.
    pub bytes: Vec<u8>,
    /// Known content hash (none: "changed behind Hearth's back", not yet
    /// hashed, sync-api.md 18.2).
    pub hash: Option<Hash>,
    /// A file's etag.
    pub etag: Option<String>,
    /// Microseconds.
    pub mtime_us: i64,
    /// The execute bit.
    pub exec: bool,
    /// The number of its last change.
    pub seq: u64,
    /// The number of the move or restore that put a folder where it is
    /// (the `list` flag, sync-api.md 6.3).
    pub placed_seq: Option<u64>,
    /// In the trash.
    pub trashed: bool,
}

/// A removal marker (sync-api.md 6.1, 6.3), decided when it is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    /// Its number.
    pub seq: u64,
    /// The entry that left.
    pub id: u64,
    /// Why.
    pub reason: GoneReason,
    /// A move inside the mount: delivered only if, when the feed is read,
    /// the entry is no longer in the mount (sync-api.md 6.3, 2026-11-24 b).
    pub inner: bool,
}

/// One storage's feed row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Storage {
    /// The restore epoch.
    pub epoch: String,
    /// The last number given.
    pub head: u64,
    /// Markers kept (sync-api.md 6.8).
    pub markers: Vec<Marker>,
    /// Cursors below this have lost markers: expired by retention.
    pub floor: u64,
}

/// A mount as the person has it (sync-api.md 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountDef {
    /// Its id.
    pub id: String,
    /// `home` or `share`.
    pub kind: String,
    /// Its storage (one mount per storage here).
    pub storage: String,
    /// Its root entry.
    pub root: u64,
    /// Where it sits in the person's tree.
    pub path: String,
    /// Rights bits.
    pub perms: u32,
    /// Deletes go to the trash.
    pub trash: bool,
    /// Replaced content is kept as a version.
    pub versions: bool,
    /// Present now (a share that left, or has not arrived, is not).
    pub present: bool,
}

/// What a refused path answers to writes (an operator's or another
/// person's doing: a lock, the virus scanner, rights; sync-api.md 14.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// 423 `locked`.
    Locked,
    /// 422 `infected` (writes of content only).
    Infected,
    /// 403 `no_permission`.
    Forbidden,
    /// 507 `quota`.
    Quota,
}

/// Everything a restore from a backup puts back (sync-api.md 6.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HearthState {
    /// Every entry, trashed ones included.
    pub entries: BTreeMap<u64, Ent>,
    /// The next entry number.
    pub next_id: u64,
    /// Feed rows by storage key.
    pub storages: BTreeMap<String, Storage>,
    /// Mounts, present or not.
    pub mounts: Vec<MountDef>,
    /// Contents kept as versions.
    pub versions: BTreeSet<Hash>,
    /// Upload sessions.
    pub uploads: BTreeMap<String, Upload>,
    /// The mounts tag's counter.
    pub tag: u64,
}

/// The simulated server.
pub struct Hearth {
    /// The persistent state (what a restore puts back).
    pub state: HearthState,
    /// The instance id (sync-api.md 2).
    pub instance: String,
    /// A backup taken at the last quiet point.
    backup: Option<HearthState>,
    /// The world's time.
    pub time: WorldTime,
    rng: SimRng,
    /// Refused paths in the person's tree.
    pub refused: BTreeMap<String, Refusal>,
    /// Bytes the account may hold (none: unlimited).
    pub quota: Option<u64>,
    /// Every content that ever left a file by trash-emptying or a final
    /// delete: what the contract makes final (no trash, no versions).
    pub finally_removed: BTreeSet<Hash>,
    /// The content each etag named (etags are never reused).
    etag_hashes: BTreeMap<String, Hash>,
}

/// A refusal with the contract's body.
pub(crate) fn refuse(status: u16, code: &str, details: Details) -> RemoteError {
    RemoteError::Api(Box::new(ApiError {
        status,
        code: ErrorCode::parse(code, status),
        message: code.replace('_', " "),
        details,
        retry_after_s: None,
    }))
}

/// A refusal with nothing in `details`.
pub(crate) fn refuse0(status: u16, code: &str) -> RemoteError {
    refuse(status, code, Details::default())
}

/// The id's decimal form.
pub(crate) fn rid(id: u64) -> RemoteId {
    RemoteId(id.to_string())
}

impl Hearth {
    /// An empty Hearth with a home mount and the given shares (not yet
    /// present when `present` is false).
    pub fn new(time: WorldTime, seed: u64, shares: &[(String, u32, bool, bool, bool)]) -> Hearth {
        let mut rng = SimRng::split(seed, "hearth");
        let instance = format!("inst-{:016x}", rng.draw());
        let mut state = HearthState {
            entries: BTreeMap::new(),
            next_id: 100,
            storages: BTreeMap::new(),
            mounts: Vec::new(),
            versions: BTreeSet::new(),
            uploads: BTreeMap::new(),
            tag: 1,
        };
        let now = time.now_us();
        let add = |state: &mut HearthState,
                   rng: &mut SimRng,
                   id: &str,
                   kind: &str,
                   storage: &str,
                   path: &str,
                   perms: u32,
                   trash: bool,
                   versions: bool,
                   present: bool| {
            let root = state.next_id;
            state.next_id += 1;
            let name = path.rsplit('/').next().unwrap_or("").to_owned();
            state.storages.insert(
                storage.to_owned(),
                Storage {
                    epoch: format!("e_{:012x}", rng.draw() >> 16),
                    head: 1,
                    markers: Vec::new(),
                    floor: 0,
                },
            );
            state.entries.insert(
                root,
                Ent {
                    id: root,
                    storage: storage.to_owned(),
                    parent: None,
                    name,
                    kind: Kind::Folder,
                    bytes: Vec::new(),
                    hash: None,
                    etag: None,
                    mtime_us: now,
                    exec: false,
                    seq: 1,
                    placed_seq: None,
                    trashed: false,
                },
            );
            state.mounts.push(MountDef {
                id: id.to_owned(),
                kind: kind.to_owned(),
                storage: storage.to_owned(),
                root,
                path: path.to_owned(),
                perms,
                trash,
                versions,
                present,
            });
        };
        add(
            &mut state, &mut rng, "home", "home", "home:1", "", 31, true, true, true,
        );
        for (i, (path, perms, trash, versions, present)) in shares.iter().enumerate() {
            add(
                &mut state,
                &mut rng,
                &format!("share:{}", i + 1),
                "share",
                &format!("home:{}", i + 2),
                path,
                *perms,
                *trash,
                *versions,
                *present,
            );
        }
        Hearth {
            state,
            instance,
            backup: None,
            time,
            rng,
            refused: BTreeMap::new(),
            quota: None,
            finally_removed: BTreeSet::new(),
            etag_hashes: BTreeMap::new(),
        }
    }

    /// Answers one request (the dispatcher of the whole contract).
    pub fn request(&mut self, req: &Request) -> RemoteResult<Answer> {
        match req {
            Request::Hello => Ok(Answer::Hello(self.hello())),
            Request::Mounts => Ok(Answer::Mounts(self.mounts())),
            Request::Changes {
                mount,
                cursor,
                limit,
            } => self.changes(mount, cursor, *limit).map(Answer::Changes),
            Request::Tree {
                mount,
                root,
                page,
                limit,
            } => self
                .tree(mount, root.as_ref(), page.as_deref(), *limit)
                .map(Answer::Tree),
            Request::Entry(id) => self.entry_info(id).map(Answer::Info),
            Request::Wait {
                cursors,
                tag,
                wait_s,
            } => Ok(Answer::Wait(self.wait(cursors, tag, *wait_s))),
            Request::Read {
                id,
                etag,
                offset,
                len,
            } => self.read(id, etag, *offset, *len).map(Answer::Read),
            Request::CreateFile {
                parent,
                name,
                body,
                hash,
                mtime_us,
                exec,
            } => self
                .create_file(parent, name, body, *hash, *mtime_us, *exec)
                .map(Answer::Entry),
            Request::Replace {
                id,
                condition,
                body,
                hash,
                mtime_us,
            } => self
                .replace(id, condition, body, *hash, *mtime_us)
                .map(Answer::Entry),
            Request::MakeFolder { parent, name } => {
                self.make_folder(parent, name).map(Answer::Entry)
            }
            Request::Move { id, req } => self.move_entry(id, req).map(Answer::Entry),
            Request::Copy {
                id,
                parent,
                name,
                if_hash,
            } => self.copy(id, parent, name, *if_hash).map(Answer::Entry),
            Request::DeleteFile { id, condition } => {
                self.delete_file(id, condition).map(Answer::Gone)
            }
            Request::DeleteFolder { id, cursor } => {
                self.delete_folder(id, cursor).map(Answer::Gone)
            }
            Request::UploadStart(s) => self.upload_start(s).map(Answer::Session),
            Request::UploadChunk { id, n, body, hash } => self
                .upload_chunk(id, *n, body, *hash)
                .map(|()| Answer::Unit),
            Request::UploadStatus(id) => self.upload_status(id).map(Answer::Session),
            Request::UploadFinish(id) => self.upload_finish(id).map(Answer::Finish),
            Request::UploadAbort(id) => {
                self.upload_abort(id);
                Ok(Answer::Unit)
            }
            Request::HashesHave { mount, hashes } => {
                self.hashes_have(mount, hashes).map(Answer::Have)
            }
        }
    }

    // ----- discovery and mounts (sections 2 and 4) -----------------------

    fn hello(&self) -> Hello {
        Hello {
            instance_id: self.instance.clone(),
            api_min: 1,
            api_max: 1,
            features: ["feed", "wait", "uploads", "hashes", "copy", "exec"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            limits: sim_limits(),
        }
    }

    /// A number that moves whenever anything a device could learn from the
    /// feed or the mounts changes (the runner wakes quiet devices on it,
    /// as Hearth's wait would answer them).
    pub fn change_mark(&self) -> u64 {
        self.state.storages.values().map(|s| s.head).sum::<u64>() + self.state.tag
    }

    /// The mounts tag now.
    pub fn tag(&self) -> String {
        format!("m_{}", self.state.tag)
    }

    fn mounts(&self) -> Mounts {
        Mounts {
            tag: self.tag(),
            mounts: self
                .state
                .mounts
                .iter()
                .filter(|m| m.present)
                .map(|m| MountInfo {
                    id: MountId(m.id.clone()),
                    kind: m.kind.clone(),
                    storage: m.storage.clone(),
                    epoch: self.state.storages[&m.storage].epoch.clone(),
                    root: rid(m.root),
                    root_type: "folder".into(),
                    path: m.path.clone(),
                    perms: m.perms,
                    trash: m.trash,
                    versions: m.versions,
                    prompt: "always".into(),
                })
                .collect(),
        }
    }

    /// The present mount with this id.
    pub(crate) fn mount(&self, id: &str) -> Option<&MountDef> {
        self.state.mounts.iter().find(|m| m.id == id && m.present)
    }

    /// The present mount an entry is in.
    pub(crate) fn mount_of(&self, e: &Ent) -> Option<&MountDef> {
        self.state
            .mounts
            .iter()
            .find(|m| m.storage == e.storage && m.present)
    }

    // ----- entries -------------------------------------------------------

    /// A live entry (not in the trash) by its id text.
    pub(crate) fn live(&self, id: &RemoteId) -> Option<&Ent> {
        let n: u64 = id.0.parse().ok()?;
        self.state
            .entries
            .get(&n)
            .filter(|e| !e.trashed && self.mount_of(e).is_some())
    }

    /// The entry as the contract shows it (section 5).
    pub(crate) fn wire(&self, e: &Ent) -> Entry {
        let is_root = self.mount_of(e).is_some_and(|m| m.root == e.id);
        Entry {
            id: rid(e.id),
            parent: if is_root { None } else { e.parent.map(rid) },
            name: e.name.clone(),
            kind: e.kind,
            size: (e.kind == Kind::File).then_some(e.bytes.len() as u64),
            mtime_us: e.mtime_us,
            etag: e.etag.clone().map(Etag),
            hash: if e.kind == Kind::File { e.hash } else { None },
            exec: e.exec,
            perms: None,
            crypt: None,
            seq: e.seq,
            list: false,
        }
    }

    fn entry_info(&self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        let e = self.live(id).ok_or_else(|| refuse0(404, "not_found"))?;
        let m = self.mount_of(e).ok_or_else(|| refuse0(404, "not_found"))?;
        Ok(EntryInfo {
            mount: MountId(m.id.clone()),
            entry: self.wire(e),
            lock: None,
        })
    }

    /// The live children of a folder.
    pub(crate) fn children(&self, id: u64) -> Vec<u64> {
        self.state
            .entries
            .values()
            .filter(|e| e.parent == Some(id) && !e.trashed)
            .map(|e| e.id)
            .collect()
    }

    /// The folder and everything live below it.
    pub(crate) fn subtree(&self, id: u64) -> Vec<u64> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            out.extend(self.children(out[i]));
            i += 1;
        }
        out
    }

    /// The entry's path in the person's tree, when it is in a present
    /// mount.
    pub fn path_of(&self, id: u64) -> Option<String> {
        let mut parts = Vec::new();
        let mut cur = self.state.entries.get(&id)?;
        loop {
            let m = self.mount_of(cur)?;
            if m.root == cur.id {
                if !m.path.is_empty() {
                    parts.push(m.path.clone());
                }
                break;
            }
            parts.push(cur.name.clone());
            cur = self.state.entries.get(&cur.parent?)?;
        }
        parts.reverse();
        Some(parts.join("/"))
    }

    /// The live entry at a path of the person's tree.
    pub fn at_path(&self, path: &str) -> Option<u64> {
        let (m, rest) = self.split_path(path)?;
        let mut cur = m.root;
        for part in rest.split('/').filter(|p| !p.is_empty()) {
            cur = *self
                .children(cur)
                .iter()
                .find(|c| self.state.entries[c].name == part)?;
        }
        Some(cur)
    }

    /// The mount a path is in, and the path inside it.
    pub(crate) fn split_path<'a>(&self, path: &'a str) -> Option<(&MountDef, &'a str)> {
        let mut best: Option<(&MountDef, &'a str)> = None;
        for m in self.state.mounts.iter().filter(|m| m.present) {
            let rest = if m.path.is_empty() {
                Some(path)
            } else if path == m.path {
                Some("")
            } else {
                path.strip_prefix(&format!("{}/", m.path))
            };
            if let Some(r) = rest
                && best.is_none_or(|(b, _)| b.path.len() < m.path.len())
            {
                best = Some((m, r));
            }
        }
        best
    }

    /// Takes the storage's next number.
    pub(crate) fn next_seq(&mut self, storage: &str) -> u64 {
        let s = self
            .state
            .storages
            .get_mut(storage)
            .expect("every entry's storage has a feed row");
        s.head += 1;
        s.head
    }

    /// A new random etag for a file version with these bytes, remembered
    /// so a condition can be told by the version it names.
    pub(crate) fn new_etag(&mut self, bytes: &[u8]) -> String {
        let e = format!("{:016x}", self.rng.draw());
        self.etag_hashes.insert(e.clone(), Hash::of(bytes));
        e
    }

    /// The content of the version an etag named, for any etag ever given.
    pub fn etag_hash(&self, etag: &str) -> Option<Hash> {
        self.etag_hashes.get(etag).copied()
    }

    /// A draw from the server's own generator (a slow finish's 202).
    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.rng.chance(percent)
    }

    // ----- what the checkers read ------------------------------------------

    /// Every content hash Hearth holds: current files, versions, trash.
    pub fn all_hashes(&self) -> BTreeSet<Hash> {
        let mut out: BTreeSet<Hash> = self
            .state
            .entries
            .values()
            .filter(|e| e.kind == Kind::File)
            .map(|e| Hash::of(&e.bytes))
            .collect();
        out.extend(self.state.versions.iter().copied());
        out
    }

    /// Hashes in the trash.
    pub fn trash_hashes(&self) -> BTreeSet<Hash> {
        self.state
            .entries
            .values()
            .filter(|e| e.kind == Kind::File && e.trashed)
            .map(|e| Hash::of(&e.bytes))
            .collect()
    }

    /// The person's tree: path -> (folder, or a file's content and mtime).
    pub fn person_tree(&self) -> BTreeMap<String, Option<(Hash, i64)>> {
        let mut out = BTreeMap::new();
        for e in self.state.entries.values().filter(|e| !e.trashed) {
            let Some(m) = self.mount_of(e) else { continue };
            if m.root == e.id {
                if !m.path.is_empty() {
                    out.insert(m.path.clone(), None);
                }
                continue;
            }
            if let Some(p) = self.path_of(e.id) {
                out.insert(
                    p,
                    (e.kind == Kind::File).then(|| (Hash::of(&e.bytes), e.mtime_us)),
                );
            }
        }
        out
    }

    /// The bytes of the file at a path.
    pub fn content_at(&self, path: &str) -> Option<Vec<u8>> {
        let id = self.at_path(path)?;
        let e = &self.state.entries[&id];
        (e.kind == Kind::File).then(|| e.bytes.clone())
    }

    // ----- the operator ----------------------------------------------------

    /// Keeps a backup of the present state (taken at quiet points).
    pub fn take_backup(&mut self) {
        self.backup = Some(self.state.clone());
    }

    /// Restores the last backup and gives every storage a new epoch
    /// (`hearth sync new-epoch`, sync-api.md 6.8). Returns false when there
    /// was no backup.
    pub fn restore(&mut self) -> bool {
        let Some(b) = self.backup.clone() else {
            return false;
        };
        let tag = self.state.tag + 1;
        self.state = b;
        self.state.tag = tag;
        for s in self.state.storages.values_mut() {
            s.epoch = format!("e_{:012x}", self.rng.draw() >> 16);
        }
        true
    }

    /// A restart: finishing sessions go back to open with their chunks
    /// (sync-api.md 10.5); nothing answered is lost (F9).
    pub fn restart(&mut self) {
        for u in self.state.uploads.values_mut() {
            u.restart();
        }
    }

    /// Markers expire: every cursor older than now is expired by
    /// retention (sync-api.md 6.8).
    pub fn expire_cursors(&mut self) {
        for s in self.state.storages.values_mut() {
            s.floor = s.head;
            s.markers.clear();
        }
    }

    /// The person empties the trash: its contents are gone for good.
    pub fn empty_trash(&mut self) {
        let gone: Vec<u64> = self
            .state
            .entries
            .values()
            .filter(|e| e.trashed)
            .map(|e| e.id)
            .collect();
        for id in gone {
            if let Some(e) = self.state.entries.remove(&id)
                && e.kind == Kind::File
            {
                self.finally_removed.insert(Hash::of(&e.bytes));
            }
        }
    }

    /// A share arrives or leaves (sync-api.md 4: the tag changes, no
    /// entries are announced). Returns false when no such share exists.
    pub fn set_share_present(&mut self, path: &str, present: bool) -> bool {
        let Some(m) = self
            .state
            .mounts
            .iter_mut()
            .find(|m| m.path == path && m.kind == "share")
        else {
            return false;
        };
        if m.present == present {
            return false;
        }
        m.present = present;
        self.state.tag += 1;
        true
    }

    /// The instance is replaced by a new one (rebuilt, not restored).
    pub fn new_instance(&mut self) {
        self.instance = format!("inst-{:016x}", self.rng.draw());
    }
}

/// The marker reason of a removal on a mount.
pub(crate) fn removal_reason(trash: bool) -> GoneReason {
    if trash {
        GoneReason::Trashed
    } else {
        GoneReason::Deleted
    }
}
