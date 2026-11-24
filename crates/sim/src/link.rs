//! The network between one device and the simulated Hearth: the engine's
//! `Remote`.
//!
//! Every request the engine makes becomes a `Request` value, is numbered,
//! meets the faults armed on this link, reaches Hearth (or not), and is
//! logged with its outcome. The faults are those of docs/sync.md 7.3,
//! "network", each at a numbered request:
//!
//! - offline: nothing gets through;
//! - drop: the connection resets before Hearth acts;
//! - stall: as drop, after the timeout's worth of world time;
//! - lose: Hearth acts, the answer is lost (the client cannot know);
//! - throttle: 429 with `Retry-After`, nothing done;
//! - error: 500 after Hearth acted ("nothing is promised", 14.1);
//! - unavailable: 503 before Hearth acts;
//! - duplicate: the request reaches Hearth again a few requests later
//!   (a retry by a proxy, a replayed packet); the second answer is
//!   discarded;
//! - corrupt: the bytes of a download are altered in flight;
//! - kill: the device's process dies at this request, half the time after
//!   Hearth acted.
//!
//! The link also keeps what the engine was told, so I3 can be judged: an
//! etag or hash the engine conditions a write on must be one an answer
//! gave it (or, for a hash, the content it sent itself).

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use hearth_sync_core::guarantees::{Violation, i3_condition_seen};
use hearth_sync_core::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use hearth_sync_core::remote::{
    ApiError, ChangesPage, Details, Entry, EntryInfo, ErrorCode, FileCondition, FinishAnswer,
    GoneReason, HaveHash, Hello, Mounts, MoveCondition, MoveRequest, ReadAnswer, Remote,
    RemoteError, RemoteResult, TreePage, UploadSession, UploadStart, UploadTarget, WaitAnswer,
};
use hearth_sync_core::tree::Condition;

use crate::hearth::{Answer, Hearth, Request};
use crate::rng::SimRng;

/// Faults armed on a link, by request number counted from when each was
/// armed (`Link::arm` turns a relative position into an absolute one).
#[derive(Clone, Debug, Default)]
pub struct NetFaults {
    /// Nothing gets through.
    pub offline: bool,
    /// Reset before Hearth acts.
    pub drop_at: BTreeSet<u64>,
    /// Stalled past the timeout.
    pub stall_at: BTreeSet<u64>,
    /// Answer lost after Hearth acted.
    pub lose_at: BTreeSet<u64>,
    /// 429.
    pub throttle_at: BTreeSet<u64>,
    /// 500 after Hearth acted.
    pub error_at: BTreeSet<u64>,
    /// 503 before Hearth acts.
    pub unavailable_at: BTreeSet<u64>,
    /// Sent again later.
    pub duplicate_at: BTreeSet<u64>,
    /// The n-th download (counted separately) altered.
    pub corrupt_read_at: BTreeSet<u64>,
    /// The process dies here.
    pub kill_at: BTreeSet<u64>,
}

/// How a request ended, as the trace records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Done, and the answer arrived.
    Done,
    /// Refused with a status and code; nothing changed.
    Refused(u16, String),
    /// Hearth acted; the answer never arrived.
    AnswerLost,
    /// Nothing happened on Hearth.
    Failed,
}

/// What a write was, for the trace (the model's terms: docs/model-needs.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteFacts {
    /// A new file (one request or a session's finish).
    CreateFile,
    /// New content for a file.
    Replace,
    /// A new folder.
    Mkdir,
    /// A move or rename, to this path.
    Move(String),
    /// A file deleted.
    DeleteFile,
    /// A folder deleted with what it holds.
    DeleteFolder,
}

/// The condition a write carried, given by the content of the version
/// it names (etags translated by Hearth's own record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CondFacts {
    /// `If-Match` or `ifHash`: this content.
    Version(Option<Hash>),
    /// `If-None-Match: *`.
    Absent,
    /// A folder's delete.
    UnchangedSince,
    /// A folder's move.
    Seq,
}

/// What the log records of a request beside its name and outcome.
struct Facts {
    path: Option<String>,
    content: Option<Hash>,
    write: Option<WriteFacts>,
    condition: Option<CondFacts>,
    before: Option<Hash>,
}

/// `Facts` as a tuple: path, content, write, condition, before.
type FactTuple = (
    Option<String>,
    Option<Hash>,
    Option<WriteFacts>,
    Option<CondFacts>,
    Option<Hash>,
);

