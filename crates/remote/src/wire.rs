//! The contract's JSON shapes and their reading into the core's types.
//!
//! Invariants:
//!
//! - Nothing from an answer reaches the core unchecked: an id, etag,
//!   cursor or hash that is not in the contract's written form
//!   (sync-api.md 1.4, 1.5, 1.7) makes the whole answer unreadable
//!   (`WireError`), never a value that is passed on. So everything this
//!   crate later puts into a header or an address came through these
//!   checks and cannot break out of its place.
//! - Fields the contract does not name are ignored (0.3: "clients must
//!   ignore fields they do not know"); a field it names with another type
//!   is an unreadable answer.
//! - Nothing here decides anything about sync: the shapes are turned into
//!   the core's types one for one.

use std::collections::BTreeMap;
use std::fmt;

use hearth_sync_core::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use hearth_sync_core::remote::{
    Change, ChangesPage, Details, Entry, EntryInfo, FinishAnswer, GoneReason, HaveHash, Hello,
    Limits, Lock, MountInfo, Mounts, TreePage, UploadSession, UploadState, WaitAnswer,
};
use serde::Deserialize;

/// Why an answer's body could not be read as the contract's shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WireError(pub(crate) String);

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Shorthand for reading results.
pub(crate) type WireResult<T> = Result<T, WireError>;

fn bad<T>(what: &str, value: &str) -> WireResult<T> {
    // The value is cut: an unreadable answer may be of any size.
    let shown: String = value.chars().take(80).collect();
    Err(WireError(format!("{what}: {shown:?}")))
}

/// Reads a JSON body as one of the shapes below.
pub(crate) fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> WireResult<T> {
    serde_json::from_slice(body).map_err(|e| WireError(format!("not the contract's shape: {e}")))
}

// ----- the checked forms (1.4, 1.5, 1.7) -----

