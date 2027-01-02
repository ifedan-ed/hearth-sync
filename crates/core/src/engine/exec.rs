//! The executor: one step of one operation at a time, each step ending at
//! a durable point (docs/sync.md 3.6, 3.7, 3.10).
//!
//! The order of effects is the plan's: intent first (the operation's row
//! exists before its first effect), effects idempotent or detectable (temp
//! names and session ids derived from the operation's id; the place an old
//! file is put aside written down before the rename), completion last (the
//! pictures change in the transaction that removes the operation).
//!
//! What every step checks before it touches anything: the item is still
//! what the planner saw. A local file about to be replaced or moved must
//! have the file id and metadata of its local picture (else a local edit
//! arrived: back to the planner); a remote write carries the condition the
//! planner gave it (I3). A step never guesses: when the world is not what
//! it expects, it hands the node back to the planner.
//!
//! What this module keeps true beyond that:
//!
//! - Between a download's swap and the check of what it replaced nothing
//!   else happens: the check is the same step's next action (R24). A
//!   removal from the disk takes the same path without the new file: the
//!   file is renamed to the operation's temporary name and examined there
//!   in the same step, so no edit can slip in between the look and the
//!   removal (I2, 3.7).
//! - What a removal takes away is only ever the synced content: anything
//!   else goes back to its name, or beside it as a conflict copy (I2). The
//!   synced content is removed: Hearth is the source of truth (R55, the
//!   owner's ruling of 2026-12-06), on outside storage as everywhere
//!   else (docs/decisions.md, 2026-12-06: outside storage is synced like
//!   any folder, as Nextcloud's client does once the person allowed it).
//! - An upload whose session was started never leaves the journal before
//!   the session is aborted on Hearth, unless it succeeded (R26).
//! - A write that may have reached Hearth with its answer lost (tried
//!   before, or a finish sent) is settled from Hearth's side before the
//!   item's present state decides anything: its own echo is paired with
//!   its node (8.5), never downloaded as somebody else's.
//! - No request Hearth refused for the state it assumed (412, 404, 409)
//!   is sent again unchanged: the refusal makes the mount's feed be read
//!   before the next plan, and an operation about to repeat it reads the
//!   entry instead (E23).
//! - No entry leaves the remote picture because of a 404 (R22 part 4), and
//!   an answer that cannot be true is not applied (part 3).
//! - "Hearth's trash has it" is recorded for a held file only when a
//!   `trashed` marker took its entry (R37).
//! - No step of a removal, a replace or a move on Hearth runs unless the
//!   root marker and the volume are the ones set up at that moment (I6).
//! - While a folder listing is pending, no removal that has not begun
//!   runs (contract 6.3).
//! - A full disk holds back only the item that does not fit: a download
//!   begins only when the free space covers it, the reserve and what the
//!   downloads under way have still to write; otherwise, and on any disk
//!   call refused for lack of space, the item is listed waiting for space
//!   and everything else goes on (I10). It is never a pause.
//! - A file another program holds open is never written into: a download
//!   swaps only by the disk's atomic exchange, and when the disk refuses
//!   that because the file is in use nothing has moved, so the download
//!   is back before its swap and waits there with its bytes (I2, 3.10).
//!   At the second such refusal in a row the item is listed `in_use`, and
//!   the download stays in the journal: its next try (the slow timer, or
//!   a read of its folder) is the swap alone, with no request.
//! - No step runs of an operation whose node, or the folder it goes into,
//!   is an item missing but not yet confirmed gone or below one (the
//!   scanner's "missing, not yet confirmed"), except in the replaced
//!   file's window (R24) and an abort (R26).

use super::late_writes::Wait;
use super::overlay::Overlay;
use super::remote_sync::Upserted;
use super::scan::read_hash;
use super::{Engine, EngineResult, OpRuntime};
use crate::env::Env;
use crate::failure::{Failure, backoff_ms, classify_fs, classify_remote};
use crate::fs::{FsError, FsResult, layout};
use crate::ids::{Hash, Kind, MountId, NodeId, Perms, RemoteId};
use crate::names::{LocalName, LocalPath, conflict_name, format_date, key_of_str, to_nfc};
use crate::remote::{
    ChunkSend, Entry, EntryInfo, Epochs, ErrorCode, FileCondition, FinishAnswer, MoveCondition,
    MoveRequest, ReadAsk, RemoteError, RemoteResult, UploadStart, UploadState, UploadTarget,
    WholeUpload,
};
use crate::store::{Batch, MetaKey, Store, Write};
use crate::tree::{
    Condition, ConflictRow, LocalRow, NodeRecord, OpKind, OpRow, OpState, ProblemKind, ProblemRow,
    RemoteRow, RowSource, Subject, SyncedRow, TransferRow,
};
use crate::view;
use std::collections::{BTreeMap, BTreeSet};

pub(super) mod at_name;
pub(super) mod blocks;
pub(super) mod group;
pub(super) mod looks;
mod swap;
use group::{Answer, Ask, WholeAsk};
pub(super) use swap::SwapRefusal;

/// Where a new file's landing stands in the run that looked at its name
/// (`OpRuntime::landing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Landing {
    /// The name was looked at and found free, and the `Swapping` row
    /// written: the rename is next (`download_land`).
    Looked,
    /// The rename was made; the flush of the folders it changed is asked
    /// or under way.
    Moved,
}

/// What one step of an operation came to.
enum Outcome {
    /// A durable point was reached; these writes record it.
    Continue(Batch),
    /// The step came to a call that is made together with other steps'
    /// (`group`) and waits for it: nothing is recorded, and the step is
    /// run again from its beginning when the answer is in hand.
    Parked,
    /// The operation is complete; these writes change the pictures.
    Done(Batch),
    /// The operation leaves the journal having changed nothing on either
    /// side but what these writes record, and its node is listed with this
    /// reason until it or what it waits for changes (the computer's trash
    /// refused a removal, which was undone: 3.7).
    Listed(Batch, ProblemKind, String),
    /// It failed (boxed: the failure carries an entry, the other variants
    /// only a list).
    Fail(Box<Fail>),
    /// Hearth's answer cannot be true (sync-api.md 6.6 rule 9): it is not
    /// applied, the operation is dropped without being sent again, and
    /// its mount is resynced, with the mount that holds the id the answer
    /// gave, when that is another.
    Impossible(Option<crate::ids::MountId>),
}

/// Whether an operation was tried before and may have changed Hearth with
/// no answer heard: a one-request upload, a folder made or a move (a lost
/// answer, or a stop: `start_recover`), or a removal. An upload with a session asks the
/// session instead.
fn possibly_made(op: &OpRow) -> bool {
    op.attempt > 0
        && op.state == OpState::Planned
        && matches!(
            op.kind,
            OpKind::Upload
                | OpKind::UploadNew
                | OpKind::MkdirRemote
                | OpKind::MoveRemote
                | OpKind::DeleteRemote
                | OpKind::DeleteRemoteFolder
        )
}

/// A failure with what the engine should take in from it.
// Each flag is one independent fact a failure carries (8.4), read where it is
// acted on.
#[allow(clippy::struct_excessive_bools)]
struct Fail {
    failure: Failure,
    /// Hearth has the file sent, and its entry cannot be this file's any
    /// more: it stays and is to be sent again as a new one, which counts
    /// as a refusal does (`Engine::upload_answered_again`).
    sent_again: bool,
    /// Folders to read again.
    rescan: Vec<NodeId>,
    /// The disk refused the step for its access rules.
    denied: bool,
    /// The local file's hash is to be computed again.
    rehash: bool,
    /// The failure is Hearth's answer to a request that may change it, or
    /// the want of one: something was asked in this try.
    asked: bool,
    /// Hearth refused the request itself, and the step plans again on its
    /// own account of that: nothing of this try is unheard.
    answered: bool,
    /// Hearth answered 404 `not_found`: the feed must explain it before
    /// anything is planned again (rule 8).
    not_found: bool,
    /// Hearth named a mount whose storage is down (R31), with its
    /// `Retry-After`.
    mount_down: Option<(crate::ids::MountId, Option<u64>)>,
    /// Whose quota a 507 said is used up (R35).
    quota_owner: Option<String>,
    /// Hearth refused the request because the entry, its condition or
    /// its place is not what was assumed (412, 404, 409 and their kin):
    /// the same request is not sent again before Hearth's present state
    /// is read (E23, `Engine::refused`).
    refusal: bool,
    /// Hearth answered 428 with `details.condition` `"epoch"` (8.1): it
    /// holds this device to `X-Hearth-Epoch`, and the store no longer said
    /// so (a lost database). The flag is written before the item is
    /// listed, so its next try carries the epochs.
    epochs_owed: bool,
    /// A 423's lock with a known end (`details.lock.until`, in Hearth's
    /// microseconds): the item is tried once more then (R46).
    lock_until_us: Option<i64>,
    /// No answer came (`RemoteError::Lost`): the operation waits out the
    /// outage, and is tried at once when Hearth answers again
    /// (`Engine::lost_ops`).
    lost: bool,
    /// The request went out, and Hearth may be at work on it still: no
    /// answer came, and not for want of a connection.
    maybe_made: bool,
    /// The disk refused the step because another program holds the item
    /// open (`FsError::InUse`): counted, and listed `in_use` at the
    /// second such failure in a row (`IN_USE_BEFORE_LISTING`).
    in_use: bool,
    /// Hearth refused the request 403 `no_permission`: when the rights
    /// the device holds allow the write, the mounts are read again
    /// (`Engine::refused_against_held_rights`).
    no_permission: bool,
}

impl Fail {
    fn new(failure: Failure) -> Fail {
        Fail {
            failure,
            sent_again: false,
            rescan: Vec::new(),
            denied: false,
            rehash: false,
            asked: false,
            answered: false,
            not_found: false,
            mount_down: None,
            quota_owner: None,
            refusal: false,
            epochs_owed: false,
            lock_until_us: None,
            lost: false,
            maybe_made: false,
            in_use: false,
            no_permission: false,
        }
    }

    fn replan() -> Fail {
        Fail::new(Failure::Replan)
    }

    fn remote(e: &RemoteError) -> Fail {
        let mut f = Fail::new(classify_remote(e));
        f.asked = true;
        f.no_permission = e.code() == Some(&ErrorCode::NoPermission);
        f.not_found = e.code() == Some(&ErrorCode::NotFound);
        f.refusal = e
            .code()
            .is_some_and(crate::failure::refuses_the_assumed_state);
        f.mount_down = super::remote_sync::mount_named_down(e);
        f.maybe_made = matches!(e, RemoteError::Lost(_));
        f.lost = f.maybe_made || matches!(e, RemoteError::NotSent(_));
        if let RemoteError::Api(a) = e {
            f.epochs_owed = a.code == ErrorCode::PreconditionRequired
                && a.details.condition.as_deref() == Some("epoch");
        }
        if let RemoteError::Api(a) = e
            && a.code == ErrorCode::Quota
        {
            f.quota_owner.clone_from(&a.details.owner);
        }
        if let RemoteError::Api(a) = e
            && a.code == ErrorCode::Locked
        {
            f.lock_until_us = a.details.lock.as_ref().and_then(|l| l.until_us);
        }
        f
    }

    fn fs(e: &FsError) -> Fail {
        let mut f = Fail::new(classify_fs(e));
        f.in_use = *e == FsError::InUse;
        f.denied = *e == FsError::PermissionDenied;
        f
    }

    /// Reads the folder `n` before the node is planned again: the step
    /// failed in a way that may mean the disk is not as the tree says.
    /// Not after an in-use refusal: the disk then refused the step whole,
    /// and moved nothing to learn about. A read of the folder is also a
    /// hint that tries an item listed in use again at once (3.10), so a
    /// read asked for here tried the refused step again at every pass, for
    /// ever: a folder holding a file open on NTFS, whose move the disk
    /// refused (the lead's ruling of 2026-12-01; `tests::in_use`).
    /// Nor after a refusal for the disk's access rules, for the same
    /// reason: a read of the folder is the hint that tries an item listed
    /// `denied` again (E22, E39), and the refused rename was tried at every
    /// pass without end (E141; I7).
    fn rescan(mut self, n: Option<NodeId>) -> Fail {
        if !self.in_use && !self.denied {
            self.rescan.extend(n);
        }
        self
    }
}

/// How often the removal of a folder is tried while a folder above it is on
/// its way between two places (`Engine::op_remove_local_folder`).
const TRIES_ON_ITS_WAY: u32 = 10;

/// Whether a creation's file on the device is as its operation planned
/// it: hashed, with the content planned, at the folder and the name (in
/// NFC, as Hearth compares names) it is to be made at.
fn creation_as_planned(op: &OpRow, rec: &NodeRecord) -> bool {
    rec.local.as_ref().is_some_and(|l| {
        l.hash.is_some()
            && l.hash == op.expect_hash
            && l.parent == op.target_parent
            && op
                .target_name
                .as_deref()
                .is_some_and(|t| l.name.as_str().map(to_nfc).as_deref() == Some(&*to_nfc(t)))
    })
}

/// Whether a server copy (9.6) was refused for its source, so that the
/// file is uploaded instead: the source gone (404) or no longer holding
/// the bytes (409 `hash_unknown`, 412 on its condition), a folder, on
/// other storage, or across an encryption boundary. The hash check that
/// chose it is a hint (12), and none of these says anything of the place
/// the file is to take. Every other answer does, or stops the plan, and
/// is taken as the upload's own (E43).
fn copy_refused_for_its_source(e: &RemoteError) -> bool {
    matches!(
        e.code(),
        Some(
            ErrorCode::NotFound
                | ErrorCode::HashUnknown
                | ErrorCode::Precondition
                | ErrorCode::IsFolder
                | ErrorCode::CrossStorage
                | ErrorCode::Crypt
        )
    )
}

/// Whether two operations would send the same request: the same kind,
/// node, condition, target and content. The journal's own fields (id,
/// state, tries, times) do not count.
fn same_request(a: &OpRow, b: &OpRow) -> bool {
    a.kind == b.kind
        && a.node == b.node
        && a.condition == b.condition
        && a.target_parent == b.target_parent
        && a.target_name == b.target_name
        && a.expect_hash == b.expect_hash
}

impl<S: Store> Engine<S> {
    /// Whether an item belongs to a mount whose folder the person removed
    /// from the device (`view::mount_folder_removed`, the planner's own
    /// rule, asked of the item's mount). The mount's own root is not such
    /// an item, and home has no folder to remove.
    fn in_a_removed_mount(&self, n: NodeId) -> EngineResult<bool> {
        let Some(rec) = self.store.node(n)? else {
            return Ok(false);
        };
        let Some(mount) = self.store.mounts()?.into_iter().find(|m| m.id == rec.mount) else {
            return Ok(false);
        };
        Ok(mount.root_node != n
            && view::mount_folder_removed(&self.store, &self.absent_roots, &mount)?)
    }

    /// The folder of a synced mount that the item's place on the device
    /// lies in, when what stands at that folder's place is not the
    /// mount's own folder any more: nothing, a file, or another folder
    /// (the person removed the mount's folder and made their own there,
    /// which is theirs: E70). `Own` for an item in home and for one whose
    /// mount's folder stands as known; `NotKnown` where the disk does not
    /// answer, and then nothing is sent either.
    ///
    /// The step's guard for a write to Hearth made from the device's
    /// state (`sends_what_stands_in_a_mounts_folder`): the looks at the
    /// item itself say that the file is the pictured one at its path,
    /// not that the folder above it is still the share's. A move into a
    /// share in the journal, the share's folder then replaced by the
    /// person's own with the file put into it, went out when no read
    /// came before the step's next try (a call of the disk failed, the
    /// watcher silent): a file in the person's own folder was sent into
    /// the share (E102; I3, the review of E100, note 5).
    ///
    /// Its cost: a walk up the item's folders in the store and one look
    /// at the mount's folder; on a volume without birth times, where a
    /// folder is known by what it holds, a listing of that one folder.
    /// Nothing for an item in home.
    fn mounts_folder_above_not_its_own(
        &mut self,
        env: &mut Env<'_>,
        n: NodeId,
    ) -> EngineResult<MountsFolder> {
        // An item with no picture here stands where Hearth has it.
        let rec = self.store.node(n)?;
        let mut cur = match rec.map(|r| (r.local, r.remote)) {
            Some((Some(l), _)) => l.parent,
            Some((None, Some(r))) => match &r.parent {
                Some(p) => self.store.node_by_remote(p)?,
                None => None,
            },
            _ => None,
        };
        // No tree is deeper than its nodes; the bound only ends a walk
        // through pictures that are not a tree.
        for _ in 0..10_000 {
            let Some(folder) = cur else {
                return Ok(MountsFolder::Own);
            };
            let Some(l) = self.store.node(folder)?.and_then(|r| r.local) else {
                return Ok(MountsFolder::Own);
            };
            if !self.is_synced_mount_folder(folder)? {
                cur = l.parent;
                continue;
            }
            let Some(path) = view::local_path(&self.store, folder)? else {
                return Ok(MountsFolder::Own);
            };
            // Where the disk does not answer (the look, or the listing
            // a volume without birth times needs to know the folder by),
            // nothing says the folder is the mount's, so nothing is sent
            // on that belief. (Taken for "the mount's own", one failed
            // look sent the write the guard is there to hold: the review
            // of E102.)
            let m = match self.outside(env)?.fs.stat(&path) {
                Ok(Some(m)) if m.kind == crate::fs::EntryKind::Folder => m,
                Ok(_) => return Ok(MountsFolder::NotOwn(folder)),
                Err(e) => return Ok(MountsFolder::NotKnown(folder, e)),
            };
            return Ok(match self.folder_known_or_unlistable(env, &l, &path, &m)? {
                Ok(true) => MountsFolder::Own,
                Ok(false) => MountsFolder::NotOwn(folder),
                Err(e) => MountsFolder::NotKnown(folder, e),
            });
        }
        Ok(MountsFolder::Own)
    }

    /// The failure of a step of `op` that is not to send what stands on the
    /// device at the place of `n`, when the folder of the mount there is
    /// not known to be the mount's own (`mounts_folder_above_not_its_own`).
    /// The folder above it is read.
    ///
    /// Where that read cannot be made, nothing tells of the person's
    /// folder and the item is planned the same again: from the second time
    /// in a row on, the write waits, longer each time (E146).
    fn not_the_mounts_folder(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        n: NodeId,
    ) -> EngineResult<Option<Fail>> {
        Ok(match self.mounts_folder_above_not_its_own(env, n)? {
            MountsFolder::Own => {
                self.not_own_in_a_row.remove(&n);
                None
            }
            MountsFolder::NotOwn(folder) => {
                let above = self.folder_above(folder)?;
                let times = self.not_own_in_a_row.entry(n).or_insert(0);
                *times = times.saturating_add(1);
                let mut f = Fail::replan();
                if *times > 1 && op.attempt == 0 && op.state == OpState::Planned {
                    let s = 1u64 << (*times - 1).min(30);
                    let after_s = Some(s.min(self.cfg.backoff_cap_ms / 1000));
                    f = Fail::new(Failure::Retry { after_s });
                }
                Some(f.rescan(above).rescan(self.root))
            }
            // The look failed: the step fails as any step the disk refused
            // does (tried again after its wait, listed if it goes on), and
            // the folder above is read meanwhile. A write that may have
            // reached Hearth is settled before it is listed (E146).
            MountsFolder::NotKnown(folder, e) => {
                let above = self.folder_above(folder)?;
                let listed = matches!(classify_fs(&e), Failure::WaitForChange(..));
                let f = if listed && (possibly_made(op) || has_session(op)) {
                    Fail::replan()
                } else {
                    Fail::fs(&e)
                };
                Some(f.rescan(above))
            }
        })
    }

    /// The folder the folder `n` stands in on the device.
    fn folder_above(&self, n: NodeId) -> EngineResult<Option<NodeId>> {
        Ok(self
            .store
            .node(n)?
            .and_then(|r| r.local)
            .and_then(|l| l.parent))
    }

    /// Whether an item may send its write to Hearth: it is not listed for
    /// a cause R46's slow retry waits out, or that retry is due: a whole
    /// period since its listing was written (or a listing written later
    /// than now, by a run whose clock was set back since), as
    /// `slow_retries_due` has it.
    fn slow_retry_due(&self, n: NodeId, now: i64) -> EngineResult<bool> {
        let Some(p) = self.store.problem(&Subject::Node(n))? else {
            return Ok(true);
        };
        if !p.kind.waits_for_the_slow_retry() {
            return Ok(true);
        }
        let due = p.last_ns.saturating_add(self.retry_after(n, p.kind)?);
        Ok(now >= due || p.last_ns > now)
    }
}

/// Whether the item's place on the device is the place the move `op`
/// takes its entry to on Hearth (`Engine::op_move_remote`).
fn stands_where_its_move_goes(l: &LocalRow, op: &OpRow, name: &str) -> bool {
    l.parent == op.target_parent && l.name.as_str().map(to_nfc).as_deref() == Some(&*to_nfc(name))
}

/// What a look at the mount's folder above an item said
/// (`Engine::mounts_folder_above_not_its_own`).
enum MountsFolder {
    /// The item is in home, or the mount's folder stands as known.
    Own,
    /// Nothing, a file or another folder stands at the mount's place.
    NotOwn(NodeId),
    /// The disk did not answer about the folder.
    NotKnown(NodeId, FsError),
}

/// Whether an operation of this kind sends to Hearth what stands on the
/// device at the item's place: a content, a new folder, or a move the
/// person made. Such a write is the person's only while the mount's
/// folder it stands in is the mount's own
/// (`Engine::mounts_folder_above_not_its_own`). A removal is not one: it
/// sends that something is gone, which no folder standing there now can
/// make untrue.
fn sends_what_stands_in_a_mounts_folder(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::Upload | OpKind::UploadNew | OpKind::MkdirRemote | OpKind::MoveRemote
    )
}

/// Whether an operation of this kind sends a write to Hearth (the
/// requests R46's slow retry holds back).
fn writes_to_hearth(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::Upload
            | OpKind::UploadNew
            | OpKind::MkdirRemote
            | OpKind::MoveRemote
            | OpKind::DeleteRemote
            | OpKind::DeleteRemoteFolder
            | OpKind::ConflictAsideRemote
            | OpKind::SwapRemote
    )
}

/// A request Hearth refused for the state it assumed (E23): the
/// operation as it was planned and the node's entry id at that moment.
/// Held until the entry is read.
#[derive(Clone, Debug)]
pub(super) struct Refused {
    /// The refused operation; none for a hold on every write of the node:
    /// one a start read back from the store (`MetaKey::RefusedEntries`),
    /// or one whose entry was read older than it is held.
    op: Option<OpRow>,
    /// The node's entry on Hearth when it was refused.
    remote: Option<RemoteId>,
    /// The entry was read, and was older than it is held
    /// (`Engine::read_before_repeating`).
    older: bool,
}

/// An item on the disk: its folder, name and content.
type OnDisk = (Option<NodeId>, crate::names::LocalName, Option<Hash>);

/// Refusals of one node in a row, none of its requests having gone through
/// between them (`Engine::refused_in_a_row`).
#[derive(Clone, Debug, Default)]
pub(super) struct InARow {
    /// How many.
    refused: u32,
    /// How often the file went up and is to go up again as a new one.
    sent: u32,
    /// What the item on the disk was: its folder, name and content. Once it
    /// is another, the count and the wait end.
    item: Option<OnDisk>,
    /// When the node, listed for them, is tried again; none while it is not
    /// listed, or once that time came.
    pub(super) try_at_ns: Option<i64>,
}

/// After how many refusals in a row an item is listed and left alone for a
/// while. A true refusal says that Hearth changed in the moment between a
/// read and the request; that it did so each time, this often, is rare, and
/// costs the item a wait.
const REFUSALS_BEFORE_LISTING: u32 = 5;

impl Refused {
    /// A hold read back from the store at a start (`Engine::load_refused`):
    /// on every write of the node, until the entry `remote` is read.
    pub(super) fn read_back(remote: RemoteId) -> Refused {
        Refused {
            op: None,
            remote: Some(remote),
            older: false,
        }
    }

    /// The node's entry when it was refused.
    pub(super) fn remote(&self) -> Option<&RemoteId> {
        self.remote.as_ref()
    }
}

/// Whether a read of a file to upload failed because the file is not
/// where the tree has it (moved or removed unseen), so its folder is read
/// before it is planned again (E57). A refusal of the disk (`denied`, in
/// use) is not: the item is listed and read again when it may be, and a
/// read of its folder would only plan the same upload again, refused
/// again, for ever (found with E72's scene: an edit denied after it was
/// read, its folder deleted on Hearth).
fn not_there(e: &FsError) -> bool {
    matches!(e, FsError::NotFound | FsError::NotAFolder)
}

// The answer every step gives, so a step ends with `return fail(...)`.
#[allow(clippy::unnecessary_wraps)]
fn fail(f: Fail) -> EngineResult<Outcome> {
    Ok(Outcome::Fail(Box::new(f)))
}

/// What `clear_window_temp` left under an operation's temporary name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowTemp {
    /// Nothing: the operation may leave the journal.
    Clear,
    /// A download's own bytes (its `new_file_id`, before the exchange)
    /// whose removal the disk refused: Hearth's content, nobody else's.
    OwnBytes,
    /// The file the operation took aside (the replaced or the deleted
    /// file), or something the disk would not let be told apart: it is
    /// kept, and only `WINDOW_TRIES` tries put it back.
    Held,
}

/// How many times the step that completes R24's window (a download's
/// swap and the check of what it replaced, a removal's check) is tried
/// when its place is not as expected before the file under the temporary
/// name is put back at a free name and the window closes (`fail_op`; the
/// lead's ruling of 2026-12-06 on seed 23768: the window holds every
/// other piece of work, so it must end).
pub(super) const WINDOW_TRIES: u32 = 3;

/// How many transfers of the same content in a row may fail their hash
/// check before the item is listed `HashMismatch`. One altered transfer
/// is a fault on the way (a proxy, a flaky network card, the disk under
/// a temp file), not a verdict on Hearth's or the device's copy (E13);
/// three in a row of the same content are more likely the copy itself,
/// and the person should see it. A listed item is tried again on the
/// slow timer and at once when its content changes on either side.
pub(super) const MISMATCHES_BEFORE_LISTING: u32 = 3;

/// How many steps of one item in a row the disk may refuse because
/// another program holds it open before the item is listed `in_use`
/// (3.10, at Hearth c609e721: "after two failures in a row for that
/// reason"). The first is retried with the backoff like any passing
/// fault; from the second the item waits for the slow timer or a read of
/// its folder, and nothing else waits for it.
pub(super) const IN_USE_BEFORE_LISTING: u32 = 2;

/// The content a transfer that failed its hash check was moving: the
/// count of failures in a row starts again when it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Transferred {
    /// A download of Hearth's content at this etag, which should hash so.
    Download(crate::ids::Etag, Hash),
    /// An upload of the device's content with this hash.
    Upload(Hash),
}

/// Transfers of one node that failed their hash check in a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Mismatch {
    /// What was being moved.
    pub(super) what: Transferred,
    /// How many in a row failed.
    pub(super) count: u32,
    /// When the next transfer of the node may begin (the transfer
    /// backoff; a new operation is held until then).
    pub(super) retry_at_ns: i64,
}

/// Whether an upload's session exists on Hearth, as far as the journal
/// says: from the durable point after its start until it is done.
pub(super) fn has_session(op: &OpRow) -> bool {
    matches!(op.kind, OpKind::Upload | OpKind::UploadNew)
        && matches!(op.state, OpState::Transferring | OpState::Finishing)
}

/// The largest file sent with its content while it is listed for a lock.
const SENT_AT_A_LOCK: u64 = 64 << 10;

/// Whether an operation removes an item on either side.
pub(super) fn is_removal(kind: OpKind) -> bool {
    matches!(
        kind,
        OpKind::DeleteLocal
            | OpKind::RemoveLocalFolder
            | OpKind::DeleteRemote
            | OpKind::DeleteRemoteFolder
    )
}

/// Makes a rename durable (E28): flushes the folder it entered and, when
/// it is another, the folder it left. A file system commits a rename with
/// the folder it enters (ext4's directory journal; the simulator's disk
/// does the same), so a flush of the folder left alone lets a power cut
/// undo the rename after the journal recorded it done: a file moved into
/// a temporary name came back at its old name with no node, and was sent
/// up again as somebody's new file (E24, E28). The caller records the
/// rename as done only after this returns `Ok`; on an error the operation
/// stays as it was and its next try flushes again.
pub(super) fn flush_rename(env: &mut Env<'_>, from: &LocalPath, to: &LocalPath) -> FsResult<()> {
    for d in rename_dirs(from, to) {
        env.fs.sync_dir(&d)?;
    }
    Ok(())
}

/// The folders whose flush makes a rename durable (`flush_rename`): the
/// one it entered and, when it is another, the one it left, in that
/// order.
fn rename_dirs(from: &LocalPath, to: &LocalPath) -> Vec<LocalPath> {
    let entered = to.parent();
    let left = from.parent().filter(|d| Some(d) != entered.as_ref());
    entered.into_iter().chain(left).collect()
}

/// Makes a folder (one level) and makes it durable in the folder it is in
/// (E33, the E28 family): a file system commits a new entry with the
/// folder that holds it, so without the flush a power cut takes away a
/// folder already recorded as synced, and the next start reads it as
/// deleted by the person and deletes it on Hearth. `Exists` is returned as
/// the disk gives it, after the flush: a folder an earlier try made and
/// did not flush is made durable all the same. The caller records the
/// folder only after this returns.
pub(super) fn mkdir_durably(env: &mut Env<'_>, path: &LocalPath) -> FsResult<()> {
    let made = env.fs.mkdir(path);
    if matches!(made, Ok(()) | Err(FsError::Exists))
        && let Some(parent) = path.parent()
    {
        env.fs.sync_dir(&parent)?;
    }
    made
}

