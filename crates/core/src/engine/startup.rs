//! Start-up: the root guard, recovery of operations a crash interrupted,
//! the downloads caught between their swap and its check, then Hearth's
//! hello and the instance check (docs/sync.md 3.10, 3.11).
//!
//! The order is an invariant: nothing before the hello makes a request,
//! so a replaced file that waited under its temporary name when the
//! device stopped is at a real name (its conflict copy's) or taken away
//! before the device asks Hearth anything (R24 (d)).
//!
//! `.hearthsync/recovered/` is the one place of the engine's that keeps a
//! content (R52): what a crash and a lost database left in the temporary
//! places, which may be the person's newest work. A file is moved there,
//! never copied, recorded and listed `recovered`, and never removed by the
//! engine. A start also moves what an older engine's holding area
//! (`.hearthsync/held/`) holds into it, listed once, and takes stock of it:
//! a file the person took away loses its row and listing, and a file with
//! no row (the database was lost) gets one.
//!
//! Recovery looks at the world, never trusts the journal alone. The rule
//! that keeps it small: an operation is kept across a restart only where
//! starting over would redo a transfer or leave a file in an in-between
//! place (a download's temp file, an upload session, a swap or a two-step
//! rename half done), or where a write to Hearth may have been made with
//! its answer lost (a one-request upload, a folder's creation, a move):
//! those are kept as possibly sent, and their steps settle what Hearth
//! holds before anything else (contract 8.5), so the device's own write
//! is never taken for somebody else's. Every other operation is dropped and its node marked
//! dirty: the three pictures still say what is to be done, and every
//! remote write is safe to plan again because it carries its condition
//! (an earlier attempt that did succeed shows up in the feed, and the
//! planner then finds both sides already agree).

use super::{Engine, EngineResult, PauseReason, Stage};
use crate::env::Env;
use crate::fs::{FsError, layout};
use crate::ids::{Kind, NodeId};
use crate::names::NameKey;
use crate::store::Batch;
use crate::store::{MetaKey, Store, Write};
use crate::tree::{OpKind, OpState};
use std::collections::{BTreeMap, BTreeSet};

/// How many writes the rebuild of the name keys commits at once
/// (`Engine::name_keys_for_these_rules`): a few megabytes of rows in
/// memory, and a hundred commits for a million changed rows.
const KEY_REBUILD_CHUNK: usize = 10_000;

/// A key no name can have (a name never holds NUL), unique to its node:
/// where a row waits while the keys of its folder are exchanged
/// (`Engine::name_keys_of_folder`). A crash leaves it to the next start's
/// rebuild, which gives the row its key.
fn parking_key(n: NodeId) -> NameKey {
    NameKey(format!("\0{}", n.0))
}

/// What `Engine::volume_at_start` found.
enum VolumeAtStart {
    /// The facts differ from the stored ones: the engine is paused.
    Changed,
    /// As stored: nothing to write.
    AsStored,
    /// This record to be stored (`MetaKey::VolumeFacts`), once the root
    /// is found to be this store's.
    ToRecord(String),
}

impl<S: Store> Engine<S> {
    /// Hearth's hello: the contract version and the instance.
    pub(super) fn start_hello(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        // Offline at start: the hello waits for its backoff like any other
        // request, instead of being sent again at every step.
        if self
            .remote_retry_at
            .is_some_and(|t| t > self.timeline.now(env.clock))
        {
            return Ok(false);
        }
        let hello = match self.outside(env)?.remote.hello() {
            Ok(h) => h,
            Err(e) => {
                // Offline at start: tried again after a backoff (3.10,
                // "retry soon"). Nothing else runs meanwhile, the disk's
                // side included: the start's stages run in order (root,
                // journal, the replaced file's window, hello), and the
                // scan comes after them (review note 23).
                if !self.remote_unreachable(env, &e) {
                    return Ok(true);
                }
                return Ok(false);
            }
        };
        if hello.api_min > 1 || hello.api_max < 1 {
            self.pause = Some(PauseReason::ApiVersion);
            return Ok(true);
        }
        match self.store.meta(MetaKey::InstanceId)? {
            Some(was) if was != hello.instance_id => {
                self.pause = Some(PauseReason::InstanceChanged {
                    was,
                    now: hello.instance_id.clone(),
                });
                return Ok(true);
            }
            Some(_) => {}
            None => self.commit(vec![Write::PutMeta(
                MetaKey::InstanceId,
                hello.instance_id.clone(),
            )])?,
        }
        self.hello = Some(hello);
        self.remote_retry_at = None;
        self.remote_attempt = 0;
        self.stage = Stage::Running;
        Ok(true)
    }

    /// The root guard (3.11): the marker and the volume must be the ones
    /// set up. A first start writes them; a start with a lost database
    /// adopts the marker it finds (I12).
    pub(super) fn start_root(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        self.load_counters()?;
        self.load_refused()?;
        let record = match self.volume_at_start(env)? {
            VolumeAtStart::Changed => return Ok(true),
            VolumeAtStart::AsStored => None,
            VolumeAtStart::ToRecord(record) => Some(record),
        };
        if !self.root_is_ours(env)? {
            return Ok(true);
        }
        if let Some(record) = record {
            self.commit(vec![Write::PutMeta(MetaKey::VolumeFacts, record)])?;
        }
        self.name_keys_for_these_rules()?;
        for dir in [
            layout::engine_dir(),
            layout::tmp_dir(),
            layout::recovered_dir(),
        ] {
            match super::exec::mkdir_durably(self.outside(env)?, &dir) {
                Ok(()) | Err(FsError::Exists) => {}
                Err(_) => {
                    self.pause = Some(PauseReason::RootUnavailable);
                    return Ok(true);
                }
            }
        }
        self.take_stock_of_recovered(env)?;
        self.stage = Stage::Recover;
        Ok(true)
    }

