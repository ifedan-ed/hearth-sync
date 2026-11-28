//! Start-up: the root guard, recovery of operations a crash interrupted,
//! the downloads caught between their swap and its check, then Hearth's
//! hello and the instance check (docs/sync.md 3.10, 3.11).
//!
//! The order is an invariant: nothing before the hello makes a request,
//! so a replaced file that waited under its temporary name when the
//! device stopped is at a real name (its conflict copy's) or in the
//! holding area before the device asks Hearth anything (R24 (d)).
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
use crate::store::{MetaKey, Store, Write};
use crate::tree::{OpKind, OpState};

impl<S: Store> Engine<S> {
    /// Hearth's hello: the contract version and the instance.
    pub(super) fn start_hello(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        // Offline at start: the hello waits for its backoff like any other
        // request, instead of being sent again at every step.
        if self.remote_retry_at.is_some_and(|t| t > env.clock.now_ns()) {
            return Ok(false);
        }
        let hello = match env.remote.hello() {
            Ok(h) => h,
            Err(e) => {
                // Offline at start: the disk side still works; try again
                // after a backoff (3.10, "retry soon").
                if !self.remote_unreachable(env, &e)? {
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
        if !self.root_is_ours(env)? {
            return Ok(true);
        }
        for dir in [layout::engine_dir(), layout::tmp_dir(), layout::held_root()] {
            match env.fs.mkdir(&dir) {
                Ok(()) | Err(FsError::Exists) => {}
                Err(_) => {
                    self.pause = Some(PauseReason::RootUnavailable);
                    return Ok(true);
                }
            }
        }
        self.stage = Stage::Recover;
        Ok(true)
    }

    /// Checks (and on a first start, writes) the root marker and volume.
    /// False when the root is not available: the engine is then paused.
    pub(super) fn root_is_ours(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let found = match env.fs.read_marker() {
            Ok(m) => m,
            Err(_) => {
                self.pause = Some(PauseReason::RootUnavailable);
                return Ok(false);
            }
        };
        let volume = match env.fs.volume() {
            Ok(v) => v.to_string(),
            Err(_) => {
                self.pause = Some(PauseReason::RootUnavailable);
                return Ok(false);
            }
        };
        let stored = self.store.meta(MetaKey::RootMarker)?;
        let stored_volume = self.store.meta(MetaKey::Volume)?;
        match (stored, found) {
            (Some(s), Some(f)) if s == f && stored_volume.as_deref() == Some(volume.as_str()) => {
                Ok(true)
            }
            (Some(_), _) => {
                self.pause = Some(PauseReason::RootUnavailable);
                Ok(false)
            }
            (None, Some(f)) => {
                self.commit(vec![
                    Write::PutMeta(MetaKey::RootMarker, f),
                    Write::PutMeta(MetaKey::Volume, volume),
                ])?;
                Ok(true)
            }
            (None, None) => {
                let marker = format!(
                    "{:016x}{:016x}",
                    env.random.next_u64(),
                    env.random.next_u64()
                );
                if env.fs.write_marker(&marker).is_err() {
                    self.pause = Some(PauseReason::RootUnavailable);
                    return Ok(false);
                }
                self.commit(vec![
                    Write::PutMeta(MetaKey::RootMarker, marker),
                    Write::PutMeta(MetaKey::Volume, volume),
                ])?;
                Ok(true)
            }
        }
    }

    /// Recovery of every operation in the journal, then a full scan.
    pub(super) fn start_recover(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let mut batch = Vec::new();
        for op in self.store.ops()? {
            let keep = match (op.kind, op.state) {
                // A download's bytes so far are kept (I11: no completed
                // transfer redone); a swap half done is finished by its
                // own step, which looks at the file ids first.
                (OpKind::Download, OpState::Transferring)
                | (OpKind::Download, OpState::Verified)
                | (OpKind::Download, OpState::Swapping)
                | (OpKind::Download, OpState::Swapped)
                | (OpKind::Download, OpState::Trashing)
                | (OpKind::Download, OpState::Restoring) => true,
                // An upload session is asked for its status and resumed.
                (OpKind::Upload | OpKind::UploadNew, OpState::Transferring)
                | (OpKind::Upload | OpKind::UploadNew, OpState::Finishing) => true,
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
                // An upload being given up: its session is aborted before
                // its node is planned again (R26). A download given up
                // whose temp file's removal is not yet durable clears it
                // first (E29).
                (OpKind::Upload | OpKind::UploadNew | OpKind::Download, OpState::Aborting) => true,
                // A removal's rename to its temporary name, its trash step
                // or its put back, or a two-step rename, may be half done:
                // their steps look before acting.
                (OpKind::DeleteLocal | OpKind::MoveLocal, _) => true,
                _ => false,
            };
            if keep {
                // Retry at once after a restart.
                let mut op = op;
                op.next_try_ns = None;
                if matches!(
                    op.kind,
                    OpKind::Upload | OpKind::UploadNew | OpKind::MkdirRemote | OpKind::MoveRemote
                ) && op.state == OpState::Planned
                {
                    op.attempt = op.attempt.max(1);
                }
                batch.push(Write::PutOp(op));
            } else if !self.downloaded_temp_cleared(env, &op) {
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
        // Every listed item is planned again at a start: what the engine
        // kept in memory about why it waits (the node holding its name, an
        // owner's full quota) is gone, and the plan finds it again.
        for p in self.store.problems()? {
            if let crate::tree::Subject::Node(n) = p.subject {
                self.with_problem.insert(n);
                if self.store.node(n)?.is_some() {
                    batch.push(Write::MarkDirty(n));
                }
            }
        }
        self.commit(batch)?;
        // Files in the temp folder that no operation names are taken in
        // once the mounts are known (`adopt_orphan_temps`).
        self.orphan_temps_pending = true;
        self.stage = Stage::Window;
        self.mounts_stale = true;
        self.queue_full_scan();
        let now = env.clock.now_ns();
        self.next_rescan_ns = Some(now + super::secs(self.cfg.rescan_interval_s));
        self.next_problem_retry_ns = Some(now + super::secs(self.cfg.problem_retry_s));
        Ok(true)
    }

    /// R24 (d): every download caught between its swap and its check is
    /// finished, one durable step per call, before the first request. True
    /// while there was one to step; when one waits for its backoff (the
    /// disk refused a step), the engine is idle until then.
    pub(super) fn start_window(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        let now = env.clock.now_ns();
        if let Some(op) = self.window_op(now)? {
            self.run_op(env, op)?;
            return Ok(true);
        }
        if self.store.ops()?.iter().any(is_in_window) {
            return Ok(false);
        }
        self.stage = Stage::Hello;
        Ok(true)
    }

    /// The first runnable download caught between its swap and its check
    /// (R24): the replaced file may be under the operation's temporary
    /// name. The engine steps such an operation before anything else.
    pub(super) fn window_op(&self, now: i64) -> EngineResult<Option<crate::tree::OpRow>> {
        Ok(self
            .store
            .ops()?
            .into_iter()
            .find(|o| is_in_window(o) && o.next_try_ns.is_none_or(|t| t <= now)))
    }

    /// Moves a file the engine will not examine further into the holding
    /// area, never unlinking it (R14, R17, R24 (e)), lists it `recovered`,
    /// and records it as unproven: it is never emptied without proof that
    /// Hearth has its bytes. False when it could not be moved (it stays
    /// where it is, and is found again at the next start).
    pub(super) fn hold_recovered(
        &mut self,
        env: &mut Env<'_>,
        place: &crate::names::LocalPath,
        original: crate::names::LocalPath,
        mount: crate::ids::MountId,
        why: &str,
    ) -> EngineResult<bool> {
        let Ok(Some(meta)) = env.fs.stat(place) else {
            return Ok(false);
        };
        let Some(name) = place.file_name().cloned() else {
            return Ok(false);
        };
        let Ok((id, held)) = self.held_place(env, &name) else {
            return Ok(false);
        };
        if env.fs.rename_noreplace(place, &held).is_err() {
            return Ok(false);
        }
        // Flushed before it is recorded held (E28). A failed flush does
        // not stop the record: the file is in the holding area now, and a
        // power cut that undoes the rename puts it back at the temp place,
        // which the next start takes in again as an orphan. Either way it
        // is kept and listed, never removed.
        let _ = super::exec::flush_rename(env, place, &held);
        let now = env.clock.now_ns();
        let hash = super::scan::read_hash(env, &held, meta.size, self.cfg.range_size).ok();
        let mut b = vec![Write::PutHeld(crate::tree::HeldRow {
            id,
            original,
            held: held.clone(),
            hash,
            size: meta.size,
            reason: crate::tree::HeldReason::Retired,
            basis: crate::tree::PurgeBasis::Unproven,
            mount,
            at_ns: now,
        })];
        b.push(self.problem_write(
            crate::tree::Subject::Path(held),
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
    /// check, so it is never unlinked (R14, R17). It goes to the holding
    /// area, emptied only when Hearth is shown to have its bytes, and is
    /// listed once. An empty one holds no saved bytes and is removed,
    /// unlisted (MQ9). Run once after start, when the home mount is known.
    ///
    /// It stays pending until the temp folder was read and every orphan in
    /// it was moved: until then no download starts (`op_work`), because
    /// after a lost database the operation numbers start again and a new
    /// download would meet, under its own temporary name, a file of the
    /// earlier life that may be the person's replaced, unexamined file
    /// (R17, R24 (e)). A failed attempt is tried again after a backoff.
    pub(super) fn adopt_orphan_temps(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let now = env.clock.now_ns();
        let Some(mount) = self
            .store
            .mounts()?
            .into_iter()
            .find(|m| m.local_path.is_empty())
        else {
            return Ok(());
        };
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
        let entries = match env.fs.list_dir(&layout::tmp_dir()) {
            Ok(e) => e,
            Err(_) => {
                self.orphan_retry(env, now);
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
                all_moved &= super::exec::remove_temp_durably(env, &p).is_ok();
                continue;
            }
            all_moved &= self.hold_recovered(
                env,
                &p,
                p.clone(),
                mount.id.clone(),
                "found in the engine's temp folder after a restart; kept in the holding area",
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

/// Whether an operation is between its swap and its check: a download, or
/// a removal from the disk, from `Swapping` on, until what is under its
/// temporary name has been examined (3.7, steps 4 and 5; R24). A file so
/// held may be the person's unsynced edit. Not `Trashing` or `Restoring`:
/// what waits then was examined and is the synced content.
pub(super) fn is_in_window(op: &crate::tree::OpRow) -> bool {
    matches!(op.kind, OpKind::Download | OpKind::DeleteLocal)
        && matches!(op.state, OpState::Swapping | OpState::Swapped)
}

/// Whether an operation has begun a change on the disk that only its own
/// steps can finish: dropping it would leave a file between two places
/// (a download from its swap on, a removal from its rename on, a two-step
/// rename half done). A resync keeps such an operation (R22 part 2).
pub(super) fn begun_on_disk(op: &crate::tree::OpRow) -> bool {
    match op.kind {
        OpKind::Download => matches!(
            op.state,
            OpState::Swapping | OpState::Swapped | OpState::Trashing | OpState::Restoring
        ),
        OpKind::DeleteLocal => op.state != OpState::Planned,
        OpKind::MoveLocal => op.state == OpState::Transferring,
        _ => false,
    }
}
