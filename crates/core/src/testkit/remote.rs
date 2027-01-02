//! A small Hearth in memory, written from docs/sync-api.md alone, enough
//! for the core's own tests: a home mount and any number of further mounts
//! (shares, team folders), each on a storage with its own sequence
//! numbers; the feed with markers, listings, conditional writes, upload
//! sessions, the hash check, a trash and versions. The simulator's Hearth
//! (hearth-sync-sim) is the full one, with every fault.
//!
//! It also plays "another device": the `client_*` methods change files the
//! way the web app or a second computer would, through the same commit
//! step, so the engine meets them in the feed. The `backend_*` and
//! `dishonest_*` methods do what only a storage changed behind Hearth's
//! back, or a server whose past is not the device's, can do (sync-api.md
//! 6.6 rules 8 and 9, 6.10).
//!
//! What it keeps true (the contract's rules its tests of the engine rest
//! on): an id is never given out twice unless a test forces it; numbers
//! are per storage and never cross storages (6.2); an entry belongs to
//! the mount whose root is nearest above it; a marker's reason is the
//! truth about that removal (6.10); a page that is not the last also
//! carries the folders above its entries and what moved inside the mount
//! before its end, where their own number comes after it (6.3, changelog
//! (y) and (bb)); with `epoch-writes` (8.1, changelog
//! (l)) every write is judged on the device's epochs first, a write naming
//! no present epoch is 412 `epoch` and changes nothing, and once the
//! device has sent epochs a write without them is 428. The fake judges
//! epochs whether or not hello offers the feature, as a server built to
//! (l) does: a device that never sent them writes as before.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

use crate::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use crate::remote::{
    ApiError, BlocksSession, BlocksStart, Change, ChangesPage, Details, Entry, EntryInfo, Epochs,
    ErrorCode, FileCondition, FinishAnswer, GoneReason, HaveHash, Hello, Limits, ManifestAnswer,
    MountInfo, Mounts, MoveCondition, MoveRequest, ReadAnswer, Remote, RemoteError, RemoteResult,
    TreePage, UploadSession, UploadStart, UploadState, UploadTarget, WaitAnswer,
};

#[derive(Clone, Debug)]
struct FEntry {
    id: u64,
    parent: Option<u64>,
    name: String,
    kind: Kind,
    content: Vec<u8>,
    hash: Option<Hash>,
    etag: u64,
    seq: u64,
    mtime_us: i64,
    exec: bool,
}

#[derive(Clone, Debug)]
struct Session {
    start: UploadStart,
    /// The epochs the start carried: judged again at every finish (10.5).
    epochs: Epochs,
    chunks: BTreeMap<u64, Vec<u8>>,
    finished: Option<Entry>,
}

/// A block session (21.5): its start and the chunks received, by index.
#[derive(Clone, Debug)]
struct BlockSession {
    start: BlocksStart,
    epochs: Epochs,
    received: BTreeMap<u64, Vec<u8>>,
    finished: Option<Entry>,
}

/// A removal marker: its number, the entry, why, and the mount whose view
/// the entry left.
#[derive(Clone, Debug)]
struct Marker {
    seq: u64,
    id: u64,
    reason: GoneReason,
    mount: String,
}

/// One storage's feed state: its counter, its markers, and the moves
/// inside a mount (their markers are delivered when the entry is no
/// longer in the mount at reading time: 6.3, Q6).
#[derive(Clone, Debug, Default)]
struct Storage {
    seq: u64,
    markers: Vec<Marker>,
    moves: Vec<Marker>,
    oldest_kept: u64,
    /// The `policy` items (changelog (q)): number, policy and the mount
    /// whose feed carries it (home's; another only from
    /// `misplaced_policy`).
    policies: Vec<(u64, String, String)>,
}

/// One mount of the person as the fake Hearth keeps it. The first is the
/// home mount. Tests change the public fields to play a share whose
/// rights change, that leaves (`listed`), or whose storage is down.
// A mount's flags as the contract gives them (4).
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct FakeMount {
    /// The mount's id.
    pub id: String,
    /// `home`, `share`, `team`...
    pub kind: String,
    /// The storage key; numbers are per storage.
    pub storage: String,
    /// The root entry's id.
    pub root: u64,
    /// Where it sits in the person's tree; empty for home.
    pub path: String,
    /// Rights bits.
    pub perms: u32,
    /// The quota key (R35).
    pub owner: String,
    /// The name shown for the owner.
    pub owner_name: String,
    /// Deletes go to the trash.
    pub trash: bool,
    /// Replaced content is kept as a version.
    pub versions: bool,
    /// Whether the mounts answer lists it (false: the share was withdrawn).
    pub listed: bool,
    /// Its storage is down: reading and writing contents answer 503
    /// `unavailable` naming the mount (section 4, R31).
    pub down: bool,
    /// The mount's `prompt` in the mounts answer: `always`, or `ask` for an
    /// outside storage the person chooses to sync (section 4).
    pub prompt: String,
}

/// Something another client does to Hearth.
pub type WebAct = fn(&mut FakeRemote);

/// One injected fault for the next request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The request never arrives: no effect, no answer.
    LostBefore,
    /// The request takes effect, the answer is lost.
    LostAfter,
    /// Answered with this refusal instead of being done.
    Refuse(u16, String),
    /// The next request of this name (as in the log) is refused so; other
    /// requests pass until it comes.
    RefuseRequest(String, u16, String),
    /// As `RefuseRequest`, with the refusal's `details`.
    RefuseWith(String, u16, String, Box<Details>),
    /// The next request of this name takes effect and its answer is lost
    /// (as `LostAfter`); other requests pass until it comes. For a write
    /// whose answer is lost while the engine runs on, so that its retry
    /// comes before the feed has brought the write's echo.
    LoseAnswerTo(String),
    /// The next whole file sent, new or new content, or the next finish of
    /// an upload session, is received and not
    /// answered, and Hearth carries it out later (`FakeRemote::
    /// late_writes_done`): a server at work on a request does not stop when
    /// the one who asked is gone.
    DoneLater,
    /// No connection is made: the request never leaves the device.
    NotSent,
}

/// A whole file received and not carried out yet (`Fault::DoneLater`).
#[derive(Clone, Debug)]
enum LateWrite {
    Create(RemoteId, String, Vec<u8>, i64, bool, Epochs),
    Replace(RemoteId, FileCondition, Vec<u8>, i64, Epochs),
    Finish(String, Epochs),
}

/// The fake Hearth.
// Each flag is one independent way a test makes Hearth behave (a fault, an
// offer, a policy), set and read on its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug)]
pub struct FakeRemote {
    /// The instance id it answers with.
    pub instance: String,
    /// The restore epoch of the home mount's storage, and the root of every
    /// other storage's (`epoch_of`): a restore renews all at once (6.8).
    pub epoch: String,
    /// Storages restored alone (`new_storage_epoch`), with their epochs.
    storage_epochs: BTreeMap<String, String>,
    entries: BTreeMap<u64, FEntry>,
    /// Hearth's trash: what each trashed entry took with it, by its id.
    bin: BTreeMap<u64, Vec<FEntry>>,
    /// Folders a move or a restore ever put in their place: their upsert
    /// carries `list`, wherever the cursor stands (6.3, changelog (y)).
    placed: BTreeSet<u64>,
    storages: BTreeMap<String, Storage>,
    /// Every mount; the first is home.
    pub mounts: Vec<FakeMount>,
    next_id: u64,
    next_etag: u64,
    uploads: BTreeMap<String, Session>,
    /// The open block sessions (21.5); one namespace with `uploads`.
    block_uploads: BTreeMap<String, BlockSession>,
    /// Block uploads' chunks received, for tests of what block transfer
    /// saves (21).
    pub blocks_sent: u64,
    /// The versions Hearth keeps of each entry, by the entry's id, oldest
    /// first. They are the entry's: they go to the trash with it, come
    /// back with its restore, and leave with it when it is removed for
    /// good or the trash is emptied. So what Hearth holds is always what
    /// is there now, never what once was (I1's check depends on it).
    versions: BTreeMap<u64, Vec<Hash>>,
    /// Faults for the next requests, in order.
    pub faults: VecDeque<Fault>,
    /// What another client does just before the next request of this name
    /// is answered: a change no feed has told the device of.
    pub before: Option<(String, WebAct)>,
    /// Entries an administrator holds locked (`lock`, `lock_until`), with
    /// the lock's end Hearth names, if any (`details.lock.until`, in
    /// microseconds): every replace or move of one is refused 423
    /// `locked` while it lasts (the simulator's `admin refuse ... locked`).
    /// A removal on the web is not refused.
    pub locked: BTreeMap<u64, Option<i64>>,
    /// Folders Hearth keeps where they are (`keep`; changelog (v), Notes'
    /// default folder): every delete or move of one is refused 403
    /// `kept_folder`, whatever the rights; what is inside stays free.
    pub kept: BTreeSet<u64>,
    /// Every request, by name, in order (for quiescence checks).
    pub log: Vec<String>,
    /// How many pages of a whole mount were asked for (`tree` with no root).
    pub whole_mount_pages: usize,
    /// The cursors of every `/sync/ack` answered, in order (6.7).
    pub acks: Vec<Vec<(MountId, Cursor)>>,
    /// Entries every listing leaves out, standing for entries that
    /// changed while a listing was read: 6.4 lets a listing miss such an
    /// entry, since the feed from its cursor delivers it (F6).
    pub listing_skips: BTreeSet<u64>,
    /// Hearth as it was before changelog (bb): a page that ends between an
    /// entry's move inside the mount and its latest change says nothing of
    /// that entry, so a device can keep it at its old place for good.
    pub silent_on_moves_between_pages: bool,
    /// How many of the next reads return damaged bytes (a fault in the
    /// network or a proxy; I5 must keep them off the disk).
    pub corrupt_reads: u32,
    /// How many of the next reads are answered with the entry's bytes but
    /// a wrong description of them: another etag than the one asked for
    /// (a server or proxy that did not keep the `If-Match`), or, with
    /// `misreport_size`, another whole size (sync-api.md 7's
    /// `X-Hearth-Size`). The engine must place neither.
    pub misreported_reads: u32,
    /// Whether `misreported_reads` misstates the size rather than the
    /// etag.
    pub misreport_size: bool,
    /// The next this many bodies Hearth receives (a whole file or an
    /// upload's chunk) arrive with their first byte altered on the way.
    pub corrupt_writes: u32,
    /// The limits it announces.
    pub limits: Limits,
    /// An organisation's policy requires new folders in home's root to be
    /// end to end encrypted (changelog (p)): a plain folder made there is
    /// refused 403 `e2ee_required`.
    pub e2ee_required: bool,
    /// The mounts answer leaves the home mount out (a faulty server:
    /// section 4 says a client does not act on such an answer).
    pub omit_home: bool,
    /// Owners whose quota is used up: a write that counts against one is
    /// answered 507 `quota` with `details.owner` (14.2).
    pub quota_full: BTreeSet<String>,
    /// The next entry made takes this id instead of a new one (a server
    /// whose past is not the device's gives an id out twice: 6.6 rule 9).
    pub force_next_id: Option<u64>,
    /// How many of the next finishes answer 202 before the join is done
    /// (10.5: a slow join, or a finish whose predecessor died).
    pub slow_finishes: u32,
    /// The next abort of a session whose finish was answered 202 meets the
    /// join already making the file visible, and waits for it (10.6): the
    /// file lands before the abort answers.
    pub join_lands_on_abort: bool,
    /// Hello offers `epoch-writes` (8.1). On by default, as the server
    /// offers it.
    pub epoch_writes: bool,
    /// The device has sent `X-Hearth-Epoch` with a write: from then on a
    /// write without it is 428 (8.1). Hearth's record of the device, so it
    /// outlives the engine.
    epochs_sent: bool,
    /// Every write's name and the epochs it carried, in order.
    pub write_epochs: Vec<(String, Epochs)>,
    /// When set, every request is checked against the store's durability,
    /// as `FakeFs::durability`: Hearth's read of a download's entry is the
    /// one request allowed with a batch not yet durable.
    pub durability: Option<crate::memstore::DurabilityWitness>,
    /// What `Fault::DoneLater` left to do.
    late: Vec<LateWrite>,
    /// Every file made by a request: its folder, its name and its content.
    made: BTreeSet<(u64, String, Hash)>,
    /// How many late writes made a file a second time: the request was sent
    /// again, answered, and the file then left its place.
    pub made_twice: usize,
}

fn api(status: u16, code: &str, details: Details) -> RemoteError {
    RemoteError::Api(Box::new(ApiError {
        status,
        code: ErrorCode::parse(code, status),
        message: code.to_owned(),
        details,
        retry_after_s: None,
    }))
}

fn not_found() -> RemoteError {
    api(404, "not_found", Details::default())
}

