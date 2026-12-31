//! The simulated Hearth: the sync API of docs/sync-api.md (version 1; the
//! text with its changelog entries 2026-11-25 (f), 2026-11-26 (g) and
//! 2026-11-27 (l)), built from that document alone.
//!
//! One `Hearth` serves every device of a run and the "web user" who acts on
//! it directly. Requests arrive as `Request` values with the device that
//! sends them and its `X-Hearth-Epoch` header (`request_from`; `request`
//! for a client that never sends the header), one at a time, and are
//! answered as the contract says, section by section; each section is
//! named where it is implemented.
//!
//! Invariants:
//!
//! - Every answer depends only on the requests and their order and on the
//!   server's own seeded generator (etags, epochs, how long a join takes),
//!   never on a real clock (sync-api.md 17, I13).
//! - An entry id is given out once on the whole instance and never again
//!   (1.4; plan 3.17, R22): making new epochs moves the id sequence on by
//!   2^32, so a restore with new epochs never reaches an id of the
//!   lineage it lost. The one exception is the contract's own (6.8, "what
//!   the guard does not catch"): a database put back by hand under a
//!   running server is served as it is until the guard finds it, and in
//!   that window an id or a number of the lost lineage can be given
//!   again. An etag is never given out twice.
//! - Every entry's `storage` has a row in `storages`; an entry's `seq` is
//!   at most its storage's `head`; `head` only grows within an epoch.
//!   Every `parent` names an entry of the same storage, or is none for a
//!   mount's root.
//! - A refused write changes nothing: no number is taken, no version
//!   made, no marker left (8.2).
//! - Every door ends in the same commit steps (`commit_create`,
//!   `commit_replace`, `commit_move`, `commit_remove`): the sync API's
//!   writes and the web user's differ only in the checks before them
//!   (8.6).
//! - `state` is exactly what a restore from a backup puts back, the id
//!   sequence and every storage's head and epoch included; what is
//!   outside it (the instance id, standing refusals, quota, a storage
//!   that is down, whether the guard of 6.8 has a restore to find, every
//!   etag ever given) survives a restore.
//! - The mounts tag is derived from the mounts answer itself (section 4),
//!   so it changes exactly when something in that answer does, and comes
//!   back when the answer does.
//!
//! Choices where the contract leaves one open, each kept in one place:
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
//! - What of the rulings R20 to R41 (changelog (f)) the simulated server
//!   does, item by item, is the table in docs/sim.md; what it does not
//!   build is listed there too.

mod epochs;
mod feed;
mod outside;
#[cfg(test)]
mod tests;
mod uploads;
mod write;

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_core::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use hearth_sync_core::remote::{
    ApiError, Details, E2eePolicy, Entry, EntryInfo, ErrorCode, GoneReason, Hello, Limits,
    MountInfo, Mounts, MoveRequest, RemoteError, RemoteResult, UploadStart,
};

use unicode_normalization::UnicodeNormalization;

use crate::clock::WorldTime;

/// The person's own home storage: the one feed that carries `policy`
/// items (changelog (q)).
const HOME_STORAGE: &str = "home:1";

/// The feature that says this Hearth sends `policy` items (changelog (q),
/// section 2).
const POLICY_FEATURE: &str = "policy-events";
use crate::rng::SimRng;
use crate::scenario::MountSpec;

pub use epochs::Caller;
pub use outside::FarAct;
pub use uploads::{JoinDone, Upload};
use write::Numbers;
pub use write::name_refusal;

/// The page sizes a run's Hearth may announce as `pageMax`, one chosen
/// by the scenario's seed (`Hearth::page_max`). All small: a scenario
/// has a few dozen changes, so with these the feed and the listings end
/// a page with `more: true` in most runs, a page can end between two
/// changes of one number (6.3), and a crash or a change can fall between
/// two pages (review N4). Four of them are below the folder sizes the
/// generator makes; 16 leaves some runs on one page.
pub const PAGE_MAX_CHOICES: [u32; 5] = [2, 3, 5, 8, 16];

/// The `pageMax` of the run with this seed, one of `PAGE_MAX_CHOICES`.
fn page_max_for(seed: u64) -> u32 {
    let mut rng = SimRng::split(seed, "page-max");
    let i = usize::try_from(rng.below(PAGE_MAX_CHOICES.len() as u64)).unwrap_or(0);
    PAGE_MAX_CHOICES[i % PAGE_MAX_CHOICES.len()]
}

/// The limits this Hearth announces (sync-api.md 2), but for `pageMax`:
/// here it is the largest of `PAGE_MAX_CHOICES`, and each Hearth
/// announces and holds requests to its own (`Hearth::page_max`). Small on
/// purpose: upload
/// sessions, several chunks, several pages and several ranges happen
/// with files of a few kilobytes, so a run of small scenarios reaches
/// the paths a real 10 GB file takes.
#[must_use]
pub fn sim_limits() -> Limits {
    Limits {
        page_max: PAGE_MAX_CHOICES[PAGE_MAX_CHOICES.len() - 1],
        wait_max: 55,
        body_max: 16 << 10,
        chunk_min: 1 << 10,
        chunk_max: 8 << 10,
        chunks_max: 10_000,
        upload_ttl: 86_400,
        name_bytes_max: 250,
        hashes_max: 1000,
        gone_days: 90,
        blocks: None,
        batch: None,
    }
}

/// Block transfer as the simulated Hearth offers it when the scenario
/// says so (`Hearth::blocks`, 21.2). The smallest
/// file by blocks is the one-request limit (`body_max`), so the larger
/// contents (one in eight, 20 to 50 KB) go by blocks; each is one chunk
/// under `cdc1` (whose smallest is 512 KiB), which is enough to exercise
/// every request and refusal of the feature.
pub const SIM_BLOCKS: hearth_sync_core::remote::BlocksLimits =
    hearth_sync_core::remote::BlocksLimits {
        min_file: 16 << 10,
        chunks_max: 100_000,
        sources_max: 8,
    };