/// One request as logged.
#[derive(Clone, Debug)]
pub struct Logged {
    /// Its number on this link.
    pub n: u64,
    /// Which request.
    pub name: &'static str,
    /// The path concerned on Hearth when it was sent.
    pub path: Option<String>,
    /// The content asked for (a download) or announced (an upload).
    pub content: Option<Hash>,
    /// For writes: what kind.
    pub write: Option<WriteFacts>,
    /// For writes: the condition.
    pub condition: Option<CondFacts>,
    /// For writes: what Hearth held at `path` when it arrived.
    pub before: Option<Hash>,
    /// How it ended.
    pub outcome: Outcome,
}

/// The network between one device and Hearth.
pub struct Link {
    hearth: Rc<RefCell<Hearth>>,
    /// The faults armed now.
    pub faults: NetFaults,
    requests: u64,
    downloads: u64,
    instance: Option<String>,
    rng: SimRng,
    dead: Rc<Cell<bool>>,
    replays: Vec<(u64, Request)>,
    log: Vec<Logged>,
    seen_etags: BTreeSet<(RemoteId, Etag)>,
    seen_hashes: BTreeSet<(RemoteId, Hash)>,
    i3: Vec<Violation>,
}

fn lost(why: &str) -> RemoteError {
    RemoteError::Lost(why.to_owned())
}

fn api(status: u16, code: &str, retry: Option<u64>) -> RemoteError {
    RemoteError::Api(Box::new(ApiError {
        status,
        code: ErrorCode::parse(code, status),
        message: code.to_owned(),
        details: Details::default(),
        retry_after_s: retry,
    }))
}

impl Link {
    /// A link for one device. `dead` is the device's process-death flag.
    pub fn new(hearth: Rc<RefCell<Hearth>>, seed: u64, device: &str, dead: Rc<Cell<bool>>) -> Link {
        Link {
            hearth,
            faults: NetFaults::default(),
            requests: 0,
            downloads: 0,
            instance: None,
            rng: SimRng::split(seed, &format!("link:{device}")),
            dead,
            replays: Vec::new(),
            log: Vec::new(),
            seen_etags: BTreeSet::new(),
            seen_hashes: BTreeSet::new(),
            i3: Vec::new(),
        }
    }

    /// Requests made so far.
    pub fn requests(&self) -> u64 {
        self.requests
    }

    /// Downloads made so far.
    pub fn downloads(&self) -> u64 {
        self.downloads
    }

    /// Takes the requests logged since the last call.
    pub fn take_log(&mut self) -> Vec<Logged> {
        std::mem::take(&mut self.log)
    }

    /// Takes the I3 violations found since the last call.
    pub fn take_i3(&mut self) -> Vec<Violation> {
        std::mem::take(&mut self.i3)
    }

    /// Forgets what the engine had been told: its state database was
    /// deleted, so it knows nothing it is not told again (I12).
    pub fn forget_seen(&mut self) {
        self.seen_etags.clear();
        self.seen_hashes.clear();
    }

    /// Clears every armed fault (faults stop before settling).
    pub fn clear_faults(&mut self) {
        self.faults = NetFaults::default();
        self.replays.clear();
    }

    /// The request number `k` requests from now (for arming faults).
    pub fn at(&self, k: u64) -> u64 {
        self.requests + k.max(1)
    }

    /// The download number `k` downloads from now.
    pub fn download_at(&self, k: u64) -> u64 {
        self.downloads + k.max(1)
    }

    fn note_entry(&mut self, e: &Entry) {
        if let Some(t) = &e.etag {
            self.seen_etags.insert((e.id.clone(), t.clone()));
        }
        if let Some(h) = e.hash {
            self.seen_hashes.insert((e.id.clone(), h));
        }
    }

    fn note_answer(&mut self, a: &Answer) {
        match a {
            Answer::Changes(p) => {
                for c in &p.changes {
                    if let hearth_sync_core::remote::Change::Upsert(e) = c {
                        self.note_entry(e);
                    }
                }
            }
            Answer::Tree(p) => p.entries.iter().for_each(|e| self.note_entry(e)),
            Answer::Info(i) => self.note_entry(&i.entry),
            Answer::Entry(e) | Answer::Finish(FinishAnswer::Done(e)) => self.note_entry(e),
            Answer::Session(s) => {
                if let hearth_sync_core::remote::UploadState::Finished(e) = &s.state {
                    self.note_entry(e);
                }
            }
            _ => {}
        }
    }