/// An entry id from an answer: 1 to 64 characters of `[A-Za-z0-9_-]`
/// (1.4).
pub(crate) fn remote_id(s: &str) -> WireResult<RemoteId> {
    let ok = (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    if ok {
        Ok(RemoteId(s.to_owned()))
    } else {
        bad("not an entry id", s)
    }
}

/// A mount id from an answer. The contract fixes no alphabet for it
/// (`home`, `share:17`), only that it is opaque; it is sent back in
/// queries (percent-encoded) and JSON, so visible ASCII is all that is
/// asked of it.
pub(crate) fn mount_id(s: &str) -> WireResult<MountId> {
    if token_text(s, 128) {
        Ok(MountId(s.to_owned()))
    } else {
        bad("not a mount id", s)
    }
}

/// An etag from an answer: 1 to 64 characters of `[A-Za-z0-9._-]` (1.7).
pub(crate) fn etag(s: &str) -> WireResult<Etag> {
    let ok = (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if ok {
        Ok(Etag(s.to_owned()))
    } else {
        bad("not an etag", s)
    }
}

/// Whether a string may stand in a header value or a query as it is:
/// visible ASCII without spaces, 1 to `max` characters.
pub(crate) fn token_text(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic())
}

/// A feed cursor from an answer: opaque, at most 512 characters (6.3).
pub(crate) fn cursor(s: &str) -> WireResult<Cursor> {
    if token_text(s, 512) {
        Ok(Cursor(s.to_owned()))
    } else {
        bad("not a cursor", s)
    }
}

/// A hash from an answer, in the contract's written form (1.5).
pub(crate) fn hash(s: &str) -> WireResult<Hash> {
    Hash::parse(s).or_else(|_| bad("not a hash", s))
}

// ----- entries (5) -----

/// An entry as the contract writes it.
#[derive(Debug, Deserialize)]
pub(crate) struct WEntry {
    id: String,
    parent: Option<String>,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    size: Option<u64>,
    mtime: i64,
    etag: Option<String>,
    hash: Option<String>,
    exec: bool,
    perms: Option<u32>,
    crypt: Option<WCrypt>,
    seq: u64,
    #[serde(default)]
    list: bool,
}

/// The mark on the top of an encrypted folder (15).
#[derive(Debug, Deserialize)]
struct WCrypt {
    mode: String,
}

impl WEntry {
    /// The core's entry, every field checked.
    pub(crate) fn read(self) -> WireResult<Entry> {
        let kind = match self.kind.as_str() {
            "file" => Kind::File,
            "folder" => Kind::Folder,
            other => return bad("not an entry type", other),
        };
        // A file always has a size and an etag; a folder never (5, 5.1).
        // An entry that says otherwise is not one the engine may act on.
        match kind {
            Kind::File if self.size.is_none() || self.etag.is_none() => {
                return bad("a file without size or etag", &self.id);
            }
            Kind::Folder if self.etag.is_some() || self.hash.is_some() => {
                return bad("a folder with an etag or a hash", &self.id);
            }
            _ => {}
        }
        if self.name.is_empty() && self.parent.is_some() {
            return bad("an entry without a name", &self.id);
        }
        Ok(Entry {
            id: remote_id(&self.id)?,
            parent: self.parent.as_deref().map(remote_id).transpose()?,
            name: self.name,
            kind,
            size: self.size,
            mtime_us: self.mtime,
            etag: self.etag.as_deref().map(etag).transpose()?,
            hash: self.hash.as_deref().map(hash).transpose()?,
            exec: self.exec,
            perms: self.perms,
            crypt: self.crypt.map(|c| c.mode),
            seq: self.seq,
            list: self.list,
        })
    }
}

/// `{"entry": {...}}`: the answer of every write (9).
#[derive(Debug, Deserialize)]
pub(crate) struct WEntryAnswer {
    entry: WEntry,
}

impl WEntryAnswer {
    /// The entry.
    pub(crate) fn read(self) -> WireResult<Entry> {
        self.entry.read()
    }
}

// ----- hello (2) -----

/// `GET /sync/hello`.
#[derive(Debug, Deserialize)]
pub(crate) struct WHello {
    #[serde(rename = "instanceId")]
    instance_id: String,
    api: WApi,
    features: Vec<String>,
    limits: WLimits,
}

#[derive(Debug, Deserialize)]
struct WApi {
    min: u32,
    max: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WLimits {
    page_max: u32,
    wait_max: u32,
    body_max: u64,
    chunk_min: u64,
    chunk_max: u64,
    chunks_max: u64,
    upload_ttl: u64,
    name_bytes_max: usize,
    hashes_max: usize,
    gone_days: u32,
    /// How often the token is rotated (3.4). A server that does not name
    /// it asks for no rotation.
    token_rotate_days: Option<u32>,
}

/// What hello says: the core's part, and the one limit this crate keeps
/// for itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HelloRead {
    pub(crate) hello: Hello,
    pub(crate) token_rotate_days: Option<u32>,
}

impl WHello {
    /// The core's hello and the rotation period.
    pub(crate) fn read(self) -> WireResult<HelloRead> {
        if !token_text(&self.instance_id, 128) {
            return bad("not an instance id", &self.instance_id);
        }
        let l = self.limits;
        Ok(HelloRead {
            hello: Hello {
                instance_id: self.instance_id,
                api_min: self.api.min,
                api_max: self.api.max,
                features: self.features,
                limits: Limits {
                    page_max: l.page_max,
                    wait_max: l.wait_max,
                    body_max: l.body_max,
                    chunk_min: l.chunk_min,
                    chunk_max: l.chunk_max,
                    chunks_max: l.chunks_max,
                    upload_ttl: l.upload_ttl,
                    name_bytes_max: l.name_bytes_max,
                    hashes_max: l.hashes_max,
                    gone_days: l.gone_days,
                },
            },
            token_rotate_days: l.token_rotate_days,
        })
    }
}

// ----- mounts (4) -----

/// `GET /sync/mounts`.
#[derive(Debug, Deserialize)]
pub(crate) struct WMounts {
    #[serde(rename = "mountsTag")]
    mounts_tag: String,
    mounts: Vec<WMount>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WMount {
    id: String,
    kind: String,
    storage: String,
    epoch: String,
    root: String,
    root_type: String,
    path: String,
    perms: u32,
    /// The quota key (R35): required, never invented here.
    owner: String,
    owner_name: String,
    trash: bool,
    versions: bool,
    prompt: String,
}

/// A mounts tag: opaque, sent back in a JSON body only, but kept to a
/// sane size.
fn tag(s: &str) -> WireResult<String> {
    if s.len() <= 512 {
        Ok(s.to_owned())
    } else {
        bad("not a mounts tag", s)
    }
}

impl WMounts {
    /// The core's mounts list.
    pub(crate) fn read(self) -> WireResult<Mounts> {
        let mut mounts = Vec::with_capacity(self.mounts.len());
        for m in self.mounts {
            if !matches!(m.root_type.as_str(), "folder" | "file") {
                return bad("not a root type", &m.root_type);
            }
            if !matches!(m.prompt.as_str(), "always" | "ask") {
                return bad("not a prompt", &m.prompt);
            }
            if m.owner.is_empty() {
                return bad("a mount without an owner", &m.id);
            }
            mounts.push(MountInfo {
                id: mount_id(&m.id)?,
                kind: m.kind,
                storage: m.storage,
                epoch: m.epoch,
                root: remote_id(&m.root)?,
                root_type: m.root_type,
                path: m.path,
                perms: m.perms,
                owner: m.owner,
                owner_name: m.owner_name,
                trash: m.trash,
                versions: m.versions,
                prompt: m.prompt,
            });
        }
        Ok(Mounts {
            tag: tag(&self.mounts_tag)?,
            mounts,
        })
    }
}

// ----- the feed (6) -----

/// `GET /sync/changes`.
#[derive(Debug, Deserialize)]
pub(crate) struct WChanges {
    epoch: String,
    changes: Vec<WChange>,
    cursor: String,
    more: bool,
    #[serde(rename = "mountsTag")]
    mounts_tag: String,
}

/// One change: exactly one of the two keys.
#[derive(Debug, Deserialize)]
struct WChange {
    upsert: Option<WEntry>,
    gone: Option<WGone>,
}

/// A removal marker (6.3), also the answer of a delete (9.7).
#[derive(Debug, Deserialize)]
pub(crate) struct WGone {
    id: String,
    seq: u64,
    reason: String,
}

impl WGone {
    /// The marker's id, number and reason.
    pub(crate) fn read(self) -> WireResult<(RemoteId, u64, GoneReason)> {
        let reason = match self.reason.as_str() {
            "trashed" => GoneReason::Trashed,
            "deleted" => GoneReason::Deleted,
            "moved" => GoneReason::Moved,
            other => return bad("not a marker's reason", other),
        };
        Ok((remote_id(&self.id)?, self.seq, reason))
    }
}

/// `{"gone": {...}}`: the answer of a delete.
#[derive(Debug, Deserialize)]
pub(crate) struct WGoneAnswer {
    gone: WGone,
}

impl WGoneAnswer {
    /// The reason of the marker the delete made.
    pub(crate) fn read(self) -> WireResult<GoneReason> {
        self.gone.read().map(|(_, _, reason)| reason)
    }
}

impl WChanges {
    /// The core's page of changes.
    pub(crate) fn read(self) -> WireResult<ChangesPage> {
        let mut changes = Vec::with_capacity(self.changes.len());
        for c in self.changes {
            changes.push(match (c.upsert, c.gone) {
                (Some(e), None) => Change::Upsert(e.read()?),
                (None, Some(g)) => {
                    let (id, seq, reason) = g.read()?;
                    Change::Gone { id, seq, reason }
                }
                // A change of a kind this version does not know cannot be
                // skipped: the cursor after it would claim it was applied.
                _ => return bad("a change that is neither upsert nor gone", ""),
            });
        }
        Ok(ChangesPage {
            epoch: self.epoch,
            changes,
            cursor: cursor(&self.cursor)?,
            more: self.more,
            mounts_tag: tag(&self.mounts_tag)?,
        })
    }
}

/// `GET /sync/tree`.
#[derive(Debug, Deserialize)]
pub(crate) struct WTree {
    epoch: String,
    #[serde(rename = "rootSize")]
    root_size: Option<u64>,
    entries: Vec<WEntry>,
    page: Option<String>,
    cursor: String,
    #[serde(rename = "mountsTag")]
    mounts_tag: String,
}

impl WTree {
    /// The core's page of a listing.
    pub(crate) fn read(self) -> WireResult<TreePage> {
        if let Some(p) = &self.page
            && !token_text(p, 1024)
        {
            return bad("not a page value", p);
        }
        Ok(TreePage {
            epoch: self.epoch,
            root_size: self.root_size,
            entries: self
                .entries
                .into_iter()
                .map(WEntry::read)
                .collect::<WireResult<_>>()?,
            page: self.page,
            cursor: cursor(&self.cursor)?,
            mounts_tag: tag(&self.mounts_tag)?,
        })
    }
}

/// A lock in the way (6.5, 14.2).
#[derive(Debug, Deserialize)]
pub(crate) struct WLock {
    kind: String,
    by: String,
    until: Option<i64>,
}

impl WLock {
    fn read(self) -> Lock {
        Lock {
            kind: self.kind,
            by: self.by,
            until_us: self.until,
        }
    }
}

/// `GET /sync/files/{id}`.
#[derive(Debug, Deserialize)]
pub(crate) struct WEntryInfo {
    mount: String,
    entry: WEntry,
    lock: Option<WLock>,
}

impl WEntryInfo {
    /// The core's entry with its mount and lock.
    pub(crate) fn read(self) -> WireResult<EntryInfo> {
        Ok(EntryInfo {
            mount: mount_id(&self.mount)?,
            entry: self.entry.read()?,
            lock: self.lock.map(WLock::read),
        })
    }
}

/// `POST /sync/wait`.
#[derive(Debug, Deserialize)]
pub(crate) struct WWait {
    changed: Vec<String>,
    #[serde(rename = "mountsChanged")]
    mounts_changed: bool,
    #[serde(rename = "mountsTag")]
    mounts_tag: String,
}

impl WWait {
    /// The core's wait answer.
    pub(crate) fn read(self) -> WireResult<WaitAnswer> {
        Ok(WaitAnswer {
            changed: self
                .changed
                .iter()
                .map(|m| mount_id(m))
                .collect::<WireResult<_>>()?,
            mounts_changed: self.mounts_changed,
            mounts_tag: tag(&self.mounts_tag)?,
        })
    }
}

// ----- upload sessions (10) -----

/// `{"upload": {...}}`, with the entry a finished session made beside it
/// or inside it (10.3 says only that the answer carries it).
#[derive(Debug, Deserialize)]
pub(crate) struct WUploadAnswer {
    upload: WUpload,
    entry: Option<WEntry>,
}

#[derive(Debug, Deserialize)]
struct WUpload {
    id: String,
    state: String,
    #[serde(default)]
    chunks: Vec<WChunkRef>,
    entry: Option<WEntry>,
}

/// A stored chunk: its number alone, or `{n, size, hash}` (10.3).
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum WChunkRef {
    Number(u64),
    Stored { n: u64 },
}

impl WUploadAnswer {
    /// The core's session.
    pub(crate) fn read(self) -> WireResult<UploadSession> {
        let u = self.upload;
        let state = match u.state.as_str() {
            "open" => UploadState::Open,
            "finishing" => UploadState::Finishing,
            "finished" => match u.entry.or(self.entry) {
                Some(e) => UploadState::Finished(e.read()?),
                None => return bad("a finished upload without its entry", &u.id),
            },
            other => return bad("not an upload state", other),
        };
        let mut chunks: Vec<u64> = u
            .chunks
            .into_iter()
            .map(|c| match c {
                WChunkRef::Number(n) | WChunkRef::Stored { n } => n,
            })
            .collect();
        chunks.sort_unstable();
        chunks.dedup();
        Ok(UploadSession {
            id: u.id,
            state,
            chunks,
        })
    }
}

/// The body of a finish's answer: the entry (200, 201) or the state (202).
#[derive(Debug, Deserialize)]
pub(crate) struct WFinish {
    entry: Option<WEntry>,
    state: Option<String>,
}

impl WFinish {
    /// The core's finish answer. `status` is the HTTP status and
    /// `retry_after_s` the 202's `Retry-After`.
    pub(crate) fn read(self, status: u16, retry_after_s: u64) -> WireResult<FinishAnswer> {
        match (status, self.entry, self.state.as_deref()) {
            (200 | 201, Some(e), _) => Ok(FinishAnswer::Done(e.read()?)),
            (202, None, Some("finishing")) => Ok(FinishAnswer::Finishing(retry_after_s)),
            _ => bad("not a finish answer for status", &status.to_string()),
        }
    }
}

// ----- the hash check (12) -----

/// `POST /sync/hashes/have`.
#[derive(Debug, Deserialize)]
pub(crate) struct WHave {
    have: Vec<WHaveOne>,
}

#[derive(Debug, Deserialize)]
struct WHaveOne {
    hash: String,
    id: String,
    size: u64,
}

impl WHave {
    /// The core's answer lines.
    pub(crate) fn read(self) -> WireResult<Vec<HaveHash>> {
        self.have
            .into_iter()
            .map(|h| {
                Ok(HaveHash {
                    hash: hash(&h.hash)?,
                    id: remote_id(&h.id)?,
                    size: h.size,
                })
            })
            .collect()
    }
}

// ----- refusals (1.8, 14) -----

/// The body of every answer with status 400 or above.
#[derive(Debug, Deserialize)]
pub(crate) struct WProblem {
    pub(crate) status: u16,
    pub(crate) code: String,
    #[serde(default)]
    pub(crate) message: String,
    #[serde(default)]
    details: Option<WDetails>,
}

#[derive(Debug, Default, Deserialize)]
struct WDetails {
    entry: Option<WEntry>,
    failed: Option<String>,
    reason: Option<String>,
    lock: Option<WLock>,
    #[serde(default)]
    missing: Vec<u64>,
    /// The mount whose storage is down (503 `unavailable`, R31).
    mount: Option<String>,
    /// Whose quota is full (507 `quota`, 14.2).
    owner: Option<String>,
}

impl WProblem {
    /// The facts the refusal carries, as the core takes them.
    pub(crate) fn details(self) -> WireResult<Details> {
        let d = self.details.unwrap_or_default();
        Ok(Details {
            entry: d.entry.map(WEntry::read).transpose()?,
            failed: d.failed,
            reason: d.reason,
            lock: d.lock.map(WLock::read),
            missing: d.missing,
            mount: d.mount.as_deref().map(mount_id).transpose()?,
            owner: d.owner,
        })
    }
}

// ----- the device (3) -----

/// `POST /sync/device/grants` (3.1).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WGrant {
    pub(crate) grant: String,
    /// Absent for a grant approved in the browser.
    pub(crate) code: Option<String>,
    pub(crate) verify_url: String,
    pub(crate) expires_in: u64,
    pub(crate) interval: u64,
}

/// A device as the server describes it (3.3, 3.6).
#[derive(Debug, Deserialize)]
pub(crate) struct WDevice {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) platform: String,
}