/// The limits of a batch here: small enough that the simulator's small
/// files (a few bytes to a few kilobytes) fill batches by their number
/// and, now and then, by their bytes, so both limits are met.
pub const SIM_BATCH: hearth_sync_core::remote::BatchLimits =
    hearth_sync_core::remote::BatchLimits {
        files_max: 4,
        bytes_max: 6 << 10,
    };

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
    /// `POST /sync/ack` (6.7): how far the device has durably applied
    /// each mount named.
    Ack(Vec<(MountId, Cursor)>),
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
    /// `POST /sync/blocks/uploads` (21.5): the session's start as a
    /// whole-file one would have it (size and hash the manifest's, no
    /// chunk size), and the manifest.
    BlocksStart(UploadStart, hearth_sync_chunk::Manifest),
    /// `PUT /sync/blocks/uploads/{id}/chunks/{index}` (21.7): `n` is the
    /// chunk's index in the manifest, from 0.
    BlocksChunk {
        /// The session.
        id: String,
        /// The chunk's index.
        n: u64,
        /// Its bytes.
        body: Vec<u8>,
        /// Its hash.
        hash: Hash,
    },
    /// `GET /sync/blocks/uploads/{id}`.
    BlocksStatus(String),
    /// `POST /sync/blocks/uploads/{id}/finish`.
    BlocksFinish(String),
    /// `DELETE /sync/blocks/uploads/{id}`.
    BlocksAbort(String),
    /// `GET /sync/files/{id}/manifest` (21.8).
    Manifest {
        /// The file.
        id: RemoteId,
        /// `If-Match`.
        etag: hearth_sync_core::ids::Etag,
    },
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
    #[must_use]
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
                | Request::BlocksFinish(_)
        )
    }

    /// The file bytes the request carries up, if it carries any.
    #[must_use]
    pub fn body(&self) -> Option<&[u8]> {
        match self {
            Request::CreateFile { body, .. }
            | Request::Replace { body, .. }
            | Request::UploadChunk { body, .. }
            | Request::BlocksChunk { body, .. } => Some(body),
            _ => None,
        }
    }

    /// The bytes a request carries up with the hash it announces for
    /// them (`X-Hearth-Hash`), if it carries any.
    #[must_use]
    pub fn announced(&self) -> Option<(&[u8], Hash)> {
        match self {
            Request::CreateFile { body, hash, .. }
            | Request::Replace { body, hash, .. }
            | Request::UploadChunk { body, hash, .. }
            | Request::BlocksChunk { body, hash, .. } => Some((body, *hash)),
            _ => None,
        }
    }

    /// The same request with the first byte of its body altered, as a
    /// fault on the way would leave it; none when it carries no byte.
    #[must_use]
    pub fn with_altered_body(&self) -> Option<Request> {
        let mut altered = self.clone();
        let (Request::CreateFile { body, .. }
        | Request::Replace { body, .. }
        | Request::UploadChunk { body, .. }
        | Request::BlocksChunk { body, .. }) = &mut altered
        else {
            return None;
        };
        *body.first_mut()? ^= 0x3c;
        Some(altered)
    }

    /// A short name for logs.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Request::Hello => "hello",
            Request::Mounts => "mounts",
            Request::Changes { .. } => "changes",
            Request::Tree { .. } => "tree",
            Request::Entry(_) => "entry",
            Request::Wait { .. } => "wait",
            Request::Ack(_) => "ack",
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
            Request::BlocksStart(..) => "blocks-start",
            Request::BlocksChunk { .. } => "blocks-chunk",
            Request::BlocksStatus(_) => "blocks-status",
            Request::BlocksFinish(_) => "blocks-finish",
            Request::BlocksAbort(_) => "blocks-abort",
            Request::Manifest { .. } => "manifest",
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
    /// a block session (21.5, 21.7).
    Blocks(hearth_sync_core::remote::BlocksSession),
    /// a manifest (21.8).
    Manifest(hearth_sync_core::remote::ManifestAnswer),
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
    /// The number of the move or restore that put a folder where it is;
    /// with one, its upserts carry `list` (sync-api.md 6.3, changelog (y)).
    pub placed_seq: Option<u64>,
    /// In the trash.
    pub trashed: bool,
    /// Trashed by itself (the entry a delete named), not with a folder
    /// above it: the entry a restore from the trash names.
    pub trash_top: bool,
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
    /// The `policy` items of this storage's feed (changelog (q), 6.3):
    /// their numbers and the value each carries. Only the home storage has
    /// any, and only the person's own home mount delivers them. Kept as
    /// markers are, and dropped with them.
    pub policies: Vec<(u64, E2eePolicy)>,
}

/// Hearth as a recorder sees it at one moment: the person's tree with
/// each entry's id, what Hearth's writes kept of each entry, and the
/// mounts present. Taken after each request when a recorder asks for it
/// (`Link::pictures`), so a request's step shows Hearth as that request
/// left it, not as the whole engine step left it (docs/model-needs.md:
/// Hearth's tree changes at an engine's step only at a carried-out write).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// `Hearth::person_tree`.
    pub tree: BTreeMap<String, Option<(Hash, i64)>>,
    /// `Hearth::person_ids`.
    pub ids: BTreeMap<String, u64>,
    /// `HearthState::kept`.
    pub kept: BTreeMap<u64, BTreeSet<Hash>>,
    /// The mounts present, as the person has them.
    pub mounts: Vec<MountDef>,
    /// Every storage's present epoch, by storage (4, 6.8): each mount's
    /// storage is among them.
    pub epochs: BTreeMap<String, String>,
    /// Hearth's clock, µs.
    pub time_us: i64,
}

/// A mount as the person has it (sync-api.md 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountDef {
    /// Its id.
    pub id: String,
    /// The scenario's name of it (`mount "<name>"`): where it was set
    /// up. `admin share-arrive`, `share-leave` and `mount-move` name it so,
    /// wherever it sits now (contract (o) may place it elsewhere).
    pub name: String,
    /// `home`, `share`, `external` or `remote` (4).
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

impl MountDef {
    /// Outside the primary store: `external` or `remote` (4). Hearth
    /// refuses moves and copies across its edge (9.5, 9.6), its hashing
    /// job is off there (18.2), and it learns of changes on the far side
    /// only when it scans (4, `prompt`).
    #[must_use]
    pub fn is_outside(&self) -> bool {
        self.kind == "external" || self.kind == "remote"
    }
}

/// What a refused path answers to writes (an operator's or another
/// person's doing: a lock, the virus scanner, rights; sync-api.md 14.2).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Refusal {
    /// 423 `locked`.
    Locked,
    /// 422 `infected` (writes of content only).
    Infected,
    /// 507 `quota`.
    Quota,
    /// 503 `scan_unavailable` with `Retry-After` (writes of content
    /// only: the scanner is down).
    ScanUnavailable,
}