    /// The stored name keys, built by this start's rules (`MetaKey::NameKeys`):
    /// where the stored rule is another (or none), every local row's key
    /// is built again before the scan or a plan reads a row by key, folder
    /// by folder (`name_keys_of_folder`), and the rule is stored last.
    ///
    /// In chunks (`KEY_REBUILD_CHUNK` writes a commit, each made durable
    /// before the next is built), so the memory it
    /// takes is bounded whatever the tree (one batch of every changed row
    /// was over 300 MB at a million files, against the plan's 7.9 peak of
    /// 400 MB: the ninth review's F6). Every chunk leaves the store
    /// consistent (each folder's keys unique), and a crash between two
    /// leaves the rule unstored: the stored one is taken away in the first
    /// chunk, so the next start, whatever its rules, builds the keys again
    /// and finishes (a row already built is left as it is). I11, I12.
    ///
    /// Cost: two reads of every node (its own, and as its folder's child)
    /// and a third of each whose key changes, once per change of rule;
    /// nothing at any other start but the read of one meta value. Measured
    /// at a million rows in docs/performance.md.
    fn name_keys_for_these_rules(&mut self) -> EngineResult<()> {
        let rule = self.cfg.volume.key_rule();
        let stored = self.store.meta(MetaKey::NameKeys)?;
        if stored.as_deref() == Some(rule.as_str()) {
            return Ok(());
        }
        let mut pending = Vec::new();
        if stored.is_some() {
            pending.push(Write::DelMeta(MetaKey::NameKeys));
        }
        // The nodes this rebuild let go of (`let_go_of_local_below`). The
        // store does not see the writes still waiting in the chunk, so a
        // folder let go of still reads as held there: walked on, its
        // children were keyed again after their let-go, a local row put
        // back under a folder with none, and every start after failed on
        // the store's unique key (the tenth review, F2).
        let mut gone = BTreeSet::new();
        for n in self.store.all_nodes()? {
            if gone.contains(&n) {
                continue;
            }
            let Some(local) = self.store.node(n)?.and_then(|r| r.local) else {
                continue;
            };
            // The sync root: alone at its level, no other name to meet.
            if local.parent.is_none()
                && let Some(key) = crate::names::name_key(&local.name, &self.cfg.volume)
                && key != local.key
            {
                let mut local = local.clone();
                local.key = key;
                self.rebuild_write(&mut pending, Write::PutLocal(local))?;
            }
            if local.kind == Kind::Folder {
                self.name_keys_of_folder(n, &mut pending, &mut gone)?;
            }
        }
        pending.push(Write::PutMeta(MetaKey::NameKeys, rule));
        self.commit_now(pending)
    }

    /// The keys of one folder's local rows, built again by this start's
    /// rules (`name_keys_for_these_rules`), written in an order that keeps
    /// the folder's keys unique after every write, so a chunk may end
    /// anywhere:
    ///
    /// 1. Where several rows meet one new key (two names the old rule kept
    ///    apart and this one takes as one: a raise of the Unicode version,
    ///    or rows that outlived their files), one is kept by the scanner's
    ///    own rule (`scan_folder`: one with an operation in the journal,
    ///    else the synced one, else the one NFC on disk, else the first by
    ///    bytes), and every other row lets go of its local picture and its
    ///    base, and so does everything below it, deepest first. Its file is
    ///    read again by the scan, which lists the second spelling (I10),
    ///    and what Hearth has of it comes down as Hearth's new item, which
    ///    meets the name held and is listed too: nothing is deleted on
    ///    either side, nothing is placed twice. Failing the whole start on
    ///    the store's unique key instead stopped every start for good (the
    ///    ninth review's F5).
    /// 2. Where a row's new key is another row's old one (a swap of keys a
    ///    new rule could make), every changed row of the folder first
    ///    moves to a parking key no name can have (`parking_key`), then to
    ///    its new key.
    /// 3. Otherwise each changed row takes its new key.
    ///
    /// `gone` holds every node the rebuild has let go of so far, and gains
    /// those this folder lets go of.
    fn name_keys_of_folder(
        &mut self,
        folder: NodeId,
        pending: &mut Batch,
        gone: &mut BTreeSet<NodeId>,
    ) -> EngineResult<()> {
        // (node, old key, new key) of each child the scanner could key; a
        // name that is not UTF-8 never has a row.
        let mut rows: Vec<(NodeId, NameKey, NameKey)> = Vec::new();
        for c in self.store.local_children(folder)? {
            if let Some(l) = self.store.node(c)?.and_then(|r| r.local)
                // One that lost its name to another item keeps none: the
                // start's scan finds it or misses it (`Engine::displace`).
                && !super::scan::is_displaced_key(&l.key)
                && let Some(new) = crate::names::name_key(&l.name, &self.cfg.volume)
            {
                rows.push((c, l.key, new));
            }
        }
        let mut by_new: BTreeMap<&NameKey, Vec<NodeId>> = BTreeMap::new();
        for (n, _, new) in &rows {
            by_new.entry(new).or_default().push(*n);
        }
        let mut let_go = BTreeSet::new();
        for (_, mut met) in by_new.into_iter().filter(|(_, v)| v.len() > 1) {
            let mut ranked = Vec::with_capacity(met.len());
            for n in met.drain(..) {
                ranked.push((self.kept_first(n)?, n));
            }
            ranked.sort();
            let_go.extend(ranked.into_iter().skip(1).map(|(_, n)| n));
        }
        for &n in &let_go {
            self.let_go_of_local_below(n, pending, gone)?;
        }
        let changed: Vec<(NodeId, NameKey, NameKey)> = rows
            .into_iter()
            .filter(|(n, old, new)| old != new && !let_go.contains(n))
            .collect();
        let old_keys: BTreeSet<&NameKey> = changed.iter().map(|(_, old, _)| old).collect();
        if changed.iter().any(|(_, _, new)| old_keys.contains(new)) {
            for (n, _, _) in &changed {
                self.rekey(*n, parking_key(*n), pending)?;
            }
        }
        for (n, _, new) in changed {
            self.rekey(n, new, pending)?;
        }
        Ok(())
    }