    fn note_error(&mut self, e: &RemoteError) {
        if let Some(x) = e.entry() {
            let x = x.clone();
            self.note_entry(&x);
        }
    }

    /// I3, judged by the engine's own guarantee function with what this
    /// link saw the engine told.
    fn judge_i3(&mut self, req: &Request) {
        let (target, cond) = match req {
            Request::Replace { id, condition, .. } | Request::DeleteFile { id, condition } => {
                (Some(id.clone()), file_cond(condition))
            }
            Request::Move { id, req } => (
                Some(id.clone()),
                match &req.condition {
                    MoveCondition::File(c) => file_cond(c),
                    MoveCondition::Folder(s) => Condition::IfSeq(*s),
                },
            ),
            Request::DeleteFolder { id, cursor } => {
                (Some(id.clone()), Condition::UnchangedSince(cursor.clone()))
            }
            Request::UploadStart(s) => match &s.target {
                UploadTarget::Replace { file, condition } => {
                    (Some(file.clone()), file_cond(condition))
                }
                UploadTarget::Create { .. } => (None, Condition::IfNoneMatch),
            },
            _ => return,
        };
        let v = i3_condition_seen(target.as_ref(), &cond, &self.seen_etags, &self.seen_hashes);
        self.i3.extend(v);
    }

    /// The facts of a request for the log, read from Hearth before it
    /// acts.
    fn facts(&self, h: &Hearth, req: &Request) -> Facts {
        let (path, content, write, condition, before) = self.facts_tuple(h, req);
        Facts {
            path,
            content,
            write,
            condition,
            before,
        }
    }

    /// The same facts as a tuple, in `Facts`' field order (one tuple per
    /// kind of request below reads more plainly than five assignments).
    fn facts_tuple(&self, h: &Hearth, req: &Request) -> FactTuple {
        let path_of = |id: &RemoteId| id.0.parse().ok().and_then(|n| h.path_of(n));
        let at = |p: &Option<String>| {
            p.as_deref()
                .and_then(|p| h.content_at(p))
                .map(|b| Hash::of(&b))
        };
        let child = |parent: &RemoteId, name: &str| {
            path_of(parent).map(|p| {
                if p.is_empty() {
                    name.to_owned()
                } else {
                    format!("{p}/{name}")
                }
            })
        };
        let version = |c: &FileCondition| match c {
            FileCondition::IfMatch(t) => CondFacts::Version(h.etag_hash(&t.0)),
            FileCondition::IfHash(x) => CondFacts::Version(Some(*x)),
        };
        match req {
            Request::Read { id, etag, .. } => (path_of(id), h.etag_hash(&etag.0), None, None, None),
            Request::CreateFile {
                parent, name, hash, ..
            } => {
                let p = child(parent, name);
                let b = at(&p);
                (
                    p,
                    Some(*hash),
                    Some(WriteFacts::CreateFile),
                    Some(CondFacts::Absent),
                    b,
                )
            }
            Request::Replace {
                id,
                condition,
                hash,
                ..
            } => {
                let p = path_of(id);
                let b = at(&p);
                (
                    p,
                    Some(*hash),
                    Some(WriteFacts::Replace),
                    Some(version(condition)),
                    b,
                )
            }
            Request::MakeFolder { parent, name } => {
                let p = child(parent, name);
                let b = at(&p);
                (p, None, Some(WriteFacts::Mkdir), Some(CondFacts::Absent), b)
            }
            Request::Move { id, req } => {
                let p = path_of(id);
                let b = at(&p);
                let to = child(&req.parent, &req.name).unwrap_or_default();
                let c = match &req.condition {
                    MoveCondition::File(c) => version(c),
                    MoveCondition::Folder(_) => CondFacts::Seq,
                };
                (p, None, Some(WriteFacts::Move(to)), Some(c), b)
            }
            Request::DeleteFile { id, condition } => {
                let p = path_of(id);
                let b = at(&p);
                (
                    p,
                    None,
                    Some(WriteFacts::DeleteFile),
                    Some(version(condition)),
                    b,
                )
            }
            Request::DeleteFolder { id, .. } => {
                let p = path_of(id);
                (
                    p,
                    None,
                    Some(WriteFacts::DeleteFolder),
                    Some(CondFacts::UnchangedSince),
                    None,
                )
            }
            Request::Copy {
                parent,
                name,
                if_hash,
                ..
            } => {
                let p = child(parent, name);
                let b = at(&p);
                (
                    p,
                    Some(*if_hash),
                    Some(WriteFacts::CreateFile),
                    Some(CondFacts::Absent),
                    b,
                )
            }
            Request::UploadFinish(id) => match h.session_start(id) {
                Some(UploadStart {
                    target: UploadTarget::Create { parent, name },
                    hash,
                    ..
                }) => {
                    let p = child(parent, name);
                    let b = at(&p);
                    (
                        p,
                        Some(*hash),
                        Some(WriteFacts::CreateFile),
                        Some(CondFacts::Absent),
                        b,
                    )
                }
                Some(UploadStart {
                    target: UploadTarget::Replace { file, condition },
                    hash,
                    ..
                }) => {
                    let p = path_of(file);
                    let b = at(&p);
                    (
                        p,
                        Some(*hash),
                        Some(WriteFacts::Replace),
                        Some(version(condition)),
                        b,
                    )
                }
                None => (None, None, None, None, None),
            },
            _ => (None, None, None, None, None),
        }
    }