impl Default for FakeRemote {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeRemote {
    /// An empty home folder.
    #[must_use]
    pub fn new() -> FakeRemote {
        let mut r = FakeRemote {
            instance: "instance-1".into(),
            epoch: "e1".into(),
            storage_epochs: BTreeMap::new(),
            entries: BTreeMap::new(),
            bin: BTreeMap::new(),
            placed: BTreeSet::new(),
            storages: BTreeMap::new(),
            mounts: Vec::new(),
            next_id: 100,
            next_etag: 1,
            uploads: BTreeMap::new(),
            block_uploads: BTreeMap::new(),
            blocks_sent: 0,
            versions: BTreeMap::new(),
            faults: VecDeque::new(),
            before: None,
            locked: BTreeMap::new(),
            kept: BTreeSet::new(),
            log: Vec::new(),
            whole_mount_pages: 0,
            acks: Vec::new(),
            listing_skips: BTreeSet::new(),
            silent_on_moves_between_pages: false,
            corrupt_reads: 0,
            misreported_reads: 0,
            misreport_size: false,
            corrupt_writes: 0,
            limits: Limits {
                page_max: 1000,
                wait_max: 55,
                body_max: 50 << 20,
                chunk_min: 1 << 10,
                chunk_max: 50 << 20,
                chunks_max: 10_000,
                upload_ttl: 86_400,
                name_bytes_max: 250,
                hashes_max: 1000,
                gone_days: 90,
                blocks: None,
                batch: None,
            },
            e2ee_required: false,
            omit_home: false,
            quota_full: BTreeSet::new(),
            force_next_id: None,
            slow_finishes: 0,
            join_lands_on_abort: false,
            epoch_writes: true,
            epochs_sent: false,
            write_epochs: Vec::new(),
            durability: None,
            late: Vec::new(),
            made: BTreeSet::new(),
            made_twice: 0,
        };
        r.add_mount("home", "home", "home:1", "", "Maintainer");
        r
    }

    /// Adds a mount with an empty root folder on a storage (made if new),
    /// at a path in the person's tree, with every right, a trash and
    /// versions. Returns its place in `mounts`.
    ///
    /// A mount that arrives never takes a name an entry or another mount
    /// holds in the folder it is placed in (contract (o), section 4): it is
    /// placed under the first free numbered name there instead ("Team
    /// (2)"), as Hearth does, so no test builds by this door a world Hearth
    /// cannot (review 2026-12-04, finding 3). A world from before (o), a
    /// mount sitting on a home entry's name, is built on purpose: by
    /// `legacy_home_folder`, or by setting the placed mount's `path`.
    pub fn add_mount(
        &mut self,
        id: &str,
        kind: &str,
        storage: &str,
        path: &str,
        owner: &str,
    ) -> usize {
        let path = self.arriving_path(path);
        let root = self.next_id;
        self.next_id += 1;
        let seq = self.bump(storage);
        self.entries.insert(
            root,
            FEntry {
                id: root,
                parent: None,
                name: id.to_owned(),
                kind: Kind::Folder,
                content: Vec::new(),
                hash: None,
                etag: 0,
                seq,
                mtime_us: 1,
                exec: false,
            },
        );
        self.mounts.push(FakeMount {
            id: id.to_owned(),
            kind: kind.to_owned(),
            storage: storage.to_owned(),
            root,
            path,
            perms: 31,
            owner: owner.to_owned(),
            owner_name: format!("{owner} (shown)"),
            trash: true,
            versions: true,
            listed: true,
            down: false,
            prompt: "always".into(),
        });
        self.mounts.len() - 1
    }

    /// Where a mount asked for at `path` is placed (contract (o), section
    /// 4): there, when nothing holds its name in the folder that holds it;
    /// otherwise under the first free numbered name in that folder. The
    /// home mount (the empty path) and a path whose folder Hearth does not
    /// have (nothing holds a name there) are placed as asked.
    fn arriving_path(&self, path: &str) -> String {
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let Some((last, dirs)) = parts.split_last() else {
            return path.to_owned();
        };
        let Some(parent) = self.locate(dirs) else {
            return path.to_owned();
        };
        if self.name_holder(parent, last).is_none() {
            return path.to_owned();
        }
        let mut placed: Vec<String> = dirs.iter().map(|d| (*d).to_owned()).collect();
        placed.push(self.first_free_numbered(parent, last));
        placed.join("/")
    }

    /// The first numbered name of `name` that nothing holds in the folder
    /// `parent`, neither an entry nor a mount: "Team (2)", then "Team (3)"
    /// (contract (o), section 4). A mount's root is a folder here, so the
    /// number follows the whole name.
    fn first_free_numbered(&self, parent: u64, name: &str) -> String {
        // Fewer holders than numbers tried: one of these is free.
        (2..=self.mounts.len() + self.entries.len() + 2)
            .map(|n| format!("{name} ({n})"))
            .find(|c| self.name_holder(parent, c).is_none())
            .unwrap_or_default()
    }

    /// Gives a mount another root entry (a new, empty folder) under the
    /// same id: for the client it is then another mount (section 4: the
    /// same mount only if `id`, `storage` and `root` are all the ones
    /// held). Only a server whose past is not the device's does this.
    pub fn dishonest_new_root(&mut self, id: &str) {
        let storage = self.mount_mut(id).storage.clone();
        let root = self.next_id;
        self.next_id += 1;
        let seq = self.bump(&storage);
        self.entries.insert(
            root,
            FEntry {
                id: root,
                parent: None,
                name: id.to_owned(),
                kind: Kind::Folder,
                content: Vec::new(),
                hash: None,
                etag: 0,
                seq,
                mtime_us: 1,
                exec: false,
            },
        );
        self.mount_mut(id).root = root;
    }

    /// The home mount, to change its rights.
    pub fn home_mut(&mut self) -> &mut FakeMount {
        &mut self.mounts[0]
    }

    /// A mount by id, to change it.
    ///
    /// # Panics
    ///
    /// When no mount has that id: the test that asks is wrong.
    pub fn mount_mut(&mut self, id: &str) -> &mut FakeMount {
        self.mounts
            .iter_mut()
            .find(|m| m.id == id)
            .expect("a mount of that id")
    }

    fn rid(id: u64) -> RemoteId {
        RemoteId(id.to_string())
    }

    fn parse_id(id: &RemoteId) -> Option<u64> {
        id.0.parse().ok()
    }

    fn alive(&self, id: u64) -> bool {
        self.entries.contains_key(&id)
    }

    /// The mount an entry is in: the one whose root is at the top of its
    /// parents (none for an entry whose top is no mount's root).
    fn mount_of(&self, id: u64) -> Option<usize> {
        let mut cur = id;
        for _ in 0..10_000 {
            match self.entries.get(&cur)?.parent {
                Some(p) => cur = p,
                None => return self.mounts.iter().position(|m| m.root == cur),
            }
        }
        None
    }

    /// The listed mount of that id, as a request names it.
    fn mount_named(&self, id: &MountId) -> RemoteResult<usize> {
        self.mounts
            .iter()
            .position(|m| m.id == id.as_str() && m.listed)
            .ok_or_else(not_found)
    }

    fn storage_of(&self, id: u64) -> String {
        self.mount_of(id)
            .map_or_default(|m| self.mounts[m].storage.clone())
    }

    fn head(&self, storage: &str) -> u64 {
        self.storages.get(storage).map_or(0, |s| s.seq)
    }

    fn perms_of(&self, id: u64) -> u32 {
        self.mount_of(id).map_or(0, |m| self.mounts[m].perms)
    }

    /// 503 `unavailable` naming the mount, when the storage of the mount
    /// that holds `id` is down (R31).
    fn check_up(&self, id: u64) -> RemoteResult<()> {
        match self.mount_of(id).map(|m| &self.mounts[m]) {
            Some(m) if m.down => Err(api(
                503,
                "unavailable",
                Details {
                    mount: Some(MountId(m.id.clone())),
                    ..Details::default()
                },
            )),
            _ => Ok(()),
        }
    }

    /// 507 `quota` with the owner's key, when a write into the mount that
    /// holds `id` counts against a full quota (R35).
    fn check_quota(&self, id: u64) -> RemoteResult<()> {
        match self.mount_of(id).map(|m| &self.mounts[m]) {
            Some(m) if self.quota_full.contains(&m.owner) => Err(api(
                507,
                "quota",
                Details {
                    owner: Some(m.owner.clone()),
                    ..Details::default()
                },
            )),
            _ => Ok(()),
        }
    }

    // A method, as the fake's other views of its entries are.
    #[allow(clippy::unused_self)]
    fn entry_of(&self, e: &FEntry) -> Entry {
        Entry {
            id: Self::rid(e.id),
            parent: e.parent.map(Self::rid),
            name: e.name.clone(),
            kind: e.kind,
            size: (e.kind == Kind::File).then_some(e.content.len() as u64),
            mtime_us: e.mtime_us,
            etag: (e.kind == Kind::File).then(|| Etag(format!("t{}", e.etag))),
            hash: e.hash,
            exec: e.exec,
            perms: None,
            crypt: None,
            seq: e.seq,
            list: false,
        }
    }

    /// An entry as an upsert of the feed gives it: with `list` on a folder
    /// a move or a restore ever put in its place (6.3).
    fn feed_entry_of(&self, e: &FEntry) -> Entry {
        Entry {
            list: self.placed.contains(&e.id),
            ..self.entry_of(e)
        }
    }

    fn details_entry(&self, id: u64) -> Details {
        Details {
            entry: self.entries.get(&id).map(|e| self.entry_of(e)),
            ..Details::default()
        }
    }

    fn bump(&mut self, storage: &str) -> u64 {
        let s = self.storages.entry(storage.to_owned()).or_default();
        s.seq += 1;
        s.seq
    }

    /// A body as it arrives: altered while `corrupt_writes` lasts.
    fn arrived(&mut self, body: &[u8]) -> Vec<u8> {
        let mut b = body.to_vec();
        if self.corrupt_writes > 0 {
            self.corrupt_writes -= 1;
            if let Some(x) = b.first_mut() {
                *x ^= 0x20;
            }
        }
        b
    }

    fn new_etag(&mut self) -> u64 {
        self.next_etag += 1;
        self.next_etag
    }

    /// What a page that is not the last carries on top of its own entries
    /// (6.3 and 6.4, changelog (y) and (bb)): every folder above an entry
    /// in `told`, and every entry in `moved` with the folders above it, all
    /// below `root`. A folder comes before what is in it. The caller leaves
    /// out what the page or an earlier one has told already.
    fn told_ahead(&self, root: u64, told: &[u64], moved: &[u64]) -> Vec<&FEntry> {
        let folders = told
            .iter()
            .filter(|i| **i != root)
            .filter_map(|i| self.entries.get(i)?.parent);
        let mut ids = BTreeSet::new();
        for start in folders.chain(moved.iter().copied()) {
            let mut cur = Some(start);
            while let Some(c) = cur
                && c != root
                && ids.insert(c)
            {
                cur = self.entries.get(&c).and_then(|e| e.parent);
            }
        }
        let mut out: Vec<&FEntry> = ids.iter().filter_map(|i| self.entries.get(i)).collect();
        out.sort_by_cached_key(|e| self.depth(e.id));
        out
    }

    /// How many folders are above an entry, itself counted.
    fn depth(&self, id: u64) -> usize {
        std::iter::successors(self.entries.get(&id), |e| {
            e.parent.and_then(|p| self.entries.get(&p))
        })
        .count()
    }

    /// Takes a write in without carrying it out, when `Fault::DoneLater` is
    /// next: the device hears nothing.
    fn kept_for_later(&mut self, write: impl FnOnce() -> LateWrite) -> RemoteResult<()> {
        if matches!(self.faults.front(), Some(Fault::DoneLater)) {
            self.faults.pop_front();
            self.late.push(write());
            return Err(RemoteError::Lost("no answer yet".into()));
        }
        Ok(())
    }

    /// Hearth carries out what `Fault::DoneLater` kept, each judged as it
    /// stands now. Nobody hears the answers. How many it did.
    pub fn late_writes_done(&mut self) -> usize {
        let faults = std::mem::take(&mut self.faults);
        // No request of the device's now: what its store holds is no matter.
        let durability = self.durability.take();
        let done = std::mem::take(&mut self.late)
            .into_iter()
            .filter(|write| match write {
                LateWrite::Create(p, n, body, mtime, exec, epochs) => {
                    let hash = Hash::of(body);
                    let before = Self::parse_id(p)
                        .is_some_and(|p| self.made.contains(&(p, n.clone(), hash)));
                    let made = self
                        .create_file(p, n, body, hash, *mtime, *exec, epochs)
                        .is_ok();
                    self.made_twice += usize::from(made && before);
                    made
                }
                LateWrite::Replace(id, condition, body, mtime, epochs) => self
                    .replace_content(id, condition, body, Hash::of(body), *mtime, epochs)
                    .is_ok(),
                LateWrite::Finish(id, epochs) => self.upload_finish(id, epochs).is_ok(),
            })
            .count();
        self.faults = faults;
        self.durability = durability;
        done
    }

    /// Whether Hearth has still to carry a write out.
    #[must_use]
    pub fn late_writes_wait(&self) -> bool {
        !self.late.is_empty()
    }