    /// Where a row stands in the scanner's order of which spelling keeps
    /// the name (`name_keys_of_folder`): lower is kept.
    fn kept_first(&self, n: NodeId) -> EngineResult<(bool, bool, bool, Vec<u8>)> {
        let rec = self.store.node(n)?;
        let name = rec
            .as_ref()
            .and_then(|r| r.local.as_ref())
            .map_or_default(|l| l.name.0.clone());
        let nfc = std::str::from_utf8(&name).is_ok_and(unicode_normalization::is_nfc);
        Ok((
            self.store.ops_of_node(n)?.is_empty(),
            rec.is_none_or(|r| r.synced.is_none()),
            !nfc,
            name,
        ))
    }

    /// A row's local picture and base let go, and those of everything
    /// below it, deepest first (a row's folder always has its own while
    /// the row has one: the store's promise, kept at every write), each
    /// node marked to be planned again. Each is added to `gone`, so that
    /// the rest of the rebuild keys nothing below it.
    fn let_go_of_local_below(
        &mut self,
        top: NodeId,
        pending: &mut Batch,
        gone: &mut BTreeSet<NodeId>,
    ) -> EngineResult<()> {
        let mut order = Vec::new();
        let mut stack = vec![top];
        while let Some(n) = stack.pop() {
            order.push(n);
            stack.extend(self.store.local_children(n)?);
        }
        for n in order.into_iter().rev() {
            gone.insert(n);
            self.rebuild_write(pending, Write::DelLocal(n))?;
            self.rebuild_write(pending, Write::DelSynced(n))?;
            self.rebuild_write(pending, Write::MarkDirty(n))?;
        }
        Ok(())
    }

    /// A row's local picture under another key (`name_keys_of_folder`):
    /// the row as the store holds it, which differs from one a write
    /// still waiting in the chunk makes (a parking key) by its key alone.
    fn rekey(&mut self, n: NodeId, key: NameKey, pending: &mut Batch) -> EngineResult<()> {
        if let Some(mut l) = self.store.node(n)?.and_then(|r| r.local) {
            l.key = key;
            self.rebuild_write(pending, Write::PutLocal(l))?;
        }
        Ok(())
    }

    /// One write of the rebuild of the keys, committed with the others
    /// once `KEY_REBUILD_CHUNK` are waiting, and made durable at once: the
    /// durability boundary keeps every node and place a batch wrote until
    /// the next flush, and with no call to the outside between the chunks
    /// that was the whole tree again (305 MB at a million rows, the first
    /// measurement of the chunks: docs/performance.md).
    fn rebuild_write(&mut self, pending: &mut Batch, w: Write) -> EngineResult<()> {
        pending.push(w);
        if pending.len() >= KEY_REBUILD_CHUNK {
            self.commit_now(std::mem::take(pending))?;
        }
        Ok(())
    }

    /// The volume's facts at a start (docs/sync.md 3.8; docs/core-design.md,
    /// "The volume probe"): the facts the host measured for this start
    /// (`Config::volume`) against those stored with the root.
    ///
    /// - Stored and different, on the facts both records hold: the engine
    ///   pauses (`PauseReason::VolumeChanged`, each change named). Nothing
    ///   is written; the stored facts stay until the person sets the root
    ///   up again (`confirm_replaced_root`).
    /// - Stored and the same: nothing to do, unless the stored record is
    ///   of an older question set, which is then replaced by this one.
    /// - None stored (a first start, a database of schema 16 or older, a
    ///   lost database): this start's are recorded.
    ///
    /// A root that cannot be read is no answer here: the root guard that
    /// follows pauses for it (I6), and nothing is recorded.
    fn volume_at_start(&mut self, env: &mut Env<'_>) -> EngineResult<VolumeAtStart> {
        if self.outside_to_read_root(env)?.fs.read_marker().is_err() {
            return Ok(VolumeAtStart::AsStored);
        }
        let facts = self.cfg.volume.facts();
        let now = facts.record();
        Ok(match self.store.meta(MetaKey::VolumeFacts)? {
            Some(stored) => {
                let changes = facts.changes_from(&stored);
                if !changes.is_empty() {
                    self.pause = Some(PauseReason::VolumeChanged(changes));
                    VolumeAtStart::Changed
                } else if stored == now {
                    VolumeAtStart::AsStored
                } else {
                    VolumeAtStart::ToRecord(now)
                }
            }
            None => VolumeAtStart::ToRecord(now),
        })
    }

