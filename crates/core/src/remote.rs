//! Hearth's sync API as the core sees it: the `Remote` trait, one method
//! per request of the contract (docs/sync-api.md, version 1, at the commit
//! `CONTRACT` pins).
//!
//! The HTTP implementation is `hearth-sync-remote`; the simulator's is a
//! simulated Hearth built from the contract alone. Both give the core the
//! same typed answers, so nothing here knows about headers or JSON.
//!
//! Why the write methods take condition types rather than options: every
//! write of the contract must carry a condition (8.1), and here a write
//! without one cannot be written down. `FileCondition` has no "none"
//! variant; a create always sends `If-None-Match: *`; a folder move always
//! sends its `ifSeq`; a folder delete always sends its cursor. I3 is
//! enforced by the compiler before any test runs.
//!
//! Why every write also takes an `Epochs` argument (contract 8.1, feature
//! `epoch-writes`, changelog (l)): an etag names a state of one entry but
//! not the past it was seen in, and after a restore from a backup the
//! server holds old etags again. The epochs the engine applied are the
//! device's view of whole storages, and the server refuses a write planned
//! in a past it no longer has. The engine passes them explicitly with each
//! write, so an implementation keeps no state of its own about them: it
//! sends what it is given, and nothing when it is given none.

use std::fmt;

use crate::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};

/// The answer to `GET /sync/hello` (sync-api.md 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// The instance's id; also every answer's `X-Hearth-Instance`.
    pub instance_id: String,
    /// The lowest contract version spoken.
    pub api_min: u32,
    /// The highest contract version spoken.
    pub api_max: u32,
    /// Named features beyond the bare version.
    pub features: Vec<String>,
    /// Sizes and times the client must keep to.
    pub limits: Limits,
}

impl Hello {
    /// Whether a named feature is offered.
    #[must_use]
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }
}

/// The server's limits (sync-api.md 2): the client has none of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Most entries a page may hold.
    pub page_max: u32,
    /// Longest wait in seconds.
    pub wait_max: u32,
    /// Largest body of one request in bytes.
    pub body_max: u64,
    /// Smallest chunk (but the last).
    pub chunk_min: u64,
    /// Largest chunk.
    pub chunk_max: u64,
    /// Most chunks in one session.
    pub chunks_max: u64,
    /// Seconds an idle upload session lives.
    pub upload_ttl: u64,
    /// Longest name in UTF-8 bytes.
    pub name_bytes_max: usize,
    /// Most hashes in one hash check.
    pub hashes_max: usize,
    /// Days removal markers are kept.
    pub gone_days: u32,
    /// Block transfer's limits (21.2): present only when hello lists the
    /// feature `blocks` with the chunker `cdc1` and limits above 0; else
    /// the feature is not used (every file goes whole).
    pub blocks: Option<BlocksLimits>,
    /// Batches' limits (22.1): present only when hello lists the feature
    /// `batch` with limits above 0; else every file has a request of its
    /// own.
    pub batch: Option<BatchLimits>,
}

/// The limits of a batch of small files (sync-api.md 22.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchLimits {
    /// `batchFilesMax`: the most files one batch carries.
    pub files_max: usize,
    /// `batchBytesMax`: the most bytes of file content in one batch,
    /// either way.
    pub bytes_max: u64,
}

/// Block transfer's limits (sync-api.md 21.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlocksLimits {
    /// `blocksMinFile`: smaller files go whole.
    pub min_file: u64,
    /// `blocksChunksMax`: the most chunks of a manifest.
    pub chunks_max: usize,
    /// `blocksSourcesMax`: the most other mounts a start may name.
    pub sources_max: usize,
}

impl BlocksLimits {
    /// The chunk crate's form of the limits a manifest is checked by.
    #[must_use]
    pub fn manifest_limits(&self) -> hearth_sync_chunk::manifest::Limits {
        hearth_sync_chunk::manifest::Limits {
            min_file: self.min_file,
            chunks_max: self.chunks_max,
        }
    }
}