/// Removes one of the engine's temp files for good and makes the removal
/// durable (E29): the file goes, then the folder it was in is flushed. A
/// file system commits a removal with the folder it leaves, so without the
/// flush a power cut brings the file back after the operation that named
/// it has left the journal; the next start then finds a temp file no
/// operation names and lists it `recovered`, which is true only after a
/// lost database. A file already gone counts as removed (an earlier try
/// removed it and stopped before the flush), and so does a temp folder
/// that is gone. The caller lets the operation leave the journal only
/// after this returns `Ok`.
pub(super) fn remove_temp_durably(env: &mut Env<'_>, temp: &LocalPath) -> FsResult<()> {
    match env.fs.remove_temp(temp) {
        Ok(()) | Err(FsError::NotFound) => {}
        Err(e) => return Err(e),
    }
    if let Some(d) = temp.parent() {
        match env.fs.sync_dir(&d) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The end of 1970 in microseconds: a time from Hearth at or before it is
/// "zero or 1970" (3.15).
const END_OF_1970_US: i64 = 365 * 86_400 * 1_000_000;

/// A modification time Hearth gave (µs), as the engine uses it: written
/// on a downloaded file, or dated into the name of a conflict copy made on
/// Hearth. Zero or 1970 is no real time (a client that never set one, the
/// Nextcloud client's history in the plan's section 9), so it is replaced
/// by the clock's now (3.15): never a file dated 1970, never a copy named
/// "1970-01-01" (E24).
fn hearth_mtime_ns(mtime_us: i64, now_ns: i64) -> i64 {
    if mtime_us > END_OF_1970_US {
        mtime_us.saturating_mul(1000)
    } else {
        now_ns
    }
}

/// The contract's file condition from the planner's condition.
fn file_condition(c: Option<&Condition>) -> Option<FileCondition> {
    match c {
        Some(Condition::IfMatch(e)) => Some(FileCondition::IfMatch(e.clone())),
        Some(Condition::IfHash(h)) => Some(FileCondition::IfHash(*h)),
        _ => None,
    }
}

/// A picture written after the engine's own rename carries a hash only
/// for the size and modification time the hash was read from: where the
/// file at the new name differs in either from the picture the step was
/// planned on, the picture is written without a hash, so the file is
/// read and its content synced. With the old hash, the next read of the
/// folder found the metadata equal and kept it, and the content on the
/// disk was never seen (review of 2026-12-04, second round, finding 1).
///
/// The second half of one rule, beside the look before the rename
/// (`is_the_pictured_item`): a save can fall between that look and the
/// rename, and a rename finished after a refusal or a crash runs with
/// no look at all
/// (`rv8_q3_a_save_into_the_file_between_the_two_renames_of_a_case_only_rename`).
/// After a step aside the kit cannot act between the look and the
/// rename, so no scene needs it there alone (mutant X4 survives).
fn hash_only_for_what_it_was_read_from(planned: &LocalRow, written: &mut LocalRow) {
    if written.kind == Kind::File
        && (written.size != planned.size || written.mtime_ns != planned.mtime_ns)
    {
        written.hash = None;
    }
}

impl<S: Store> Engine<S> {
    /// One step of one runnable operation, chosen by the scheduler
    /// (`choose_op`, with the holds that keep an operation back now: a
    /// mount whose storage is down, R31; temp files of an earlier life not
    /// yet taken in, R17 and R24 (e); a folder listing pending, contract
    /// 6.3; an item missing, not yet confirmed). False when none is
    /// runnable now.
    pub(super) fn op_work(&mut self, env: &mut Env<'_>, now: i64) -> EngineResult<bool> {
        let op = self.choose_op(env.scheduler, now)?;
        self.work_on(env, op, now)
    }

    /// `op_work` for a file's transfer alone (`choose_transfer`).
    pub(super) fn transfer_work(&mut self, env: &mut Env<'_>, now: i64) -> EngineResult<bool> {
        let op = self.choose_transfer(env.scheduler, now)?;
        self.work_on(env, op, now)
    }

    /// The step of the operation chosen; false when there is none.
    fn work_on(&mut self, env: &mut Env<'_>, op: Option<OpRow>, now: i64) -> EngineResult<bool> {
        let Some(op) = op else {
            return Ok(false);
        };
        debug_assert!(self.group.is_empty(), "a group outlived its step");
        if self.groups(&op) {
            // A file's transfer steps with the other transfers that are
            // ready (`group`): alone when there is none.
            self.run_group(env, &op, now)?;
        } else {
            self.run_op(env, op)?;
        }
        Ok(true)
    }

    /// One step of one operation, and what its outcome means for the
    /// journal and the pictures. A file's transfer carries its footprint
    /// through the step, so its calls may go ahead of batches about other
    /// items (`durable`, the boundary's rule).
    ///
    /// A step whose write Hearth refused for the state it assumed, or for
    /// R46's slow retry, ends with what it made of that durable
    /// (`noting`): a power cut must not make the next start send the
    /// refused request again unchanged (E23), nor sooner than R46's period.
    pub(super) fn run_op(&mut self, env: &mut Env<'_>, op: OpRow) -> EngineResult<()> {
        self.begin_step(&op);
        let mut hearth = super::noting::Noting::new(&mut *env.remote);
        let done = {
            let mut step_env = Env {
                fs: &mut *env.fs,
                remote: &mut hearth,
                clock: env.clock,
                random: &mut *env.random,
                scheduler: &mut *env.scheduler,
            };
            self.run_op_step(&mut step_env, op)
        };
        self.end_step();
        done?;
        if hearth.refused {
            self.make_durable()?;
        }
        Ok(())
    }

    /// The end of an operation that is complete: it leaves the journal in
    /// the batch that records what it changed (`w`), and its node is
    /// planned again. A transfer that verified ends the count of failed
    /// ones; a request that went through ends a refusal's hold.
    fn op_done(&mut self, op: &OpRow, w: Batch) -> EngineResult<()> {
        // A transfer that verified ends the count of failed ones;
        // a request that went through ends a refusal's hold.
        self.mismatches.remove(&op.node);
        self.refused.remove(&op.node);
        self.refused_in_a_row.remove(&op.node);
        self.in_use.remove(&op.node);
        self.lost_ops.remove(&op.id);
        self.settled_ops.remove(&op.id);
        self.awaiting_echo.remove(&op.id);
        // A removal the person let go on is done: the answer speaks for
        // nothing later of the node.
        self.mass_agreed.remove(&op.node);
        // Taken before the batch is committed: the node's place as it was.
        let freed = self.name_freed_for_a_waiting_spelling(op, &w)?;
        let mut b = vec![Write::DelOp(op.id)];
        let gone = w
            .iter()
            .any(|x| matches!(x, Write::DelNode(n) if *n == op.node));
        b.extend(w);
        self.served(op)?;
        if !gone {
            b.push(Write::MarkDirty(op.node));
            // A folder made again because Hearth keeps in it what
            // this device does not sync stays listed (R21): the
            // planner takes the listing away when its cause goes.
            // One the disk will not let be read stays listed as well: a
            // step on the folder itself (its rename) says nothing about
            // that, and the read that succeeds ends it (E140).
            let stays_listed = (op.kind == OpKind::MkdirLocal
                && self.problem_kind(op.node)? == Some(ProblemKind::KeptForIgnored))
                || self.stays_unreadable(op.node)?;
            if !stays_listed {
                self.clear_problem(op.node, &mut b)?;
            }
        }
        self.runtime.remove(&op.id);
        if op.kind == OpKind::MoveLocal {
            self.refused_moves.remove(&op.node);
        }
        self.refused_against_held_rights.remove(&op.node);
        for (n, change) in std::mem::take(&mut self.circle_refused_first) {
            self.refused_against_held_rights.insert(n, change);
        }
        // The step the outside held up has gone through: the next save
        // is counted as on any file (the fourth review, N4).
        self.held_up_outside.remove(&op.node);
        self.commit(b)?;
        if let Some(dir) = freed {
            self.scan_queue.entry(dir).or_insert(false);
        }
        Ok(())
    }

    /// The folder to read again because this operation's batch `w` takes
    /// its node off a name that another spelling there waits for: a file
    /// the scanner listed `name_clash` by its path, a second spelling of
    /// one name (two code points the volume keeps apart, one name under the
    /// engine's rules: NFC, and case folding where the volume ignores
    /// case). Such a file has no node, so no row of its own wakes the
    /// planner, and only a read of its folder decides it again (`scan`).
    /// The person's own move or removal of the holder is a change of the
    /// folder the watcher reports; the engine's own (Hearth renamed,
    /// moved or deleted the holder, and the engine followed) is not, so it
    /// asks for the read here. Without it the spelling stayed listed for
    /// good with its name free (the simulator's seed 21773, I7, I10).
    /// None when the node keeps its place, or nothing waits for it.
    fn name_freed_for_a_waiting_spelling(
        &self,
        op: &OpRow,
        w: &Batch,
    ) -> EngineResult<Option<NodeId>> {
        let Some(old) = self.store.node(op.node)?.and_then(|r| r.local) else {
            return Ok(None);
        };
        // The node's local place after the batch: the last row it writes
        // for the node, if any (a removal writes none).
        let mut kept = true;
        for x in w {
            match x {
                Write::PutLocal(l) if l.node == op.node => {
                    kept = l.parent == old.parent && l.key == old.key;
                }
                Write::DelLocal(n) | Write::DelNode(n) if *n == op.node => kept = false,
                _ => {}
            }
        }
        if kept {
            return Ok(None);
        }
        let Some(dir) = old.parent else {
            return Ok(None);
        };
        let Some(dir_path) = self.path(dir)? else {
            return Ok(None);
        };
        let waits = self.store.problems()?.into_iter().any(|p| {
            p.kind == ProblemKind::NameClash
                && matches!(&p.subject, Subject::Path(at)
                    if at.parent().as_ref() == Some(&dir_path)
                        && at.file_name().and_then(|n| crate::names::name_key(n, &self.cfg.volume))
                            == Some(old.key.clone()))
        });
        Ok(waits.then_some(dir))
    }

    /// `run_op`'s step itself.
    fn run_op_step(&mut self, env: &mut Env<'_>, op: OpRow) -> EngineResult<()> {
        if op.state == OpState::Aborting {
            if op.kind == OpKind::Download {
                return self.step_clear_temp(env, op);
            }
            return self.step_abort(env, op);
        }
        // I6 at the moment of the request: the root may have been emptied
        // or unmounted after the plan was made. A missing or different
        // marker pauses with nothing sent; the next start drops the
        // operation, or keeps it only to be settled, and scans again
        // (3.10, 3.11).
        if super::plan_pass::needs_root_check(op.kind) && !self.root_is_ours(env)? {
            return Ok(());
        }
        // R46 and E23: an item listed for a cause the slow retry waits out
        // (a lock, a full quota, a scan Hearth could not make) sends no
        // write to Hearth before its retry is due, whatever marks it to be
        // planned again meanwhile (a child's removal marked a folder
        // whose making was refused 423, and the making went out again at
        // once: the fourteenth review, F7). Read from the listing, which
        // is durable: held in memory, the hold was lost at a restart and
        // the write went again (the rc20 family, 14 cases with a stop).
        if op.state == OpState::Planned
            && writes_to_hearth(op.kind)
            && !self.slow_retry_due(op.node, self.timeline.now(env.clock))?
        {
            self.runtime.remove(&op.id);
            return self.commit(vec![Write::DelOp(op.id), Write::ClearDirty(op.node)]);
        }
        // An item refused again and again waits for its time, whatever
        // marks it to be planned meanwhile, unless it is another by now.
        if op.state == OpState::Planned
            && (writes_to_hearth(op.kind) || op.kind == OpKind::Download)
            && self.refused_and_waits(op.node, self.timeline.now(env.clock))?
        {
            self.runtime.remove(&op.id);
            return self.commit(vec![Write::DelOp(op.id), Write::ClearDirty(op.node)]);
        }
        // The ruling of 2026-12-02, at the step: a mount whose folder the
        // person removed from the device is not synced any more, and
        // nothing of it is removed or changed on Hearth. The planner
        // plans nothing for such a mount (`Planner::root_absent`); a
        // write journalled before the folder went, for an item of that
        // mount, is not sent either. (An item of another mount on its way
        // into it is held by the planner, `moved_into_a_removed_mount`,
        // and its journalled move by the move's own look, which finds
        // nothing at the place.) It
        // was: a file's delete planned while the folder still stood (the
        // person had put a folder in the file's place) went out after
        // they removed the share's folder, and took the file from a
        // share that keeps neither trash nor versions (E98, the
        // simulator's seed 144215; I3 by the world).
        //
        // It fails as a step whose item is not as planned (E146): a write
        // that may have reached Hearth unheard is settled first, and an
        // upload partly sent when the folder went is given up. A circle
        // looks at each of its items itself (`swap_forward_step`): dropped
        // here half way, it left one under its transient name.
        if matches!(
            op.state,
            OpState::Planned | OpState::Transferring | OpState::Finishing
        ) && writes_to_hearth(op.kind)
            && op.kind != OpKind::SwapRemote
            && !self.group.has_answer(op.id)
            && self.in_a_removed_mount(op.node)?
        {
            return self.after_outcome(env, &op, Outcome::Fail(Box::new(Fail::replan())));
        }
        // E102: nor is a write sent from what stands in a mount's folder
        // when the folder at that place is no longer the mount's own, nor
        // the next piece or the finish of one begun. The folder above that
        // place is read (its read finds the person's folder and stops the
        // mount, E70), and the item is decided again from what the read
        // finds. The step fails as one whose item is not as planned
        // (`fail_op`): a session is aborted, and a write that may have
        // reached Hearth unheard is settled from the feed before the
        // operation goes. An answer in hand is another matter: the write
        // was made before the folder was looked at again, this half of the
        // step sends nothing, and what Hearth said is taken in. Dropped, the
        // device's own write came back through the feed as somebody else's.
        if matches!(
            op.state,
            OpState::Planned | OpState::Transferring | OpState::Finishing
        ) && sends_what_stands_in_a_mounts_folder(op.kind)
            && !self.group.has_answer(op.id)
        {
            let failed = self.not_the_mounts_folder(env, &op, op.node)?;
            if let Some(f) = failed {
                return self.after_outcome(env, &op, Outcome::Fail(Box::new(f)));
            }
        }
        if op.state == OpState::Planned
            && self
                .refused
                .get(&op.node)
                .is_some_and(|r| r.op.as_ref().is_none_or(|o| same_request(o, &op)))
            && !self.read_before_repeating(env, &op)?
        {
            return Ok(());
        }
        let outcome = self.run_op_kind(env, &op)?;
        self.after_outcome(env, &op, outcome)
    }

    /// The step of `op` by its kind.
    fn run_op_kind(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let op = op.clone();
        Ok(match op.kind {
            OpKind::Download => self.op_download(env, op.clone())?,
            OpKind::MkdirLocal => self.op_mkdir_local(env, &op)?,
            OpKind::Upload | OpKind::UploadNew => self.op_upload(env, op.clone())?,
            OpKind::MkdirRemote => self.op_mkdir_remote(env, &op)?,
            OpKind::MoveLocal => self.op_move_local(env, op.clone())?,
            OpKind::MoveRemote => self.op_move_remote(env, &op)?,
            OpKind::DeleteLocal => self.op_delete_local(env, op.clone())?,
            OpKind::RemoveLocalFolder => self.op_remove_local_folder(env, &op)?,
            OpKind::DeleteRemote => self.op_delete_remote(env, &op)?,
            OpKind::DeleteRemoteFolder => self.op_delete_remote_folder(env, &op)?,
            OpKind::ConflictAsideLocal => self.op_aside_local(env, &op)?,
            OpKind::ConflictAsideRemote => self.op_aside_remote(env, &op)?,
            OpKind::SwapRemote => self.op_swap_remote(env, op.clone())?,
        })
    }

    /// What an operation's step answered, acted on: the journal, the
    /// pictures and the listings.
    fn after_outcome(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        outcome: Outcome,
    ) -> EngineResult<()> {
        match outcome {
            Outcome::Continue(w) => self.commit(w)?,
            Outcome::Parked => {}
            Outcome::Done(w) => self.op_done(op, w)?,
            Outcome::Listed(w, kind, why) => {
                self.runtime.remove(&op.id);
                let mut b = vec![Write::DelOp(op.id)];
                b.extend(w);
                b.push(self.problem_write(
                    Subject::Node(op.node),
                    kind,
                    why,
                    self.timeline.now(env.clock),
                )?);
                b.push(Write::ClearDirty(op.node));
                self.commit(b)?;
            }
            Outcome::Fail(f) => {
                // The journal's row, not the one this step began with: a
                // step may have reached and recorded a further durable
                // point before it failed (a swap done, a rename begun, a
                // finish sent), and what is done about the failure must
                // start from there. Writing the older row back would put
                // a download that has swapped back before its swap, and
                // its next try would take the replaced file for a
                // download's leftover.
                if let Some(current) = self.store.op(op.id)? {
                    self.fail_op(env, current, *f)?;
                }
            }
            Outcome::Impossible(other) => {
                // Rule 9: the answer is not applied and the request is not
                // sent again; the resync drops this operation with every
                // other one of the mount.
                self.runtime.remove(&op.id);
                let mut mounts: std::collections::BTreeSet<crate::ids::MountId> =
                    other.into_iter().collect();
                if let Some(rec) = self.rec(op.node)? {
                    mounts.insert(rec.mount);
                }
                self.resync_without_history(env, &mounts)?;
            }
        }
        Ok(())
    }

    /// Hearth served an operation of this mount: its storage is up again
    /// (R31), and an upload that went through shows its owner has room
    /// again (R35).
    fn served(&mut self, op: &OpRow) -> EngineResult<()> {
        if self.mount_holds.is_empty() && self.quota_full.is_empty() {
            return Ok(());
        }
        let Some(rec) = self.rec(op.node)? else {
            return Ok(());
        };
        let writes_to_hearth = !matches!(
            op.kind,
            OpKind::MoveLocal
                | OpKind::DeleteLocal
                | OpKind::RemoveLocalFolder
                | OpKind::MkdirLocal
                | OpKind::ConflictAsideLocal
        );
        if writes_to_hearth {
            self.mount_holds.remove(&rec.mount);
        }
        if matches!(op.kind, OpKind::Upload | OpKind::UploadNew)
            && let Some(m) = self.mount_of(&rec)?
        {
            self.quota_full.remove(&m.owner);
        }
        Ok(())
    }

    /// The kind of problem a node is listed with, if any.
    fn problem_kind(&self, n: NodeId) -> EngineResult<Option<ProblemKind>> {
        Ok(self.store.problem(&Subject::Node(n))?.map(|p| p.kind))
    }

    /// 3.10's "in use": a step the disk refused because another program
    /// holds the item open is counted per node; the first is retried with
    /// the backoff, and the second in a row lists the item `in_use`
    /// instead (`IN_USE_BEFORE_LISTING`). Any other outcome of a step of
    /// the node ends the run of refusals.
    fn count_in_use(&mut self, op: &OpRow, f: &mut Fail) {
        if !f.in_use {
            self.in_use.remove(&op.node);
            return;
        }
        let count = self.in_use.entry(op.node).or_insert(0);
        *count = count.saturating_add(1);
        if *count >= IN_USE_BEFORE_LISTING {
            f.failure = Failure::WaitForChange(
                ProblemKind::InUse,
                "in use by another program: tried again when it may be free".into(),
            );
        }
    }

    /// The file is not what was hashed: it is read again.
    fn hash_again(&mut self, n: NodeId) -> EngineResult<()> {
        if let Some(mut l) = self.rec(n)?.and_then(|r| r.local) {
            l.hash = None;
            self.commit(vec![Write::PutLocal(l)])?;
            self.hash_queue.insert(n);
        }
        Ok(())
    }

    /// Acts on a failed step (3.10's four classes).
    // One answer per failure class of 3.10, with each class's bookkeeping
    // beside it, read in one place.
    #[allow(clippy::too_many_lines)]
    fn fail_op(&mut self, env: &mut Env<'_>, mut op: OpRow, f: Fail) -> EngineResult<()> {
        let now = self.timeline.now(env.clock);
        let mut f = f;
        if f.epochs_owed {
            // 8.1: the write went without the epochs because this store had
            // lost its record of sending them. Once recorded, the item is
            // planned again at once, and its next write carries them
            // (review 2026-11-29, finding 8: a listing alone was never
            // tried again). A 428 to a write that carried them is Hearth's
            // to explain, and stays listed.
            let owed_now = self.store.meta(MetaKey::EpochWrites)?.is_none();
            self.commit(vec![Write::PutMeta(MetaKey::EpochWrites, "sent".into())])?;
            if owed_now {
                f.failure = Failure::Replan;
            }
        }
        for n in &f.rescan {
            self.scan_queue.entry(*n).or_insert(false);
        }
        // A write that may have reached Hearth is not dropped before the
        // feed has said whether it did (8.5), wherever its step gave it up:
        // the item moved, went or changed under it, before the pictures
        // showed that. Dropped at once, the device's own write came back
        // through the feed as somebody else's: a folder moved and then
        // removed was made again on every device, a file saved and then
        // removed came back (E117). An answer that refused it says so
        // already.
        // The wait for the feed is measured from the last request that may
        // have changed something: one asked in this try with no refusal
        // begins it afresh. Only that does: begun afresh by a try that sent
        // nothing, it never ended (E127).
        if f.asked && matches!(f.failure, Failure::Retry { .. }) {
            self.settled_ops.remove(&op.id);
            self.awaiting_echo.remove(&op.id);
            if f.maybe_made {
                let sent = self.rec(op.node)?.and_then(|r| r.local);
                self.note_unanswered(&mut op, sent.as_ref(), now);
            }
        }
        // A removal tried before and now answered "not found" is most
        // likely the repeat of one that went through: the same.
        let repeated_removal =
            f.not_found && matches!(op.kind, OpKind::DeleteRemote | OpKind::DeleteRemoteFolder);
        if f.failure == Failure::Replan
            && (!f.refusal || repeated_removal)
            && !f.answered
            && possibly_made(&op)
            && !self.settled_ops.contains(&op.id)
            && let Some(rec) = self.rec(op.node)?
            && self.mount_of(&rec)?.is_some()
        {
            // The file is not what was hashed: read again now, whatever
            // becomes of the operation.
            if f.rehash {
                self.hash_again(op.node)?;
            }
            if self.feed_read_since_asked(&op, &rec)? {
                let settled = self.own_write_settled(&op, &rec, rec.local.as_ref())?;
                if let Outcome::Done(w) = settled {
                    return self.op_done(&op, w);
                }
            } else {
                f.failure = Failure::Retry { after_s: None };
                f.refusal = false;
                f.not_found = false;
            }
        }
        // Nothing of it shows yet, and Hearth may still be at work on it: the
        // operation stays a while (`late_writes`, E153).
        if f.failure == Failure::Replan && !f.refusal && !f.answered {
            let wait = self.wait_for_late_write(&op, now)?;
            if !matches!(wait, Wait::Over) {
                if f.rehash {
                    self.hash_again(op.node)?;
                }
                op.next_try_ns = match wait {
                    Wait::Until(t) => Some(t),
                    Wait::LastLook | Wait::Over => None,
                };
                return self.commit(vec![Write::PutOp(op)]);
            }
        }
        // The count of refusals for a file in use first: the one that
        // lists the item turns the failure into a wait, and R24 (c) below
        // must see that wait, or an operation with something under its
        // temporary name left the journal by the listing (seed 23157).
        self.count_in_use(&op, &mut f);
        // R24 (c): from its swap until it is done an operation does not
        // leave the journal while anything is under its temporary name
        // (review 2026-11-29, finding 7). If
        // that name cannot be cleared now, the operation stays and is
        // tried again, listed so the person sees what sync waits for.
        let window = if super::startup::may_hold_under_temp(&op)
            && matches!(f.failure, Failure::WaitForChange(..) | Failure::Replan)
        {
            self.clear_window_temp(env, &op)?
        } else {
            WindowTemp::Clear
        };
        if window != WindowTemp::Clear {
            let why = match &f.failure {
                Failure::WaitForChange(_, why) => why.clone(),
                _ => "its place is not as expected".into(),
            };
            op.attempt = op.attempt.saturating_add(1);
            // R24 (b) holds everything else while the window stands, so it
            // must end (the lead's ruling of 2026-12-06 on seed 23768):
            // after `WINDOW_TRIES` tries the file taken aside goes back at
            // a free name (its own, or beside it as a conflict copy;
            // `delete_put_back`, I1/I2; for a download whose exchange
            // stands, beside it as a recorded copy with its own pictures,
            // `download_examine`), the window closes and the node is
            // planned again from what is there. Only a put-back the disk
            // refuses keeps the window, tried again with a backoff that
            // grows to the slow period: nothing else can go on on that
            // disk anyway.
            //
            // Not so for a download's own bytes under the temporary name
            // (before its exchange): nothing was taken aside, and putting
            // them "back" made a conflict copy of Hearth's current content
            // on every cycle (I9; review 20, M1). The download is given up
            // instead, as E29 gives up one before its swap: `Aborting`,
            // its temp file named in the journal and cleared by a later
            // pass (`step_clear_temp`), after which the node is planned
            // again. `Aborting` is outside the window, so other work runs.
            let mut cap_ms = self.cfg.backoff_cap_ms;
            if op.attempt >= WINDOW_TRIES && window == WindowTemp::OwnBytes {
                self.runtime.remove(&op.id);
                // Planned again once the temp file is gone, not listed:
                // nothing of the person's is in question.
                self.after_abort.remove(&op.id);
                let op = self.clearing_temp(env, op, now);
                return self.commit(vec![Write::PutOp(op)]);
            }
            if op.attempt >= WINDOW_TRIES {
                if let Some(rec) = self.rec(op.node)?
                    && let Some(l) = rec.local.clone()
                    && let Some(target) = self.path(op.node)?
                {
                    // A download whose exchange stands (its own file at
                    // the target) keeps the replaced file beside it with
                    // its own pictures (`download_examine`'s
                    // `keep_beside`); anything else goes back by name.
                    let out = if op.kind == OpKind::Download
                        && op.state == OpState::Swapped
                        && self.download_at_target(env, &op, &target)?
                    {
                        self.download_examine(env, op.clone(), &rec, true)?
                    } else {
                        self.delete_put_back(env, &op, &l, &target, None)?
                    };
                    if !matches!(out, Outcome::Fail(_)) {
                        self.runtime.remove(&op.id);
                        return self.after_outcome(env, &op, out);
                    }
                }
                // It cannot go back by name, and the folder it was in is
                // not on the disk any more (the person moved or removed
                // it while the file was under the temporary name). The
                // window holds every read, so no read will ever say
                // where the folder went, and no later try can do better:
                // the file stayed under the temporary name and nothing
                // else synced, for good (E96). The file goes to
                // `.hearthsync/recovered/`, listed, never unlinked (the
                // one place left that is surely there), the window
                // closes, and the folders are read.
                if self.window_folder_gone(env, &op)? {
                    // First to the nearest folder above that still
                    // stands, as a file the person sees and that syncs
                    // (`window_file_to_the_nearest_folder`); only when
                    // that cannot be done, to `recovered/`.
                    if self.window_file_to_the_nearest_folder(env, &op)? {
                        return Ok(());
                    }
                    let temp = layout::temp_for(op.id);
                    let original = self.path(op.node)?.unwrap_or_else(|| temp.clone());
                    let why = format!(
                        "{}: its folder was moved or removed while sync held this file for a \
                         check; kept here",
                        original.display()
                    );
                    if self.hold_recovered(env, &temp, original, None, &why)? {
                        self.runtime.remove(&op.id);
                        let parent = self
                            .rec(op.node)?
                            .and_then(|r| r.local)
                            .and_then(|l| l.parent);
                        for n in parent.into_iter().chain(self.root) {
                            self.scan_queue.entry(n).or_insert(false);
                        }
                        return self.commit(vec![
                            Write::DelOp(op.id),
                            Write::DelProblem(Subject::Node(op.node)),
                            Write::MarkDirty(op.node),
                        ]);
                    }
                }
                cap_ms = self.cfg.problem_retry_s.saturating_mul(1000);
            }
            let ms = backoff_ms(
                op.attempt,
                self.cfg.backoff_base_ms,
                cap_ms,
                env.random.next_u64(),
                None,
            );
            let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
            op.next_try_ns = Some(now.saturating_add(ms * 1_000_000));
            let w = self.problem_write(
                Subject::Node(op.node),
                ProblemKind::Refused,
                format!("a file sync took aside cannot be put in its place yet: {why}"),
                now,
            )?;
            return self.commit(vec![Write::PutOp(op), w]);
        }
        // A write refused for rights that the rights the device holds
        // allow: what it holds of the mounts is not what Hearth has
        // now. The mounts are read again, once, and the item is planned
        // again on that answer (`refused_against_held_rights`). Where the
        // rights held explain the refusal, they came after the write was
        // planned: it is planned again on them, with no request, so that
        // the permission rows (3.5) are applied. Listed as it stood, an
        // edit kept its place at the name and Hearth's version never came
        // back (E143). Once for a change in either case; a download refused
        // for rights is asked for once more by this too.
        if f.no_permission
            && super::RefusedChange::note_first(&mut self.refused_against_held_rights, &op)
        {
            if self.held_rights_allow(&op)? {
                self.mounts_stale = true;
            }
            f.failure = Failure::Replan;
        }
        // The engine made its step for the item's change and the
        // outside did not take it (no answer, a refusal, a disk that
        // would not): the file's next save is an edit that waits for
        // that, not a file changing under the engine
        // (`Engine::held_up_outside`). Not a step turned back because
        // the item was not as planned (`Replan`): that is the file
        // changing.
        if matches!(
            f.failure,
            Failure::Retry { .. } | Failure::WaitForChange(..)
        ) {
            self.held_up_outside.insert(op.node);
        }
        match f.failure {
            Failure::Resync => {
                // 412 `epoch` (8.1, 6.8): Hearth was restored after this
                // was planned, and nothing changed. Every mount whose epoch
                // the write carried is resynced without its base and its
                // held ids; the resync drops this operation with the
                // mount's others (an upload with a session is aborted
                // first, R26), and nothing is planned there before the
                // listing is whole.
                self.runtime.remove(&op.id);
                let mounts = self.mounts_a_write_reads(&op)?;
                self.resync_without_history(env, &mounts)?;
            }
            Failure::Retry { after_s } => {
                if let Some((mount, after)) = &f.mount_down {
                    // R31: the whole mount waits, not this operation alone;
                    // its own count of tries is not raised by it.
                    self.hold_mount(env, mount, after.or(after_s), false);
                    op.next_try_ns = None;
                    return self.commit(vec![Write::PutOp(op)]);
                }
                op.attempt = op.attempt.saturating_add(1);
                let ms = backoff_ms(
                    op.attempt,
                    self.cfg.backoff_base_ms,
                    self.cfg.backoff_cap_ms,
                    env.random.next_u64(),
                    after_s,
                );
                let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
                op.next_try_ns = Some(now.saturating_add(ms * 1_000_000));
                // A lost answer waits out the outage only: when Hearth
                // answers again the operation goes at once, and so do the
                // retries that follow it while the feed that settles it
                // cannot be read (8.5). One Hearth answered with "later"
                // (429, 503 with `Retry-After`) keeps its time.
                if f.lost {
                    self.lost_ops.insert(op.id);
                } else if after_s.is_some() {
                    self.lost_ops.remove(&op.id);
                }
                self.commit(vec![Write::PutOp(op)])?;
            }
            Failure::WaitForChange(kind, why) => {
                if kind == ProblemKind::Quota {
                    self.note_quota_full(&op, f.quota_owner)?;
                }
                // R46: a lock with a known end brings one more try then,
                // besides the slow timer's.
                if kind == ProblemKind::Locked
                    && let Some(until_us) = f.lock_until_us
                {
                    // Hearth names the end as a wall time; it is kept as
                    // the moment of the timeline it falls on now. Only an
                    // end still ahead: a lock that outlives the end it was
                    // given (an administrator's, or a clock that differs)
                    // waits for the slow retry, read from its listing, as
                    // any other lock; put back at a past end, the edit was
                    // sent again at every step, for ever (the seventeenth
                    // review, I7: about 10,000 tries in 20,000 steps).
                    let until = self.timeline.at_wall(until_us.saturating_mul(1_000));
                    if until > now {
                        self.lock_ends.insert(op.node, until);
                    } else {
                        self.lock_ends.remove(&op.node);
                    }
                }
                // An upload touches the disk only to read the file, so its
                // `denied` is a refused read (E22), never a write's: the
                // file is read again on the slow timer and with its
                // folder, and a read that succeeds ends the listing. Taken
                // for a write's (`wake_denied_writes`), the slow look only
                // planned the item again, and a plan with nothing to send
                // (its folder a file on Hearth) read nothing: the listing
                // stood long after the denial ended, over an unsent edit
                // (E86, the simulator's M7; the deny-end ruling, R46).
                if kind == ProblemKind::Denied
                    && matches!(op.kind, OpKind::Upload | OpKind::UploadNew)
                {
                    self.refused_reads.insert(op.node);
                }
                if kind == ProblemKind::NoSpace && self.next_space_check_ns.is_none() {
                    self.next_space_check_ns =
                        Some(now.saturating_add(super::secs(self.cfg.space_check_s)));
                }
                if kind == ProblemKind::InUse
                    && op.kind == OpKind::Download
                    && op.state == OpState::Verified
                {
                    // A download whose swap the disk refused for a file in
                    // use: its verified bytes wait in the temp folder, and
                    // its next try is the swap alone (no request: the slow
                    // retry is never a download, R46). The slow timer's
                    // period, or a read of its folder, brings that try.
                    op.next_try_ns =
                        Some(now.saturating_add(super::secs(self.cfg.problem_retry_s)));
                    let w = self.problem_write(Subject::Node(op.node), kind, why, now)?;
                    return self.commit(vec![Write::PutOp(op), w]);
                }
                self.runtime.remove(&op.id);
                if has_session(&op) {
                    // R26: the session is aborted before the operation is
                    // given up; the listing follows the abort.
                    self.after_abort.insert(op.id, (kind, why));
                    op.state = OpState::Aborting;
                    op.next_try_ns = None;
                    return self.commit(vec![Write::PutOp(op)]);
                }
                if !Self::downloaded_temp_cleared(self.outside(env)?, &op) {
                    // E29: the operation stays until its temp file's
                    // removal is durable; the listing follows it.
                    self.after_abort.insert(op.id, (kind, why));
                    let op = self.clearing_temp(env, op, now);
                    return self.commit(vec![Write::PutOp(op)]);
                }
                let w = self.problem_write(Subject::Node(op.node), kind, why, now)?;
                self.commit(vec![Write::DelOp(op.id), w, Write::ClearDirty(op.node)])?;
            }
            Failure::Replan => {
                self.runtime.remove(&op.id);
                // E29: a download's temp file is removed durably before
                // the operation leaves the journal; until then it stays,
                // clearing its temp file (`step_clear_temp`).
                let keeps_temp =
                    !has_session(&op) && !Self::downloaded_temp_cleared(self.outside(env)?, &op);
                if f.not_found {
                    // Rule 8: a 404 removes nothing. The feed is read first
                    // and must explain it.
                    let named: Vec<NodeId> = [Some(op.node), op.target_parent]
                        .into_iter()
                        .flatten()
                        .collect();
                    self.note_not_found(&named)?;
                }
                let mut b = Vec::new();
                let mut listed = f.sent_again && self.refused_too_often(op.node, now, true)?;
                if f.refusal {
                    // E23: Hearth is not as the plan assumed. Its state is
                    // read again before anything is planned (a feed round
                    // of the mount; for an upload with a session, once
                    // R26's abort is answered), and the same request is
                    // not sent again before the entry is read
                    // (`read_before_repeating`). Refused so again and
                    // again, the item is listed and tried later; nothing
                    // else of the mount pays for it (E149).
                    self.refused.remove(&op.node);
                    listed = self.refused_too_often(op.node, now, false)?;
                    if !listed {
                        let rec = self.rec(op.node)?;
                        self.refused.insert(
                            op.node,
                            Refused {
                                op: Some(op.clone()),
                                remote: rec.and_then(|r| r.remote).map(|r| r.id),
                                older: false,
                            },
                        );
                        if !has_session(&op) {
                            self.feed_round_before_planning(op.node, &mut b)?;
                        }
                    }
                }
                if has_session(&op) {
                    // R26: abort before the node is planned again.
                    let mut op2 = op.clone();
                    op2.state = OpState::Aborting;
                    op2.next_try_ns = None;
                    b.push(Write::PutOp(op2));
                } else if keeps_temp {
                    let op2 = self.clearing_temp(env, op.clone(), now);
                    b.push(Write::PutOp(op2));
                } else {
                    // Every item of a circle: the others were taken off the
                    // plan when it was journalled (E146).
                    let planned_again = self.nodes_in_flight(std::slice::from_ref(&op))?;
                    b.push(Write::DelOp(op.id));
                    b.extend(planned_again.into_iter().map(Write::MarkDirty));
                }
                if f.rehash
                    && let Some(mut l) = self.store.node(op.node)?.and_then(|r| r.local)
                {
                    l.hash = None;
                    b.push(Write::PutLocal(l));
                    self.hash_queue.insert(op.node);
                }
                self.commit(b)?;
                // The entry a refusal carries is not taken in: it names no
                // mount, and its folder may be in another than it is held
                // in. The feed is read next, and the entry by its id.
                if listed {
                    let why = if f.sent_again {
                        "sent again and again, and moved or removed on Hearth each time; \
                         it is sent again later"
                    } else {
                        "Hearth refused this again and again; it is tried again later"
                    };
                    if has_session(&op) || keeps_temp {
                        // Listed once R26's abort is answered, or the temp
                        // file's removal is durable (E29).
                        self.after_abort
                            .insert(op.id, (ProblemKind::Refused, why.into()));
                    } else {
                        let w = self.problem_write(
                            Subject::Node(op.node),
                            ProblemKind::Refused,
                            why.into(),
                            now,
                        )?;
                        self.commit(vec![w, Write::ClearDirty(op.node)])?;
                    }
                }
            }
            Failure::Stop(r) => self.stop(r),
        }
        Ok(())
    }

    /// An operation about to send the very request Hearth refused for the
    /// state it assumed (E23). Before it goes out again the entry is read
    /// by its id (sync-api.md 6.5, "for refreshing one entry after a
    /// 412"). If the answer changes Hearth's picture, the operation is
    /// dropped and the node planned again from it. If the picture stands
    /// as it was, the request is sent once more; `refused_too_often` ends
    /// the tries. For a node with no entry (a create refused for its
    /// place) the feed round read since is the news. True when the
    /// operation is to be sent now.
    ///
    /// An entry read with a lower number than it is held with, in the same
    /// mount, cannot be true (6.6 rule 9): numbers only rise, and the read
    /// was sent after the higher one was stored, for the engine makes one
    /// request at a time here. Hearth was restored from a backup in the same
    /// epoch and has counted past the cursor since, so nothing else tells.
    /// The mounts and the feed are read first, and the entry once more: a
    /// mount that came to another storage has other numbers (6.2), and the
    /// mounts answer makes it a new mount. Older again, the mount is
    /// resynced without its bases.
    fn read_before_repeating(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<bool> {
        let hold = self.refused.get(&op.node);
        let read_older = hold.is_some_and(|r| r.older);
        let Some(id) = hold.and_then(|r| r.remote.clone()) else {
            // No entry to read (a create refused for its place): the feed
            // round the refusal asked for was Hearth's news.
            self.refused.remove(&op.node);
            return Ok(true);
        };
        // The feed brought news of the entry since the refusal: the node's
        // picture no longer holds it (removed, or the node now holds
        // another). That is the read the hold waited for, so it ends
        // without a request, and the node is planned again from the
        // picture as it is now (as when a read changes it, below). Read
        // anyway, an entry the feed had removed answered 404, taken for
        // the request this operation makes (a create's folder), which no
        // later feed explains, and the mount was resynced whole for
        // nothing (found with mutant V9 of the delta review of
        // 2026-11-30).
        // "Holds another" cannot be told from "holds none" today (mutant
        // R-E52a of the review of 2026-12-01 is equivalent): a node takes
        // a new id only with no entry before it, and then by its own
        // creation's answer or echo, a request that went through and so
        // ended the hold, or by its trash mark, which brings the same id
        // back. The test says the rule, the entry no longer the node's,
        // and holds if a later way gives a node a new id.
        let held_now = self.rec(op.node)?.and_then(|r| r.remote).map(|r| r.id);
        if held_now.as_ref() != Some(&id) {
            self.refused.remove(&op.node);
            self.drop_planned_op(op)?;
            return Ok(false);
        }
        let asked = self.outside(env)?.remote.entry(&id);
        let info = match asked {
            Ok(i) => i,
            Err(e) => {
                // A 404 is the read the hold waited for: Hearth no longer
                // holds the entry, so the hold ends here and the fetch is
                // answered once (E52: kept, it held the node's next plan
                // too, and the fetch went again at every pass, for ever,
                // once the feed had already brought the removal). What the
                // 404 means is the feed's to explain (rule 8): `fail_op`
                // notes it as for any request, and once the feed has (the
                // node's picture no longer names the entry) nothing waits.
                if e.code() == Some(&ErrorCode::NotFound) {
                    self.refused.remove(&op.node);
                }
                let mut f = Fail::remote(&e);
                f.refusal = false;
                // A read: nothing was asked that may have changed Hearth.
                f.asked = false;
                self.fail_op(env, op.clone(), f)?;
                return Ok(false);
            }
        };
        let before = self.rec(op.node)?.and_then(|r| r.remote);
        let older = before
            .as_ref()
            .filter(|r| r.mount == info.mount && r.departed.is_none() && info.entry.seq < r.seq)
            .map(|r| r.mount.clone());
        if let Some(mount) = older {
            if read_older && !self.mounts_stale {
                self.resync_without_history(env, &[mount].into())?;
                return Ok(false);
            }
            if let Some(r) = self.refused.get_mut(&op.node) {
                r.op = None;
                r.older = true;
            }
            self.mounts_stale = true;
            let mut b = Vec::new();
            self.feed_round_before_planning(op.node, &mut b)?;
            self.commit(b)?;
            self.drop_planned_op(op)?;
            return Ok(false);
        }
        self.refused.remove(&op.node);
        self.take_in_entry(env, op.node, &info)?;
        let after = self.rec(op.node)?.and_then(|r| r.remote);
        if before == after {
            return Ok(true);
        }
        self.drop_planned_op(op)?;
        Ok(false)
    }

    /// Counts a refusal of the node (E23). True when it is one too many in
    /// a row: the item is to be listed, and is tried again after a while by
    /// itself (`refused_tried_again`). It counts on from there, so each
    /// later try is one request. A listing that ended since (nothing was
    /// left to send) ends the row too. In memory: a start tries every
    /// listed refusal again and counts anew.
    ///
    /// `sent`: the file went up, and is to go up again as a new one. That
    /// has a count of its own, and the next try is an hour away: each makes
    /// one more copy on Hearth.
    fn refused_too_often(&mut self, n: NodeId, now: i64, sent: bool) -> EngineResult<bool> {
        let listed = self.store.problem(&Subject::Node(n))?.is_some();
        let item = self.item_on_disk(n)?;
        let wait = if sent {
            self.cfg.problem_retry_s
        } else {
            super::REFUSED_RETRY_S
        };
        let row = self.refused_in_a_row.entry(n).or_default();
        if row.item != item {
            *row = InARow {
                item,
                ..InARow::default()
            };
        }
        let count = if sent {
            &mut row.sent
        } else {
            &mut row.refused
        };
        if *count >= REFUSALS_BEFORE_LISTING && !listed {
            *count = 0;
        }
        *count += 1;
        if *count < REFUSALS_BEFORE_LISTING {
            return Ok(false);
        }
        row.try_at_ns = Some(now.saturating_add(super::secs(wait)));
        Ok(true)
    }

    /// The item's folder, name and content on the disk.
    fn item_on_disk(&self, n: NodeId) -> EngineResult<Option<OnDisk>> {
        let l = self.rec(n)?.and_then(|r| r.local);
        Ok(l.map(|l| (l.parent, l.name, l.hash)))
    }

    /// Whether the node, refused again and again, waits for its time still.
    /// Something the person did to it since ends the wait and the count.
    fn refused_and_waits(&mut self, n: NodeId, now: i64) -> EngineResult<bool> {
        let Some(row) = self.refused_in_a_row.get(&n) else {
            return Ok(false);
        };
        if row.try_at_ns.is_none_or(|t| t <= now) {
            return Ok(false);
        }
        if row.item == self.item_on_disk(n)? {
            return Ok(true);
        }
        self.refused_in_a_row.remove(&n);
        Ok(false)
    }

    /// Drops an operation still `Planned` (nothing of it was done on
    /// either side) and plans again every node it had in flight. A
    /// `SwapRemote` holds every member of its circle (R53): marking its
    /// own node alone left the other members unplanned until something
    /// else marked them, and the circle did not settle (I7; review
    /// 2026-12-01 delta, H5).
    fn drop_planned_op(&mut self, op: &OpRow) -> EngineResult<()> {
        let members = self.nodes_in_flight(std::slice::from_ref(op))?;
        self.runtime.remove(&op.id);
        let mut b = vec![Write::DelOp(op.id)];
        b.extend(members.into_iter().map(Write::MarkDirty));
        self.commit(b)
    }

    /// A transfer of `what` whose bytes failed their hash check (I5 holds:
    /// nothing of them became visible). Below `MISMATCHES_BEFORE_LISTING`
    /// failures in a row of the same content, the node is planned again
    /// and its next transfer, a new download read from the start or a new
    /// upload (a new session; R26 aborts the old one first), waits for the
    /// transfer backoff. At the count it is listed `HashMismatch`; the
    /// slow timer and any change of the content try it again.
    fn hash_mismatch(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        what: Transferred,
        why: &str,
    ) -> EngineResult<Outcome> {
        let now = self.timeline.now(env.clock);
        let m = self.mismatches.entry(op.node).or_insert(Mismatch {
            what: what.clone(),
            count: 0,
            retry_at_ns: now,
        });
        if m.what != what {
            *m = Mismatch {
                what,
                count: 0,
                retry_at_ns: now,
            };
        }
        m.count = m.count.saturating_add(1);
        if m.count >= MISMATCHES_BEFORE_LISTING {
            m.retry_at_ns = now;
            let why = format!("{why} ({} times in a row)", m.count);
            return fail(Fail::new(Failure::WaitForChange(
                ProblemKind::HashMismatch,
                why,
            )));
        }
        let ms = backoff_ms(
            m.count,
            self.cfg.backoff_base_ms,
            self.cfg.backoff_cap_ms,
            env.random.next_u64(),
            None,
        );
        let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
        m.retry_at_ns = now.saturating_add(ms * 1_000_000);
        fail(Fail::replan())
    }

    /// A 507 says whose quota is used up: uploads that count against that
    /// owner wait together (14.2, R35). The owner is a key, compared for
    /// equality only; where the refusal names none, the mount's is taken.
    fn note_quota_full(&mut self, op: &OpRow, named: Option<String>) -> EngineResult<()> {
        let owner = match named {
            Some(o) => Some(o),
            None => match self.rec(op.node)? {
                Some(rec) => self.mount_of(&rec)?.map(|m| m.owner),
                None => None,
            },
        };
        if let Some(o) = owner.filter(|o| !o.is_empty()) {
            self.quota_full.insert(o);
        }
        Ok(())
    }

    /// One try at aborting the upload session of an operation that was
    /// given up (sync-api.md 10.6; R26). Only when Hearth has answered the
    /// abort does the operation leave the journal and its node go back to
    /// the planner: after that answer no file of this session can still
    /// appear. An abort that meets a finish already making the file may
    /// be answered 503 (10.6): it is asked again after a backoff, like any
    /// lost answer. If the finish won that race, the file it made arrives
    /// through the feed like anyone's write.
    fn step_abort(&mut self, env: &mut Env<'_>, mut op: OpRow) -> EngineResult<()> {
        let session = self.session_id(&op)?;
        // A block session is aborted at its own address (21.7).
        let blocks = self.store.transfer(op.id)?.is_some_and(|t| t.blocks);
        let aborted = if self.aborts_answered.contains(&op.id) {
            // Answered already: only the feed round is awaited (below).
            Ok(())
        } else if blocks {
            self.outside(env)?.remote.blocks_abort(&session)
        } else {
            self.outside(env)?.remote.upload_abort(&session)
        };
        if let Err(e) = aborted {
            match classify_remote(&e) {
                Failure::Retry { after_s } => {
                    op.attempt = op.attempt.saturating_add(1);
                    let ms = backoff_ms(
                        op.attempt,
                        self.cfg.backoff_base_ms,
                        self.cfg.backoff_cap_ms,
                        env.random.next_u64(),
                        after_s,
                    );
                    let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
                    op.next_try_ns =
                        Some(self.timeline.now(env.clock).saturating_add(ms * 1_000_000));
                    return self.commit(vec![Write::PutOp(op)]);
                }
                Failure::Stop(r) => {
                    self.stop(r);
                    return Ok(());
                }
                // Hearth refuses the abort itself and will not take it
                // later either: nothing more can be done for the session,
                // which ends by its own time limit (10.1). (An abort
                // carries no epochs: `Resync` is never its answer.)
                Failure::Replan | Failure::WaitForChange(..) | Failure::Resync => {}
            }
        }
        // The feed is awaited from this answer on, not from an earlier wait
        // of the same operation, before its session: read since that one
        // only, the feed need not show yet what the finish made (E74).
        if !self.aborts_answered.contains(&op.id) {
            self.awaiting_echo.remove(&op.id);
        }
        // Answered: no file of this session can still appear (10.6). But
        // a finish answered 202 may have made it before the abort came,
        // and the file is then this device's own content: it is settled as
        // a write whose answer was lost (8.5), after a feed round, before
        // the node is planned again. Taken for somebody else's change, it
        // made the person's newer edit a conflict copy of the device's own
        // earlier content (E74). A session given up for a refusal made
        // nothing of its own and leaves as before; so does one whose mount
        // this device no longer syncs (it left, or the person took it out
        // of the selection): no feed round of it comes, its picture is
        // gone, and waiting for one held the operation in the journal for
        // ever, stepped at once again and again (the fourteenth review,
        // P5 and P7; R26: the abort answered, the operation leaves).
        if matches!(op.kind, OpKind::Upload | OpKind::UploadNew)
            && !self.after_abort.contains_key(&op.id)
            && let Some(rec) = self.rec(op.node)?
            && self.mount_of(&rec)?.is_some_and(|m| m.selected)
        {
            if !self.feed_read_since_asked(&op, &rec)? {
                self.aborts_answered.insert(op.id);
                op.next_try_ns = Some(self.timeline.now(env.clock));
                return self.commit(vec![Write::PutOp(op)]);
            }
            self.aborts_answered.remove(&op.id);
            if let Outcome::Done(w) = self.own_write_settled(&op, &rec, rec.local.as_ref())? {
                return self.op_done(&op, w);
            }
        }
        self.leave_after_giving_up(env, &op)
    }

    /// Whether a download given up now has nothing left of its own under
    /// its temporary name, durably (E29). A temp file is removed only
    /// while it holds downloaded bytes; from the swap on it holds the
    /// replaced file, which is never unlinked before it is examined (R17),
    /// and such an operation does not come here. Any other kind has no
    /// temp file.
    pub(super) fn downloaded_temp_cleared(env: &mut Env<'_>, op: &OpRow) -> bool {
        if op.kind != OpKind::Download || op.state >= OpState::Swapping {
            return true;
        }
        remove_temp_durably(env, &layout::temp_for(op.id)).is_ok()
    }

    /// A download given up whose temp file's removal could not be made
    /// durable: it stays in the journal as `Aborting`, which for a
    /// download means "only its temp file to clear", tried again after
    /// the backoff (`step_clear_temp`). Nothing else of it runs again.
    fn clearing_temp(&mut self, env: &mut Env<'_>, mut op: OpRow, now: i64) -> OpRow {
        op.state = OpState::Aborting;
        op.attempt = op.attempt.saturating_add(1);
        let ms = backoff_ms(
            op.attempt,
            self.cfg.backoff_base_ms,
            self.cfg.backoff_cap_ms,
            env.random.next_u64(),
            None,
        );
        let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
        op.next_try_ns = Some(now.saturating_add(ms * 1_000_000));
        op
    }

    /// One try at clearing the temp file of a download given up before its
    /// swap (E29): removed and its folder flushed, then the operation
    /// leaves the journal as an aborted upload does. A missing root pauses
    /// (I6); any other refusal of the disk is tried again after the
    /// backoff, the operation kept.
    fn step_clear_temp(&mut self, env: &mut Env<'_>, op: OpRow) -> EngineResult<()> {
        if let Err(e) = remove_temp_durably(self.outside(env)?, &layout::temp_for(op.id)) {
            if let Failure::Stop(r) = classify_fs(&e) {
                self.stop(r);
                return Ok(());
            }
            let now = self.timeline.now(env.clock);
            let op = self.clearing_temp(env, op, now);
            return self.commit(vec![Write::PutOp(op)]);
        }
        self.leave_after_giving_up(env, &op)
    }

    /// The end of an operation given up (an upload whose session Hearth
    /// has aborted, a download whose temp file is gone): it leaves the
    /// journal, and its node is listed with the reason it was given up
    /// for, or planned again when that reason is not known (after a
    /// restart, or a refusal that plans again).
    fn leave_after_giving_up(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<()> {
        self.runtime.remove(&op.id);
        self.aborts_answered.remove(&op.id);
        let mut b = vec![Write::DelOp(op.id)];
        match self.after_abort.remove(&op.id) {
            Some((kind, why)) => {
                b.push(self.problem_write(
                    Subject::Node(op.node),
                    kind,
                    why,
                    self.timeline.now(env.clock),
                )?);
                b.push(Write::ClearDirty(op.node));
            }
            // Also after a restart, which forgets why the operation was
            // given up: the node is planned again, and if the cause still
            // stands it is refused and listed again.
            None => b.push(Write::MarkDirty(op.node)),
        }
        if self.refused.contains_key(&op.node) {
            // E23: a refusal gave the session up; Hearth's state is read
            // before the node is planned again.
            self.feed_round_before_planning(op.node, &mut b)?;
        }
        self.commit(b)
    }

    /// E23: the node's mount is read to the end of its feed before the
    /// next plan (planning waits for every mount to be caught up), so a
    /// refusal's news, an edit, a removal or a restore's new epoch, is
    /// known before the node is planned again. Durable with `batch`.
    fn feed_round_before_planning(&mut self, n: NodeId, batch: &mut Batch) -> EngineResult<()> {
        let Some(rec) = self.rec(n)? else {
            return Ok(());
        };
        let mount = rec.remote.map_or(rec.mount, |r| r.mount);
        if let Some(mut m) = self.store.mounts()?.into_iter().find(|m| m.id == mount) {
            m.caught_up = false;
            self.wake.insert(m.id.clone());
            batch.push(Write::PutMount(m));
        }
        Ok(())
    }

    /// R24 (c): an operation between its swap and its check (a download,
    /// or a removal from the disk) leaves the journal only once nothing is
    /// under its temporary name. This clears that name for an operation
    /// that cannot go on, and says what is left there. What is there is
    /// told apart by its identity: the file a download wrote holds bytes
    /// Hearth has, and is removed; anything else is the replaced or the
    /// deleted file, not yet examined, which is never unlinked nor moved
    /// anywhere on a single fault (finding 7): the operation stays, keeps
    /// it under its journalled temporary name, and tries the check again.
    /// Only a double fault, a crash in the window and a lost database,
    /// takes it to `.hearthsync/recovered/` (R24 (e), `adopt_orphan_temps`).
    fn clear_window_temp(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<WindowTemp> {
        let temp = layout::temp_for(op.id);
        let meta = match self.outside(env)?.fs.stat(&temp) {
            Ok(None) => return Ok(WindowTemp::Clear),
            Ok(Some(m)) => m,
            Err(_) => return Ok(WindowTemp::Held),
        };
        let downloaded = self.store.transfer(op.id)?.and_then(|t| t.new_file_id);
        if op.kind == OpKind::Download && downloaded == Some(meta.file_id) {
            return Ok(if remove_temp_durably(self.outside(env)?, &temp).is_ok() {
                WindowTemp::Clear
            } else {
                WindowTemp::OwnBytes
            });
        }
        Ok(WindowTemp::Held)
    }

    /// Whether the file at `target` is the one this download wrote (its
    /// `new_file_id`): its exchange was made and stands.
    fn download_at_target(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        target: &LocalPath,
    ) -> EngineResult<bool> {
        let written = self.store.transfer(op.id)?.and_then(|t| t.new_file_id);
        let at = self
            .outside(env)?
            .fs
            .stat(target)
            .ok()
            .flatten()
            .map(|m| m.file_id);
        Ok(written.is_some() && at == written)
    }

    /// An entry read by its id goes into the remote picture by the
    /// feed's own rules (8.4: "apply entry, plan again"). It is news like
    /// the feed's, so it is held to the same rule 9, and a folder it brings
    /// across mounts is listed in the same batch, as the feed's upsert
    /// would have it (rule 4; review note 39): the feed's own upsert of it
    /// is then no newer, and would never list it.
    ///
    /// An entry with no parent that is no known mount's root is the root of
    /// a mount the device has not been told of yet: only the mounts answer
    /// brings a mount (5.2), so it is not taken in here (E62). No test
    /// tells this rule apart (mutant N-E62b survives
    /// `n_e62b_a_refusal_naming_the_root_of_a_mount_not_yet_known_is_not_taken_in`,
    /// which meets the case): taken in, the entry is a parentless row
    /// that no planned step reaches, and the mounts answer that follows
    /// makes that same id the share's root. The rule stays because it is
    /// 5.2 stated plainly, not a repair after the fact.
    pub(super) fn take_in_entry(
        &mut self,
        env: &mut Env<'_>,
        n: NodeId,
        info: &EntryInfo,
    ) -> EngineResult<()> {
        let e = &info.entry;
        if e.parent.is_none() && !self.store.mounts()?.iter().any(|m| m.root_remote == e.id) {
            return Ok(());
        }
        // Nor one whose folder is not held in the mount the answer names:
        // the folder moved, or is new, and only the feed brings that.
        if self.store.node(n)?.is_none() || !self.place_is_held(info)? {
            return Ok(());
        }
        let Some(m) = self
            .store
            .mounts()?
            .into_iter()
            .find(|m| m.id == info.mount)
        else {
            return Ok(());
        };
        let mut lists = Vec::new();
        let mut ov = Overlay::new(&self.store);
        let done = Self::upsert(
            &mut self.ids,
            &mut ov,
            &m,
            e,
            RowSource::Answer,
            None,
            &mut lists,
        )?;
        let mut w = std::mem::take(&mut ov.writes);
        drop(ov);
        match done {
            Upserted::Applied => {
                self.queue_folder_lists(&m.id, lists, &mut w)?;
                self.commit(w)
            }
            Upserted::KindChanged(holder) => {
                self.resync_without_history(env, &[m.id, holder].into())
            }
        }
    }

    // ----- small helpers -----

    fn rec(&self, n: NodeId) -> EngineResult<Option<NodeRecord>> {
        Ok(self.store.node(n)?)
    }

    // ----- the epochs of a write (sync-api.md 8.1, changelog (l)) -----

    /// The mounts whose pictures a write of this operation was planned on:
    /// the node's (its own mount and the one its entry came through), the
    /// folder it goes into, and for a circle carried through on Hearth
    /// (R53) every member's and the folders they move between. Their
    /// epochs are what the write carries (8.1), and a 412 `epoch` resyncs
    /// each of them (6.8).
    /// Whether the rights the device holds of the mounts a write was
    /// planned on allow that write: to replace a file's content, the
    /// right to update; to make a file or folder, to create; to delete,
    /// to delete; to move or rename, both to delete and to create
    /// (sync-api.md 5.3). A mount no longer known allows nothing.
    fn held_rights_allow(&self, op: &OpRow) -> EngineResult<bool> {
        let need = match op.kind {
            OpKind::Upload => Perms::UPDATE,
            OpKind::UploadNew | OpKind::MkdirRemote => Perms::CREATE,
            OpKind::DeleteRemote | OpKind::DeleteRemoteFolder => Perms::DELETE,
            // A conflict copy's rename comes here through `fail_op`
            // (`a_refused_rename_the_held_rights_explain_reads_no_mounts`);
            // a circle through its own step (exec/swap.rs), and a move the
            // person made through `op_move_remote`, whose answers to 403
            // end in R18.
            OpKind::MoveRemote | OpKind::ConflictAsideRemote | OpKind::SwapRemote => {
                Perms::DELETE | Perms::CREATE
            }
            // No write on Hearth.
            OpKind::Download
            | OpKind::MkdirLocal
            | OpKind::MoveLocal
            | OpKind::DeleteLocal
            | OpKind::RemoveLocalFolder
            | OpKind::ConflictAsideLocal => return Ok(false),
        };
        let held = self.store.mounts()?;
        for id in self.mounts_a_write_reads(op)? {
            if !held.iter().any(|m| m.id == id && m.perms.allows(need)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn mounts_a_write_reads(&self, op: &OpRow) -> EngineResult<BTreeSet<crate::ids::MountId>> {
        let mut nodes = vec![op.node];
        nodes.extend(op.target_parent);
        if op.kind == OpKind::SwapRemote {
            for m in self.store.swap_members(op.id)? {
                nodes.push(m.node);
                nodes.extend(m.from_parent);
                nodes.extend(m.to_parent);
            }
        }
        let mut mounts = BTreeSet::new();
        for n in nodes {
            if let Some(rec) = self.rec(n)? {
                if let Some(r) = &rec.remote {
                    mounts.insert(r.mount.clone());
                }
                mounts.insert(rec.mount);
            }
        }
        Ok(mounts)
    }

    /// The epochs a write of this operation carries in `X-Hearth-Epoch`
    /// (8.1): those of the mounts it was planned on, as the device last
    /// applied them (the mount rows' `epoch`, which changes only together
    /// with a resync that drops the mount's operations). None when the
    /// write is not to be sent: the mounts it was planned on are not all
    /// known any more (one left), so its plan is not the present one.
    ///
    /// Sent when hello offers `epoch-writes`, and for good once sent: the
    /// first time, the store records it (`MetaKey::EpochWrites`) before the
    /// request leaves, so neither a restart nor a hello that no longer
    /// offers the feature drops the header (Hearth would answer 428). With
    /// neither, no epochs: the write is sent as before the feature.
    fn write_epochs(&mut self, op: &OpRow) -> EngineResult<Option<Epochs>> {
        let offered = self.hello.as_ref().is_some_and(|h| h.has("epoch-writes"));
        let sent_before = self.store.meta(MetaKey::EpochWrites)?.is_some();
        if !offered && !sent_before {
            return Ok(Some(Epochs::none()));
        }
        let mounts = self.mounts_a_write_reads(op)?;
        let rows: Vec<crate::tree::MountRow> = self
            .store
            .mounts()?
            .into_iter()
            .filter(|m| mounts.contains(&m.id))
            .collect();
        if rows.is_empty() || rows.len() != mounts.len() {
            return Ok(None);
        }
        if !sent_before {
            self.commit(vec![Write::PutMeta(MetaKey::EpochWrites, "sent".into())])?;
        }
        Ok(Some(Epochs::of(rows.into_iter().map(|m| m.epoch))))
    }

    fn path(&self, n: NodeId) -> EngineResult<Option<LocalPath>> {
        Ok(view::local_path(&self.store, n)?)
    }

    fn remote_id(&self, n: Option<NodeId>) -> EngineResult<Option<RemoteId>> {
        match n {
            Some(n) => Ok(self.store.node(n)?.and_then(|r| r.remote).map(|r| r.id)),
            None => Ok(None),
        }
    }

    /// Whether Hearth's picture still holds the entry that an operation
    /// following Hearth was planned from, of the kind it brings, at the
    /// place the operation takes it to (F3 of the kill stage). The feed
    /// may have applied a removal, a move or a change of kind between the
    /// plan and this step; the step then acts on nothing on disk and is
    /// planned again. Without this, a folder made on disk after Hearth's
    /// entry had gone had no base, was taken for the person's new folder,
    /// and was made again on Hearth.
    ///
    /// `check_name`: false for a move on disk, whose target may be a name
    /// this device holds in place of Hearth's (R10) or one of the engine's
    /// parking names; its folder is still checked unless it parks. With
    /// it, the name is Hearth's, or the base's where Hearth's is one
    /// this volume cannot hold.
    fn hearth_still_holds_it_there(
        &self,
        rec: &NodeRecord,
        op: &OpRow,
        kind: Option<Kind>,
        check_name: bool,
    ) -> EngineResult<bool> {
        let Some(r) = &rec.remote else {
            return Ok(false);
        };
        if kind.is_some_and(|k| k != r.kind) {
            return Ok(false);
        }
        let Some(target_parent) = op.target_parent else {
            // A download over the file in place: the etag check decides.
            return Ok(true);
        };
        let Some(root) = self.root else {
            return Ok(false);
        };
        let mounts: BTreeMap<_, _> = self
            .store
            .mounts()?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect();
        let Some(place) = view::remote_place(&self.store, &mounts, root, &self.cfg.volume, rec)?
        else {
            return Ok(false);
        };
        let parks = op.target_name.as_deref().is_some_and(|n| {
            crate::names::is_engine_name(n, target_parent == root, &self.cfg.volume)
        });
        if parks {
            return Ok(true);
        }
        if place.parent != Some(target_parent) {
            return Ok(false);
        }
        let target = op.target_name.as_deref().map(to_nfc);
        if !check_name || target.as_deref() == Some(place.name.as_str()) {
            return Ok(true);
        }
        // An item brought back under the name it had on this device
        // (the base's), because Hearth's name is one the volume cannot
        // hold (R10; the planner's `remote_place`): that name is the
        // place planned, though it is not Hearth's. Held to Hearth's
        // name here, such a download was planned again at every step,
        // for ever (the simulator's seed 21045, once its file was to
        // come back). Hearth's rename between the plan and the step is
        // told here for a folder made again; a file's download meets
        // the etag check first, as Hearth's move gives a new etag
        // (`seed_21045_a_folder_whose_return_was_planned_...`).
        // Whether that name is still free is not asked here: the steps
        // that make an item at a new name look at the disk and the store
        // first (`op_download`, `op_mkdir_local`: `name_taken_locally`),
        // and the planner lists the clash (R42).
        let base_name = rec.synced.as_ref().map(|s| to_nfc(&s.name));
        Ok(target.is_some()
            && target == base_name
            && crate::names::hold_refusal(&place.name, &self.cfg.volume, target_parent == root)
                .is_some())
    }

    /// The path an operation puts something at: its target folder's path
    /// and its name, written in NFC (3.8).
    fn target_path(&self, op: &OpRow) -> EngineResult<Option<LocalPath>> {
        let (Some(p), Some(name)) = (op.target_parent, &op.target_name) else {
            return Ok(None);
        };
        Ok(self
            .path(p)?
            .map(|pp| pp.join(&LocalName::from_str_nfc(name))))
    }

    /// Whether the name an operation would give on disk is, by this
    /// volume's rules, the name of another item the engine holds in that
    /// folder (two names on Hearth that fold to one here: R7). The
    /// planner sees such a clash for names held when it plans; this is
    /// the same check at the moment of the write, so that two pictures
    /// never take one key whatever the disk itself would allow. The one
    /// holder that does not count is one that gives way to Hearth's
    /// spelling (`holder_giving_way`, E40): the disk holds both names.
    fn name_taken_locally(&self, op: &OpRow) -> EngineResult<bool> {
        let (Some(parent), Some(name)) = (op.target_parent, &op.target_name) else {
            return Ok(false);
        };
        let key = key_of_str(name, &self.cfg.volume);
        let Some(o) = self.store.local_child_by_key(parent, &key)? else {
            return Ok(false);
        };
        Ok(o != op.node && self.holder_giving_way(op)? != Some(o))
    }

    /// E40: the device's own file that holds another spelling of the name a
    /// new download gives, in a folder the device may not add to, on a
    /// volume that holds both spellings (`plan::comes_down_beside`), and
    /// that no operation acts on. Hearth's file goes beside it on the disk,
    /// and when it is recorded there the holder gives up its node (the
    /// disk's picture holds one item per name key) and stays on the disk
    /// untouched, listed by its path.
    fn holder_giving_way(&self, op: &OpRow) -> EngineResult<Option<NodeId>> {
        let (Some(parent), Some(name)) = (op.target_parent, &op.target_name) else {
            return Ok(None);
        };
        if op.kind != OpKind::Download {
            return Ok(None);
        }
        let key = key_of_str(name, &self.cfg.volume);
        let Some(o) = self.store.local_child_by_key(parent, &key)? else {
            return Ok(None);
        };
        let (Some(holder), Some(hearth)) = (self.rec(o)?, self.rec(op.node)?) else {
            return Ok(None);
        };
        let Some(mount) = self.mount_of(&hearth)? else {
            return Ok(None);
        };
        if o == op.node
            || !crate::plan::comes_down_beside(&holder, &hearth, name, &mount, &self.cfg.volume)
            || self.in_flight(o)?
        {
            return Ok(None);
        }
        Ok(Some(o))
    }

    pub(super) fn mount_of(&self, rec: &NodeRecord) -> EngineResult<Option<crate::tree::MountRow>> {
        Ok(self.store.mounts()?.into_iter().find(|m| m.id == rec.mount))
    }

    /// Whether what stands at `path` (read as `m`) is the item the picture
    /// `l` knows, by the test the scanner uses: a file by the metadata it
    /// compares (3.3: number, size, times), a folder by its identity
    /// (number and birth time; without birth times the one rule of
    /// `folder_known_here`). The one look of every step that renames,
    /// steps aside or removes an item on the disk: an operation runs only
    /// on the item its plan was made for. Anything else there (the file
    /// edited since, another file or folder under the number a volume
    /// hands out again) is the scanner's to read and the planner's to
    /// decide.
    ///
    /// By the number alone, a file saved in place just before the
    /// engine's own rename of it was recorded at its new name with the
    /// hash of the content before the save, and Hearth's next version
    /// replaced it as unedited (I1, I2); and a share's folder the person
    /// removed and made again was renamed as the share's, its files sent
    /// into the share and the share's deleted on Hearth (I3). Review of
    /// 2026-12-04, second round, findings 1 and 2.
    fn is_the_pictured_item(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        m: &crate::fs::Meta,
    ) -> EngineResult<bool> {
        match (l.kind, &m.kind) {
            (Kind::File, crate::fs::EntryKind::File) => Ok(l.same_metadata(m)),
            (Kind::Folder, crate::fs::EntryKind::Folder) => self.folder_known_here(env, l, path, m),
            _ => Ok(false),
        }
    }

    /// The same question for an item the engine's own rename has moved
    /// and whose record a stop cut off (a local move finished after a
    /// crash): the rename moved the change time, so a file is known by
    /// its number and, where the volume keeps one, its birth time (what
    /// it holds now is bound by `hash_only_for_what_it_was_read_from`);
    /// a folder by its identity, as everywhere. By the number alone, a
    /// folder made again under the number between the rename and the
    /// start that finishes it had its number and birth time stored as
    /// the known folder's: for a share's folder, the person's files
    /// sent into the share and the share's deleted (review of
    /// 2026-12-04, second round, N11).
    ///
    /// Two parts no scene tells alone, kept because the rule is one:
    /// a file's birth time (mutant NA5: a file made again under the
    /// number differs in size or time, so its picture is written
    /// without a hash and it is read either way), and the use where
    /// the read after a start already put the item's picture at the
    /// target (NA3: that read took the item by the scanner's identity
    /// before this step ran).
    fn is_the_pictured_item_after_its_rename(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        path: &LocalPath,
        m: &crate::fs::Meta,
    ) -> EngineResult<bool> {
        match (l.kind, &m.kind) {
            (Kind::File, crate::fs::EntryKind::File) => Ok(l.file_id == m.file_id
                && match (l.birth_ns, m.birth_ns) {
                    (Some(known), Some(found)) => super::scan::same_birth(known, found),
                    _ => true,
                }),
            (Kind::Folder, crate::fs::EntryKind::Folder) => self.folder_known_here(env, l, path, m),
            _ => Ok(false),
        }
    }

    /// Whether the item at `to` is the one this move's own rename put
    /// there, asked by the step that finds its source gone and no read's
    /// picture at the target (E90). A file by its number, its birth time
    /// where both readings have one, and its size and time
    /// (`scan::same_file`, the read's own test of a file at a new place),
    /// which the engine's rename leaves as they were: by the number
    /// alone, a file the person made at the target under a freed number,
    /// after deleting the one moved, was taken for the moved file, and
    /// their delete became an edit of it (the review of E90, finding 3).
    /// A folder by `folder_the_engine_moved`.
    pub(in crate::engine) fn is_the_item_this_move_renamed(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        to: &LocalPath,
        m: &crate::fs::Meta,
    ) -> EngineResult<bool> {
        match (l.kind, &m.kind) {
            (Kind::File, crate::fs::EntryKind::File) => Ok(l.file_id == m.file_id
                && super::scan::same_file(l, (m.birth_ns, m.size, m.mtime_ns))),
            (Kind::Folder, crate::fs::EntryKind::Folder) => {
                self.folder_the_engine_moved(env, l, to, m)
            }
            _ => Ok(false),
        }
    }

    /// After the engine's own rename of the item pictured as `l`, found
    /// with the birth time `found_birth` at its new name: a folder whose
    /// identity the disk could not prove is read, with everything below
    /// it.
    ///
    /// With a birth time on both readings the look before the step told
    /// a folder made again from the known one, and nothing is read. With
    /// none on either (a volume that keeps none, or a picture from before
    /// they were stored) the look took the folder by its number
    /// (`folder_known_here`), which such a volume hands out again: the
    /// folder the engine renamed may be one the person made at the name
    /// after deleting the known one. The rename then left the pictures
    /// of what the old folder held standing as if on the disk; the
    /// watcher's news of the person's act named the old path, which no
    /// longer exists, so no read followed; and the picture written here
    /// is the folder's present one, so no later read of the folder above
    /// saw a change. The two sides stayed apart for good with nothing
    /// listed: the person's deletes never sent, their new files never
    /// seen (the simulator's scenes races/local-move-folder-remake-nfs
    /// and races/local-move-mount-remake-nfs). Read now, what is missing
    /// is the person's deletes and what is new is new, by the rules of
    /// any read; which folder it is taken for stays the one rule's
    /// answer (docs/core-design.md, "A folder's identity", limits 1 and
    /// 2 for a mount's folder).
    ///
    /// The cost is one listing of every folder below the one moved, on
    /// such volumes only, and no file is read: an unchanged file keeps
    /// its hash.
    fn read_a_folder_known_by_its_number_alone(&mut self, l: &LocalRow, found_birth: Option<i64>) {
        if l.kind == Kind::Folder && (l.birth_ns.is_none() || found_birth.is_none()) {
            self.scan_queue.insert(l.node, true);
        }
    }

    /// The local picture of an item at a path, from a fresh `stat`. Every
    /// argument is a column of the row it makes, hence their number.
    #[allow(clippy::too_many_arguments)]
    fn fresh_local(
        &self,
        env: &mut Env<'_>,
        n: NodeId,
        parent: Option<NodeId>,
        name: &LocalName,
        path: &LocalPath,
        kind: Kind,
        hash: Option<Hash>,
    ) -> Result<LocalRow, FsError> {
        let m = env.fs.stat(path)?.ok_or(FsError::NotFound)?;
        let key = crate::names::name_key(name, &self.cfg.volume).ok_or(FsError::NameNotHoldable)?;
        Ok(LocalRow {
            node: n,
            parent,
            name: name.clone(),
            key,
            kind,
            file_id: m.file_id,
            size: if kind == Kind::File { m.size } else { 0 },
            mtime_ns: m.mtime_ns,
            ctime_ns: m.ctime_ns,
            exec: m.exec,
            hash: if kind == Kind::File { hash } else { None },
            birth_ns: m.birth_ns,
        })
    }

    /// The etag of the content a download read: the one its read was
    /// conditioned on (`If-Match`), not the remote picture's present one,
    /// which a feed page may have moved on to a newer content meanwhile.
    fn read_etag(op: &OpRow, rec: &NodeRecord) -> Option<crate::ids::Etag> {
        match &op.condition {
            Some(Condition::IfMatch(e)) => Some(e.clone()),
            _ => rec.remote.as_ref().and_then(|r| r.etag.clone()),
        }
    }

    /// The base for an item both sides now hold the same way, at the
    /// place the device has it.
    fn base_from(l: &LocalRow, remote_etag: Option<crate::ids::Etag>) -> SyncedRow {
        SyncedRow::of_disk(
            l.node,
            l.parent,
            to_nfc(l.name.as_str().unwrap_or_default()),
            l,
            remote_etag,
        )
    }

    /// The remote picture from a write's answer (F8: the answer's entry is
    /// what the feed will carry).
    fn remote_from(n: NodeId, mount: &crate::ids::MountId, e: &Entry) -> RemoteRow {
        RemoteRow {
            node: n,
            id: e.id.clone(),
            mount: mount.clone(),
            parent: e.parent.clone(),
            name: e.name.clone(),
            kind: e.kind,
            size: e.size.unwrap_or(0),
            mtime_us: e.mtime_us,
            etag: e.etag.clone(),
            hash: e.hash,
            exec: e.exec,
            seq: e.seq,
            crypt: crate::tree::Crypt::None,
            departed: None,
            listed: 0,
            source: RowSource::Answer,
        }
    }

    /// Whether the folder of an entry read by its id is held in the mount
    /// the answer names. If not, one of the two moved since the feed was
    /// read: held as the old mount's, the number of the new one could stand
    /// above every later one of the old.
    fn place_is_held(&self, info: &EntryInfo) -> EngineResult<bool> {
        let Some(p) = &info.entry.parent else {
            return Ok(true);
        };
        let held = match self.store.node_by_remote(p)? {
            Some(pn) => self.store.node(pn)?.and_then(|x| x.remote),
            None => None,
        };
        Ok(held.is_some_and(|r| r.mount == info.mount))
    }

    /// The mount an entry of an answer (or of a refusal, 8.4) is in: the
    /// mount of its parent as held. A number is that mount's storage's
    /// (6.2), so the row must name it, or a marker of the old mount is
    /// judged against a number of another storage (review 2026-11-29
    /// finding 5). Where the parent is not held (it left the picture
    /// between the plan and the answer), the mount the node's entry was
    /// held in: rule 4 moves the row when the feed brings it elsewhere.
    /// An entry with no parent is a mount's root, and it is that mount's
    /// (a 409 `exists` names the root of a mount at the place a creation
    /// went to, contract (o)); taken for the node's own mount, a share's
    /// root became a home entry with no place, planned for ever (E62).
    fn mount_of_answer(&self, rec: &NodeRecord, e: &Entry) -> EngineResult<MountId> {
        if e.parent.is_none()
            && let Some(m) = self
                .store
                .mounts()?
                .into_iter()
                .find(|m| m.root_remote == e.id)
        {
            return Ok(m.id);
        }
        if let Some(p) = &e.parent
            && let Some(pn) = self.store.node_by_remote(p)?
            && let Some(pr) = self.store.node(pn)?.and_then(|x| x.remote)
        {
            return Ok(pr.mount);
        }
        Ok(rec
            .remote
            .as_ref()
            .map_or_else(|| rec.mount.clone(), |r| r.mount.clone()))
    }

    /// Writes for a remote picture from an answer (the feed's picture where
    /// it already brought a newer one). False when the id belongs to
    /// another node that is more than the device's own echo of this write.
    fn remote_answer_writes(
        &self,
        rec: &NodeRecord,
        e: &Entry,
        b: &mut Batch,
    ) -> EngineResult<bool> {
        let mount = self.mount_of_answer(rec, e)?;
        self.remote_entry_writes(rec, e, &mount, b)
    }

    /// As `remote_answer_writes`, for an entry whose mount is known.
    fn remote_entry_writes(
        &self,
        rec: &NodeRecord,
        e: &Entry,
        mount: &MountId,
        b: &mut Batch,
    ) -> EngineResult<bool> {
        let mut held = rec.remote.clone().filter(|r| r.id == e.id);
        if let Some(o) = self.store.node_by_remote(&e.id)?
            && o != rec.node
        {
            // Another node holds the entry. Only the device's own echo
            // may: a node with nothing but Hearth's picture, which the
            // feed brought before this answer (a creation repeated after
            // a lost answer, 8.5). It is the same entry, so it joins this
            // node; anything else is not this answer's to change.
            let Some(orec) = self.store.node(o)? else {
                return Ok(false);
            };
            let echo = orec.local.is_none() && orec.synced.is_none() && !self.in_flight(o)?;
            let Some(orow) = orec.remote.filter(|_| echo) else {
                return Ok(false);
            };
            b.push(Write::DelRemote(o));
            b.push(Write::DelNode(o));
            held = Some(orow);
        }
        if rec.mount != *mount {
            // The node is in the mount its entry is in.
            b.push(Write::PutNode(rec.node, mount.clone()));
        }
        match held {
            // The feed already holds a newer state of the entry than the
            // answer, in the same mount (numbers of two storages are never
            // compared, rule 4): that one stays (on this node).
            Some(mut r) if r.mount == *mount && r.seq > e.seq => {
                r.node = rec.node;
                b.push(Write::PutRemote(r));
            }
            Some(r) if r.mount != *mount => {
                // The device's own move took the entry to another mount
                // (9.5): rule 4 for an answer. The node moves with it, and
                // a folder is listed there, since what is held below it
                // still names the old mount and numbers of the old
                // storage, and the new mount's feed may never send them
                // (6.2: inside one storage they keep their numbers).
                b.push(Write::PutRemote(Self::remote_from(rec.node, mount, e)));
                if e.kind == Kind::Folder {
                    self.queue_folder_lists(mount, vec![e.id.clone()], b)?;
                }
            }
            _ => b.push(Write::PutRemote(Self::remote_from(rec.node, mount, e))),
        }
        Ok(true)
    }

    /// A place in `.hearthsync/recovered/` for a file the engine keeps
    /// there: `recovered/<date>/<id>-<name>` (the date makes the folder easy
    /// for a person to read; the id keeps two files of one name apart).
    pub(super) fn recovered_place(
        &mut self,
        env: &mut Env<'_>,
        name: &LocalName,
    ) -> Result<(crate::ids::RecoveredId, LocalPath), FsError> {
        let date = format_date(env.clock.now_ns().div_euclid(1_000_000_000));
        let dir = layout::recovered_dir().join(&LocalName(date.into_bytes()));
        for d in [layout::recovered_dir(), dir.clone()] {
            match mkdir_durably(env, &d) {
                Ok(()) | Err(FsError::Exists) => {}
                Err(e) => return Err(e),
            }
        }
        let id = self.alloc_recovered();
        let mut n = format!("{}-", id.0).into_bytes();
        n.extend_from_slice(&name.0);
        Ok((id, dir.join(&LocalName(n))))
    }

    /// A free conflict-copy name in a local folder (3.5.1).
    fn local_conflict_name(
        &self,
        env: &mut Env<'_>,
        parent: NodeId,
        parent_path: &LocalPath,
        original: &str,
        mtime_ns: i64,
    ) -> EngineResult<Option<String>> {
        let secs = mtime_ns.div_euclid(1_000_000_000);
        let local = secs + i64::from(env.clock.utc_offset_s(mtime_ns));
        let max = self.name_limit();
        for k in 1..1000 {
            let Some(name) = conflict_name(original, &self.device, local, k, max) else {
                return Ok(None);
            };
            let key = key_of_str(&name, &self.cfg.volume);
            if self.store.local_child_by_key(parent, &key)?.is_some() {
                continue;
            }
            match env
                .fs
                .stat(&parent_path.join(&LocalName::from_str_nfc(&name)))
            {
                Ok(None) => return Ok(Some(name)),
                Ok(Some(_)) => {}
                Err(_) => return Ok(None),
            }
        }
        Ok(None)
    }

    /// Why a download of `size` bytes cannot begin now for lack of room
    /// on the device's disk, or `None` when it fits. It fits when the free
    /// space covers it, the reserve kept free (`Config::disk_reserve_
    /// bytes`), and what the downloads already under way (other than
    /// `op`) have still to write: each of those measured the same free
    /// space when it began, and counting them is what keeps two downloads
    /// that fit one at a time from filling the disk together, failing,
    /// and starting again in step for ever. The cost is a look at the
    /// journal's transfers, once per download begun.
    fn no_room_for(
        &mut self,
        env: &mut Env<'_>,
        op: crate::ids::OpId,
        size: u64,
    ) -> EngineResult<Option<String>> {
        let free = match self.outside(env)?.fs.free_space() {
            Ok(f) => f,
            Err(e) => {
                return Ok(Some(format!(
                    "waiting for space: the free space cannot be measured ({e:?})"
                )));
            }
        };
        let promised = self.bytes_promised_to_downloads(Some(op))?;
        let needed = size
            .saturating_add(self.cfg.disk_reserve_bytes)
            .saturating_add(promised);
        if free >= needed {
            return Ok(None);
        }
        Ok(Some(format!(
            "waiting for space: {size} bytes to download, {} kept free and \
             {promised} still to come for other downloads, {free} free",
            self.cfg.disk_reserve_bytes
        )))
    }

    /// The bytes the downloads under way, other than `except`, have still
    /// to write to their temp files.
    fn bytes_promised_to_downloads(&self, except: Option<crate::ids::OpId>) -> EngineResult<u64> {
        Ok(self
            .store
            .transfer_bytes_left(OpKind::Download, OpState::Transferring, except)?)
    }

    /// The timer of the items waiting for space (`ProblemKind::NoSpace`):
    /// free space is measured once, and the items that fit in it, taken in
    /// the order they were listed, are planned again; the rest stay listed
    /// and the timer is set again. A download planned this way checks the
    /// room again when it begins (`no_room_for`), so this choice only
    /// spares replanning what cannot fit. Without anything waiting the
    /// timer stops.
    ///
    /// The listing of an item that fits ends here: its reason, no room,
    /// has ended, and what the item does next is the plan's to say (a
    /// download that meets a full disk after all is listed again by its
    /// own refusal). Left until a download of it was done, the listing
    /// outlived its reason wherever the next plan was not that download:
    /// a file listed for space that the person then replaced by a folder
    /// waited for the folder's name, the folder was listed `name_clash`
    /// against "an item that cannot sync", and both stayed listed for
    /// good with room on the disk (review of 2026-12-05, third round,
    /// must fix 1).
    pub(super) fn check_space(&mut self, env: &mut Env<'_>, now: i64) -> EngineResult<()> {
        let mut waiting: Vec<ProblemRow> = self
            .store
            .problems()?
            .into_iter()
            .filter(|p| p.kind == ProblemKind::NoSpace)
            .collect();
        if waiting.is_empty() {
            self.next_space_check_ns = None;
            return Ok(());
        }
        waiting.sort_by_key(|p| (p.first_ns, p.subject.clone()));
        // Measured as a download's own look measures it (`no_room_for`):
        // less the reserve and the bytes the downloads under way have
        // still to write. Without them, an item a running download keeps
        // out was ended here and listed again by its download's look at
        // every period (the fourth review, N5).
        let promised = self.bytes_promised_to_downloads(None)?;
        let mut room = self
            .outside(env)?
            .fs
            .free_space()
            .unwrap_or(0)
            .saturating_sub(self.cfg.disk_reserve_bytes)
            .saturating_sub(promised);
        let mut b = Vec::new();
        let mut still_waiting = false;
        for p in waiting {
            let Subject::Node(n) = p.subject else {
                continue;
            };
            let Some(rec) = self.store.node(n)? else {
                continue;
            };
            // What a download brings; another item that met a full disk
            // (a folder made, a conflict copy) needs only the reserve.
            let need = rec
                .remote
                .as_ref()
                .filter(|r| r.kind == Kind::File)
                .map_or(0, |r| r.size);
            if need <= room {
                room -= need;
                self.clear_problem(n, &mut b)?;
                b.push(Write::MarkDirty(n));
            } else {
                still_waiting = true;
            }
        }
        self.next_space_check_ns =
            still_waiting.then(|| now.saturating_add(super::secs(self.cfg.space_check_s)));
        self.commit(b)
    }

    /// The longest name both Hearth and the volume take.
    fn name_limit(&self) -> usize {
        let hearth = self.hello.as_ref().map_or(250, |h| h.limits.name_bytes_max);
        match self.cfg.volume.max_name_bytes {
            Some(v) => hearth.min(v),
            None => hearth,
        }
    }

    // ----- downloads (3.6, 3.7) -----

    // One match over the download's journalled states in their order: split,
    // the order R24 depends on would no longer be read in one place.
    #[allow(clippy::too_many_lines)]
    fn op_download(&mut self, env: &mut Env<'_>, mut op: OpRow) -> EngineResult<Outcome> {
        let n = op.node;
        let Some(rec) = self.rec(n)? else {
            return fail(Fail::replan());
        };
        match op.state {
            // R24: from the swap on, the check of what it replaced runs
            // whatever Hearth's picture has become since; only before the
            // swap does a change there send the plan back.
            // A new file whose name was looked at in this run lands
            // (`download_land`); R24's window is a replaced file's.
            OpState::Swapping
                if self
                    .runtime
                    .get(&op.id)
                    .is_some_and(|rt| rt.landing.is_some()) =>
            {
                return self.download_land(env, op, &rec);
            }
            OpState::Swapping | OpState::Swapped => return self.download_in_window(env, op, &rec),
            _ => {}
        }
        let Some(r) = rec.remote.clone() else {
            return fail(Fail::replan());
        };
        let Some(Condition::IfMatch(etag)) = op.condition.clone() else {
            return fail(Fail::new(Failure::WaitForChange(
                crate::tree::ProblemKind::Refused,
                "a download without the etag it reads".into(),
            )));
        };
        if r.etag.as_ref() != Some(&etag) && op.state < OpState::Swapping {
            // The feed moved on: the plan is stale.
            return fail(Fail::replan());
        }
        if op.state < OpState::Swapping
            && !self.hearth_still_holds_it_there(&rec, &op, Some(Kind::File), true)?
        {
            // Moved or gone on Hearth since the plan (F3): nothing is
            // shown on disk.
            return fail(Fail::replan());
        }
        let temp = layout::temp_for(op.id);
        match op.state {
            OpState::Planned => {
                // A download that does not fit waits for space, listed;
                // nothing else waits with it (I10).
                if let Some(why) = self.no_room_for(env, op.id, r.size)? {
                    return fail(Fail::new(Failure::WaitForChange(ProblemKind::NoSpace, why)));
                }
                match self.outside(env)?.fs.create(&temp) {
                    Ok(()) => {}
                    Err(FsError::Exists) => {
                        // Finding 10: a file already under this operation's
                        // temporary name is not this download's (it made
                        // none yet): an earlier life's, met because the
                        // numbers started again after a lost database. It
                        // may be the person's replaced, unexamined file, so
                        // it is never truncated: the orphans are taken in
                        // again (`adopt_orphan_temps`) before this begins.
                        self.orphan_temps_pending = true;
                        return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                    }
                    Err(e) => return fail(Fail::fs(&e)),
                }
                op.state = OpState::Transferring;
                let t = TransferRow {
                    op: op.id,
                    temp: Some(temp),
                    upload_id: None,
                    total: r.size,
                    chunk_size: self.cfg.range_size,
                    done: 0,
                    expect_etag: Some(etag),
                    new_file_id: None,
                    aside: None,
                    blocks: false,
                };
                Ok(Outcome::Continue(vec![
                    Write::PutOp(op),
                    Write::PutTransfer(t),
                ]))
            }
            OpState::Transferring => {
                // Every call of this step is on the download's own
                // temporary file, or Hearth's read into it: the durability
                // boundary's one exception (`durable`), once the row that
                // names the file is durable.
                let Some(mut t) = self.store.transfer(op.id)? else {
                    op.state = OpState::Planned;
                    return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                };
                // A file Hearth has no hash of (R19) is checked at the end
                // against the bytes received, as they were written
                // (`OpRuntime::received`). When the ranges written do not
                // match the bytes it holds, the download starts again from
                // its first byte, once: Hearth's hash went in the middle of
                // a run, and the ranges written while it was known were not
                // hashed into `received` (the eighteenth review's S1,
                // `tests::rc24r_scenes`). A restart reaches no such state:
                // `start_recover` already sets an unhashed download back to
                // byte 0 (review note 26), which the lead's ruling (a) of
                // 2026-12-06 confirms.
                let received = self
                    .runtime
                    .get(&op.id)
                    .and_then(|rt| rt.received.as_ref())
                    .map(|(n, _)| *n);
                if r.hash.is_none() && t.done > 0 && received != Some(t.done) {
                    if let Some(rt) = self.runtime.get_mut(&op.id) {
                        rt.received = None;
                    }
                    t.done = 0;
                    return Ok(Outcome::Continue(vec![Write::PutTransfer(t)]));
                }
                // Block transfer (21.8): chunks the device already holds
                // are taken from its earlier version, the rest fetched.
                if t.done < t.total
                    && let Some(outcome) =
                        self.blocks_download(env, &op, &rec, &r, &etag, &mut t, &temp)?
                {
                    return Ok(outcome);
                }
                if t.done < t.total {
                    let len = t.chunk_size.min(t.total - t.done);
                    let ask = ReadAsk {
                        id: r.id.clone(),
                        etag: etag.clone(),
                        offset: t.done,
                        len,
                        whole: t.done == 0 && len == t.total,
                    };
                    let ans = match self.read_grouped(env, &op, ask)? {
                        None => return Ok(Outcome::Parked),
                        Some(Ok(a)) => a,
                        Some(Err(e)) => return fail(Fail::remote(&e)),
                    };
                    if ans.bytes.len() as u64 != len || ans.total != t.total {
                        // A short body (the connection was cut, 7), or a
                        // whole size other than the feed announced: not
                        // the bytes this download was planned for.
                        return fail(Fail::new(Failure::Retry { after_s: None }));
                    }
                    if ans.etag != etag {
                        // An answer for another version than the one asked
                        // (`If-Match` not kept, by Hearth or a proxy). For
                        // a file Hearth has no hash of, the etag and the
                        // size are all the check there is (contract 7,
                        // docs/sync.md 4.5 item 2): such bytes are never
                        // written, and the read is tried again by the
                        // ordinary backoff.
                        return fail(Fail::new(Failure::Retry { after_s: None }));
                    }
                    if let Err(e) = self
                        .outside_for_temp(env, op.id)?
                        .fs
                        .write_at(&temp, t.done, &ans.bytes)
                    {
                        return fail(Fail::fs(&e));
                    }
                    if r.hash.is_none() {
                        let rt = self.runtime.entry(op.id).or_default();
                        let mut h = match rt.received.take() {
                            Some((_, h)) if t.done > 0 => h,
                            _ => crate::ids::ContentHasher::new(),
                        };
                        h.update(&ans.bytes);
                        rt.received = Some((t.done + len, h));
                    }
                    t.done += len;
                    return Ok(Outcome::Continue(vec![Write::PutTransfer(t)]));
                }
                // Whole: verify before anything is visible (I5). In the
                // step's second half the flush was made with the group's,
                // and the hash it read came back with the answer.
                let got = match self.answered_flush(op.id) {
                    Some((Some(got), Ok(()))) => got,
                    Some((_, Err(e))) => return fail(Fail::fs(&e)),
                    Some((None, Ok(()))) => return fail(Fail::replan()),
                    None => match self.download_verify(env, &op, &r, &etag, t.total, &temp)? {
                        Ok(got) => got,
                        Err(outcome) => return Ok(outcome),
                    },
                };
                let m = match self.outside_for_temp(env, op.id)?.fs.stat(&temp) {
                    Ok(Some(m)) if m.size == t.total => m,
                    Ok(_) => return fail(Fail::new(Failure::Retry { after_s: None })),
                    Err(e) => return fail(Fail::fs(&e)),
                };
                t.new_file_id = Some(m.file_id);
                self.runtime.entry(op.id).or_default().placed = Some((m.size, m.mtime_ns));
                op.expect_hash = Some(got);
                op.state = OpState::Verified;
                Ok(Outcome::Continue(vec![
                    Write::PutOp(op),
                    Write::PutTransfer(t),
                ]))
            }
            OpState::Verified => self.download_swap(env, op, &rec),
            OpState::Swapping | OpState::Swapped => self.download_in_window(env, op, &rec),
            OpState::Finishing | OpState::Aborting | OpState::Interrupted | OpState::Restoring => {
                fail(Fail::replan())
            }
        }
    }

    /// The first half of a whole download's check (I5): the temp file is
    /// read and its hash compared, its times are set, and its flush is
    /// asked for (with the other downloads' of the step: `group`). `Ok`
    /// with the hash read when the file is flushed; `Err` with the step's
    /// outcome otherwise (a failure, or `Parked` while the flush waits for
    /// the group's).
    fn download_verify(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        r: &RemoteRow,
        etag: &crate::ids::Etag,
        total: u64,
        temp: &LocalPath,
    ) -> EngineResult<Result<Hash, Outcome>> {
        let got = match read_hash(
            self.outside_for_temp(env, op.id)?,
            temp,
            total,
            self.cfg.range_size,
        ) {
            Ok(h) => h,
            Err(e) => return fail(Fail::fs(&e)).map(Err),
        };
        // Where Hearth knows no hash (`hash: null`, R19), the
        // check is the size and the etag only, each range's answer
        // checked above: a same-size alteration on the way is not
        // seen here (docs/decisions.md, "Unhashed downloads"). The
        // hash recorded as the content the device holds
        // (`expect_hash`), so that Hearth's hash for this etag,
        // when it comes and differs, plans the download again, is
        // a content seen twice: the read of the temp file must
        // equal the bytes received and written. A read that gives
        // other bytes (a fault of the disk or its driver) is never
        // taken for the base, which would then be a content the
        // disk never held (R27, I5; the simulator's seed 23078):
        // nothing is placed, and the download starts again, as a
        // mismatch with Hearth's hash does.
        if r.hash.is_none() {
            let known = if total == 0 {
                Some(crate::ids::ContentHasher::new().finish())
            } else {
                self.runtime
                    .get(&op.id)
                    .and_then(|rt| rt.received.as_ref())
                    .filter(|(n, _)| *n == total)
                    .map(|(_, h)| h.clone().finish())
            };
            if known != Some(got) {
                if let Some(rt) = self.runtime.get_mut(&op.id) {
                    rt.received = None;
                }
                let received = known.map_or_else(|| "unknown".into(), |h| h.to_string());
                return self.hash_mismatch(
                    env,
                    op,
                    Transferred::Download(etag.clone(), known.unwrap_or(got)),
                    &format!(
                        "the downloaded file reads back otherwise than the bytes received: received {received}, read {got}"
                    ),
                ).map(Err);
            }
        }
        if let Some(want) = r.hash
            && want != got
        {
            return self
                .hash_mismatch(
                    env,
                    op,
                    Transferred::Download(etag.clone(), want),
                    &format!("Hearth's copy does not match its hash: expected {want}, read {got}"),
                )
                .map(Err);
        }
        let now = env.clock.now_ns();
        let mtime_ns = hearth_mtime_ns(r.mtime_us, now);
        if let Err(e) = self
            .outside_for_temp(env, op.id)?
            .fs
            .set_meta(temp, mtime_ns, r.exec)
        {
            return fail(Fail::fs(&e)).map(Err);
        }
        let flush = Ask::Flush {
            files: vec![temp.clone()],
            dirs: Vec::new(),
            hash: Some(got),
        };
        match self.grouped(env, op, flush)? {
            None => Ok(Err(Outcome::Parked)),
            Some(Answer::Flush(_, Ok(()))) => Ok(Ok(got)),
            Some(Answer::Flush(_, Err(e))) => fail(Fail::fs(&e)).map(Err),
            Some(_) => fail(Fail::replan()).map(Err),
        }
    }

    /// A download between its swap and the check of what it replaced
    /// (R24): after a crash at `Swapping`, the file ids say whether the
    /// swap happened; at `Swapped`, the replaced file is examined.
    fn download_in_window(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
    ) -> EngineResult<Outcome> {
        if op.state == OpState::Swapped {
            return self.download_examine(env, op, rec, false);
        }
        let n = op.node;
        let temp = layout::temp_for(op.id);
        {
            // After a crash: did the swap or rename happen? The file ids
            // say, without trusting the row.
            let Some(t) = self.store.transfer(op.id)? else {
                return fail(Fail::replan());
            };
            let target = if op.target_name.is_some() {
                self.target_path(&op)?
            } else {
                self.path(n)?
            };
            let Some(target) = target else {
                return fail(Fail::replan());
            };
            let at_target = self
                .outside(env)?
                .fs
                .stat(&target)
                .ok()
                .flatten()
                .map(|m| m.file_id);
            let at_temp = self
                .outside(env)?
                .fs
                .stat(&temp)
                .ok()
                .flatten()
                .map(|m| m.file_id);
            if at_target.is_some() && at_target == t.new_file_id {
                if op.target_name.is_some() {
                    return self.download_new_done(env, &op, rec, &target);
                }
                op.state = OpState::Swapped;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            } else if at_temp.is_some() && at_temp == t.new_file_id {
                op.state = OpState::Verified;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            } else if at_temp.is_some() && at_target.is_some() && op.target_name.is_none() {
                // The exchange was made (the file it took out is under
                // the temporary name) and the downloaded file is no
                // longer at the target: the person removed it and put
                // another there before this start. The file taken out is
                // examined as after any exchange, and the picture of the
                // target is written from a look at it
                // (`downloaded_pictures`): the person's file, to be read.
                // Planned again from here, the taken file could not be
                // put back at a place that is taken, and the operation
                // stayed listed until the person moved their file away.
                op.state = OpState::Swapped;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            } else if at_temp.is_some()
                && at_target.is_none()
                && op.target_name.is_none()
                && let Some(l) = rec.local.clone()
            {
                // The exchange was made (the file it took out is under the
                // temporary name) and the person removed the downloaded
                // file from the target since. Nothing is at the place to
                // examine against, so the swap is not kept: the file taken
                // out goes back at its free name, as a removal's does
                // (`delete_put_back`; I2), and the node is planned again
                // from the pictures as they are then (3.5). Left as a
                // place not as expected, the operation held the file under
                // its temporary name and was tried again every few minutes
                // for ever (the simulator's seed 23768, I7).
                let same = self
                    .outside(env)?
                    .fs
                    .stat(&temp)
                    .ok()
                    .flatten()
                    .is_some_and(|m| {
                        m.file_id == l.file_id && m.size == l.size && m.mtime_ns == l.mtime_ns
                    });
                let synced = l
                    .hash
                    .filter(|h| same && rec.synced.as_ref().is_some_and(|s| s.hash == Some(*h)));
                self.delete_put_back(env, &op, &l, &target, synced)
            } else {
                fail(Fail::replan().rescan(rec.local.as_ref().and_then(|l| l.parent)))
            }
        }
    }

    /// Steps 3 and 4 of 3.7: look at the target once more, then swap (or
    /// rename without replacing, for a new file).
    fn download_swap(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
    ) -> EngineResult<Outcome> {
        let temp = layout::temp_for(op.id);
        let creating = op.target_name.is_some();
        let target = if creating {
            self.target_path(&op)?
        } else {
            self.path(op.node)?
        };
        let Some(target) = target else {
            return fail(Fail::replan());
        };
        let now = match self.outside(env)?.fs.stat(&target) {
            Ok(m) => m,
            Err(e) => return fail(Fail::fs(&e)),
        };
        // The look at the file the download replaces (`looks`): none for a
        // new name, where nothing may stand.
        let looked = if creating {
            if now.is_some() || self.name_taken_locally(&op)? {
                return fail(Fail::replan().rescan(op.target_parent));
            }
            None
        } else {
            let Some(l) = &rec.local else {
                return fail(Fail::replan());
            };
            match self.renamed_out_of_its_picture(env, l)? {
                Ok(false) => {}
                Ok(true) => return fail(Fail::replan().rescan(l.parent)),
                Err(e) => return fail(Fail::fs(&e)),
            }
            match now
                .as_ref()
                .and_then(|m| Self::looked_at_file(l, &target, m))
            {
                Some(looked) => Some(looked),
                // A local edit arrived: stop, back to the planner (3.7, 3).
                None => return fail(Fail::replan().rescan(l.parent)),
            }
        };
        op.state = OpState::Swapping;
        self.commit(vec![Write::PutOp(op.clone())])?;
        let Some(looked) = looked else {
            // A new file replaces nothing, so no window follows (R24),
            // and the rename refuses a name taken since the look: the
            // landing is a step of its own (`download_land`), taken at
            // once when the file steps alone and after every other new
            // file's look when it steps with others (`group`), so that
            // one flush makes all their `Swapping` rows durable.
            self.runtime.entry(op.id).or_default().landing = Some(Landing::Looked);
            return Ok(Outcome::Continue(Vec::new()));
        };
        match looks::exchange_looked(self.outside(env)?.fs, &temp, looked) {
            Ok(()) => {
                // The exchange is durable before it is recorded
                // (finding 2): a power cut could otherwise undo it
                // under a journal that says `Swapped`, and the check
                // would take the download under the temporary name
                // for the replaced file. Should the flush fail, the
                // journal still says `Swapping`, whose step asks the
                // file ids where each file is.
                if let Err(e) = flush_rename(self.outside(env)?, &temp, &target) {
                    return fail(Fail::fs(&e));
                }
                // R24 (b): the replaced file is examined in the same
                // step, waiting for nothing: no request, no timer, no
                // other operation comes between the swap and step 5.
                op.state = OpState::Swapped;
                self.commit(vec![Write::PutOp(op.clone())])?;
                self.download_examine(env, op, rec, false)
            }
            Err(FsError::InUse) => {
                // Another program holds the file open, and the disk
                // refused the exchange: nothing moved (it is atomic),
                // so the download is back before its swap, its bytes
                // kept, and nothing waits under a temporary name. The
                // file is never written into while in use (I2).
                op.state = OpState::Verified;
                self.commit(vec![Write::PutOp(op)])?;
                fail(Fail::fs(&FsError::InUse))
            }
            Err(e) => fail(Fail::fs(&e).rescan(rec.local.as_ref().and_then(|l| l.parent))),
        }
    }

    /// The local picture and the base for a download that is in place,
    /// from a look at what stands at the target now. A step that
    /// finishes a download, in the run that began it or after a start
    /// from the journal, records Hearth's content as the device's only
    /// for the file the engine itself put there:
    ///
    /// - in the run that wrote it, the file with the number the journal
    ///   holds and the size and modification time the engine read just
    ///   before it put the file in place (`OpRuntime::placed`);
    /// - otherwise (after a start those are not known; or they differ)
    ///   the file whose content, read now, is the content downloaded.
    ///
    /// Anything else there is the person's: a save into the file, or
    /// another file made at the name, since the engine put its own in
    /// place. Its picture is written without a hash, so it is read, and
    /// the base says what both sides held (Hearth's content, which was
    /// on the device for that moment): the rows then send the person's
    /// content as an edit of it, or keep both where Hearth changed too.
    ///
    /// Before, the picture took the size and time from the disk and the
    /// hash from the download, whatever stood there: a process killed
    /// after Hearth's content was in place, and a save before the next
    /// start, left the person's content recorded as synced with
    /// Hearth's hash. Nothing was sent, and Hearth's next version
    /// replaced it with no copy kept (I1, I2; the simulator's races
    /// crash-replace-file-edit and -remake, 2026-12-05).
    fn downloaded_pictures(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        parent: Option<NodeId>,
        name: &LocalName,
        target: &LocalPath,
    ) -> EngineResult<FsResult<(LocalRow, SyncedRow)>> {
        // Whatever stands at the target is pictured as a file here, a
        // folder the person made there too (third review, note N6): it
        // is not the engine's (no folder has the downloaded content),
        // so its picture has no hash, and the scanner's next read finds
        // the folder as the retype it is. Proven at every cut by the
        // replay scenes with a folder at the name; asking the kind
        // first would add a second way through every one of those
        // paths for the same end.
        let mut l = match self.fresh_local(
            env,
            op.node,
            parent,
            name,
            target,
            Kind::File,
            op.expect_hash,
        ) {
            Ok(l) => l,
            Err(e) => return Ok(Err(e)),
        };
        let t = self.store.transfer(op.id)?;
        // The two tests before the read only spare it (mutants DP2 and
        // DP3 survive: the read alone gives the same answer): a download
        // finished in the run that wrote it is not read twice, and a
        // file of another size is not read at all.
        //
        // The window nobody can test (docs/core-design.md, "A folder's
        // identity", limit 8): in the run that wrote the file, "the
        // engine's own" is the journal's number with the size and
        // modification time read just before the file was put in place.
        // A save into that file, of the same size, that puts the old
        // modification time back, in the few calls between the landing
        // and this look, passes as the engine's. Nothing here closes it:
        // the change time cannot tell, since the engine's own rename
        // moved it after `placed` was read, and reading every file
        // again after its landing would double the disk work of every
        // download. What it costs is bounded: the save is recorded as
        // Hearth's content and is not sent until the file changes
        // again; it is never lost, because a file is compared by its
        // content, under a temporary name, before anything replaces or
        // removes it (R24), and a content that is not the recorded one
        // is kept.
        let written = t.as_ref().and_then(|t| t.new_file_id) == Some(l.file_id)
            && self.runtime.get(&op.id).and_then(|r| r.placed) == Some((l.size, l.mtime_ns));
        let ours = written
            || (t.as_ref().is_some_and(|t| t.total == l.size)
                && match read_hash(self.outside(env)?, target, l.size, self.cfg.range_size) {
                    Ok(h) => Some(h) == op.expect_hash,
                    Err(e) => return Ok(Err(e)),
                });
        let mut s = Self::base_from(&l, Self::read_etag(op, rec));
        if !ours {
            l.hash = None;
            // The base is Hearth's content, not this file: its size is
            // that content's (read only where Hearth knows no hash of an
            // entry, R19; no scene of this step has such an entry, and
            // mutant DP5 survives).
            s.size = t.map_or(s.size, |t| t.total);
        }
        Ok(Ok((l, s)))
    }

    /// A new file's landing: the rename of its verified temp file to its
    /// free name (3.7's step 4 with nothing to replace), the flush of the
    /// folders the rename changed, asked with the other landings' of the
    /// step (`group`), and the record of the file in place. Reached only
    /// in the run that looked at the name (`OpRuntime::landing`); after a
    /// restart the file ids say where the file is (`download_in_window`).
    fn download_land(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
    ) -> EngineResult<Outcome> {
        let temp = layout::temp_for(op.id);
        let Some(target) = self.target_path(&op)? else {
            self.landing_over(&op);
            return fail(Fail::replan());
        };
        // The step's second half: the rename was made, and its folders
        // were flushed with the group's.
        if let Some((_, flushed)) = self.answered_flush(op.id) {
            self.landing_over(&op);
            return match flushed {
                Ok(()) => self.download_landed(env, &op, rec, &target),
                Err(e) => fail(Fail::fs(&e)),
            };
        }
        if self.runtime.get(&op.id).and_then(|rt| rt.landing) == Some(Landing::Moved) {
            // The rename was made and its flush was not answered (the
            // operation's row changed before the group's calls). The file
            // ids say where the file is, as after a restart.
            self.landing_over(&op);
            return self.download_in_window(env, op, rec);
        }
        match looks::move_own(self.outside(env)?.fs, &temp, &target) {
            Ok(()) => {
                self.runtime.entry(op.id).or_default().landing = Some(Landing::Moved);
                let flush = Ask::Flush {
                    files: Vec::new(),
                    dirs: rename_dirs(&temp, &target),
                    hash: None,
                };
                let Some(answer) = self.grouped(env, &op, flush)? else {
                    return Ok(Outcome::Parked);
                };
                self.landing_over(&op);
                match answer {
                    Answer::Flush(_, Ok(())) => self.download_landed(env, &op, rec, &target),
                    Answer::Flush(_, Err(e)) => fail(Fail::fs(&e)),
                    _ => fail(Fail::replan()),
                }
            }
            Err(FsError::Exists) => {
                self.landing_over(&op);
                fail(Fail::replan().rescan(op.target_parent))
            }
            Err(FsError::InUse) => {
                // Another program holds the name: nothing moved, so
                // the download is back before its swap with its bytes
                // kept under its temporary name, as for an exchange
                // refused (`download_swap`). Left at `Swapping`, the
                // listing that follows the second refusal gave the
                // operation up and left its temp unnamed by the journal,
                // and the next start moved it into `recovered/` (the
                // simulator's seed 23157; R17 and R24 (e) are for the
                // temps of unknown operations only).
                self.landing_over(&op);
                op.state = OpState::Verified;
                self.commit(vec![Write::PutOp(op)])?;
                fail(Fail::fs(&FsError::InUse))
            }
            // The folder the file goes into is not where the tree has it
            // (removed, or a file put in its place, unseen): it is read
            // before the file is planned again (E96, as `op_mkdir_local`).
            // Planned again from the same pictures, the file was read
            // from Hearth again and refused its place at every round,
            // without end.
            Err(e) if not_there(&e) => {
                self.landing_over(&op);
                fail(Fail::replan().rescan(op.target_parent))
            }
            Err(e) => {
                self.landing_over(&op);
                fail(Fail::fs(&e))
            }
        }
    }

    /// Ends what this run remembers of a new file's landing: from here
    /// the journal and the file ids speak for it.
    fn landing_over(&mut self, op: &OpRow) {
        if let Some(rt) = self.runtime.get_mut(&op.id) {
            rt.landing = None;
        }
    }

    /// A new file is in place, as the file ids said after a restart or a
    /// landing whose flush was not answered: its rename is made durable,
    /// and it is recorded (`download_landed`).
    fn download_new_done(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        target: &LocalPath,
    ) -> EngineResult<Outcome> {
        // The temp file's rename into place is durable before the file is
        // recorded as synced there.
        if let Err(e) = flush_rename(self.outside(env)?, &layout::temp_for(op.id), target) {
            return fail(Fail::fs(&e));
        }
        self.download_landed(env, op, rec, target)
    }

    /// A new file is in place and its rename durable: record it on both
    /// pictures and the base, from a look at it (`downloaded_pictures`).
    fn download_landed(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        target: &LocalPath,
    ) -> EngineResult<Outcome> {
        let Some(name) = target.file_name().cloned() else {
            return fail(Fail::replan());
        };
        // The look is a call to the outside like any other of this step
        // (the boundary's rule): its own rows are durable first, and it
        // goes ahead of other files' results.
        self.outside(env)?;
        let (l, s) =
            match self.downloaded_pictures(env, op, rec, op.target_parent, &name, target)? {
                Ok(x) => x,
                Err(e) => return fail(Fail::fs(&e)),
            };
        let mut done = Vec::new();
        if let Some(holder) = self.holder_giving_way(op)? {
            // E40: the device's file under the other spelling gives up its
            // node to Hearth's, which holds the name key from now on; the
            // file stays on the disk as it is, listed by its path.
            if let Some(path) = self.path(holder)? {
                done.push(self.problem_write(
                    Subject::Path(path),
                    ProblemKind::ReadOnly,
                    crate::plan::READ_ONLY_CREATE.into(),
                    self.timeline.now(env.clock),
                )?);
            }
            done.push(Write::DelNode(holder));
        }
        done.push(Write::PutLocal(l));
        done.push(Write::PutSynced(s));
        Ok(Outcome::Done(done))
    }

    /// Steps 5 and 6 of 3.7: what was replaced is examined. The synced
    /// content is taken away (`download_take_away`); anything else is a
    /// version nobody has, kept beside the target as a conflict copy (I2).
    ///
    /// `keep_beside` is R24 (b)'s end after `WINDOW_TRIES` (`fail_op`):
    /// the take-away was refused at every try, so the replaced file is
    /// kept beside as a conflict copy whatever its content, with its own
    /// node and local picture, and the download is recorded done. Put
    /// back by name alone, the copy kept the file identity the node's
    /// local picture still named, so the scan read it as the person's
    /// rename of the file: the rename went to Hearth, Hearth's current
    /// content came down into the copy, and the next window made a
    /// second copy (I9; review 20, M1, `.work/scn-rc26-v4.log`).
    // The check of what a swap replaced, 3.7's steps 5 and 6 in order: R24
    // lets nothing come between them, and so does the text.
    #[allow(clippy::too_many_lines)]
    fn download_examine(
        &mut self,
        env: &mut Env<'_>,
        op: OpRow,
        rec: &NodeRecord,
        keep_beside: bool,
    ) -> EngineResult<Outcome> {
        let temp = layout::temp_for(op.id);
        let Some(mut t) = self.store.transfer(op.id)? else {
            return fail(Fail::replan());
        };
        let Some(l) = rec.local.clone() else {
            return fail(Fail::replan());
        };
        let Some(target) = self.path(op.node)? else {
            return fail(Fail::replan());
        };
        let new_hash = op.expect_hash;
        let old_meta = match self.outside(env)?.fs.stat(&temp) {
            Ok(m) => m,
            Err(e) => return fail(Fail::fs(&e)),
        };
        let mut b: Batch = Vec::new();
        let aside = match (old_meta, t.aside.clone()) {
            (None, Some(a)) => {
                // Resumed after a cut between the conflict copy's rename
                // and its record (a stop, or a flush that failed): the
                // row names the copy's place, written before the rename,
                // so the record is finished from it
                // (`conflict_copy_record_after_a_cut`). Left to the
                // scanner, the copy was found as a new file and went up,
                // but no conflict was recorded for the version that lost
                // (I9; found by the cut matrix once it compared the
                // conflicts).
                b.extend(self.conflict_copy_record_after_a_cut(env, &op, &l, &a)?);
                if let Some(p) = l.parent {
                    self.scan_queue.entry(p).or_insert(false);
                }
                a
            }
            (None, None) => {
                // Resumed after a cut between the replaced file's removal
                // (`download_take_away`, which examined it first) and the
                // record: nothing is left to examine. With the file the
                // journal names at the target, only the record is missing,
                // and it is written from a look at it. Planned again, the
                // device held Hearth's content with the base of the one
                // before; a change of Hearth's meanwhile made the engine's
                // own download the person's edit, kept as a conflict copy
                // and sent (E109, the simulator's seed 217366).
                let at_target = match self.outside(env)?.fs.stat(&target) {
                    Ok(m) => m.map(|m| m.file_id),
                    Err(e) => return fail(Fail::fs(&e)),
                };
                if at_target.is_none() || at_target != t.new_file_id {
                    return fail(Fail::replan().rescan(l.parent));
                }
                return match self.download_done_writes(env, &op, rec, &l, &target)? {
                    Ok(w) => Ok(Outcome::Done(w)),
                    Err(e) => fail(Fail::fs(&e)),
                };
            }
            (Some(om), _) if Some(om.file_id) == t.new_file_id => {
                // The download itself is under the temporary name: the
                // swap is not there (finding 2). The journal is never
                // trusted over the file ids: the replace goes back before
                // its swap, which looks at the target again and swaps.
                let mut op = op;
                op.state = OpState::Verified;
                return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
            }
            (Some(om), _) => {
                // The same file as checked before the swap: identity, size
                // and modification time (the swap itself moves the change
                // time, so it is not compared here).
                let synced_old = l.file_id == om.file_id
                    && l.size == om.size
                    && l.mtime_ns == om.mtime_ns
                    && l.hash.is_some()
                    && rec.synced.as_ref().is_some_and(|s| s.hash == l.hash);
                let old_hash = if synced_old {
                    l.hash
                } else {
                    match read_hash(self.outside(env)?, &temp, om.size, self.cfg.range_size) {
                        Ok(h) => Some(h),
                        Err(e) => return fail(Fail::fs(&e)),
                    }
                };
                // The replaced file is compared with the synced tree by
                // content (I2): what the base holds for this file, or what
                // just replaced it, is taken away; anything else is a
                // version nobody else has. A synced content under another
                // file identity (an editor that saves by rename, a volume
                // whose swap gives new identities) is still the synced
                // content.
                let is_synced = synced_old
                    || (old_hash.is_some()
                        && rec.synced.as_ref().is_some_and(|s| s.hash == old_hash));
                if !keep_beside && (is_synced || old_hash == new_hash) {
                    return self.download_take_away(env, &op, rec);
                }
                let Some(parent) = l.parent else {
                    return fail(Fail::replan());
                };
                let Some(pp) = target.parent() else {
                    return fail(Fail::replan());
                };
                let original = to_nfc(l.name.as_str().unwrap_or_default());
                let Some(name) =
                    self.local_conflict_name(env, parent, &pp, &original, om.mtime_ns)?
                else {
                    return fail(Fail::new(Failure::Retry { after_s: None }));
                };
                let place = pp.join(&LocalName::from_str_nfc(&name));
                let copy = self.alloc_node();
                b.push(Write::PutNode(copy, rec.mount.clone()));
                b.push(Write::PutLocal(LocalRow {
                    node: copy,
                    parent: Some(parent),
                    name: LocalName::from_str_nfc(&name),
                    key: key_of_str(&name, &self.cfg.volume),
                    kind: Kind::File,
                    file_id: om.file_id,
                    size: om.size,
                    mtime_ns: om.mtime_ns,
                    ctime_ns: om.ctime_ns,
                    exec: om.exec,
                    hash: old_hash,
                    birth_ns: om.birth_ns,
                }));
                b.push(Write::MarkDirty(copy));
                let cid = self.alloc_conflict();
                b.push(Write::PutConflict(ConflictRow {
                    id: cid,
                    node: op.node,
                    copy,
                    hash: old_hash,
                    name,
                    at_ns: env.clock.now_ns(),
                }));
                // Written down before the rename, so a crash between the
                // two finds it (3.10).
                t.aside = Some(place.clone());
                self.commit(vec![Write::PutTransfer(t.clone())])?;
                match looks::move_own(self.outside(env)?.fs, &temp, &place) {
                    Ok(()) => {}
                    Err(FsError::Exists) => {
                        t.aside = None;
                        return Ok(Outcome::Continue(vec![Write::PutTransfer(t)]));
                    }
                    Err(e) => return fail(Fail::fs(&e)),
                }
                place
            }
        };
        // Both renames durable before the new file is recorded as synced
        // and the old one as a conflict copy: the swap (the temp folder and
        // the target's) and the old file's move from the temp name to its
        // copy's name (E28).
        self.make_durable()?;
        if let Err(e) =
            flush_rename(env, &temp, &target).and_then(|()| flush_rename(env, &temp, &aside))
        {
            return fail(Fail::fs(&e));
        }
        match self.download_done_writes(env, &op, rec, &l, &target)? {
            Ok(w) => b.extend(w),
            Err(e) => return fail(Fail::fs(&e)),
        }
        Ok(Outcome::Done(b))
    }

    /// The record of a replaced file's conflict copy whose rename to
    /// `place` was made and whose record a cut lost: the copy's node (the
    /// one a read gave it meanwhile, or a new one with the copy's picture
    /// as the disk shows it now) and the conflict's row, as the uncut step
    /// writes them. Nothing when the copy is not there any more (the
    /// person took it away: there is no copy to record), or when the
    /// conflict is recorded already.
    fn conflict_copy_record_after_a_cut(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        l: &LocalRow,
        place: &LocalPath,
    ) -> EngineResult<Batch> {
        let (Some(parent), Some(held)) = (l.parent, place.file_name().cloned()) else {
            return Ok(Vec::new());
        };
        let Some(name) = held.as_str().map(to_nfc) else {
            return Ok(Vec::new());
        };
        if self
            .store
            .conflicts()?
            .iter()
            .any(|c| c.node == op.node && c.name == name)
        {
            return Ok(Vec::new());
        }
        let found = match self.outside(env)?.fs.stat(place) {
            Ok(Some(m)) if m.kind == crate::fs::EntryKind::File => m,
            _ => return Ok(Vec::new()),
        };
        let hash = read_hash(self.outside(env)?, place, found.size, self.cfg.range_size).ok();
        let key = key_of_str(&name, &self.cfg.volume);
        let mut b = Vec::new();
        let copy = if let Some(read) = self.store.local_child_by_key(parent, &key)? {
            read
        } else {
            let copy = self.alloc_node();
            let Some(rec) = self.rec(op.node)? else {
                return Ok(Vec::new());
            };
            b.push(Write::PutNode(copy, rec.mount));
            b.push(Write::PutLocal(LocalRow {
                node: copy,
                parent: Some(parent),
                name: held,
                key,
                kind: Kind::File,
                file_id: found.file_id,
                size: found.size,
                mtime_ns: found.mtime_ns,
                ctime_ns: found.ctime_ns,
                exec: found.exec,
                hash,
                birth_ns: found.birth_ns,
            }));
            b.push(Write::MarkDirty(copy));
            copy
        };
        let id = self.alloc_conflict();
        b.push(Write::PutConflict(ConflictRow {
            id,
            node: op.node,
            copy,
            hash,
            name,
            at_ns: env.clock.now_ns(),
        }));
        Ok(b)
    }

    /// The pictures' change when a download is in place: the new file's
    /// local picture, and the base at the content read, at the place both
    /// sides last agreed on. A download moves nothing, so a rename made on
    /// the device since the plan stays a local move for the next plan to
    /// send, never a move "made on Hearth" to undo.
    fn download_done_writes(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        target: &LocalPath,
    ) -> EngineResult<FsResult<Batch>> {
        let (new_l, mut s) =
            match self.downloaded_pictures(env, op, rec, l.parent, &l.name, target)? {
                Ok(x) => x,
                Err(e) => return Ok(Err(e)),
            };
        if let Some(old) = &rec.synced {
            s.parent = old.parent;
            s.name.clone_from(&old.name);
        }
        Ok(Ok(vec![Write::PutLocal(new_l), Write::PutSynced(s)]))
    }

    /// The replaced file, examined and found to be the synced content (or
    /// the very content that replaced it), is taken away (3.7, R55): it is
    /// removed, as Hearth is the source of truth, on every mount (outside
    /// storage follows Hearth like any folder: docs/decisions.md,
    /// 2026-12-06). The swap was made durable before it was recorded
    /// (`download_swap`).
    fn download_take_away(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
    ) -> EngineResult<Outcome> {
        let temp = layout::temp_for(op.id);
        let (Some(l), Some(target)) = (rec.local.clone(), self.path(op.node)?) else {
            return fail(Fail::replan());
        };
        // The swap is durable already: it was flushed before it was
        // recorded `Swapped`, and nothing reaches this step before that.
        if let Err(e) = remove_temp_durably(self.outside(env)?, &temp) {
            return fail(Fail::fs(&e));
        }
        match self.download_done_writes(env, op, rec, &l, &target)? {
            Ok(w) => Ok(Outcome::Done(w)),
            Err(e) => fail(Fail::fs(&e)),
        }
    }

    fn op_mkdir_local(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(path) = self.target_path(op)? else {
            return fail(Fail::replan());
        };
        if !self.hearth_still_holds_it_there(&rec, op, Some(Kind::Folder), true)? {
            return fail(Fail::replan());
        }
        if self.name_taken_locally(op)? {
            return fail(Fail::replan().rescan(op.target_parent));
        }
        // Durable in its parent before it is recorded (E33).
        match mkdir_durably(self.outside(env)?, &path) {
            Ok(()) => {}
            Err(FsError::Exists) => return fail(Fail::replan().rescan(op.target_parent)),
            // The folder it goes into is not where the tree has it (the
            // person removed it, or put a file in its place, with no
            // word from the watcher): that folder is read before this
            // one is planned again, and its read finds what stands there
            // (a folder gone is looked for in its own folder). Planned
            // again from the same pictures, the same making was tried
            // and refused at every step, without end and with nothing
            // else done (E96, the simulator's seed 133184; I7), as an
            // upload's read was before E57.
            Err(e) if not_there(&e) => {
                return fail(Fail::replan().rescan(op.target_parent));
            }
            Err(e) => return fail(Fail::fs(&e)),
        }
        let Some(name) = path.file_name().cloned() else {
            return fail(Fail::replan());
        };
        self.make_durable()?;
        let l = match self.fresh_local(
            env,
            op.node,
            op.target_parent,
            &name,
            &path,
            Kind::Folder,
            None,
        ) {
            Ok(l) => l,
            Err(e) => return fail(Fail::fs(&e)),
        };
        let s = Self::base_from(&l, None);
        let mut b = vec![Write::PutLocal(l)];
        if let Some(r) = &rec.remote {
            b.push(Write::PutSynced(s));
            // What Hearth holds in the folder is planned again now that the
            // folder is on the disk (E46): a child the planner left out
            // while the folder bore an ignored name (R21), and that Hearth's
            // rename of the folder alone never told of, would otherwise
            // never come down. The others were waiting for the folder and
            // are woken anyway.
            for c in self.store.remote_children(&r.id)? {
                b.push(Write::MarkDirty(c));
            }
        }
        Ok(Outcome::Done(b))
    }

    // ----- uploads (3.6, contract 9.1, 9.2, 10) -----

    // The runtime entry is made in one branch of several that return early;
    // an `entry` call cannot express that.
    #[allow(clippy::map_entry)]
    // One match over the upload's journalled states in their order (R26: a
    // started session leaves only by success or `Aborting`).
    #[allow(clippy::too_many_lines)]
    fn op_upload(&mut self, env: &mut Env<'_>, mut op: OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        // The step's second half: its whole file was sent with the
        // group's, and the answer is handled as it is right after the
        // request, before anything else is looked at.
        if op.state == OpState::Planned
            && let Some((l, answer)) = self.answered_upload(op.id)
        {
            return self.whole_answered(env, &op, &rec, &l, answer);
        }
        // E84 (the lead's ruling): a creation possibly sent before (tried,
        // or kept by `start_recover` across a stop whose record of the
        // answer was lost) is settled from the feed first, whatever the
        // file is now: Hearth may hold it already, and then it is this
        // device's own file, adopted with no transfer (3.5's creation row,
        // the state of a lost database), never created again to be
        // refused 409 `exists`.
        // A block upload's cut runs over many steps before anything is sent
        // (`blocks`): once the creation was settled at its first step,
        // nothing went out since, so it is not settled again at each piece
        // (each would wait for a feed round of its own, and back off: the
        // big stage's large files after a kill). A start loses the cut, so
        // a restart still settles first.
        let mid_cut = self
            .runtime
            .get(&op.id)
            .is_some_and(|rt| rt.blocks.is_some());
        if op.kind == OpKind::UploadNew
            && op.state == OpState::Planned
            && op.attempt > 0
            && !mid_cut
        {
            if let Some(settled) = self.settle_creation_before_sending(&op, &rec, Kind::File)? {
                return Ok(settled);
            }
            // Nothing made, and the file changed, moved or went since the
            // plan: planned again from what and where it is now, as a
            // folder is (sent at the name it left, a renamed file was
            // created a third time: the eleventh review, N5).
            if !creation_as_planned(&op, &rec) {
                return fail(Fail::replan());
            }
        }
        // Moved or renamed since the plan, before the creation was asked
        // for (no finish sent): it is planned again from the file's place
        // now (a read found it moved: `creations_moved`), a session
        // already started aborted first (R26, by `fail_op`). Read from
        // its new place and made at the old one, a file the person moved
        // into a folder held out of sync during its upload was put on
        // Hearth where the device no longer had it (the simulator's seed
        // 23466).
        if op.kind == OpKind::UploadNew
            && matches!(op.state, OpState::Planned | OpState::Transferring)
            && self.creations_moved.remove(&op.node)
        {
            return fail(Fail::replan());
        }
        // 3.5's creation row, heard before the creation is sent (the
        // simulator's seed 23187, after a restore). Only for the file as
        // planned: adopted with content saved since, the base would hold
        // the planned content and the save go up as an edit over it, the
        // end of an adoption made before the save; the term keeps the
        // pairing to the plan, which reads the file as it is (the
        // review's mutant `adopt-unplanned` changes no end). Since the plan, the
        // feed brought Hearth's file of the same name and content, which
        // no node of the device holds. The two are one node, with no
        // transfer; sent, the creation was refused 409 `exists` and its
        // bytes went for nothing (I11). Only the file as it was planned,
        // at its planned place: one changed or moved since is planned
        // again below, and the plan pairs it (`Planner::pair`).
        if op.kind == OpKind::UploadNew
            && op.state == OpState::Planned
            && creation_as_planned(&op, &rec)
            && let Some(writes) =
                self.own_creation_found(&op, &rec, rec.local.as_ref(), Kind::File)?
        {
            return Ok(Outcome::Done(writes));
        }
        let as_planned = rec
            .local
            .clone()
            .filter(|l| l.hash.is_some() && l.hash == op.expect_hash);
        let Some(l) = as_planned else {
            // The file changed or went since this was planned. If the
            // write may already have reached Hearth (its answer was lost,
            // or the process stopped), what Hearth then holds is this
            // device's own content, not somebody else's: settle that
            // first. Otherwise a newer edit would be taken for one of two
            // unrelated versions and end as a conflict copy, and a file
            // the person removed meanwhile would come back as somebody
            // else's new file.
            if op.state == OpState::Planned && op.attempt > 0 {
                return self.settle_own_upload(&op, &rec, rec.local.as_ref());
            }
            // A finish was sent: the session's status (a read, never a
            // second finish) says whether the file was made. Made: it is
            // the device's own (8.5). Still joining or open: the session
            // is aborted before the node is planned again (R26, through
            // `fail_op`).
            // Not for a new file let go of (`let_go_of`): what Hearth made
            // of it is nobody's here, and its entry counted as an answer
            // that cannot be true (E146).
            if op.state == OpState::Finishing
                && (op.kind == OpKind::Upload || op.target_name.is_some())
                && let Some(expect) = op.expect_hash
            {
                let session = self.session_id(&op)?;
                // A block session has its own status (21.7).
                let blocks = self.store.transfer(op.id)?.is_some_and(|t| t.blocks);
                let status = if blocks {
                    self.outside(env)?
                        .remote
                        .blocks_status(&session)
                        .map(|s| s.state)
                } else {
                    self.outside(env)?
                        .remote
                        .upload_status(&session)
                        .map(|s| s.state)
                };
                match status {
                    Ok(st) => {
                        if let UploadState::Finished(entry) = st {
                            return self.upload_answered_again(
                                env,
                                &op,
                                &rec,
                                rec.local.as_ref(),
                                &entry,
                                expect,
                            );
                        }
                    }
                    Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {}
                    Err(e) => return fail(Fail::remote(&e)),
                }
            }
            return fail(Fail::replan());
        };
        let Some(expect) = op.expect_hash else {
            return fail(Fail::replan());
        };
        let Some(path) = self.path(op.node)? else {
            return fail(Fail::replan());
        };
        if op.state == OpState::Planned
            && !self.quota_full.is_empty()
            && let Some(m) = self.mount_of(&rec)?
            && self.quota_full.contains(&m.owner)
        {
            // R35: Hearth said this owner's quota is used up. Uploads that
            // count against it wait, listed, without being sent.
            return fail(Fail::new(Failure::WaitForChange(
                ProblemKind::Quota,
                format!(
                    "waiting for space: the quota of {} is used up",
                    m.owner_name
                ),
            )));
        }
        // A look at the name before anything of the file is sent: an
        // upload reads the file by its path and knows it by its content,
        // so a file renamed since the plan to another spelling of its
        // name, one that the device ignores, was still read and sent to
        // Hearth under the name it had left (the review of the looks,
        // finding 2).
        if op.state == OpState::Planned {
            match self.renamed_out_of_its_picture(env, &l)? {
                Ok(false) => {}
                Ok(true) => return fail(Fail::replan().rescan(l.parent)),
                Err(e) => return fail(Fail::fs(&e)),
            }
        }
        let body_max = self
            .hello
            .as_ref()
            .map_or(self.cfg.small_file_max, |h| h.limits.body_max);
        // A file refused for a lock is asked for before it is sent: Hearth
        // refuses the start of a session for the lock too, and the tries
        // (`lock_retry_s`) of a document open all day send no content.
        let most = if l.size > SENT_AT_A_LOCK
            && self
                .store
                .problem(&Subject::Node(op.node))?
                .is_some_and(|p| p.kind == ProblemKind::Locked)
        {
            SENT_AT_A_LOCK
        } else {
            self.cfg.small_file_max
        };
        let small = l.size <= most.min(body_max);
        if small && op.state == OpState::Planned {
            return self.upload_small(env, &op, &rec, &l, &path, expect);
        }
        let session = self.session_id(&op)?;
        // Block transfer (contract 21, `blocks`): a file within its limits
        // goes by blocks unless this run gave them up; a session started
        // by blocks goes on by blocks (its transfer row says so).
        let by_blocks = match op.state {
            OpState::Planned => self.blocks_limits_for(l.size).is_some() && !self.goes_whole(&op),
            OpState::Transferring | OpState::Finishing => {
                self.store.transfer(op.id)?.is_some_and(|t| t.blocks)
            }
            _ => false,
        };
        if by_blocks {
            let limits = self.blocks_limits_for(l.size);
            return self.blocks_upload(env, op, &rec, &l, &path, expect, &session, limits);
        }
        match op.state {
            OpState::Planned => {
                let chunk = self.chunk_size(l.size);
                let Some(target) = self.upload_target(&op, &rec)? else {
                    return fail(Fail::replan());
                };
                let start = UploadStart {
                    id: session.clone(),
                    target,
                    size: l.size,
                    hash: expect,
                    chunk_size: chunk,
                    mtime_us: l.mtime_ns.div_euclid(1000),
                    exec: l.exec,
                };
                let Some(epochs) = self.write_epochs(&op)? else {
                    return fail(Fail::replan());
                };
                match self.outside(env)?.remote.upload_start(&start, &epochs) {
                    Ok(s) => {
                        self.runtime.insert(
                            op.id,
                            OpRuntime {
                                placed: None,
                                received: None,
                                hasher: Some(crate::ids::ContentHasher::new()),
                                next_chunk: 1,
                                stored: s.chunks.into_iter().collect(),
                                blocks: None,
                                whole: false,
                                landing: None,
                            },
                        );
                        op.state = OpState::Transferring;
                        let t = TransferRow {
                            op: op.id,
                            temp: None,
                            upload_id: Some(session),
                            total: l.size,
                            chunk_size: chunk,
                            done: 0,
                            expect_etag: rec.remote.as_ref().and_then(|r| r.etag.clone()),
                            new_file_id: None,
                            aside: None,
                            blocks: false,
                        };
                        Ok(Outcome::Continue(vec![
                            Write::PutOp(op),
                            Write::PutTransfer(t),
                        ]))
                    }
                    Err(e) => self.upload_refused(env, &op, &rec, &e, expect),
                }
            }
            OpState::Transferring => {
                let Some(mut t) = self.store.transfer(op.id)? else {
                    op.state = OpState::Planned;
                    return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                };
                if !self.runtime.contains_key(&op.id) {
                    // After a restart Hearth's status is trusted over the
                    // row (3.6).
                    match self.outside(env)?.remote.upload_status(&session) {
                        Ok(s) => match s.state {
                            UploadState::Finished(entry) => {
                                return self.upload_answered_again(
                                    env,
                                    &op,
                                    &rec,
                                    Some(&l),
                                    &entry,
                                    expect,
                                );
                            }
                            UploadState::Finishing => {
                                op.state = OpState::Finishing;
                                return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                            }
                            UploadState::Open => {
                                self.runtime.insert(
                                    op.id,
                                    OpRuntime {
                                        placed: None,
                                        received: None,
                                        hasher: Some(crate::ids::ContentHasher::new()),
                                        next_chunk: 1,
                                        stored: s.chunks.into_iter().collect(),
                                        blocks: None,
                                        whole: false,
                                        landing: None,
                                    },
                                );
                            }
                        },
                        Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {
                            op.state = OpState::Planned;
                            return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                        }
                        Err(e) => return fail(Fail::remote(&e)),
                    }
                }
                let chunks = t.total.div_ceil(t.chunk_size.max(1));
                let Some(rt) = self.runtime.get(&op.id).cloned() else {
                    return fail(Fail::replan());
                };
                if rt.next_chunk <= chunks {
                    let k = rt.next_chunk;
                    let off = (k - 1) * t.chunk_size;
                    let len = t.chunk_size.min(t.total - off);
                    // The step's second half: this chunk was sent with
                    // the group's, and comes back with Hearth's answer.
                    let held = self
                        .answered_chunk(op.id)
                        .filter(|(c, _)| !c.blocks && c.session == session && c.index == k);
                    let (bytes, sent) = if let Some((c, answer)) = held {
                        (c.body, answer)
                    } else {
                        let bytes = match self.outside(env)?.fs.read(&path, off, len) {
                            Ok(b) => b,
                            // Not where the tree says (moved or removed
                            // with no word from the watcher): its folder
                            // is read before the node is planned again
                            // (E57). A read the disk refuses is listed
                            // and waits (`not_there`).
                            Err(e) if not_there(&e) => {
                                return fail(Fail::fs(&e).rescan(l.parent));
                            }
                            Err(e) => return fail(Fail::fs(&e)),
                        };
                        if bytes.len() as u64 != len {
                            // The file shrank under the upload (10.4):
                            // the session is aborted before the node is
                            // planned again (`fail_op`).
                            let mut f = Fail::replan();
                            f.rehash = true;
                            return fail(f);
                        }
                        if rt.stored.contains(&k) {
                            (bytes, Ok(()))
                        } else {
                            let chunk = ChunkSend {
                                session: session.clone(),
                                index: k,
                                hash: Hash::of(&bytes),
                                body: bytes,
                                blocks: false,
                            };
                            match self.grouped(env, &op, Ask::Chunk(chunk))? {
                                None => return Ok(Outcome::Parked),
                                Some(Answer::Chunk(c, answer)) => (c.body, answer),
                                Some(_) => return fail(Fail::replan()),
                            }
                        }
                    };
                    if let Err(e) = sent {
                        if e.code() == Some(&ErrorCode::UploadGone) {
                            self.runtime.remove(&op.id);
                            op.state = OpState::Planned;
                            return Ok(Outcome::Continue(vec![Write::PutOp(op)]));
                        }
                        if e.code() == Some(&ErrorCode::HashMismatch) {
                            // The chunk arrived altered: the whole file is
                            // sent again in a new session (E13).
                            return self.hash_mismatch(
                                env,
                                &op,
                                Transferred::Upload(expect),
                                "Hearth received a chunk with other bytes than were sent",
                            );
                        }
                        return fail(Fail::remote(&e));
                    }
                    if let Some(rt) = self.runtime.get_mut(&op.id) {
                        if let Some(h) = rt.hasher.as_mut() {
                            h.update(&bytes);
                        }
                        rt.next_chunk = k + 1;
                    }
                    t.done = k;
                    return Ok(Outcome::Continue(vec![Write::PutTransfer(t)]));
                }
                // Every chunk read: the second observation of the content
                // (10.4). A file that changed under the upload is not
                // finished.
                let whole = rt.hasher.map(crate::ids::ContentHasher::finish);
                if whole != Some(expect) {
                    self.runtime.remove(&op.id);
                    let mut f = Fail::replan();
                    f.rehash = true;
                    return fail(f);
                }
                op.state = OpState::Finishing;
                self.commit(vec![Write::PutOp(op.clone())])?;
                self.upload_finish(env, op, &rec, &l, &session, expect, false)
            }
            OpState::Finishing => self.upload_finish(env, op, &rec, &l, &session, expect, true),
            _ => fail(Fail::replan()),
        }
    }

    /// A write that may have reached Hearth without this device hearing
    /// of it (its answer was lost, or the process stopped), and the item
    /// on the device changed or went since. The feed says what happened
    /// (the device's own writes come back through it like anyone's): this
    /// waits until a feed round that began after the first ask has been
    /// read to `more: false`, so the write's echo, if there is one, is in
    /// the remote picture. Then contract 8.5 decides: an entry of the
    /// kind made, at the place sent, with exactly the hash sent, is this
    /// device's own write ("done, adopt the id"). It becomes the base,
    /// which both the device's item and Hearth's entry had (R27), and the
    /// person's change made since (an edit, a rename, a delete) is then
    /// planned against it like any other. Anything else: the node goes
    /// back to the planner as it is, and nothing was made.
    fn settle_own_upload(
        &mut self,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
    ) -> EngineResult<Outcome> {
        if !self.feed_read_since_asked(op, rec)? {
            return fail(Fail::new(Failure::Retry { after_s: None }));
        }
        self.own_write_settled(op, rec, l)
    }

    /// Contract 8.5's decision, once the feed has been read past the write
    /// (`feed_read_since_asked`): Hearth's entry holds exactly what this
    /// operation sent, so it is this device's own write and becomes the
    /// base (`Outcome::Done`); anything else, nothing was made (a failure
    /// that plans the node again).
    fn own_write_settled(
        &mut self,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
    ) -> EngineResult<Outcome> {
        match op.kind {
            OpKind::Upload => {
                let (Some(expect), Some(r), Some(s)) = (op.expect_hash, &rec.remote, &rec.synced)
                else {
                    return fail(Fail::replan());
                };
                if r.hash != Some(expect)
                    || r.etag == s.remote_etag
                    || !self.may_be_taken(op, l, r)?
                {
                    return fail(Fail::replan());
                }
                let mut base = s.clone();
                base.hash = Some(expect);
                base.size = r.size;
                base.remote_etag.clone_from(&r.etag);
                Ok(Outcome::Done(vec![Write::PutSynced(base)]))
            }
            OpKind::UploadNew => self.adopt_own_creation(op, rec, l, Kind::File),
            OpKind::MkdirRemote => self.adopt_own_creation(op, rec, l, Kind::Folder),
            // At the place sent: the device's own move, and the base goes
            // there.
            OpKind::MoveRemote => {
                let (Some(parent), Some(name), Some(r)) = (
                    self.remote_id(op.target_parent)?,
                    &op.target_name,
                    &rec.remote,
                ) else {
                    return fail(Fail::replan());
                };
                if r.parent.as_ref() != Some(&parent) || r.name != to_nfc(name) {
                    return fail(Fail::replan());
                }
                Ok(Outcome::Done(Self::own_move_base(
                    op,
                    rec,
                    name,
                    r.etag.clone(),
                )))
            }
            // Gone from Hearth, and the device has an item of that name
            // again: the removal was the device's own, and what stands
            // there now is new. Its base goes, with those below it that
            // left with it; kept, the removal was taken for somebody
            // else's and the person's new folder went too (E119).
            OpKind::DeleteRemote | OpKind::DeleteRemoteFolder if rec.remote.is_none() => {
                let mut b = Vec::new();
                let mut stack = vec![op.node];
                let mut order = Vec::new();
                while let Some(n) = stack.pop() {
                    if self.store.node(n)?.is_none_or(|x| x.remote.is_some()) {
                        continue;
                    }
                    order.push(n);
                    stack.extend(self.store.synced_children(n)?);
                }
                for n in order.iter().rev() {
                    b.push(Write::DelSynced(*n));
                    b.push(Write::MarkDirty(*n));
                }
                Ok(Outcome::Done(b))
            }
            _ => fail(Fail::replan()),
        }
    }

    /// Whether the feed of the node's mount has been read to its end in a
    /// round that began after this operation first asked (8.5: the echo
    /// of a write is in the remote picture by then). When not, the mount
    /// is woken and the caller tries again. A move into another mount this
    /// device follows is told by both feeds: the one says it left, the
    /// other where it is.
    fn feed_read_since_asked(&mut self, op: &OpRow, rec: &NodeRecord) -> EngineResult<bool> {
        let Some(m) = self.mount_of(rec)? else {
            return Ok(false);
        };
        let asked_at = *self.awaiting_echo.entry(op.id).or_insert(self.ids.round);
        let mut to_read = vec![m];
        if op.kind == OpKind::MoveRemote
            && let Some(parent) = op.target_parent
            && let Some(prec) = self.rec(parent)?
            && let Some(t) = self.mount_of(&prec)?
            && t.id != to_read[0].id
            && t.selected
            && t.cursor.is_some()
        {
            to_read.push(t);
        }
        let mut all = true;
        for m in to_read {
            if !(m.caught_up && m.listing.is_none() && m.caught_up_round > asked_at) {
                self.wake.insert(m.id);
                all = false;
            }
        }
        if !all {
            return Ok(false);
        }
        self.awaiting_echo.remove(&op.id);
        self.settled_ops.insert(op.id);
        Ok(true)
    }

    /// The creation's echo, found after `feed_read_since_asked`: a node
    /// with nothing but Hearth's picture of an entry of the kind made,
    /// named as sent, in the folder sent to (and, for a file, with the
    /// hash sent). It joins the creating node, and the base is the place
    /// and content sent. The base's local identity is the device item's
    /// if it is still there (a rename keeps it), else `NOT_ON_DISK`.
    /// Nothing made: the node is planned again.
    fn adopt_own_creation(
        &mut self,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
        kind: Kind,
    ) -> EngineResult<Outcome> {
        match self.own_creation_found(op, rec, l, kind)? {
            Some(writes) => Ok(Outcome::Done(writes)),
            None => fail(Fail::replan()),
        }
    }

    /// The writes that adopt a creation's echo (`adopt_own_creation`),
    /// or none when Hearth holds nothing this operation made.
    fn own_creation_found(
        &self,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
        kind: Kind,
    ) -> EngineResult<Option<Vec<Write>>> {
        let (Some(parent), Some(name)) =
            (self.remote_id(op.target_parent)?, op.target_name.clone())
        else {
            return Ok(None);
        };
        if rec.remote.is_some() {
            return Ok(None);
        }
        let name = to_nfc(&name);
        let expect = match kind {
            Kind::File => match op.expect_hash {
                Some(h) => Some(h),
                None => return Ok(None),
            },
            Kind::Folder => None,
        };
        // Asked by name: every new file asks this before it is sent, and
        // reading the whole folder for each made many new files in a large
        // folder cost the one times the other (E151).
        for c in self.store.remote_children_named(&parent, &name)? {
            let Some(crec) = self.store.node(c)? else {
                continue;
            };
            let Some(r) = &crec.remote else { continue };
            let own = c != op.node
                && r.kind == kind
                && r.hash == expect
                && crec.local.is_none()
                && crec.synced.is_none()
                && !self.in_flight(c)?
                && self.may_be_taken(op, l, r)?;
            if !own {
                continue;
            }
            let mut row = r.clone();
            row.node = op.node;
            let base = SyncedRow::of_hearth(
                op.node,
                op.target_parent,
                name,
                crate::tree::HearthHolds {
                    kind,
                    size: r.size,
                    hash: expect,
                    etag: r.etag.clone(),
                    exec: r.exec,
                },
                l,
            );
            return Ok(Some(vec![
                Write::DelRemote(c),
                Write::DelNode(c),
                Write::PutRemote(row),
                Write::PutSynced(base),
            ]));
        }
        Ok(None)
    }

    /// E84 and the tenth review's F3: a creation tried before is settled
    /// from the feed before it is sent again (`feed_read_since_asked`,
    /// then `own_creation_found`). Found: adopted, nothing sent. Not
    /// found: the try did not make it, and the same operation is sent
    /// again with its count of tries, so its backoff keeps growing (`None`
    /// here: the caller goes on to send). Planned again as a new
    /// operation instead, every try started the backoff from its first
    /// step: 1,439 creates in an hour of 503s where an edit sends 23.
    fn settle_creation_before_sending(
        &mut self,
        op: &OpRow,
        rec: &NodeRecord,
        kind: Kind,
    ) -> EngineResult<Option<Outcome>> {
        if !self.feed_read_since_asked(op, rec)? {
            return fail(Fail::new(Failure::Retry { after_s: None })).map(Some);
        }
        Ok(self
            .own_creation_found(op, rec, rec.local.as_ref(), kind)?
            .map(Outcome::Done))
    }

    /// A file up to the one-request size: read, hashed again, sent with its
    /// hash and condition (9.1, 9.2).
    fn upload_small(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        path: &LocalPath,
        expect: Hash,
    ) -> EngineResult<Outcome> {
        let mut body = Vec::with_capacity(usize::try_from(l.size).unwrap_or(0));
        let mut off = 0;
        while off < l.size {
            let piece =
                match self
                    .outside(env)?
                    .fs
                    .read(path, off, self.cfg.range_size.min(l.size - off))
                {
                    Ok(p) => p,
                    // Not where the tree says (moved or removed with no
                    // word from the watcher): its folder is read before
                    // the node is planned again, or the same upload was
                    // planned and dropped for ever with nothing changing
                    // (E57, I7). A read the disk refuses is listed and
                    // waits (`not_there`).
                    Err(e) if not_there(&e) => return fail(Fail::fs(&e).rescan(l.parent)),
                    Err(e) => return fail(Fail::fs(&e)),
                };
            if piece.is_empty() {
                break;
            }
            off += piece.len() as u64;
            body.extend_from_slice(&piece);
        }
        // The second observation (3.6): the bytes sent are the bytes
        // hashed at rest, or nothing is sent.
        if Hash::of(&body) != expect {
            let mut f = Fail::replan();
            f.rehash = true;
            return fail(f);
        }
        let mtime_us = l.mtime_ns.div_euclid(1000);
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        let target = if op.kind == OpKind::UploadNew {
            let (Some(parent), Some(name)) =
                (self.remote_id(op.target_parent)?, op.target_name.clone())
            else {
                return fail(Fail::replan());
            };
            // A copy refused for its source falls back to the upload:
            // the hash check is a hint, true when it was made (12).
            // Any other refusal (the name taken, the folder, the
            // rights, a stop, 412 `epoch`) is about this file's place
            // or the plan, and an upload would meet it too: it is
            // answered as the upload's own (E43: a 409 `exists` is
            // settled from the entry it carries, 8.5, never sent again
            // as a create).
            self.make_durable()?;
            match self.try_copy(env, rec, &parent, &name, l, &epochs) {
                Some(Ok(entry)) => {
                    return self.upload_answered(op, rec, Some(l), &entry, expect);
                }
                Some(Err(e)) if !copy_refused_for_its_source(&e) => {
                    return self.upload_refused(env, op, rec, &e, expect);
                }
                Some(Err(_)) | None => UploadTarget::Create { parent, name },
            }
        } else {
            let (Some(r), Some(condition)) = (&rec.remote, file_condition(op.condition.as_ref()))
            else {
                return fail(Fail::replan());
            };
            UploadTarget::Replace {
                file: r.id.clone(),
                condition,
            }
        };
        // The request itself is made with the other whole files of the
        // step, in a batch where Hearth offers them (`group`).
        let file = WholeUpload {
            target,
            body,
            hash: expect,
            mtime_us,
            exec: l.exec,
        };
        let ask = Ask::Upload(Box::new(WholeAsk {
            epochs,
            file,
            local: l.clone(),
        }));
        match self.grouped(env, op, ask)? {
            None => Ok(Outcome::Parked),
            Some(Answer::Upload(answered)) => {
                let (l, answer) = *answered;
                self.whole_answered(env, op, rec, &l, answer)
            }
            Some(_) => fail(Fail::replan()),
        }
    }

    /// Hearth's answer to a whole file sent (9.1, 9.2), handled as right
    /// after the request: `l` is the local picture the bytes were read
    /// from.
    fn whole_answered(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        answer: RemoteResult<Entry>,
    ) -> EngineResult<Outcome> {
        let Some(expect) = op.expect_hash else {
            return fail(Fail::replan());
        };
        match answer {
            Ok(entry) => self.upload_answered(op, rec, Some(l), &entry, expect),
            Err(e) => self.upload_refused(env, op, rec, &e, expect),
        }
    }

    /// A new file whose bytes the mount already holds becomes a server-side
    /// copy (3.4, contract 12 and 9.6). None when no copy was tried.
    fn try_copy(
        &mut self,
        env: &mut Env<'_>,
        rec: &NodeRecord,
        parent: &RemoteId,
        name: &str,
        l: &LocalRow,
        epochs: &Epochs,
    ) -> Option<Result<Entry, RemoteError>> {
        let can = self
            .hello
            .as_ref()
            .is_some_and(|h| h.has("hashes") && h.has("copy"));
        let hash = l
            .hash
            .filter(|_| can && l.size >= self.cfg.copy_check_min)?;
        // The check is a hint (12): without its answer the file is uploaded.
        let Ok(have) = env.remote.hashes_have(&rec.mount, &[hash]) else {
            return None;
        };
        let src = have.into_iter().find(|h| h.hash == hash)?;
        Some(env.remote.copy(&src.id, parent, name, hash, epochs))
    }

    /// The answer to a finish, or to a repeated one (10.5).
    // The upload's rows, already read by the caller, and its session.
    #[allow(clippy::too_many_arguments)]
    fn upload_finish(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        session: &str,
        expect: Hash,
        again: bool,
    ) -> EngineResult<Outcome> {
        let Some(epochs) = self.write_epochs(&op)? else {
            return fail(Fail::replan());
        };
        match self.outside(env)?.remote.upload_finish(session, &epochs) {
            // Asked again, a finish that had succeeded gets its first answer
            // once more (8.5), however long ago that was.
            Ok(FinishAnswer::Done(entry)) if again => {
                self.upload_answered_again(env, &op, rec, Some(l), &entry, expect)
            }
            Ok(FinishAnswer::Done(entry)) => {
                self.upload_answered(&op, rec, Some(l), &entry, expect)
            }
            Ok(FinishAnswer::Finishing(after)) => {
                op.state = OpState::Finishing;
                let wait = i64::try_from(after.max(1)).unwrap_or(60);
                op.next_try_ns = Some(
                    self.timeline
                        .now(env.clock)
                        .saturating_add(wait * 1_000_000_000),
                );
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            }
            Err(e) if e.code() == Some(&ErrorCode::UploadIncomplete) => {
                self.runtime.remove(&op.id);
                op.state = OpState::Transferring;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            }
            Err(e) if e.code() == Some(&ErrorCode::UploadGone) => {
                // Finished more than a session's life ago, or never: for a
                // replace, the file says (3.10); otherwise start again and
                // let 8.5 tell.
                if let Some(r) = &rec.remote
                    && let Ok(info) = self.outside(env)?.remote.entry(&r.id)
                    && info.entry.hash == Some(expect)
                    && info.entry.kind == Kind::File
                {
                    return self.upload_done(&op, rec, Some(l), &info.entry, Some(&info), expect);
                }
                self.runtime.remove(&op.id);
                op.state = OpState::Planned;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            }
            // Refused (10.5's table): the session stays open on Hearth.
            // When the operation is given up for it, `fail_op` aborts the
            // session before the node is planned again (R26).
            Err(e) => self.upload_refused(env, &op, rec, &e, expect),
        }
    }

    /// A refusal of an upload: 8.5 first (a repeat of a write that had
    /// succeeded), then the ordinary classes.
    fn upload_refused(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        e: &RemoteError,
        expect: Hash,
    ) -> EngineResult<Outcome> {
        match e.code() {
            Some(ErrorCode::Exists | ErrorCode::Precondition) => {
                if let Some(entry) = e.entry()
                    && entry.hash == Some(expect)
                    && entry.kind == Kind::File
                {
                    // The repeat of a write that had succeeded (8.5),
                    // whatever the file on the device has become since.
                    return self.upload_done(op, rec, rec.local.as_ref(), entry, None, expect);
                }
                fail(Fail::remote(e))
            }
            Some(ErrorCode::HashMismatch) => {
                // What reached Hearth does not hash to what was read from
                // disk: bytes altered on the way. Sent again from the start.
                let why = match e {
                    RemoteError::Api(api) => {
                        format!("Hearth received other bytes: {}", api.message)
                    }
                    _ => "Hearth received other bytes than were sent".into(),
                };
                self.hash_mismatch(env, op, Transferred::Upload(expect), &why)
            }
            _ => fail(Fail::remote(e)),
        }
    }

    /// The answer to an upload that Hearth did (200 or 201). For a new
    /// file it is a creation's answer, which is held to rule 9 first.
    fn upload_answered(
        &mut self,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
        entry: &Entry,
        expect: Hash,
    ) -> EngineResult<Outcome> {
        let impossible = match op.kind {
            OpKind::UploadNew => self.creation_cannot_be_true(rec, entry, Kind::File, false)?,
            _ => Self::answer_changed_kind(rec, entry),
        };
        match impossible {
            Some(out) => Ok(out),
            None => self.upload_done(op, rec, l, entry, None, expect),
        }
    }

    /// The first answer once more to an upload that was done (10.5, 8.5),
    /// or its session's status: the entry as it was when it was made. What
    /// it names may have been renamed, changed or removed since, and the
    /// feed may have brought that already, to a node of its own. So the
    /// entry is read as it is now: that is Hearth's picture, and what was
    /// sent, at the place it was sent to, is the base. The plan then meets
    /// what was done to it elsewhere as done to any synced file. Held to the
    /// old answer, the feed's news counted as an answer that cannot be true,
    /// and every base of the mount went (E150).
    ///
    /// Nothing is ever taken off the disk for what is found here. Where the
    /// entry cannot be this file's any more, the file stays and is planned
    /// again without a base, as a new one: the entry is not found (it may
    /// have been this device's person who removed it, by its other name), is
    /// in another mount than it was sent to, or in a folder not held there,
    /// reads older than it was, or is on this disk already, or on its way, as an item of its own. Renamed
    /// elsewhere, the file then stands under both names. Whether the other
    /// one still holds the content could only be asked before the removal,
    /// and a person can delete one too many but not bring back a lost one.
    fn upload_answered_again(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
        first: &Entry,
        expect: Hash,
    ) -> EngineResult<Outcome> {
        if first.kind != Kind::File {
            return Ok(Outcome::Impossible(None));
        }
        let mut again = Fail::replan();
        again.sent_again = true;
        // The entry may be another node's by now: nothing pending goes after
        // its read.
        let asked = self.outside_for_another(env)?.remote.entry(&first.id);
        let now = match asked {
            Ok(info) => info,
            Err(e) if e.code() == Some(&ErrorCode::NotFound) => return fail(again),
            Err(e) => {
                let mut f = Fail::remote(&e);
                f.asked = false;
                f.refusal = false;
                return fail(f);
            }
        };
        let holder = match self.store.node_by_remote(&first.id)? {
            Some(n) => self.rec(n)?,
            None => None,
        };
        let held = holder.as_ref().and_then(|h| h.remote.as_ref());
        if now.entry.kind != Kind::File {
            return Ok(Outcome::Impossible(held.map(|r| r.mount.clone())));
        }
        // In another mount its number says nothing, and it is not joined.
        let made_in = self.mount_of_answer(rec, first)?;
        let older = now.entry.seq < first.seq
            || held.is_some_and(|r| {
                (r.mount == now.mount && now.entry.seq < r.seq)
                    || (op.kind == OpKind::UploadNew && r.mount == made_in && r.seq < first.seq)
            });
        if older || now.mount != made_in || !self.place_is_held(&now)? {
            return fail(again);
        }
        if let Some(h) = holder.filter(|h| h.node != rec.node)
            && (h.local.is_some() || h.synced.is_some() || self.in_flight(h.node)?)
        {
            return fail(again);
        }
        self.upload_done(op, rec, l, first, Some(&now), expect)
    }

    /// Rule 9 for a creation's answer (201): an entry id the engine
    /// already holds, in any mount, or an entry of another kind than the
    /// one made, shows a server whose past is not this device's. One
    /// exception, where the request may be the repeat of one that had
    /// succeeded (a circle's folder, 8.5): the id is then held, by a node
    /// with nothing but Hearth's picture, because the feed brought this
    /// very creation first; that is true, and the planner makes the two
    /// nodes one. It is this creation only when that picture is the entry
    /// the answer gives: of its kind, under its name in its folder, with
    /// its content. Any other entry held from the feed alone (one not yet
    /// downloaded, or ignored here) under that id is the answer that
    /// cannot be true (review note 24): taken for an echo, it would pair
    /// this file with an entry it never was.
    /// A finish asked again is judged by itself (`upload_answered_again`).
    fn creation_cannot_be_true(
        &self,
        rec: &NodeRecord,
        e: &Entry,
        made: Kind,
        may_be_repeat: bool,
    ) -> EngineResult<Option<Outcome>> {
        if e.kind != made {
            return Ok(Some(Outcome::Impossible(None)));
        }
        let Some(holder) = self.store.node_by_remote(&e.id)? else {
            return Ok(None);
        };
        if holder == rec.node {
            return Ok(None);
        }
        let Some(hrec) = self.store.node(holder)? else {
            return Ok(None);
        };
        let echo = may_be_repeat
            && hrec.local.is_none()
            && hrec.synced.is_none()
            && hrec.remote.as_ref().is_some_and(|r| {
                r.kind == e.kind && r.name == e.name && r.parent == e.parent && r.hash == e.hash
            });
        if echo {
            return Ok(None);
        }
        Ok(Some(Outcome::Impossible(hrec.remote.map(|r| r.mount))))
    }

    /// Rule 9 for any other answer: an entry whose `type` is not the one
    /// held for its id.
    fn answer_changed_kind(rec: &NodeRecord, e: &Entry) -> Option<Outcome> {
        rec.remote
            .as_ref()
            .filter(|r| r.id == e.id && r.kind != e.kind)
            .map(|_| Outcome::Impossible(None))
    }

    /// An upload is committed on Hearth: the remote picture and the base
    /// take its answer (8.3: authoritative).
    ///
    /// The base records as agreed only what Hearth confirmed: the content
    /// sent (its hash, the answer's size and etag) at the place it was
    /// sent to: the old base's place for a replace (a content step moves
    /// nothing), the planned target for a new file. Never the local row's
    /// present place: the person may have renamed or moved the file after
    /// the step was planned, and a base at the new place would make the
    /// next plan read Hearth's (older) place as a move made on Hearth and
    /// undo the person's rename. With the base at the sent place, the
    /// next plan sees the local move and sends it to Hearth.
    ///
    /// `made` is the entry the upload made, `now` the same entry as Hearth
    /// has it now.
    fn upload_done(
        &mut self,
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
        made: &Entry,
        now: Option<&EntryInfo>,
        expect: Hash,
    ) -> EngineResult<Outcome> {
        let Some(base) = Self::upload_base(op, rec, l, made, expect) else {
            return fail(Fail::replan());
        };
        let mut b = Vec::new();
        let taken = match now {
            Some(i) => {
                self.place_is_held(i)?
                    && self.remote_entry_writes(rec, &i.entry, &i.mount, &mut b)?
            }
            None => self.remote_answer_writes(rec, made, &mut b)?,
        };
        if !taken {
            return fail(Fail::replan());
        }
        b.push(Write::PutSynced(base));
        Ok(Outcome::Done(b))
    }

    /// The base an upload leaves (`upload_done`), or none when the plan no
    /// longer says where it was sent, or Hearth made it with other content.
    fn upload_base(
        op: &OpRow,
        rec: &NodeRecord,
        l: Option<&LocalRow>,
        made: &Entry,
        expect: Hash,
    ) -> Option<SyncedRow> {
        if made.hash != Some(expect) {
            return None;
        }
        // A new entry (also row B's upload again of an edit Hearth deleted,
        // whose old base is of the entry that went) is at the target sent.
        let (parent, name) = match (&rec.synced, op.kind) {
            (_, OpKind::UploadNew) => match &op.target_name {
                Some(n) if op.target_parent.is_some() => (op.target_parent, to_nfc(n)),
                _ => return None,
            },
            (Some(s), OpKind::Upload) => (s.parent, s.name.clone()),
            _ => return None,
        };
        // `l` is the local file the content was read from. Its metadata
        // tells the scan whether it changed since; a later edit has
        // another hash than the one sent, which the plan sees. A file the
        // person removed before the answer came has none.
        Some(SyncedRow::of_hearth(
            rec.node,
            parent,
            name,
            crate::tree::HearthHolds {
                kind: Kind::File,
                size: made.size.unwrap_or(0),
                hash: Some(expect),
                etag: made.etag.clone(),
                exec: made.exec,
            },
            l,
        ))
    }

    /// The session id: the store's session tag and the operation's id, so
    /// a retry after a crash, or the abort after a replaced root (R26),
    /// finds its own session (10.1). Within 10.1's 8 to 64 characters of
    /// `[A-Za-z0-9_-]`: `u`, 16 hex digits, `-`, a decimal `u64`.
    /// What an upload session writes: a new file in its planned folder
    /// under its planned name, or the node's entry on its condition. None
    /// when the plan no longer has what it needs (planned again).
    fn upload_target(&self, op: &OpRow, rec: &NodeRecord) -> EngineResult<Option<UploadTarget>> {
        if op.kind == OpKind::UploadNew {
            let (Some(parent), Some(name)) =
                (self.remote_id(op.target_parent)?, op.target_name.clone())
            else {
                return Ok(None);
            };
            Ok(Some(UploadTarget::Create { parent, name }))
        } else {
            let (Some(r), Some(condition)) = (&rec.remote, file_condition(op.condition.as_ref()))
            else {
                return Ok(None);
            };
            Ok(Some(UploadTarget::Replace {
                file: r.id.clone(),
                condition,
            }))
        }
    }

    fn session_id(&self, op: &OpRow) -> EngineResult<String> {
        // Written by the first start (`start_root`) before any operation
        // runs, and never removed: a store without it is not ours.
        let Some(tag) = self.store.meta(crate::store::MetaKey::SessionTag)? else {
            return Err(crate::store::StoreError::Corrupt(
                "no upload session tag in the state database".into(),
            )
            .into());
        };
        Ok(format!("u{tag}-{}", op.id.0))
    }

    /// The chunk size: the setting, within Hearth's limits, grown to keep
    /// within its chunk count (3.6).
    fn chunk_size(&self, size: u64) -> u64 {
        let (min, max, count) = self.hello.as_ref().map_or((1, u64::MAX, u64::MAX), |h| {
            (h.limits.chunk_min, h.limits.chunk_max, h.limits.chunks_max)
        });
        let mut c = self.cfg.chunk_size.clamp(min.max(1), max.max(1));
        while size.div_ceil(c) > count && c < max {
            c = (c * 2).min(max);
        }
        c
    }

    fn op_mkdir_remote(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let (Some(parent), Some(name)) =
            (self.remote_id(op.target_parent)?, op.target_name.clone())
        else {
            return fail(Fail::replan());
        };
        // Tried before (a lost answer, or a stop: `start_recover` keeps the
        // operation): the folder may exist on Hearth already. What Hearth
        // made is settled first (8.5), wherever the folder is now on the
        // device: moved or removed since, so it is never taken for
        // somebody else's new folder and made again on the device; still
        // there, so it is one folder, never made again (E84).
        if op.attempt > 0 {
            if let Some(settled) = self.settle_creation_before_sending(op, &rec, Kind::Folder)? {
                return Ok(settled);
            }
            // Nothing made, and the folder moved or went since the plan:
            // planned again from where it is now, never made at the place
            // it left.
            let at_target = rec.local.as_ref().is_some_and(|l| {
                l.parent == op.target_parent
                    && l.name.as_str().map(to_nfc).as_deref() == Some(&*to_nfc(&name))
            });
            if !at_target {
                return fail(Fail::replan());
            }
        }
        let Some(l) = rec.local.clone() else {
            return fail(Fail::replan());
        };
        // 3.5's creation row, heard before the making is sent (the
        // folder twin of seed 23187): since the plan, the feed brought
        // Hearth's folder of the same name, which no node of the device
        // holds. The two are one folder, made by nobody; sent, the making
        // was refused 409 `exists` and the folder planned again. Only for
        // the folder at its planned place: one moved since is planned
        // again (below, at its next try, or by the plan). A move the
        // pictures show is planned again before this step runs (the plan
        // pass comes first), so no scene reaches the term with the folder
        // elsewhere (the review's mutant `folder-adopt-anywhere`
        // survives); adopted there, the person's move would carry the
        // folder Hearth holds at the planned name with it.
        let at_target = l.parent == op.target_parent
            && l.name.as_str().map(to_nfc).as_deref() == Some(&*to_nfc(&name));
        // Carried into another mount since the plan, it is not made in the
        // one it left (E146). Moved within its mount it is made as planned,
        // and its move follows. Only one never synced: one with a base is
        // made again for the unsent edit in it, in its last synced folder
        // whatever mount it stands in now (`Planner::place_onto_hearth`),
        // and turned back here it was planned the same again without end.
        if !at_target
            && rec.synced.is_none()
            && let (Some(here), Some(planned)) = (l.parent, op.target_parent)
            && self.rec(here)?.map(|r| r.mount) != self.rec(planned)?.map(|r| r.mount)
        {
            return fail(Fail::replan());
        }
        // A folder the device has seen renamed since the plan to a name
        // Hearth refuses is never made under the old one: it is planned
        // again, and listed for its name (the simulator's seed 23595:
        // renamed to `.htaccess`, the making of `d11` went out, was refused
        // `e2ee_required`, and the folder was listed for that; the lead's
        // ruling: the name's refusal wins). Only for a refused name: a
        // folder made under a name other than its own on the device (a
        // held name's stand-in) is made as planned.
        if crate::names::remote_refusal(&l.name, self.name_limit()).is_some() {
            return fail(Fail::replan());
        }
        // At a later try the same adoption is made above, after the feed
        // was read since the try (`settle_creation_before_sending`); here
        // it would only come before that read (the review's mutant
        // `folder-adopt-any-attempt` changes no end).
        if op.attempt == 0
            && at_target
            && let Some(mut writes) = self.own_creation_found(op, &rec, Some(&l), Kind::Folder)?
        {
            // What is in Hearth's folder is planned against the device's.
            // (Each item below plans by its own news too, and a node that
            // waits for this folder is decided again at the next stall at
            // the latest: the mark spares that wait, the review's mutant
            // `folder-adopt-no-markdirty` changes no end.)
            writes.push(Write::MarkDirty(op.node));
            return Ok(Outcome::Done(writes));
        }
        // A look at the folder before it is made on Hearth: the pictures
        // may not show yet that the person moved it since the plan (a read
        // of its old folder not yet made). Made at the place it left, it
        // stood on Hearth where the device no longer had it, and one moved
        // into a folder held out of sync (`mount_place_taken`) stayed there
        // for good (the simulator's seed 23466, the folder's half). Gone
        // from its place, or another item there, it is planned again once
        // the folder it was in is read. So is one a read would no longer
        // picture there (`pictured_still_at_its_name`): a folder renamed
        // by case alone to a name the device ignores is, for sync, gone,
        // and is not made on Hearth under the name it left.
        match self.pictured_still_at_its_name(env, &l)? {
            Ok(Some(m)) if m.kind == crate::fs::EntryKind::Folder => {}
            Ok(_) => return fail(Fail::replan().rescan(l.parent)),
            Err(e) => return fail(Fail::fs(&e).rescan(l.parent)),
        }
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        match self
            .outside(env)?
            .remote
            .make_folder(&parent, &name, &epochs)
        {
            Ok(entry) => {
                if let Some(out) =
                    self.creation_cannot_be_true(&rec, &entry, Kind::Folder, false)?
                {
                    return Ok(out);
                }
                let mut b = Vec::new();
                if !self.remote_answer_writes(&rec, &entry, &mut b)? {
                    return fail(Fail::replan());
                }
                // At the place made on Hearth, not the local row's present
                // one (a rename since the plan is a local move to send).
                let mut base = Self::base_from(&l, None);
                base.parent = op.target_parent;
                base.name = to_nfc(&name);
                b.push(Write::PutSynced(base));
                Ok(Outcome::Done(b))
            }
            Err(e) => fail(Fail::remote(&e)),
        }
    }

    // ----- moves (3.4, contract 9.5) -----

    // The journalled steps of a move on the disk, each with its own crash
    // check, in their order.
    #[allow(clippy::too_many_lines)]
    fn op_move_local(&mut self, env: &mut Env<'_>, mut op: OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(l) = rec.local.clone() else {
            return fail(Fail::replan());
        };
        let (Some(from), Some(to)) = (self.path(op.node)?, self.target_path(&op)?) else {
            return fail(Fail::replan());
        };
        let Some(name) = to.file_name().cloned() else {
            return fail(Fail::replan());
        };
        let finish = |me: &mut Self, env: &mut Env<'_>| -> EngineResult<Outcome> {
            // Found: a read that saw its old name empty meanwhile noted it
            // missing, and that note ends here (`settle_missing` left it
            // to this step).
            me.missing.remove(&op.node);
            me.make_durable()?;
            let mut new_l =
                match me.fresh_local(env, op.node, op.target_parent, &name, &to, l.kind, l.hash) {
                    Ok(x) => x,
                    // The rename is made; its record waits (E142).
                    Err(e) => return me.between_two_names(env, &l, op.target_parent, &e),
                };
            hash_only_for_what_it_was_read_from(&l, &mut new_l);
            me.read_a_folder_known_by_its_number_alone(&l, new_l.birth_ns);
            let mut b = vec![Write::PutLocal(new_l.clone())];
            if let Some(mut s) = rec.synced.clone() {
                s.parent = new_l.parent;
                s.name = to_nfc(name.as_str().unwrap_or_default());
                s.local_file_id = new_l.file_id;
                b.push(Write::PutSynced(s));
            }
            // The rename is durable before its new place is recorded
            // (E28): both folders, when it crossed from one to another.
            if let Err(e) = flush_rename(me.outside(env)?, &from, &to) {
                return me.between_two_names(env, &l, op.target_parent, &e);
            }
            // What is listed by path inside a moved folder (an item with
            // no node: a second spelling, a name refused, a link) moves
            // with it, in the batch that records the move: a listing
            // follows its item (E53, a mount the person moved in the web
            // app, whose folder this is; I10). What is listed by node in it
            // is decided again at its new place (seed 22949).
            if l.kind == Kind::Folder {
                me.listings_after_folder_moves(&[(from.clone(), to.clone())], &mut b)?;
                // ... and so does the watcher's news of what the person
                // did in it under its old path (`moved`).
                me.note_folder_moved_by_the_engine(&from, op.node);
            }
            // One that takes a moving name is looked through by the scans
            // from now on, not read (`scan::where_nothing_syncs`).
            if l.kind == Kind::Folder && name.as_str().is_some_and(crate::names::is_moving_name) {
                me.parked.insert(op.node);
            }
            // A folder leaving a moving name was not read while it waited
            // there (`scan_folder`): it is read through now.
            if l.kind == Kind::Folder && l.name.as_str().is_some_and(crate::names::is_moving_name) {
                me.scan_queue.insert(op.node, true);
            }
            Ok(Outcome::Done(b))
        };
        if op.state == OpState::Transferring {
            // A two-step rename after a crash: where is the item now?
            let beside = self.store.transfer(op.id)?.and_then(|t| t.aside);
            let there = match &beside {
                Some(b) => match self.outside(env)?.fs.stat(b) {
                    Ok(m) => m,
                    Err(e) if not_there(&e) => None,
                    // Not known where the item is: not a reason to give
                    // the operation up (E142).
                    Err(e) => return self.between_two_names(env, &l, op.target_parent, &e),
                },
                None => None,
            };
            if let (Some(b), Some(m)) = (beside, there) {
                // Under the temporary name, something that is not the
                // item (the person removed it there and put another):
                // left where it is, and the folder is read.
                let Some(looked) = self.looked_at_after_its_rename(env, &l, &b, &m)? else {
                    return fail(Fail::replan().rescan(op.target_parent));
                };
                return match looks::rename_looked(self.outside(env)?.fs, looked, &to) {
                    Ok(()) => finish(self, env),
                    Err(e) => self.between_two_names(env, &l, op.target_parent, &e),
                };
            }
            // Found at the target and spelled as the target: where the
            // volume takes both spellings of a case-only rename for one
            // name, the item still at its old spelling (the first rename
            // was refused, an item in use) is found at the target too,
            // and is not the rename made (the simulator's seed 22981: it
            // was recorded at the new spelling, listed nothing, and never
            // renamed). It is then renamed below, from where it is.
            // The spelling is the one the disk holds at the target's
            // key (`at_name`): a `stat` of either spelling is answered
            // with the same item there.
            if let (Some(folder), Some(dir), Some(asked)) =
                (op.target_parent, to.parent(), to.file_name())
            {
                match self.at_name(env, folder, &dir, asked)? {
                    // The second rename was made before the crash; the
                    // picture `finish` writes says what is known of the
                    // item's content now.
                    Ok(Some(held))
                        if &held.name == asked
                            && self.is_the_pictured_item_after_its_rename(
                                env, &l, &to, &held.meta,
                            )? =>
                    {
                        return finish(self, env);
                    }
                    // Not there, or not the item: the steps below look
                    // for themselves, as they did when the `stat` here
                    // failed.
                    Ok(_) => {}
                    Err(e) if not_there(&e) => {}
                    Err(e) => return self.between_two_names(env, &l, op.target_parent, &e),
                }
            }
        }
        // The rename was made and a crash cut it off from its record: the
        // read after the start found the item at the target (its moving
        // name tied it to this operation), so the record is all that is
        // left to do. Whatever Hearth did since is the next plan's, from
        // the place the item is really at.
        if from == to
            && let Some(m) = self.outside(env)?.fs.stat(&to).ok().flatten()
            && self.is_the_pictured_item_after_its_rename(env, &l, &to, &m)?
        {
            return finish(self, env);
        }
        // The rename was made and its record was not, and no read has
        // found the item since: nothing is at the old name, and the item
        // itself (`is_the_pictured_item_after_its_rename`) stands at the
        // target. The operation's own row is the witness that the rename
        // was this engine's: it was durable before the rename was asked
        // (`Engine::outside`), and it names both places. So the record is
        // finished from the journal, never left to the scanner's guess of
        // who moved what. That guess needs an identity the disk cannot
        // always give: a folder with no known child, on a volume without
        // birth times, is never read as moved (E36), so after a stop
        // between the rename and its record the scanner read the old name
        // as the person's delete and the new one as a new folder, and the
        // folder Hearth had just moved was deleted there (E90, the
        // simulator's seed 93806). Whatever Hearth did since is the next
        // plan's, from the place the item is really at, as above; a name
        // the store gives another item is left to the read of its folder.
        if from != to && matches!(self.outside(env)?.fs.stat(&from), Ok(None)) {
            let there = match self.outside(env)?.fs.stat(&to) {
                Ok(m) => m,
                Err(e) if not_there(&e) => None,
                // Perhaps there: the operation is not given up on a refused
                // look (E142).
                Err(e) => return self.between_two_names(env, &l, op.target_parent, &e),
            };
            if let Some(m) = there
                && self.is_the_item_this_move_renamed(env, &l, &to, &m)?
            {
                if self.name_taken_locally(&op)? {
                    return fail(Fail::replan().rescan(op.target_parent));
                }
                return finish(self, env);
            }
        }
        // A move that follows Hearth, not yet begun: Hearth must still
        // hold the entry in the folder the move takes it to (F3).
        // One that Hearth deleted on its way follows nothing: it takes a
        // name of its own again (`Planner::back_to_a_name_of_its_own`), for
        // as long as Hearth has no entry of it. So does a deleted folder
        // that gives its name over to an item in it, for a conflict copy's
        // (`Planner::gives_its_name_over`).
        let asked = op.target_name.as_deref().unwrap_or_default();
        let gives_over = l.kind == Kind::Folder && asked.contains(" (conflict ");
        let back = rec.remote.is_none()
            && l.parent == op.target_parent
            && (gives_over || l.name.as_str().is_some_and(crate::names::is_moving_name))
            && !crate::names::is_moving_name(asked);
        if op.state == OpState::Planned
            && !back
            && !self.hearth_still_holds_it_there(&rec, &op, None, false)?
        {
            return fail(Fail::replan());
        }
        let looked = match self.outside(env)?.fs.stat(&from) {
            Ok(Some(m)) => {
                // Not when the item is under one of the engine's own
                // names (a parking name, a middle name): no person's
                // rename is in question there.
                if !from
                    .file_name()
                    .and_then(LocalName::as_str)
                    .is_some_and(|n| crate::names::is_engine_name(n, false, &self.cfg.volume))
                {
                    match self.renamed_out_of_its_picture(env, &l)? {
                        Ok(false) => {}
                        Ok(true) => return fail(Fail::replan().rescan(l.parent)),
                        Err(e) => return fail(Fail::fs(&e)),
                    }
                }
                match self.looked_at(env, &l, &from, &m)? {
                    Some(looked) => looked,
                    None => return fail(Fail::replan().rescan(l.parent)),
                }
            }
            Ok(None) => return fail(Fail::replan().rescan(l.parent)),
            // An earlier try may have made the rename to a name of the
            // engine's own: only this operation ties the item to it (E142).
            Err(e)
                if op.attempt > 0
                    && (op.state == OpState::Transferring
                        || crate::names::is_moving_name(asked)) =>
            {
                return self.between_two_names(env, &l, op.target_parent, &e);
            }
            Err(e) => return fail(Fail::fs(&e)),
        };
        let same_key = l.parent == op.target_parent
            && op
                .target_name
                .as_ref()
                .is_some_and(|n| key_of_str(n, &self.cfg.volume) == l.key);
        if same_key {
            // A case-only or normalisation-only rename: through a temp name
            // where the volume treats both as one name (3.8).
            let Some(dir) = from.parent() else {
                return fail(Fail::replan());
            };
            let beside = layout::beside(&dir, op.id);
            op.state = OpState::Transferring;
            let t = TransferRow {
                op: op.id,
                temp: None,
                upload_id: None,
                total: 0,
                chunk_size: 0,
                done: 0,
                expect_etag: None,
                new_file_id: None,
                aside: Some(beside.clone()),
                blocks: false,
            };
            self.commit(vec![Write::PutOp(op.clone()), Write::PutTransfer(t)])?;
            if let Err(e) = looks::rename_looked(self.outside(env)?.fs, looked, &beside) {
                return fail(Fail::fs(&e).rescan(l.parent));
            }
            return match looks::move_own(self.outside(env)?.fs, &beside, &to) {
                Ok(()) => finish(self, env),
                // Leave the item where it is; the kept operation finishes
                // the second rename on the next try.
                Err(e) => self.between_two_names(env, &l, op.target_parent, &e),
            };
        }
        // The folder it goes into is now, on the disk, inside it: another
        // move carried out since the plan put it there (the eleventh
        // review's loop, seed 220606: `a` went into `c` and so brought
        // `b` inside `c`, and the move of `c` into `b` planned in the same
        // pass was refused by the disk as a move into itself and tried
        // again every few minutes for ever, listed nowhere). The plan is
        // stale, not the disk: planned again, the circle is seen there.
        if to.0.len() > from.0.len() && to.0.starts_with(&from.0) {
            return fail(Fail::replan());
        }
        if self.name_taken_locally(&op)? {
            return fail(Fail::replan().rescan(op.target_parent));
        }
        match looks::rename_looked(self.outside(env)?.fs, looked, &to) {
            Ok(()) => finish(self, env),
            // Something that does not sync has the name (a link, say), which
            // the plan did not see yet: the item going back to a name of its
            // own takes one that is free on the disk.
            Err(FsError::Exists) if back => {
                let (Some(parent), Some(dir), Some(asked)) =
                    (op.target_parent, to.parent(), op.target_name.clone())
                else {
                    return fail(Fail::replan());
                };
                match self.local_conflict_name(env, parent, &dir, &asked, l.mtime_ns)? {
                    Some(free) => {
                        op.target_name = Some(free);
                        Ok(Outcome::Continue(vec![Write::PutOp(op)]))
                    }
                    None => fail(Fail::new(Failure::Retry { after_s: None })),
                }
            }
            Err(FsError::Exists) => fail(Fail::replan().rescan(op.target_parent)),
            // The item was at its old name a moment ago (the look above),
            // so what is not there is the folder it goes into: the person
            // removed it, or put a file in its place, with no word from
            // the watcher. That folder is read before the move is planned
            // again (a folder gone is looked for in its own folder), and
            // the item's own folder with it. A read of the item's folder
            // alone found nothing new, the same move was planned from the
            // same pictures and refused at every step, without end (E96's
            // third form, the simulator's seed 157172; I7), as the making
            // of a folder was in `op_mkdir_local`.
            Err(e) if not_there(&e) => {
                fail(Fail::replan().rescan(op.target_parent).rescan(l.parent))
            }
            Err(e) => fail(Fail::fs(&e).rescan(l.parent)),
        }
    }

    /// The disk refused what follows a rename already made: the second rename
    /// of a two-step rename, whose item stands under the operation's
    /// temporary name, or the look and the flush before a rename is recorded.
    /// Whatever the disk's reason, the operation stays and is tried again,
    /// and the item is listed until it ends. Dropped by the reason's own
    /// listing (`denied`, `in_use`), it left the item under a name tied to
    /// nothing, which the next read takes for a stray and moves to
    /// `recovered/` (E142).
    ///
    /// Two refusals no later try gets past. The item, or the folder it goes
    /// into, is not there: planned again after a read. And another item
    /// stands at the name it goes to: the read asked for here first records
    /// the item at its temporary name, which ties it to its node; then it is
    /// planned again from there, as any item whose name is held.
    fn between_two_names(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
        into: Option<NodeId>,
        e: &FsError,
    ) -> EngineResult<Outcome> {
        let recorded_there = l.name.as_str().is_some_and(crate::names::is_moving_name);
        if not_there(e) || (*e == FsError::Exists && recorded_there) {
            return fail(Fail::fs(e).rescan(l.parent).rescan(into));
        }
        let now = self.timeline.now(env.clock);
        let w = self.problem_write(
            Subject::Node(l.node),
            ProblemKind::Refused,
            format!("its new name cannot be given yet: {e}; tried again"),
            now,
        )?;
        self.commit(vec![w])?;
        fail(Fail::new(Failure::Retry { after_s: None }).rescan(into))
    }

    // The looks before the request and its answers, read in one place.
    #[allow(clippy::too_many_lines)]
    fn op_move_remote(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(r) = rec.remote.clone() else {
            return fail(Fail::replan());
        };
        let (Some(parent), Some(name)) =
            (self.remote_id(op.target_parent)?, op.target_name.clone())
        else {
            return fail(Fail::replan());
        };
        let condition = match &op.condition {
            Some(Condition::IfSeq(s)) => MoveCondition::Folder(*s),
            c => match file_condition(c.as_ref()) {
                Some(f) => MoveCondition::File(f),
                None => return fail(Fail::replan()),
            },
        };
        // Tried before (a lost answer, or a stop: `start_recover` keeps the
        // operation): when Hearth's picture already shows the entry at the
        // place sent, the move was made, and it is this device's own
        // (8.5). The base moves there, so a rename the person made since
        // is a local move to send, never a move "made on Hearth" that
        // would undo it (3.5, C).
        if op.attempt > 0 && r.parent.as_ref() == Some(&parent) && r.name == to_nfc(&name) {
            return Ok(Outcome::Done(Self::own_move_base(
                op,
                &rec,
                &name,
                r.etag.clone(),
            )));
        }
        // A look at the item before its move is sent: the pictures may not
        // show yet what the person did since the plan. Moved on Hearth to
        // where the device no longer has it, a folder the person had
        // removed meanwhile (with everything in it) came back to every
        // device empty: the move was a change made on Hearth after the
        // removal, which Hearth's side then kept (the kill stage of the
        // end-to-end runs, 2026-12-08: a move journalled before a kill and
        // sent by the next life, a minute after the removal). Not at its
        // place, or another item there, it is planned again once the
        // folder it was in is read.
        let Some(l) = rec.local.clone() else {
            return fail(Fail::replan());
        };
        // A move into another mount takes the entry to the place the device
        // has the item at, as it was when the move was planned. A read
        // since may have found the item somewhere else (the person carried
        // it on): the plan is then of a place it has left, and is made
        // again. Sent all the same, a file the person had carried out of a
        // share's folder into a folder of their own, removing the share's
        // folder after it, landed in the share on Hearth (E102, the second
        // reading of E100, note 8; I3). Inside one mount (but for a
        // home folder shared with others, until the next move) nobody sees
        // the entry who did not before, and the step out of a removed folder
        // (`Planner::plan_step_out`) goes to a place the person never gave
        // the item: such a move goes as planned, and the next follows it.
        if self.goes_into_another_mount(op, &r)? && !stands_where_its_move_goes(&l, op, &name) {
            return fail(Fail::replan());
        }
        // And an item a read would no longer picture there (renamed by
        // case alone to a name the device ignores, where the volume
        // answers for the old spelling still) is not moved on Hearth: for
        // sync it is gone from the device, and its folder's read says so.
        match self.pictured_still_at_its_name(env, &l)? {
            Ok(Some(_)) => {}
            Ok(None) => return fail(Fail::replan().rescan(l.parent)),
            Err(e) => return fail(Fail::fs(&e).rescan(l.parent)),
        }
        let req = MoveRequest {
            parent,
            name,
            condition,
        };
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        match self.outside(env)?.remote.move_entry(&r.id, &req, &epochs) {
            Ok(entry) => {
                if let Some(out) = Self::answer_changed_kind(&rec, &entry) {
                    return Ok(out);
                }
                let mut b = Vec::new();
                if !self.remote_answer_writes(&rec, &entry, &mut b)? {
                    return fail(Fail::replan());
                }
                // The place agreed is the one sent and answered, not the
                // local row's present one: a second rename that came in
                // meanwhile is then a local move the next plan sends.
                if let Some(mut s) = rec.synced.clone() {
                    s.parent = op.target_parent;
                    s.name = to_nfc(&req.name);
                    // The etag changed with the move, not the content.
                    if r.etag == s.remote_etag {
                        s.remote_etag.clone_from(&entry.etag);
                    }
                    b.push(Write::PutSynced(s));
                }
                Ok(Outcome::Done(b))
            }
            // A repeat of a move that had been made (8.5): its condition
            // no longer holds because the move itself changed the entry,
            // which Hearth's refusal shows at the place sent.
            Err(e)
                if op.attempt > 0
                    && e.code() == Some(&ErrorCode::Precondition)
                    && e.entry().is_some_and(|x| {
                        x.id == r.id
                            && x.parent.as_ref() == Some(&req.parent)
                            && x.name == to_nfc(&req.name)
                    }) =>
            {
                let mut b = Vec::new();
                match e.entry() {
                    Some(entry) if self.remote_answer_writes(&rec, entry, &mut b)? => {
                        b.extend(Self::own_move_base(op, &rec, &req.name, entry.etag.clone()));
                        Ok(Outcome::Done(b))
                    }
                    _ => fail(Fail::replan()),
                }
            }
            Err(e) if e.code() == Some(&ErrorCode::KeptFolder) => {
                self.undo_kept_move(op, &r, &l, &e)
            }
            Err(e) if e.code() == Some(&ErrorCode::NoPermission) => {
                // A refusal the rights the device holds do not explain, the first since
                // they were confirmed, has not shown that the rights
                // changed until that read says so (the lead's ruling of
                // 2026-12-05 on R18 and R46): the move is planned again on
                // the answer, sent once more where the rights allow it, and
                // undone by R18 where they are gone. Otherwise (the rights
                // held explain it, or they were just confirmed and Hearth
                // refuses again) the local move is undone (R18); the
                // mounts are read for a refusal the rights held explain,
                // as before, and not for the repeat (no further request).
                let change = self.persons_move(op, &r, &l)?;
                if self.held_rights_allow(op)? {
                    if super::RefusedChange::note_first(&mut self.refused_against_held_rights, op) {
                        self.mounts_stale = true;
                    } else {
                        self.refused_moves.insert(op.node, change);
                    }
                } else {
                    self.refused_moves.insert(op.node, change);
                    self.mounts_stale = true;
                }
                let mut f = Fail::replan();
                f.answered = true;
                fail(f)
            }
            Err(e) => fail(Fail::remote(&e)),
        }
    }

    /// Whether the move `op` takes the entry `r` into another mount than the
    /// one it is in.
    fn goes_into_another_mount(
        &self,
        op: &OpRow,
        r: &crate::tree::RemoteRow,
    ) -> EngineResult<bool> {
        let Some(to) = op.target_parent else {
            return Ok(false);
        };
        Ok(self.rec(to)?.is_some_and(|t| t.mount != r.mount))
    }

    /// The person's move that a refused `MoveRemote` stands for: the one
    /// sent. Where the item was to leave a folder the person removed, it is
    /// the one that put it where it is on the device: the move sent may have
    /// been its step out of that folder (`Planner::plan_step_out`), to a
    /// place the person never gave it, and noted by that place the refusal
    /// was forgotten at once and the move sent again without end.
    fn persons_move(
        &self,
        op: &OpRow,
        r: &crate::tree::RemoteRow,
        l: &LocalRow,
    ) -> EngineResult<super::RefusedChange> {
        let mut change = super::RefusedChange::of(op);
        let from = match &r.parent {
            Some(id) => self.store.node_by_remote(id)?,
            None => None,
        };
        if let Some(from) = from
            && self.rec(from)?.is_some_and(|f| f.local.is_none())
            && let Some(name) = l.name.as_str()
        {
            change.target_parent = l.parent;
            change.target_name = Some(to_nfc(name));
        }
        Ok(change)
    }

    /// A move Hearth refused 403 `kept_folder` (changelog (v)): the folder
    /// is kept where it is whatever the rights, so the move is undone at
    /// once (R18's undo through `refused_moves`), with no read of the
    /// mounts and no second try.
    fn undo_kept_move(
        &mut self,
        op: &OpRow,
        r: &crate::tree::RemoteRow,
        l: &LocalRow,
        e: &RemoteError,
    ) -> EngineResult<Outcome> {
        let mut change = self.persons_move(op, r, l)?;
        change.words = super::kept_folder_words(e);
        self.refused_moves.insert(op.node, change);
        let mut f = Fail::replan();
        f.answered = true;
        fail(f)
    }

    /// The base of a node whose move on Hearth is confirmed: at the place
    /// sent, with the entry's new etag where the content did not change.
    fn own_move_base(
        op: &OpRow,
        rec: &NodeRecord,
        name: &str,
        etag: Option<crate::ids::Etag>,
    ) -> Batch {
        let Some(mut s) = rec.synced.clone() else {
            return Vec::new();
        };
        s.parent = op.target_parent;
        s.name = to_nfc(name);
        if rec.remote.as_ref().is_some_and(|r| r.etag == s.remote_etag) {
            s.remote_etag = etag;
        }
        vec![Write::PutSynced(s)]
    }

    // ----- removals (3.7, contract 9.7) -----

    /// A file taken off the disk because of a change made elsewhere (3.5
    /// rows "remove locally", D; 3.13), by the path of a replace without
    /// the new file (3.7, "Taking a file away"; R52):
    ///
    /// 1. `Planned`: the file must still be what the base and the local
    ///    picture say, and Hearth's side what the removal was planned on.
    ///    It is renamed from its name to the operation's temporary name
    ///    (`Swapping` written first, so a crash in the rename is found).
    /// 2. `Swapped`: examined there, as a replaced file is (I2). Anything
    ///    but the synced content (an edit that arrived after the look), or
    ///    a Hearth side no longer the one planned on (finding 9), and the
    ///    file is put back at its name, or beside it as a conflict copy if
    ///    the name was taken meanwhile; the node is planned again (row B
    ///    sends an edit up again). No edit can slip in between the look and
    ///    the removal.
    /// 3. The synced content is taken away: removed (R55: Hearth is the
    ///    source of truth, whatever the marker's reason, and when the
    ///    person stopped syncing the folder), on every kind of mount.
    fn op_delete_local(&mut self, env: &mut Env<'_>, mut op: OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(l) = rec.local.clone() else {
            return fail(Fail::replan());
        };
        let Some(path) = self.path(op.node)? else {
            return fail(Fail::replan());
        };
        let temp = layout::temp_for(op.id);
        match op.state {
            OpState::Planned => self.delete_take(env, op, &rec, &l, &path),
            OpState::Swapping => {
                // After a crash, or a rename that failed: where is it? The
                // file ids say, never the row alone.
                match self.outside(env)?.fs.stat(&temp) {
                    Ok(Some(m)) if m.file_id == l.file_id => {
                        op.state = OpState::Swapped;
                        Ok(Outcome::Continue(vec![Write::PutOp(op)]))
                    }
                    Ok(Some(_)) => {
                        // Under this operation's temporary name, something
                        // that is not the file: an earlier life's file (the
                        // operation numbers start again after a lost
                        // database). Never touched (R17): the orphans are
                        // taken in again before this removal begins anew.
                        self.orphan_temps_pending = true;
                        op.state = OpState::Planned;
                        Ok(Outcome::Continue(vec![Write::PutOp(op)]))
                    }
                    Ok(None) => match self.outside(env)?.fs.stat(&path) {
                        Ok(Some(m)) if m.file_id == l.file_id => {
                            op.state = OpState::Planned;
                            Ok(Outcome::Continue(vec![Write::PutOp(op)]))
                        }
                        Ok(_) => fail(Fail::replan().rescan(l.parent)),
                        Err(e) => fail(Fail::fs(&e)),
                    },
                    Err(e) => fail(Fail::fs(&e)),
                }
            }
            OpState::Swapped => self.delete_examine(env, &op, &rec, &l, &path),
            _ => fail(Fail::replan()),
        }
    }

    /// Whether Hearth's side is still the one a removal from the disk was
    /// planned on: without an entry (Hearth removed it), or with the
    /// content the plan named (the person stopped syncing the folder). An
    /// entry that came back (restored, made again) or changed is the
    /// planner's to judge again, before anything leaves the disk.
    fn delete_as_planned(op: &OpRow, rec: &NodeRecord) -> bool {
        match (&op.condition, &rec.remote) {
            (None, None) => true,
            (Some(Condition::IfHash(h)), Some(r)) => r.hash == Some(*h),
            _ => false,
        }
    }

    /// Step 1 of a removal from the disk: the look, then the rename to the
    /// temporary name, then at once the examination (R24 (b)).
    fn delete_take(
        &mut self,
        env: &mut Env<'_>,
        mut op: OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        path: &LocalPath,
    ) -> EngineResult<Outcome> {
        if !Self::delete_as_planned(&op, rec) {
            return fail(Fail::replan());
        }
        // It must be exactly what the base and the local picture say.
        let found = match self.outside(env)?.fs.stat(path) {
            Ok(m) => m,
            Err(e) => return fail(Fail::fs(&e)),
        };
        match self.renamed_out_of_its_picture(env, l)? {
            Ok(false) => {}
            Ok(true) => return fail(Fail::replan().rescan(l.parent)),
            Err(e) => return fail(Fail::fs(&e)),
        }
        let Some(looked) = found
            .as_ref()
            .and_then(|m| Self::looked_at_file(l, path, m))
        else {
            return fail(Fail::replan().rescan(l.parent));
        };
        if l.hash.is_none() || l.hash != op.expect_hash {
            return fail(Fail::replan());
        }
        // And the base must still be there: after a resync without the
        // base (R22) nothing is taken off the disk on an older plan.
        if rec.synced.as_ref().is_none_or(|s| s.hash != l.hash) {
            return fail(Fail::replan());
        }
        let temp = layout::temp_for(op.id);
        op.state = OpState::Swapping;
        let t = TransferRow {
            op: op.id,
            temp: Some(temp.clone()),
            upload_id: None,
            total: l.size,
            chunk_size: 0,
            done: 0,
            expect_etag: None,
            new_file_id: None,
            aside: None,
            blocks: false,
        };
        self.commit(vec![Write::PutOp(op.clone()), Write::PutTransfer(t)])?;
        match looks::rename_looked(self.outside(env)?.fs, looked, &temp) {
            Ok(()) => {
                op.state = OpState::Swapped;
                self.commit(vec![Write::PutOp(op.clone())])?;
                self.delete_examine(env, &op, rec, l, path)
            }
            Err(FsError::Exists) => {
                // An earlier life's file under this number (see `Swapping`).
                self.orphan_temps_pending = true;
                op.state = OpState::Planned;
                Ok(Outcome::Continue(vec![Write::PutOp(op)]))
            }
            Err(FsError::InUse) => {
                // Another program holds the file open: the rename did not
                // happen, nothing is under the temporary name, and the
                // removal is back before it (3.10's "in use").
                op.state = OpState::Planned;
                self.commit(vec![Write::PutOp(op)])?;
                fail(Fail::fs(&FsError::InUse))
            }
            Err(e) => fail(Fail::fs(&e).rescan(l.parent)),
        }
    }

    /// Step 2 of a removal from the disk: the file under the temporary
    /// name is examined (I2), then taken away, or put back.
    fn delete_examine(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        rec: &NodeRecord,
        l: &LocalRow,
        path: &LocalPath,
    ) -> EngineResult<Outcome> {
        let temp = layout::temp_for(op.id);
        let Some(t) = self.store.transfer(op.id)? else {
            return fail(Fail::replan());
        };
        if t.aside.is_some() {
            // A put back begun before a stop: finish it.
            return self.delete_put_back(env, op, l, path, None);
        }
        let om = match self.outside(env)?.fs.stat(&temp) {
            Ok(Some(m)) => m,
            // Not under the temporary name (a power cut undid the rename,
            // or someone took it): the scan says where it is.
            Ok(None) => return fail(Fail::replan().rescan(l.parent)),
            Err(e) => return fail(Fail::fs(&e)),
        };
        // The same file as looked at before the rename (identity, size and
        // modification time; the rename moves the change time), or failing
        // that the same content by hash, is the synced content.
        let synced_hash = rec.synced.as_ref().and_then(|s| s.hash);
        let same_as_looked = l.file_id == om.file_id
            && l.size == om.size
            && l.mtime_ns == om.mtime_ns
            && l.hash.is_some()
            && l.hash == synced_hash;
        let content = if same_as_looked {
            l.hash
        } else {
            match read_hash(self.outside(env)?, &temp, om.size, self.cfg.range_size) {
                Ok(h) => Some(h),
                Err(e) => return fail(Fail::fs(&e)),
            }
        };
        let is_synced = content.is_some() && content == synced_hash;
        if !is_synced || !Self::delete_as_planned(op, rec) {
            // An edit arrived, or Hearth's side changed: nothing is taken
            // away. The file goes back and the node is planned again.
            return self.delete_put_back(env, op, l, path, if is_synced { content } else { None });
        }
        // The rename is durable in both folders before the file goes
        // further (E28): a power cut must not put it back at its name after
        // the node is forgotten.
        if let Err(e) = flush_rename(self.outside(env)?, path, &temp) {
            return fail(Fail::fs(&e));
        }
        if let Err(e) = remove_temp_durably(self.outside(env)?, &temp) {
            return fail(Fail::fs(&e));
        }
        Ok(Outcome::Done(
            self.delete_done_writes(env, op.node, rec, l, path)?,
        ))
    }

    /// Puts a file a removal took under its temporary name back at its
    /// name, without replacing anything there, or beside it as a conflict
    /// copy when the name was taken meanwhile (3.7). The place is written
    /// down before the rename, so a crash between the two finds it.
    /// `synced` is the file's content when it was examined to be the
    /// synced one (its local picture is then brought up to date, so the
    /// scan sees no change); `None` for an edit, which the scan reads.
    ///
    /// The outcome: the node is planned again from the three pictures
    /// (row B for an edit, the new plan for a changed Hearth).
    fn delete_put_back(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        l: &LocalRow,
        path: &LocalPath,
        synced: Option<Hash>,
    ) -> EngineResult<Outcome> {
        let temp = layout::temp_for(op.id);
        let Some(mut t) = self.store.transfer(op.id)? else {
            return fail(Fail::replan());
        };
        let at_temp = match self.outside(env)?.fs.stat(&temp) {
            Ok(m) => m,
            Err(e) => return fail(Fail::fs(&e)),
        };
        let place = match (t.aside.clone(), at_temp.is_some()) {
            (Some(a), _) => a,
            (None, false) => return fail(Fail::replan().rescan(l.parent)),
            (None, true) => {
                let free = match self.outside(env)?.fs.stat(path) {
                    Ok(m) => m.is_none(),
                    Err(e) => return fail(Fail::fs(&e)),
                };
                let place = if free {
                    path.clone()
                } else {
                    let (Some(parent), Some(pp)) = (l.parent, path.parent()) else {
                        return fail(Fail::replan());
                    };
                    let original = to_nfc(l.name.as_str().unwrap_or_default());
                    let mtime = at_temp.as_ref().map_or(l.mtime_ns, |m| m.mtime_ns);
                    let Some(name) =
                        self.local_conflict_name(env, parent, &pp, &original, mtime)?
                    else {
                        return fail(Fail::new(Failure::Retry { after_s: None }));
                    };
                    pp.join(&LocalName::from_str_nfc(&name))
                };
                t.aside = Some(place.clone());
                self.commit(vec![Write::PutTransfer(t.clone())])?;
                place
            }
        };
        if at_temp.is_some() {
            match looks::move_own(self.outside(env)?.fs, &temp, &place) {
                Ok(()) => {}
                Err(FsError::Exists) => {
                    // Taken in the meantime: another place on the next try.
                    t.aside = None;
                    return Ok(Outcome::Continue(vec![Write::PutTransfer(t)]));
                }
                Err(e) => return fail(Fail::fs(&e)),
            }
        }
        if let Err(e) = flush_rename(self.outside(env)?, &temp, &place) {
            return fail(Fail::fs(&e));
        }
        let mut b = Vec::new();
        self.make_durable()?;
        if &place == path
            && synced.is_some()
            && let Ok(mut fresh) =
                self.fresh_local(env, op.node, l.parent, &l.name, path, Kind::File, synced)
        {
            // Found back at its place after a stop, it may have been
            // saved into since: the hash stands only for the size and
            // time it was read from. (No scene stops a removal between
            // the file's way back and its record with a save between;
            // mutant DP8 survives.)
            hash_only_for_what_it_was_read_from(l, &mut fresh);
            b.push(Write::PutLocal(fresh));
        } else if let Some(p) = l.parent {
            self.scan_queue.entry(p).or_insert(false);
        }
        Ok(Outcome::Done(b))
    }

    /// The pictures' change when a removal from the disk is done: the
    /// file's local picture and base go (the node with them when Hearth
    /// holds nothing of it), and its folder is planned again.
    ///
    /// With a look at the name the file left: the file is under the
    /// temporary name or in the trash by now, so what stands at its name
    /// is not it. The person put it there since the removal began
    /// (across a stop: the read after the start took it for the file,
    /// edited, under the very picture this record removes). The folder
    /// is read again, so that item is found as the new one it is.
    /// Without the read it stayed on the device with no picture: never
    /// sent and not listed (the simulator's races
    /// crash-to-computer-trash, 2026-12-05). One look per removal.
    fn delete_done_writes(
        &mut self,
        env: &mut Env<'_>,
        n: NodeId,
        rec: &NodeRecord,
        l: &LocalRow,
        path: &LocalPath,
    ) -> EngineResult<Batch> {
        let mut b = vec![Write::DelLocal(n), Write::DelSynced(n)];
        if rec.remote.is_none() {
            b.push(Write::DelNode(n));
        }
        if let Some(p) = l.parent {
            b.push(Write::MarkDirty(p));
            if !matches!(self.outside(env)?.fs.stat(path), Ok(None)) {
                self.scan_queue.entry(p).or_insert(false);
            }
        }
        Ok(b)
    }

    fn op_remove_local_folder(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(path) = self.path(op.node)? else {
            return fail(Fail::replan());
        };
        if !self.store.local_children(op.node)?.is_empty() {
            return fail(Fail::replan());
        }
        // Only the folder the plan was made for is removed: another made
        // at its place since, empty or not, is read first. The end is the
        // same without this look where the folder is home's (mutant X5
        // survives): the removal fails on a folder that holds anything,
        // and an empty one made again at the name is the same node by
        // rule 2, which Hearth's deletion removes all the same.
        if let Some(l) = rec.local.clone() {
            match self.outside(env)?.fs.stat(&path) {
                Ok(Some(m)) if !self.is_the_pictured_item(env, &l, &path, &m)? => {
                    return fail(Fail::replan().rescan(l.parent));
                }
                Ok(_) => {}
                Err(e) => return fail(Fail::fs(&e)),
            }
        }
        match self.outside(env)?.fs.remove_empty_dir(&path) {
            Ok(()) | Err(FsError::NotFound) => {
                // The removal is durable before the node is forgotten (the
                // E28 family): a file system commits it with the folder it
                // left, and a power cut before that flush would bring the
                // empty folder back with no node, to be found as a new
                // folder and made again on Hearth. A failed flush fails the
                // step; its next try finds the folder gone and flushes again.
                if let Some(parent) = path.parent()
                    && let Err(e) = self.outside(env)?.fs.sync_dir(&parent)
                {
                    return fail(Fail::fs(&e));
                }
            }
            Err(FsError::NotEmpty) => {
                // In a folder on its way between two places nothing is read,
                // and the moving name in its path says of nothing in it that
                // it is ignored: what is inside is not known until the folder
                // has a name of its own, and the removal is tried again, a
                // few times: the way may be barred for long, and then it is
                // listed, never left to try for good
                // (E133: a file the person had moved in was taken for an
                // ignored one, and the folder listed for it for good).
                let on_its_way =
                    |n: &LocalName| n.as_str().is_some_and(crate::names::is_moving_name);
                if op.attempt < TRIES_ON_ITS_WAY && path.0.iter().any(on_its_way) {
                    return fail(Fail::new(Failure::Retry { after_s: None }));
                }
                // Something the engine does not sync is inside (ignored
                // files): the folder stays, holding just them (3.14).
                let entries = match self.outside(env)?.fs.list_dir(&path) {
                    Ok(entries) => entries,
                    // Not known to hold only what is ignored.
                    Err(e) => return fail(Fail::fs(&e)),
                };
                let syncable = entries.iter().any(|e| {
                    let child = path.join(&e.name);
                    let parts: Option<Vec<&str>> = view::path_strs(&child);
                    match parts {
                        Some(p) => !self
                            .ignore
                            .is_ignored(&p, e.meta.kind == crate::fs::EntryKind::Folder),
                        None => true,
                    }
                });
                if syncable {
                    return fail(Fail::replan().rescan(Some(op.node)));
                }
                return fail(Fail::new(Failure::WaitForChange(
                    crate::tree::ProblemKind::KeptForIgnored,
                    crate::plan::KEPT_FOR_IGNORED.into(),
                )));
            }
            Err(e) => return fail(Fail::fs(&e)),
        }
        let mut b = vec![Write::DelLocal(op.node), Write::DelSynced(op.node)];
        if rec.remote.is_none() && self.store.synced_children(op.node)?.is_empty() {
            b.push(Write::DelNode(op.node));
        }
        if let Some(p) = rec.local.and_then(|l| l.parent) {
            b.push(Write::MarkDirty(p));
        }
        Ok(Outcome::Done(b))
    }

    /// The nearest folder above the folder `own` that the disk still has
    /// as a folder, with its path, by a look at each on the way up to the
    /// sync root (`window_file_to_the_nearest_folder`). `own` itself is
    /// not asked: it is the one that went.
    fn nearest_folder_above(
        &mut self,
        env: &mut Env<'_>,
        own: Option<NodeId>,
    ) -> EngineResult<Option<(NodeId, LocalPath)>> {
        let mut above = own;
        // No tree is deeper than its nodes; the bound only ends a walk
        // through pictures that are not a tree.
        for _ in 0..10_000 {
            let Some(n) = above else { break };
            above = self.rec(n)?.and_then(|r| r.local).and_then(|pl| pl.parent);
            let Some(up) = above else { break };
            let Some(dir) = self.path(up)? else { continue };
            if matches!(
                self.outside(env)?.fs.stat(&dir),
                Ok(Some(m)) if m.kind == crate::fs::EntryKind::Folder
            ) {
                return Ok(Some((up, dir)));
            }
        }
        Ok(None)
    }

    /// A file held in the window whose own folder is gone, put into the
    /// nearest folder above it that still stands, found by a look at each
    /// (no read: the window holds the reads): the review of E96's window,
    /// finding 2. Sent to `recovered/` alone, the person's version of a
    /// file that Hearth replaced became no conflict copy and reached
    /// neither Hearth nor any other device (I9), and a save of a file
    /// Hearth deleted stayed on this device only.
    ///
    /// - The version a download replaced is placed there under a conflict
    ///   copy's name, with its picture and the conflict's row, as the
    ///   step would have placed it beside the file: it then syncs as an
    ///   ordinary file (I9).
    /// - The save of a file a removal took is placed there under its own
    ///   name where that is free, else under a conflict copy's name, and
    ///   left for the folder's read to find: it goes up as the person's
    ///   new file (the edit against Hearth's delete, row B).
    ///
    /// The folder is the one the tree has at that place; whether the
    /// person has since put another folder there is its read's to find,
    /// and a file put into it is theirs to see either way. Nothing is
    /// written into the journal before the rename: a cut after it leaves
    /// a file the next read finds as new (it still goes up; only the
    /// conflict's row is not written then). False when no folder above
    /// answers or the rename is refused: the caller keeps the file in
    /// `recovered/`.
    fn window_file_to_the_nearest_folder(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
    ) -> EngineResult<bool> {
        let temp = layout::temp_for(op.id);
        let Some(rec) = self.rec(op.node)? else {
            return Ok(false);
        };
        let Some(l) = rec.local.clone() else {
            return Ok(false);
        };
        let Ok(Some(held)) = self.outside(env)?.fs.stat(&temp) else {
            return Ok(false);
        };
        let found = self.nearest_folder_above(env, l.parent)?;
        let Some((folder, dir)) = found else {
            return Ok(false);
        };
        let Some(original) = l.name.as_str().map(to_nfc) else {
            return Ok(false);
        };
        let replaced = op.kind == OpKind::Download;
        let key = key_of_str(&original, &self.cfg.volume);
        let own_name_free = !replaced
            && self.store.local_child_by_key(folder, &key)?.is_none()
            && matches!(
                self.outside(env)?
                    .fs
                    .stat(&dir.join(&LocalName::from_str_nfc(&original))),
                Ok(None)
            );
        let name = if own_name_free {
            original
        } else {
            match self.local_conflict_name(env, folder, &dir, &original, held.mtime_ns)? {
                Some(name) => name,
                None => return Ok(false),
            }
        };
        let place = dir.join(&LocalName::from_str_nfc(&name));
        if let Some(mut t) = self.store.transfer(op.id)?
            && t.aside.is_some()
        {
            // The place written down for it was in the folder that went.
            t.aside = None;
            self.commit(vec![Write::PutTransfer(t)])?;
        }
        if looks::move_own(self.outside(env)?.fs, &temp, &place).is_err() {
            return Ok(false);
        }
        // Durable where it is before the operation that held it ends.
        if flush_rename(self.outside(env)?, &temp, &place).is_err() {
            // The rename stands and is not yet durable, so nothing is
            // recorded (E28): the operation stays, waits its time, and
            // its next try finds the file gone from the temporary name
            // and the folders are read, as after a stop at this point.
            return Ok(false);
        }
        let mut b = vec![
            Write::DelOp(op.id),
            Write::DelProblem(Subject::Node(op.node)),
            Write::MarkDirty(op.node),
            Write::MarkDirty(folder),
        ];
        if replaced
            && let Ok(Some(m)) = self.outside(env)?.fs.stat(&place)
            && let Some(folder_rec) = self.rec(folder)?
        {
            let hash = read_hash(self.outside(env)?, &place, m.size, self.cfg.range_size).ok();
            let copy = self.alloc_node();
            b.push(Write::PutNode(copy, folder_rec.mount));
            b.push(Write::PutLocal(LocalRow {
                node: copy,
                parent: Some(folder),
                name: LocalName::from_str_nfc(&name),
                key: key_of_str(&name, &self.cfg.volume),
                kind: Kind::File,
                file_id: m.file_id,
                size: m.size,
                mtime_ns: m.mtime_ns,
                ctime_ns: m.ctime_ns,
                exec: m.exec,
                hash,
                birth_ns: m.birth_ns,
            }));
            b.push(Write::MarkDirty(copy));
            let id = self.alloc_conflict();
            b.push(Write::PutConflict(ConflictRow {
                id,
                node: op.node,
                copy,
                hash,
                name,
                at_ns: env.clock.now_ns(),
            }));
        }
        self.runtime.remove(&op.id);
        for n in l.parent.into_iter().chain([folder]).chain(self.root) {
            self.scan_queue.entry(n).or_insert(false);
        }
        self.commit(b)?;
        Ok(true)
    }

    /// Whether the folder that the item of a window's operation stands in,
    /// as the tree has it, is not on the disk: nothing is at its path, or
    /// something that is no folder. True also when the tree has no place
    /// for the item any more. A disk that does not answer says nothing,
    /// and the window waits.
    fn window_folder_gone(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<bool> {
        let Some(dir) = self.path(op.node)?.and_then(|p| p.parent()) else {
            return Ok(true);
        };
        Ok(match self.outside(env)?.fs.stat(&dir) {
            Ok(Some(m)) => m.kind != crate::fs::EntryKind::Folder,
            Ok(None) => true,
            Err(e) => not_there(&e),
        })
    }

    /// Whether the item pictured as `l` has been renamed, since that
    /// picture, to another spelling of its name under which a read no
    /// longer pictures it (an ignored name, most of all), on a volume that
    /// still answers for the pictured spelling
    /// (`VolumeRules::answers_for_another_spelling`; never where names are
    /// bytes, and then with no call of the disk). Asked by every step
    /// that is about to take a person's file from its name, replace it,
    /// move it or send its content: such an item is, for sync, gone from
    /// the device (R16, R21 (a)), and its folder's read says so.
    ///
    /// The folder is asked what it holds at the name (`at_name`), always:
    /// no reading of the item itself can stand in for that. Its number,
    /// size and modification time are the same after a rename; its change
    /// time moves with one on Linux and macOS, but the Windows disk layer
    /// reports none (0), and a volume whose clock is coarse may give the
    /// rename the time the picture has (the first form of this look
    /// trusted an equal change time, and a rename made in the tick of the
    /// last save went through). By the readings alone, a file renamed by
    /// case to an ignored name was taken for the pictured file by every
    /// look that compares them, and an upload, which compares content,
    /// had no look at the name at all.
    fn renamed_out_of_its_picture(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
    ) -> EngineResult<FsResult<bool>> {
        if !self.cfg.volume.answers_for_another_spelling() {
            return Ok(Ok(false));
        }
        Ok(self
            .pictured_still_at_its_name(env, l)?
            .map(|still| still.is_none()))
    }

    /// The look at an item before a request that tells Hearth of it where
    /// it stands (a folder made, a move): whether a read of its folder
    /// would still picture, at the name the store pictures it under, an
    /// item with its number. Its reading if so; none when the name is
    /// free, holds another item, or holds this one under a spelling a
    /// read leaves out (`at_name`). The pictures may not show yet what
    /// the person did since the plan, and what is sent to Hearth on a
    /// stale picture stands there as a change of this device's.
    fn pictured_still_at_its_name(
        &mut self,
        env: &mut Env<'_>,
        l: &LocalRow,
    ) -> EngineResult<FsResult<Option<crate::fs::Meta>>> {
        let Some(folder) = l.parent else {
            return Ok(Ok(None));
        };
        let Some(dir) = self.path(folder)? else {
            return Ok(Ok(None));
        };
        Ok(self.at_name(env, folder, &dir, &l.name)?.map(|held| {
            held.filter(|held| held.pictured && held.meta.file_id == l.file_id)
                .map(|held| held.meta)
        }))
    }

    /// The look at the disk just before an item is deleted on Hearth: a
    /// stat of the name it had when both sides last agreed. The plan to
    /// delete rests on the scanner's "missing, confirmed" (a quiet period
    /// or a full scan), which may be minutes old; the person may have put
    /// the item back since, and no read has seen it yet. Then nothing is
    /// removed on Hearth: the folder is read (`Some`, the folder's node)
    /// and the planner decides again. Hearth's trash would give the file
    /// back on most mounts, but not on one without a trash, and the stat
    /// costs one call per delete (the design review of 2026-12-06, the
    /// one destructive path that had no look in its own step).
    ///
    /// Not asked when the store already pictures another item at that
    /// name (the person's new item there has a node of its own, and this
    /// one's delete stands), nor when the folder it was in is not on the
    /// disk (nothing can stand in it). And only an item a read would
    /// picture there as the same kind counts (below).
    fn back_at_its_name(
        &mut self,
        env: &mut Env<'_>,
        rec: &NodeRecord,
    ) -> EngineResult<FsResult<Option<NodeId>>> {
        let Some(base) = &rec.synced else {
            return Ok(Ok(None));
        };
        let Some(folder) = base.parent else {
            return Ok(Ok(None));
        };
        let Some(dir) = self.path(folder)? else {
            return Ok(Ok(None));
        };
        let key = key_of_str(&base.name, &self.cfg.volume);
        if self.store.local_child_by_key(folder, &key)?.is_some() {
            return Ok(Ok(None));
        }
        // Only what a read of the folder would picture at this name's
        // key as this kind of item counts (`at_name`): a file or a folder
        // of the base's kind, under a name the ignore rules do not leave
        // out. Anything else there (a symbolic link, a special file, an
        // ignored item, an item of the other kind) never gets a picture
        // at this name by a read, so waiting for one would turn the
        // delete back for ever (the review of this look, blocking); the
        // delete stands, as it did before this look.
        //
        // The ignore rules are judged on the name the disk holds, never
        // on the name asked for. On a volume that takes names as one
        // regardless of case (APFS, NTFS) the stat of `.ds_sTORE` answers
        // with the item held as `.DS_Store`, which a read leaves out:
        // judged on the asked name, that item turned the delete back at
        // every try while no read ever pictured it, a loop without end
        // (simulator seed 71053, E89). And the entry judged is the one
        // whose key is this key, by name, not by file id: a file with
        // hard links has other names in the same folder, and an ignored
        // one of them would let the delete go while the synced file
        // stands at its name (the review of E89, finding 1). Both are
        // `at_name`'s rules now, for every look; its cost is there and in
        // docs/performance.md.
        let asked = LocalName::from_str_nfc(&base.name);
        let back = match self.at_name(env, folder, &dir, &asked)? {
            Ok(held) => held.is_some_and(|held| {
                held.pictured
                    && matches!(
                        (base.kind, &held.meta.kind),
                        (Kind::File, crate::fs::EntryKind::File)
                            | (Kind::Folder, crate::fs::EntryKind::Folder)
                    )
            }),
            Err(e) => return Ok(Err(e)),
        };
        Ok(Ok(back.then_some(folder)))
    }

    fn op_delete_remote(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(r) = rec.remote.clone() else {
            return fail(Fail::replan());
        };
        // Possibly made already (kept over a stop, or answered "not
        // found"): not sent again while the feed is waited for; `fail_op`
        // settles it, or it is planned again on what the feed says.
        if possibly_made(op) && self.awaiting_echo.contains_key(&op.id) {
            return fail(Fail::replan());
        }
        // Planned because the item left the device: if it is there again
        // (the person made it again, or put it back, after the plan), the
        // planner judges it anew and nothing is removed on Hearth.
        if rec.local.is_some() {
            return fail(Fail::replan().rescan(rec.local.as_ref().and_then(|l| l.parent)));
        }
        // And a look at the disk itself, just before the request: the name
        // the item left must still be free (`back_at_its_name`).
        match self.back_at_its_name(env, &rec)? {
            Ok(None) => {}
            Ok(Some(folder)) => return fail(Fail::replan().rescan(Some(folder))),
            Err(e) => return fail(Fail::fs(&e)),
        }
        let Some(cond) = file_condition(op.condition.as_ref()) else {
            return fail(Fail::replan());
        };
        // A 404 here may be the repeat of a delete that had succeeded
        // (8.5), but it removes nothing by itself (6.6 rule 8): the feed's
        // marker does, and `fail_op` has the feed read before anything is
        // planned again.
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        if let Err(e) = self.outside(env)?.remote.delete_file(&r.id, &cond, &epochs) {
            if e.code() == Some(&ErrorCode::KeptFolder) {
                self.drop_kept_delete(op.node)?;
                return fail(Fail::replan());
            }
            return fail(Fail::remote(&e));
        }
        let mut b = vec![Write::DelRemote(op.node), Write::DelSynced(op.node)];
        if rec.local.is_none()
            && self.store.local_children(op.node)?.is_empty()
            && self.store.synced_children(op.node)?.is_empty()
        {
            b.push(Write::DelNode(op.node));
        }
        if let Some(p) = &r.parent
            && let Some(pn) = self.store.node_by_remote(p)?
        {
            b.push(Write::MarkDirty(pn));
        }
        Ok(Outcome::Done(b))
    }

    fn op_delete_remote_folder(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(r) = rec.remote.clone() else {
            return fail(Fail::replan());
        };
        // Possibly made already (kept over a stop, or answered "not
        // found"): not sent again while the feed is waited for; `fail_op`
        // settles it, or it is planned again on what the feed says.
        if possibly_made(op) && self.awaiting_echo.contains_key(&op.id) {
            return fail(Fail::replan());
        }
        // Planned because the item left the device: if it is there again
        // (the person made it again, or put it back, after the plan), the
        // planner judges it anew and nothing is removed on Hearth.
        if rec.local.is_some() {
            return fail(Fail::replan().rescan(rec.local.as_ref().and_then(|l| l.parent)));
        }
        // And a look at the disk itself, just before the request: the name
        // the item left must still be free (`back_at_its_name`).
        match self.back_at_its_name(env, &rec)? {
            Ok(None) => {}
            Ok(Some(folder)) => return fail(Fail::replan().rescan(Some(folder))),
            Err(e) => return fail(Fail::fs(&e)),
        }
        let Some(Condition::UnchangedSince(cursor)) = op.condition.clone() else {
            return fail(Fail::replan());
        };
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        match self
            .outside(env)?
            .remote
            .delete_folder(&r.id, &cursor, &epochs)
        {
            Ok(_) => {}
            Err(e) if e.code() == Some(&ErrorCode::Precondition) => {
                // Something below changed since the cursor: child by child.
                // The condition compares numbers with the mount's cursor,
                // and the device's own writes (a folder it has just made
                // or renamed) are above that cursor until the feed is
                // read. So the feed is read, and the delete planned again
                // from what it shows: in one request if nothing below
                // changed after all, child by child if something did.
                // Until that read, the folder is not asked for again.
                self.split_deletes.insert(op.node);
                self.wake.insert(rec.mount.clone());
                return fail(Fail::remote(&e));
            }
            Err(e) if e.code() == Some(&ErrorCode::KeptFolder) => {
                self.drop_kept_delete(op.node)?;
                return fail(Fail::replan());
            }
            Err(e) => return fail(Fail::remote(&e)),
        }
        // The folder and everything below it left Hearth (its trash): their
        // pictures go, deepest first.
        let mut order = Vec::new();
        let mut stack = vec![(op.node, r.id.clone())];
        while let Some((n, id)) = stack.pop() {
            order.push(n);
            for c in self.store.remote_children(&id)? {
                if let Some(cr) = self.store.node(c)?.and_then(|x| x.remote) {
                    stack.push((c, cr.id));
                }
            }
        }
        let removed: std::collections::BTreeSet<NodeId> = order.iter().copied().collect();
        let others: Vec<OpRow> = self
            .store
            .ops()?
            .into_iter()
            .filter(|o| o.id != op.id)
            .collect();
        let busy = self.nodes_in_flight(&others)?;
        let mut b = Vec::new();
        for n in order.iter().rev() {
            b.push(Write::DelRemote(*n));
            b.push(Write::DelSynced(*n));
        }
        for n in order.iter().rev() {
            let Some(x) = self.store.node(*n)? else {
                continue;
            };
            let kids_ok = self
                .store
                .synced_children(*n)?
                .iter()
                .all(|k| removed.contains(k))
                && self.store.local_children(*n)?.is_empty();
            if x.local.is_none() && kids_ok && !busy.contains(n) {
                b.push(Write::DelNode(*n));
            } else {
                b.push(Write::MarkDirty(*n));
            }
        }
        Ok(Outcome::Done(b))
    }

    // ----- conflict copies (3.5.1) -----

    /// A person's item steps aside under a conflict copy's name.
    ///
    /// The rename and its record are two things, so the name chosen is
    /// written into the operation's row before the rename is asked (its
    /// target; durable before the call, `Engine::outside`). A stop or a
    /// failed call after the rename then leaves a row that says where the
    /// item went, and the step finishes the record from it
    /// (`aside_already_made`). Without that row a read after the cut took
    /// the item under its new name for one the person had renamed, and
    /// the step tried again renamed it a second time: the copy ended
    /// under a second name and no conflict was recorded (found by
    /// `tests::cut_matrix`; the same weakness as E90).
    fn op_aside_local(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(l) = rec.local.clone() else {
            return fail(Fail::replan());
        };
        let (Some(parent), Some(path)) = (l.parent, self.path(op.node)?) else {
            return fail(Fail::replan());
        };
        let Some(dir) = path.parent() else {
            return fail(Fail::replan());
        };
        if let Some(made) = self.aside_already_made(env, op, &l, &dir)? {
            return self.aside_record(env, op, &l, None, &made);
        }
        // The one look (`is_the_pictured_item`). Where the copy is
        // uploaded next, the upload reads the file and stops on content
        // that is not the picture's; where it never is (a share that
        // gives no right to create), nothing reads it again, and a save
        // of equal size with the old time put back would leave the copy
        // recorded with the hash of the content before it.
        let looked = match self.outside(env)?.fs.stat(&path) {
            Ok(Some(m)) => {
                match self.renamed_out_of_its_picture(env, &l)? {
                    Ok(false) => {}
                    Ok(true) => return fail(Fail::replan().rescan(Some(parent))),
                    Err(e) => return fail(Fail::fs(&e)),
                }
                match self.looked_at(env, &l, &path, &m)? {
                    Some(looked) => looked,
                    None => return fail(Fail::replan().rescan(Some(parent))),
                }
            }
            Ok(None) => return fail(Fail::replan().rescan(Some(parent))),
            Err(e) => return fail(Fail::fs(&e)),
        };
        let original = to_nfc(l.name.as_str().unwrap_or_default());
        let Some(name) = self.local_conflict_name(env, parent, &dir, &original, l.mtime_ns)? else {
            return fail(Fail::new(Failure::Retry { after_s: None }));
        };
        let to = dir.join(&LocalName::from_str_nfc(&name));
        // The name it goes to, in the journal before the rename.
        let mut begun = op.clone();
        begun.target_parent = Some(parent);
        begun.target_name = Some(name);
        self.commit(vec![Write::PutOp(begun.clone())])?;
        match looks::rename_looked(self.outside(env)?.fs, looked, &to) {
            Ok(()) => {}
            Err(FsError::Exists) => return fail(Fail::new(Failure::Retry { after_s: None })),
            Err(e) => return fail(Fail::fs(&e).rescan(Some(parent))),
        }
        self.aside_record(env, &begun, &l, Some(&path), &to)
    }

    /// Where an earlier try of this step aside put the item, when its
    /// rename was made and its record was not: the row names the copy's
    /// name (`op_aside_local`), and the item itself
    /// (`is_the_pictured_item_after_its_rename`) stands under it, with
    /// nothing left at the name it had, or pictured there already by a
    /// read that came between. `None` when no rename was made (no name in
    /// the row, the item still at its name, or something else under the
    /// copy's name): the step then runs from its look.
    fn aside_already_made(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        l: &LocalRow,
        dir: &LocalPath,
    ) -> EngineResult<Option<LocalPath>> {
        let (Some(folder), Some(name)) = (op.target_parent, &op.target_name) else {
            return Ok(None);
        };
        if l.parent != Some(folder) {
            return Ok(None);
        }
        let to = dir.join(&LocalName::from_str_nfc(name));
        let key = key_of_str(name, &self.cfg.volume);
        let pictured_there = l.key == key;
        if !pictured_there {
            // Still pictured at its old name: the rename was made only if
            // nothing is there now. And a read that took what stands
            // under the copy's name for another item has given it a
            // picture of its own: two pictures never take one name, so
            // the step runs from its look and that read's answer stands.
            let old = dir.join(&l.name);
            if !matches!(self.outside(env)?.fs.stat(&old), Ok(None))
                || self.store.local_child_by_key(folder, &key)?.is_some()
            {
                return Ok(None);
            }
        }
        let Some(m) = self.outside(env)?.fs.stat(&to).ok().flatten() else {
            return Ok(None);
        };
        Ok(self
            .is_the_pictured_item_after_its_rename(env, l, &to, &m)?
            .then_some(to))
    }

    /// The record of a step aside whose rename is made: the item's
    /// picture under the copy's name and the conflict's row, once the
    /// rename is durable. `from` is the name it left, when this step made
    /// the rename; after a cut it is not known any more (a read may have
    /// moved the picture already), and a folder is then read through
    /// instead of following the watcher's news of its old name.
    fn aside_record(
        &mut self,
        env: &mut Env<'_>,
        op: &OpRow,
        l: &LocalRow,
        from: Option<&LocalPath>,
        to: &LocalPath,
    ) -> EngineResult<Outcome> {
        let (Some(parent), Some(name)) = (l.parent, op.target_name.clone()) else {
            return fail(Fail::replan());
        };
        // Not yet recorded under its new name: a failed flush leaves the
        // node at its old name in the store, and the operation's row says
        // where the item is (E28).
        if let Err(e) = flush_rename(self.outside(env)?, from.unwrap_or(to), to) {
            // The rename is made: the folder is read whatever the refusal
            // was, or the tree keeps the old name (E141).
            self.scan_queue.entry(parent).or_insert(false);
            return fail(Fail::fs(&e));
        }
        let mut nl = l.clone();
        nl.name = LocalName::from_str_nfc(&name);
        nl.key = key_of_str(&name, &self.cfg.volume);
        // Unless the look after the rename shows a birth time, the
        // folder is one known by its number alone.
        let mut found_birth = None;
        if let Ok(Some(m)) = self.outside(env)?.fs.stat(to) {
            nl.ctime_ns = m.ctime_ns;
            nl.mtime_ns = m.mtime_ns;
            nl.file_id = m.file_id;
            if l.kind == Kind::File {
                nl.size = m.size;
            }
            found_birth = m.birth_ns;
        }
        hash_only_for_what_it_was_read_from(l, &mut nl);
        self.read_a_folder_known_by_its_number_alone(l, found_birth);
        if l.kind == Kind::Folder {
            match from {
                // News of a change in it told under its old name is read
                // where it is now (`moved`).
                Some(from) => self.note_folder_moved_by_the_engine(from, op.node),
                None => {
                    self.scan_queue.insert(op.node, true);
                }
            }
        }
        let cid = self.alloc_conflict();
        let copy_hash = nl.hash;
        Ok(Outcome::Done(vec![
            Write::PutLocal(nl),
            Write::PutConflict(ConflictRow {
                id: cid,
                node: op.node,
                copy: op.node,
                hash: copy_hash,
                name,
                at_ns: env.clock.now_ns(),
            }),
        ]))
    }

    // The request's checks in their order, each with its reason.
    #[allow(clippy::too_many_lines)]
    fn op_aside_remote(&mut self, env: &mut Env<'_>, op: &OpRow) -> EngineResult<Outcome> {
        let Some(rec) = self.rec(op.node)? else {
            return fail(Fail::replan());
        };
        let Some(r) = rec.remote.clone() else {
            return fail(Fail::replan());
        };
        // The rename was asked for before and its record was lost (a stop
        // between Hearth's answer and the batch that records it), and
        // Hearth holds the entry under the copy's name, which the row
        // names: by this step's own request, whose answer or whose echo
        // in the feed put it into the picture. The record is finished
        // from the row. Without it the file stood under its conflict
        // copy's name on every device and no conflict was recorded for
        // it (I9; found by the cut matrix once it compared the
        // conflicts).
        if let Some(asked) = &op.target_name
            && r.name == *asked
        {
            let mut b = Vec::new();
            let recorded = self
                .store
                .conflicts()?
                .iter()
                .any(|c| c.copy == op.node && c.name == *asked);
            if !recorded {
                let cid = self.alloc_conflict();
                b.push(Write::PutConflict(ConflictRow {
                    id: cid,
                    node: op.node,
                    copy: op.node,
                    hash: r.hash,
                    name: asked.clone(),
                    at_ns: env.clock.now_ns(),
                }));
            }
            b.push(Write::MarkDirty(op.node));
            return Ok(Outcome::Done(b));
        }
        let (Some(parent), Some(cond)) = (r.parent.clone(), file_condition(op.condition.as_ref()))
        else {
            return fail(Fail::replan());
        };
        // The folder that takes its name must be the share's still, not one
        // in a folder of the person's own at the share's place (E146).
        if let Some(f) = self.not_the_mounts_folder(env, op, op.node)? {
            return fail(f);
        }
        let taken: std::collections::BTreeSet<String> = self
            .store
            .remote_children(&parent)?
            .into_iter()
            .filter_map(|c| {
                self.store
                    .node(c)
                    .ok()
                    .flatten()
                    .and_then(|x| x.remote)
                    .map(|x| x.name)
            })
            .collect();
        let at = hearth_mtime_ns(r.mtime_us, env.clock.now_ns());
        let local = at.div_euclid(1_000_000_000) + i64::from(env.clock.utc_offset_s(at));
        let max = self.name_limit();
        let mut name = None;
        for k in 1..1000 {
            match conflict_name(&r.name, &self.device, local, k, max) {
                Some(n) if !taken.contains(&n) => {
                    name = Some(n);
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
        let Some(name) = name else {
            return fail(Fail::new(Failure::Retry { after_s: None }));
        };
        // The copy's name goes into the row before the request, as a
        // step aside on the disk writes it before its rename: the row is
        // durable before the request leaves (`outside`), and says after a
        // cut what this step asked Hearth for.
        if op.target_name.as_deref() != Some(name.as_str()) {
            let mut named = op.clone();
            named.target_name = Some(name.clone());
            self.commit(vec![Write::PutOp(named)])?;
        }
        let req = MoveRequest {
            parent,
            name: name.clone(),
            condition: MoveCondition::File(cond),
        };
        let Some(epochs) = self.write_epochs(op)? else {
            return fail(Fail::replan());
        };
        match self.outside(env)?.remote.move_entry(&r.id, &req, &epochs) {
            Ok(entry) => {
                if let Some(out) = Self::answer_changed_kind(&rec, &entry) {
                    return Ok(out);
                }
                let mut b = Vec::new();
                if !self.remote_answer_writes(&rec, &entry, &mut b)? {
                    return fail(Fail::replan());
                }
                let cid = self.alloc_conflict();
                b.push(Write::PutConflict(ConflictRow {
                    id: cid,
                    node: op.node,
                    copy: op.node,
                    hash: r.hash,
                    name,
                    at_ns: env.clock.now_ns(),
                }));
                Ok(Outcome::Done(b))
            }
            Err(e) => fail(Fail::remote(&e)),
        }
    }
}