    /// What `.hearthsync/recovered/` holds, at a start (R52): an older
    /// engine's holding area is moved into it, each file listed once with
    /// the original place that area recorded; a row whose file the person
    /// has taken away goes with its listing; a file there with no row (the
    /// database was lost since) is recorded and listed. Nothing is ever
    /// removed or overwritten; a disk call that fails leaves things as they
    /// are for the next start.
    fn take_stock_of_recovered(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let rows = self.store.recovered()?;
        if let Ok(old) = files_below(self.outside(env)?, &layout::old_held_dir()) {
            for (path, _) in old {
                let row = rows.iter().find(|r| r.place == path);
                let original = row.map_or_else(|| path.clone(), |r| r.original.clone());
                self.hold_recovered(
                    env,
                    &path,
                    original,
                    row.map(|r| r.id),
                    "kept by an older version of sync in its holding area; moved here",
                )?;
            }
            remove_empty_folders(self.outside(env)?, &layout::old_held_dir());
        }
        let mut b = Vec::new();
        for r in self.store.recovered()? {
            if matches!(self.outside(env)?.fs.stat(&r.place), Ok(None)) {
                b.push(Write::DelRecovered(r.id));
                b.push(Write::DelProblem(crate::tree::Subject::Path(r.place)));
            }
        }
        self.commit(b)?;
        // Stopped after such a rename: what is left to do comes first.
        let moved = self.old_copies_to_look_through()?;
        if !moved.is_empty() {
            self.old_copy_look_ns = Some(0);
        }
        // Also when none is left: a place of the old root, replaced since,
        // held everything up for good.
        self.old_copies_unflushed = moved.into_iter().map(|r| r.place).collect();
        let known: std::collections::BTreeSet<crate::names::LocalPath> = self
            .store
            .recovered()?
            .into_iter()
            .map(|r| r.place)
            .collect();
        let Ok(found) = files_below(self.outside(env)?, &layout::recovered_dir()) else {
            return Ok(());
        };
        // The recovered file's date is a wall date; its listing's time is
        // the timeline's (`timeline`).
        let date = env.clock.now_ns();
        let now = self.timeline.now(env.clock);
        for (path, meta) in found {
            // Its own row, or that of the folder it was kept with.
            if known.iter().any(|k| path.0.starts_with(&k.0)) {
                continue;
            }
            let id = self.alloc_recovered();
            let hash =
                super::scan::read_hash(self.outside(env)?, &path, meta.size, self.cfg.range_size)
                    .ok();
            let w = vec![
                Write::PutRecovered(crate::tree::RecoveredRow {
                    id,
                    original: path.clone(),
                    place: path.clone(),
                    hash,
                    size: meta.size,
                    at_ns: date,
                }),
                self.problem_write(
                    crate::tree::Subject::Path(path),
                    crate::tree::ProblemKind::Recovered,
                    "kept by sync after a crash; its record was lost with the database".into(),
                    now,
                )?,
            ];
            self.commit(w)?;
        }
        Ok(())
    }

    /// Checks (and on a first start, writes) the root marker and volume.
    /// False when the root is not available: the engine is then paused.
    pub(super) fn root_is_ours(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let Ok(found) = self.outside_to_read_root(env)?.fs.read_marker() else {
            self.pause = Some(PauseReason::RootUnavailable);
            return Ok(false);
        };
        let Ok(volume) = self
            .outside_to_read_root(env)?
            .fs
            .volume()
            .map(|v| v.to_string())
        else {
            self.pause = Some(PauseReason::RootUnavailable);
            return Ok(false);
        };
        let stored = self.store.meta(MetaKey::RootMarker)?;
        let stored_volume = self.store.meta(MetaKey::Volume)?;
        match (stored, found) {
            (Some(s), Some(f)) if s == f && stored_volume.as_deref() == Some(volume.as_str()) => {
                let tag = self.session_tag_write(env)?;
                if !tag.is_empty() {
                    self.commit(tag)?;
                }
                Ok(true)
            }
            (Some(_), _) => {
                self.pause = Some(PauseReason::RootUnavailable);
                Ok(false)
            }
            (None, Some(f)) => {
                // A lost database (I12): the mounts of the first answer
                // after it are the ones whose folders may be taken for
                // being the same as on Hearth (Q1).
                let mut tag = self.session_tag_write(env)?;
                tag.push(Write::PutMeta(MetaKey::RootMarker, f));
                tag.push(Write::PutMeta(MetaKey::Volume, volume));
                tag.push(Write::PutMeta(MetaKey::LostDatabaseMounts, String::new()));
                self.commit(tag)?;
                Ok(true)
            }
            (None, None) => {
                let marker = format!(
                    "{:016x}{:016x}",
                    env.random.next_u64(),
                    env.random.next_u64()
                );
                if self.outside(env)?.fs.write_marker(&marker).is_err() {
                    self.pause = Some(PauseReason::RootUnavailable);
                    return Ok(false);
                }
                let mut tag = self.session_tag_write(env)?;
                tag.push(Write::PutMeta(MetaKey::RootMarker, marker));
                tag.push(Write::PutMeta(MetaKey::Volume, volume));
                self.commit(tag)?;
                Ok(true)
            }
        }
    }

    /// The write that gives a store its upload session tag
    /// (`MetaKey::SessionTag`), drawn at random, when it has none yet:
    /// at its first start, in the batch that records the root, or at the
    /// first start after a replaced root was confirmed for a store that
    /// never had one. Empty when the store has its tag, which is never
    /// changed.
    fn session_tag_write(&self, env: &mut Env<'_>) -> EngineResult<Vec<Write>> {
        if self.store.meta(MetaKey::SessionTag)?.is_some() {
            return Ok(Vec::new());
        }
        let tag = format!("{:016x}", env.random.next_u64());
        Ok(vec![Write::PutMeta(MetaKey::SessionTag, tag)])
    }

    /// An interrupted circle written by a run before E103 still has
    /// every member's row: it is given the one row it keeps
    /// (`interrupted_keeping_its_first_member`), into `batch`. True when
    /// `op` was such a one and has been replaced.
    fn interrupted_with_old_rows(
        &mut self,
        op: &crate::tree::OpRow,
        batch: &mut Vec<Write>,
    ) -> EngineResult<bool> {
        if op.kind != OpKind::SwapRemote || op.state != OpState::Interrupted {
            return Ok(false);
        }
        let members = self.store.swap_members(op.id)?;
        if members.len() < 2 {
            return Ok(false);
        }
        self.interrupted_keeping_its_first_member(op, &members[0], batch);
        Ok(true)
    }