    /// Runs the fault queue for one request: Some(answer) to give instead.
    fn fault(&mut self, name: &str) -> Option<Result<(), RemoteError>> {
        self.log.push(name.to_owned());
        if let Some((_, act)) = self.before.take_if(|(n, _)| n == name) {
            act(self);
        }
        if let Some(
            Fault::RefuseRequest(target, _, _)
            | Fault::RefuseWith(target, _, _, _)
            | Fault::LoseAnswerTo(target),
        ) = self.faults.front()
            && target != name
        {
            return None;
        }
        // Kept by the write itself (`kept_for_later`).
        if matches!(self.faults.front(), Some(Fault::DoneLater)) {
            return None;
        }
        match self.faults.pop_front() {
            None => None,
            Some(Fault::RefuseRequest(_, status, code)) => {
                Some(Err(api(status, &code, Details::default())))
            }
            Some(Fault::RefuseWith(_, status, code, details)) => {
                Some(Err(api(status, &code, *details)))
            }
            Some(Fault::LostBefore | Fault::DoneLater) => {
                Some(Err(RemoteError::Lost("cut before".into())))
            }
            Some(Fault::NotSent) => Some(Err(RemoteError::NotSent("refused".into()))),
            Some(Fault::LostAfter | Fault::LoseAnswerTo(_)) => Some(Ok(())),
            Some(Fault::Refuse(status, code)) => Some(Err(api(status, &code, Details::default()))),
        }
    }

    /// The durability boundary (`durability`): a request named, on these
    /// entries (each given with the folders above it), writing at these
    /// places (a folder's entry and a name), `read` the entry when it may
    /// be a download's read, `changes` when it changes Hearth, `folder`
    /// when it moves or removes a folder.
    fn check_call(
        &self,
        name: &str,
        ids: &[&RemoteId],
        places: &[(&RemoteId, &str)],
        read: Option<&RemoteId>,
        changes: bool,
    ) {
        let Some(w) = &self.durability else {
            return;
        };
        let mut chain = Vec::new();
        let mut folder = false;
        for id in ids.iter().copied().chain(places.iter().map(|(p, _)| *p)) {
            // The folders above, as the device's pictures have them where
            // it has a picture of the entry (the engine's rule reads them
            // so), else as Hearth has them.
            let mut cur = Self::parse_id(id);
            while let Some(c) = cur {
                chain.push(Self::rid(c));
                cur = match w.pictured_parent(&Self::rid(c)) {
                    Some(p) => p.as_ref().and_then(Self::parse_id),
                    None => self.entries.get(&c).and_then(|e| e.parent),
                };
            }
        }
        if changes && matches!(name, "move" | "delete_folder") {
            folder = ids.iter().any(|id| {
                Self::parse_id(id)
                    .and_then(|i| self.entries.get(&i))
                    .is_some_and(|e| e.kind == Kind::Folder)
            });
        }
        let places: Vec<(RemoteId, String)> = places
            .iter()
            .map(|(p, n)| ((*p).clone(), (*n).to_owned()))
            .collect();
        let call = crate::memstore::HearthCall {
            ids: &chain,
            places: &places,
            read,
            changes,
            folder,
        };
        assert!(
            w.allows_hearth(&call),
            "Hearth's `{name}` was asked on {ids:?} {places:?} with a batch not yet durable \
             that it may depend on"
        );
    }

    /// The entries and place an upload session writes at.
    fn session_target(&self, id: &str) -> (Vec<RemoteId>, Vec<(RemoteId, String)>) {
        let target = self
            .uploads
            .get(id)
            .map(|x| &x.start.target)
            .or_else(|| self.block_uploads.get(id).map(|x| &x.start.target));
        match target {
            Some(UploadTarget::Create { parent, name }) => {
                (Vec::new(), vec![(parent.clone(), name.clone())])
            }
            Some(UploadTarget::Replace { file, .. }) => (vec![file.clone()], Vec::new()),
            None => (Vec::new(), Vec::new()),
        }
    }

    /// `check_call` for a request on an upload session.
    fn check_session_call(&self, name: &str, id: &str) {
        let (ids, places) = self.session_target(id);
        let ids: Vec<&RemoteId> = ids.iter().collect();
        let places: Vec<(&RemoteId, &str)> = places.iter().map(|(p, n)| (p, n.as_str())).collect();
        // A session the fake does not know names nothing: as `ack`, it
        // waits for everything.
        self.check_call(name, &ids, &places, None, true);
    }

    /// The present epoch of one storage (section 4's `epoch`). Each storage
    /// has its own, given to no other (6.8): the home mount's storage has
    /// `self.epoch`, any other `self.epoch` with its name, unless it was
    /// restored alone.
    fn epoch_of(&self, storage: &str) -> String {
        if let Some(e) = self.storage_epochs.get(storage) {
            return e.clone();
        }
        if self.mounts.first().is_some_and(|m| m.storage == storage) {
            self.epoch.clone()
        } else {
            format!("{}~{storage}", self.epoch)
        }
    }

    /// The present epoch of a mount's storage.
    fn mount_epoch(&self, mount: usize) -> String {
        self.epoch_of(&self.mounts[mount].storage)
    }

    /// Judges a write's epochs (8.1), first among its conditions: every
    /// epoch it names must be the present epoch of a storage (changelog
    /// (m): an epoch is given to no other storage, so one that is no
    /// storage's present epoch is a past one), else 412 `epoch`. Recorded
    /// in `write_epochs`, with " 412" or " 428" after the name when
    /// refused.
    fn judge_epochs(&mut self, name: &str, epochs: &Epochs) -> RemoteResult<()> {
        if epochs.is_empty() {
            if self.epochs_sent {
                self.write_epochs
                    .push((format!("{name} 428"), epochs.clone()));
                return Err(api(
                    428,
                    "precondition_required",
                    Details {
                        condition: Some("epoch".into()),
                        ..Details::default()
                    },
                ));
            }
            self.write_epochs.push((name.to_owned(), epochs.clone()));
            return Ok(());
        }
        self.epochs_sent = true;
        let present: BTreeSet<String> = self
            .mounts
            .iter()
            .map(|m| self.epoch_of(&m.storage))
            .collect();
        if !epochs.as_slice().iter().all(|e| present.contains(e)) {
            self.write_epochs
                .push((format!("{name} 412"), epochs.clone()));
            return Err(api(412, "epoch", Details::default()));
        }
        self.write_epochs.push((name.to_owned(), epochs.clone()));
        Ok(())
    }

    /// Wraps a request that changes state: faults before or after it.
    fn guarded<T>(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut Self) -> RemoteResult<T>,
    ) -> RemoteResult<T> {
        match self.fault(name) {
            None => f(self),
            Some(Err(e)) => Err(e),
            Some(Ok(())) => {
                let _ = f(self);
                Err(RemoteError::Lost("answer lost".into()))
            }
        }
    }

    fn child_named(&self, parent: u64, name: &str) -> Option<u64> {
        self.entries
            .values()
            .find(|e| e.parent == Some(parent) && e.name == name)
            .map(|e| e.id)
    }

    /// The root of the listed mount placed in folder `parent` under
    /// `name`, if any (contract (o), section 4: a mount's path is a name in
    /// the folder that holds it).
    fn mount_placed(&self, parent: u64, name: &str) -> Option<u64> {
        self.mounts.iter().find_map(|m| {
            let parts: Vec<&str> = m.path.split('/').filter(|p| !p.is_empty()).collect();
            let (last, dirs) = parts.split_last()?;
            (m.listed && *last == name && self.locate(dirs) == Some(parent)).then_some(m.root)
        })
    }

    /// What holds a name in a folder: an entry there, or a mount placed
    /// there (contract (o): files, folders and mounts share one namespace,
    /// compared byte for byte). A write onto it is 409 `exists` with the
    /// holder as `details.entry`, for a mount its root entry.
    fn name_holder(&self, parent: u64, name: &str) -> Option<u64> {
        self.child_named(parent, name)
            .or_else(|| self.mount_placed(parent, name))
    }