/// One mount as `GET /sync/mounts` lists it (sync-api.md 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountInfo {
    /// The mount's id.
    pub id: MountId,
    /// `home`, `share`, ...
    pub kind: String,
    /// The storage key.
    pub storage: String,
    /// The storage's restore epoch.
    pub epoch: String,
    /// The root entry's id.
    pub root: RemoteId,
    /// `folder`, or `file` for a share of one file.
    pub root_type: String,
    /// Where it sits in the person's tree, `/`-separated, `""` for home.
    pub path: String,
    /// Rights bits.
    pub perms: u32,
    /// A key for whoever a write in this mount counts against: equal in
    /// two mounts exactly when their writes count against the same quota,
    /// and the same string as a 507's `details.owner`. Compared for
    /// equality only; never shown, never empty (R35).
    pub owner: String,
    /// For showing: a person's display name, or the team folder's,
    /// library's or storage's name. May change at any time; never compared
    /// (R35).
    pub owner_name: String,
    /// Deletes go to the trash.
    pub trash: bool,
    /// Replaced content becomes a version.
    pub versions: bool,
    /// `always` or `ask`.
    pub prompt: String,
}

/// The whole answer of `GET /sync/mounts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mounts {
    /// Changes whenever anything but quota changes.
    pub tag: String,
    /// Every mount.
    pub mounts: Vec<MountInfo>,
}

/// An entry (sync-api.md 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its id.
    pub id: RemoteId,
    /// Its folder; none for a mount's root.
    pub parent: Option<RemoteId>,
    /// NFC, exact case.
    pub name: String,
    /// File or folder; never changes for an id.
    pub kind: Kind,
    /// Bytes; none for folders.
    pub size: Option<u64>,
    /// Microseconds.
    pub mtime_us: i64,
    /// None for folders.
    pub etag: Option<Etag>,
    /// None for folders and not-yet-hashed files.
    pub hash: Option<Hash>,
    /// Execute bit.
    pub exec: bool,
    /// Narrower rights on this entry (version 1 always none).
    pub perms: Option<u32>,
    /// `crypt` on the top of an encrypted folder: none, `rest`, `e2ee`.
    pub crypt: Option<String>,
    /// Sequence number of the last change.
    pub seq: u64,
    /// `list: true` on a folder moved or restored into view (6.3).
    pub list: bool,
}

/// Why an entry left a mount's view (sync-api.md 6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoneReason {
    /// In Hearth's trash; may come back with the same id.
    Trashed,
    /// Removed for good.
    Deleted,
    /// Moved out of this mount's view; may be in another mount.
    Moved,
}

/// One change of the feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// An entry in its present state.
    Upsert(Entry),
    /// The person's effective encryption policy changed (changelog (q),
    /// feature `policy-events`): in the home mount's feed only; it carries
    /// no entry.
    Policy {
        /// Its number.
        seq: u64,
        /// The policy as it stands after the change.
        e2ee: E2eePolicy,
    },
    /// A removal marker.
    Gone {
        /// The entry's id.
        id: RemoteId,
        /// The marker's number.
        seq: u64,
        /// Why.
        reason: GoneReason,
    },
}

/// The person's effective encryption policy for the folders they make at
/// the top of their own files (sync-api.md 6.3, changelog (q)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum E2eePolicy {
    /// As they choose.
    Off,
    /// End to end unless they turn it off.
    Default,
    /// A plain folder there is refused 403 `e2ee_required`.
    Required,
    /// A value this version does not know.
    Unknown(String),
}

impl E2eePolicy {
    /// From the contract's word.
    #[must_use]
    pub fn parse(word: &str) -> E2eePolicy {
        match word {
            "off" => E2eePolicy::Off,
            "default" => E2eePolicy::Default,
            "required" => E2eePolicy::Required,
            other => E2eePolicy::Unknown(other.to_owned()),
        }
    }
}

/// The answer of `GET /sync/changes` (sync-api.md 6.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangesPage {
    /// The storage's epoch now.
    pub epoch: String,
    /// The changes, in ascending `seq`.
    pub changes: Vec<Change>,
    /// Where to continue.
    pub cursor: Cursor,
    /// More is waiting now.
    pub more: bool,
    /// The person's current mounts tag.
    pub mounts_tag: String,
}

/// The answer of `GET /sync/tree` (sync-api.md 6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreePage {
    /// The storage's epoch now.
    pub epoch: String,
    /// The bytes of everything below the root as the server last counted
    /// them (6.4 `rootSize`): advice for asking before a large folder,
    /// never a condition. Step 1 does not ask by size yet.
    pub root_size: Option<u64>,
    /// Entries in no promised order.
    pub entries: Vec<Entry>,
    /// The next page; none on the last.
    pub page: Option<String>,
    /// The cursor as it stood at the first page.
    pub cursor: Cursor,
    /// The person's current mounts tag.
    pub mounts_tag: String,
}

/// A lock in the way of a write (sync-api.md 6.5, 14.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// `webdav`, `office` or `checkout`.
    pub kind: String,
    /// Who holds it.
    pub by: String,
    /// Until when (microseconds), if known.
    pub until_us: Option<i64>,
}