    /// Recovery of every operation in the journal, then a full scan.
    // Each case keeps the reason written beside it.
    #[allow(clippy::match_same_arms)]
    pub(super) fn start_recover(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let mut batch = Vec::new();
        for op in self.store.ops()? {
            let keep = match (op.kind, op.state) {
                // A download's bytes so far are kept (I11: no completed
                // transfer redone); a swap half done is finished by its
                // own step, which looks at the file ids first.
                (
                    OpKind::Download,
                    OpState::Transferring
                    | OpState::Verified
                    | OpState::Swapping
                    | OpState::Swapped
                    | OpState::Restoring,
                ) => true,
                // An upload session is asked for its status and resumed.
                (
                    OpKind::Upload | OpKind::UploadNew,
                    OpState::Transferring | OpState::Finishing,
                ) => true,
                // An upload in one request may have reached Hearth before
                // the stop. It is kept, marked as possibly sent: if the
                // file is as it was, the request is simply made again
                // (8.5 says what its answer means); if it changed since,
                // what Hearth holds is settled first (`settle_own_upload`).
                (OpKind::Upload | OpKind::UploadNew, OpState::Planned) => true,
                // So may a folder's creation or a move on Hearth: dropped
                // and planned again from the pictures, the folder made
                // would come back as somebody else's after the person
                // removed it, and the move would be Hearth's to win over
                // a rename made since (3.5, C). Kept, marked as possibly
                // sent, their steps settle what Hearth holds first (8.5).
                (OpKind::MkdirRemote | OpKind::MoveRemote, OpState::Planned) => true,
                // And a removal on Hearth: dropped, it was taken for
                // somebody else's when the feed told of it, and a folder
                // the person had made again under that name went too
                // (E119). Kept only to be settled: it is not sent again,
                // and one that had not reached Hearth is planned again.
                (OpKind::DeleteRemote | OpKind::DeleteRemoteFolder, OpState::Planned) => true,
                // An upload being given up: its session is aborted before
                // its node is planned again (R26). A download given up
                // whose temp file's removal is not yet durable clears it
                // first (E29).
                (OpKind::Upload | OpKind::UploadNew | OpKind::Download, OpState::Aborting) => true,
                // A removal's rename to its temporary name, its trash step
                // or its put back, or a two-step rename, may be half done:
                // their steps look before acting.
                (OpKind::DeleteLocal | OpKind::MoveLocal, _) => true,
                // A step aside whose name is in its row may have renamed
                // the item and not recorded it: its step looks, and
                // finishes the record (`op_aside_local`).
                (OpKind::ConflictAsideLocal, _) if op.target_name.is_some() => true,
                // A step aside on Hearth whose copy's name is in its row may
                // have been made there and not recorded: its step finds the
                // entry under that name and finishes the record
                // (`op_aside_remote`).
                (OpKind::ConflictAsideRemote, _) if op.target_name.is_some() => true,
                // A circle carried through on Hearth is finished or undone,
                // never dropped with a member under the transient name: its
                // members are fetched by id before their next moves (R53
                // point 5).
                (OpKind::SwapRemote, _) => true,
                _ => false,
            };
            if keep {
                // Retry at once after a restart.
                let mut op = op;
                op.next_try_ns = None;
                // The bytes of a download so far are flushed only at its
                // end, so a power cut may have lost some that its progress
                // counts. Hearth's hash finds that at the check (the
                // remote picture's, read then); a file whose hash Hearth
                // does not know, as planned or as held now, has no check,
                // so its transfer starts again from its first byte
                // (review note 26, I5).
                let unchecked = op.expect_hash.is_none()
                    || self
                        .store
                        .node(op.node)?
                        .and_then(|r| r.remote)
                        .is_none_or(|r| r.hash.is_none());
                if op.kind == OpKind::Download
                    && op.state == OpState::Transferring
                    && unchecked
                    && let Some(mut t) = self.store.transfer(op.id)?
                    && t.done > 0
                {
                    t.done = 0;
                    batch.push(Write::PutTransfer(t));
                }
                if matches!(
                    op.kind,
                    OpKind::Upload | OpKind::UploadNew | OpKind::MkdirRemote | OpKind::MoveRemote
                ) && op.state == OpState::Planned
                {
                    op.attempt = op.attempt.max(1);
                    // Hearth may still be at work on it (E153).
                    let sent = self.store.node(op.node)?.and_then(|r| r.local);
                    let now = self.timeline.now(env.clock);
                    self.note_unanswered(&mut op, sent.as_ref(), now);
                }
                if matches!(op.kind, OpKind::DeleteRemote | OpKind::DeleteRemoteFolder) {
                    op.attempt = op.attempt.max(1);
                    self.awaiting_echo.insert(op.id, self.ids.round);
                }
                if self.interrupted_with_old_rows(&op, &mut batch)? {
                    continue;
                }
                if op.kind == OpKind::SwapRemote {
                    for mut m in self.store.swap_members(op.id)? {
                        if m.at != crate::tree::SwapAt::Elsewhere && !m.verify {
                            m.verify = m.step == crate::tree::SwapStep::Move;
                            batch.push(Write::PutSwapMember(m));
                        }
                    }
                }
                batch.push(Write::PutOp(op));
            } else if !Self::downloaded_temp_cleared(self.outside(env)?, &op) {
                // A temp file of a download that had not started, whose
                // removal could not be made durable: the operation stays
                // until it is (E29).
                let mut op = op;
                op.state = OpState::Aborting;
                op.next_try_ns = None;
                batch.push(Write::PutOp(op));
            } else {
                batch.push(Write::DelOp(op.id));
                batch.push(Write::MarkDirty(op.node));
            }
        }
        self.listed_items_at_start(&mut batch)?;
        self.commit(batch)?;
        // Files in the temp folder that no operation names are taken in
        // once the mounts are known (`adopt_orphan_temps`).
        self.orphan_temps_pending = true;
        self.stage = Stage::Window;
        self.mounts_stale = true;
        self.queue_full_scan();
        let now = self.timeline.now(env.clock);
        self.next_rescan_ns = Some(now + super::secs(self.cfg.rescan_interval_s));
        self.next_problem_retry_ns = Some(now + super::secs(self.cfg.problem_retry_s));
        // The space timer is due at once: it is memory, and for an item
        // listed as waiting for space the plan made above measures only
        // where it is a download again. Where it is not (the item now
        // waits for another's name), nothing measured after a start and
        // the listing stood for good. With nothing so listed the timer
        // stops at its first look, without a call of the disk
        // (`check_space`).
        self.next_space_check_ns = Some(now);
        // R46 across a start: an item listed for a lock, a full quota or a
        // scan is tried a whole period after its own refusal (the
        // listing's `last_ns`), as before the start, not only at the first
        // tick a period after the start (review 2026-11-30 delta, G9). A
        // lock's `until` within a period is kept in the listing's time
        // (`problem_write`), so its retry falls due at that end here too
        // (the fifteenth review's F3).
        let due = self.slow_retries_due(now, false)?;
        self.commit(due)?;
        Ok(true)
    }

