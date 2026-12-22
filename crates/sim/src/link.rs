//! The network between one device and the simulated Hearth: the engine's
//! `Remote`.
//!
//! Every request the engine makes becomes a `Request` value, is numbered,
//! meets the faults armed on this link, reaches Hearth (or not), and is
//! logged with its outcome.
//!
//! Invariants:
//!
//! - Requests are numbered from 1 in the order the engine makes them,
//!   also while the link is offline; downloads and uploads (requests that
//!   carry a file's bytes up) have counts of their own.
//! - A numbered fault happens once, at the first request at or after its
//!   number at which it can take effect, and is then gone and reported in
//!   `take_fired`. It is never dropped without having happened: while the
//!   link is offline, or another fault takes the same request, it moves
//!   to the next request. Settling does not clear it.
//! - Standing conditions (offline, every request refused) last until
//!   they are lifted and are no "numbered fault".
//! - The log has one `Logged` per request sent, in order, with what
//!   Hearth held before it acted; a request the dead process never sent
//!   is not logged.
//! - Whatever the faults do, Hearth sees a request at most once per
//!   delivery, and the log's outcome says what Hearth did, not what the
//!   engine was told: `Done` when Hearth carried the request out and the
//!   answer arrived, `AnswerLost` only when Hearth carried it out and the
//!   answer did not arrive, `Refused` when Hearth (or the way to it)
//!   refused and the engine was told so, `Failed` when nothing happened
//!   on Hearth and the engine was told nothing true about it. A write
//!   Hearth refused whose refusal was then lost is `Failed`, never
//!   `AnswerLost`: it removed nothing (the I3 judge reads `removed` of
//!   requests carried out only).
//! - `removed` names each content by the id of its entry, the one thing
//!   that stays with an entry while its path changes (R27: "for that
//!   entry").
//!
//! The faults are those of docs/sync.md 7.3, "network", each at a
//! numbered request:
//!
//! - drop: the connection resets before Hearth acts;
//! - stall: as drop, after the timeout's worth of world time;
//! - lose: Hearth acts, the answer is lost (the client cannot know);
//! - throttle: 429 with `Retry-After`, nothing done;
//! - error: 500 after Hearth acted ("nothing is promised", 14.1);
//! - unavailable: 503 `unavailable` before Hearth acts;
//! - draining: 503 `draining` with `Retry-After: 1` (14.5);
//! - duplicate: the request reaches Hearth again a few requests later
//!   (a retry by a proxy, a replayed packet); the second answer is
//!   discarded;
//! - corrupt: the bytes of a download are altered in flight;
//! - corrupt-upload: the bytes of an upload are altered in flight, so
//!   Hearth receives other bytes than were announced;
//! - kill: the device's process dies at this request, half the time after
//!   Hearth acted.
//!
//! The link is also where an upload's announced hash is compared with the
//! bytes the engine handed over (I5), before anything on the way can
//! alter them.
//!
//! The link also keeps what the engine was told, so the engine's own I3
//! function can be asked: an etag or hash the engine conditions a write
//! on must be one an answer gave it. What I3 means for the world (which
//! version a write may replace) is `judge`'s.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hearth_sync_core::guarantees::{Violation, i3_condition_seen};
use hearth_sync_core::ids::{Cursor, Etag, Hash, MountId, RemoteId};
use hearth_sync_core::memstore::HearthCall;
use hearth_sync_core::remote::{
    ApiError, BlocksSession, BlocksStart, Change, ChangesPage, Details, Entry, EntryInfo, Epochs,
    ErrorCode, FileCondition, FinishAnswer, GoneReason, HaveHash, Hello, ManifestAnswer, Mounts,
    MoveCondition, MoveRequest, ReadAnswer, Remote, RemoteError, RemoteResult, TreePage,
    UploadSession, UploadStart, UploadTarget, WaitAnswer,
};
use hearth_sync_core::tree::Condition;

use crate::hearth::{Answer, Caller, Hearth, JoinDone, Picture, Request};
use crate::rng::SimRng;

/// What a request names for the durability boundary: entries, and places
/// (a folder's entry and a name).
type Named = (Vec<RemoteId>, Vec<(RemoteId, String)>);

/// A fault at a numbered request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NetFault {
    /// Reset before Hearth acts.
    Drop,
    /// Stalled past the timeout.
    Stall,
    /// 429.
    Throttle,
    /// 503 `unavailable` before Hearth acts.
    Unavailable,
    /// 503 `draining`.
    Draining,
    /// The process dies here.
    Kill,
    /// The power is cut here: as `Kill`, half the time before Hearth acts
    /// and half after, and the run plays the death as a power cut, which
    /// takes what the database and the disk had not made durable (review
    /// 2026-12-01 P8: the moment Hearth has acted on a request while the
    /// batch before it may not yet be durable).
    Cut,
    /// 500 after Hearth acted.
    Error,
    /// Answer lost after Hearth acted.
    Lose,
    /// Sent again later.
    Duplicate,
}

impl NetFault {
    /// The word a scenario arms it with.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            NetFault::Drop => "drop",
            NetFault::Stall => "stall",
            NetFault::Throttle => "throttle",
            NetFault::Unavailable => "unavailable",
            NetFault::Draining => "draining",
            NetFault::Kill => "kill-at-request",
            NetFault::Cut => "power-cut-at-request",
            NetFault::Error => "server-error",
            NetFault::Lose => "lose-answer",
            NetFault::Duplicate => "duplicate",
        }
    }
}

/// What Hearth answers to every request of a device it does not serve
/// (sync-api.md 14.1), until the condition is lifted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// 401 `unauthorized`: signed out.
    SignedOut,
    /// 401 `device_revoked`.
    Revoked,
    /// 403 `client_refused`.
    ClientRefused,
    /// 403 `account_disabled`.
    AccountDisabled,
    /// 400 `sync_api_unsupported`.
    ApiUnsupported,
}

impl Standing {
    fn refusal(self) -> RemoteError {
        let (status, code) = match self {
            Standing::SignedOut => (401, "unauthorized"),
            Standing::Revoked => (401, "device_revoked"),
            Standing::ClientRefused => (403, "client_refused"),
            Standing::AccountDisabled => (403, "account_disabled"),
            Standing::ApiUnsupported => (400, "sync_api_unsupported"),
        };
        api(status, code, None)
    }
}