/// A condition of the whole server (sync-api.md 14.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// Answering.
    Up,
    /// 503 `maintenance` to every request, with `Retry-After`.
    Maintenance,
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
    /// For each entry id, every content Hearth's own writes put into that
    /// entry's versions or its trash: the old content of a replace on a
    /// mount with `versions`, and the content of each file a delete put
    /// in the trash (sync-api 8.3). A record, not a holding: retention
    /// (an emptied trash) takes nothing out of it, and a restore puts back
    /// the record of the backup's day, as it is part of what a restore
    /// puts back. An act behind Hearth's back (R37) puts nothing in it.
    /// What the model's I1 reads (`ServerView::kept`; R52).
    pub kept: BTreeMap<u64, BTreeSet<Hash>>,
    /// Upload sessions.
    pub uploads: BTreeMap<String, Upload>,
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
    /// The `pageMax` this Hearth announces and holds requests to, chosen
    /// by the seed from `PAGE_MAX_CHOICES`.
    pub page_max: u32,
    /// Whether this Hearth offers block transfer (the scenario's `hearth
    /// blocks`; off by default).
    pub blocks: bool,
    /// Whether this Hearth offers batches of small files (the scenario's
    /// `hearth batch`; off by default). A batch is each of its files as a
    /// request of its own (contract 22.2, 22.3), which is how the link
    /// carries them: one by one, each with the faults of any request, so
    /// a death in the middle of a batch leaves the files before it done
    /// and no answer for any.
    pub batch: bool,
    /// Refused paths in the person's tree.
    refused: BTreeMap<String, Refusal>,
    /// The folders kept where they are (changelog (v), `admin refuse
    /// <path> kept_folder`): their delete and move are refused 403
    /// `kept_folder` before any condition, lock or right is judged, as
    /// Hearth's own checks go; what is inside stays free.
    pub(crate) kept: BTreeSet<u64>,
    /// Every refusal that stood at some moment since the last settled
    /// point (for the judge of listings: a refusal lifted since is still
    /// the true reason of what was listed while it stood).
    refused_since: BTreeSet<(String, Refusal)>,
    /// The rights a share had before `revoke_rights` lowered them.
    revoked: BTreeMap<String, u32>,
    /// Bytes the account may hold (none: unlimited).
    pub quota: Option<u64>,
    /// The paths mounts left from (`set_share_present`), each with the
    /// mounts (`MountDef::id`) that left from it: a departed mount's
    /// place stays one after it comes back elsewhere (Q3), and when
    /// another mount is placed there (`is_departed_mount_path`).
    left_from: BTreeMap<String, BTreeSet<String>>,
    /// The person's organisation requires new top folders end to end
    /// encrypted (contract (p)): a plain folder made directly in home's
    /// root through this API is 403 `e2ee_required`. A setting of the
    /// organisation, not of the files, so a restore leaves it as it is.
    /// Changed through `set_e2ee_policy`, which makes the feed's item.
    /// `default` refuses nothing (6.3: end to end unless the person turns
    /// it off; only `required` refuses a plain folder, 9.4).
    pub(crate) e2ee: E2eePolicy,
    /// Whether the server answers at all (14.1).
    pub service: Service,
    /// Contents removed for good (no trash, no versions kept) since the
    /// link or the runner last took them.
    gone_for_good: Vec<Hash>,
    /// Contents a backend act replaced behind Hearth's back, since the
    /// runner last took them: never a version (R52's accepted risk,
    /// docs/model-needs.md `outside_change`).
    outside_changed: Vec<Hash>,
    /// The content each etag named (etags are never reused).
    etag_hashes: BTreeMap<String, Hash>,
    /// Joins carried out while their clients were away, until taken.
    joins_done: Vec<JoinDone>,
    /// The devices that have sent `X-Hearth-Epoch` with a write: each is
    /// held to it from then on (8.1). Outside `state`: a restore does not
    /// put it back.
    epoch_senders: BTreeSet<String>,
    /// A database was put back by hand at this world time (µs) and the
    /// guard of 6.8 has not found it yet (R29). None: the lineage value
    /// outside the database equals the one in it.
    put_back_us: Option<i64>,
    /// The guard found a database put back by hand and renewed the
    /// epochs since this was last taken (`take_restore_found`), with
    /// Hearth as it was right then, before the request it was found at:
    /// the moment a trace records the restore as found (the lead's ruling
    /// on MQ11).
    restore_found: Option<Picture>,
    /// Storages that are down (R31): their mounts stay listed, and the
    /// requests that need the storage are answered 503 `unavailable`.
    down: BTreeSet<String>,
    /// Changes made on an outside storage's far side that Hearth has not
    /// scanned yet (`outside.rs`). Outside `state`: a restore of Hearth's
    /// database does not undo another server's changes.
    far: Vec<FarAct>,
    /// True while `scan_outside` applies the held acts.
    scanning: bool,
    /// The device whose request is being answered; empty for the web
    /// user and the backend (`touched`).
    writer: String,
    /// Since the last settled point, per entry: who made it, wrote its
    /// content, restored it or moved it into its folder from another
    /// (the devices by name, `""` for the web user and the backend). What
    /// the world's rule for a folder's delete (plan 3.5, F) reads: a
    /// child that another side changed or put there survives it.
    pub touched: BTreeMap<u64, BTreeSet<String>>,
    /// One more than the highest entry id ever given out, in any lineage.
    ids_given: u64,
    /// How many times an entry id was given that had been given before
    /// (a restore the guard did not, or not yet, find): what a scenario
    /// states with `expect hearth-ids-unique` or `hearth-id-reused`.
    pub ids_reused: u32,
    /// Each storage's epoch just before the last restore put the backup
    /// back (`expect epochs-renewed`).
    pub epochs_before_restore: BTreeMap<String, String>,
}

/// How long a database put back under a running server may be served
/// before the guard compares the lineage values (6.8, G1: "at least every
/// 60 seconds while it serves"), in µs of world time.
pub const GUARD_PERIOD_US: i64 = 60_000_000;