    /// Every listed item is planned again at a start: what the engine
    /// kept in memory about why it waits (the node holding its name, an
    /// owner's full quota) is gone, and the plan finds it again. Not an
    /// item listed for a lock, a full quota or a scan Hearth could not
    /// make (R46's slow retry): its write went out and was refused,
    /// nothing Hearth can tell says the refusal is over, and planning it
    /// now would send the same write again with no news between (E23;
    /// review 2026-11-29 delta, F3). It waits, durably listed, for the
    /// slow timer's period from this start, or for a change of the item
    /// on either side, as it did before the start.
    fn listed_items_at_start(&mut self, batch: &mut Vec<Write>) -> EngineResult<()> {
        for p in self.store.problems()? {
            if let crate::tree::Subject::Node(n) = p.subject {
                if p.kind == crate::tree::ProblemKind::NameClash {
                    self.clash_not_decided.insert(n);
                }
                // Held as missing by the run before (`hold_missing`), which
                // is memory: this start's scan finds it, or misses it and
                // decides afresh.
                if super::scan::is_hold(&p.reason) {
                    batch.push(Write::DelProblem(p.subject.clone()));
                }
                // A mount's folder read gone and not found since: the
                // scans' note of it (`absent_roots`) is memory, and comes
                // back from its listing, so that a folder made at the
                // place while the engine was stopped is judged as one made
                // after the folder was seen missing (`folder_known_here`).
                // Without it, a start took a share's folder made again
                // empty for the share's, emptied, and deleted its files on
                // Hearth. Whatever the folder's base: a restore of Hearth
                // drops the base with the rest of what the device held of
                // the mount (6.8), but not the device's knowledge that the
                // person removed its folder, which the running engine
                // keeps (the ruling of 2026-12-02, point 1; the
                // simulator's seed 24037: kept by the running engine, gone
                // after a start, the mount no longer listed). What ends
                // the hold takes the listing with it: a replaced root
                // confirmed (`confirm_replaced_root`, E56), a lost
                // database.
                if p.kind == crate::tree::ProblemKind::MountRootMissing
                    && self.store.node(n)?.is_some()
                {
                    self.absent_roots.insert(n);
                }
                if !p.kind.waits_for_the_slow_retry() && self.store.node(n)?.is_some() {
                    batch.push(Write::MarkDirty(n));
                }
            }
        }
        Ok(())
    }

    /// R24 (d): every download caught between its swap and its check is
    /// finished, one durable step per call, before the first request. True
    /// while there was one to step; when one waits for its backoff (the
    /// disk refused a step), the engine is idle until then.
    pub(super) fn start_window(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let now = self.timeline.now(env.clock);
        match self.window(now)? {
            Window::Due(op) => {
                self.run_op(env, op)?;
                return Ok(true);
            }
            Window::Waiting => return Ok(false),
            Window::Clear => {}
        }
        self.stage = Stage::Hello;
        Ok(true)
    }

    /// What the journal holds between a swap and its check (R24): the
    /// replaced file may be under the operation's temporary name, and the
    /// engine steps such an operation before anything else, or, while one
    /// waits for its retry, does nothing else. One read of the operations
    /// in the window's states, by the store's index of states, answers
    /// both: every step asks, and that read is empty but in the window
    /// (docs/performance.md, 2026-11-29).
    pub(super) fn window(&self, now: i64) -> EngineResult<Window> {
        let mut waiting = false;
        for o in self.store.ops_in_states(&WINDOW_STATES)? {
            if is_in_window(&o) {
                if o.next_try_ns.is_none_or(|t| t <= now) {
                    return Ok(Window::Due(o));
                }
                waiting = true;
            }
        }
        Ok(if waiting {
            Window::Waiting
        } else {
            Window::Clear
        })
    }