/// The answer of `GET /sync/files/{id}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    /// The mount it is in for this person.
    pub mount: MountId,
    /// Its present state.
    pub entry: Entry,
    /// A lock on it.
    pub lock: Option<Lock>,
}

/// The answer of `POST /sync/wait` (sync-api.md 6.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitAnswer {
    /// Mounts that may have something new.
    pub changed: Vec<MountId>,
    /// The mounts tag differs from the one sent.
    pub mounts_changed: bool,
    /// The current tag.
    pub mounts_tag: String,
}

/// Bytes read from a file (sync-api.md 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadAnswer {
    /// The bytes of the range asked for (or of the whole file).
    pub bytes: Vec<u8>,
    /// The whole file's size (`X-Hearth-Size`).
    pub total: u64,
    /// The whole file's hash, if known.
    pub hash: Option<Hash>,
    /// The version the bytes are of (the answer's `ETag`). The request
    /// names one with `If-Match`, and Hearth answers 412 when it is not
    /// current; the engine still compares this with the etag it asked
    /// for, since for a file whose hash Hearth does not know the etag is
    /// the only mark of which content the bytes are (sync-api.md 7, R19).
    pub etag: Etag,
}

/// One range of a file to read (sync-api.md 7), alone or, when it is the
/// whole of a small file, as one file of a batch (22.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadAsk {
    /// The file.
    pub id: RemoteId,
    /// The version meant (`If-Match`).
    pub etag: Etag,
    /// The first byte asked for.
    pub offset: u64,
    /// How many bytes.
    pub len: u64,
    /// The range is the whole file as the feed announced it. Only such
    /// asks may share a request (22.3 reads whole files).
    pub whole: bool,
}

/// One file sent whole (sync-api.md 9.1, 9.2), in a request of its own
/// or as one file of a batch (22.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeUpload {
    /// A new file in its folder, or new content for a file on its
    /// condition.
    pub target: UploadTarget,
    /// The file's bytes.
    pub body: Vec<u8>,
    /// Their hash, as read from the disk.
    pub hash: Hash,
    /// The file's modification time on the device, microseconds.
    pub mtime_us: i64,
    /// The execute bit of a new file (a replace keeps the bit Hearth
    /// holds, 9.2).
    pub exec: bool,
}

/// The files of one request of `Remote::upload_many`, and the epochs it
/// carries (8.1: one `X-Hearth-Epoch` a request).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadRequest {
    /// The epochs of the storages these files' plans read.
    pub epochs: Epochs,
    /// The files, at least one.
    pub files: Vec<WholeUpload>,
}

/// One chunk of an upload session (sync-api.md 10.2) or of a block
/// upload (21.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkSend {
    /// The session.
    pub session: String,
    /// The chunk's number in a session (from 1), or its index in a block
    /// upload's manifest.
    pub index: u64,
    /// The chunk's bytes.
    pub body: Vec<u8>,
    /// Their hash.
    pub hash: Hash,
    /// The session is a block upload.
    pub blocks: bool,
}

/// The restore epochs a write carries in `X-Hearth-Epoch` (sync-api.md
/// 8.1, feature `epoch-writes`): those of the storages the write's plan
/// read, as the device last applied them (section 4's `epoch`, 6.8).
///
/// Kept sorted and without repeats, so the same plan always gives the same
/// header. Empty means "send no header": the server does not offer the
/// feature and this device has never sent it. An implementation sends a
/// non-empty value as one header line, the epochs separated by commas,
/// exactly as given; it never adds, drops or remembers one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Epochs(Vec<String>);

impl Epochs {
    /// No header: the write is sent as before the feature.
    #[must_use]
    pub fn none() -> Epochs {
        Epochs(Vec::new())
    }

    /// The epochs given, sorted, each once.
    pub fn of<I: IntoIterator<Item = String>>(epochs: I) -> Epochs {
        let mut v: Vec<String> = epochs.into_iter().collect();
        v.sort();
        v.dedup();
        Epochs(v)
    }

    /// Whether no header is sent.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The epochs, sorted.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// Whether one epoch is among them.
    #[must_use]
    pub fn contains(&self, epoch: &str) -> bool {
        self.0.iter().any(|e| e == epoch)
    }
}

/// The condition of a write to a file (sync-api.md 8.1). There is no way
/// to say "no condition".
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileCondition {
    /// `If-Match` / `ifMatch`.
    IfMatch(Etag),
    /// `X-Hearth-If-Hash` / `ifHash`.
    IfHash(Hash),
}