    /// Sends one request through the faults to Hearth.
    fn send(&mut self, req: Request) -> RemoteResult<Answer> {
        if self.dead.get() {
            return Err(lost("process killed (simulated)"));
        }
        self.requests += 1;
        let n = self.requests;
        if matches!(req, Request::Read { .. }) {
            self.downloads += 1;
        }
        self.judge_i3(&req);
        let Facts {
            path,
            content,
            write,
            condition,
            before,
        } = self.facts(&self.hearth.borrow(), &req);
        let mut log = Logged {
            n,
            name: req.name(),
            path,
            content,
            write,
            condition,
            before,
            outcome: Outcome::Failed,
        };
        let r = self.deliver(n, &req);
        log.outcome = match &r {
            Ok(_) => Outcome::Done,
            Err((RemoteError::Api(e), false)) => {
                Outcome::Refused(e.status, format!("{:?}", e.code))
            }
            Err((_, true)) => Outcome::AnswerLost,
            Err((_, false)) => Outcome::Failed,
        };
        self.log.push(log);
        match r {
            Ok(a) => {
                self.note_answer(&a);
                Ok(a)
            }
            Err((e, _)) => {
                self.note_error(&e);
                Err(e)
            }
        }
    }

    /// The faults, then Hearth. The error side says whether Hearth acted.
    fn deliver(&mut self, n: u64, req: &Request) -> Result<Answer, (RemoteError, bool)> {
        let f = &self.faults;
        if f.offline {
            return Err((lost("offline"), false));
        }
        if f.drop_at.contains(&n) {
            return Err((lost("connection reset"), false));
        }
        if f.stall_at.contains(&n) {
            self.hearth.borrow().time.advance(30_000_000_000);
            return Err((lost("timed out"), false));
        }
        if f.throttle_at.contains(&n) {
            return Err((api(429, "throttled", Some(2)), false));
        }
        if f.unavailable_at.contains(&n) {
            return Err((api(503, "unavailable", Some(1)), false));
        }
        let killed = f.kill_at.contains(&n);
        if killed && self.rng.chance(50) {
            self.dead.set(true);
            return Err((lost("process killed (simulated)"), false));
        }
        // Earlier requests replayed by the network arrive first.
        let due: Vec<Request> = {
            let (now, later): (Vec<_>, Vec<_>) =
                self.replays.drain(..).partition(|(at, _)| *at <= n);
            self.replays = later;
            now.into_iter().map(|(_, r)| r).collect()
        };
        for old in due {
            let _ = self.hearth.borrow_mut().request(&old);
        }
        if self.faults.duplicate_at.contains(&n) {
            let at = n + self.rng.range(1, 5);
            self.replays.push((at, req.clone()));
        }
        let answer = self.hearth.borrow_mut().request(req);
        // The instance check comes before trusting any answer (1.9).
        let now_instance = self.hearth.borrow().instance.clone();
        if let Request::Hello = req {
            if let Ok(Answer::Hello(h)) = &answer {
                self.instance = Some(h.instance_id.clone());
            }
        } else if let Some(known) = &self.instance
            && *known != now_instance
        {
            return Err((RemoteError::InstanceChanged(now_instance), true));
        }
        if killed {
            self.dead.set(true);
            return Err((lost("process killed (simulated)"), true));
        }
        if self.faults.error_at.contains(&n) {
            return Err((api(500, "error", None), true));
        }
        if self.faults.lose_at.contains(&n) {
            return Err((lost("answer lost"), true));
        }
        let mut answer = answer.map_err(|e| (e, false))?;
        if let Answer::Read(r) = &mut answer
            && self.faults.corrupt_read_at.contains(&self.downloads)
            && let Some(b) = r.bytes.first_mut()
        {
            *b ^= 0xa5;
        }
        Ok(answer)
    }
}