    /// Moves a file the engine will not examine further into
    /// `.hearthsync/recovered/`, never unlinking it (R14, R17, R24 (e),
    /// R52), records it and lists it `recovered`. `replaces` is the record
    /// it had before (an older engine's holding area), which the new one
    /// takes over in the same batch. False when it could not be moved: it
    /// stays where it is, and is found again at the next start.
    pub(super) fn hold_recovered(
        &mut self,
        env: &mut Env<'_>,
        place: &crate::names::LocalPath,
        original: crate::names::LocalPath,
        replaces: Option<crate::ids::RecoveredId>,
        why: &str,
    ) -> EngineResult<bool> {
        let Ok(Some(meta)) = self.outside(env)?.fs.stat(place) else {
            return Ok(false);
        };
        // Kept under the name it had where that is known (the original's
        // last name; `recovered_place` puts its own number before it, so
        // two of one name do not meet), and under the name it was found
        // by otherwise. Named after the engine's temporary name, a kept
        // document had lost its name and its ending (the review of E96's
        // window, finding 1).
        let Some(name) = original
            .file_name()
            .filter(|n| !n.as_str().is_some_and(crate::names::is_moving_name))
            .or_else(|| place.file_name())
            .cloned()
        else {
            return Ok(false);
        };
        self.make_durable()?;
        let Ok((id, kept)) = self.recovered_place(env, &name) else {
            return Ok(false);
        };
        // A person's item a crash left under one of the engine's moving
        // names: the engine gave the name, so no look is asked (`looks`).
        if super::exec::looks::move_own(self.outside(env)?.fs, place, &kept).is_err() {
            return Ok(false);
        }
        // Flushed before it is recorded (E28). A failed flush does not stop
        // the record: the file is in `recovered/` now, and a power cut that
        // undoes the rename puts it back where it was, which the next start
        // takes in again. Either way it is kept and listed, never removed.
        let _ = super::exec::flush_rename(self.outside(env)?, place, &kept);
        // A wall date for the recovered file, the timeline for its listing.
        let date = env.clock.now_ns();
        let now = self.timeline.now(env.clock);
        let hash =
            super::scan::read_hash(self.outside(env)?, &kept, meta.size, self.cfg.range_size).ok();
        let mut b = Vec::new();
        if let Some(old) = replaces {
            b.push(Write::DelRecovered(old));
        }
        b.push(Write::DelProblem(crate::tree::Subject::Path(place.clone())));
        b.push(Write::PutRecovered(crate::tree::RecoveredRow {
            id,
            original,
            place: kept.clone(),
            hash,
            size: meta.size,
            at_ns: date,
        }));
        b.push(self.problem_write(
            crate::tree::Subject::Path(kept),
            crate::tree::ProblemKind::Recovered,
            why.into(),
            now,
        )?);
        self.commit(b)?;
        Ok(true)
    }

    /// A temp file of an operation dropped at recovery held only downloaded
    /// bytes and was removed with it. Any other file in the temp folder is
    /// tied to no operation: it may be a replaced file waiting for its
    /// check, so it is never unlinked (R14, R17). It goes to
    /// `.hearthsync/recovered/`, listed once, and stays there (R52). An
    /// empty one holds no saved bytes and is removed, unlisted (MQ9). Run
    /// once after start, when the root is known.
    ///
    /// It stays pending until the temp folder was read and every orphan in
    /// it was moved: until then no download starts (`op_work`), because
    /// after a lost database the operation numbers start again and a new
    /// download would meet, under its own temporary name, a file of the
    /// earlier life that may be the person's replaced, unexamined file
    /// (R17, R24 (e)). A failed attempt is tried again after a backoff.
    pub(super) fn adopt_orphan_temps(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let now = self.timeline.now(env.clock);
        // Only an operation that has begun owns a temp file of this life.
        // One still `Planned` has made none (no download starts while this
        // is pending), so a file under its number is an earlier life's,
        // met because the numbers started again after a lost database.
        let tied: std::collections::BTreeSet<_> = self
            .store
            .ops()?
            .iter()
            .filter(|o| o.state != OpState::Planned)
            .map(|o| layout::temp_for(o.id))
            .collect();
        let entries = match self.outside(env)?.fs.list_dir(&layout::tmp_dir()) {
            Ok(e) => e,
            // Gone (someone removed it): nothing of an earlier life is in
            // it. It is made again for the temp files to come.
            Err(FsError::NotFound) => {
                if let Err(e) = super::exec::mkdir_durably(self.outside(env)?, &layout::tmp_dir())
                    && e != FsError::Exists
                {
                    self.orphan_retry(env, now);
                    return Ok(());
                }
                Vec::new()
            }
            Err(FsError::RootUnavailable) => {
                self.pause = Some(PauseReason::RootUnavailable);
                return Ok(());
            }
            // Finding 10: a folder that cannot be read may hold the
            // person's replaced file; the engine pauses with the reason,
            // and the next `resume()` reads it again.
            Err(e) => {
                self.pause = Some(PauseReason::TempFolderUnreadable(format!(
                    "the engine's temporary folder cannot be read: {e}"
                )));
                return Ok(());
            }
        };
        let mut all_moved = true;
        for e in entries {
            let p = layout::tmp_dir().join(&e.name);
            if tied.contains(&p) || e.meta.kind != crate::fs::EntryKind::File {
                continue;
            }
            if e.meta.size == 0 {
                // MQ9: an empty orphan holds no saved bytes (the temp file
                // of a download begun and stopped before its first range,
                // most often). It is removed, durably, and not listed:
                // `recovered` is for content someone saved.
                all_moved &= super::exec::remove_temp_durably(self.outside(env)?, &p).is_ok();
                continue;
            }
            all_moved &= self.hold_recovered(
                env,
                &p,
                p.clone(),
                None,
                "found in the engine's temp folder after a restart; kept here",
            )?;
        }
        if all_moved {
            self.orphan_temps_pending = false;
            self.orphan_retry_ns = None;
        } else {
            self.orphan_retry(env, now);
        }
        Ok(())
    }