/// Faults armed on a link.
#[derive(Clone, Debug, Default)]
pub struct NetFaults {
    /// Nothing gets through.
    pub offline: bool,
    /// Every request is refused so.
    pub refused: Option<Standing>,
    /// Numbered faults by the request they are due at.
    at: BTreeMap<u64, Vec<NetFault>>,
    /// Downloads (counted separately) to alter.
    corrupt_read_at: BTreeSet<u64>,
    /// Uploads (counted separately) to alter.
    corrupt_upload_at: BTreeSet<u64>,
    /// `fault restore-under-write`: Hearth is restored just before the
    /// next write request reaches it (the request was built before).
    pub restore_under_write: bool,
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
    /// The id of the Hearth entry the request names (sync.md 3.17, R50):
    /// the file read, the entry replaced, moved or deleted, the file an
    /// upload session will replace. None for a create, whose entry does
    /// not exist yet, and for requests about no entry.
    pub entry: Option<String>,
    /// The content asked for (a download) or announced (an upload).
    pub content: Option<Hash>,
    /// For writes: what kind.
    pub write: Option<WriteFacts>,
    /// For writes: the condition.
    pub condition: Option<CondFacts>,
    /// For writes: what Hearth held at `path` when it arrived.
    pub before: Option<Hash>,
    /// Every file content the request, if carried out, takes out of
    /// Hearth's current files: the file a replace or a delete names, and
    /// every file below a folder a delete names.
    pub removed: Vec<Removed>,
    /// Contents that are on Hearth nowhere any more because of this
    /// request (a delete without trash, a replace without versions).
    pub left_for_good: Vec<Hash>,
    /// The upload session the request belongs to, if it belongs to one.
    pub session: Option<String>,
    /// The `X-Hearth-Epoch` header the request carried, as the set of
    /// epochs it named; none when it carried none (8.1). Taken from the
    /// request as sent, never from the engine's state.
    pub epochs: Option<BTreeSet<String>>,
    /// A finish Hearth answered 202 (10.5: the join goes on): `Done` in
    /// the trace like a 200, told apart here for a reader of the log
    /// (review N30).
    pub accepted: bool,
    /// How it ended.
    pub outcome: Outcome,
    /// Hearth as this request left it, when the link takes pictures
    /// (`Link::pictures`, for a recorder).
    pub after: Option<Rc<Picture>>,
    /// The device's sync root was not there when the request was sent
    /// (`Link::root_away`): within one engine step, the requests sent
    /// after the root went (`fault root-vanish-at`). False for the
    /// records of Hearth's own acts.
    pub root_away: bool,
    /// For a read of the feed (`/sync/changes` or `/sync/tree`), answered or not:
    /// the mount read and whether the answer was its last page (the
    /// model's `RequestKind::MountRead`: only a read to the last page
    /// tells all of that mount's paths, sync-api 6.3, 6.4).
    pub feed: Option<(String, bool)>,
}

/// One file content a write takes out of Hearth's current files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    /// The entry's id.
    pub id: String,
    /// Its path in the person's tree when the request arrived.
    pub path: String,
    /// The content it held.
    pub hash: Hash,
}

/// The name of the record a restore under a write leaves in a link's log,
/// just before the write: not a request, the operator's act at that
/// moment, with Hearth as it left it (the runner records it so).
pub const RESTORE_UNDER_WRITE: &str = "restore-under-write";

/// The name of the record the guard's finding of a database put back by
/// hand leaves in a link's log, just before the request it was found at
/// (the epochs renewed then: 6.8, R29), with Hearth as it left it.
pub const RESTORE_FOUND: &str = "restore-found";

impl Logged {
    /// The record of a restore that landed under this device's write.
    fn restore_under_write(after: Picture) -> Logged {
        Logged::operator(RESTORE_UNDER_WRITE, after)
    }

    /// A record of the operator's or the server's own act in the middle of
    /// a request, by its name.
    fn operator(name: &'static str, after: Picture) -> Logged {
        Logged {
            n: 0,
            name,
            path: None,
            entry: None,
            content: None,
            write: None,
            condition: None,
            before: None,
            removed: Vec::new(),
            left_for_good: Vec::new(),
            session: None,
            epochs: None,
            accepted: false,
            outcome: Outcome::Done,
            after: Some(Rc::new(after)),
            root_away: false,
            feed: None,
        }
    }

    /// A join Hearth carried out while this device was away after a 202:
    /// a write whose answer the device has not had (10.5).
    #[must_use]
    pub fn of_join(j: &JoinDone) -> Logged {
        Logged {
            n: 0,
            name: "upload-join",
            path: j.path.clone(),
            entry: j.replaced_entry.clone(),
            content: Some(j.content),
            write: Some(if j.replaced {
                WriteFacts::Replace
            } else {
                WriteFacts::CreateFile
            }),
            // The session's conditions were fixed at its start and held
            // at the join (10.5): no entry at the name for a create; for
            // a replace the version the file had, which is `before`.
            condition: Some(if j.replaced {
                CondFacts::Version(j.before)
            } else {
                CondFacts::Absent
            }),
            before: j.before,
            removed: j
                .replaced_entry
                .clone()
                .zip(j.path.clone())
                .zip(j.before)
                .map(|((id, path), hash)| Removed { id, path, hash })
                .into_iter()
                .collect(),
            left_for_good: j.gone.clone(),
            session: Some(j.session.clone()),
            epochs: j.epochs.clone(),
            accepted: false,
            outcome: Outcome::AnswerLost,
            after: Some(Rc::new(j.after.clone())),
            root_away: false,
            feed: None,
        }
    }
}

/// The network between one device and Hearth.
pub struct Link {
    hearth: Rc<RefCell<Hearth>>,
    /// The device's durability boundary, checked at every request
    /// (`crate::store::BoundaryWatch`).
    pub boundary: crate::store::BoundaryWatch,
    /// The device's name: who Hearth holds to the epoch header (8.1).
    device: String,
    /// The `X-Hearth-Epoch` header of the request being sent, as its
    /// text (8.1); none for a request without one.
    epoch_header: Option<String>,
    /// The faults armed now.
    pub faults: NetFaults,
    requests: u64,
    downloads: u64,
    uploads: u64,
    instance: Option<String>,
    rng: SimRng,
    dead: Rc<Cell<bool>>,
    replays: Vec<(u64, Request, Option<String>)>,
    log: Vec<Logged>,
    /// Whether each logged request carries Hearth as it left it
    /// (`Logged::after`): set when a recorder wants it, off otherwise (a
    /// picture per request costs a walk of Hearth's tree).
    pub pictures: bool,
    /// Whether the device's sync root is away, as its disk keeps it
    /// (`SimDisk::root_away_flag`; the runner hands it over): read into
    /// each request's record as it is sent. A link of its own (a test)
    /// has a root that never goes.
    pub root_away: Rc<Cell<bool>>,
    fired: Vec<&'static str>,
    /// The contents of downloads altered in flight whose answer
    /// carried no hash (R19: Hearth knows none yet), since the runner last
    /// took them (`take_unverified`). The plan checks such a download by
    /// size and etag only (the lead's ruling on quick 22798, 2026-12-05),
    /// so the altered bytes may be placed: an accepted gap, repaired once
    /// Hearth's hash for that etag is known.
    unverified: Vec<Hash>,
    /// What a `restore-under-write` took out of Hearth since the runner
    /// last asked (`take_restore_took`), each with whether it was on
    /// outside storage.
    restore_took: Vec<(Hash, bool)>,
    sessions: BTreeSet<String>,
    /// Each upload session's target, from its start: what a later request
    /// on the session writes at, for the durability boundary.
    session_targets: BTreeMap<String, UploadTarget>,
    /// `power-cut-at-request` fired since the run last asked (`take_cut`).
    cut_fired: bool,
    seen_etags: BTreeSet<(RemoteId, Etag)>,
    seen_hashes: BTreeSet<(RemoteId, Hash)>,
    i3: Vec<Violation>,
    /// Requests whose announced hash was not the hash of the bytes the
    /// engine handed over (I5), by path, until taken.
    misannounced: Vec<(Option<String>, String)>,
    /// Contract (q), 6.6 rule 10: the folders Hearth refused 403
    /// `e2ee_required`, by parent and name, each with whether it may be
    /// sent once more: a `policy` item of the home feed or a listing of
    /// the home mount after the first allows one retry, and the allowance
    /// lapses at the engine's next long wait (it went idle without the
    /// retry) or when used. Allowances never add up (review 2026-12-01
    /// P9: a retry the engine skipped at one item, as rule 10 lets it when
    /// the item says `required`, must not let a later send on the slow
    /// timer or at a restart pass).
    e2ee_held: BTreeMap<(RemoteId, String), bool>,
    /// Of those, the folders whose refusal the engine was told before its
    /// state database was lost, and no refusal since (`forget_seen`): the
    /// new engine knows of none. True where it may send the folder whatever
    /// it waited for meanwhile: its first send since then, and each after
    /// one whose answer was lost (ruled 2026-12-22; seeds 215065 and, for
    /// the first send, 215065 in full and 217075: the reference model
    /// allows it too).
    e2ee_unheard: BTreeMap<(RemoteId, String), bool>,
    /// The home mount was listed once already: its first listing holds no
    /// refusals, so it brings no retry.
    home_listed: bool,
    /// Sends of a refused folder that no `policy` item or listing allowed
    /// (I7: nothing retries these items on its own), until taken.
    e2ee_repeats: Vec<(Option<String>, String)>,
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

/// What Hearth itself did with a request, whatever the engine was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// It never reached Hearth.
    NotReached,
    /// Hearth refused it: nothing changed there.
    Refused,
    /// Hearth carried it out.
    Done,
    /// A finish Hearth answered 202: nothing is written yet (10.5).
    Joining,
}