    /// The server's names, version 1 (sync-api.md 13), read from that
    /// section here and not from the engine's own reading of it
    /// (`names::remote_refusal`), so a fault in the engine's reading is not
    /// shared by its judge (review note 35). Names arrive as UTF-8 text;
    /// the limit is the one this fake announces. Each refusal carries the
    /// section's `details.reason`. (E2EE folders are not modelled.)
    fn check_name(&self, name: &str) -> RemoteResult<()> {
        let refused = |reason: &str| {
            Err(api(
                422,
                "name_refused",
                Details {
                    reason: Some(reason.to_owned()),
                    ..Details::default()
                },
            ))
        };
        if !unicode_normalization::is_nfc(name) {
            return refused("not_nfc");
        }
        if name.is_empty() {
            return refused("empty");
        }
        if name == "." || name == ".." {
            return refused("dot");
        }
        if name.len() > self.limits.name_bytes_max {
            return refused("too_long");
        }
        if name.contains(['/', '\\']) {
            return refused("separator");
        }
        if name.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
            return refused("control");
        }
        if name.chars().all(char::is_whitespace) {
            return refused("blank");
        }
        if [".htaccess", ".part"].contains(&name.to_lowercase().as_str()) {
            return refused("reserved");
        }
        Ok(())
    }

    fn check_folder(&self, id: u64) -> RemoteResult<()> {
        match self.entries.get(&id) {
            None => Err(not_found()),
            Some(e) if e.kind != Kind::Folder => Err(api(409, "not_folder", Details::default())),
            Some(_) => Ok(()),
        }
    }

    fn check_file_condition(&self, id: u64, c: &FileCondition) -> RemoteResult<()> {
        let e = self.entries.get(&id).ok_or_else(not_found)?;
        let (ok, failed) = match c {
            FileCondition::IfMatch(t) => (t.0 == format!("t{}", e.etag), "ifMatch"),
            FileCondition::IfHash(h) => match e.hash {
                Some(x) => (x == *h, "ifHash"),
                None => return Err(api(409, "hash_unknown", self.details_entry(id))),
            },
        };
        if ok {
            Ok(())
        } else {
            let mut d = self.details_entry(id);
            d.failed = Some(failed.into());
            Err(api(412, "precondition", d))
        }
    }

    fn create(
        &mut self,
        parent: u64,
        name: &str,
        kind: Kind,
        body: &[u8],
        mtime_us: i64,
        exec: bool,
    ) -> RemoteResult<Entry> {
        self.check_folder(parent)?;
        self.check_name(name)?;
        if let Some(o) = self.name_holder(parent, name) {
            return Err(api(409, "exists", self.details_entry(o)));
        }
        Ok(self.insert_entry(parent, name, kind, body, mtime_us, exec))
    }

    /// Puts a new entry into a folder, with no check: `create`'s last
    /// step, and the bulk writer's.
    fn insert_entry(
        &mut self,
        parent: u64,
        name: &str,
        kind: Kind,
        body: &[u8],
        mtime_us: i64,
        exec: bool,
    ) -> Entry {
        let id = if let Some(forced) = self.force_next_id.take() {
            forced
        } else {
            self.next_id += 1;
            self.next_id - 1
        };
        let storage = self.storage_of(parent);
        let seq = self.bump(&storage);
        let etag = self.new_etag();
        let e = FEntry {
            id,
            parent: Some(parent),
            name: name.to_owned(),
            kind,
            content: body.to_vec(),
            hash: (kind == Kind::File).then(|| Hash::of(body)),
            etag,
            seq,
            mtime_us,
            exec,
        };
        let out = self.entry_of(&e);
        self.entries.insert(id, e);
        out
    }

    fn set_content(&mut self, id: u64, body: &[u8], mtime_us: i64) -> Entry {
        let h = Hash::of(body);
        let same = self
            .entries
            .get(&id)
            .is_some_and(|e| e.hash == Some(h) && e.mtime_us == mtime_us);
        if !same {
            let storage = self.storage_of(id);
            let versions = self.mount_of(id).is_some_and(|m| self.mounts[m].versions);
            let seq = self.bump(&storage);
            let etag = self.new_etag();
            if let Some(e) = self.entries.get_mut(&id) {
                if let Some(old) = e.hash
                    && old != h
                    && versions
                {
                    self.versions.entry(id).or_default().push(old);
                }
                e.content = body.to_vec();
                e.hash = Some(h);
                e.seq = seq;
                e.etag = etag;
                e.mtime_us = mtime_us;
            }
        }
        self.entry_of(&self.entries[&id])
    }

    fn below(&self, id: u64) -> Vec<u64> {
        // One pass over the entries for every folder's children, then the
        // walk: a scan of all entries per folder made a listing of a
        // million files in 10,000 folders cost 10^10 steps a page.
        let mut kids: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for e in self.entries.values() {
            if let Some(p) = e.parent {
                kids.entry(p).or_default().push(e.id);
            }
        }
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            if let Some(k) = kids.get(&out[i]) {
                out.extend(k.iter().copied());
            }
            i += 1;
        }
        out
    }

    /// Removes an entry and everything below it, leaving one marker. With
    /// `to_trash` the contents are kept (Hearth's trash) and the reason is
    /// `trashed`; without, they are gone and the reason is `deleted`.
    fn remove(&mut self, id: u64, to_trash: bool) -> GoneReason {
        let Some(m) = self.mount_of(id) else {
            return GoneReason::Deleted;
        };
        let (storage, mount) = (self.mounts[m].storage.clone(), self.mounts[m].id.clone());
        let seq = self.bump(&storage);
        let mut taken = Vec::new();
        for x in self.below(id) {
            if let Some(e) = self.entries.remove(&x) {
                if !to_trash {
                    // Removed for good: its versions go with it.
                    self.versions.remove(&x);
                }
                taken.push(e);
            }
        }
        if to_trash {
            self.bin.insert(id, taken);
        }
        let reason = if to_trash {
            GoneReason::Trashed
        } else {
            GoneReason::Deleted
        };
        if let Some(s) = self.storages.get_mut(&storage) {
            s.markers.push(Marker {
                seq,
                id,
                reason,
                mount,
            });
        }
        reason
    }

    /// A delete through one of Hearth's own doors: to the trash where the
    /// mount has one.
    fn trash(&mut self, id: u64) -> GoneReason {
        let to_trash = self.mount_of(id).is_some_and(|m| self.mounts[m].trash);
        self.remove(id, to_trash)
    }

    /// The number a cursor of this mount stands at, or why it is no good
    /// (6.8).
    fn cursor_seq(&self, mount: usize, c: &Cursor) -> RemoteResult<u64> {
        let invalid = || api(400, "cursor_invalid", Details::default());
        let expired = |reason: &str| {
            api(
                410,
                "cursor_expired",
                Details {
                    reason: Some(reason.into()),
                    ..Details::default()
                },
            )
        };
        let mut parts = c.0.strip_prefix('c').ok_or_else(invalid)?.split('|');
        let (Some(epoch), Some(id), Some(seq), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid());
        };
        let seq: u64 = seq.parse().map_err(|_| invalid())?;
        let m = &self.mounts[mount];
        if id != m.id {
            return Err(invalid());
        }
        if epoch != self.epoch_of(&m.storage) {
            return Err(expired("epoch"));
        }
        let st = self.storages.get(&m.storage).cloned().unwrap_or_default();
        if seq > st.seq {
            return Err(expired("ahead"));
        }
        if seq < st.oldest_kept {
            return Err(expired("retention"));
        }
        Ok(seq)
    }

    /// The mounts tag: derived from the answer (section 4), so it changes
    /// whenever a mount appears, leaves, moves, or changes rights or epoch.
    fn tag(&self) -> String {
        let mut t = String::from("m");
        for m in self.mounts.iter().filter(|m| m.listed) {
            // Writing into a `String` cannot fail.
            let _ = write!(
                t,
                "-{}:{}:{}:{}:{}:{}",
                m.id,
                m.storage,
                self.epoch_of(&m.storage),
                m.root,
                m.path,
                m.perms
            );
        }
        t
    }

    fn cursor(&self, mount: usize, seq: u64) -> Cursor {
        Cursor(format!(
            "c{}|{}|{seq}",
            self.mount_epoch(mount),
            self.mounts[mount].id
        ))
    }

    // ----- what another device or the web app does -----

    /// The entry at a path of names in the person's tree: under home, or
    /// inside a listed mount where the path reaches its place.
    fn locate(&self, path: &[&str]) -> Option<u64> {
        let mut cur = self.mounts[0].root;
        for (i, p) in path.iter().enumerate() {
            let walked = path[..=i].join("/");
            cur = match self
                .mounts
                .iter()
                .find(|m| m.listed && !m.path.is_empty() && m.path == walked)
            {
                Some(m) => m.root,
                None => self.child_named(cur, p)?,
            };
        }
        Some(cur)
    }

    /// The id at a path of names in the person's tree, if any.
    pub fn id_at(&self, path: &[&str]) -> Option<RemoteId> {
        self.locate(path).map(Self::rid)
    }

    /// The number of the entry at `path`, set to what it was in a backup,
    /// with no word in the feed: what the device meets after a restore in
    /// the same epoch, once Hearth has counted past the device's cursor.
    ///
    /// # Panics
    ///
    /// When nothing is at `path`.
    pub fn numbered(&mut self, path: &[&str], seq: u64) {
        let i = self.locate(path).expect("an entry");
        self.entries.get_mut(&i).expect("an entry").seq = seq;
    }

    /// Locks the entry at `path` for the device's writes (`locked`).
    ///
    /// # Panics
    ///
    /// When nothing is at `path`.
    pub fn lock(&mut self, path: &[&str]) {
        let i = self.locate(path).expect("an entry to lock");
        self.locked.insert(i, None);
    }

    /// Locks the entry at `path` with an end Hearth names in its refusals
    /// (`details.lock.until`, microseconds of the wall clock). The lock
    /// itself lasts until `unlock`, as an administrator's may.
    ///
    /// # Panics
    ///
    /// When nothing is at `path`.
    pub fn lock_until(&mut self, path: &[&str], until_us: i64) {
        let i = self.locate(path).expect("an entry to lock");
        self.locked.insert(i, Some(until_us));
    }

    /// Keeps the folder at `path` where it is (`kept`).
    ///
    /// # Panics
    ///
    /// When nothing is at `path`.
    pub fn keep(&mut self, path: &[&str]) {
        let i = self.locate(path).expect("an entry to keep");
        self.kept.insert(i);
    }

    /// 403 `kept_folder` for a delete or move of a kept folder.
    fn refuse_kept(&self, i: u64) -> RemoteResult<()> {
        if self.kept.contains(&i) {
            return Err(api(403, "kept_folder", Details::default()));
        }
        Ok(())
    }

    /// Ends the lock of the entry at `path`.
    pub fn unlock(&mut self, path: &[&str]) {
        if let Some(i) = self.locate(path) {
            self.locked.remove(&i);
        }
    }

    /// 423 `locked` for a write to a locked entry, with the lock's end
    /// where one was given.
    fn refuse_locked(&self, i: u64) -> RemoteResult<()> {
        if let Some(until) = self.locked.get(&i) {
            let details = Details {
                lock: Some(crate::remote::Lock {
                    kind: "office".into(),
                    by: "admin".into(),
                    until_us: *until,
                }),
                ..Details::default()
            };
            return Err(api(423, "locked", details));
        }
        Ok(())
    }

    fn folder_at(&mut self, path: &[&str]) -> u64 {
        let mut cur = self.mounts[0].root;
        for (i, p) in path.iter().enumerate() {
            let walked = path[..=i].join("/");
            if let Some(m) = self
                .mounts
                .iter()
                .find(|m| m.listed && !m.path.is_empty() && m.path == walked)
            {
                cur = m.root;
                continue;
            }
            cur = match self.child_named(cur, p) {
                Some(c) => c,
                None => match self.create(cur, p, Kind::Folder, &[], 1, false) {
                    Ok(e) => Self::parse_id(&e.id).unwrap_or(0),
                    Err(_) => return 0,
                },
            };
        }
        cur
    }

    /// Another client replaces the content of the file at `path`, which
    /// is there, and gives it the modification time `mtime_us` (a real
    /// one: `client_write` dates its files in 1970, which the engine
    /// takes for "no time given" and replaces by the clock's now).
    ///
    /// # Panics
    ///
    /// When no file is at `path`.
    pub fn client_write_at(&mut self, path: &[&str], body: &[u8], mtime_us: i64) {
        let id = self.locate(path).expect("a file to write");
        self.set_content(id, body, mtime_us);
    }

    /// Writes a file at a path (creating folders), as another device.
    ///
    /// # Panics
    ///
    /// When the path is empty, or a folder on it is a file.
    pub fn client_write(&mut self, path: &[&str], body: &[u8]) {
        let (name, dirs) = path.split_last().expect("a path");
        let parent = self.folder_at(dirs);
        match self.child_named(parent, name) {
            Some(id) => {
                let t = i64::try_from(self.head(&self.storage_of(id))).unwrap_or(0) * 1_000_000;
                self.set_content(id, body, t);
            }
            None => {
                let _ = self.create(parent, name, Kind::File, body, 1_000_000, false);
            }
        }
    }

    /// Data from before contract (o): a folder made in home's top folder at
    /// the name a listed mount holds, past the check that refuses it today,
    /// with `files` (name and content) in it.
    pub fn legacy_home_folder(&mut self, name: &str, files: &[(&str, &[u8])]) {
        let home = self.mounts[0].root;
        let id = self.next_id;
        self.next_id += 1;
        let storage = self.mounts[0].storage.clone();
        let seq = self.bump(&storage);
        self.entries.insert(
            id,
            FEntry {
                id,
                parent: Some(home),
                name: name.to_owned(),
                kind: Kind::Folder,
                content: Vec::new(),
                hash: None,
                etag: 0,
                seq,
                mtime_us: 1,
                exec: false,
            },
        );
        for (f, body) in files {
            let _ = self.create(id, f, Kind::File, body, 1_000_000, false);
        }
    }

    /// Hearth's start under contract (o): every mount in home's top folder
    /// whose name a home entry holds moves to the first free numbered name
    /// ("Team (2)"), which a device sees as a change of the mount's path.
    pub fn move_mounts_off_taken_names(&mut self) {
        let home = self.mounts[0].root;
        for i in 1..self.mounts.len() {
            let path = self.mounts[i].path.clone();
            if path.is_empty() || path.contains('/') || self.child_named(home, &path).is_none() {
                continue;
            }
            self.mounts[i].path = self.first_free_numbered(home, &path);
        }
    }

    /// Writes many new files into home, as another device, for benchmarks:
    /// each a path of names under home's root (folders made on the way)
    /// and its content. It finds folders through its own index rather than
    /// a search of every entry per name, which made the first-sync
    /// benchmark's set-up of a million files take hours.
    ///
    /// # Panics
    ///
    /// When a path is empty, or names an entry that is already there.
    pub fn client_write_new_files(&mut self, files: &[(Vec<String>, Vec<u8>)]) {
        let home = self.mounts[0].root;
        let mut folders: BTreeMap<(u64, String), u64> = self
            .entries
            .values()
            .filter(|e| e.kind == Kind::Folder)
            .filter_map(|e| e.parent.map(|p| ((p, e.name.clone()), e.id)))
            .collect();
        for (path, body) in files {
            let (name, dirs) = path.split_last().expect("a path");
            let mut cur = home;
            for d in dirs {
                cur = if let Some(f) = folders.get(&(cur, d.clone())) {
                    *f
                } else {
                    let e = self.insert_entry(cur, d, Kind::Folder, &[], 1, false);
                    let f = Self::parse_id(&e.id).expect("an id it gave");
                    folders.insert((cur, d.clone()), f);
                    f
                };
            }
            assert!(
                !folders.contains_key(&(cur, name.clone())),
                "a new file where a folder is"
            );
            self.insert_entry(cur, name, Kind::File, body, 1_000_000, false);
        }
    }

    /// An administrator sets the person's effective encryption policy
    /// (`off`, `default` or `required`, changelog (q)): a plain top folder
    /// is refused while it is `required`, and the home mount's feed
    /// carries a `policy` item with the home storage's next number. With
    /// `announce` false the feed says nothing (a server without
    /// `policy-events`).
    pub fn set_e2ee_policy(&mut self, e2ee: &str, announce: bool) {
        self.e2ee_required = e2ee == "required";
        if announce {
            let home = self.mounts[0].id.clone();
            self.policy_item(&home, e2ee);
        }
    }

    /// A faulty server: a `policy` item in the feed of another mount than
    /// home (contract (q) says only home's carries one), without changing
    /// any policy.
    pub fn misplaced_policy(&mut self, mount: &str, e2ee: &str) {
        self.policy_item(mount, e2ee);
    }

    fn policy_item(&mut self, mount: &str, e2ee: &str) {
        let storage = self.mount_mut(mount).storage.clone();
        let seq = self.bump(&storage);
        if let Some(s) = self.storages.get_mut(&storage) {
            s.policies.push((seq, e2ee.to_owned(), mount.to_owned()));
        }
    }

    /// Makes folders down a path.
    pub fn client_mkdir(&mut self, path: &[&str]) {
        self.folder_at(path);
    }

    /// Moves or renames an entry by path, also from one mount into
    /// another. Inside one storage the entry takes one number and what is
    /// below it keeps its numbers; into another storage it and everything
    /// below it take new, consecutive numbers there, and the old mount
    /// gets a `moved` marker (6.2, R23).
    ///
    /// # Panics
    ///
    /// When either path is empty, or nothing is at `from`.
    pub fn client_move(&mut self, from: &[&str], to: &[&str]) {
        let Some(id) = self.locate(from) else {
            return;
        };
        let (name, dirs) = to.split_last().expect("a path");
        let parent = self.folder_at(dirs);
        if self.name_holder(parent, name).is_some() {
            return;
        }
        // To or from an outside storage (a mount of kind `external` or
        // `remote`), Hearth copies: the entries are gone `deleted` on the
        // side they leave and arrive with new ids on the other (contract
        // section 6's table; review 16, N3). Hearth never moves an entry
        // by id across such a boundary.
        let outside = |s: &Self, n: u64| {
            s.mount_of(n)
                .is_some_and(|m| matches!(s.mounts[m].kind.as_str(), "external" | "remote"))
        };
        let crosses = self.mount_of(id).map(|m| self.mounts[m].storage.clone())
            != self
                .mount_of(parent)
                .map(|m| self.mounts[m].storage.clone());
        if crosses && (outside(self, id) || outside(self, parent)) {
            self.copy_below(id, parent, name);
            let _ = self.remove(id, false);
            return;
        }
        self.relocate(id, parent, name);
    }

    /// Copies the entry `id` and what is below it into `parent` under
    /// `name`, with new ids (Hearth's copy across a storage boundary).
    fn copy_below(&mut self, id: u64, parent: u64, name: &str) {
        let Some(e) = self.entries.get(&id).cloned() else {
            return;
        };
        let Ok(new) = self.create(parent, name, e.kind, &e.content, e.mtime_us, e.exec) else {
            return;
        };
        let Some(new) = Self::parse_id(&new.id) else {
            return;
        };
        if e.kind == Kind::Folder {
            let kids: Vec<(u64, String)> = self
                .entries
                .values()
                .filter(|c| c.parent == Some(id))
                .map(|c| (c.id, c.name.clone()))
                .collect();
            for (c, n) in kids {
                self.copy_below(c, new, &n);
            }
        }
    }

    /// Puts an entry at `parent` under `name`, as a move does on Hearth
    /// (contract 9.5, 6.2): inside one storage it takes one number and what
    /// is below it keeps its numbers; into another storage of the primary
    /// store it and everything below it take new, consecutive numbers
    /// there. Either way the old mount gets a `moved` marker when the
    /// mount changes, a file a new etag, and a folder its `list`. The one
    /// place both the web's moves and the API's move go through.
    fn relocate(&mut self, id: u64, parent: u64, name: &str) {
        let (Some(src), Some(dst)) = (self.mount_of(id), self.mount_of(parent)) else {
            return;
        };
        let (src_storage, dst_storage) = (
            self.mounts[src].storage.clone(),
            self.mounts[dst].storage.clone(),
        );
        let src_mount = self.mounts[src].id.clone();
        let moved: Vec<u64> = self.below(id);
        let etag = self.new_etag();
        if src_storage == dst_storage {
            let seq = self.bump(&dst_storage);
            let marker = Marker {
                seq,
                id,
                reason: GoneReason::Moved,
                mount: src_mount,
            };
            if let Some(s) = self.storages.get_mut(&src_storage) {
                if src == dst {
                    s.moves.push(marker);
                } else {
                    s.markers.push(marker);
                }
            }
            if let Some(e) = self.entries.get_mut(&id) {
                e.seq = seq;
            }
        } else {
            let old_seq = self.bump(&src_storage);
            if let Some(s) = self.storages.get_mut(&src_storage) {
                s.markers.push(Marker {
                    seq: old_seq,
                    id,
                    reason: GoneReason::Moved,
                    mount: src_mount,
                });
            }
            for x in moved {
                let seq = self.bump(&dst_storage);
                if let Some(e) = self.entries.get_mut(&x) {
                    e.seq = seq;
                }
            }
        }
        if let Some(e) = self.entries.get_mut(&id) {
            e.parent = Some(parent);
            name.clone_into(&mut e.name);
            if e.kind == Kind::File {
                e.etag = etag;
            } else {
                self.placed.insert(id);
            }
        }
    }

    /// Deletes an entry by path (to the trash, where the mount has one).
    pub fn client_delete(&mut self, path: &[&str]) {
        if let Some(id) = self.locate(path) {
            self.trash(id);
        }
    }

    /// Restores a trashed entry, with everything it took with it, to where
    /// it was: the same ids, one new number for the entry itself (6.2,
    /// 6.10). Where its name is held now, under its restored name
    /// (`restored_name`); where that is held too, not at all (409
    /// `exists`, contract (r)).
    pub fn client_restore(&mut self, id: &RemoteId) {
        let Some(top) = Self::parse_id(id) else {
            return;
        };
        let Some(taken) = self.bin.get(&top) else {
            return;
        };
        // Contract (r) and (s), section 4: an item whose own name is held
        // comes back under its restored name (its minute in UTC) in the
        // same folder; if that is held too, the restore is refused 409
        // `exists` with no details and changes nothing. A folder above
        // that would be made again under a mount's name is refused 409
        // `exists` naming the mount's root; that is the web door's answer,
        // which no device sees, and the folders above are never gone in
        // these tests.
        let mut name = None;
        if let Some(e) = taken.iter().find(|e| e.id == top)
            && let Some(p) = e.parent
            && self.name_holder(p, &e.name).is_some()
        {
            let restored = restored_name(&e.name, e.kind, RESTORE_MINUTE);
            if self.name_holder(p, &restored).is_some() {
                return;
            }
            name = Some(restored);
        }
        let Some(taken) = self.bin.remove(&top) else {
            return;
        };
        for mut e in taken {
            if e.id == top
                && let Some(n) = &name
            {
                e.name.clone_from(n);
            }
            self.entries.insert(e.id, e);
        }
        let storage = self.storage_of(top);
        let seq = self.bump(&storage);
        if let Some(e) = self.entries.get_mut(&top) {
            e.seq = seq;
            if e.kind == Kind::Folder {
                self.placed.insert(top);
            }
        }
    }

    /// The finish of upload session `id` (10.5) after its epochs are
    /// judged: 202 while a slow join lasts (`slow`), else the file is made
    /// and the session marked finished.
    fn finish_session(&mut self, id: &str, slow: bool) -> RemoteResult<FinishAnswer> {
        let s = self;
        let sess = s
            .uploads
            .get(id)
            .cloned()
            .ok_or_else(|| api(404, "upload_gone", Details::default()))?;
        // The start's epochs are the session's, judged again with the
        // finish's (10.5): every one of them must be the present epoch
        // of a storage, as `judge_epochs` judges a request's own. (Held
        // to the home storage's epoch alone, a session into a share
        // could never finish: its epochs name the share's storage.)
        let present: BTreeSet<String> = s.mounts.iter().map(|m| s.epoch_of(&m.storage)).collect();
        if !sess.epochs.as_slice().iter().all(|e| present.contains(e)) {
            s.write_epochs
                .push(("upload_finish 412".to_owned(), sess.epochs.clone()));
            return Err(api(412, "epoch", Details::default()));
        }
        if let Some(e) = sess.finished {
            return Ok(FinishAnswer::Done(e));
        }
        if slow && s.slow_finishes > 0 {
            // A slow join, or one whose predecessor died (10.5): 202,
            // ask again.
            s.slow_finishes -= 1;
            return Ok(FinishAnswer::Finishing(1));
        }
        let count = sess.start.size.div_ceil(sess.start.chunk_size);
        let missing: Vec<u64> = (1..=count)
            .filter(|n| !sess.chunks.contains_key(n))
            .collect();
        if !missing.is_empty() {
            return Err(api(
                409,
                "upload_incomplete",
                Details {
                    missing,
                    ..Details::default()
                },
            ));
        }
        let body: Vec<u8> = sess.chunks.values().flatten().copied().collect();
        if Hash::of(&body) != sess.start.hash {
            return Err(api(422, "hash_mismatch", Details::default()));
        }
        // A refused finish leaves the session open (10.5's table, R26):
        // nothing below removes it.
        let entry = s.commit_upload(
            &sess.start.target,
            &body,
            sess.start.mtime_us,
            sess.start.exec,
        )?;
        if let Some(x) = s.uploads.get_mut(id) {
            x.finished = Some(entry.clone());
        }
        Ok(FinishAnswer::Done(entry))
    }

    /// Every join a finish was answered 202 for is done now (10.5): the
    /// files are there, and the device has not asked again yet.
    pub fn joins_are_done(&mut self) {
        let ids: Vec<String> = self.uploads.keys().cloned().collect();
        for id in ids {
            let _ = self.finish_session(&id, false);
        }
    }

    /// The one commit of an upload, whole or by blocks (8.2; 21.7 step
    /// 2): the target's conditions, rights, storage and quota, then the
    /// file made or its content replaced.
    fn commit_upload(
        &mut self,
        target: &UploadTarget,
        body: &[u8],
        mtime_us: i64,
        exec: bool,
    ) -> RemoteResult<Entry> {
        let s = self;
        let entry = match target {
            UploadTarget::Create { parent, name } => {
                let p = Self::parse_id(parent).ok_or_else(not_found)?;
                s.check_folder(p)?;
                if s.perms_of(p) & 4 == 0 {
                    return Err(api(403, "no_permission", Details::default()));
                }
                s.check_up(p)?;
                s.check_quota(p)?;
                s.create(p, name, Kind::File, body, mtime_us, exec)?
            }
            UploadTarget::Replace { file, condition } => {
                let i = Self::parse_id(file).ok_or_else(not_found)?;
                s.check_file_condition(i, condition)?;
                s.check_up(i)?;
                s.check_quota(i)?;
                s.set_content(i, body, mtime_us)
            }
        };
        Ok(entry)
    }

    /// The mount a block session's target is in.
    fn target_mount(&self, target: &UploadTarget) -> Option<usize> {
        let id = match target {
            UploadTarget::Create { parent, .. } => parent,
            UploadTarget::Replace { file, .. } => file,
        };
        Self::parse_id(id).and_then(|i| self.mount_of(i))
    }

    /// The bytes of each chunk hash found in the current files of a mount
    /// (21.6: the target's mount only; no other source is named).
    fn chunks_in_mount(&self, mount: Option<usize>) -> BTreeMap<Hash, Vec<u8>> {
        let mut out = BTreeMap::new();
        let Some(m) = mount else { return out };
        for e in self.entries.values() {
            if e.kind != Kind::File || !self.alive(e.id) || self.mount_of(e.id) != Some(m) {
                continue;
            }
            let mut c = hearth_sync_chunk::Chunker::new();
            c.update(&e.content);
            for ch in c.finish().chunks {
                let (Ok(a), Ok(b)) = (
                    usize::try_from(ch.offset),
                    usize::try_from(ch.offset + ch.size),
                ) else {
                    continue;
                };
                out.entry(Hash(*ch.hash.as_bytes()))
                    .or_insert_with(|| e.content[a..b].to_vec());
            }
        }
        out
    }

    /// The indexes a block session still needs (21.5: the first index of
    /// each hash neither received nor found in the target's mount).
    fn block_need(&self, sess: &BlockSession) -> Vec<u64> {
        let found = self.chunks_in_mount(self.target_mount(&sess.start.target));
        let received: BTreeSet<Hash> = sess.received.values().map(|b| Hash::of(b)).collect();
        let mut seen = BTreeSet::new();
        let mut need = Vec::new();
        for (i, c) in (0u64..).zip(sess.start.manifest.chunks()) {
            let h = Hash(*c.hash.as_bytes());
            if seen.insert(h) && !received.contains(&h) && !found.contains_key(&h) {
                need.push(i);
            }
        }
        need
    }

    /// Removes a file on the backend behind Hearth's back: it is not in
    /// the trash, and its marker says `deleted` whatever the mount's
    /// `trash` flag says (6.10, R37).
    pub fn backend_delete(&mut self, path: &[&str]) {
        if let Some(id) = self.locate(path) {
            self.remove(id, false);
        }
    }

    /// A server whose past is not the device's: the entry at a path is
    /// gone with no marker (6.6 rules 8 and 9).
    pub fn dishonest_vanish(&mut self, path: &[&str]) {
        if let Some(id) = self.locate(path) {
            for x in self.below(id) {
                self.entries.remove(&x);
            }
        }
    }

    /// A server whose past is not the device's: the id at a path now names
    /// an entry of the other kind, with a new number (6.6 rule 9; an
    /// honest server never does this: 6.10).
    pub fn dishonest_retype(&mut self, path: &[&str]) {
        let Some(id) = self.locate(path) else {
            return;
        };
        let storage = self.storage_of(id);
        let seq = self.bump(&storage);
        if let Some(e) = self.entries.get_mut(&id) {
            e.kind = match e.kind {
                Kind::File => Kind::Folder,
                Kind::Folder => Kind::File,
            };
            e.content = Vec::new();
            e.hash = (e.kind == Kind::File).then(|| Hash::of(&[]));
            e.seq = seq;
        }
    }

    /// A folder changes once more without a move, as when its encryption
    /// is turned on: it takes a new number and nothing else changes.
    pub fn client_change_folder(&mut self, path: &[&str]) {
        let Some(id) = self.locate(path) else {
            return;
        };
        let storage = self.storage_of(id);
        let seq = self.bump(&storage);
        if let Some(e) = self.entries.get_mut(&id) {
            e.seq = seq;
        }
    }

    /// Sets a file's hash as unknown (a file changed behind Hearth's back
    /// and not yet hashed) or known again, as the server's hash job would;
    /// both take a new number (6.2: a hash becoming known is a change).
    /// `wrong` sets a hash that is not the content's, to stand for bytes
    /// damaged on one side (R19).
    pub fn client_set_hash(&mut self, path: &[&str], known: bool, wrong: bool) {
        let Some(id) = self.locate(path) else {
            return;
        };
        let storage = self.storage_of(id);
        let seq = self.bump(&storage);
        if let Some(e) = self.entries.get_mut(&id) {
            e.hash = match (known, wrong) {
                (false, _) => None,
                (true, false) => Some(Hash::of(&e.content)),
                (true, true) => Some(Hash::of(b"other bytes")),
            };
            e.seq = seq;
        }
    }

    /// The bytes of the file at a path.
    #[must_use]
    pub fn read_path(&self, path: &[&str]) -> Option<Vec<u8>> {
        let id = self.locate(path)?;
        let e = &self.entries[&id];
        (e.kind == Kind::File).then(|| e.content.clone())
    }

    /// Every current file of the listed mounts, by its path in the
    /// person's tree (`a/b/c`) and content.
    #[must_use]
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for e in self.entries.values() {
            if e.kind != Kind::File {
                continue;
            }
            let Some(m) = self.mount_of(e.id).map(|m| &self.mounts[m]) else {
                continue;
            };
            if !m.listed {
                continue;
            }
            let mut parts = vec![e.name.clone()];
            let mut cur = e.parent;
            while let Some(p) = cur {
                let pe = &self.entries[&p];
                if pe.parent.is_none() {
                    break;
                }
                parts.push(pe.name.clone());
                cur = pe.parent;
            }
            if !m.path.is_empty() {
                parts.push(m.path.clone());
            }
            parts.reverse();
            out.insert(parts.join("/"), e.content.clone());
        }
        out
    }

    /// Every current folder of the listed mounts below a mount's own
    /// folder, by its path in the person's tree (`a/b`): what `files`
    /// cannot show, an empty folder among them.
    #[must_use]
    pub fn folders(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for e in self.entries.values() {
            if e.kind != Kind::Folder || e.parent.is_none() || !self.alive(e.id) {
                continue;
            }
            let Some(m) = self.mount_of(e.id).map(|m| &self.mounts[m]) else {
                continue;
            };
            if !m.listed {
                continue;
            }
            let mut parts = vec![e.name.clone()];
            let mut cur = e.parent;
            while let Some(p) = cur {
                let pe = &self.entries[&p];
                if pe.parent.is_none() {
                    break;
                }
                parts.push(pe.name.clone());
                cur = pe.parent;
            }
            if !m.path.is_empty() {
                parts.push(m.path.clone());
            }
            parts.reverse();
            out.insert(parts.join("/"));
        }
        out
    }

    /// Every content Hearth holds now: its files, the versions of its
    /// entries (in place or in the trash) and the trash (I1).
    #[must_use]
    pub fn all_hashes(&self) -> BTreeSet<Hash> {
        let mut s: BTreeSet<Hash> = self.entries.values().filter_map(|e| e.hash).collect();
        s.extend(self.bin.values().flatten().filter_map(|e| e.hash));
        s.extend(self.live_versions());
        s
    }

    /// Whether Hearth's trash or versions hold this content now, apart
    /// from its current files.
    #[must_use]
    pub fn keeps(&self, h: &Hash) -> bool {
        self.bin.values().flatten().any(|e| e.hash == Some(*h)) || self.live_versions().contains(h)
    }

    /// The versions of the entries that still exist, in place or in the
    /// trash.
    fn live_versions(&self) -> BTreeSet<Hash> {
        let binned: BTreeSet<u64> = self.bin.values().flatten().map(|e| e.id).collect();
        self.versions
            .iter()
            .filter(|(id, _)| self.entries.contains_key(id) || binned.contains(id))
            .flat_map(|(_, v)| v.iter().copied())
            .collect()
    }

    /// The trash's days have passed: everything in it is gone for good,
    /// with its versions.
    pub fn empty_trash(&mut self) {
        for (_, taken) in std::mem::take(&mut self.bin) {
            for e in taken {
                self.versions.remove(&e.id);
            }
        }
    }

    /// Restores the database from a backup in the sense of 6.8: a new
    /// epoch (every cursor is then expired with reason `epoch`).
    pub fn new_epoch(&mut self, epoch: &str) {
        self.epoch = epoch.into();
        self.storage_epochs.clear();
    }

    /// One storage restored alone, with a new epoch of its own: its
    /// mounts' cursors expire with reason `epoch`, and a write naming its
    /// old epoch is refused 412 `epoch` (8.1, changelog (m)), while every
    /// other storage keeps its epoch. A real restore renews all at once
    /// (6.8); this is the test of the per-storage rule.
    pub fn new_storage_epoch(&mut self, storage: &str, epoch: &str) {
        self.storage_epochs.insert(storage.into(), epoch.into());
    }

    /// Hearth holds the device to `X-Hearth-Epoch` as if it had sent it
    /// (it did, before its state database was lost).
    pub fn hold_device_to_epochs(&mut self) {
        self.epochs_sent = true;
    }

    /// Whether the device has ever sent `X-Hearth-Epoch` with a write.
    #[must_use]
    pub fn device_sent_epochs(&self) -> bool {
        self.epochs_sent
    }

    /// How many writes were refused 428 for a missing `X-Hearth-Epoch`,
    /// and how many 412 `epoch`.
    #[must_use]
    pub fn epoch_refusals(&self) -> (usize, usize) {
        let missing = self
            .write_epochs
            .iter()
            .filter(|(n, _)| n.ends_with(" 428"))
            .count();
        let stale = self
            .write_epochs
            .iter()
            .filter(|(n, _)| n.ends_with(" 412"))
            .count();
        (missing, stale)
    }

    /// Drops markers (and `policy` items, kept as markers are, changelog
    /// (q)) older than now, so older cursors expire (`retention`).
    pub fn expire_markers(&mut self) {
        for s in self.storages.values_mut() {
            s.oldest_kept = s.seq;
            s.markers.clear();
            s.moves.clear();
            s.policies.clear();
        }
    }

    /// Requests that change something or ask for something other than
    /// the wait and the ack, since index `from` of the log: what a settled
    /// device must not send (contract 6.7; the acks themselves are bounded
    /// by `acks`, and tested on their own).
    #[must_use]
    pub fn busy_requests_since(&self, from: usize) -> Vec<String> {
        self.log[from..]
            .iter()
            .filter(|r| r.as_str() != "wait" && r.as_str() != "ack")
            .cloned()
            .collect()
    }

    /// The open upload sessions' ids (for tests of the abort, R26).
    #[must_use]
    pub fn open_uploads(&self) -> Vec<String> {
        self.uploads
            .iter()
            .filter(|(_, s)| s.finished.is_none())
            .map(|(k, _)| k.clone())
            .collect()
    }
}