/// The condition of a move (sync-api.md 9.5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MoveCondition {
    /// A file moves on its etag or hash.
    File(FileCondition),
    /// A folder moves on its own `seq`.
    Folder(u64),
}

/// The body of a move or rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRequest {
    /// The folder it should be in.
    pub parent: RemoteId,
    /// The name it should have.
    pub name: String,
    /// Its condition.
    pub condition: MoveCondition,
}

/// What an upload session writes to (sync-api.md 10.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadTarget {
    /// A new file; `ifNoneMatch: "*"` is always sent.
    Create {
        /// Its folder.
        parent: RemoteId,
        /// Its name.
        name: String,
    },
    /// New content for an existing file, on its condition.
    Replace {
        /// The file.
        file: RemoteId,
        /// Its condition.
        condition: FileCondition,
    },
}

/// The body of `POST /sync/uploads`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadStart {
    /// The session id, derived from the operation's id.
    pub id: String,
    /// What it writes.
    pub target: UploadTarget,
    /// The whole size.
    pub size: u64,
    /// The whole file's hash.
    pub hash: Hash,
    /// The chunk size.
    pub chunk_size: u64,
    /// Modification time, microseconds.
    pub mtime_us: i64,
    /// The execute bit.
    pub exec: bool,
}

/// A session's state (sync-api.md 10.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadState {
    /// Accepting chunks.
    Open,
    /// A finish is running.
    Finishing,
    /// Done; the entry it made.
    Finished(Entry),
}

/// A session as `start` and `status` describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadSession {
    /// The session id.
    pub id: String,
    /// Its state.
    pub state: UploadState,
    /// The numbers of the chunks stored, ascending.
    pub chunks: Vec<u64>,
}

/// The body of `POST /sync/blocks/uploads` (sync-api.md 21.5): a
/// session like 10.1's, with the manifest in place of the size, hash and
/// chunk size. No `sources`: only the target's mount is looked in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlocksStart {
    /// The session id (one namespace with 10.1's).
    pub id: String,
    /// What it writes.
    pub target: UploadTarget,
    /// The file's manifest, cut by this device.
    pub manifest: hearth_sync_chunk::manifest::Manifest,
    /// Modification time, microseconds.
    pub mtime_us: i64,
    /// The execute bit.
    pub exec: bool,
}

/// A block session as its start and status describe it (21.5, 21.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlocksSession {
    /// The session id.
    pub id: String,
    /// Its state.
    pub state: UploadState,
    /// The indexes (from 0, ascending) of the chunks still wanted.
    pub need: Vec<u64>,
}

/// The answer of `GET /sync/files/{id}/manifest` (21.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestAnswer {
    /// 200: the manifest as sent, not yet checked (the engine checks it
    /// against its limits and the feed's entry, 21.8 step 0).
    Ready {
        /// The id answered for.
        id: RemoteId,
        /// The version answered for.
        etag: Etag,
        /// The manifest.
        manifest: hearth_sync_chunk::manifest::ManifestParts,
    },
    /// 202: not cut yet.
    Computing,
}

/// The answer of a finish (sync-api.md 10.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinishAnswer {
    /// 200 or 201 with the entry.
    Done(Entry),
    /// 202: still joining; ask again after this many seconds.
    Finishing(u64),
}

/// One answer line of the hash check (sync-api.md 12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HaveHash {
    /// The hash.
    pub hash: Hash,
    /// A file in the mount that has it now.
    pub id: RemoteId,
    /// Its size.
    pub size: u64,
}