/// How a delivery ended: what the engine is told, and what Hearth did.
type Delivery = (RemoteResult<Answer>, Fate);

impl Link {
    /// A link for one device. `dead` is the device's process-death flag.
    #[must_use]
    pub fn new(hearth: Rc<RefCell<Hearth>>, seed: u64, device: &str, dead: Rc<Cell<bool>>) -> Link {
        Link {
            hearth,
            boundary: crate::store::BoundaryWatch::default(),
            device: device.to_owned(),
            epoch_header: None,
            faults: NetFaults::default(),
            requests: 0,
            downloads: 0,
            uploads: 0,
            instance: None,
            rng: SimRng::split(seed, &format!("link:{device}")),
            dead,
            replays: Vec::new(),
            log: Vec::new(),
            fired: Vec::new(),
            unverified: Vec::new(),
            restore_took: Vec::new(),
            sessions: BTreeSet::new(),
            cut_fired: false,
            session_targets: BTreeMap::new(),
            seen_etags: BTreeSet::new(),
            seen_hashes: BTreeSet::new(),
            i3: Vec::new(),
            misannounced: Vec::new(),
            e2ee_held: BTreeMap::new(),
            e2ee_unheard: BTreeMap::new(),
            home_listed: false,
            e2ee_repeats: Vec::new(),
            pictures: false,
            root_away: Rc::new(Cell::new(false)),
        }
    }

    /// Takes the requests logged since the last call.
    pub fn take_log(&mut self) -> Vec<Logged> {
        std::mem::take(&mut self.log)
    }

    /// Takes the I3 violations found since the last call.
    pub fn take_i3(&mut self) -> Vec<Violation> {
        std::mem::take(&mut self.i3)
    }

    /// Takes the uploads found since the last call whose announced hash
    /// was not that of their bytes: the path, and what was found.
    pub fn take_misannounced(&mut self) -> Vec<(Option<String>, String)> {
        std::mem::take(&mut self.misannounced)
    }

    /// Takes the sends of a refused folder since the last call that no
    /// `policy` item or listing of home allowed: the name, and what was
    /// found.
    pub fn take_e2ee_repeats(&mut self) -> Vec<(Option<String>, String)> {
        std::mem::take(&mut self.e2ee_repeats)
    }

    /// 6.6 rule 10, before a request goes: a folder Hearth refused
    /// `e2ee_required` is sent again only on a retry a trigger gave it.
    fn e2ee_send(&mut self, req: &Request) {
        let Request::MakeFolder { parent, name } = req else {
            return;
        };
        let folder = (parent.clone(), name.clone());
        let after_a_lost_answer = self
            .e2ee_unheard
            .get_mut(&folder)
            .is_some_and(std::mem::take);
        if let Some(left) = self.e2ee_held.get_mut(&folder)
            && !std::mem::take(left)
            && !after_a_lost_answer
        {
            self.e2ee_repeats.push((
                Some(name.clone()),
                "a folder refused e2ee_required sent again with no policy item or listing of home since"
                    .to_owned(),
            ));
        }
    }

    /// 6.6 rule 10, after an answer: a refusal holds the folder, a made
    /// folder is held no more, a `policy` item of the home feed or a
    /// listing of the home mount after the first allows every held folder
    /// one send (however many items a page carries), and the engine's
    /// long wait lapses every allowance it left unused.
    fn e2ee_answer(&mut self, req: &Request, r: &RemoteResult<Answer>) {
        let home = MountId("home".to_owned());
        if matches!(req, Request::Wait { .. }) {
            for left in self.e2ee_held.values_mut() {
                *left = false;
            }
            return;
        }
        let triggers = match (req, r) {
            (Request::MakeFolder { parent, name }, Ok(_)) => {
                self.e2ee_held.remove(&(parent.clone(), name.clone()));
                self.e2ee_unheard.remove(&(parent.clone(), name.clone()));
                0
            }
            (Request::MakeFolder { parent, name }, Err(RemoteError::Lost(_))) => {
                if let Some(lost) = self.e2ee_unheard.get_mut(&(parent.clone(), name.clone())) {
                    *lost = true;
                }
                0
            }
            (Request::MakeFolder { parent, name }, Err(e))
                if e.code() == Some(&ErrorCode::E2eeRequired) =>
            {
                self.e2ee_held.insert((parent.clone(), name.clone()), false);
                self.e2ee_unheard.remove(&(parent.clone(), name.clone()));
                0
            }
            (Request::Changes { mount, .. }, Ok(Answer::Changes(page))) if *mount == home => page
                .changes
                .iter()
                .filter(|c| matches!(c, Change::Policy { .. }))
                .count(),
            (
                Request::Tree {
                    mount,
                    root: None,
                    page: None,
                    ..
                },
                Ok(Answer::Tree(_)),
            ) if *mount == home => {
                let later = self.home_listed;
                self.home_listed = true;
                usize::from(later)
            }
            _ => 0,
        };
        if triggers > 0 {
            for left in self.e2ee_held.values_mut() {
                *left = true;
            }
        }
    }

    /// Whether an armed `power-cut-at-request` has killed the process
    /// since the last ask: the run then plays the death as a power cut.
    pub fn take_cut(&mut self) -> bool {
        std::mem::take(&mut self.cut_fired)
    }