    /// What the scanner found under one of the engine's moving names that
    /// no node or operation names (`Engine::stray_moving`): an item of the
    /// person's that a crash and a lost database left between two places
    /// (a parking name of R15, a two-step rename's middle name). It is
    /// never left hidden under the engine's name, where nothing would sync
    /// it or show it: each file in it goes to `.hearthsync/recovered/`,
    /// listed `recovered` (R14 with R17), and the emptied folders under
    /// the engine's name are removed. One that cannot be moved stays and
    /// is found again by the next read of its folder.
    pub(super) fn recover_stray_moving(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let why = "found under sync's own name for an item on its way after a restart; kept here";
        for place in std::mem::take(&mut self.stray_moving) {
            match self.outside(env)?.fs.stat(&place) {
                Ok(Some(m)) if m.kind == crate::fs::EntryKind::File => {
                    self.hold_recovered(env, &place, place.clone(), None, why)?;
                }
                Ok(Some(m)) if m.kind == crate::fs::EntryKind::Folder => {
                    if let Ok(files) = files_below(self.outside(env)?, &place) {
                        for (path, _) in files {
                            self.hold_recovered(env, &path, path.clone(), None, why)?;
                        }
                    }
                    remove_empty_folders(self.outside(env)?, &place);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The adoption of orphan temps failed: it is tried again after the
    /// backoff of its attempt, and stays pending meanwhile.
    fn orphan_retry(&mut self, env: &mut Env<'_>, now: i64) {
        self.orphan_attempt = self.orphan_attempt.saturating_add(1);
        let ms = crate::failure::backoff_ms(
            self.orphan_attempt,
            self.cfg.backoff_base_ms,
            self.cfg.backoff_cap_ms,
            env.random.next_u64(),
            None,
        );
        let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
        self.orphan_retry_ns = Some(now.saturating_add(ms.saturating_mul(1_000_000)));
    }
}

/// What the journal holds in R24's window (`Engine::window`).
pub(super) enum Window {
    /// Nothing between a swap and its check.
    Clear,
    /// An operation there, due now: it is stepped first.
    Due(crate::tree::OpRow),
    /// An operation there waits for its retry: nothing else runs.
    Waiting,
}

/// Whether an operation is between its swap and its check: a download, or
/// a removal from the disk, from `Swapping` on, until what is under its
/// temporary name has been examined (3.7, steps 4 and 5; R24). A file so
/// held may be the person's unsynced edit. Not `Restoring`: what waits
/// then was examined, and goes back.
pub(super) fn is_in_window(op: &crate::tree::OpRow) -> bool {
    matches!(op.kind, OpKind::Download | OpKind::DeleteLocal) && WINDOW_STATES.contains(&op.state)
}

/// Whether an operation may hold something under its temporary name that
/// is not its own download: R24's window, and a step's undoing
/// (`Restoring`), where the examined old file waits there. Such an operation never leaves the journal before that name is
/// clear (review 2026-11-29, finding 7).
pub(super) fn may_hold_under_temp(op: &crate::tree::OpRow) -> bool {
    matches!(op.kind, OpKind::Download | OpKind::DeleteLocal)
        && matches!(
            op.state,
            OpState::Swapping | OpState::Swapped | OpState::Restoring
        )
}

/// The states of R24's window (`is_in_window`), as the store is asked for
/// them.
pub(super) const WINDOW_STATES: [OpState; 2] = [OpState::Swapping, OpState::Swapped];

/// Whether an operation has begun a change on the disk that only its own
/// steps can finish: dropping it would leave a file between two places
/// (a download from its swap on, a removal from its rename on, a two-step
/// rename half done, a step aside from its rename on). A resync keeps such
/// an operation (R22 part 2).
pub(super) fn begun_on_disk(op: &crate::tree::OpRow) -> bool {
    match op.kind {
        OpKind::Download => matches!(
            op.state,
            OpState::Swapping | OpState::Swapped | OpState::Restoring
        ),
        OpKind::DeleteLocal => op.state != OpState::Planned,
        OpKind::MoveLocal => op.state == OpState::Transferring,
        // The copy's name is written into the row just before the rename.
        OpKind::ConflictAsideLocal => op.target_name.is_some(),
        _ => false,
    }
}

/// Every file at or below a folder, with its metadata (folders first read
/// in no promised order; the result sorted by path, so the same disk gives
/// the same order). `NotFound` when the folder is not there.
fn files_below(
    env: &mut Env<'_>,
    dir: &crate::names::LocalPath,
) -> crate::fs::FsResult<Vec<(crate::names::LocalPath, crate::fs::Meta)>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in env.fs.list_dir(&d)? {
            let p = d.join(&e.name);
            match e.meta.kind {
                crate::fs::EntryKind::Folder => stack.push(p),
                crate::fs::EntryKind::File => out.push((p, e.meta)),
                _ => {}
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Removes the empty folders at and below `dir`, deepest first. A folder
/// that is not empty (something could not be moved) stays; nothing but an
/// empty folder is ever removed.
fn remove_empty_folders(env: &mut Env<'_>, dir: &crate::names::LocalPath) {
    let mut order = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        if let Ok(entries) = env.fs.list_dir(&d) {
            for e in entries {
                if e.meta.kind == crate::fs::EntryKind::Folder {
                    stack.push(d.join(&e.name));
                }
            }
        }
        order.push(d);
    }
    for d in order.into_iter().rev() {
        let _ = env.fs.remove_empty_dir(&d);
    }
}