/// How far making new epochs moves the id sequence on (6.8; R22, part 1).
const ID_LEAP: u64 = 1 << 32;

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
    /// The entries named with every folder above each, by the parents
    /// Hearth holds now (trashed ones too): what a request may depend on,
    /// for the durability boundary's check (`Link::check_boundary`). An id
    /// Hearth never gave is kept as it is, with nothing above it.
    #[must_use]
    pub fn with_folders_above(&self, ids: &[&RemoteId]) -> Vec<RemoteId> {
        let mut out = Vec::new();
        for id in ids {
            let Ok(mut cur) = id.0.parse::<u64>() else {
                out.push((*id).clone());
                continue;
            };
            out.push((*id).clone());
            // Each step goes up one parent, so the walk ends at the root.
            while let Some(p) = self.state.entries.get(&cur).and_then(|e| e.parent) {
                out.push(rid(p));
                cur = p;
            }
        }
        out
    }

    /// Whether the entry is a folder Hearth holds.
    #[must_use]
    pub fn is_folder_entry(&self, id: &RemoteId) -> bool {
        id.0.parse::<u64>()
            .ok()
            .and_then(|i| self.state.entries.get(&i))
            .is_some_and(|e| e.kind == Kind::Folder)
    }

    /// An empty Hearth with a home mount and the given shares (not yet
    /// present when `present` is false).
    #[must_use]
    #[allow(clippy::too_many_lines)] // the whole first state in one place, field by field
    pub fn new(time: WorldTime, seed: u64, shares: &[MountSpec]) -> Hearth {
        let mut rng = SimRng::split(seed, "hearth");
        let instance = format!("inst-{:016x}", rng.draw());
        let mut state = HearthState {
            entries: BTreeMap::new(),
            next_id: 100,
            storages: BTreeMap::new(),
            mounts: Vec::new(),
            versions: BTreeSet::new(),
            kept: BTreeMap::new(),
            uploads: BTreeMap::new(),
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
                    policies: Vec::new(),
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
                    trash_top: false,
                },
            );
            state.mounts.push(MountDef {
                id: id.to_owned(),
                name: path.to_owned(),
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
        for (i, m) in shares.iter().enumerate() {
            // A share is somebody's storage in the primary store
            // (`home:<n>`, that person's); an outside storage has a key of
            // its own (`ext:<n>`), which is also whose quota it counts
            // against (4, `owner`).
            let storage = if m.kind.is_outside() {
                format!("ext:{}", i + 2)
            } else {
                format!("home:{}", i + 2)
            };
            add(
                &mut state,
                &mut rng,
                &format!("share:{}", i + 1),
                m.kind.word(),
                &storage,
                &m.path,
                m.perms,
                m.trash,
                m.versions,
                m.at_start,
            );
        }
        let state_next_id = state.next_id;
        Hearth {
            state,
            instance,
            backup: None,
            time,
            rng,
            page_max: page_max_for(seed),
            blocks: false,
            batch: false,
            refused: BTreeMap::new(),
            kept: BTreeSet::new(),
            refused_since: BTreeSet::new(),
            revoked: BTreeMap::new(),
            quota: None,
            left_from: BTreeMap::new(),
            e2ee: E2eePolicy::Off,
            service: Service::Up,
            gone_for_good: Vec::new(),
            outside_changed: Vec::new(),
            etag_hashes: BTreeMap::new(),
            joins_done: Vec::new(),
            epoch_senders: BTreeSet::new(),
            put_back_us: None,
            restore_found: None,
            down: BTreeSet::new(),
            far: Vec::new(),
            scanning: false,
            writer: String::new(),
            touched: BTreeMap::new(),
            ids_given: state_next_id,
            ids_reused: 0,
            epochs_before_restore: BTreeMap::new(),
        }
    }

    /// Answers one request of a client that never sends `X-Hearth-Epoch`
    /// (one built before the feature, 8.1: it writes exactly as before),
    /// with no device to hold to it.
    ///
    /// # Errors
    ///
    /// The refusal the contract gives for the request, with its body.
    pub fn request(&mut self, req: &Request) -> RemoteResult<Answer> {
        self.request_from(
            &Caller {
                device: "",
                epoch: None,
            },
            req,
        )
    }

    /// Answers one request from a device, with the epoch header it
    /// carries (8.1): the dispatcher of the whole contract.
    ///
    /// # Errors
    ///
    /// The refusal the contract gives for the request, with its body.
    pub fn request_from(&mut self, caller: &Caller<'_>, req: &Request) -> RemoteResult<Answer> {
        // Every commit step this request makes is that device's write;
        // anything else (the web user, the backend) is nobody's device.
        caller.device.clone_into(&mut self.writer);
        let answer = self.answer_request(caller, req);
        self.writer.clear();
        answer
    }

    /// `request_from` without the note of who writes.
    fn answer_request(&mut self, caller: &Caller<'_>, req: &Request) -> RemoteResult<Answer> {
        if self.service == Service::Maintenance {
            return Err(RemoteError::Api(Box::new(ApiError {
                status: 503,
                code: ErrorCode::parse("maintenance", 503),
                message: "maintenance".to_owned(),
                details: Details::default(),
                retry_after_s: Some(30),
            })));
        }
        // G1 and G2 of 6.8: the guard compares at least every 60 seconds
        // while serving, and on a difference makes new epochs before it
        // answers anything further.
        if self
            .put_back_us
            .is_some_and(|t| self.time.now_us() - t >= GUARD_PERIOD_US)
        {
            self.new_epochs();
            self.restore_found = Some(self.picture());
        }
        if let Some(mount) = self.storage_down_for(req) {
            return Err(refuse(503, "unavailable", unavailable_mount(&mount)));
        }
        // A join answered 202 goes on while the client is away (10.5).
        // An abort of a session whose join is making its file visible
        // meets that join instead of finding it done (10.6).
        let aborting = match req {
            Request::UploadAbort(id) | Request::BlocksAbort(id) => Some(id.as_str()),
            _ => None,
        };
        self.joins_go_on(aborting);
        // 8.1 and 8.2: the epochs before anything else of a write. An
        // epoch named that is no storage's present one is 412 `epoch`; a
        // storage touched and not named is left to the write's ordinary
        // conditions (changelog (m)). This server is one thread, so the
        // judgment at once is also the one in the critical section.
        let named = self.epochs_at_once(caller, req)?;
        let new_session = match req {
            Request::UploadStart(s) | Request::BlocksStart(s, _) => {
                self.session_start(&s.id).is_none()
            }
            Request::UploadFinish(id) | Request::BlocksFinish(id) => {
                self.finish_carries(id, named.clone());
                false
            }
            _ => false,
        };
        let answer = self.dispatch(req, named.as_deref());
        if new_session
            && answer.is_ok()
            && let Request::UploadStart(s) | Request::BlocksStart(s, _) = req
        {
            self.start_carried(&s.id, named);
        }
        answer
    }

    /// The request itself, once the epochs held: `named` are those of its
    /// header, if it carries one.
    fn dispatch(&mut self, req: &Request, named: Option<&[String]>) -> RemoteResult<Answer> {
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
            } => self.wait(cursors, tag, *wait_s).map(Answer::Wait),
            Request::Ack(cursors) => Ok(Hearth::ack(cursors)),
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
            Request::Move { id, req } => self
                .move_with(id, req, None, &Numbers::Of(named))
                .map(Answer::Entry),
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
            Request::UploadAbort(id) => self.upload_abort(id).map(|()| Answer::Unit),
            Request::BlocksStart(s, m) => self.blocks_start(s, m).map(Answer::Blocks),
            Request::BlocksChunk { id, n, body, hash } => self
                .blocks_chunk(id, *n, body, *hash)
                .map(|()| Answer::Unit),
            Request::BlocksStatus(id) => self.blocks_status(id).map(Answer::Blocks),
            Request::BlocksFinish(id) => self.blocks_finish(id).map(Answer::Finish),
            // One namespace with the whole-file sessions (21.7).
            Request::BlocksAbort(id) => self.upload_abort(id).map(|()| Answer::Unit),
            Request::Manifest { id, etag } => self.manifest(id, etag).map(Answer::Manifest),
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
            features: [
                "feed",
                "wait",
                "uploads",
                "hashes",
                "copy",
                "exec",
                epochs::FEATURE,
                POLICY_FEATURE,
            ]
            .iter()
            .map(|s| (*s).to_owned())
            .chain(self.blocks.then(|| "blocks".to_owned()))
            .chain(self.batch.then(|| "batch".to_owned()))
            .collect(),
            limits: Limits {
                page_max: self.page_max,
                blocks: self.blocks.then_some(SIM_BLOCKS),
                batch: self.batch.then_some(SIM_BATCH),
                ..sim_limits()
            },
        }
    }

    /// A number that moves whenever anything a device could learn from the
    /// feed or the mounts changes (the runner wakes quiet devices on it,
    /// as Hearth's wait would answer them).
    #[must_use]
    pub fn change_mark(&self) -> (u64, String) {
        let heads = self.state.storages.values().map(|s| s.head).sum::<u64>();
        (heads, self.tag())
    }

    /// The mounts tag now: derived from the mounts answer (section 4:
    /// "the server derives it from the answer itself, so no such change
    /// can forget to change it"), by a checksum of everything in it.
    #[must_use]
    pub fn tag(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |text: &str| {
            for b in text.as_bytes().iter().chain(&[0u8]) {
                h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for m in self.state.mounts.iter().filter(|m| m.present) {
            eat(&m.id);
            eat(&m.kind);
            eat(&m.storage);
            eat(&self.state.storages[&m.storage].epoch);
            eat(&m.root.to_string());
            eat(&m.path);
            eat(&format!("{} {} {}", m.perms, m.trash, m.versions));
        }
        format!("m_{h:016x}")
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
                    owner: owner_of(&m.storage).0,
                    owner_name: owner_of(&m.storage).1,
                    root_type: "folder".into(),
                    path: m.path.clone(),
                    perms: m.perms,
                    trash: m.trash,
                    versions: m.versions,
                    // 4: external and remote mounts are synced only once
                    // the person says so.
                    prompt: if m.is_outside() { "ask" } else { "always" }.into(),
                })
                .collect(),
        }
    }

    /// Notes that the present writer made, changed, restored or moved in
    /// the entry (`touched`).
    pub(crate) fn touch(&mut self, id: u64) {
        let who = self.writer.clone();
        self.touched.entry(id).or_default().insert(who);
    }

    /// How many mounts the person has now.
    #[must_use]
    pub fn mounts_present(&self) -> usize {
        self.state.mounts.iter().filter(|m| m.present).count()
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
    #[must_use]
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
    #[must_use]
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
    #[must_use]
    pub fn etag_hash(&self, etag: &str) -> Option<Hash> {
        self.etag_hashes.get(etag).copied()
    }

    /// A draw from the server's own generator (a slow finish's 202).
    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.rng.chance(percent)
    }

    // ----- what the checkers read ------------------------------------------

    /// Every content hash Hearth holds for this person: current files and
    /// trash of the mounts the person has now, and versions. A share the
    /// person no longer has is no place this person's bytes are kept
    /// (review N13; plan 3.17, R52: "Hearth's current files of a mount
    /// this person can read").
    #[must_use]
    pub fn all_hashes(&self) -> BTreeSet<Hash> {
        let mut out: BTreeSet<Hash> = self
            .state
            .entries
            .values()
            .filter(|e| e.kind == Kind::File && self.mount_of(e).is_some())
            .map(|e| Hash::of(&e.bytes))
            .collect();
        out.extend(self.state.versions.iter().copied());
        out
    }

    /// Every content Hearth's own writes ever put into an entry's versions
    /// or trash (`HearthState::kept`), whatever its retention did since:
    /// where I1 lets a device count on Hearth (R52).
    #[must_use]
    pub fn kept_hashes(&self) -> BTreeSet<Hash> {
        self.state.kept.values().flatten().copied().collect()
    }

    /// The contents of the current files on outside storage (mounts of
    /// kind `external` or `remote`).
    #[must_use]
    pub fn outside_hashes(&self) -> BTreeSet<Hash> {
        self.state
            .entries
            .values()
            .filter(|e| e.kind == Kind::File && self.mount_of(e).is_some_and(MountDef::is_outside))
            .map(|e| Hash::of(&e.bytes))
            .collect()
    }

    /// Whether Hearth's path `path` lies in a present outside storage.
    #[must_use]
    pub fn on_outside_storage(&self, path: &str) -> bool {
        self.state.mounts.iter().any(|m| {
            m.present
                && m.is_outside()
                && (path == m.path || path.starts_with(&format!("{}/", m.path)))
        })
    }

    /// Contents a backend act replaced on a mount with versions since the
    /// last call (R52's accepted risk).
    pub fn take_outside_changed(&mut self) -> Vec<Hash> {
        std::mem::take(&mut self.outside_changed)
    }

    /// Hashes in the trash.
    #[must_use]
    pub fn trash_hashes(&self) -> BTreeSet<Hash> {
        self.state
            .entries
            .values()
            .filter(|e| e.kind == Kind::File && e.trashed)
            .map(|e| Hash::of(&e.bytes))
            .collect()
    }

    /// The person's tree: path -> (folder, or a file's content and mtime).
    #[must_use]
    pub fn person_tree(&self) -> BTreeMap<String, Option<(Hash, i64)>> {
        self.person_entries()
            .into_iter()
            .map(|(p, e)| {
                let file = (e.kind == Kind::File).then(|| (Hash::of(&e.bytes), e.mtime_us));
                (p, file)
            })
            .collect()
    }

    /// The person's tree by path, with each entry's id (R50): the same
    /// paths as `person_tree`, a mount's folder with its root's id.
    #[must_use]
    pub fn person_ids(&self) -> BTreeMap<String, u64> {
        self.person_entries()
            .into_iter()
            .map(|(p, e)| (p, e.id))
            .collect()
    }

    /// Every entry of the person's tree that is not in the trash, by its
    /// path there: a present mount's folder (not home's) at the mount's
    /// path, every other entry at its own.
    fn person_entries(&self) -> Vec<(String, &Ent)> {
        let mut out = Vec::new();
        for e in self.state.entries.values().filter(|e| !e.trashed) {
            let Some(m) = self.mount_of(e) else { continue };
            if m.root == e.id {
                if !m.path.is_empty() {
                    out.push((m.path.clone(), e));
                }
                continue;
            }
            if let Some(p) = self.path_of(e.id) {
                out.push((p, e));
            }
        }
        out
    }

    /// Hearth as a recorder sees it now (`Picture`).
    #[must_use]
    pub fn picture(&self) -> Picture {
        Picture {
            tree: self.person_tree(),
            ids: self.person_ids(),
            kept: self.state.kept.clone(),
            mounts: self
                .state
                .mounts
                .iter()
                .filter(|m| m.present)
                .cloned()
                .collect(),
            epochs: self
                .state
                .storages
                .iter()
                .map(|(k, s)| (k.clone(), s.epoch.clone()))
                .collect(),
            time_us: self.time.now_us(),
        }
    }

    /// Every file at or below a path of the person's tree: its id, its
    /// path and its content.
    #[must_use]
    pub fn files_below(&self, path: &str) -> Vec<(String, String, Hash)> {
        let Some(top) = self.at_path(path) else {
            return Vec::new();
        };
        self.subtree(top)
            .into_iter()
            .filter_map(|id| {
                let e = &self.state.entries[&id];
                let p = self.path_of(id)?;
                (e.kind == Kind::File).then(|| (id.to_string(), p, Hash::of(&e.bytes)))
            })
            .collect()
    }

    /// The bytes of the file at a path.
    #[must_use]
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

    /// Restores the last backup as the restore playbook does: the
    /// database is put back and `hearth sync new-epoch` is run before the
    /// server answers again (6.8), so every storage has a new epoch and
    /// the id sequence has moved on. Returns false when there was no
    /// backup.
    pub fn restore(&mut self) -> bool {
        if !self.put_back() {
            return false;
        }
        self.new_epochs();
        true
    }

    /// The database is put back from the backup by hand, under a running
    /// server and without the command (R29; 6.8, "what the guard does not
    /// catch"). Until the guard finds it the server serves the old
    /// database as it is: every storage's head is the backup's and its
    /// epoch stays, so a cursor from after the backup is `ahead`; an
    /// entry made since is answered 404 with no marker; and the next
    /// entry made takes an id, and the next change a number, that the
    /// lost lineage may already have given out. Those are the answers
    /// "that cannot be true" of 6.6 rules 8 and 9 (R22, parts 3 and 4),
    /// the device's own net. The guard finds the restore at the server's
    /// next start (`restart`) or `GUARD_PERIOD_US` after the put-back at
    /// the latest, and then makes new epochs. Returns false when there
    /// was no backup.
    pub fn restore_by_hand(&mut self) -> bool {
        if !self.put_back() {
            return false;
        }
        self.put_back_us.get_or_insert(self.time.now_us());
        true
    }

    /// The state of the backup, whole: the database is what a restore
    /// brings back, the id sequence included.
    fn put_back(&mut self) -> bool {
        let Some(b) = self.backup.clone() else {
            return false;
        };
        self.epochs_before_restore = self
            .state
            .storages
            .iter()
            .map(|(k, s)| (k.clone(), s.epoch.clone()))
            .collect();
        self.state = b;
        true
    }

    /// The database is put back so that the guard never finds it (6.8's
    /// cases the guard cannot see): served as it is from now on, with its
    /// epochs and its id sequence. Returns false when there was no
    /// backup.
    pub fn restore_unseen(&mut self) -> bool {
        self.put_back()
    }

    /// `hearth sync new-epoch`, and the guard's G2: a new random epoch for
    /// every storage, and the id sequence moved on so that no id of a
    /// lineage a restore lost is given out again (1.4; 6.8; R22, part 1).
    /// The lineage values agree again.
    ///
    /// The contract moves the sequence on by 2^32 from the value the
    /// restore brought back. Restoring one backup twice would then move
    /// it to the same place twice, and the second lineage would be given
    /// the ids of the first (docs/sim-findings.md, C1). 1.4 is the
    /// promise a client relies on, so this server keeps it: it leaps from
    /// the highest id any lineage was given.
    fn new_epochs(&mut self) {
        for s in self.state.storages.values_mut() {
            s.epoch = format!("e_{:012x}", self.rng.draw() >> 16);
        }
        self.state.next_id = self.state.next_id.max(self.ids_given) + ID_LEAP;
        self.ids_given = self.state.next_id;
        self.put_back_us = None;
    }

    /// Takes the next entry id.
    pub(crate) fn new_id(&mut self) -> u64 {
        let id = self.state.next_id;
        if id < self.ids_given {
            self.ids_reused += 1;
        }
        self.state.next_id += 1;
        self.ids_given = self.ids_given.max(self.state.next_id);
        id
    }

    /// The world time (µs) at which the guard will have found a database
    /// put back by hand, if one is waiting to be found.
    #[must_use]
    pub fn guard_due_us(&self) -> Option<i64> {
        self.put_back_us.map(|t| t + GUARD_PERIOD_US)
    }

    /// A restart: finishing sessions go back to open with their chunks
    /// once the dead join's hold has run out (10.5); nothing answered is
    /// lost (F9); and the guard compares before the first answer (G1).
    pub fn restart(&mut self) {
        let now = self.time.now_us();
        for u in self.state.uploads.values_mut() {
            u.restart(now);
        }
        // Changelog (o): a mount on a taken name is moved off it.
        self.move_mounts_off_taken_names();
        if self.put_back_us.is_some() {
            self.new_epochs();
            self.restore_found = Some(self.picture());
        }
    }

    /// Hearth as it was when the guard found a database put back by hand
    /// (and renewed the epochs), if it did since the last call.
    pub fn take_restore_found(&mut self) -> Option<Picture> {
        self.restore_found.take()
    }

    /// Markers expire: every cursor older than now is expired by
    /// retention (sync-api.md 6.8).
    pub fn expire_cursors(&mut self) {
        for s in self.state.storages.values_mut() {
            s.floor = s.head;
            s.markers.clear();
            s.policies.clear();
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
                self.gone_for_good.push(Hash::of(&e.bytes));
            }
        }
    }

    /// Contents removed for good since the last call that are on Hearth
    /// nowhere now (not in another file, a version or the trash).
    pub fn take_gone_for_good(&mut self) -> Vec<Hash> {
        let still = self.all_hashes();
        let mut gone = std::mem::take(&mut self.gone_for_good);
        gone.retain(|h| !still.contains(h));
        gone.sort_unstable();
        gone.dedup();
        gone
    }

    // ----- refusals standing on paths ---------------------------------------

    /// Writes to a path are refused from now on (a lock, the scanner,
    /// quota).
    pub fn refuse_path(&mut self, path: &str, r: Refusal) {
        self.refused.insert(path.to_owned(), r.clone());
        self.refused_since.insert((path.to_owned(), r));
    }

    /// The folder at `path` is kept where it is from now on (changelog
    /// (v)). Returns whether a folder stood there.
    pub fn keep_path(&mut self, path: &str) -> bool {
        let Some(id) = self.at_path(path) else {
            return false;
        };
        if self.state.entries[&id].kind != Kind::Folder {
            return false;
        }
        self.kept.insert(id)
    }

    /// A refusal on a path is lifted. Returns whether one stood.
    pub fn unrefuse_path(&mut self, path: &str) -> bool {
        self.refused.remove(path).is_some()
    }

    /// Whether an "end-to-end required" policy refuses a plain folder at
    /// `path` (contract (p)): it stands, and the path is a name directly
    /// in home's root that no mount holds. The listing judge's reason for
    /// `refused` there.
    #[must_use]
    pub fn e2ee_refuses(&self, path: &str) -> bool {
        let (holder, name) = write::split_last(path);
        self.e2ee_required()
            && holder.is_empty()
            && !name.is_empty()
            && self
                .at_path("")
                .is_some_and(|root| self.mount_placed(root, name).is_none())
    }

    /// Whether one of these refusals stood, since the last settled point,
    /// on `path`, on a folder above it, or (a lock) below it.
    #[must_use]
    pub fn refusal_stood(&self, path: &str, kinds: &[Refusal]) -> bool {
        self.refused_since.iter().any(|(p, r)| {
            kinds.contains(r)
                && (path == p
                    || path.starts_with(&format!("{p}/"))
                    || (*r == Refusal::Locked && p.starts_with(&format!("{path}/"))))
        })
    }

    /// A settled point is passed: only the refusals standing now count as
    /// reasons from here on.
    pub fn settled(&mut self) {
        self.touched.clear();
        self.refused_since = self
            .refused
            .iter()
            .map(|(p, r)| (p.clone(), r.clone()))
            .collect();
    }

    // ----- mounts changing (section 4) ----------------------------------------

    /// The rights of the share holding `path` are taken back to reading
    /// only (5.2: rights are per mount; the tag changes). Returns false
    /// when the path is in no share: the home mount's rights are the
    /// person's own and nobody revokes them.
    pub fn revoke_rights(&mut self, path: &str) -> bool {
        let Some(id) = self
            .split_path(path)
            .filter(|(m, _)| m.kind == "share")
            .map(|(m, _)| m.id.clone())
        else {
            return false;
        };
        let Some(m) = self.state.mounts.iter_mut().find(|m| m.id == id) else {
            return false;
        };
        if m.perms == 1 {
            return false;
        }
        self.revoked.entry(id).or_insert(m.perms);
        m.perms = 1;
        true
    }

    /// The rights `revoke_rights` took from the share holding `path` are
    /// given back. Returns whether any were.
    pub fn restore_rights(&mut self, path: &str) -> bool {
        let Some(id) = self.split_path(path).map(|(m, _)| m.id.clone()) else {
            return false;
        };
        let Some(perms) = self.revoked.remove(&id) else {
            return false;
        };
        if let Some(m) = self.state.mounts.iter_mut().find(|m| m.id == id) {
            m.perms = perms;
        }
        true
    }

    /// A share's rights are set (the owner changed them): the tag changes.
    /// Returns false when no such share exists or nothing changes.
    pub fn set_share_perms(&mut self, path: &str, perms: u32) -> bool {
        let Some(m) = self
            .state
            .mounts
            .iter_mut()
            .find(|m| m.path == path && m.kind == "share")
        else {
            return false;
        };
        if m.perms == perms {
            return false;
        }
        m.perms = perms;
        true
    }

    /// The person moves or renames a share in their tree (section 4: its
    /// `path` changes, and the tag; no entry is renumbered). Returns
    /// false when it cannot be done: no such share, the new place taken
    /// or not directly in the home mount's root.
    pub fn move_share(&mut self, from: &str, to: &str) -> bool {
        if to.is_empty() || to.contains('/') || self.at_path(to).is_some() {
            return false;
        }
        if self.state.mounts.iter().any(|m| m.path == to) {
            return false;
        }
        let Some(m) = self
            .state
            .mounts
            .iter_mut()
            .find(|m| m.path == from && m.kind == "share")
        else {
            return false;
        };
        to.clone_into(&mut m.path);
        true
    }

    /// The mount named `name` (the scenario's name) is moved to `to` by
    /// the person (contract (o): "a mount's path, once placed, stays until
    /// the person moves it"); it keeps its id, storage, root and all it
    /// holds, and a client sees the change of its path in the mounts
    /// answer (its tag). Nothing changes, and false is returned, where
    /// `to` is taken (an entry of home or another mount there), its folder
    /// is missing, its name is one Hearth refuses, or the mount is not
    /// present. A mount's place is directly in home's root here (docs/
    /// sim.md, "Not simulated": mounts below a folder of home), so a `to`
    /// inside a folder is refused too.
    pub fn mount_move(&mut self, name: &str, to: &str) -> bool {
        let to: String = to.nfc().collect();
        let Some(i) = self
            .state
            .mounts
            .iter()
            .position(|m| m.name == name && m.present && !m.path.is_empty())
        else {
            return false;
        };
        let (holder, last) = write::split_last(&to);
        if !holder.is_empty() || write::name_refusal(last).is_some() {
            return false;
        }
        let Some(root) = self.at_path("") else {
            return false;
        };
        if self.name_holder(root, last).is_some() {
            return false;
        }
        self.state.mounts[i].path = to;
        true
    }

    /// Whether a present mount other than home sits at this path.
    #[must_use]
    pub fn is_mount_path(&self, path: &str) -> bool {
        self.state
            .mounts
            .iter()
            .any(|m| m.present && !m.path.is_empty() && m.path == path)
    }

    /// The person's effective encryption policy is set (contract (p))
    /// or lifted. When the value changes, the home storage's feed gets a
    /// `policy` item with the new value at its next number (changelog (q),
    /// 6.3); a change that leaves the value as it was makes none. Returns
    /// whether it changed.
    pub fn set_e2ee_required(&mut self, on: bool) -> bool {
        self.set_e2ee_policy(if on {
            E2eePolicy::Required
        } else {
            E2eePolicy::Off
        })
    }

    /// The person's effective encryption policy becomes `value` (6.3:
    /// `off`, `default` or `required`); as `set_e2ee_required`.
    pub fn set_e2ee_policy(&mut self, value: E2eePolicy) -> bool {
        if self.e2ee == value {
            return false;
        }
        self.e2ee = value.clone();
        let seq = self.next_seq(HOME_STORAGE);
        if let Some(s) = self.state.storages.get_mut(HOME_STORAGE) {
            s.policies.push((seq, value));
        }
        true
    }

    /// Whether the policy that stands is `required` (contract (p)): the
    /// one value that refuses a plain folder at the top of home.
    #[must_use]
    pub fn e2ee_required(&self) -> bool {
        self.e2ee == E2eePolicy::Required
    }

    /// Whether `path` is where a share sat that has left the person's
    /// tree (R6: what a device lists as `no_longer_shared` is that
    /// folder, not what is below it).
    ///
    /// The place stays a departed mount's until a mount that left from
    /// it is there again. Another mount placed there meanwhile ends
    /// nothing (quick 20883 on 0a9c495: the share "Team (2)" left, and
    /// the share "Team", arriving while the person had a folder "Team",
    /// was placed at "Team (2)"; the device's folder there is still the
    /// departed share's, which the arriving one waits behind).
    #[must_use]
    pub fn is_departed_mount_path(&self, path: &str) -> bool {
        let left = self.left_from.get(path);
        let back = self
            .state
            .mounts
            .iter()
            .any(|m| m.present && m.path == path && left.is_none_or(|ids| ids.contains(&m.id)));
        !back
            && (left.is_some()
                || self
                    .state
                    .mounts
                    .iter()
                    .any(|m| !m.present && !m.path.is_empty() && m.path == path))
    }

    /// The mounts (ids) a departed mount's place is one for
    /// (`is_departed_mount_path`): those that left from it, back
    /// elsewhere or not, and those not present whose place it is.
    #[must_use]
    pub fn departed_from(&self, path: &str) -> BTreeSet<&str> {
        let left = self.left_from.get(path).into_iter().flatten();
        let away = self
            .state
            .mounts
            .iter()
            .filter(|m| !m.present && !m.path.is_empty() && m.path == path)
            .map(|m| &m.id);
        left.chain(away).map(String::as_str).collect()
    }

    /// The rights bits of the present mount a path of the person's tree
    /// is in (the innermost), if any.
    #[must_use]
    pub fn perms_at(&self, path: &str) -> Option<u32> {
        self.split_path(path).map(|(m, _)| m.perms)
    }

    /// Whose quota a write at `path` counts against (section 4, `owner`;
    /// R35): the owner of the storage of the mount the path is in.
    #[must_use]
    pub fn owner_at(&self, path: &str) -> String {
        let storage = self
            .split_path(path)
            .map_or("home:1", |(m, _)| m.storage.as_str());
        owner_of(storage).0
    }

    /// The refusals standing now, by path: what a device that writes
    /// there is answered.
    #[must_use]
    pub fn refusals_standing(&self) -> Vec<(String, Refusal)> {
        self.refused
            .iter()
            .map(|(p, r)| (p.clone(), r.clone()))
            .collect()
    }

    /// Whether writing `adding` more bytes at `path` would be refused for
    /// the quota now (14.2), as the server's own check answers.
    #[must_use]
    pub fn quota_refuses(&self, path: &str, adding: u64) -> bool {
        let storage = self
            .split_path(path)
            .map_or("home:1", |(m, _)| m.storage.as_str());
        self.quota_check(storage, adding).is_err()
    }

    /// A share arrives or leaves (sync-api.md 4: the tag changes, no
    /// entries are announced). Returns false when no such share exists.
    /// An arriving share never takes a name an entry of the folder that
    /// holds it has (changelog (o)): it is placed under the first free
    /// numbered name, which it keeps until the person moves it.
    pub fn set_share_present(&mut self, path: &str, present: bool) -> bool {
        let Some(i) = self
            .state
            .mounts
            .iter()
            .position(|m| m.name == path && m.kind == "share")
        else {
            return false;
        };
        if self.state.mounts[i].present == present {
            return false;
        }
        if !present {
            // Where it left from: the device's folder there stays a
            // departed mount's, also once the mount is back at another
            // place (the lead's ruling Q3).
            let m = &self.state.mounts[i];
            self.left_from
                .entry(m.path.clone())
                .or_default()
                .insert(m.id.clone());
        }
        if present && let Some(free) = self.free_place(path) {
            self.state.mounts[i].path = free;
        }
        self.state.mounts[i].present = present;
        true
    }

    /// Where a mount may sit for `path` (changelog (o)): None when nothing
    /// of the folder that holds it has its name; else the first free
    /// numbered name there ("Team (2)", "Notes (3).txt").
    fn free_place(&self, path: &str) -> Option<String> {
        let (holder, name) = write::split_last(path);
        let folder = self.at_path(holder)?;
        self.name_holder(folder, name)?;
        let (stem, ext) = write::stem_and_ext(name);
        // A folder holds far fewer names than this, so a free one is met.
        (2u32..=u32::MAX)
            .map(|k| format!("{stem} ({k}){ext}"))
            .find(|n| self.name_holder(folder, n).is_none())
            .map(|n| {
                if holder.is_empty() {
                    n
                } else {
                    format!("{holder}/{n}")
                }
            })
    }

    /// A mount found sitting on the name of an entry of the folder that
    /// holds it (data made before changelog (o)) is moved to the next free
    /// numbered name, which a client sees as any change of a mount's path.
    /// Hearth does it at its start. Returns the moves, (from, to).
    pub fn move_mounts_off_taken_names(&mut self) -> Vec<(String, String)> {
        let mut moved = Vec::new();
        for i in 0..self.state.mounts.len() {
            let m = &self.state.mounts[i];
            if !m.present || m.path.is_empty() {
                continue;
            }
            let (holder, name) = write::split_last(&m.path);
            let taken = self
                .at_path(holder)
                .is_some_and(|f| self.child_named(f, name).is_some());
            if !taken {
                continue;
            }
            let from = m.path.clone();
            if let Some(to) = self.free_place(&from) {
                self.state.mounts[i].path.clone_from(&to);
                moved.push((from, to));
            }
        }
        moved
    }

    /// The operator's way to make data from before changelog (o): a
    /// folder in the folder that holds a mount, under the mount's own name,
    /// made as a person's mkdir through a door that did not yet refuse it.
    /// False when no present mount sits at `path` or the folder is there.
    pub fn legacy_name(&mut self, path: &str) -> bool {
        if !self.is_mount_path(path) {
            return false;
        }
        let (holder, name) = write::split_last(path);
        let Some(pid) = self.at_path(holder) else {
            return false;
        };
        if self.child_named(pid, name).is_some() {
            return false;
        }
        let p = self.state.entries[&pid].clone();
        let now = self.time.now_us();
        self.commit_create(&p, name, Kind::Folder, Vec::new(), now, false);
        true
    }

    /// The instance is replaced by a new one (rebuilt, not restored) that
    /// holds the same files under the same ids.
    pub fn new_instance(&mut self) {
        self.instance = format!("inst-{:016x}", self.rng.draw());
        // A rebuilt server knows nothing of which devices sent epochs.
        self.epoch_senders.clear();
    }

    /// The instance is replaced by a new, empty one: the same person and
    /// mounts, no file in any of them, new ids and new epochs. The case
    /// I6 is about: a device full of files meets a server that has none.
    pub fn new_empty_instance(&mut self) {
        self.instance = format!("inst-{:016x}", self.rng.draw());
        self.epoch_senders.clear();
        let roots: Vec<u64> = self.state.mounts.iter().map(|m| m.root).collect();
        let now = self.time.now_us();
        let mut next = self.state.next_id;
        let mut entries = BTreeMap::new();
        for m in &mut self.state.mounts {
            let mut root = self.state.entries[&m.root].clone();
            root.id = next;
            root.seq = 1;
            root.mtime_us = now;
            m.root = next;
            entries.insert(next, root);
            next += 1;
        }
        debug_assert_eq!(roots.len(), entries.len());
        self.state.entries = entries;
        self.state.next_id = next;
        self.ids_given = self.ids_given.max(next);
        self.state.versions.clear();
        // A rebuilt instance has kept nothing of the old one's entries.
        self.state.kept.clear();
        self.state.uploads.clear();
        for s in self.state.storages.values_mut() {
            s.epoch = format!("e_{:012x}", self.rng.draw() >> 16);
            s.head = 1;
            s.markers.clear();
            s.floor = 0;
            s.policies.clear();
        }
        self.backup = None;
        self.put_back_us = None;
    }
}