/// The stable error codes of sync-api.md 14, as the client acts on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    /// 400 `bad_request`.
    BadRequest,
    /// 400 `sync_api_required` or `sync_api_unsupported`.
    SyncApi,
    /// 400 `device_required`.
    DeviceRequired,
    /// 401 `unauthorized`.
    Unauthorized,
    /// 401 `device_revoked`.
    DeviceRevoked,
    /// 403 `forbidden`.
    Forbidden,
    /// 403 `client_refused`.
    ClientRefused,
    /// 403 `account_disabled`.
    AccountDisabled,
    /// 403 `no_permission`.
    NoPermission,
    /// 403 `mount_root`.
    MountRoot,
    /// 403 `kept_folder` (changelog (v)): a folder Hearth keeps where it is
    /// (Notes' default folder and the folders holding it). Its delete,
    /// move or rename is refused for good; the device brings it back.
    KeptFolder,
    /// 403 `e2ee_required` (changelog (p)): an organisation's policy
    /// requires new folders directly in the person's home root to be end
    /// to end encrypted, and this one would be plain. Retrying does not
    /// help until the policy changes.
    E2eeRequired,
    /// 404 `not_found`.
    NotFound,
    /// 404 `upload_gone`.
    UploadGone,
    /// 409 `exists`.
    Exists,
    /// 409 `is_folder`.
    IsFolder,
    /// 409 `not_folder`.
    NotFolder,
    /// 409 `into_itself`.
    IntoItself,
    /// 409 `cross_storage`.
    CrossStorage,
    /// 409 `hash_unknown`.
    HashUnknown,
    /// 409 `crypt_boundary` or `crypt_counter`.
    Crypt,
    /// 409 `upload_mismatch`.
    UploadMismatch,
    /// 409 `upload_incomplete`.
    UploadIncomplete,
    /// 409 `upload_finished`.
    UploadFinished,
    /// 410 `cursor_expired` (also 400 `cursor_invalid`, which the client
    /// treats as expiry with reason `invalid`).
    CursorExpired,
    /// 400 `page_invalid`.
    PageInvalid,
    /// 411 `length_required`.
    LengthRequired,
    /// 412 `precondition`.
    Precondition,
    /// 412 `epoch` (8.1, changelog (l)): a storage the write touches is no
    /// longer in the epoch the device named. Hearth was restored since the
    /// plan; nothing changed. The client resyncs as after 410 `epoch`.
    Epoch,
    /// 413 `too_large`.
    TooLarge,
    /// 416 `range`.
    Range,
    /// 422 `invalid`.
    Invalid,
    /// 422 `name_refused`.
    NameRefused,
    /// 422 `hash_mismatch`.
    HashMismatch,
    /// 422 `chunk_range` or `chunk_size`.
    Chunk,
    /// 409 `blocks_unsupported` (21.5, 21.8): the file goes whole.
    BlocksUnsupported,
    /// 422 `manifest_invalid` (21.5): the file goes whole.
    ManifestInvalid,
    /// 409 `blocks_missing` (21.7): `details.missing` names the chunks
    /// to send before the finish is asked again.
    BlocksMissing,
    /// 422 `infected`.
    Infected,
    /// 423 `locked`.
    Locked,
    /// 428 `precondition_required`.
    PreconditionRequired,
    /// 429 `throttled`.
    Throttled,
    /// 500 `error` (and 502, 504 from a proxy).
    ServerError,
    /// 503 `maintenance`, `draining`, `unavailable`.
    Unavailable,
    /// 503 `scan_unavailable`: the virus scanner is down, so Hearth takes
    /// no upload (14.2: downloads go on). Not a server that is away: the
    /// upload is listed and tried again by the slow timer (R46).
    ScanUnavailable,
    /// 507 `quota`.
    Quota,
    /// A code this version does not know, with its status (1.8: acted on
    /// by status class, never as success).
    Unknown(String),
}

impl ErrorCode {
    /// From the contract's word.
    #[must_use]
    pub fn parse(code: &str, status: u16) -> ErrorCode {
        match code {
            "bad_request" => ErrorCode::BadRequest,
            "sync_api_required" | "sync_api_unsupported" => ErrorCode::SyncApi,
            "device_required" => ErrorCode::DeviceRequired,
            "unauthorized" => ErrorCode::Unauthorized,
            "device_revoked" => ErrorCode::DeviceRevoked,
            "forbidden" => ErrorCode::Forbidden,
            "client_refused" => ErrorCode::ClientRefused,
            "account_disabled" => ErrorCode::AccountDisabled,
            "no_permission" => ErrorCode::NoPermission,
            "mount_root" => ErrorCode::MountRoot,
            "kept_folder" => ErrorCode::KeptFolder,
            "e2ee_required" => ErrorCode::E2eeRequired,
            "not_found" => ErrorCode::NotFound,
            "upload_gone" => ErrorCode::UploadGone,
            "exists" => ErrorCode::Exists,
            "is_folder" => ErrorCode::IsFolder,
            "not_folder" => ErrorCode::NotFolder,
            "into_itself" => ErrorCode::IntoItself,
            "cross_storage" => ErrorCode::CrossStorage,
            "hash_unknown" => ErrorCode::HashUnknown,
            "crypt_boundary" | "crypt_counter" => ErrorCode::Crypt,
            "upload_mismatch" => ErrorCode::UploadMismatch,
            "upload_incomplete" => ErrorCode::UploadIncomplete,
            "upload_finished" => ErrorCode::UploadFinished,
            "cursor_expired" | "cursor_invalid" => ErrorCode::CursorExpired,
            "page_invalid" => ErrorCode::PageInvalid,
            "length_required" => ErrorCode::LengthRequired,
            "precondition" => ErrorCode::Precondition,
            "epoch" => ErrorCode::Epoch,
            "too_large" => ErrorCode::TooLarge,
            "range" => ErrorCode::Range,
            "invalid" => ErrorCode::Invalid,
            "name_refused" => ErrorCode::NameRefused,
            "hash_mismatch" => ErrorCode::HashMismatch,
            "chunk_range" | "chunk_size" => ErrorCode::Chunk,
            "blocks_unsupported" => ErrorCode::BlocksUnsupported,
            "manifest_invalid" => ErrorCode::ManifestInvalid,
            "blocks_missing" => ErrorCode::BlocksMissing,
            "infected" => ErrorCode::Infected,
            "locked" => ErrorCode::Locked,
            "precondition_required" => ErrorCode::PreconditionRequired,
            "throttled" => ErrorCode::Throttled,
            "error" => ErrorCode::ServerError,
            "maintenance" | "draining" | "unavailable" => ErrorCode::Unavailable,
            "scan_unavailable" => ErrorCode::ScanUnavailable,
            "quota" => ErrorCode::Quota,
            _ if status == 502 || status == 504 => ErrorCode::ServerError,
            other => ErrorCode::Unknown(other.to_owned()),
        }
    }
}