impl Remote for FakeRemote {
    fn hello(&mut self) -> RemoteResult<Hello> {
        self.check_call("hello", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("hello") {
            return Err(e);
        }
        Ok(Hello {
            instance_id: self.instance.clone(),
            api_min: 1,
            api_max: 1,
            features: ["feed", "wait", "uploads", "hashes", "copy", "exec"]
                .iter()
                .map(|s| (*s).to_owned())
                .chain(self.epoch_writes.then(|| "epoch-writes".to_owned()))
                .chain(std::iter::once("policy-events".to_owned()))
                .chain(self.limits.blocks.map(|_| "blocks".to_owned()))
                .collect(),
            limits: self.limits.clone(),
        })
    }

    fn mounts(&mut self) -> RemoteResult<Mounts> {
        self.check_call("mounts", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("mounts") {
            return Err(e);
        }
        let mounts = self
            .mounts
            .iter()
            .enumerate()
            .filter(|(i, m)| m.listed && !(*i == 0 && self.omit_home))
            .map(|(_, m)| MountInfo {
                id: MountId(m.id.clone()),
                kind: m.kind.clone(),
                storage: m.storage.clone(),
                epoch: self.epoch_of(&m.storage),
                root: Self::rid(m.root),
                root_type: "folder".into(),
                path: m.path.clone(),
                perms: m.perms,
                owner: m.owner.clone(),
                owner_name: m.owner_name.clone(),
                trash: m.trash,
                versions: m.versions,
                prompt: m.prompt.clone(),
            })
            .collect();
        Ok(Mounts {
            tag: self.tag(),
            mounts,
        })
    }

    fn changes(
        &mut self,
        mount: &MountId,
        cursor: &Cursor,
        limit: u32,
    ) -> RemoteResult<ChangesPage> {
        self.check_call("changes", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("changes") {
            return Err(e);
        }
        let m = self.mount_named(mount)?;
        let from = self.cursor_seq(m, cursor)?;
        let st = self
            .storages
            .get(&self.mounts[m].storage)
            .cloned()
            .unwrap_or_default();
        let mut items: Vec<(u64, u8, Change)> = Vec::new();
        let gone = |k: &Marker| Change::Gone {
            id: Self::rid(k.id),
            seq: k.seq,
            reason: k.reason,
        };
        for k in &st.markers {
            if k.seq > from && k.mount == self.mounts[m].id {
                items.push((k.seq, 0, gone(k)));
            }
        }
        for e in self.entries.values() {
            if e.seq > from && self.mount_of(e.id) == Some(m) {
                items.push((e.seq, 1, Change::Upsert(self.feed_entry_of(e))));
            }
        }
        // Changelog (q): the person's policy, in the mount it was put in
        // (home's, unless a test plays a faulty server).
        {
            for (seq, e2ee, _) in st.policies.iter().filter(|p| p.2 == self.mounts[m].id) {
                if *seq > from {
                    items.push((
                        *seq,
                        2,
                        Change::Policy {
                            seq: *seq,
                            e2ee: crate::remote::E2eePolicy::parse(e2ee),
                        },
                    ));
                }
            }
        }
        // 6.3, decided at reading time: a move inside the mount whose entry
        // is no longer in the mount (it left with a folder it was moved
        // into).
        for k in &st.moves {
            if k.seq > from && k.mount == self.mounts[m].id && self.mount_of(k.id) != Some(m) {
                items.push((k.seq, 0, gone(k)));
            }
        }
        items.sort_by_key(|a| (a.0, a.1));
        let limit = limit.max(1) as usize;
        let mut out = Vec::new();
        let mut last = from;
        let mut more = false;
        for (i, (seq, _, c)) in items.iter().enumerate() {
            if out.len() >= limit && *seq != last {
                more = i < items.len();
                break;
            }
            out.push(c.clone());
            last = *seq;
        }
        if more {
            // The folders above the page's entries, and what moved inside
            // the mount before the page's end, where their own number is
            // after it: as they are now, numbered with the page's end.
            let told: Vec<u64> = out
                .iter()
                .filter_map(|c| match c {
                    Change::Upsert(e) => Self::parse_id(&e.id),
                    _ => None,
                })
                .collect();
            let moved: Vec<u64> = st
                .moves
                .iter()
                .filter(|k| !self.silent_on_moves_between_pages && k.seq > from && k.seq <= last)
                .filter(|k| k.mount == self.mounts[m].id && self.mount_of(k.id) == Some(m))
                .map(|k| k.id)
                .collect();
            for e in self.told_ahead(self.mounts[m].root, &told, &moved) {
                if e.seq > last {
                    let mut entry = self.feed_entry_of(e);
                    entry.seq = last;
                    out.push(Change::Upsert(entry));
                }
            }
        }
        // F11: with `more: false` the cursor stands at the storage's head.
        let cursor_seq = if more { last } else { st.seq };
        Ok(ChangesPage {
            epoch: self.mount_epoch(m),
            changes: out,
            cursor: self.cursor(m, cursor_seq),
            more,
            mounts_tag: self.tag(),
        })
    }

    fn tree(
        &mut self,
        mount: &MountId,
        root: Option<&RemoteId>,
        page: Option<&str>,
        limit: u32,
    ) -> RemoteResult<TreePage> {
        self.check_call("tree", &[], &[], None, false);
        self.whole_mount_pages += usize::from(root.is_none());
        if let Some(Err(e)) = self.fault("tree") {
            return Err(e);
        }
        let m = self.mount_named(mount)?;
        let top = match root {
            Some(r) => Self::parse_id(r).ok_or_else(not_found)?,
            None => self.mounts[m].root,
        };
        if !self.alive(top) || self.mount_of(top) != Some(m) {
            return Err(not_found());
        }
        let head = self.head(&self.mounts[m].storage);
        // The page names the last id given and the listing's cursor: the
        // fake pages by id, as 6.4 says Hearth does, so an entry removed
        // or added between two pages moves no other one across the page
        // boundary (review note 34). An invalid page is refused, never
        // read as the first.
        let (after, cur) = match page {
            Some(p) => {
                let parsed = p
                    .strip_prefix('p')
                    .and_then(|x| x.split_once(':'))
                    .and_then(|(o, c)| Some((o.parse::<u64>().ok()?, c.parse::<u64>().ok()?)));
                let Some((o, c)) = parsed else {
                    return Err(api(400, "page_invalid", Details::default()));
                };
                (Some(o), c)
            }
            None => (None, head),
        };
        let mut ids = self.below(top);
        let root_size = ids
            .iter()
            .map(|i| self.entries[i].content.len() as u64)
            .sum();
        ids.sort_unstable();
        ids.retain(|i| after.is_none_or(|a| *i > a) && !self.listing_skips.contains(i));
        let limit = limit.max(1) as usize;
        let next = (ids.len() > limit).then(|| format!("p{}:{cur}", ids[limit - 1]));
        let given = &ids[..limit.min(ids.len())];
        let mut slice: Vec<Entry> = given
            .iter()
            .map(|i| self.entry_of(&self.entries[i]))
            .collect();
        if next.is_some() {
            // The folders above them that the paging reaches later (6.4,
            // changelog (y)): they come again in their own page.
            let last = ids[limit - 1];
            slice.extend(
                self.told_ahead(top, given, &[])
                    .into_iter()
                    .filter(|e| e.id > last && !self.listing_skips.contains(&e.id))
                    .map(|e| self.entry_of(e)),
            );
        }
        Ok(TreePage {
            epoch: self.mount_epoch(m),
            root_size: Some(root_size),
            entries: slice,
            page: next,
            cursor: self.cursor(m, cur),
            mounts_tag: self.tag(),
        })
    }

    fn entry(&mut self, id: &RemoteId) -> RemoteResult<EntryInfo> {
        self.check_call("entry", &[id], &[], None, false);
        if let Some(Err(e)) = self.fault("entry") {
            return Err(e);
        }
        let i = Self::parse_id(id).ok_or_else(not_found)?;
        let e = self.entries.get(&i).ok_or_else(not_found)?;
        let m = self
            .mount_of(i)
            .filter(|m| self.mounts[*m].listed)
            .ok_or_else(not_found)?;
        Ok(EntryInfo {
            mount: MountId(self.mounts[m].id.clone()),
            entry: self.entry_of(e),
            lock: None,
        })
    }

    fn wait(
        &mut self,
        cursors: &[(MountId, Cursor)],
        tag: &str,
        _wait_s: u32,
    ) -> RemoteResult<WaitAnswer> {
        self.check_call("wait", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("wait") {
            return Err(e);
        }
        let mut changed = Vec::new();
        for (id, c) in cursors {
            // A mount that left, or a cursor that is no good, is named:
            // the client learns why from `/sync/changes` (6.7).
            let quiet = self.mount_named(id).is_ok_and(|m| {
                self.cursor_seq(m, c)
                    .is_ok_and(|s| s >= self.head(&self.mounts[m].storage))
            });
            if !quiet {
                changed.push(id.clone());
            }
        }
        Ok(WaitAnswer {
            changed,
            mounts_changed: tag != self.tag(),
            mounts_tag: self.tag(),
        })
    }

    fn ack(&mut self, cursors: &[(MountId, Cursor)]) -> RemoteResult<()> {
        self.check_call("ack", &[], &[], None, true);
        // Advice only: nothing of the feed depends on it (6.7).
        self.guarded("ack", |s| {
            s.acks.push(cursors.to_vec());
            Ok(())
        })
    }

    fn read(
        &mut self,
        id: &RemoteId,
        etag: &Etag,
        offset: u64,
        len: u64,
    ) -> RemoteResult<ReadAnswer> {
        self.check_call("read", &[id], &[], Some(id), false);
        if let Some(Err(e)) = self.fault("read") {
            return Err(e);
        }
        let i = Self::parse_id(id).ok_or_else(not_found)?;
        self.check_file_condition(i, &FileCondition::IfMatch(etag.clone()))?;
        self.check_up(i)?;
        let e = &self.entries[&i];
        let mut total = e.content.len() as u64;
        let mut answered = Etag(format!("t{}", e.etag));
        if offset > 0 && offset >= total {
            return Err(api(416, "range", Details::default()));
        }
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(e.content.len());
        let end = start
            .saturating_add(usize::try_from(len).unwrap_or(usize::MAX))
            .min(e.content.len());
        let mut bytes = e.content[start..end].to_vec();
        let hash = e.hash;
        if self.corrupt_reads > 0 {
            self.corrupt_reads -= 1;
            if let Some(b) = bytes.first_mut() {
                *b ^= 0x20;
            }
        }
        if self.misreported_reads > 0 {
            self.misreported_reads -= 1;
            if self.misreport_size {
                total += 1;
            } else {
                answered = Etag(format!("{}-other", answered.0));
            }
        }
        Ok(ReadAnswer {
            bytes,
            total,
            hash,
            etag: answered,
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
        self.check_call("create_file", &[], &[(parent, name)], None, true);
        let late = || {
            let (p, n) = (parent.clone(), name.to_owned());
            LateWrite::Create(p, n, body.to_vec(), mtime_us, exec, epochs.clone())
        };
        self.kept_for_later(late)?;
        self.guarded("create_file", |s| {
            s.judge_epochs("create_file", epochs)?;
            let p = Self::parse_id(parent).ok_or_else(not_found)?;
            s.check_folder(p)?;
            if s.perms_of(p) & 4 == 0 {
                return Err(api(403, "no_permission", Details::default()));
            }
            s.check_up(p)?;
            let body = &s.arrived(body);
            if Hash::of(body) != hash {
                return Err(api(422, "hash_mismatch", Details::default()));
            }
            s.check_quota(p)?;
            let entry = s.create(p, name, Kind::File, body, mtime_us, exec)?;
            s.made.insert((p, name.to_owned(), hash));
            Ok(entry)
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
        self.check_call("replace_content", &[id], &[], None, true);
        let late = || {
            let c = condition.clone();
            LateWrite::Replace(id.clone(), c, body.to_vec(), mtime_us, epochs.clone())
        };
        self.kept_for_later(late)?;
        self.guarded("replace_content", |s| {
            s.judge_epochs("replace_content", epochs)?;
            let i = Self::parse_id(id).ok_or_else(not_found)?;
            s.check_file_condition(i, condition)?;
            s.refuse_locked(i)?;
            if s.perms_of(i) & 2 == 0 {
                return Err(api(403, "no_permission", Details::default()));
            }
            s.check_up(i)?;
            let body = &s.arrived(body);
            if Hash::of(body) != hash {
                return Err(api(422, "hash_mismatch", Details::default()));
            }
            s.check_quota(i)?;
            Ok(s.set_content(i, body, mtime_us))
        })
    }

    fn make_folder(
        &mut self,
        parent: &RemoteId,
        name: &str,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.check_call("make_folder", &[], &[(parent, name)], None, true);
        self.guarded("make_folder", |s| {
            s.judge_epochs("make_folder", epochs)?;
            let p = Self::parse_id(parent).ok_or_else(not_found)?;
            s.check_folder(p)?;
            if s.perms_of(p) & 4 == 0 {
                return Err(api(403, "no_permission", Details::default()));
            }
            if s.e2ee_required && p == s.mounts[0].root {
                return Err(RemoteError::Api(Box::new(ApiError {
                    status: 403,
                    code: ErrorCode::parse("e2ee_required", 403),
                    message: "Your organisation requires new folders here to be end-to-end \
                              encrypted"
                        .into(),
                    details: Details::default(),
                    retry_after_s: None,
                })));
            }
            s.create(p, name, Kind::Folder, &[], 1, false)
        })
    }

    fn move_entry(
        &mut self,
        id: &RemoteId,
        req: &MoveRequest,
        epochs: &Epochs,
    ) -> RemoteResult<Entry> {
        self.check_call(
            "move",
            &[id],
            &[(&req.parent, req.name.as_str())],
            None,
            true,
        );
        self.guarded("move", |s| {
            s.judge_epochs("move", epochs)?;
            let i = Self::parse_id(id).ok_or_else(not_found)?;
            let e = s.entries.get(&i).cloned().ok_or_else(not_found)?;
            s.refuse_locked(i)?;
            if e.parent.is_none() {
                return Err(api(403, "mount_root", Details::default()));
            }
            s.refuse_kept(i)?;
            let p = Self::parse_id(&req.parent).ok_or_else(not_found)?;
            if e.parent == Some(p) && e.name == req.name {
                return Ok(s.entry_of(&e));
            }
            match &req.condition {
                MoveCondition::File(c) => s.check_file_condition(i, c)?,
                MoveCondition::Folder(seq) => {
                    // The number is one of the storage the folder is in now
                    // only if that storage's epoch is named (changelog (x));
                    // a Hearth without epochs (none sent) had no such rule.
                    let here = s.mount_of(i).map(|m| s.epoch_of(&s.mounts[m].storage));
                    let of_here =
                        epochs.is_empty() || here.is_some_and(|h| epochs.as_slice().contains(&h));
                    if *seq != e.seq || !of_here {
                        let mut d = s.details_entry(i);
                        d.failed = Some("ifSeq".into());
                        return Err(api(412, "precondition", d));
                    }
                }
            }
            s.check_folder(p)?;
            if s.perms_of(i) & 8 == 0 || s.perms_of(p) & 4 == 0 {
                return Err(api(403, "no_permission", Details::default()));
            }
            let (Some(src), Some(dst)) = (s.mount_of(i), s.mount_of(p)) else {
                return Err(not_found());
            };
            // 9.5: inside the primary store a move to another mount keeps
            // the id; to or from external or remote storage it is refused.
            let outside = |k: &str| k == "external" || k == "remote";
            if s.mounts[src].storage != s.mounts[dst].storage
                && (outside(&s.mounts[src].kind) || outside(&s.mounts[dst].kind))
            {
                return Err(api(409, "cross_storage", Details::default()));
            }
            s.check_name(&req.name)?;
            if s.below(i).contains(&p) {
                return Err(api(409, "into_itself", Details::default()));
            }
            if let Some(o) = s.name_holder(p, &req.name) {
                return Err(api(409, "exists", s.details_entry(o)));
            }
            s.relocate(i, p, &req.name);
            let out = s.entries.get(&i).cloned().ok_or_else(not_found)?;
            Ok(s.entry_of(&out))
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
        self.check_call("copy", &[id], &[(parent, name)], None, true);
        self.guarded("copy", |s| {
            s.judge_epochs("copy", epochs)?;
            let i = Self::parse_id(id).ok_or_else(not_found)?;
            s.check_file_condition(i, &FileCondition::IfHash(if_hash))?;
            let src = s.entries[&i].clone();
            let p = Self::parse_id(parent).ok_or_else(not_found)?;
            s.check_quota(p)?;
            s.create(p, name, Kind::File, &src.content, src.mtime_us, src.exec)
        })
    }

    fn delete_file(
        &mut self,
        id: &RemoteId,
        condition: &FileCondition,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        self.check_call("delete_file", &[id], &[], None, true);
        self.guarded("delete_file", |s| {
            s.judge_epochs("delete_file", epochs)?;
            let i = Self::parse_id(id).ok_or_else(not_found)?;
            s.check_file_condition(i, condition)?;
            s.refuse_kept(i)?;
            if s.perms_of(i) & 8 == 0 {
                return Err(api(403, "no_permission", Details::default()));
            }
            // A locked file is not deleted (423), as it is not replaced.
            s.refuse_locked(i)?;
            Ok(s.trash(i))
        })
    }

    fn delete_folder(
        &mut self,
        id: &RemoteId,
        unchanged_since: &Cursor,
        epochs: &Epochs,
    ) -> RemoteResult<GoneReason> {
        self.check_call("delete_folder", &[id], &[], None, true);
        self.guarded("delete_folder", |s| {
            s.judge_epochs("delete_folder", epochs)?;
            let i = Self::parse_id(id).ok_or_else(not_found)?;
            let Some(m) = s.mount_of(i).filter(|_| s.alive(i)) else {
                return Err(not_found());
            };
            if s.entries[&i].parent.is_none() {
                return Err(api(403, "mount_root", Details::default()));
            }
            s.refuse_kept(i)?;
            if s.perms_of(i) & 8 == 0 {
                return Err(api(403, "no_permission", Details::default()));
            }
            // A lock on the folder or on anything below it refuses the
            // whole delete (9.7: "the entry or anything below it"). This
            // stand-in let a locked folder go until E92, which is why the
            // simulator met that fault and the core's tests did not.
            s.refuse_locked(i)?;
            for x in s.below(i) {
                s.refuse_locked(x)?;
            }
            // An expired or foreign cursor is 412 as well, never 410 (9.7).
            let changed = match s.cursor_seq(m, unchanged_since) {
                Ok(since) => s.below(i).iter().any(|x| s.entries[x].seq > since),
                Err(_) => true,
            };
            if changed {
                let mut d = s.details_entry(i);
                d.failed = Some("unchangedSince".into());
                return Err(api(412, "precondition", d));
            }
            Ok(s.trash(i))
        })
    }

    fn upload_start(
        &mut self,
        start: &UploadStart,
        epochs: &Epochs,
    ) -> RemoteResult<UploadSession> {
        match &start.target {
            UploadTarget::Create { parent, name } => {
                self.check_call("upload_start", &[], &[(parent, name)], None, true);
            }
            UploadTarget::Replace { file, .. } => {
                self.check_call("upload_start", &[file], &[], None, true);
            }
        }
        self.guarded("upload_start", |s| {
            s.judge_epochs("upload_start", epochs)?;
            if let Some(x) = s.uploads.get(&start.id) {
                if x.start != *start {
                    return Err(api(409, "upload_mismatch", Details::default()));
                }
                return Ok(UploadSession {
                    id: start.id.clone(),
                    state: UploadState::Open,
                    chunks: x.chunks.keys().copied().collect(),
                });
            }
            match &start.target {
                UploadTarget::Create { parent, name } => {
                    let p = Self::parse_id(parent).ok_or_else(not_found)?;
                    s.check_folder(p)?;
                    if let Some(o) = s.name_holder(p, name) {
                        return Err(api(409, "exists", s.details_entry(o)));
                    }
                    s.check_up(p)?;
                    s.check_quota(p)?;
                }
                UploadTarget::Replace { file, condition } => {
                    let i = Self::parse_id(file).ok_or_else(not_found)?;
                    s.check_file_condition(i, condition)?;
                    s.refuse_locked(i)?;
                    s.check_up(i)?;
                    s.check_quota(i)?;
                }
            }
            s.uploads.insert(
                start.id.clone(),
                Session {
                    start: start.clone(),
                    epochs: epochs.clone(),
                    chunks: BTreeMap::new(),
                    finished: None,
                },
            );
            Ok(UploadSession {
                id: start.id.clone(),
                state: UploadState::Open,
                chunks: Vec::new(),
            })
        })
    }

    fn upload_chunk(&mut self, id: &str, n: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.check_session_call("upload_chunk", id);
        self.guarded("upload_chunk", |s| {
            let body = &s.arrived(body);
            let sess = s
                .uploads
                .get_mut(id)
                .ok_or_else(|| api(404, "upload_gone", Details::default()))?;
            if sess.finished.is_some() {
                return Err(api(409, "upload_finished", Details::default()));
            }
            let cs = sess.start.chunk_size;
            let count = sess.start.size.div_ceil(cs);
            if n < 1 || n > count {
                return Err(api(422, "chunk_range", Details::default()));
            }
            let expect = if n == count {
                sess.start.size - (n - 1) * cs
            } else {
                cs
            };
            if body.len() as u64 != expect {
                return Err(api(422, "chunk_size", Details::default()));
            }
            if Hash::of(body) != hash {
                return Err(api(422, "hash_mismatch", Details::default()));
            }
            sess.chunks.insert(n, body.clone());
            Ok(())
        })
    }

    fn upload_status(&mut self, id: &str) -> RemoteResult<UploadSession> {
        self.check_call("upload_status", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("upload_status") {
            return Err(e);
        }
        let sess = self
            .uploads
            .get(id)
            .ok_or_else(|| api(404, "upload_gone", Details::default()))?;
        Ok(UploadSession {
            id: id.to_owned(),
            state: match &sess.finished {
                Some(e) => UploadState::Finished(e.clone()),
                None => UploadState::Open,
            },
            chunks: sess.chunks.keys().copied().collect(),
        })
    }

    fn upload_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        self.check_session_call("upload_finish", id);
        self.kept_for_later(|| LateWrite::Finish(id.to_owned(), epochs.clone()))?;
        self.guarded("upload_finish", |s| {
            s.judge_epochs("upload_finish", epochs)?;
            s.finish_session(id, true)
        })
    }

    fn upload_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.check_session_call("upload_abort", id);
        self.guarded("upload_abort", |s| {
            // A finish already making the file visible when the abort
            // arrives is waited for (10.6): the file lands, then the
            // session is forgotten.
            if s.join_lands_on_abort && s.uploads.get(id).is_some_and(|x| x.finished.is_none()) {
                s.join_lands_on_abort = false;
                let _ = s.finish_session(id, false);
            }
            // 204 also when there is none; a finished session is only
            // forgotten, the file it made stays (10.6).
            s.uploads.remove(id);
            Ok(())
        })
    }

    fn blocks_start(
        &mut self,
        start: &BlocksStart,
        epochs: &Epochs,
    ) -> RemoteResult<BlocksSession> {
        match &start.target {
            UploadTarget::Create { parent, name } => {
                self.check_call("blocks_start", &[], &[(parent, name)], None, true);
            }
            UploadTarget::Replace { file, .. } => {
                self.check_call("blocks_start", &[file], &[], None, true);
            }
        }
        self.guarded("blocks_start", |s| {
            s.judge_epochs("blocks_start", epochs)?;
            let Some(limits) = s.limits.blocks else {
                return Err(api(404, "not_found", Details::default()));
            };
            if s.uploads.contains_key(&start.id) {
                return Err(api(409, "upload_mismatch", Details::default()));
            }
            if let Some(x) = s.block_uploads.get(&start.id) {
                if x.start != *start {
                    return Err(api(409, "upload_mismatch", Details::default()));
                }
                let x = x.clone();
                return Ok(BlocksSession {
                    id: start.id.clone(),
                    state: UploadState::Open,
                    need: s.block_need(&x),
                });
            }
            if start.manifest.size() < limits.min_file {
                return Err(api(
                    422,
                    "manifest_invalid",
                    Details {
                        reason: Some("small".into()),
                        ..Details::default()
                    },
                ));
            }
            match &start.target {
                UploadTarget::Create { parent, name } => {
                    let p = Self::parse_id(parent).ok_or_else(not_found)?;
                    s.check_folder(p)?;
                    if let Some(o) = s.name_holder(p, name) {
                        return Err(api(409, "exists", s.details_entry(o)));
                    }
                    s.check_up(p)?;
                    s.check_quota(p)?;
                }
                UploadTarget::Replace { file, condition } => {
                    let i = Self::parse_id(file).ok_or_else(not_found)?;
                    s.check_file_condition(i, condition)?;
                    s.refuse_locked(i)?;
                    s.check_up(i)?;
                    s.check_quota(i)?;
                }
            }
            let sess = BlockSession {
                start: start.clone(),
                epochs: epochs.clone(),
                received: BTreeMap::new(),
                finished: None,
            };
            let need = s.block_need(&sess);
            s.block_uploads.insert(start.id.clone(), sess);
            Ok(BlocksSession {
                id: start.id.clone(),
                state: UploadState::Open,
                need,
            })
        })
    }

    fn blocks_chunk(&mut self, id: &str, index: u64, body: &[u8], hash: Hash) -> RemoteResult<()> {
        self.check_session_call("blocks_chunk", id);
        self.guarded("blocks_chunk", |s| {
            let body = &s.arrived(body);
            let sess = s
                .block_uploads
                .get_mut(id)
                .ok_or_else(|| api(404, "upload_gone", Details::default()))?;
            if sess.finished.is_some() {
                return Err(api(409, "upload_finished", Details::default()));
            }
            let c = usize::try_from(index)
                .ok()
                .and_then(|i| sess.start.manifest.chunks().get(i))
                .ok_or_else(|| api(422, "chunk_range", Details::default()))?;
            if body.len() as u64 != c.size || hash != Hash(*c.hash.as_bytes()) {
                return Err(api(422, "chunk_size", Details::default()));
            }
            if Hash::of(body) != hash {
                return Err(api(422, "hash_mismatch", Details::default()));
            }
            sess.received.insert(index, body.clone());
            s.blocks_sent += 1;
            Ok(())
        })
    }

    fn blocks_status(&mut self, id: &str) -> RemoteResult<BlocksSession> {
        self.check_call("blocks_status", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("blocks_status") {
            return Err(e);
        }
        let sess = self
            .block_uploads
            .get(id)
            .cloned()
            .ok_or_else(|| api(404, "upload_gone", Details::default()))?;
        Ok(BlocksSession {
            id: id.to_owned(),
            state: match &sess.finished {
                Some(e) => UploadState::Finished(e.clone()),
                None => UploadState::Open,
            },
            need: if sess.finished.is_some() {
                Vec::new()
            } else {
                self.block_need(&sess)
            },
        })
    }

    fn blocks_finish(&mut self, id: &str, epochs: &Epochs) -> RemoteResult<FinishAnswer> {
        self.check_session_call("blocks_finish", id);
        self.guarded("blocks_finish", |s| {
            s.judge_epochs("blocks_finish", epochs)?;
            let sess = s
                .block_uploads
                .get(id)
                .cloned()
                .ok_or_else(|| api(404, "upload_gone", Details::default()))?;
            let present: BTreeSet<String> =
                s.mounts.iter().map(|m| s.epoch_of(&m.storage)).collect();
            if !sess.epochs.as_slice().iter().all(|e| present.contains(e)) {
                return Err(api(412, "epoch", Details::default()));
            }
            if let Some(e) = sess.finished {
                return Ok(FinishAnswer::Done(e));
            }
            // The target's condition first: a write that cannot pass has
            // nothing to send (21.7).
            if let UploadTarget::Replace { file, condition } = &sess.start.target {
                let i = Self::parse_id(file).ok_or_else(not_found)?;
                s.check_file_condition(i, condition)?;
            }
            // Built in manifest order from what was received or is found
            // in the target's mount now (21.7 step 1).
            let found = s.chunks_in_mount(s.target_mount(&sess.start.target));
            let by_hash: BTreeMap<Hash, &Vec<u8>> =
                sess.received.values().map(|b| (Hash::of(b), b)).collect();
            let mut body = Vec::new();
            let mut need = Vec::new();
            let mut seen = BTreeSet::new();
            for (i, c) in (0u64..).zip(sess.start.manifest.chunks()) {
                let h = Hash(*c.hash.as_bytes());
                match by_hash.get(&h).copied().or_else(|| found.get(&h)) {
                    Some(b) => body.extend_from_slice(b),
                    None => {
                        if seen.insert(h) {
                            need.push(i);
                        }
                    }
                }
            }
            if !need.is_empty() {
                return Err(api(
                    409,
                    "blocks_missing",
                    Details {
                        missing: need,
                        ..Details::default()
                    },
                ));
            }
            if Hash::of(&body) != Hash(*sess.start.manifest.hash().as_bytes()) {
                return Err(api(422, "hash_mismatch", Details::default()));
            }
            let entry = s.commit_upload(
                &sess.start.target,
                &body,
                sess.start.mtime_us,
                sess.start.exec,
            )?;
            if let Some(x) = s.block_uploads.get_mut(id) {
                x.finished = Some(entry.clone());
            }
            Ok(FinishAnswer::Done(entry))
        })
    }

    fn blocks_abort(&mut self, id: &str) -> RemoteResult<()> {
        self.check_session_call("blocks_abort", id);
        self.guarded("blocks_abort", |s| {
            s.block_uploads.remove(id);
            Ok(())
        })
    }

    fn manifest(&mut self, id: &RemoteId, etag: &Etag) -> RemoteResult<ManifestAnswer> {
        self.check_call("manifest", &[id], &[], Some(id), false);
        if let Some(Err(e)) = self.fault("manifest") {
            return Err(e);
        }
        let Some(limits) = self.limits.blocks else {
            return Err(not_found());
        };
        let i = Self::parse_id(id).ok_or_else(not_found)?;
        self.check_file_condition(i, &FileCondition::IfMatch(etag.clone()))?;
        let e = &self.entries[&i];
        let unsupported = |reason: &str| {
            api(
                409,
                "blocks_unsupported",
                Details {
                    reason: Some(reason.into()),
                    ..Details::default()
                },
            )
        };
        if e.hash.is_none() {
            return Err(unsupported("hash_unknown"));
        }
        let mut c = hearth_sync_chunk::Chunker::new();
        c.update(&e.content);
        let manifest = hearth_sync_chunk::Manifest::build(c.finish(), limits.manifest_limits())
            .map_err(|err| {
                unsupported(if err.reason() == Some("small") {
                    "small"
                } else {
                    "large"
                })
            })?;
        Ok(ManifestAnswer::Ready {
            id: id.clone(),
            etag: Etag(format!("t{}", e.etag)),
            manifest: manifest.to_parts(),
        })
    }

    fn hashes_have(&mut self, mount: &MountId, hashes: &[Hash]) -> RemoteResult<Vec<HaveHash>> {
        self.check_call("hashes_have", &[], &[], None, false);
        if let Some(Err(e)) = self.fault("hashes_have") {
            return Err(e);
        }
        // Within the mount named, current files only (section 12, R20).
        let m = self.mount_named(mount)?;
        let mut out = Vec::new();
        for h in hashes {
            if let Some(e) = self
                .entries
                .values()
                .find(|e| e.hash == Some(*h) && self.mount_of(e.id) == Some(m))
            {
                out.push(HaveHash {
                    hash: *h,
                    id: Self::rid(e.id),
                    size: e.content.len() as u64,
                });
            }
        }
        Ok(out)
    }
}

/// The minute the fake takes every restore at, in UTC and written as the
/// contract writes it (section 4, changelog (s): the minute in UTC
/// whatever the server's time zone, Go's layout "2006-01-02 15.04"). The
/// fake keeps no clock of its own, so every restore is taken at this one
/// UTC minute, and a device's local time zone never enters the name.
pub const RESTORE_MINUTE: &str = "2026-12-02 10.00";

/// A restored item's name when its own is held (contract (r), section 4):
/// `<stem> (restored <minute>)<ext>`, the extension split for a file only,
/// from its last dot when that dot is not the first character.
#[must_use]
pub fn restored_name(name: &str, kind: Kind, minute: &str) -> String {
    let split = match kind {
        Kind::File => name.rfind('.').filter(|i| *i > 0),
        Kind::Folder => None,
    };
    match split {
        Some(i) => format!("{} (restored {minute}){}", &name[..i], &name[i..]),
        None => format!("{name} (restored {minute})"),
    }
}

#[cfg(test)]
mod tests {
    //! The bulk writer for benchmarks builds the world `client_write`
    //! builds, entry for entry.

    use super::FakeRemote;

    #[test]
    fn the_bulk_writer_builds_what_client_write_builds() {
        let files: Vec<(Vec<String>, Vec<u8>)> = (0..250)
            .map(|i| {
                let name = format!("f{i}");
                (
                    vec![format!("d{}", i / 100), name.clone()],
                    name.into_bytes(),
                )
            })
            .collect();
        let mut one_by_one = FakeRemote::new();
        for (path, body) in &files {
            let names: Vec<&str> = path.iter().map(String::as_str).collect();
            one_by_one.client_write(&names, body);
        }
        let mut bulk = FakeRemote::new();
        bulk.client_write_new_files(&files);
        assert_eq!(
            format!("{:?}", one_by_one.entries),
            format!("{:?}", bulk.entries)
        );
        assert_eq!(
            format!("{:?}", one_by_one.storages),
            format!("{:?}", bulk.storages)
        );
    }
}