impl Hearth {
    // ----- a storage that is down (section 4; R31) -----------------------------

    /// The storage of the share at `path` (`""` is home) goes down or
    /// comes back. The mount stays in the list and the tag does not
    /// change. Returns false when there is no such mount or nothing
    /// changes.
    pub fn set_storage_down(&mut self, path: &str, down: bool) -> bool {
        let Some(storage) = self
            .state
            .mounts
            .iter()
            .find(|m| m.path == path)
            .map(|m| m.storage.clone())
        else {
            return false;
        };
        if down {
            self.down.insert(storage)
        } else {
            self.down.remove(&storage)
        }
    }

    /// Every storage answers again.
    pub fn all_storages_up(&mut self) {
        self.down.clear();
    }

    /// The id of the mount whose storage is down and which this request
    /// needs: reading and writing contents need the storage (section 4);
    /// the feed, listings, names and places are the database's and are
    /// answered.
    fn storage_down_for(&self, req: &Request) -> Option<String> {
        if self.down.is_empty() {
            return None;
        }
        let of_entry = |id: &RemoteId| self.live(id).map(|e| e.storage.clone());
        let of_session = |id: &str| match &self.session_start(id)?.target {
            hearth_sync_core::remote::UploadTarget::Create { parent, .. } => of_entry(parent),
            hearth_sync_core::remote::UploadTarget::Replace { file, .. } => of_entry(file),
        };
        let storages: Vec<Option<String>> = match req {
            Request::Read { id, .. }
            | Request::Replace { id, .. }
            | Request::Manifest { id, .. } => vec![of_entry(id)],
            Request::CreateFile { parent, .. } => vec![of_entry(parent)],
            Request::Copy { id, parent, .. } => vec![of_entry(id), of_entry(parent)],
            Request::UploadStart(s) => match &s.target {
                hearth_sync_core::remote::UploadTarget::Create { parent, .. } => {
                    vec![of_entry(parent)]
                }
                hearth_sync_core::remote::UploadTarget::Replace { file, .. } => {
                    vec![of_entry(file)]
                }
            },
            Request::BlocksStart(s, _) => match &s.target {
                hearth_sync_core::remote::UploadTarget::Create { parent, .. } => {
                    vec![of_entry(parent)]
                }
                hearth_sync_core::remote::UploadTarget::Replace { file, .. } => {
                    vec![of_entry(file)]
                }
            },
            Request::UploadChunk { id, .. }
            | Request::UploadFinish(id)
            | Request::BlocksChunk { id, .. }
            | Request::BlocksFinish(id) => vec![of_session(id)],
            _ => Vec::new(),
        };
        storages
            .into_iter()
            .flatten()
            .find(|s| self.down.contains(s))
            .and_then(|s| {
                self.state
                    .mounts
                    .iter()
                    .find(|m| m.storage == s && m.present)
                    .map(|m| m.id.clone())
            })
    }