/// The facts a refusal carries (sync-api.md 14, `details`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    /// The entry as it is now (412, 409 `exists`, `hash_unknown`...).
    pub entry: Option<Entry>,
    /// Which condition failed (412).
    pub failed: Option<String>,
    /// `cursor_expired`'s reason, or `name_refused`'s.
    pub reason: Option<String>,
    /// The lock in the way (423).
    pub lock: Option<Lock>,
    /// Missing chunk numbers (409 `upload_incomplete`), or the chunk
    /// indexes a block finish still needs (409 `blocks_missing`'s
    /// `need`, 21.7).
    pub missing: Vec<u64>,
    /// The mount whose storage is down (503 `unavailable` naming one,
    /// section 4 and 14.1): that mount's transfers are held back together;
    /// it is never read as the mount having left (R31).
    pub mount: Option<MountId>,
    /// Whose quota a 507 `quota` counts against: the same key as a
    /// mount's `owner` (14.2, R35).
    pub owner: Option<String>,
    /// The condition a 428 `precondition_required` found missing (14.2):
    /// `"epoch"` when a device that has sent `X-Hearth-Epoch` left it out
    /// (8.1). The engine decides on this field, never on the message.
    pub condition: Option<String>,
}

/// A refusal from Hearth (sync-api.md 1.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    /// The HTTP status.
    pub status: u16,
    /// The code the client acts on.
    pub code: ErrorCode,
    /// One sentence for a person.
    pub message: String,
    /// Machine-readable facts.
    pub details: Details,
    /// `Retry-After` in seconds, where given.
    pub retry_after_s: Option<u64>,
}

/// What can go wrong with a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteError {
    /// No answer, or a cut one: the request may or may not have happened
    /// (sync-api.md 14.5). Treated as a lost answer: repeat or ask.
    Lost(String),
    /// No connection to Hearth was made, so the request never left the
    /// device: nothing of it happened. Tried again like a lost answer.
    NotSent(String),
    /// Hearth answered with a refusal (boxed: it carries an entry, and
    /// errors travel through every request's result).
    Api(Box<ApiError>),
    /// An answer carried another `X-Hearth-Instance` than the one the
    /// engine connected to (1.9): stop and ask, before trusting anything.
    InstanceChanged(String),
}

impl RemoteError {
    /// The refusal's code, when Hearth answered.
    #[must_use]
    pub fn code(&self) -> Option<&ErrorCode> {
        match self {
            RemoteError::Api(e) => Some(&e.code),
            _ => None,
        }
    }

    /// The present entry a refusal carried.
    #[must_use]
    pub fn entry(&self) -> Option<&Entry> {
        match self {
            RemoteError::Api(e) => e.details.entry.as_ref(),
            _ => None,
        }
    }
}

impl fmt::Display for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RemoteError::Lost(s) => write!(f, "no answer: {s}"),
            RemoteError::NotSent(s) => write!(f, "no connection: {s}"),
            RemoteError::Api(e) => write!(f, "{} {:?}: {}", e.status, e.code, e.message),
            RemoteError::InstanceChanged(id) => write!(f, "another Hearth instance: {id}"),
        }
    }
}