    /// The numbered faults that happened since the last call, by word.
    pub fn take_fired(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.fired)
    }

    /// A hash-null download whose first byte of the range `req` asked was
    /// altered: the file the device puts together is Hearth's bytes of
    /// that entry with that one byte altered (the other ranges arrive as
    /// Hearth sends them).
    fn note_unverified(&mut self, req: &Request) {
        let Request::Read { id, offset, .. } = req else {
            return;
        };
        let altered = self.hearth.borrow().live(id).and_then(|e| {
            let mut whole = e.bytes.clone();
            let b = whole.get_mut(crate::index_of(*offset))?;
            *b ^= 0xa5;
            Some(Hash::of(&whole))
        });
        self.unverified.extend(altered);
    }

    /// A feed read: the mount, by its identity as the model
    /// names it (`id|storage|root`, `model::snapshot`, so a read stays the
    /// mount's own when its path changes or it comes back), and whether
    /// the answer was the last page (`Logged::feed`).
    fn feed_read(&self, req: &Request, r: &RemoteResult<Answer>) -> Option<(String, bool)> {
        let identity = |m: &MountId| {
            let h = self.hearth.borrow();
            h.state.mounts.iter().find(|d| d.id == m.0).map_or_else(
                || m.0.clone(),
                |d| format!("{}|{}|{}", d.id, d.storage, d.root),
            )
        };
        // Every feed read is named by its mount (the model's runner rule:
        // an unnamed read is a runner's fault); only an answered last page
        // tells all the mount's paths.
        match (req, r) {
            (Request::Changes { mount, .. }, Ok(Answer::Changes(page))) => {
                Some((identity(mount), !page.more))
            }
            // A listing of one folder below the root tells of that folder
            // only.
            (Request::Tree { mount, root, .. }, Ok(Answer::Tree(page))) => {
                Some((identity(mount), root.is_none() && page.page.is_none()))
            }
            (Request::Changes { mount, .. } | Request::Tree { mount, .. }, _) => {
                Some((identity(mount), false))
            }
            _ => None,
        }
    }

    /// What a restore under a write took from Hearth since the last call
    /// (`restore_took`).
    pub fn take_restore_took(&mut self) -> Vec<(Hash, bool)> {
        std::mem::take(&mut self.restore_took)
    }

    /// The altered contents of hash-null downloads since the last call
    /// (`unverified`).
    pub fn take_unverified(&mut self) -> Vec<Hash> {
        std::mem::take(&mut self.unverified)
    }

    /// Whether this device started the upload session of this id.
    #[must_use]
    pub fn started_session(&self, id: &str) -> bool {
        self.sessions.contains(id)
    }

    /// Forgets what the engine had been told: its state database was
    /// deleted, so it knows nothing it is not told again (I12).
    pub fn forget_seen(&mut self) {
        self.seen_etags.clear();
        self.seen_hashes.clear();
        self.e2ee_unheard = self.e2ee_held.keys().map(|k| (k.clone(), true)).collect();
    }

    /// Arms a fault at the `k`-th request from now.
    pub fn arm(&mut self, fault: NetFault, k: u64) {
        let at = self.requests + k.max(1);
        self.faults.at.entry(at).or_default().push(fault);
    }

    /// Alters the `k`-th download from now.
    pub fn arm_corrupt_read(&mut self, k: u64) {
        self.faults
            .corrupt_read_at
            .insert(self.downloads + k.max(1));
    }

    /// Alters the `k`-th upload from now.
    pub fn arm_corrupt_upload(&mut self, k: u64) {
        self.faults
            .corrupt_upload_at
            .insert(self.uploads + k.max(1));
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
            Request::UploadStart(s) | Request::BlocksStart(s, _) => match &s.target {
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
    fn facts(h: &Hearth, req: &Request) -> Facts {
        let (path, content, write, condition, before) = Link::facts_tuple(h, req);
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
    #[allow(clippy::too_many_lines)] // one arm per kind of request
    fn facts_tuple(h: &Hearth, req: &Request) -> FactTuple {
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
        let target_path = |t: &UploadTarget| match t {
            UploadTarget::Create { parent, name } => child(parent, name),
            UploadTarget::Replace { file, .. } => path_of(file),
        };
        match req {
            Request::Read { id, etag, .. } | Request::Manifest { id, etag } => {
                (path_of(id), h.etag_hash(&etag.0), None, None, None)
            }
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
            // A finish of a session already finished only repeats the
            // remembered answer (10.5): it writes nothing.
            Request::UploadFinish(id) | Request::BlocksFinish(id) if h.session_finished(id) => {
                (None, None, None, None, None)
            }
            Request::UploadFinish(id) | Request::BlocksFinish(id) => match h.session_start(id) {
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
            // The other requests of a session: the path it writes, so a
            // reader of the log, and the judge of R26, can tell which
            // file a session is for.
            Request::UploadStart(s) | Request::BlocksStart(s, _) => {
                (target_path(&s.target), None, None, None, None)
            }
            Request::UploadChunk { id, .. }
            | Request::BlocksChunk { id, .. }
            | Request::UploadStatus(id)
            | Request::BlocksStatus(id)
            | Request::UploadAbort(id)
            | Request::BlocksAbort(id) => {
                let p = h.session_start(id).and_then(|s| target_path(&s.target));
                (p, None, None, None, None)
            }
            _ => (None, None, None, None, None),
        }
    }

    /// Earlier requests the network replays (`fault duplicate`) that are
    /// due by request `n` arrive at Hearth, each with the header it was
    /// first sent with; nobody reads the second answer.
    fn deliver_replays_due(&mut self, n: u64) {
        let (due, later): (Vec<_>, Vec<_>) = self.replays.drain(..).partition(|(at, ..)| *at <= n);
        self.replays = later;
        for (_, old, header) in due {
            let caller = Caller {
                device: &self.device,
                epoch: header.as_deref(),
            };
            let _ = self.hearth.borrow_mut().request_from(&caller, &old);
            // Counted when the second copy arrives, not when the network
            // first held it back (review N18). What it changed on Hearth
            // is taken into the log of the request it rode in on
            // (`left_for_good`, and every judge reads Hearth after it).
            self.fired.push(NetFault::Duplicate.word());
        }
    }

    /// `fault restore-under-write`: the write was planned and built
    /// against Hearth's present; the restore lands between that and its
    /// arrival. Logged before it, as the operator's act
    /// (`RESTORE_UNDER_WRITE`).
    fn restore_under_write_if_armed(&mut self, req: &Request) {
        if !(self.faults.restore_under_write && req.takes_epoch()) {
            return;
        }
        self.faults.restore_under_write = false;
        let (before, outside) = {
            let h = self.hearth.borrow();
            (h.all_hashes(), h.outside_hashes())
        };
        if self.hearth.borrow_mut().restore() {
            self.fired.push("restore-under-write");
            // What the restore took out of Hearth's files, versions and
            // trash is Hearth's own change (R55/R56; the lead's ruling on
            // quick 23805), with what it took from outside storage.
            let after = self.hearth.borrow().all_hashes();
            for h in before.difference(&after) {
                self.restore_took.push((*h, outside.contains(h)));
            }
            self.log
                .push(Logged::restore_under_write(self.hearth.borrow().picture()));
        }
    }

    /// Sends one write with the epochs the engine gave it: the header
    /// for this request only, as the `Remote` trait says ("keep no state
    /// about them").
    fn send_write(&mut self, req: &Request, epochs: &Epochs) -> RemoteResult<Answer> {
        self.epoch_header = (!epochs.is_empty()).then(|| epochs.as_slice().join(", "));
        let r = self.send(req);
        self.epoch_header = None;
        r
    }

    /// The durability boundary at one request: a download's read of its
    /// entry may go ahead of the batches written since its row that names
    /// the temporary file became durable (`BoundaryWatch::check`).
    ///
    /// The request is described from the simulator's own Hearth: the
    /// entries it names with every folder above them (a place's folder
    /// too), the places it writes at, the entry a download reads, whether
    /// it changes Hearth, and whether it moves or removes a folder. A
    /// request on an upload session names the session's target, kept from
    /// its start; one on a session never started names nothing, and so
    /// waits for everything, as `ack` does.
    fn check_boundary(&mut self, req: &Request) {
        if let Request::UploadStart(s) | Request::BlocksStart(s, _) = req {
            self.session_targets.insert(s.id.clone(), s.target.clone());
        }
        let none = || (Vec::new(), Vec::new());
        let session = |s: &str| match self.session_targets.get(s) {
            Some(UploadTarget::Create { parent, name }) => {
                (Vec::new(), vec![(parent.clone(), name.clone())])
            }
            Some(UploadTarget::Replace { file, .. }) => (vec![file.clone()], Vec::new()),
            None => none(),
        };
        let one = |id: &RemoteId| (vec![id.clone()], Vec::new());
        let at = |p: &RemoteId, n: &str| (Vec::new(), vec![(p.clone(), n.to_owned())]);
        let ((ids, places), changes, read): (Named, bool, Option<RemoteId>) = match req {
            Request::Hello
            | Request::Mounts
            | Request::Changes { .. }
            | Request::Tree { .. }
            | Request::Wait { .. }
            | Request::HashesHave { .. } => (none(), false, None),
            Request::Entry(id) => (one(id), false, None),
            Request::Ack(_) => (none(), true, None),
            Request::Read { id, .. } | Request::Manifest { id, .. } => {
                (one(id), false, Some(id.clone()))
            }
            Request::CreateFile { parent, name, .. } | Request::MakeFolder { parent, name } => {
                (at(parent, name), true, None)
            }
            Request::Replace { id, .. }
            | Request::DeleteFile { id, .. }
            | Request::DeleteFolder { id, .. } => (one(id), true, None),
            Request::Move { id, req } => (
                (
                    vec![id.clone()],
                    vec![(req.parent.clone(), req.name.clone())],
                ),
                true,
                None,
            ),
            Request::Copy {
                id, parent, name, ..
            } => (
                (vec![id.clone()], vec![(parent.clone(), name.clone())]),
                true,
                None,
            ),
            Request::UploadStart(s) | Request::BlocksStart(s, _) => (session(&s.id), true, None),
            Request::UploadChunk { id, .. }
            | Request::BlocksChunk { id, .. }
            | Request::UploadFinish(id)
            | Request::BlocksFinish(id)
            | Request::UploadAbort(id)
            | Request::BlocksAbort(id) => (session(id), true, None),
            Request::UploadStatus(id) | Request::BlocksStatus(id) => (session(id), false, None),
        };
        // The world's judge (`boundary.rs`) takes the entries named
        // directly, the sessions, and whether the request is an
        // acknowledgement or names a session never seen to start.
        let (sessions, unknown): (Vec<String>, bool) = match req {
            Request::UploadStart(s) | Request::BlocksStart(s, _) => (vec![s.id.clone()], false),
            Request::UploadChunk { id, .. }
            | Request::BlocksChunk { id, .. }
            | Request::UploadFinish(id)
            | Request::BlocksFinish(id)
            | Request::UploadAbort(id)
            | Request::BlocksAbort(id)
            | Request::UploadStatus(id)
            | Request::BlocksStatus(id) => {
                (vec![id.clone()], !self.session_targets.contains_key(id))
            }
            _ => (Vec::new(), false),
        };
        let ack = matches!(req, Request::Ack(_));
        let h = self.hearth.borrow();
        let named: Vec<&RemoteId> = ids.iter().chain(places.iter().map(|(p, _)| p)).collect();
        let chain = h.with_folders_above(&named);
        let above = |id: &RemoteId| h.with_folders_above(&[id]);
        let mine = crate::store::RequestSeen {
            ids: &ids,
            sessions: &sessions,
            ack,
            unknown,
            above: &above,
        };
        let folder = changes
            && match req {
                Request::DeleteFolder { .. } => true,
                Request::Move { id, .. } => h.is_folder_entry(id),
                _ => false,
            };
        let call = HearthCall {
            ids: &chain,
            places: &places,
            read: read.as_ref(),
            changes,
            folder,
        };
        self.boundary.check_hearth(&call, &mine, || {
            format!("the request {} on {ids:?} {places:?}", req.name())
        });
    }

    /// Sends one request through the faults to Hearth.
    fn send(&mut self, req: &Request) -> RemoteResult<Answer> {
        if self.dead.get() {
            return Err(lost("process killed (simulated)"));
        }
        self.check_boundary(req);
        self.requests += 1;
        let n = self.requests;
        if matches!(req, Request::Read { .. }) {
            self.downloads += 1;
        }
        if req.body().is_some() {
            self.uploads += 1;
        }
        if let Request::UploadStart(s) | Request::BlocksStart(s, _) = req {
            self.sessions.insert(s.id.clone());
        }
        self.restore_under_write_if_armed(req);
        self.judge_i3(req);
        let Facts {
            path,
            content,
            write,
            condition,
            before,
        } = Link::facts(&self.hearth.borrow(), req);
        let removed = self.removed_by(req, write.as_ref(), path.as_ref(), before);
        let entry = Link::entry_of(&self.hearth.borrow(), req);
        let mut log = Logged {
            n,
            name: req.name(),
            path,
            entry,
            content,
            write,
            condition,
            before,
            removed,
            left_for_good: Vec::new(),
            session: session_of(req),
            epochs: self.epoch_header.as_deref().map(header_epochs),
            accepted: false,
            outcome: Outcome::Failed,
            after: None,
            root_away: self.root_away.get(),
            feed: None,
        };
        // What left Hearth for good before this request is not its doing.
        let _ = self.hearth.borrow_mut().take_gone_for_good();
        // I5, the upload's half: the hash announced is the hash of the
        // bytes handed over. Judged here, on what the engine gave the
        // link, before any fault of the way alters the body: Hearth would
        // refuse a wrong one too (which is why no wrong version arrives),
        // but an engine that announces one hash and sends other bytes has
        // broken the guarantee whether or not anything stops it.
        if let Some((body, hash)) = req.announced()
            && Hash::of(body) != hash
        {
            self.misannounced.push((
                log.path.clone(),
                format!(
                    "{} announced {hash} for bytes that hash to {}",
                    log.name,
                    Hash::of(body)
                ),
            ));
        }
        self.e2ee_send(req);
        let (r, fate) = self.deliver(n, req);
        self.e2ee_answer(req, &r);
        // The guard found a restore by hand while Hearth served this
        // request (or a replay before it): recorded before the request,
        // with Hearth as it was at the finding.
        let found = self.hearth.borrow_mut().take_restore_found();
        if let Some(at) = found {
            self.log.push(Logged::operator(RESTORE_FOUND, at));
        }
        // Joins answered 202 that Hearth carried out while handling this
        // request, whoever's sessions they are: logged before it, in the
        // order they happened (the runner gives each to its session's
        // device).
        let joins = self.hearth.borrow_mut().take_joins();
        self.log.extend(joins.iter().map(Logged::of_join));
        // A finish whose own session's join went on while Hearth handled
        // this very request (the join was due at it) repeats the answer
        // of a file the join made: the join above is the write, and the
        // finish writes nothing (10.5). Its facts were taken before the
        // request, when the session was not finished yet
        // (`rulings/r26-refused-finish-is-aborted` on core-fix 14d1f06:
        // the conflict copy was recorded as made twice).
        let joined_here = matches!(req, Request::UploadFinish(id) | Request::BlocksFinish(id)
            if joins.iter().any(|j| j.session == *id));
        log.left_for_good = self.hearth.borrow_mut().take_gone_for_good();
        log.outcome = match (&r, fate) {
            (Ok(_), _) => Outcome::Done,
            (Err(_), Fate::Done | Fate::Joining) => Outcome::AnswerLost,
            // The engine was told of a refusal, Hearth's own or the
            // way's (429, 503, a device not served).
            (Err(RemoteError::Api(e)), Fate::Refused | Fate::NotReached) if e.status != 500 => {
                Outcome::Refused(e.status, format!("{:?}", e.code))
            }
            (Err(_), Fate::Refused | Fate::NotReached) => Outcome::Failed,
        };
        // A finish answered 202 has written nothing yet (10.5), whether
        // or not the 202 arrived: the join is logged when Hearth carries
        // it out (`Logged::of_join`, above).
        log.feed = self.feed_read(req, &r);
        log.accepted = fate == Fate::Joining;
        if fate == Fate::Joining || joined_here {
            log.write = None;
            log.condition = None;
            log.before = None;
            log.removed.clear();
        }
        if self.pictures {
            log.after = Some(Rc::new(self.hearth.borrow().picture()));
        }
        self.log.push(log);
        match &r {
            Ok(a) => self.note_answer(a),
            Err(e) => self.note_error(e),
        }
        r
    }

    /// Every file content a write, if carried out, takes out of Hearth's
    /// current files (`Logged::removed`): every file below a folder a
    /// delete names, or the file a replace or a delete names.
    fn removed_by(
        &self,
        req: &Request,
        write: Option<&WriteFacts>,
        path: Option<&String>,
        before: Option<Hash>,
    ) -> Vec<Removed> {
        match (write, path, before) {
            (Some(WriteFacts::DeleteFolder), Some(p), _) => self
                .hearth
                .borrow()
                .files_below(p)
                .into_iter()
                .map(|(id, path, hash)| Removed { id, path, hash })
                .collect(),
            (Some(WriteFacts::Replace | WriteFacts::DeleteFile), Some(p), Some(h)) => self
                .written_entry(req)
                .map(|id| Removed {
                    id,
                    path: p.clone(),
                    hash: h,
                })
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The id of the entry a request names (R50: "a trace carries, for
    /// every request that names an entry, that entry's id"), as the
    /// request itself names it: a read's, a replace's, a move's or a
    /// delete's id, and for the requests of an upload session the file
    /// its start will replace. A create names no entry yet.
    fn entry_of(h: &Hearth, req: &Request) -> Option<String> {
        let replaced = |session: &str| match &h.session_start(session)?.target {
            UploadTarget::Replace { file, .. } => Some(file.0.clone()),
            UploadTarget::Create { .. } => None,
        };
        match req {
            Request::Read { id, .. }
            | Request::Manifest { id, .. }
            | Request::Replace { id, .. }
            | Request::Move { id, .. }
            | Request::DeleteFile { id, .. }
            | Request::DeleteFolder { id, .. } => Some(id.0.clone()),
            Request::UploadStart(s) | Request::BlocksStart(s, _) => match &s.target {
                UploadTarget::Replace { file, .. } => Some(file.0.clone()),
                UploadTarget::Create { .. } => None,
            },
            Request::UploadChunk { id, .. }
            | Request::BlocksChunk { id, .. }
            | Request::UploadStatus(id)
            | Request::BlocksStatus(id)
            | Request::UploadFinish(id)
            | Request::BlocksFinish(id)
            | Request::UploadAbort(id)
            | Request::BlocksAbort(id) => replaced(id),
            _ => None,
        }
    }

    /// The id of the file a replace or a file's delete names (for a
    /// session's finish, the file its start named).
    fn written_entry(&self, req: &Request) -> Option<String> {
        match req {
            Request::Replace { id, .. } | Request::DeleteFile { id, .. } => Some(id.0.clone()),
            Request::UploadFinish(session) | Request::BlocksFinish(session) => {
                match &self.hearth.borrow().session_start(session)?.target {
                    UploadTarget::Replace { file, .. } => Some(file.0.clone()),
                    UploadTarget::Create { .. } => None,
                }
            }
            _ => None,
        }
    }

    /// The numbered fault that takes this request, if one is due, and
    /// whether the request is also to be sent twice. Those due that
    /// cannot take it (another did) move to the next request.
    fn due_fault(&mut self, n: u64) -> (Option<NetFault>, bool) {
        let mut due = self.faults.at.remove(&n).unwrap_or_default();
        due.sort_unstable();
        // A duplicate rides along with whatever else happens to the
        // request; a second duplicate waits for the next one.
        let duplicates = due.iter().filter(|f| **f == NetFault::Duplicate).count();
        due.retain(|f| *f != NetFault::Duplicate);
        let first = if due.is_empty() {
            None
        } else {
            Some(due.remove(0))
        };
        due.extend(std::iter::repeat_n(
            NetFault::Duplicate,
            duplicates.saturating_sub(1),
        ));
        if !due.is_empty() {
            self.faults.at.entry(n + 1).or_default().extend(due);
        }
        (first, duplicates > 0)
    }

    /// Every numbered fault due at this request moves to the next one
    /// (nothing got through, so none could happen).
    fn postpone(&mut self, n: u64) {
        if let Some(due) = self.faults.at.remove(&n) {
            self.faults.at.entry(n + 1).or_default().extend(due);
        }
    }

    /// The faults, then Hearth: what the engine is told, and what Hearth
    /// did.
    fn deliver(&mut self, n: u64, req: &Request) -> Delivery {
        if self.faults.offline {
            self.postpone(n);
            return (Err(lost("offline")), Fate::NotReached);
        }
        if let Some(standing) = self.faults.refused {
            self.postpone(n);
            return (Err(standing.refusal()), Fate::NotReached);
        }
        let (fault, duplicate) = self.due_fault(n);
        if let Some(f) = fault {
            self.fired.push(f.word());
        }
        let reaches_hearth = !matches!(
            fault,
            Some(
                NetFault::Drop
                    | NetFault::Stall
                    | NetFault::Throttle
                    | NetFault::Unavailable
                    | NetFault::Draining
            )
        );
        if duplicate && !reaches_hearth {
            // Nothing reached Hearth, so nothing can reach it twice: the
            // duplicate waits for the next request.
            self.arm(NetFault::Duplicate, 1);
        }
        let unreached = |e: RemoteError| (Err(e), Fate::NotReached);
        match fault {
            Some(NetFault::Drop) => return unreached(lost("connection reset")),
            Some(NetFault::Stall) => {
                self.hearth.borrow().time.advance(30_000_000_000);
                return unreached(lost("timed out"));
            }
            Some(NetFault::Throttle) => return unreached(api(429, "throttled", Some(2))),
            Some(NetFault::Unavailable) => return unreached(api(503, "unavailable", Some(1))),
            Some(NetFault::Draining) => return unreached(api(503, "draining", Some(1))),
            _ => {}
        }
        let killed = matches!(fault, Some(NetFault::Kill | NetFault::Cut));
        self.cut_fired |= fault == Some(NetFault::Cut);
        if killed && self.rng.chance(50) {
            self.dead.set(true);
            if duplicate {
                self.arm(NetFault::Duplicate, 1);
            }
            return unreached(lost("process killed (simulated)"));
        }
        self.deliver_replays_due(n);
        if duplicate {
            let at = n + self.rng.range(1, 5);
            self.replays
                .push((at, req.clone(), self.epoch_header.clone()));
        }
        let answer = self.hand_over(req);
        let fate = match &answer {
            Ok(Answer::Finish(FinishAnswer::Finishing(_))) => Fate::Joining,
            Ok(_) => Fate::Done,
            Err(_) => Fate::Refused,
        };
        // The instance check comes before trusting any answer (1.9).
        let now_instance = self.hearth.borrow().instance.clone();
        if let Request::Hello = req {
            if let Ok(Answer::Hello(h)) = &answer {
                self.instance = Some(h.instance_id.clone());
            }
        } else if let Some(known) = &self.instance
            && *known != now_instance
        {
            return (Err(RemoteError::InstanceChanged(now_instance)), fate);
        }
        if killed {
            self.dead.set(true);
            return (Err(lost("process killed (simulated)")), fate);
        }
        if fault == Some(NetFault::Error) {
            return (Err(api(500, "error", None)), fate);
        }
        if fault == Some(NetFault::Lose) {
            return (Err(lost("answer lost")), fate);
        }
        let mut answer = match answer {
            Ok(a) => a,
            Err(e) => return (Err(e), fate),
        };
        if let Answer::Read(r) = &mut answer
            && let Some(at) = self.faults.corrupt_read_at.first().copied()
            && at <= self.downloads
            && let Some(b) = r.bytes.first_mut()
        {
            *b ^= 0xa5;
            self.faults.corrupt_read_at.remove(&at);
            self.fired.push("corrupt");
            if r.hash.is_none() {
                self.note_unverified(req);
            }
        }
        (Ok(answer), fate)
    }

    /// Hands the request to Hearth, its bytes altered on the way when an
    /// upload fault is due.
    fn hand_over(&mut self, req: &Request) -> RemoteResult<Answer> {
        let due = self
            .faults
            .corrupt_upload_at
            .first()
            .copied()
            .filter(|at| *at <= self.uploads);
        if let Some(at) = due
            && let Some(altered) = req.with_altered_body()
        {
            self.faults.corrupt_upload_at.remove(&at);
            self.fired.push("corrupt-upload");
            return self
                .hearth
                .borrow_mut()
                .request_from(&self.caller(), &altered);
        }
        self.hearth.borrow_mut().request_from(&self.caller(), req)
    }

    /// Who Hearth is told sends this device's requests, with the
    /// `X-Hearth-Epoch` header of the request being sent (8.1: the epochs
    /// the engine handed the write, one line joined by `, `; none when
    /// it handed none).
    fn caller(&self) -> Caller<'_> {
        Caller {
            device: &self.device,
            epoch: self.epoch_header.as_deref(),
        }
    }
}

/// The epochs a header names, as a set (its text split as 8.1 writes it;
/// a malformed one is Hearth's to refuse, and is logged as written).
fn header_epochs(text: &str) -> BTreeSet<String> {
    text.split(',').map(|e| e.trim().to_owned()).collect()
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
        expect!(self.send(&Request::Hello), Answer::Hello)
    }

    fn mounts(&mut self) -> RemoteResult<Mounts> {
        expect!(self.send(&Request::Mounts), Answer::Mounts)
    }

    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        expect!(
            self.send(&Request::Changes {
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
            self.send(&Request::Tree {
                mount: mount.clone(),
                root: root.cloned(),
                page: page.map(str::to_owned),
                limit,
            }),
            Answer::Tree
        )
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        expect!(self.send(&Request::Entry(id.clone())), Answer::Info)
    }

    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        mounts_tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        expect!(
            self.send(&Request::Wait {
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
            self.send(&Request::Read {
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
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send_write(
                &Request::CreateFile {
                    parent: parent.clone(),
                    name: name.to_owned(),
                    body: body.to_vec(),
                    hash,
                    mtime_us,
                    exec,
                },
                epochs
            ),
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
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send_write(
                &Request::Replace {
                    id: id.clone(),
                    condition: condition.clone(),
                    body: body.to_vec(),
                    hash,
                    mtime_us,
                },
                epochs
            ),
            Answer::Entry
        )
    }

    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send_write(
                &Request::MakeFolder {
                    parent: parent.clone(),
                    name: name.to_owned(),
                },
                epochs
            ),
            Answer::Entry
        )
    }

    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        expect!(
            self.send_write(
                &Request::Move {
                    id: id.clone(),
                    req: req.clone(),
                },
                epochs
            ),
            Answer::Entry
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
        expect!(
            self.send_write(
                &Request::Copy {
                    id: id.clone(),
                    parent: parent.clone(),
                    name: name.to_owned(),
                    if_hash,
                },
                epochs
            ),
            Answer::Entry
        )
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        expect!(
            self.send_write(
                &Request::DeleteFile {
                    id: id.clone(),
                    condition: condition.clone(),
                },
                epochs
            ),
            Answer::Gone
        )
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        expect!(
            self.send_write(
                &Request::DeleteFolder {
                    id: id.clone(),
                    cursor: unchanged_since.clone(),
                },
                epochs
            ),
            Answer::Gone
        )
    }

    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        expect!(
            self.send_write(&Request::UploadStart(start.clone()), epochs),
            Answer::Session
        )
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.send(&Request::UploadChunk {
            id: id.to_owned(),
            n,
            body: body.to_vec(),
            hash,
        })
        .map(|_| ())
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        expect!(
            self.send(&Request::UploadStatus(id.to_owned())),
            Answer::Session
        )
    }

    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        expect!(
            self.send_write(&Request::UploadFinish(id.to_owned()), epochs),
            Answer::Finish
        )
    }

    fn ack(&mut self, cursors: &[(MountId, Cursor)]) -> RemoteResult<()> {
        self.send(&Request::Ack(cursors.to_vec())).map(|_| ())
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.send(&Request::UploadAbort(id.to_owned())).map(|_| ())
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        expect!(
            self.send(&Request::HashesHave {
                mount: mount.clone(),
                hashes: hashes.to_vec(),
            }),
            Answer::Have
        )
    }

    fn blocks_start(
        &mut self,
        start: &BlocksStart,
        epochs: &Epochs,
    ) -> RemoteResult<BlocksSession> {
        // The session's start as a whole-file one would have it (the size
        // and hash the manifest's), so every judge of sessions reads it.
        let whole = UploadStart {
            id: start.id.clone(),
            target: start.target.clone(),
            size: start.manifest.size(),
            hash: Hash(*start.manifest.hash().as_bytes()),
            chunk_size: 0,
            mtime_us: start.mtime_us,
            exec: start.exec,
        };
        expect!(
            self.send_write(&Request::BlocksStart(whole, start.manifest.clone()), epochs),
            Answer::Blocks
        )
    }

    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.send(&Request::BlocksChunk {
            id: id.to_owned(),
            n: index,
            body: body.to_vec(),
            hash,
        })
        .map(|_| ())
    }

    fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession> {
        expect!(
            self.send(&Request::BlocksStatus(id.to_owned())),
            Answer::Blocks
        )
    }

    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        expect!(
            self.send_write(&Request::BlocksFinish(id.to_owned()), epochs),
            Answer::Finish
        )
    }

    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.send(&Request::BlocksAbort(id.to_owned())).map(|_| ())
    }

    fn manifest(&mut self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer> {
        expect!(
            self.send(&Request::Manifest {
                id: id.clone(),
                etag: etag.clone(),
            }),
            Answer::Manifest
        )
    }
}

/// The upload session a request belongs to, if any.
fn session_of(req: &Request) -> Option<String> {
    match req {
        Request::UploadStart(s) | Request::BlocksStart(s, _) => Some(s.id.clone()),
        Request::UploadChunk { id, .. }
        | Request::BlocksChunk { id, .. }
        | Request::UploadStatus(id)
        | Request::BlocksStatus(id)
        | Request::UploadFinish(id)
        | Request::BlocksFinish(id)
        | Request::UploadAbort(id)
        | Request::BlocksAbort(id) => Some(id.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::WorldTime;
    use crate::hearth::rid;

    /// I5, the upload's half: an upload announced with another hash than
    /// its bytes' is found at the link, whether or not Hearth refuses it.
    #[test]
    fn an_upload_announced_with_another_hash_is_found() {
        let hearth = Rc::new(RefCell::new(Hearth::new(WorldTime::new(), 1, &[])));
        let root = rid(hearth.borrow().at_path("").expect("the home root"));
        let mut link = Link::new(hearth, 1, "Lap", Rc::new(Cell::new(false)));
        let right = link.create_file(
            &root,
            "a",
            b"bytes",
            Hash::of(b"bytes"),
            0,
            false,
            &Epochs::none(),
        );
        assert!(right.is_ok());
        crate::testing::assert_none(&link.take_misannounced());
        let wrong = link.create_file(
            &root,
            "b",
            b"other bytes",
            Hash::of(b"bytes"),
            0,
            false,
            &Epochs::none(),
        );
        assert!(wrong.is_err(), "Hearth refuses it too");
        let found = link.take_misannounced();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0.as_deref(), Some("b"));
    }

    /// Contract (l): the epochs the engine hands a write go to Hearth as
    /// that request's header and are logged as sent; the next request
    /// carries none of its own; a device that sent them once is 428 with
    /// `details.condition` "epoch" without them (8.1, 14.2).
    #[test]
    fn a_writes_epochs_are_its_own_header_and_logged_as_sent() {
        let hearth = Rc::new(RefCell::new(Hearth::new(WorldTime::new(), 1, &[])));
        let root = rid(hearth.borrow().at_path("").expect("the home root"));
        let present = hearth
            .borrow()
            .picture()
            .epochs
            .values()
            .next()
            .cloned()
            .expect("a storage");
        let mut link = Link::new(hearth.clone(), 1, "Lap", Rc::new(Cell::new(false)));
        let with = Epochs::of([present.clone()]);
        assert!(link.make_folder(&root, "a", &with).is_ok());
        let Err(RemoteError::Api(e)) = link.make_folder(&root, "b", &Epochs::none()) else {
            panic!("held to the header once sent")
        };
        assert_eq!(
            (e.status, e.details.condition.as_deref()),
            (428, Some("epoch"))
        );
        let log = link.take_log();
        let sent: Vec<Option<BTreeSet<String>>> = log.iter().map(|l| l.epochs.clone()).collect();
        assert_eq!(sent, [Some(BTreeSet::from([present])), None]);
        assert!(hearth.borrow().at_path("b").is_none());
    }

    /// Seed 215065, and no more than it: refused, the state database lost,
    /// sent, the answer lost, sent again. Without the loss of the database
    /// a lost answer allows nothing, and once the new engine has heard the
    /// refusal a further send is found again.
    #[test]
    fn a_refused_folder_whose_refusal_no_engine_heard_may_be_sent_again_once() {
        for database_lost in [true, false] {
            let hearth = Rc::new(RefCell::new(Hearth::new(WorldTime::new(), 1, &[])));
            let root = rid(hearth.borrow().at_path("").expect("the home root"));
            assert!(hearth.borrow_mut().set_e2ee_required(true));
            let mut link = Link::new(hearth, 1, "Lap", Rc::new(Cell::new(false)));
            let send = |link: &mut Link| {
                assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
                link.take_e2ee_repeats().len()
            };
            assert_eq!(send(&mut link), 0, "the first send");
            if database_lost {
                link.forget_seen();
            }
            // The new engine lists home, which allows one send, and the
            // answer to that one is lost.
            for left in link.e2ee_held.values_mut() {
                *left = true;
            }
            link.arm(NetFault::Lose, 1);
            assert_eq!(send(&mut link), 0, "allowed by the listing");
            let again = send(&mut link);
            assert_eq!(again, usize::from(!database_lost), "{database_lost}");
            assert_eq!(send(&mut link), 1, "the refusal was heard");
        }
    }

    /// Contract (q), 6.6 rule 10, the judge's sabotage test: a folder
    /// refused `e2ee_required` sent again with nothing since is found; one
    /// send after a `policy` item and one after a second listing of home
    /// are not; the first listing brings none.
    #[test]
    fn a_refused_folder_sent_again_without_a_trigger_is_found() {
        let hearth = Rc::new(RefCell::new(Hearth::new(WorldTime::new(), 1, &[])));
        let root = rid(hearth.borrow().at_path("").expect("the home root"));
        let home = MountId("home".to_owned());
        let max = hearth.borrow().page_max;
        let mut link = Link::new(hearth.clone(), 1, "Lap", Rc::new(Cell::new(false)));
        let listing = link
            .tree(&home, None, None, max)
            .expect("the first listing");
        assert!(hearth.borrow_mut().set_e2ee_required(true));
        assert!(
            link.make_folder(&root, "Secret", &Epochs::none()).is_err(),
            "refused"
        );
        crate::testing::assert_none(&link.take_e2ee_repeats());
        assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
        assert_eq!(
            link.take_e2ee_repeats().len(),
            1,
            "sent again with nothing since"
        );
        // The policy is set again: one item in the home feed, one send.
        assert!(hearth.borrow_mut().set_e2ee_required(false));
        assert!(hearth.borrow_mut().set_e2ee_required(true));
        let page = link.changes(&home, &listing.cursor, max).expect("the feed");
        assert_eq!(
            page.changes
                .iter()
                .filter(|c| matches!(c, Change::Policy { .. }))
                .count(),
            2
        );
        // Two items, one retry: allowances do not add up (review P9).
        assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
        crate::testing::assert_none(&link.take_e2ee_repeats());
        assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
        assert_eq!(
            link.take_e2ee_repeats().len(),
            1,
            "the second item gave none"
        );
        // A second listing of home: one more send.
        link.tree(&home, None, None, max).expect("a listing");
        assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
        crate::testing::assert_none(&link.take_e2ee_repeats());
        assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
        assert_eq!(link.take_e2ee_repeats().len(), 1);
        // An allowance left unused lapses at the long wait: a send after
        // it, with no item or listing between, is on the slow timer.
        link.tree(&home, None, None, max).expect("a listing");
        let tag = hearth.borrow().tag();
        let _ = link.wait(&[(home.clone(), listing.cursor.clone())], &tag, 1);
        assert!(link.make_folder(&root, "Secret", &Epochs::none()).is_err());
        assert_eq!(link.take_e2ee_repeats().len(), 1, "lapsed at the wait");
    }
}