    /// Whether the storage an upload session writes to is down.
    pub(crate) fn session_storage_down(&self, id: &str) -> bool {
        self.storage_down_for(&Request::UploadFinish(id.to_owned()))
            .is_some()
    }

    // ----- the owner of a share acts on its top folder (R30) -------------------

    /// The owner of the share at `path` renames its top folder, or (with
    /// the same name) moves it elsewhere in their own tree. For the
    /// person the share was given to, the mount stays where it is under
    /// the name they see (section 4: `path`'s last part "may differ from
    /// the root entry's own name") and the tag does not change; the root
    /// entry takes a number, as any renamed or moved entry does (6.2),
    /// and is delivered with its new name and `list`. Returns false when
    /// there is no such share or the name is one Hearth refuses.
    pub fn owner_moves_top(&mut self, path: &str, name: &str) -> bool {
        let Some(m) = self
            .state
            .mounts
            .iter()
            .find(|m| m.path == path && m.kind == "share")
            .cloned()
        else {
            return false;
        };
        if name_refusal(name).is_some() {
            return false;
        }
        if !self.state.entries.contains_key(&m.root) {
            return false;
        }
        let seq = self.next_seq(&m.storage);
        self.mark(&m.storage, m.root, seq, GoneReason::Moved, true);
        let Some(root) = self.state.entries.get_mut(&m.root) else {
            return false;
        };
        name.clone_into(&mut root.name);
        root.seq = seq;
        root.placed_seq = Some(seq);
        true
    }
}