/// The person a token belongs to (3.3).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WUser {
    pub(crate) username: String,
    pub(crate) display_name: String,
}

/// The 200 of `POST /sync/device/token` (3.3).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WTokenAnswer {
    pub(crate) token: String,
    pub(crate) device: WDevice,
    pub(crate) user: WUser,
    pub(crate) instance_id: String,
}

/// `{"token": "hsd_..."}`: the answer of a rotation (3.4).
#[derive(Debug, Deserialize)]
pub(crate) struct WRotated {
    pub(crate) token: String,
}

/// `{"device": {...}}` (3.6).
#[derive(Debug, Deserialize)]
pub(crate) struct WDeviceAnswer {
    pub(crate) device: WDevice,
}

/// The cursors of a wait as the contract's object (6.7). A map with a
/// fixed order, so the same cursors always make the same body.
pub(crate) fn cursors_object(cursors: &[(MountId, Cursor)]) -> BTreeMap<&str, &str> {
    cursors
        .iter()
        .map(|(m, c)| (m.as_str(), c.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{"id":"812","parent":"77","name":"Budget.xlsx","type":"file",
        "size":48211,"mtime":1795615402123456,"etag":"5d0a1c3e9b7f2a44",
        "hash":"sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "exec":false,"perms":null,"crypt":null,"seq":4711,"later":"ignored"}"#;

    #[test]
    fn an_entry_of_the_contract_is_read_and_unknown_fields_ignored() {
        let e = parse::<WEntry>(FILE.as_bytes()).unwrap().read().unwrap();
        assert_eq!(e.id, RemoteId("812".into()));
        assert_eq!(e.parent, Some(RemoteId("77".into())));
        assert_eq!(e.kind, Kind::File);
        assert_eq!(e.size, Some(48211));
        assert_eq!(e.etag, Some(Etag("5d0a1c3e9b7f2a44".into())));
        assert_eq!(e.seq, 4711);
        assert!(!e.list);
    }

    #[test]
    fn an_etag_that_could_leave_its_header_is_refused() {
        let body = FILE.replace("5d0a1c3e9b7f2a44", "a\\\"\\r\\nX-Evil: 1");
        assert!(parse::<WEntry>(body.as_bytes()).unwrap().read().is_err());
    }

    #[test]
    fn a_hash_not_in_the_written_form_is_refused() {
        let body = FILE.replace("sha256:9f86", "sha256:9F86");
        assert!(parse::<WEntry>(body.as_bytes()).unwrap().read().is_err());
    }

    #[test]
    fn an_entry_of_another_type_is_refused() {
        let body = FILE.replace("\"file\"", "\"link\"");
        assert!(parse::<WEntry>(body.as_bytes()).unwrap().read().is_err());
    }

    #[test]
    fn a_file_without_an_etag_is_refused() {
        let body = FILE.replace("\"5d0a1c3e9b7f2a44\"", "null");
        assert!(parse::<WEntry>(body.as_bytes()).unwrap().read().is_err());
    }

    #[test]
    fn a_change_of_an_unknown_kind_makes_the_page_unreadable() {
        let body = br#"{"epoch":"e","changes":[{"renamed":{"id":"1"}}],"cursor":"c1.x",
            "more":false,"mountsTag":"m"}"#;
        assert!(parse::<WChanges>(body).unwrap().read().is_err());
    }

    #[test]
    fn stored_chunks_are_read_in_both_forms() {
        let body = br#"{"upload":{"id":"u_12345678","state":"open",
            "chunks":[{"n":2,"size":1,"hash":"sha256:x"},1]}}"#;
        let s = parse::<WUploadAnswer>(body).unwrap().read().unwrap();
        assert_eq!(s.chunks, vec![1, 2]);
        assert_eq!(s.state, UploadState::Open);
    }

    #[test]
    fn a_finish_is_read_by_its_status() {
        let done = format!(r#"{{"entry":{FILE}}}"#);
        let f = parse::<WFinish>(done.as_bytes()).unwrap();
        assert!(matches!(f.read(201, 0), Ok(FinishAnswer::Done(_))));
        let f = parse::<WFinish>(br#"{"state":"finishing"}"#).unwrap();
        assert_eq!(f.read(202, 7), Ok(FinishAnswer::Finishing(7)));
        let f = parse::<WFinish>(br#"{"state":"finishing"}"#).unwrap();
        assert!(f.read(200, 0).is_err());
    }
}