impl std::error::Error for RemoteError {}

/// Shorthand for request results.
pub type RemoteResult<T> = Result<T, RemoteError>;

/// Hearth's sync API. Implementations must compare `X-Hearth-Instance` on
/// every answer with the id of the latest `hello` and answer
/// `RemoteError::InstanceChanged` before giving any body (1.9); must send
/// `X-Hearth-Sync-Api: 1` on every request but `hello`; and must never
/// retry a write on their own (the engine decides, from 8.5).
///
/// Every write that changes a mount takes `epochs` last (8.1): an
/// implementation sends `X-Hearth-Epoch` with exactly those when they are
/// not empty, and no such header when they are. The engine decides when to
/// send them (hello's `epoch-writes`, and for good once it has sent them).
pub trait Remote {
    /// `GET /sync/hello`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as
    /// section 2 and section 14 of the contract list them.
    fn hello(&mut self) -> RemoteResult<Hello>;
    /// `GET /sync/mounts`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as
    /// section 4 and section 14 of the contract list them.
    fn mounts(&mut self) -> RemoteResult<Mounts>;
    /// `GET /sync/changes`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 6.3
    /// and section 14 of the contract list them.
    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage>;
    /// `GET /sync/tree`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 6.4
    /// and section 14 of the contract list them.
    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage>;
    /// `GET /sync/files/{id}`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 6.5
    /// and section 14 of the contract list them.
    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo>;
    /// `POST /sync/wait`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 6.7
    /// and section 14 of the contract list them.
    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        mounts_tag: &str,
        wait_s: u32,
    ) -> RemoteResult<WaitAnswer>;
    /// `POST /sync/ack` (6.7): how far this device has durably applied
    /// each mount named, as the cursors given. Advice for Hearth only
    /// (dropping markers early, "last synced"); answered 204.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 6.7
    /// and section 14 of the contract list them.
    fn ack(&mut self, cursors: &[(MountId, Cursor)]) -> RemoteResult<()>;
    /// `GET /sync/files/{id}/content` with `If-Match` and one range
    /// (`offset`, `len`; the whole file when `len` covers it).
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as
    /// section 7 and section 14 of the contract list them.
    fn read(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer>;
    /// `PUT /sync/files?parent=&name=` with `If-None-Match: *`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.1
    /// and section 14 of the contract list them.
    // One argument per part of the contract's request (9.1); bundling them
    // into a struct would only rename them.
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
    ) -> RemoteResult<Entry>;
    /// `PUT /sync/files/{id}/content` on a condition.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.2
    /// and section 14 of the contract list them.
    fn replace_content(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        body: &[u8],
        hash: Hash,
        mtime_us: i64,
        epochs: &Epochs,
    ) -> RemoteResult<Entry>;
    /// `POST /sync/folders` (create only: its own condition).
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.4
    /// and section 14 of the contract list them.
    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry>;
    /// `POST /sync/files/{id}/move`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.5
    /// and section 14 of the contract list them.
    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry>;
    /// `POST /sync/files/{id}/copy` on the source's hash.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.6
    /// and section 14 of the contract list them.
    fn copy(
        &mut self,
        id: &RemoteId,
        parent: &RemoteId,
        name: &str,
        if_hash: Hash,
        epochs: &Epochs,
    ) -> RemoteResult<Entry>;
    /// `DELETE /sync/files/{id}` of a file, on its condition; answers the
    /// marker's reason.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.7
    /// and section 14 of the contract list them.
    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason>;
    /// `DELETE /sync/files/{id}` of a folder, on "unchanged since".
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 9.7
    /// and section 14 of the contract list them.
    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason>;
    /// `POST /sync/uploads`. The epochs are the session's for its life
    /// (10.1); a start repeated with the same body keeps those of the
    /// first.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 10.1
    /// and section 14 of the contract list them.
    fn upload_start(&mut self, start: &UploadStart, epochs: &Epochs)
    -> RemoteResult<UploadSession>;
    /// `PUT /sync/uploads/{id}/{n}` (no epochs: a chunk changes no mount).
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 10.2
    /// and section 14 of the contract list them.
    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()>;
    /// `GET /sync/uploads/{id}`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 10.3
    /// and section 14 of the contract list them.
    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession>;
    /// `POST /sync/uploads/{id}/finish`, judged against the start's epochs
    /// and these together (10.5).
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 10.5
    /// and section 14 of the contract list them.
    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer>;
    /// `DELETE /sync/uploads/{id}` (no epochs: an abort changes no mount).
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as 10.6
    /// and section 14 of the contract list them.
    fn upload_abort(&mut self, id: &str) -> RemoteResult<()>;
    /// `POST /sync/hashes/have`.
    ///
    /// # Errors
    ///
    /// `Lost` when no answer came, or a cut one (the request may have
    /// happened); `InstanceChanged` when the answer is from another Hearth
    /// than the one connected to (1.9); `Api` with Hearth's refusal, as
    /// section 12 and section 14 of the contract list them.
    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>>;
    /// `POST /sync/blocks/uploads` (21.5). Called only when hello offers
    /// `blocks` (`Limits::blocks`).
    ///
    /// # Errors
    ///
    /// As `upload_start`, and 409 `blocks_unsupported`, 422
    /// `manifest_invalid` (21.5).
    fn blocks_start(&mut self, start: &BlocksStart, epochs: &Epochs)
    -> RemoteResult<BlocksSession>;
    /// `PUT /sync/blocks/uploads/{id}/chunks/{index}` (21.7).
    ///
    /// # Errors
    ///
    /// As `upload_chunk`.
    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()>;
    /// `GET /sync/blocks/uploads/{id}` (21.7).
    ///
    /// # Errors
    ///
    /// As `upload_status`.
    fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession>;
    /// `POST /sync/blocks/uploads/{id}/finish` (21.7).
    ///
    /// # Errors
    ///
    /// As `upload_finish`, and 409 `blocks_missing`, 422 `hash_mismatch`.
    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer>;
    /// `DELETE /sync/blocks/uploads/{id}` (21.7).
    ///
    /// # Errors
    ///
    /// As `upload_abort`.
    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()>;
    /// `GET /sync/files/{id}/manifest` with `If-Match` (21.8).
    ///
    /// # Errors
    ///
    /// As `read`, and 409 `blocks_unsupported`.
    fn manifest(&mut self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer>;

    /// One whole file, by the request its target names: `create_file` or
    /// `replace_content`.
    ///
    /// # Errors
    ///
    /// As those two.
    fn upload_whole(&mut self, file: &WholeUpload, epochs: &Epochs) -> RemoteResult<Entry> {
        match &file.target {
            UploadTarget::Create { parent, name } => self.create_file(
                parent,
                name,
                &file.body,
                file.hash,
                file.mtime_us,
                file.exec,
                epochs,
            ),
            UploadTarget::Replace {
                file: id,
                condition,
            } => self.replace_content(id, condition, &file.body, file.hash, file.mtime_us, epochs),
        }
    }

    /// Whole files, several requests at once: each element of `requests`
    /// is one request, and up to `at_once` of them are under way together.
    /// A request of one file is `upload_whole`; a request of several is
    /// one batch (22.2), which the engine asks for only where hello lists
    /// `batch`, within its limits. Every file is its own write: its answer
    /// is the one it would have alone, an answer lost or refused says
    /// nothing of another file, and the files may reach Hearth in any
    /// order. The answers come in the order given, one for each file.
    ///
    /// This form sends every file alone, one after another, which is what
    /// a batch means file by file; an implementation with a network sends
    /// the requests as said.
    fn upload_many(
        &mut self,
        requests: &[UploadRequest],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<Entry>>> {
        let _ = at_once;
        requests
            .iter()
            .map(|r| {
                r.files
                    .iter()
                    .map(|f| self.upload_whole(f, &r.epochs))
                    .collect()
            })
            .collect()
    }

    /// Ranges of files, several requests at once, as `upload_many`: a
    /// request of one ask is `read`; a request of several (whole files
    /// only, where hello lists `batch`) is one batch read (22.3). Each
    /// answer is the one the range would have alone.
    ///
    /// This form reads every range alone, one after another.
    fn read_many(
        &mut self,
        requests: &[Vec<ReadAsk>],
        at_once: usize,
    ) -> Vec<Vec<RemoteResult<ReadAnswer>>> {
        let _ = at_once;
        requests
            .iter()
            .map(|r| {
                r.iter()
                    .map(|a| self.read(&a.id, &a.etag, a.offset, a.len))
                    .collect()
            })
            .collect()
    }

    /// Chunks of different sessions, each in its own request
    /// (`upload_chunk`, `blocks_chunk`), up to `at_once` under way
    /// together. The answers come in the order given.
    ///
    /// This form sends them one after another.
    fn send_chunks(&mut self, chunks: &[ChunkSend], at_once: usize) -> Vec<RemoteResult<()>> {
        let _ = at_once;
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
}