fn file_cond(c: &FileCondition) -> Condition {
    match c {
        FileCondition::IfMatch(e) => Condition::IfMatch(e.clone()),
        FileCondition::IfHash(h) => Condition::IfHash(*h),
    }
}

/// Unwraps an answer of the expected kind (a mismatch is a simulator bug).
macro_rules! expect {
    ($r:expr, $p:path) => {
        match $r? {
            $p(x) => Ok(x),
            other => panic!("the simulated Hearth answered {other:?} out of kind"),
        }
    };
}

impl Remote for Link {
    fn hello(&mut self) -> RemoteResult<Hello> {
        expect!(self.send(Request::Hello), Answer::Hello)
    }

    fn mounts(&mut self) -> RemoteResult<Mounts> {
        expect!(self.send(Request::Mounts), Answer::Mounts)
    }

    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        expect!(
            self.send(Request::Changes {
                mount: mount.clone(),
                cursor: cursor.clone(),
                limit,
            }),
            Answer::Changes
        )
    }

    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        expect!(
            self.send(Request::Tree {
                mount: mount.clone(),
                root: root.cloned(),
                page: page.map(str::to_owned),
                limit,
            }),
            Answer::Tree
        )
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        expect!(self.send(Request::Entry(id.clone())), Answer::Info)
    }

    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        mounts_tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        expect!(
            self.send(Request::Wait {
                cursors: cursors.to_vec(),
                tag: mounts_tag.to_owned(),
                wait_s,
            }),
            Answer::Wait
        )
    }

    fn read(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer> {
        expect!(
            self.send(Request::Read {
                id: id.clone(),
                etag: etag.clone(),
                offset,
                len,
            }),
            Answer::Read
        )
    }

    fn create_file(
        &mut self,
        parent: &RemoteId,
        name: &str,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        exec: bool,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send(Request::CreateFile {
                parent: parent.clone(),
                name: name.to_owned(),
                body: body.to_vec(),
                hash,
                mtime_us,
                exec,
            }),
            Answer::Entry
        )
    }

    fn replace_content(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send(Request::Replace {
                id: id.clone(),
                condition: condition.clone(),
                body: body.to_vec(),
                hash,
                mtime_us,
            }),
            Answer::Entry
        )
    }

    fn make_folder(&mut self, parent: &RemoteId, name: &str) -> RemoteResult<Entry> {
        expect!(
            self.send(Request::MakeFolder {
                parent: parent.clone(),
                name: name.to_owned(),
            }),
            Answer::Entry
        )
    }

    fn move_entry(&mut self, id: &RemoteId, req: &MoveRequest) -> RemoteResult<Entry> {
        expect!(
            self.send(Request::Move {
                id: id.clone(),
                req: req.clone(),
            }),
            Answer::Entry
        )
    }

    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send(Request::Copy {
                id: id.clone(),
                parent: parent.clone(),
                name: name.to_owned(),
                if_hash,
            }),
            Answer::Entry
        )
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
    ) -> RemoteResult<GoneReason> {
        expect!(
            self.send(Request::DeleteFile {
                id: id.clone(),
                condition: condition.clone(),
            }),
            Answer::Gone
        )
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
    ) -> RemoteResult<GoneReason> {
        expect!(
            self.send(Request::DeleteFolder {
                id: id.clone(),
                cursor: unchanged_since.clone(),
            }),
            Answer::Gone
        )
    }

    fn upload_start(&mut self, start: &UploadStart) -> RemoteResult<UploadSession> {
        expect!(
            self.send(Request::UploadStart(start.clone())),
            Answer::Session
        )
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.send(Request::UploadChunk {
            id: id.to_owned(),
            n,
            body: body.to_vec(),
            hash,
        })
        .map(|_| ())
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        expect!(
            self.send(Request::UploadStatus(id.to_owned())),
            Answer::Session
        )
    }

    fn upload_finish(&mut self, id: &str) -> RemoteResult<FinishAnswer> {
        expect!(
            self.send(Request::UploadFinish(id.to_owned())),
            Answer::Finish
        )
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.send(Request::UploadAbort(id.to_owned())).map(|_| ())
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        expect!(
            self.send(Request::HashesHave {
                mount: mount.clone(),
                hashes: hashes.to_vec(),
            }),
            Answer::Have
        )
    }
}