/// The `details` of a 503 that names the mount whose storage is down
/// (section 4, 14.1; R31).
fn unavailable_mount(mount: &str) -> Details {
    Details {
        mount: Some(MountId(mount.to_owned())),
        ..Details::default()
    }
}

/// Whose quota the writes of a storage count against, and that owner's
/// name for showing (section 4; R35): every storage here is a person's
/// own (`home:<n>`), so the key is that person's username. The first is
/// the person whose devices sync; each share is another person's.
pub(crate) fn owner_of(storage: &str) -> (String, String) {
    // An outside storage counts against itself: its key, and a name for
    // showing (4, `owner` and `ownerName`).
    if let Some(n) = storage.strip_prefix("ext:") {
        return (storage.to_owned(), format!("Storage {n}"));
    }
    let n = storage.strip_prefix("home:").unwrap_or(storage);
    if n == "1" {
        ("me".to_owned(), "Me".to_owned())
    } else {
        (format!("person{n}"), format!("Person {n}"))
    }
}

/// A 507 `quota` naming whose quota it is (14.2; R35).
pub(crate) fn over_quota(storage: &str) -> RemoteError {
    refuse(
        507,
        "quota",
        Details {
            owner: Some(owner_of(storage).0),
            ..Details::default()
        },
    )
}

/// The marker reason of a removal on a mount.
pub(crate) fn removal_reason(trash: bool) -> GoneReason {
    if trash {
        GoneReason::Trashed
    } else {
        GoneReason::Deleted
    }
}
