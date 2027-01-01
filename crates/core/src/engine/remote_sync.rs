//! Hearth's side: the mounts list, whole-mount listings, folder listings,
//! feed pages and the wait (sync-api.md 4 and 6), kept as the remote
//! picture of every node.
//!
//! The client's half of the feed is contract 6.6, followed rule by rule:
//! changes applied in order (1); an upsert replaces only with a higher
//! `seq` (2); an unknown id is inserted, its parent possibly arriving later
//! (3); an id held in another mount moves there with no transfer (4); a
//! `gone` removes the entry and what is below it, or marks it departed for
//! a move (5); stale markers are ignored (6); planning waits until every
//! followed mount has answered `more: false` and departed entries are
//! resolved by a round over the other mounts (7); an entry leaves the
//! remote picture only by the feed, never by a 404 (8); an answer that
//! cannot be true is not applied, and its mount is resynced without its
//! base and its ids (9).
//!
//! What this module keeps true:
//!
//! - A remote row is written only from an entry Hearth sent, and removed
//!   only by a marker, a mount that left, a finished listing, or a resync.
//! - A node arriving from another mount takes the arriving state and
//!   number, whatever number it held (rule 4, R23): numbers of two
//!   storages are never compared.
//! - A base is marked removed by itself (`SyncedRow::removed_alone`, R8)
//!   only at a `trashed` or `deleted` marker naming its own entry, never
//!   for what such a marker takes from below it; both marks go when the
//!   id comes back.
//! - A base is marked "in Hearth's trash" only when a `trashed` marker
//!   removes its entry (R37), and the mark goes when the entry comes back.
//! - A mounts answer without the home mount changes nothing (R31).
//! - A new instance the person confirmed forgets every mount row, but an
//!   ask mount the person allowed stays allowed: the first mounts answer
//!   of the new instance selects it again under its id (E49).
//! - After `epoch`, `ahead`, `invalid` or an impossible answer, nothing
//!   held of that mount from Hearth is used again (R22). An answer whose
//!   epoch is not the mount's is never applied: it starts that resync.
//! - A folder Hearth said to list is a row (`FolderListRow`) from the
//!   batch that applies its upsert to the batch that applies its listing's
//!   last page; planning, and every removal not yet begun, wait for it.
//! - `/sync/ack` names only cursors already committed, each mount at most
//!   once a minute and once per cursor; nothing waits for its answer.

use super::overlay::Overlay;
use super::{Engine, EngineResult, PauseReason, WaitOutcome};
use crate::env::Env;
use crate::failure::{Failure, StopReason, backoff_ms, classify_feed};
use crate::fs::{EntryKind, FsError};
use crate::ids::{Cursor, Kind, MountId, NodeId, Perms, RemoteId};
use crate::remote::{Change, E2eePolicy, Entry, ErrorCode, GoneReason, RemoteError};
use crate::store::{MetaKey, Store, Write};
use crate::tree::{
    Crypt, FolderListRow, ListReason, Listing, MountKind, MountRow, OpKind, OpState, ProblemKind,
    RemoteRow, RowSource, Subject,
};
use crate::view;

/// The mount a refusal names as down, with its `Retry-After`, when it is
/// that refusal: 503 `unavailable` with `details.mount` (R31).
pub(super) fn mount_named_down(e: &RemoteError) -> Option<(MountId, Option<u64>)> {
    match e {
        RemoteError::Api(a) if a.code == ErrorCode::Unavailable => {
            a.details.mount.clone().map(|m| (m, a.retry_after_s))
        }
        _ => None,
    }
}

/// The contract's "at most once a minute per mount" for `/sync/ack`
/// (6.7), in nanoseconds of the engine's clock.
const ACK_PERIOD_NS: i64 = 60_000_000_000;

/// The last `/sync/ack` sent for one mount (`Engine::send_acks`).
#[derive(Clone, Debug)]
pub(super) struct Acked {
    /// The cursor it named.
    cursor: Cursor,
    /// When it was sent, on the engine's clock.
    at_ns: i64,
}

/// What applying one entry to the remote picture came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Upserted {
    /// Applied by the feed's rules (or rightly ignored as stale).
    Applied,
    /// Not applied: its `type` is not the one held for its id, which no
    /// honest answer says (sync-api.md 5, 6.6 rule 9). The mount that
    /// holds the id.
    KindChanged(MountId),
}

impl<S: Store> Engine<S> {
    /// One request to Hearth if one is due. False when none is.
    pub(super) fn remote_work(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        if self.hello.is_none() {
            return Ok(false);
        }
        if self.mounts_stale || self.a_tried_place_is_free()? {
            self.mounts_stale = true;
            self.refresh_mounts(env)?;
            return Ok(true);
        }
        let now = self.timeline.now(env.clock);
        let mounts: Vec<MountRow> = self
            .store
            .mounts()?
            .into_iter()
            .filter(|m| !self.held_back(&m.id, now))
            .collect();
        for m in &mounts {
            if m.selected && m.listing.is_some() {
                self.listing_page(env, m.clone())?;
                return Ok(true);
            }
        }
        if let Some(f) = self
            .store
            .folder_lists()?
            .into_iter()
            .find(|f| !self.held_back(&f.mount, now))
        {
            self.folder_list_page(env, f)?;
            return Ok(true);
        }
        for m in &mounts {
            if m.selected && m.cursor.is_some() && (self.wake.contains(&m.id) || !m.caught_up) {
                self.changes_page(env, m)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether Hearth's side has a request it would send now if it could:
    /// the mounts to read, a listing, a folder listing, or a feed page.
    pub(super) fn wants_feed(&self) -> EngineResult<bool> {
        if self.hello.is_none() {
            return Ok(false);
        }
        if self.mounts_stale || !self.store.folder_lists()?.is_empty() {
            return Ok(true);
        }
        Ok(self.store.mounts()?.iter().any(|m| {
            m.selected
                && (m.listing.is_some()
                    || m.cursor.is_some() && (self.wake.contains(&m.id) || !m.caught_up))
        }))
    }

    /// Whether a mount's requests are held back now (R31).
    pub(super) fn held_back(&self, mount: &MountId, now: i64) -> bool {
        self.mount_holds
            .get(mount)
            .is_some_and(|h| h.until_ns > now)
    }

    /// Hearth said a mount's storage is down (503 `unavailable` naming
    /// it): that mount's transfers and reads wait together, with a backoff
    /// of their own; the others go on. Never read as the mount having
    /// left (R31).
    pub(super) fn hold_mount(
        &mut self,
        env: &mut Env<'_>,
        mount: &MountId,
        after_s: Option<u64>,
        by_feed: bool,
    ) {
        // A refusal that comes while the mount is already held back is of
        // a request sent before the hold began: one of the transfers that
        // went together with the one first refused (`exec::group`). It is
        // the same outage heard again, not another try that failed, and
        // the hold stands as it is.
        if self.held_back(mount, self.timeline.now(env.clock)) {
            return;
        }
        let attempt = self
            .mount_holds
            .get(mount)
            .map_or(1, |h| h.attempt.saturating_add(1));
        let ms = backoff_ms(
            attempt,
            self.cfg.backoff_base_ms,
            self.cfg.backoff_cap_ms,
            env.random.next_u64(),
            after_s,
        );
        let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
        self.mount_holds.insert(
            mount.clone(),
            super::MountHold {
                until_ns: self.timeline.now(env.clock).saturating_add(ms * 1_000_000),
                attempt,
                by_feed,
            },
        );
    }

    /// A request failed: stop the root, hold back the mount it names as
    /// down, or back off before the next one. Returns true when the
    /// engine is now paused.
    pub(super) fn remote_unreachable(&mut self, env: &mut Env<'_>, e: &RemoteError) -> bool {
        if let Some((mount, after_s)) = mount_named_down(e) {
            self.hold_mount(env, &mount, after_s, true);
            return false;
        }
        match classify_feed(e) {
            Failure::Stop(r) => {
                self.stop(r);
                true
            }
            Failure::Retry { after_s } => {
                self.back_off(env, after_s);
                false
            }
            // A feed request refused for another reason: read the mounts
            // again (a share may be gone), after a pause. (A read carries
            // no epochs, so `Resync` is never its answer; were it given,
            // reading the mounts again is what finds a new epoch.)
            Failure::Replan | Failure::WaitForChange(..) | Failure::Resync => {
                self.mounts_stale = true;
                self.back_off(env, None);
                false
            }
        }
    }

    /// Sets the time before which Hearth is not asked again (on the
    /// timeline), and returns it as the wall moment a host sleeps to.
    fn back_off(&mut self, env: &mut Env<'_>, after_s: Option<u64>) -> i64 {
        self.remote_attempt = self.remote_attempt.saturating_add(1);
        let ms = backoff_ms(
            self.remote_attempt,
            self.cfg.backoff_base_ms,
            self.cfg.backoff_cap_ms,
            env.random.next_u64(),
            after_s,
        );
        let ms = i64::try_from(ms).unwrap_or(i64::MAX / 2_000_000);
        let at = self.timeline.now(env.clock).saturating_add(ms * 1_000_000);
        self.remote_retry_at = Some(at);
        self.timeline.to_wall(at)
    }

    fn remote_ok(&mut self) {
        // Hearth answers again after the engine's own reads had failed:
        // what failed for want of an answer meanwhile goes at once. A
        // request that alone keeps failing while the reads go through
        // never sets this, so it keeps its backoff.
        if self.remote_attempt > 0 && !self.lost_ops.is_empty() {
            self.retry_lost_now = true;
        }
        self.remote_attempt = 0;
        self.remote_retry_at = None;
    }

    /// A read of this mount's feed or tree was answered: if it was such a
    /// read that Hearth had refused naming the mount as down, it is up.
    fn feed_ok(&mut self, mount: &MountId) {
        self.remote_ok();
        if self.mount_holds.get(mount).is_some_and(|h| h.by_feed) {
            self.mount_holds.remove(mount);
        }
    }

    /// Stops the root for a reason the person must act on.
    pub(super) fn stop(&mut self, r: StopReason) {
        self.pause = Some(self.pause_for(r));
    }

    /// The pause a stop reason means.
    fn pause_for(&self, r: StopReason) -> PauseReason {
        match r {
            StopReason::SignedOut(m) => PauseReason::SignedOut(m),
            StopReason::ClientRefused(m) => PauseReason::ClientRefused(m),
            StopReason::Forbidden(m) => PauseReason::Forbidden(m),
            StopReason::ApiVersion => PauseReason::ApiVersion,
            StopReason::InstanceChanged(now) => PauseReason::InstanceChanged {
                was: self
                    .hello
                    .as_ref()
                    .map_or_default(|h| h.instance_id.clone()),
                now,
            },
            StopReason::RootUnavailable => PauseReason::RootUnavailable,
        }
    }

    pub(super) fn wake_all_mounts(&mut self) {
        if let Ok(ms) = self.store.mounts() {
            for m in ms {
                self.wake.insert(m.id);
            }
        }
    }

    fn page_limit(&self) -> u32 {
        self.hello
            .as_ref()
            .map_or(1000, |h| h.limits.page_max.max(1))
    }

    fn new_generation(&mut self) -> u64 {
        let g = self.ids.generation;
        self.ids.generation += 1;
        self.ids.changed = true;
        g
    }

    /// `GET /sync/mounts`, and the mount rows brought in line with it
    /// (sync-api.md 4).
    ///
    /// What makes a mount the one held: its `id`, `storage` and `root`,
    /// all three (R22 part 5). Absent from the answer means gone, and only
    /// that (R31): the answer is acted on only when it holds the home
    /// mount, since Hearth never leaves a mount out because something
    /// failed and the home mount is in every answer.
    // Every case of the mounts answer (4, R6, R22 part 5, R31) in one place.
    #[allow(clippy::too_many_lines)]
    fn refresh_mounts(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        let ans = match self.outside(env)?.remote.mounts() {
            Ok(a) => a,
            Err(e) => {
                self.remote_unreachable(env, &e);
                return Ok(());
            }
        };
        // R31: a list without the home mount is not acted on at all; it is
        // treated as a 500 (nothing written, tried again after a backoff).
        let homes: Vec<_> = ans.mounts.iter().filter(|m| m.kind == "home").collect();
        let home = match homes.as_slice() {
            [h] if h.path.is_empty() => (*h).clone(),
            _ => {
                self.back_off(env, None);
                return Ok(());
            }
        };
        self.remote_ok();
        let now = self.timeline.now(env.clock);
        // Not known yet at the first answer after a start. What follows asks
        // where folders stand below it, and must not take the home mount
        // for a share that left (E144's second review, finding 1).
        if self.root.is_none() {
            let known = self.store.meta(MetaKey::RootNode)?;
            self.root = known.and_then(|v| v.parse().ok()).map(NodeId);
        }
        self.mounts_under_another_id(&ans.mounts)?;
        let mut infos = ans.mounts.clone();
        infos.sort_by(|a, b| a.id.cmp(&b.id));
        self.mounts_that_left(env, &infos, &home.id, now)?;
        let Some(waiting) = self.make_way_for_mounts(env, &infos, &home.id, now)? else {
            // One folder was moved: one change of the disk a step. The
            // mounts are still to be read, and the next step does.
            return Ok(());
        };
        let held: Vec<MountRow> = self.store.mounts()?;
        let mut batch = vec![Write::PutMeta(MetaKey::MountsTag, ans.tag.clone())];
        // E49: the mounts of the instance the person replaced by confirming
        // a new one. This answer uses them and they are dropped with it.
        // Q1: the first mounts answer after a lost database names the
        // mounts the device synced before the loss.
        if self.store.meta(MetaKey::LostDatabaseMounts)?.as_deref() == Some("") {
            let ids: Vec<&str> = ans.mounts.iter().map(|m| m.id.0.as_str()).collect();
            batch.push(Write::PutMeta(MetaKey::LostDatabaseMounts, ids.join("\n")));
        }
        let forgotten = match self.store.meta(MetaKey::ForgottenMounts)? {
            Some(v) => {
                batch.push(Write::DelMeta(MetaKey::ForgottenMounts));
                ForgottenMount::decode(&v)
            }
            None => Vec::new(),
        };
        let mut changed_storages = std::collections::BTreeSet::new();
        for info in infos.iter().filter(|i| !waiting.contains(&i.id)) {
            let Some(kind) = MountKind::parse(&info.kind) else {
                continue;
            };
            let path = place_of(info);
            let is_home = info.id == home.id;
            let old = held.iter().find(|m| m.id == info.id).cloned();
            let same = old
                .as_ref()
                .is_some_and(|m| m.storage == info.storage && m.root_remote == info.root);
            let mut row = match old.clone() {
                Some(m) if same => m,
                Some(mut m) if is_home => {
                    // The home mount under another storage or root: the
                    // held one has left and this one is new (R22 part 5),
                    // but the sync root is the home mount's place whatever
                    // its id. So it is synced with the new one as after a
                    // lost database: nothing held of the old is trusted.
                    changed_storages.insert(m.storage.clone());
                    changed_storages.insert(info.storage.clone());
                    m.storage.clone_from(&info.storage);
                    m.root_remote = info.root.clone();
                    self.resync_after_restore(env, &mut m, &mut batch)?;
                    m
                }
                // (Another mount under a held id: `mounts_that_left`.)
                _ => {
                    changed_storages.insert(info.storage.clone());
                    let before = forgotten.iter().find(|f| f.id == info.id);
                    let mut m = self.new_mount(info, kind, &path, is_home, before, &mut batch)?;
                    m.selected |= before.is_some_and(|f| f.allowed);
                    m
                }
            };
            if same && row.has_left() {
                // The same mount came back (R6): it is made from Hearth, as
                // a root without history (R5). Its old folder is set aside.
                changed_storages.insert(info.storage.clone());
                row.selected = info.prompt != "ask";
                batch.push(Write::Reselect(row.root_node));
                self.resync_untrusted(env, &mut row, &mut batch)?;
                // Its folder removed from the disk before it came back was
                // not this mount's folder removed: it is made again.
                self.forget_removed_folder_of_returned_mount(env, row.root_node, &mut batch)?;
            } else if same && row.epoch != info.epoch {
                // Hearth was restored (6.8, R22 part 2). A listing under
                // way starts again, as a resync without the base.
                self.resync_after_restore(env, &mut row, &mut batch)?;
            }
            let rights_changed = row.perms.0 != info.perms;
            let path_changed = row.local_path != path;
            let old_path = row.local_path.clone();
            row.kind = kind;
            row.epoch.clone_from(&info.epoch);
            row.local_path = path;
            row.perms = Perms(info.perms);
            row.owner.clone_from(&info.owner);
            row.owner_name.clone_from(&info.owner_name);
            row.trash = info.trash;
            row.versions = info.versions;
            row.prompt_ask = info.prompt == "ask";
            batch.push(Write::PutNode(row.root_node, row.id.clone()));
            if rights_changed {
                // What was refused against the rights held before is
                // judged afresh against these, and a move refused for
                // rights is planned again on them (R18 undoes it only
                // where these rights refuse it too: the fifth review, F3).
                self.refused_against_held_rights.clear();
                self.refused_moves.clear();
            }
            if rights_changed || path_changed {
                // Items listed as read-only, or a mount the person moved in
                // the web app, are planned again.
                for n in self.store.mount_nodes(&row.id)? {
                    batch.push(Write::MarkDirty(n));
                }
            }
            // What the person keeps at the mount's old place (listed
            // `mount_place_taken`, a node of the mount around it) is planned
            // again too: the place is free now, and it goes up there (the
            // lead's ruling of 2026-12-02, a mount Hearth moves after its
            // folder was deleted on the device).
            if path_changed
                && !old_path.is_empty()
                && let Some(root) = self.root
                && let Some(n) =
                    view::local_node_at(&self.store, root, &old_path, &self.cfg.volume)?
                && n != row.root_node
            {
                batch.push(Write::MarkDirty(n));
            }
            if is_home {
                self.root = Some(row.root_node);
            }
            // What is listed of the mount's folder is decided again
            // with the mount as it now is, by the planner, which lists
            // it again where its reason stands. Taken away and not
            // decided again, a mount whose folder the person removed
            // lost its `mount_root_missing` at the next mounts answer
            // (another mount moved), though that hold is durable (the
            // ruling of 2026-12-02, point 1; the simulator's seed
            // 20645).
            if self.is_listed(row.root_node)? {
                // Hearth's answer says nothing about the disk's refusal to
                // let the folder be read (E140).
                if !self.stays_unreadable(row.root_node)? {
                    batch.push(Write::DelProblem(Subject::Node(row.root_node)));
                }
                batch.push(Write::MarkDirty(row.root_node));
            }
            batch.push(Write::PutMount(row));
        }
        // The home mount under another id: the sync root cannot leave. What
        // was held of the old one is dropped and its nodes pass to the new
        // home mount, which is listed from the start: a sync by content, as
        // after a lost database.
        for m in &held {
            if Some(m.root_node) != self.root || infos.iter().any(|i| i.id == m.id) {
                continue;
            }
            changed_storages.insert(m.storage.clone());
            self.drop_held_of_mount(env, m, &mut batch)?;
            for n in self.store.mount_nodes(&m.id)? {
                batch.push(Write::PutNode(n, home.id.clone()));
            }
            batch.push(Write::DelMount(m.id.clone()));
        }
        self.relist_mounts_of(&held, &infos, &changed_storages, &mut batch);
        self.commit(batch)?;
        self.mounts_stale = false;
        self.wake_all_mounts();
        Ok(())
    }

    /// Entries may have passed between mounts of a storage that gained or
    /// lost a mount: those mounts are listed again (sync-api.md 4).
    fn relist_mounts_of(
        &mut self,
        held: &[MountRow],
        infos: &[crate::remote::MountInfo],
        storages: &std::collections::BTreeSet<String>,
        batch: &mut Vec<Write>,
    ) {
        for m in held {
            if infos.iter().any(|i| i.id == m.id)
                && storages.contains(&m.storage)
                && m.cursor.is_some()
                && m.listing.is_none()
            {
                let mut again = m.clone();
                if let Some(Write::PutMount(r)) = batch
                    .iter()
                    .rev()
                    .find(|w| matches!(w, Write::PutMount(r) if r.id == m.id))
                {
                    again = r.clone();
                }
                if again.listing.is_none() && again.cursor.is_some() {
                    let generation = self.new_generation();
                    again.listing = Some(Listing {
                        reason: ListReason::Relist,
                        page: None,
                        cursor: None,
                        generation,
                    });
                    batch.push(Write::PutMount(again));
                }
            }
        }
    }

    /// The mounts held that Hearth's answer has no more (R6), before
    /// anything of the answer is taken up: a mount may arrive at the place
    /// of one that leaves in the same answer (`make_way_for_mounts`). Not
    /// the home mount, whose place is the sync root.
    ///
    /// Two mounts of the answer are not the held one either. Another mount
    /// under a held id: the held one has left, and nothing of its folder is
    /// ever sent into the new one (R22). And a mount that left and is back,
    /// where Hearth's place for it is not where its old folder stands (the
    /// lead's ruling Q3, 2026-11-29; or the person moved that folder): the
    /// old folder is in nobody's way and stays as it is, shut out and
    /// listed, and its nodes pass to the home mount.
    fn mounts_that_left(
        &mut self,
        env: &mut Env<'_>,
        infos: &[crate::remote::MountInfo],
        home: &MountId,
        now: i64,
    ) -> EngineResult<()> {
        let mut batch = Vec::new();
        let mut storages = std::collections::BTreeSet::new();
        let mut stay = Vec::new();
        for m in self.store.mounts()? {
            if Some(m.root_node) == self.root || m.id == *home {
                stay.push(m);
                continue;
            }
            let Some(info) = infos.iter().find(|i| i.id == m.id) else {
                if !m.has_left() {
                    storages.insert(m.storage.clone());
                    self.mount_left(env, &m, None, now, &mut batch)?;
                }
                continue;
            };
            let same = m.storage == info.storage && m.root_remote == info.root;
            if same && !(m.has_left() && self.stands_elsewhere(&m, &place_of(info))?) {
                stay.push(m);
                continue;
            }
            storages.insert(m.storage.clone());
            self.mount_left(env, &m, Some(home), now, &mut batch)?;
            batch.push(Write::DelMount(m.id));
        }
        if batch.is_empty() {
            return Ok(());
        }
        self.relist_mounts_of(&stay, infos, &storages, &mut batch);
        self.commit(batch)
    }

    /// Whether the folder of a mount that left stands at another place than
    /// `path`, Hearth's place for the mount now.
    fn stands_elsewhere(&self, m: &MountRow, path: &[String]) -> EngineResult<bool> {
        if m.local_path != path {
            return Ok(true);
        }
        let here = self.store.node(m.root_node)?.and_then(|r| r.local);
        let (Some(_), Some(root)) = (here, self.root) else {
            return Ok(false);
        };
        let at = view::local_node_at(&self.store, root, path, &self.cfg.volume)?;
        Ok(at != Some(m.root_node))
    }

    /// Makes way for each mount that arrives, new or back (R6). Hearth is
    /// the source of truth: a folder that a mount left at its place is of
    /// before, so it is set aside whole, and the mount is made from Hearth.
    /// Joined by content, as it was, what Hearth had deleted or renamed
    /// meanwhile came back for everyone (E144). Returns the mounts whose
    /// place is not free yet: they wait, listed, and are tried again. None
    /// when a folder was moved, after which all of this is asked afresh.
    ///
    /// Before anything of the answer is written: a batch begun earlier could
    /// bring back pictures that this takes away.
    fn make_way_for_mounts(
        &mut self,
        env: &mut Env<'_>,
        infos: &[crate::remote::MountInfo],
        home: &MountId,
        now: i64,
    ) -> EngineResult<Option<std::collections::BTreeSet<MountId>>> {
        let mut waiting = std::collections::BTreeSet::new();
        let mut in_the_way = std::collections::BTreeSet::new();
        let held = self.store.mounts()?;
        for info in infos {
            if info.id == *home || MountKind::parse(&info.kind).is_none() {
                continue;
            }
            let old = held.iter().find(|m| m.id == info.id);
            let arrives = old.is_none_or(MountRow::has_left);
            // One already taken up that has no folder yet has not arrived
            // on the device either.
            if !arrives
                && let Some(m) = old
                && self
                    .store
                    .node(m.root_node)?
                    .is_some_and(|r| r.local.is_some())
            {
                continue;
            }
            let own = old.filter(|m| m.has_left()).map(|m| m.root_node);
            let mut left: Vec<NodeId> = own.into_iter().collect();
            left.extend(
                self.left_folder_at(&place_of(info))?
                    .filter(|n| own != Some(*n)),
            );
            for n in left {
                let why = match self.try_old_copy(env, n)? {
                    OldCopy::NotInTheWay => continue,
                    OldCopy::SetAside => return Ok(None),
                    OldCopy::Stays(why) => why,
                };
                in_the_way.insert(n);
                if arrives {
                    waiting.insert(info.id.clone());
                }
                let words = format!("{}: {why}", crate::plan::OLD_COPY_IN_THE_WAY);
                let listing =
                    self.problem_write(Subject::Node(n), ProblemKind::MountGone, words, now)?;
                self.commit(vec![listing])?;
            }
        }
        self.old_copy_tries.retain(|n, _| in_the_way.contains(n));
        self.old_copy_retry_ns = self.old_copy_tries.values().map(|t| t.next_ns).min();
        // In nobody's way any more: the mount that waited has left again.
        let mut batch = Vec::new();
        for p in self.store.problems()? {
            if let Subject::Node(n) = p.subject
                && p.reason.starts_with(crate::plan::OLD_COPY_IN_THE_WAY)
                && !in_the_way.contains(&n)
            {
                let words = crate::plan::NO_LONGER_SHARED.into();
                batch.push(self.problem_write(
                    Subject::Node(n),
                    ProblemKind::MountGone,
                    words,
                    now,
                )?);
            }
        }
        if !batch.is_empty() {
            self.commit(batch)?;
        }
        Ok(Some(waiting))
    }

    /// The mounts that go on under another id (sync-api.md 4, changelog
    /// (aa) of 2026-12-27): an item shared with the person several times is
    /// one mount, named by the share that holds its place, and when that
    /// share ends the same answer has the old id gone and another in it,
    /// with the same `storage` and `root`. It is the same folder with the
    /// same entries, so the mount held takes the new id with everything
    /// held of it, bases too, and what the person did in it goes up as
    /// before. Only its cursor names the old mount: it is listed again, and
    /// what the listing lacks is held as departed (`ListReason::Relist`).
    ///
    /// A mount that left earlier (R6) takes the new id as it is, and comes
    /// back as under its own (`refresh_mounts`).
    ///
    /// Taken for a mount of its own, the new one had the root node of the
    /// one that left (`new_mount` finds it by its entry): one node was the
    /// root of a synced and of a shut-out mount, and what the person added,
    /// renamed or edited there did not go up, mostly with nothing listed
    /// (E132).
    ///
    /// Two mounts held with one root node (an answer from before (aa) named
    /// both): when one goes and the other stays, or takes its new id, what
    /// is held of the one that goes passes to it. Left as a mount that was
    /// withdrawn, it shut the shared root node out of sync, and everything
    /// in the folder of the mount that stays with it.
    ///
    /// Batches of their own, before the answer is acted on: a stop after one
    /// leaves a mount to be listed, and the answer's tag is not yet kept.
    fn mounts_under_another_id(
        &mut self,
        answered: &[crate::remote::MountInfo],
    ) -> EngineResult<()> {
        let mut going = self.store.mounts()?;
        going.retain(|m| Some(m.root_node) != self.root && !answered.iter().any(|i| i.id == m.id));
        // One still synced before one that left earlier.
        going.sort_by_key(MountRow::has_left);
        for m in going {
            let Some(info) = answered.iter().find(|i| {
                !i.path.is_empty()
                    && MountKind::parse(&i.kind).is_some()
                    && i.storage == m.storage
                    && i.root == m.root_remote
            }) else {
                continue;
            };
            let mounts = self.store.mounts()?;
            let mut row = match mounts.into_iter().find(|h| h.id == info.id) {
                // A folder of its own, or one that left earlier: R6.
                Some(h) if m.has_left() || h.root_node != m.root_node => continue,
                Some(h) => h,
                None => MountRow {
                    id: info.id.clone(),
                    cursor: None,
                    ..m.clone()
                },
            };
            if !row.has_left() && !m.has_left() {
                // A listing under way that trusts nothing held stays one:
                // begun again as a `Relist` it kept bases from a past
                // Hearth no longer has. A first one stays so only where
                // nothing is held through the other mount either.
                let reasons = [&row.listing, &m.listing].map(|l| l.as_ref().map(|l| l.reason));
                let reason = if reasons.contains(&Some(ListReason::Untrusted)) {
                    ListReason::Untrusted
                } else if reasons == [Some(ListReason::First); 2] {
                    ListReason::First
                } else {
                    ListReason::Relist
                };
                // What is held through `m` is of its epoch: where that is
                // not the answer's, all is compared by content, as after a
                // restore (`refresh_mounts`).
                if m.epoch != info.epoch {
                    row.epoch.clone_from(&m.epoch);
                }
                if reason != ListReason::Relist {
                    row.cursor = None;
                }
                row.caught_up = false;
                row.listing = Some(Listing {
                    reason,
                    page: None,
                    cursor: None,
                    generation: self.new_generation(),
                });
            }
            let mut batch = vec![Write::PutMount(row)];
            for n in self.store.mount_nodes(&m.id)? {
                batch.push(Write::PutNode(n, info.id.clone()));
                // Under this mount's rights and place it is planned again.
                batch.push(Write::MarkDirty(n));
                if let Some(mut r) = self.store.node(n)?.and_then(|rec| rec.remote)
                    && r.mount == m.id
                {
                    r.mount = info.id.clone();
                    batch.push(Write::PutRemote(r));
                }
            }
            // The whole listing brings what these were to bring.
            for f in self.store.folder_lists()? {
                if f.mount == m.id {
                    batch.push(Write::DelFolderList(f.mount, f.folder));
                }
            }
            // Q1's marker names the mounts known before a lost database.
            if let Some(known) = self.store.meta(MetaKey::LostDatabaseMounts)?
                && known.lines().any(|id| id == m.id.0)
            {
                let ids: std::collections::BTreeSet<&str> = known
                    .lines()
                    .map(|id| if id == m.id.0 { info.id.0.as_str() } else { id })
                    .collect();
                let ids: Vec<&str> = ids.into_iter().collect();
                batch.push(Write::PutMeta(MetaKey::LostDatabaseMounts, ids.join("\n")));
            }
            batch.push(Write::DelMount(m.id.clone()));
            self.wake.remove(&m.id);
            self.mount_holds.remove(&m.id);
            self.commit(batch)?;
        }
        Ok(())
    }

    /// The root node a mount of a replaced instance had, when its folder is
    /// still at the new mount's place on the disk: the device's store knew
    /// that folder as this mount's (the lead's ruling on E49, case (a)),
    /// so it is the new mount's root and is synced by content, as after a
    /// restore without a base (R22). Without it the folder kept a node of
    /// its own, was planned as a new folder of the mount around it and
    /// made at the mount's place in the person's own files, and the new
    /// root waited for its name for good. Any other folder at the place is
    /// not taken here: the planner decides it by the ruling's case (b)
    /// (`Planner::mount_place_taken`).
    fn known_folder_of(
        &self,
        before: &ForgottenMount,
        path: &[String],
    ) -> EngineResult<Option<NodeId>> {
        let root = match self.root {
            Some(r) => r,
            None => match self.store.meta(MetaKey::RootNode)? {
                Some(v) => NodeId(v.parse().unwrap_or(0)),
                None => return Ok(None),
            },
        };
        if path.is_empty()
            || view::local_node_at(&self.store, root, path, &self.cfg.volume)? != Some(before.root)
        {
            return Ok(None);
        }
        let is_folder = self
            .store
            .node(before.root)?
            .and_then(|r| r.local)
            .is_some_and(|l| l.kind == Kind::Folder);
        Ok(is_folder.then_some(before.root))
    }

    /// The folder at a mount's place, where it is one that a mount left on
    /// the device (R6): of a mount still held as left, or of one whose
    /// nodes passed to the home mount (`mount_left`, `rehome`).
    fn left_folder_at(&self, path: &[String]) -> EngineResult<Option<NodeId>> {
        let Some(root) = self.root else {
            return Ok(None);
        };
        let Some(n) = view::local_node_at(&self.store, root, path, &self.cfg.volume)? else {
            return Ok(None);
        };
        let held = self.store.mounts()?;
        let left = held.iter().any(|m| m.root_node == n && m.has_left())
            || (self.store.unselected()?.contains(&n)
                && !held.iter().any(|m| m.root_node == n)
                && self
                    .store
                    .problem(&Subject::Node(n))?
                    .is_some_and(|p| p.kind == ProblemKind::MountGone));
        Ok(left.then_some(n))
    }

    /// Moves the folder (or file) a mount left on the device to
    /// `.hearthsync/recovered/`, whole and in one rename, because a mount
    /// arrives at its place: nothing of it is sent, compared or removed,
    /// and it is listed there once. Otherwise why it stays, for the listing.
    ///
    /// Recorded before the rename: a stop between the two leaves a record
    /// of nothing, which the next start takes back
    /// (`take_stock_of_recovered`), never a kept folder without one. The
    /// listing says that it is still to be looked through, until the rename
    /// is durable and what went along is let go of. What is known in the
    /// folder only then: let go of before, a stop with the folder still in
    /// its place left the person's own files in it without their bases, and
    /// they were moved out of it. What no read has seen in it yet is let go
    /// of with the record: only this look knows that it is there, and the
    /// person may take the kept folder away before the next one. Should the
    /// folder stay after all, Hearth's entry comes down again at its place.
    fn set_old_copy_aside(&mut self, env: &mut Env<'_>, folder: NodeId) -> EngineResult<OldCopy> {
        let Some(l) = self.store.node(folder)?.and_then(|r| r.local) else {
            return Ok(OldCopy::NotInTheWay);
        };
        let Some(from) = view::local_path(&self.store, folder)? else {
            return Ok(OldCopy::NotInTheWay);
        };
        let meta = match self.outside(env)?.fs.stat(&from) {
            Ok(Some(meta)) => meta,
            Ok(None) => {
                self.old_copy_is_gone(env, folder)?;
                return Ok(OldCopy::NotInTheWay);
            }
            Err(e) => return Ok(OldCopy::Stays(e.to_string())),
        };
        if l.kind == Kind::Folder {
            match self.outside(env)?.fs.list_dir(&from) {
                Ok(inside) if inside.is_empty() => {
                    // The mount takes an empty folder at its place (E49).
                    let mut b = self.bases_below(folder)?;
                    if !self.is_mount_root(folder)? {
                        b.push(Write::Reselect(folder));
                        b.push(Write::DelProblem(Subject::Node(folder)));
                        b.push(Write::MarkDirty(folder));
                    }
                    self.commit(b)?;
                    return Ok(OldCopy::NotInTheWay);
                }
                Ok(_) => {}
                Err(e) => return Ok(OldCopy::Stays(e.to_string())),
            }
        }
        let Some(looked) = self.looked_at(env, &l, &from, &meta)? else {
            if l.kind == Kind::File {
                return Ok(OldCopy::Stays("it was changed and is read first".into()));
            }
            // Another folder than the one the mount left is the person's
            // own. What was known in the old one is not deleted on Hearth.
            let b = self.bases_below(folder)?;
            self.commit(b)?;
            return Ok(OldCopy::NotInTheWay);
        };
        let unread = match self.may_be_set_aside(env, &from)? {
            Ok(unread) => unread,
            Err(why) => return Ok(OldCopy::Stays(why)),
        };
        let Some(name) = from.file_name().cloned() else {
            return Ok(OldCopy::NotInTheWay);
        };
        self.make_durable()?;
        let (id, kept) = match self.recovered_place(env, &name) {
            Ok(place) => place,
            Err(e) => return Ok(OldCopy::Stays(e.to_string())),
        };
        let now = self.timeline.now(env.clock);
        let record = Write::PutRecovered(crate::tree::RecoveredRow {
            id,
            original: from.clone(),
            place: kept.clone(),
            hash: None,
            size: meta.size,
            at_ns: env.clock.now_ns(),
        });
        let listing = self.problem_write(
            Subject::Path(kept.clone()),
            ProblemKind::Recovered,
            crate::plan::OLD_COPY_NOT_LOOKED_THROUGH.into(),
            now,
        )?;
        let mut writes = self.let_go_of(&unread)?;
        writes.extend([record, listing]);
        self.commit(writes)?;
        self.make_durable()?;
        if let Err(e) = super::exec::looks::rename_looked(self.outside(env)?.fs, looked, &kept) {
            self.commit(vec![
                Write::DelRecovered(id),
                Write::DelProblem(Subject::Path(kept)),
            ])?;
            return Ok(OldCopy::Stays(e.to_string()));
        }
        self.old_copies_unflushed.insert(kept);
        if self.flush_old_copies(env)? {
            self.old_copy_is_gone(env, folder)?;
            self.look_in_old_copies(env)?;
        }
        Ok(OldCopy::SetAside)
    }

    /// The old copies set aside whose listing says that they are still to
    /// be looked through.
    pub(super) fn old_copies_to_look_through(
        &self,
    ) -> EngineResult<Vec<crate::tree::RecoveredRow>> {
        let mut out = self.store.recovered()?;
        if out.is_empty() {
            return Ok(out);
        }
        let listed: std::collections::BTreeSet<crate::names::LocalPath> = self
            .store
            .path_problems()?
            .into_iter()
            .filter(|p| {
                p.reason
                    .starts_with(crate::plan::OLD_COPY_NOT_LOOKED_THROUGH)
            })
            .filter_map(|p| match p.subject {
                Subject::Path(at) => Some(at),
                Subject::Node(_) => None,
            })
            .collect();
        out.retain(|r| listed.contains(&r.place));
        Ok(out)
    }

    /// Makes the renames of the old copies just set aside durable (E28).
    /// False when a flush failed: it is tried again, and nothing else is
    /// done before (`run`), so that a power cut that undoes the rename
    /// finds the folder still known as the old copy. Taken for gone, it
    /// stood in the way of its own share as a folder of the person's.
    ///
    /// Only a failure of the disk is waited for. A folder that is gone, is
    /// no folder any more or may not be read will not be flushed however
    /// often it is asked, and the device is not stopped for it.
    pub(super) fn flush_old_copies(&mut self, env: &mut Env<'_>) -> EngineResult<bool> {
        for r in self.old_copies_to_look_through()? {
            if !self.old_copies_unflushed.contains(&r.place) {
                continue;
            }
            for dir in [r.place.parent(), r.original.parent()]
                .into_iter()
                .flatten()
            {
                match self.outside(env)?.fs.sync_dir(&dir) {
                    Ok(())
                    | Err(FsError::NotFound | FsError::NotAFolder | FsError::PermissionDenied) => {}
                    Err(FsError::RootUnavailable) => {
                        self.pause = Some(super::PauseReason::RootUnavailable);
                        return Ok(false);
                    }
                    Err(e) => {
                        let next = self.timeline.now(env.clock).saturating_add(super::secs(60));
                        self.old_copy_look_ns = Some(next);
                        self.list_not_looked_through(env, r.place, &e.to_string())?;
                        return Ok(false);
                    }
                }
            }
            self.old_copies_unflushed.remove(&r.place);
        }
        // One the person has taken away meanwhile has no row to go by.
        self.old_copies_unflushed.clear();
        Ok(true)
    }

    /// Lets go of what the person carried into an old copy after the look
    /// before its rename: it went along, and with its base it would read as
    /// deleted by them and be deleted on Hearth. Until this is done nothing
    /// that is missing is taken for deleted
    /// (`hold_what_may_stand_elsewhere`), also after a stop: the listing
    /// keeps that it is still to be done.
    pub(super) fn look_in_old_copies(&mut self, env: &mut Env<'_>) -> EngineResult<()> {
        self.old_copy_look_ns = None;
        for r in self.old_copies_to_look_through()? {
            let began = self.timeline.now(env.clock);
            match self.carried_into(env, &r.place)? {
                Ok(late) => {
                    let mut writes = self.let_go_of(&late)?;
                    writes.push(self.problem_write(
                        Subject::Path(r.place),
                        ProblemKind::Recovered,
                        crate::plan::OLD_COPY_KEPT.into(),
                        began,
                    )?);
                    self.commit(writes)?;
                }
                Err(why) => {
                    let next = self.next_try_after(env, began);
                    let sooner = self.old_copy_look_ns.map_or(next, |t| t.min(next));
                    self.old_copy_look_ns = Some(sooner);
                    self.list_not_looked_through(env, r.place, &why)?;
                }
            }
        }
        // What was held for this is decided afresh.
        self.missing_rest = None;
        Ok(())
    }

    /// Lists an old copy as still to be looked through, and why that waits.
    fn list_not_looked_through(
        &mut self,
        env: &mut Env<'_>,
        place: crate::names::LocalPath,
        why: &str,
    ) -> EngineResult<()> {
        let words = format!("{}: {why}", crate::plan::OLD_COPY_NOT_LOOKED_THROUGH);
        let subject = Subject::Path(place);
        if self
            .store
            .problem(&subject)?
            .is_some_and(|p| p.reason == words)
        {
            return Ok(());
        }
        let now = self.timeline.now(env.clock);
        let listing = self.problem_write(subject, ProblemKind::Recovered, words, now)?;
        self.commit(vec![listing])
    }

    /// Takes the bases and pictures of the items `carried` into an old copy
    /// (`carried_into`) and of everything below them. An operation of one
    /// is no reason to wait: it ends as for any item gone from its place,
    /// while waiting for it here waited for itself, since an operation of a
    /// missing item waits until the item is decided. A creation loses the
    /// name it was sent under, in the journal, so over a stop too: what
    /// Hearth made of it is then nobody's here and comes down like any
    /// entry. Adopted, it had a base and no file, and was deleted on
    /// Hearth as if the person had deleted it. A share that is still
    /// given and was carried in keeps what is known of it: the scans find
    /// its folder missing, which deletes nothing.
    fn let_go_of(&mut self, carried: &[NodeId]) -> EngineResult<Vec<Write>> {
        let mut shares = Vec::new();
        for m in self.store.mounts()? {
            if !m.has_left() && carried.contains(&m.root_node) {
                shares.extend(view::local_path(&self.store, m.root_node)?);
            }
        }
        let mut going = std::collections::BTreeSet::new();
        for n in carried {
            for inside in self.with_all_below(*n)? {
                let at = view::local_path(&self.store, inside)?;
                if !at.is_some_and(|at| shares.iter().any(|s| at.0.starts_with(&s.0))) {
                    going.insert(inside);
                }
            }
        }
        let mut writes = Vec::new();
        let mut removed = std::collections::BTreeSet::new();
        for n in &going {
            writes.push(Write::DelSynced(*n));
            self.leave_missing(*n, &mut writes)?;
        }
        for n in carried.iter().filter(|n| going.contains(n)) {
            self.remove_local_subtree(*n, &mut writes, &mut removed)?;
        }
        for mut op in self.store.ops()? {
            if going.contains(&op.node)
                && matches!(op.kind, OpKind::UploadNew | OpKind::MkdirRemote)
            {
                op.target_name = None;
                writes.push(Write::PutOp(op));
            }
        }
        Ok(writes)
    }

    /// `set_old_copy_aside`, not before its next try is due. A folder with
    /// much in it takes long to look through and nothing else runs
    /// meanwhile, so the rest is as `next_try_after` says.
    fn try_old_copy(&mut self, env: &mut Env<'_>, folder: NodeId) -> EngineResult<OldCopy> {
        let began = self.timeline.now(env.clock);
        if let Some(t) = self.old_copy_tries.get(&folder)
            && began < t.next_ns
        {
            return Ok(OldCopy::Stays(t.why.clone()));
        }
        let out = self.set_old_copy_aside(env, folder)?;
        if let OldCopy::Stays(why) = &out {
            let next_ns = self.next_try_after(env, began);
            let at = view::local_path(&self.store, folder)?;
            let why = why.clone();
            self.old_copy_tries
                .insert(folder, OldCopyTry { next_ns, why, at });
        }
        Ok(out)
    }

    /// When what was begun at `began` and just failed is tried again: after
    /// four times as long as it took, a minute at least and an hour at most.
    fn next_try_after(&self, env: &Env<'_>, began: i64) -> i64 {
        let ended = self.timeline.now(env.clock);
        let rest = ended.saturating_sub(began).max(0).saturating_mul(4);
        ended.saturating_add(rest.clamp(super::secs(60), super::secs(3600)))
    }

    /// Whether a folder that waits for its next try (`old_copy_tries`) is no
    /// longer where it was: the person moved or deleted it, and a scan has
    /// seen it. The place is asked about now, not at the next try, which may
    /// be an hour away.
    fn a_tried_place_is_free(&mut self) -> EngineResult<bool> {
        let mut free = Vec::new();
        for (n, t) in &self.old_copy_tries {
            if view::local_path(&self.store, *n)? != t.at {
                free.push(*n);
            }
        }
        for n in &free {
            self.old_copy_tries.remove(n);
        }
        Ok(!free.is_empty())
    }

    /// Whether the folder at `from` may be set aside as it stands now, with
    /// what the person carried into it that no read has seen yet. The
    /// error: why it must stay for now.
    fn may_be_set_aside(
        &mut self,
        env: &mut Env<'_>,
        from: &crate::names::LocalPath,
    ) -> EngineResult<Result<Vec<NodeId>, String>> {
        for other in self.store.mounts()? {
            if !other.has_left() && self.is_below(other.root_node, from)? {
                return Ok(Err("another shared folder is inside it".into()));
            }
        }
        let in_flight = self.nodes_in_flight(&self.store.ops()?)?;
        for n in &in_flight {
            if self.is_below(*n, from)? {
                return Ok(Err("a file in it is still being worked on".into()));
            }
        }
        let carried_in = match self.carried_into(env, from)? {
            Ok(nodes) => nodes,
            Err(why) => return Ok(Err(why)),
        };
        for n in &carried_in {
            for inside in self.with_all_below(*n)? {
                if self.is_mount_root(inside)? {
                    return Ok(Err("another shared folder is inside it".into()));
                }
                if in_flight.contains(&inside) {
                    return Ok(Err("a file in it is still being worked on".into()));
                }
            }
        }
        Ok(Ok(carried_in))
    }

    /// Whether the store pictures the node at `top` or below.
    fn is_below(&self, n: NodeId, top: &crate::names::LocalPath) -> EngineResult<bool> {
        Ok(view::local_path(&self.store, n)?.is_some_and(|p| p.0.starts_with(&top.0)))
    }

    /// The node and everything pictured below it.
    fn with_all_below(&self, n: NodeId) -> EngineResult<Vec<NodeId>> {
        let mut all = vec![n];
        let mut next = 0;
        while let Some(at) = all.get(next).copied() {
            all.extend(self.store.local_children(at)?);
            next += 1;
        }
        Ok(all)
    }

    /// Takes the base from everything known in a folder a mount left. Only
    /// the person's own items, moved in, have one there (the ruling of
    /// 2026-12-16 on R6). They go with the folder, and with a base each
    /// would read as deleted by the person and be deleted on Hearth;
    /// without one Hearth's entry comes down again at its place.
    fn bases_below(&self, folder: NodeId) -> EngineResult<Vec<Write>> {
        let mut out = Vec::new();
        for n in self.with_all_below(folder)? {
            if self.store.node(n)?.is_some_and(|r| r.synced.is_some()) {
                out.push(Write::DelSynced(n));
            }
        }
        Ok(out)
    }

    /// The items that stand below the folder `top` on the disk while the
    /// store still pictures them elsewhere: the person moved them in, and
    /// no read has seen it yet. By identity, as `where_nothing_syncs`
    /// looks; one that is also at its pictured place (a second name of one
    /// file) is not such an item. The error: why it cannot be looked
    /// through now.
    fn carried_into(
        &mut self,
        env: &mut Env<'_>,
        top: &crate::names::LocalPath,
    ) -> EngineResult<Result<Vec<NodeId>, String>> {
        let mut out = Vec::new();
        let mut todo = vec![top.clone()];
        while let Some(at) = todo.pop() {
            let inside = match self.outside(env)?.fs.list_dir(&at) {
                Ok(inside) => inside,
                Err(FsError::NotFound | FsError::NotAFolder) => continue,
                Err(e) => return Ok(Err(e.to_string())),
            };
            for entry in inside {
                let kind = match entry.meta.kind {
                    EntryKind::File => Kind::File,
                    EntryKind::Folder => Kind::Folder,
                    EntryKind::Symlink(_) | EntryKind::Special | EntryKind::Placeholder => continue,
                };
                for n in self.store.nodes_by_file_id(entry.meta.file_id)? {
                    let Some(l) = self.store.node(n)?.and_then(|r| r.local) else {
                        continue;
                    };
                    let same = l.kind == kind
                        && match (l.birth_ns, entry.meta.birth_ns) {
                            (Some(known), Some(found)) => super::scan::same_birth(known, found),
                            _ => true,
                        };
                    if !same || self.is_below(n, top)? {
                        continue;
                    }
                    let Some(pictured) = view::local_path(&self.store, n)? else {
                        continue;
                    };
                    match self.outside(env)?.fs.stat(&pictured) {
                        Ok(Some(m)) if m.file_id == entry.meta.file_id => {}
                        Ok(_) | Err(FsError::NotFound | FsError::NotAFolder) => out.push(n),
                        Err(e) => return Ok(Err(e.to_string())),
                    }
                }
                if kind == Kind::Folder {
                    todo.push(at.join(&entry.name));
                }
            }
        }
        Ok(Ok(out))
    }

    /// Drops the pictures of a left folder known to be gone from its place,
    /// so that the arriving mount's own takes it. Asked of the disk again,
    /// a refused look kept them, the next read took the folder for one the
    /// person had removed, and the share never came.
    fn old_copy_is_gone(&mut self, env: &mut Env<'_>, folder: NodeId) -> EngineResult<()> {
        let bases = self.bases_below(folder)?;
        self.commit(bases)?;
        // A folder another mount left inside it went along.
        if let Some(from) = view::local_path(&self.store, folder)? {
            for m in self.store.mounts()? {
                if m.has_left() && m.root_node != folder && self.is_below(m.root_node, &from)? {
                    let mut b = Vec::new();
                    self.note_root_absent(m.root_node, &mut b)?;
                    self.commit(b)?;
                }
            }
        }
        self.absent_roots.insert(folder);
        let mut b = Vec::new();
        self.forget_removed_folder_of_returned_mount(env, folder, &mut b)?;
        if self.is_listed(folder)? {
            b.push(Write::DelProblem(Subject::Node(folder)));
        }
        if !self.is_mount_root(folder)? {
            b.push(Write::Reselect(folder));
        }
        self.commit(b)
    }

    /// The row of a mount the engine did not hold: listed from the start.
    fn new_mount(
        &mut self,
        info: &crate::remote::MountInfo,
        kind: MountKind,
        path: &[String],
        is_home: bool,
        before: Option<&ForgottenMount>,
        batch: &mut Vec<Write>,
    ) -> EngineResult<MountRow> {
        let root_node = if is_home {
            if let Some(v) = self.store.meta(MetaKey::RootNode)? {
                NodeId(v.parse().unwrap_or(0))
            } else {
                let n = self.alloc_node();
                batch.push(Write::PutMeta(MetaKey::RootNode, n.0.to_string()));
                n
            }
        } else {
            // Its root entry may already be held as an entry of the mount
            // around it (overlapping shares, section 4): the same node.
            match self.store.node_by_remote(&info.root)? {
                Some(n) => n,
                None => match before
                    .map(|b| self.known_folder_of(b, path))
                    .transpose()?
                    .flatten()
                {
                    Some(n) => n,
                    None => self.alloc_node(),
                },
            }
        };
        let generation = self.new_generation();
        Ok(MountRow {
            id: info.id.clone(),
            kind,
            storage: info.storage.clone(),
            epoch: info.epoch.clone(),
            root_remote: info.root.clone(),
            root_node,
            local_path: path.to_vec(),
            perms: Perms(info.perms),
            owner: info.owner.clone(),
            owner_name: info.owner_name.clone(),
            trash: info.trash,
            versions: info.versions,
            prompt_ask: info.prompt == "ask",
            selected: info.prompt != "ask",
            cursor: None,
            listing: Some(Listing {
                reason: ListReason::First,
                page: None,
                cursor: None,
                generation,
            }),
            caught_up: false,
            caught_up_round: 0,
        })
    }

    /// A mount left Hearth's list (R6): its local folder stays exactly as
    /// it is, shut out of sync like a folder chosen as not synced, and is
    /// listed once, `no_longer_shared`. Nothing is deleted on either side
    /// and nothing in it is uploaded anywhere. What was held of it from
    /// Hearth is dropped, operations in flight included, and the proofs
    /// that rested on its storage (R22).
    ///
    /// With `rehome` the mount's id is being taken by another mount: its
    /// nodes pass to the home mount (they sit inside the person's own
    /// files on disk), still shut out, so the row can be given to the new
    /// mount. Without, the row is kept in its "left" state, so that the
    /// same mount coming back is recognised.
    fn mount_left(
        &mut self,
        env: &mut Env<'_>,
        m: &MountRow,
        rehome: Option<&MountId>,
        now: i64,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        self.drop_held_of_mount(env, m, batch)?;
        if let Some(home) = rehome {
            for n in self.store.mount_nodes(&m.id)? {
                batch.push(Write::PutNode(n, home.clone()));
            }
        }
        // Listed at its folder, and only once that folder has been read
        // (E44): a root with no local picture yet (a lost database, the
        // folder not read since) has no place to be shown at, and the
        // planner lists it when the read brings it in (R6's listing of a
        // left mount's root, `plan`). Listed before, it showed at the sync
        // root's path.
        if !self.absent_roots.contains(&m.root_node)
            && self
                .store
                .node(m.root_node)?
                .is_some_and(|r| r.local.is_some())
        {
            batch.push(self.problem_write(
                Subject::Node(m.root_node),
                ProblemKind::MountGone,
                crate::plan::NO_LONGER_SHARED.into(),
                now,
            )?);
        }
        // No listing of the mount outlives it where nothing of it is on the
        // disk (I10; E55): its folder the person deleted (listed
        // `MountRootMissing`; its picture is kept while the mount is
        // there, `absent_roots`), or an item of it gone from the disk, is
        // neither on Hearth for this device any more nor anywhere to be
        // shown. What is on the disk keeps its listing, and R6's planning
        // lists the folder `MountGone` once it is read.
        // The planner comes to the same at its next pass (every node of the
        // mount is marked dirty by `drop_held_of_mount` above, and a node
        // of a mount that left is `Clean` but its folder, which is not
        // listed while missing), so this changes no settled point and no
        // test can tell it (mutant N-E55 is equivalent there): it takes the
        // listing away at once, while a pass may wait for other mounts'
        // listings to be read (contract 6.6 rule 7), so no status screen
        // shows a listing of a mount already gone.
        for n in self.store.mount_nodes(&m.id)? {
            let gone_from_disk = (n == m.root_node && self.absent_roots.contains(&n))
                || self.store.node(n)?.is_some_and(|r| r.local.is_none());
            if gone_from_disk && self.is_listed(n)? {
                batch.push(Write::DelProblem(Subject::Node(n)));
            }
        }
        batch.push(Write::Unselect(m.root_node));
        if rehome.is_none() {
            let mut gone = m.clone();
            gone.selected = false;
            gone.cursor = None;
            gone.listing = None;
            gone.caught_up = false;
            batch.push(Write::PutMount(gone));
        }
        self.wake.remove(&m.id);
        self.mount_holds.remove(&m.id);
        Ok(())
    }

    /// Q1's marker, mount by mount: a mount whose root holds its place on
    /// the device as synced (taken by Q1's adoption, or made by a download
    /// where nothing stood) needs the marker no more, and its line goes;
    /// with the last line the marker itself goes. Kept, it let a folder
    /// equal by hash at a mount's later place ((o) b, Q3) be adopted months
    /// after the loss, and what the person added there go into the share
    /// (review 2026-11-30 delta, G11). Read once a planning pass; a store
    /// that lost nothing has no marker and reads one meta value.
    pub(super) fn settle_lost_database_mounts(&mut self) -> EngineResult<()> {
        let Some(lines) = self.store.meta(MetaKey::LostDatabaseMounts)? else {
            return Ok(());
        };
        // Still waiting for the first mounts answer after the loss.
        if lines.is_empty() {
            return Ok(());
        }
        let mounts = self.store.mounts()?;
        let mut left = Vec::new();
        for id in lines.lines() {
            // The home mount's place is the sync root, which no folder of
            // the person's can stand at. A share's line goes once its root
            // holds the place as synced. "On the disk" alone would do the
            // same today (mutant R-G11a of the review of 2026-12-01 is
            // equivalent): once the root has a local picture, any folder
            // read at that name is the root's by rule 2 of the scan, so Q1
            // is not asked about the place again before the root's base is
            // recorded, its next planning pass; only a folder confirmed
            // gone after a quiet period frees the place. The base is the
            // rule's word, "Q1 has decided and it held", and is kept.
            let rooted = match mounts.iter().find(|m| m.id.0 == id) {
                Some(m) if m.local_path.is_empty() => true,
                Some(m) => self
                    .store
                    .node(m.root_node)?
                    .is_some_and(|r| r.local.is_some() && r.synced.is_some()),
                None => false,
            };
            if !rooted {
                left.push(id);
            }
        }
        if left.len() == lines.lines().count() {
            return Ok(());
        }
        self.commit(vec![if left.is_empty() {
            Write::DelMeta(MetaKey::LostDatabaseMounts)
        } else {
            Write::PutMeta(MetaKey::LostDatabaseMounts, left.join("\n"))
        }])
    }

    /// Drops what the engine held of a mount from Hearth: the remote
    /// pictures, the bases (and with them the held ids) and the operations
    /// in flight (sync-api.md 6.8; R22 part 2). The disk's pictures
    /// stay, so nothing is deleted: every node is planned again from what
    /// is on disk and what Hearth lists.
    ///
    /// Operations: one that only finishes a change already begun on the
    /// disk (a rename half done, a replaced file waiting for its check)
    /// stays, since dropping it would leave a file between two places; an
    /// upload whose session exists aborts it first (R26); every other one
    /// is dropped.
    ///
    /// Holds: every hold the engine keeps on a node of the mount because
    /// of something Hearth answered goes too, in memory and, for the E23
    /// hold of a node with an entry, in the store (`MetaKey::
    /// RefusedEntries`, rewritten by `commit` with `batch`). A refusal's
    /// hold names an entry id of the past: kept, it had the next start
    /// read that id while the listing was untrusted (review 2026-11-30
    /// delta, G1). The same goes for a lock's end, a move refused for
    /// rights, a write refused against the rights held (a fact about
    /// Hearth's rights: kept, the first refusal after a restore counted
    /// as a second, and the item stayed listed for good; the fourth
    /// review, must fix 1), a circle's step-aside choice and a count of
    /// failed hashes (which names Hearth's etag); and, for each operation of the mount,
    /// the reason it was to be listed for after its abort, its circle's
    /// refusal and its wait for the feed's echo. Each node is planned
    /// again from what the listing says, as after a restart.
    fn drop_held_of_mount(
        &mut self,
        env: &mut Env<'_>,
        m: &MountRow,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        let nodes: std::collections::BTreeSet<NodeId> =
            self.store.mount_nodes(&m.id)?.into_iter().collect();
        // The nodes of the operations that stay (below): their files are
        // between two places, and the operation's own check reads them.
        let mut kept_in_flight = std::collections::BTreeSet::new();
        for op in self.store.ops()? {
            if super::startup::begun_on_disk(&op) || op.state == OpState::Aborting {
                kept_in_flight.extend(self.nodes_in_flight(std::slice::from_ref(&op))?);
            }
        }
        for n in &nodes {
            let Some(rec) = self.store.node(*n)? else {
                continue;
            };
            if rec.remote.is_some() {
                batch.push(Write::DelRemote(*n));
            }
            if rec.synced.is_some() {
                batch.push(Write::DelSynced(*n));
            }
            // R27 as the lead ruled it (docs/decisions.md, 2026-12-06): a
            // base is taken up again only for content read after the
            // bases went. A hash held from before is a past reading: the
            // file may be denied, held open or behind a replaced root now,
            // or changed where no read saw it. It is forgotten, and the
            // file read again: a file the disk refuses stays without a
            // base and listed until it is read (3.5's creation row then
            // decides). The cost is one read of the mount's files, once
            // per restore, as after a lost database. A node whose operation
            // has begun on the disk keeps its hash: its file is between two
            // places, and read again at its name it was taken for the
            // person's (an outside storage's trash step or its undoing,
            // held at a restore: Hearth's content lost, or the removal sent
            // round for ever; `tests::rc24_restore_in_flight`, the review's
            // mutant `restore-ignore-inflight`).
            if let Some(l) = rec.local.as_ref()
                && l.kind == Kind::File
                && l.hash.is_some()
                && !kept_in_flight.contains(n)
            {
                let mut unread = l.clone();
                unread.hash = None;
                batch.push(Write::PutLocal(unread));
                self.hash_queue.insert(*n);
            }
            batch.push(Write::MarkDirty(*n));
        }
        let mut ops_of_mount = std::collections::BTreeSet::new();
        for op in self.store.ops()? {
            let members = self.nodes_in_flight(std::slice::from_ref(&op))?;
            if members.is_disjoint(&nodes) {
                continue;
            }
            ops_of_mount.insert(op.id);
            if super::startup::begun_on_disk(&op) || op.state == OpState::Aborting {
                continue;
            }
            self.runtime.remove(&op.id);
            if super::exec::has_session(&op) {
                let mut op = op;
                op.state = OpState::Aborting;
                op.next_try_ns = None;
                batch.push(Write::PutOp(op));
            } else if !Self::downloaded_temp_cleared(self.outside_for_another(env)?, &op) {
                // Not yet swapped in: its temp file holds only bytes Hearth
                // has, and the operation stays until its removal is
                // durable (E29). The removal is made for this operation,
                // not for the step under way (a resync started by a
                // refusal of another file's write): everything committed
                // is durable first, its own rows among them.
                let mut op = op;
                op.state = OpState::Aborting;
                op.next_try_ns = None;
                batch.push(Write::PutOp(op));
            } else {
                batch.push(Write::DelOp(op.id));
                // A circle carried through on Hearth may have members in
                // other mounts: they are planned again too (R22 drops the
                // operation, R53 point 6).
                for n in members {
                    batch.push(Write::MarkDirty(n));
                }
            }
        }
        // A folder listing of the mount is not needed any more: whatever
        // follows (a whole listing, or nothing for a mount that left)
        // brings or drops everything below it.
        for f in self.store.folder_lists()? {
            if f.mount == m.id {
                batch.push(Write::DelFolderList(f.mount, f.folder));
            }
        }
        // Every hold the engine keeps in memory because of something Hearth
        // answered about the mount, its nodes or their operations
        // (`memory`): among them a 404 naming an entry of the mount, which
        // needs no explanation any more. Here, not only at
        // `awaiting_explanation`: a listing runs to its end before that is
        // asked, and a record kept past it was judged on the first feed
        // after the listing and resynced the mount a second time
        // (`tests::rc24_restore_in_flight`, the review's mutant
        // `unexpl-drop-keeps`).
        self.forget(&super::memory::Void::HearthPast {
            nodes: &nodes,
            ops: &ops_of_mount,
            mount: Some(&m.id),
        });
        Ok(())
    }

    /// `resync_untrusted` for a mount whose server past is not the one the
    /// device holds (a restore's new epoch, `ahead` or `invalid`, a write
    /// refused 412 `epoch`, an answer that cannot be true, the home mount
    /// under another storage): a mass-removal question standing, and an
    /// answer to one, are void with the mount's bases
    /// (`Engine::void_mass_question`; R22 part 2, the lead's ruling on
    /// seed 23863), and the next plan counts afresh from the listing. Not
    /// for a share that comes back (R6): what was agreed of its nodes ends
    /// with them (`memory`).
    pub(super) fn resync_after_restore(
        &mut self,
        env: &mut Env<'_>,
        m: &mut MountRow,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        self.void_mass_question();
        self.resync_untrusted(env, m, batch)
    }

    /// Starts the resync of one mount as after a lost state database
    /// (sync-api.md 6.8 for `epoch`, `ahead` and `invalid`; R22 part 2):
    /// what was held of the mount from Hearth is dropped now, before the
    /// listing, so that no entry is matched by an id or judged against a
    /// base from a past the server no longer has. The listing is then
    /// compared with the disk by path and content: equal contents adopted,
    /// different ones kept both (Hearth's keeps the name), what is only on
    /// the device uploaded, what is only on Hearth downloaded. Nothing is
    /// deleted on either side.
    pub(super) fn resync_untrusted(
        &mut self,
        env: &mut Env<'_>,
        m: &mut MountRow,
        batch: &mut Vec<Write>,
    ) -> EngineResult<()> {
        self.drop_held_of_mount(env, m, batch)?;
        let generation = self.new_generation();
        m.cursor = None;
        m.caught_up = false;
        m.listing = Some(Listing {
            reason: ListReason::Untrusted,
            page: None,
            cursor: None,
            generation,
        });
        Ok(())
    }

    /// Resyncs each mount named as after `cursor_expired` with reason
    /// `invalid` (6.8), in one batch: the server's past is not the one this
    /// device holds of them. For an answer that cannot be true (6.6 rule 9,
    /// R22 part 3), whatever the epoch says, which is then not applied; and
    /// for a write refused 412 `epoch` (8.1), for the mounts whose epochs
    /// it carried.
    pub(super) fn resync_without_history(
        &mut self,
        env: &mut Env<'_>,
        mounts: &std::collections::BTreeSet<MountId>,
    ) -> EngineResult<()> {
        let mut batch = Vec::new();
        for mut m in self.store.mounts()? {
            if !mounts.contains(&m.id) || m.has_left() {
                continue;
            }
            self.resync_after_restore(env, &mut m, &mut batch)?;
            self.wake.insert(m.id.clone());
            batch.push(Write::PutMount(m));
        }
        self.commit(batch)
    }

    /// An answer of the feed or the tree whose epoch is not the mount's:
    /// Hearth was restored after the epoch was last read (between the
    /// mounts answer and a listing, or between two pages). The answer is
    /// not applied, and the mount is resynced without what was held of it,
    /// under the new epoch (6.8, R22 part 2). True when that happened.
    fn restored_under(
        &mut self,
        env: &mut Env<'_>,
        m: &MountRow,
        epoch: &str,
    ) -> EngineResult<bool> {
        if m.epoch == epoch {
            return Ok(false);
        }
        let mut m2 = m.clone();
        let mut batch = Vec::new();
        self.resync_after_restore(env, &mut m2, &mut batch)?;
        epoch.clone_into(&mut m2.epoch);
        self.wake.insert(m2.id.clone());
        batch.push(Write::PutMount(m2));
        self.commit(batch)?;
        Ok(true)
    }

    /// One page of a whole-mount listing (sync-api.md 6.4).
    fn listing_page(&mut self, env: &mut Env<'_>, m: MountRow) -> EngineResult<()> {
        let Some(mut listing) = m.listing.clone() else {
            return Ok(());
        };
        let limit = self.page_limit();
        let page = match self
            .outside(env)?
            .remote
            .tree(&m.id, None, listing.page.as_deref(), limit)
        {
            Ok(p) => p,
            Err(e) => {
                if matches!(e.code(), Some(ErrorCode::PageInvalid)) {
                    // The page went stale: start the listing again.
                    let generation = self.new_generation();
                    let mut m2 = m.clone();
                    m2.listing = Some(Listing {
                        page: None,
                        cursor: None,
                        generation,
                        ..listing
                    });
                    self.commit(vec![Write::PutMount(m2)])?;
                    return Ok(());
                }
                if matches!(e.code(), Some(ErrorCode::NotFound)) {
                    self.mounts_stale = true;
                    return Ok(());
                }
                self.remote_unreachable(env, &e);
                return Ok(());
            }
        };
        self.feed_ok(&m.id);
        if self.restored_under(env, &m, &page.epoch)? {
            return Ok(());
        }
        let mut m = m;
        if page.mounts_tag != self.store.meta(MetaKey::MountsTag)?.unwrap_or_default() {
            self.mounts_stale = true;
        }
        let mut ov = Overlay::new(&self.store);
        let mut list_folders = Vec::new();
        let mut impossible = None;
        for e in &page.entries {
            if let Upserted::KindChanged(holder) = Self::upsert(
                &mut self.ids,
                &mut ov,
                &m,
                e,
                RowSource::Listing,
                Some(listing.generation),
                &mut list_folders,
            )? {
                impossible = Some(holder);
                break;
            }
        }
        if let Some(holder) = impossible {
            // Rule 9: nothing of the page is applied.
            drop(ov);
            return self.resync_without_history(env, &[m.id.clone(), holder].into());
        }
        if listing.cursor.is_none() {
            listing.cursor = Some(page.cursor.clone());
        }
        let mut writes = std::mem::take(&mut ov.writes);
        drop(ov);
        if let Some(next) = page.page {
            listing.page = Some(next);
            m.listing = Some(listing);
            writes.push(Write::PutMount(m));
            self.commit(writes)?;
        } else {
            // The last page's rows first: what the listing did not
            // deliver can only be judged once every delivered row is
            // marked. A crash between the two commits reads the last
            // page again, which is harmless (F2).
            if listing.cursor != m.listing.as_ref().and_then(|l| l.cursor.clone()) {
                let mut first = m.clone();
                first.listing = Some(listing.clone());
                writes.push(Write::PutMount(first));
            }
            self.commit(writes)?;
            let mut done = self.finish_listing(&m, &listing)?;
            m.cursor.clone_from(&listing.cursor);
            m.listing = None;
            m.caught_up = false;
            self.wake.insert(m.id.clone());
            done.push(Write::PutMount(m));
            self.commit(done)?;
        }
        Ok(())
    }

    /// What a finished listing means for entries it did not deliver
    /// (sync-api.md 6.8's table), and, for an untrusted history, the base
    /// forgotten so everything is compared again by content.
    fn finish_listing(&mut self, m: &MountRow, listing: &Listing) -> EngineResult<Vec<Write>> {
        let mut w = Vec::new();
        let round = self.ids.round;
        for n in self.store.mount_nodes(&m.id)? {
            let Some(rec) = self.store.node(n)? else {
                continue;
            };
            if let Some(r) = &rec.remote
                && r.mount == m.id
                && r.listed != listing.generation
            {
                match listing.reason {
                    // Not delivered is not yet gone: an entry that changed
                    // while the pages were read may be missing from them,
                    // and the feed from the listing's cursor delivers it
                    // (6.4, F6). Held as departed, it leaves once that
                    // feed and a round over the other mounts have not
                    // brought it back (`resolve_departed`). After
                    // `retention` its node, base and all, is then the one
                    // the feed's upsert finds (review note 31).
                    ListReason::Relist | ListReason::Retention => {
                        let mut r2 = r.clone();
                        r2.departed = Some(round);
                        w.push(Write::PutRemote(r2));
                    }
                    // Nothing held is trusted, or nothing is held: what
                    // the feed brings is compared by content anyway.
                    ListReason::First | ListReason::Untrusted => {
                        w.push(Write::DelRemote(n));
                    }
                }
                w.push(Write::MarkDirty(n));
            }
            if listing.reason == ListReason::Untrusted && rec.synced.is_some() {
                w.push(Write::DelSynced(n));
                w.push(Write::MarkDirty(n));
            }
        }
        if matches!(listing.reason, ListReason::Relist | ListReason::Retention) {
            self.wake_all_mounts();
        }
        // 6.6 rule 10: a listing of the home mount passes over any `policy`
        // item before its cursor, so it brings the same single retry (a
        // first listing holds no refusals).
        if Some(m.root_node) == self.root && listing.reason != ListReason::First {
            self.retry_e2ee_refusals(&mut w)?;
        }
        Ok(w)
    }

    /// Whether a `policy` item brings 6.6 rule 10's retry: only in the
    /// home mount (another never carries one; one that does is no news of
    /// the person's policy), and not where it says `required`, where a
    /// retry would only be refused again (the rule lets it be skipped).
    fn policy_retries(&self, m: &MountRow, e2ee: &E2eePolicy) -> bool {
        Some(m.root_node) == self.root && *e2ee != E2eePolicy::Required
    }

    /// The single retry of 6.6 rule 10 (changelog (q)): every item listed
    /// `e2ee_required` is planned again once. Its listing is what holds it
    /// (`Planner::mkdir_remote`), so it is taken away in the same batch;
    /// refused again, the folder is listed again and waits for the next
    /// `policy` item or listing.
    fn retry_e2ee_refusals(&mut self, w: &mut Vec<Write>) -> EngineResult<()> {
        for p in self.store.problems()? {
            if p.kind == ProblemKind::E2eeRequired
                && let Subject::Node(n) = p.subject
                && self.store.node(n)?.is_some()
            {
                w.push(Write::DelProblem(Subject::Node(n)));
                w.push(Write::MarkDirty(n));
            }
        }
        Ok(())
    }

    /// One page of a folder's listing, for a folder that came into view
    /// with `list: true` (sync-api.md 6.3, 6.4). The mount's own cursor is
    /// kept. The page's entries, where the listing goes on (or its end),
    /// and the folders inside it that must be listed in turn are one
    /// batch: a stop at any point resumes from a durable row (I11).
    fn folder_list_page(&mut self, env: &mut Env<'_>, f: FolderListRow) -> EngineResult<()> {
        let done = Write::DelFolderList(f.mount.clone(), f.folder.clone());
        let Some(m) = self.store.mounts()?.into_iter().find(|m| m.id == f.mount) else {
            return self.commit(vec![done]);
        };
        let limit = self.page_limit();
        let ans = match self.outside(env)?.remote.tree(
            &f.mount,
            Some(&f.folder),
            f.page.as_deref(),
            limit,
        ) {
            Ok(a) => a,
            Err(e) => {
                return match e.code() {
                    // The folder left the mount or is a file now: the feed
                    // says what became of it (6.4, rule 8).
                    Some(ErrorCode::NotFound | ErrorCode::NotFolder) => self.commit(vec![done]),
                    Some(ErrorCode::PageInvalid) => {
                        self.commit(vec![Write::PutFolderList(FolderListRow {
                            page: None,
                            ..f
                        })])
                    }
                    _ => {
                        self.remote_unreachable(env, &e);
                        Ok(())
                    }
                };
            }
        };
        self.feed_ok(&f.mount);
        if self.restored_under(env, &m, &ans.epoch)? {
            return Ok(());
        }
        let mut ov = Overlay::new(&self.store);
        let mut list_folders = Vec::new();
        for e in &ans.entries {
            if let Upserted::KindChanged(holder) = Self::upsert(
                &mut self.ids,
                &mut ov,
                &m,
                e,
                RowSource::Listing,
                None,
                &mut list_folders,
            )? {
                drop(ov);
                return self.resync_without_history(env, &[m.id.clone(), holder].into());
            }
        }
        let mut writes = std::mem::take(&mut ov.writes);
        drop(ov);
        match ans.page {
            Some(p) => writes.push(Write::PutFolderList(FolderListRow {
                page: Some(p),
                ..f.clone()
            })),
            None => writes.push(done),
        }
        list_folders.retain(|x| x != &f.folder);
        self.queue_folder_lists(&m.id, list_folders, &mut writes)?;
        self.commit(writes)
    }

    /// Adds the rows of folders to list (contract 6.3) to a batch, leaving
    /// a listing already under way where it is.
    pub(super) fn queue_folder_lists(
        &self,
        mount: &MountId,
        folders: Vec<RemoteId>,
        writes: &mut Vec<Write>,
    ) -> EngineResult<()> {
        if folders.is_empty() {
            return Ok(());
        }
        let pending = self.store.folder_lists()?;
        for folder in folders {
            let known = pending
                .iter()
                .any(|p| &p.mount == mount && p.folder == folder);
            if !known {
                writes.push(Write::PutFolderList(FolderListRow {
                    mount: mount.clone(),
                    folder,
                    page: None,
                }));
            }
        }
        Ok(())
    }

    /// One page of the feed (sync-api.md 6.3).
    fn changes_page(&mut self, env: &mut Env<'_>, m: &MountRow) -> EngineResult<()> {
        let Some(cursor) = m.cursor.clone() else {
            return Ok(());
        };
        self.ids.round += 1;
        self.ids.changed = true;
        let round = self.ids.round;
        let limit = self.page_limit();
        let page = match self.outside(env)?.remote.changes(&m.id, &cursor, limit) {
            Ok(p) => p,
            Err(RemoteError::Api(a)) if a.code == ErrorCode::CursorExpired => {
                // 6.8. `retention`: the server's past is this device's;
                // the mount is listed and compared by id and hash, with
                // its base. Anything else (`epoch`, `ahead`, `invalid`, a
                // reason this version does not know): it is not, and the
                // mount is resynced without what was held of it (R22).
                let mut m2 = m.clone();
                let mut batch = Vec::new();
                if a.details.reason.as_deref() == Some("retention") {
                    let generation = self.new_generation();
                    m2.listing = Some(Listing {
                        reason: ListReason::Retention,
                        page: None,
                        cursor: None,
                        generation,
                    });
                } else {
                    self.resync_after_restore(env, &mut m2, &mut batch)?;
                }
                batch.push(Write::PutMount(m2));
                self.commit(batch)?;
                return Ok(());
            }
            Err(e) => {
                if matches!(e.code(), Some(ErrorCode::NotFound)) {
                    self.mounts_stale = true;
                    self.wake.remove(&m.id);
                    return Ok(());
                }
                self.remote_unreachable(env, &e);
                return Ok(());
            }
        };
        self.feed_ok(&m.id);
        if self.restored_under(env, m, &page.epoch)? {
            return Ok(());
        }
        if page.mounts_tag != self.store.meta(MetaKey::MountsTag)?.unwrap_or_default() {
            self.mounts_stale = true;
        }
        let mut ov = Overlay::new(&self.store);
        let mut list_folders = Vec::new();
        let mut departed = false;
        let mut policy_changed = false;
        for c in &page.changes {
            match c {
                Change::Upsert(e) => {
                    if let Upserted::KindChanged(holder) = Self::upsert(
                        &mut self.ids,
                        &mut ov,
                        m,
                        e,
                        RowSource::Feed,
                        None,
                        &mut list_folders,
                    )? {
                        // Rule 9: not applied, and neither is the rest of
                        // the page; the cursor stays where it was.
                        drop(ov);
                        return self.resync_without_history(env, &[m.id.clone(), holder].into());
                    }
                }
                Change::Gone { id, seq, reason } => {
                    departed |= *reason == GoneReason::Moved;
                    Self::gone(&mut ov, m, id, *seq, *reason, round)?;
                }
                Change::Policy { e2ee, .. } => policy_changed |= self.policy_retries(m, e2ee),
            }
        }
        let mut writes = std::mem::take(&mut ov.writes);
        drop(ov);
        if policy_changed {
            // In the batch that moves the cursor past the item: a cut that
            // loses one loses both, and the item is read again (I11).
            self.retry_e2ee_refusals(&mut writes)?;
        }
        let mut m2 = m.clone();
        m2.cursor = Some(page.cursor.clone());
        m2.caught_up = !page.more;
        if !page.more {
            m2.caught_up_round = round;
            self.wake.remove(&m.id);
        }
        writes.push(Write::PutMount(m2));
        // The folders to list go in the batch that moves the cursor past
        // their upserts: the cursor alone would never bring their contents
        // again (6.3), so the duty must be as durable as the cursor.
        self.queue_folder_lists(&m.id, list_folders, &mut writes)?;
        self.commit(writes)?;
        if !page.more {
            self.settle_unexplained(env, &m.id, round)?;
            self.replan_refused_folder_deletes(&m.id)?;
        }
        if departed {
            // Rule 7: a round over every other mount resolves it.
            for other in self.store.mounts()? {
                if other.id != m.id {
                    self.wake.insert(other.id);
                }
            }
        }
        Ok(())
    }

    /// Applies an upsert (rules 2, 3 and 4). `listed` marks rows a
    /// whole-mount listing delivered; `list_folders` collects folders to
    /// list. An entry whose `type` is not the one held for its id is not
    /// applied (rule 9): the caller drops what it had applied of the same
    /// answer and resyncs.
    // Contract 6.6's rules for one entry, applied in their order.
    #[allow(clippy::too_many_lines)]
    pub(super) fn upsert(
        ids: &mut super::Counters,
        ov: &mut Overlay<'_>,
        m: &MountRow,
        e: &Entry,
        source: RowSource,
        listed: Option<u64>,
        list_folders: &mut Vec<RemoteId>,
    ) -> EngineResult<Upserted> {
        let held = match ov.node_by_remote(&e.id)? {
            Some(n) => Some(n),
            None if e.id == m.root_remote => Some(m.root_node),
            // An id that left for the trash and is back (a restore is an
            // upsert of the same id, 6.10): the node that held it holds it
            // again, so its file is not taken off the disk and fetched
            // anew, and the mark that its content is in the trash goes
            // with the rest of that branch below (R37).
            None => match ov.trashed_holder(&e.id)? {
                Some(n)
                    if ov.node(n)?.is_some_and(|rec| {
                        rec.remote.is_none() && rec.synced.is_some_and(|s| s.kind == e.kind)
                    }) =>
                {
                    Some(n)
                }
                _ => None,
            },
        };
        if let Some(n) = held
            && let Some(r) = ov.node(n)?.and_then(|rec| rec.remote)
            && r.kind != e.kind
        {
            return Ok(Upserted::KindChanged(r.mount));
        }
        // The folder the entry was in before, to tell a move into another.
        let old_parent = match held {
            Some(n) => ov
                .node(n)?
                .and_then(|rec| rec.remote)
                .and_then(|r| r.parent),
            None => None,
        };
        let mut written = false;
        let row = |node: NodeId, old_listed: u64| RemoteRow {
            node,
            id: e.id.clone(),
            mount: m.id.clone(),
            parent: if e.id == m.root_remote {
                None
            } else {
                e.parent.clone()
            },
            name: e.name.clone(),
            kind: e.kind,
            size: e.size.unwrap_or(0),
            mtime_us: e.mtime_us,
            etag: e.etag.clone(),
            hash: e.hash,
            exec: e.exec,
            seq: e.seq,
            crypt: match e.crypt.as_deref() {
                Some("e2ee") => Crypt::E2ee,
                Some("rest") => Crypt::Rest,
                _ => Crypt::None,
            },
            departed: None,
            listed: listed.unwrap_or(old_listed),
            source,
        };
        if let Some(n) = held {
            let rec = if let Some(r) = ov.node(n)? {
                r
            } else {
                ov.create_node(n, m.id.clone());
                ov.node(n)?
                    .ok_or_else(|| crate::store::StoreError::Corrupt(format!("{n} vanished")))?
            };
            match &rec.remote {
                Some(r) if r.mount != m.id => {
                    // Rule 4: it moved between mounts and kept its id.
                    ov.set_mount(n, m.id.clone())?;
                    ov.put_remote(row(n, r.listed))?;
                    ov.push(Write::MarkDirty(n));
                    written = true;
                    // What is inside a folder that crossed mounts keeps
                    // numbers this mount's feed will not send, and the
                    // old mount marked it departed: list the folder so
                    // its contents follow it here (listing is always
                    // correct, 6.3; see docs/contract-questions.md).
                    if e.kind == Kind::Folder {
                        list_folders.push(e.id.clone());
                    }
                }
                Some(r) if e.seq > r.seq || (r.departed.is_some() && e.seq >= r.seq) => {
                    ov.put_remote(row(n, r.listed))?;
                    ov.push(Write::MarkDirty(n));
                    written = true;
                    // A folder held only as departed left this mount's
                    // view and is back (moved out and in again): what
                    // is inside it is still marked departed and gets
                    // no upsert of its own, so it is listed, as for a
                    // folder the device does not hold (6.3).
                    if r.departed.is_some() && e.kind == Kind::Folder && e.list {
                        list_folders.push(e.id.clone());
                    }
                }
                Some(r) => {
                    // Not newer. A listing that shows the same state is
                    // still the later reading of it: the row keeps its
                    // number and takes the listing as its source (a
                    // marker at that number is then older, rule 6).
                    let same_seq_listed = source == RowSource::Listing
                        && e.seq == r.seq
                        && r.source != RowSource::Listing;
                    let regenerated = listed.is_some_and(|g| r.listed != g);
                    if same_seq_listed || regenerated {
                        let mut same = r.clone();
                        same.listed = listed.unwrap_or(r.listed);
                        if same_seq_listed {
                            same.source = RowSource::Listing;
                        }
                        ov.put_remote(same)?;
                    }
                }
                None => {
                    if rec.mount != m.id {
                        ov.set_mount(n, m.id.clone())?;
                    }
                    // The entry is back on Hearth (restored from the
                    // trash): it is not in the trash any more (R37), nor
                    // removed by itself (R8). A node is found here by its
                    // trash mark (or as a mount's root), so `trashed` is
                    // set whenever the second mark is; the test of both
                    // says the rule, "both marks go when the id comes
                    // back", and holds if a later way in finds a node by
                    // another key (review 2026-11-30 delta, G4: V11 is
                    // equivalent today for that reason).
                    if let Some(mut s) = rec
                        .synced
                        .clone()
                        .filter(|s| s.trashed.is_some() || s.removed_alone)
                    {
                        s.trashed = None;
                        s.removed_alone = false;
                        ov.put_synced(s)?;
                    }
                    ov.put_remote(row(n, 0))?;
                    ov.push(Write::MarkDirty(n));
                    written = true;
                    // The device does not hold this id in its remote
                    // picture (a folder restored from the trash, whose
                    // node was found by its trash mark): what is
                    // inside it comes only through a listing (6.3,
                    // 6.10 "Restored from the trash").
                    if e.kind == Kind::Folder && e.list {
                        list_folders.push(e.id.clone());
                    }
                }
            }
        } else {
            let n = NodeId(ids.node);
            ids.node += 1;
            ids.changed = true;
            ov.create_node(n, m.id.clone());
            ov.put_remote(row(n, 0))?;
            ov.push(Write::MarkDirty(n));
            written = true;
            if e.kind == Kind::Folder && e.list {
                list_folders.push(e.id.clone());
            }
        }
        // An entry that came into a folder (new there, or moved there) is
        // a change of that folder's children on Hearth, which its own
        // decision may rest on: a folder the person removed is made again
        // for what Hearth holds in it (3.5, F), and waited for a child of
        // its own meanwhile (`folder_deleted_locally`), not for one that
        // arrives. It decides again (the fourteenth review's search, case
        // 137173: a third device moved `b` into `a/p/q`, which the person
        // had removed; `q` kept waiting for its old child, `b` for `q`,
        // both inside a listing, and decided again both moved at once).
        let new_parent = if e.id == m.root_remote {
            None
        } else {
            e.parent.clone()
        };
        if written
            && new_parent != old_parent
            && let Some(p) = &new_parent
            && let Some(pn) = ov.node_by_remote(p)?
        {
            ov.push(Write::MarkDirty(pn));
        }
        Ok(Upserted::Applied)
    }

    /// Applies a removal marker (rules 5 and 6).
    fn gone(
        ov: &mut Overlay<'_>,
        m: &MountRow,
        id: &RemoteId,
        seq: u64,
        reason: GoneReason,
        round: u64,
    ) -> EngineResult<()> {
        let held = match ov.node_by_remote(id)? {
            Some(n) => ov.node(n)?.and_then(|rec| rec.remote).map(|r| (n, r)),
            None => None,
        };
        let Some((n, r)) = held.filter(|(_, r)| r.mount == m.id) else {
            // An id that left for the trash, came back and left again
            // before this device saw it back: the later marker is the
            // truth about where its content is (6.10, R37). Only another
            // `trashed` keeps the mark.
            if reason != GoneReason::Trashed
                && let Some(holder) = ov.trashed_holder(id)?
                && let Some(mut s) = ov.node(holder)?.and_then(|rec| rec.synced)
            {
                s.trashed = None;
                ov.put_synced(s)?;
            }
            // Rule 6 (amended): an id not held here. What was kept aside
            // below it (arrived before its parent) with a number at or
            // below the marker's goes, or it would wait for ever. Only the
            // feed and a listing keep anything aside (rule 3): a row an
            // answer set was placed under a parent held in this mount, and
            // the parent's own answer, when it took it to another mount,
            // listed it there (`Engine::remote_answer_writes`).
            for c in ov.remote_children(id)? {
                if let Some(cr) = ov.node(c)?.and_then(|x| x.remote)
                    && cr.mount == m.id
                    && cr.source != RowSource::Answer
                    && cr.seq <= seq
                {
                    Self::drop_remote_subtree(ov, c, cr)?;
                }
            }
            return Ok(());
        };
        if Self::newer_than_marker(&r, seq) {
            return Ok(());
        }
        // The entry and everything held below it in this mount, deepest
        // last is fine: remote rows have no constraint between parent and
        // child. A row below it held in another mount is not this
        // marker's to judge (rule 5 speaks of the mount's own tree).
        let mut stack = vec![(n, r)];
        let mut seen = std::collections::BTreeSet::new();
        while let Some((node, row)) = stack.pop() {
            if !seen.insert(node) {
                continue;
            }
            for c in ov.remote_children(&row.id)? {
                if let Some(cr) = ov.node(c)?.and_then(|x| x.remote)
                    && cr.mount == m.id
                {
                    stack.push((c, cr));
                }
            }
            match reason {
                GoneReason::Trashed | GoneReason::Deleted => {
                    // R37: only a `trashed` marker says the content is in
                    // Hearth's trash; the mount's `trash` flag does not.
                    let mark = (reason == GoneReason::Trashed).then(|| row.id.clone());
                    // R8 (review 2026-11-29 delta, F6): the marker's own
                    // entry was removed by itself; what is below it went
                    // only because it did.
                    let alone = node == n;
                    if let Some(mut s) = ov
                        .node(node)?
                        .and_then(|rec| rec.synced)
                        .filter(|s| s.trashed != mark || s.removed_alone != alone)
                    {
                        s.trashed = mark;
                        s.removed_alone = alone;
                        ov.put_synced(s)?;
                    }
                    ov.del_remote(node)?;
                }
                GoneReason::Moved => {
                    let mut d = row.clone();
                    d.departed = Some(round);
                    ov.put_remote(d)?;
                }
            }
            ov.push(Write::MarkDirty(node));
        }
        Ok(())
    }

    /// Whether a held row of the marker's own mount is newer than a marker
    /// of its id at `seq`, so the marker is stale and ignored (rule 6). A
    /// higher number is newer (rules 5 and 6). At the same number, a row a
    /// listing set is newer too: a listing shows the mount after every
    /// marker at or below its cursor, and the one way an entry is in a
    /// mount with exactly the number of its own departure from that mount
    /// is to have come back inside a folder that moved in, which keeps the
    /// numbers of what it holds (6.2, 9.5); its departure is then the
    /// past. A row the feed or an answer set at that number takes the
    /// marker, as rule 5 says: in the feed of one mount a move's marker
    /// comes with the upsert of the entry's new state at the same number,
    /// which puts it back (`upsert`, the departed arm), and an answer's
    /// row names the mount the entry went to (`Engine::remote_answer_writes`).
    fn newer_than_marker(r: &RemoteRow, seq: u64) -> bool {
        r.seq > seq || (r.seq == seq && r.source == RowSource::Listing)
    }

    /// Removes the remote pictures of a node and of everything held below
    /// it on Hearth's side.
    fn drop_remote_subtree(ov: &mut Overlay<'_>, n: NodeId, r: RemoteRow) -> EngineResult<()> {
        let mut stack = vec![(n, r)];
        let mut seen = std::collections::BTreeSet::new();
        while let Some((node, row)) = stack.pop() {
            if !seen.insert(node) {
                continue;
            }
            for c in ov.remote_children(&row.id)? {
                if let Some(cr) = ov.node(c)?.and_then(|x| x.remote) {
                    stack.push((c, cr));
                }
            }
            ov.del_remote(node)?;
            ov.push(Write::MarkDirty(node));
        }
        Ok(())
    }

    /// The feed of a mount is read to its end: folders whose one-request
    /// delete Hearth refused ("something below changed since the cursor",
    /// which the device's own writes above its cursor also cause) are
    /// planned again from what the feed showed, with the new cursor.
    fn replan_refused_folder_deletes(&mut self, mount: &MountId) -> EngineResult<()> {
        if self.split_deletes.is_empty() {
            return Ok(());
        }
        let mut batch = Vec::new();
        let mut done = Vec::new();
        for n in &self.split_deletes {
            match self.store.node(*n)? {
                Some(rec) if &rec.mount == mount => {
                    batch.push(Write::MarkDirty(*n));
                    done.push(*n);
                }
                Some(_) => {}
                None => done.push(*n),
            }
        }
        for n in done {
            self.split_deletes.remove(&n);
        }
        self.commit(batch)
    }

    /// Records a 404 for an entry the engine holds (rule 8): the feed is
    /// read to `more: false` before anything is planned again, and must
    /// explain it. `named` is every node the refused request named; their
    /// mounts are each read, and the one 404 waits for all of them.
    pub(super) fn note_not_found(&mut self, named: &[NodeId]) -> EngineResult<()> {
        let mut held = Vec::new();
        let mut unread = std::collections::BTreeSet::new();
        for n in named {
            if let Some(r) = self.store.node(*n)?.and_then(|rec| rec.remote) {
                self.wake.insert(r.mount.clone());
                unread.insert(r.mount.clone());
                held.push((r.mount, r.id, r.seq));
            }
        }
        if !held.is_empty() {
            self.unexplained.push(super::Unexplained {
                round: self.ids.round,
                held,
                unread,
            });
        }
        Ok(())
    }

    /// Whether a 404 still waits for the feed's explanation: nothing is
    /// planned meanwhile, so the refused request is not sent again (rule
    /// 9). A 404 naming an entry of a mount that is no longer followed,
    /// or is being listed from the start, needs no explanation any more.
    pub(super) fn awaiting_explanation(&mut self) -> EngineResult<bool> {
        if self.unexplained.is_empty() {
            return Ok(false);
        }
        let followed: std::collections::BTreeSet<MountId> = self
            .store
            .mounts()?
            .into_iter()
            .filter(|m| m.selected && m.cursor.is_some() && m.listing.is_none())
            .map(|m| m.id)
            .collect();
        self.unexplained
            .retain(|u| u.held.iter().all(|(m, _, _)| followed.contains(m)));
        Ok(!self.unexplained.is_empty())
    }

    /// The feed of a mount was read to `more: false` in a round begun
    /// after a 404: either the feed explained the 404 (an entry the
    /// request named, or the folder it named, left, moved or changed, in
    /// this mount or another it named), or, once every mount it named has
    /// been read so, the 404 cannot be true and those mounts are resynced
    /// without their base (rules 8 and 9, R22 parts 3 and 4). While the
    /// mounts list is to be read again the judgement waits: a mount that
    /// left explains it too.
    fn settle_unexplained(
        &mut self,
        env: &mut Env<'_>,
        mount: &MountId,
        round: u64,
    ) -> EngineResult<()> {
        if self.mounts_stale || !self.unexplained.iter().any(|u| u.unread.contains(mount)) {
            return Ok(());
        }
        let mut waiting = Vec::new();
        let mut resync = std::collections::BTreeSet::new();
        for mut u in std::mem::take(&mut self.unexplained) {
            if !(round > u.round && u.unread.remove(mount)) {
                waiting.push(u);
                continue;
            }
            let mut explained = false;
            for (m, id, seq) in &u.held {
                let now = match self.store.node_by_remote(id)? {
                    Some(n) => self.store.node(n)?.and_then(|rec| rec.remote),
                    None => None,
                };
                explained |=
                    now.is_none_or(|r| r.seq != *seq || r.departed.is_some() || r.mount != *m);
            }
            if explained {
                continue;
            }
            if u.unread.is_empty() {
                resync.extend(u.held.into_iter().map(|(m, _, _)| m));
            } else {
                waiting.push(u);
            }
        }
        self.unexplained = waiting;
        if !resync.is_empty() {
            self.resync_without_history(env, &resync)?;
        }
        Ok(())
    }

    /// Rule 7: a departed entry that no other mount picked up after a full
    /// round of requests left the person's view, and is removed. Its own
    /// mount must be caught up as well, with no listing under way: an
    /// entry a listing did not deliver may still come in that mount's feed
    /// from the listing's cursor (6.4, F6), which `caught_up` says has
    /// been read to its end.
    ///
    /// Not while a folder listing is pending: a folder that came back may
    /// hold departed entries that only its listing brings back (6.3).
    pub(super) fn resolve_departed(&mut self) -> EngineResult<bool> {
        let departed = self.store.remote_departed()?;
        if departed.is_empty() || !self.store.folder_lists()?.is_empty() {
            return Ok(false);
        }
        let mounts = self.store.mounts()?;
        let mut w = Vec::new();
        for n in departed {
            let Some(r) = self.store.node(n)?.and_then(|r| r.remote) else {
                continue;
            };
            let Some(at) = r.departed else { continue };
            let own_read = mounts
                .iter()
                .find(|o| o.id == r.mount)
                .is_none_or(|o| o.caught_up && o.listing.is_none());
            if !own_read {
                continue;
            }
            let all_rounded = mounts
                .iter()
                .filter(|o| o.id != r.mount && o.selected && o.cursor.is_some())
                .all(|o| o.caught_up && o.caught_up_round > at);
            if all_rounded {
                w.push(Write::DelRemote(n));
                w.push(Write::MarkDirty(n));
            }
        }
        if w.is_empty() {
            return Ok(false);
        }
        self.commit(w)?;
        Ok(true)
    }

    /// Whether every followed mount is caught up and nothing on Hearth's
    /// side waits (rule 7), and no folder or file waits to be read. Items
    /// missing but not yet confirmed gone do not hold the pass back: the
    /// planner leaves them, and what goes into them or below them, waiting
    /// (`Planner::unconfirmed`).
    pub(super) fn ready_to_plan(&mut self) -> EngineResult<bool> {
        if self.hello.is_none()
            || self.root.is_none()
            || self.mounts_stale
            || self.awaiting_explanation()?
            || !self.store.folder_lists()?.is_empty()
            || !self.scan_queue.is_empty()
            || !self.hash_queue.is_empty()
        {
            return Ok(false);
        }
        for m in self.store.mounts()? {
            if m.selected && (m.cursor.is_none() || m.listing.is_some() || !m.caught_up) {
                return Ok(false);
            }
        }
        Ok(self.store.remote_departed()?.is_empty())
    }

    /// `POST /sync/wait` over every followed mount, when nothing stands
    /// before it (`WaitOutcome` says which case this was).
    pub(super) fn remote_wait(
        &mut self,
        env: &mut Env<'_>,
        wait_s: u32,
    ) -> EngineResult<WaitOutcome> {
        if let Some(p) = &self.pause {
            return Ok(WaitOutcome::Paused(p.clone()));
        }
        if self.hello.is_none() {
            return Ok(WaitOutcome::NotAsked);
        }
        // Nor does it come before the flush of an old copy's rename (`run`).
        if !self.old_copies_unflushed.is_empty() {
            return Ok(WaitOutcome::NotAsked);
        }
        // R24 (b): not even the wait comes before a replaced file's check.
        if self
            .store
            .ops_in_states(&super::startup::WINDOW_STATES)?
            .iter()
            .any(super::startup::is_in_window)
        {
            return Ok(WaitOutcome::NotAsked);
        }
        let now = self.timeline.now(env.clock);
        if let Some(until_ns) = self.remote_retry_at.filter(|t| *t > now) {
            return Ok(WaitOutcome::BackingOff {
                until_ns: self.timeline.to_wall(until_ns),
            });
        }
        let cursors: Vec<(MountId, Cursor)> = self
            .store
            .mounts()?
            .into_iter()
            .filter(|m| m.selected)
            .filter_map(|m| m.cursor.map(|c| (m.id, c)))
            .collect();
        if cursors.is_empty() {
            return Ok(WaitOutcome::NotAsked);
        }
        self.make_durable()?;
        if let Some(p) = self.send_acks(env, &cursors, now) {
            return Ok(WaitOutcome::Paused(p));
        }
        let tag = self.store.meta(MetaKey::MountsTag)?.unwrap_or_default();
        let wait = self
            .hello
            .as_ref()
            .map_or(wait_s, |h| wait_s.min(h.limits.wait_max));
        match self.outside(env)?.remote.wait(&cursors, &tag, wait) {
            Ok(a) => {
                self.remote_ok();
                let news = !a.changed.is_empty() || a.mounts_changed;
                for m in a.changed {
                    self.wake.insert(m);
                }
                if a.mounts_changed {
                    self.mounts_stale = true;
                }
                Ok(WaitOutcome::Answered { news })
            }
            // The wait is one request for every mount: whatever refused
            // it, the next one waits for the backoff.
            Err(e) => Ok(match classify_feed(&e) {
                Failure::Stop(r) => {
                    self.stop(r.clone());
                    WaitOutcome::Paused(self.pause_for(r))
                }
                Failure::Retry { after_s } => WaitOutcome::Unreachable {
                    retry_at_ns: self.back_off(env, after_s),
                },
                Failure::Replan | Failure::WaitForChange(..) | Failure::Resync => {
                    self.mounts_stale = true;
                    WaitOutcome::Unreachable {
                        retry_at_ns: self.back_off(env, None),
                    }
                }
            }),
        }
    }

    /// `/sync/ack` before the wait (6.7): the cursors of the mounts whose
    /// cursor moved since their last ack, each mount at most once a
    /// minute (`ACK_PERIOD_NS`). `cursors` are those the wait is about to
    /// carry, each committed with the batch that applied its page, so
    /// each names what is durably applied. A settled device therefore
    /// tells each mount's last cursor once and then sends only the wait
    /// (I7, contract 17): one whose minute had not passed is told by a
    /// later wait's call, since a host calls the wait again when it ends.
    ///
    /// Advice only ("correctness never depends on it"): an ack that fails
    /// is not sent again for that cursor and starts no backoff (the wait
    /// sent next finds out about the network for itself), but an answer
    /// that stops the engine (signed out, another instance) stops it, as
    /// any request's would. The pause, when there is one, is returned.
    fn send_acks(
        &mut self,
        env: &mut Env<'_>,
        cursors: &[(MountId, Cursor)],
        now: i64,
    ) -> Option<PauseReason> {
        // Mounts no longer followed are forgotten.
        self.acked
            .retain(|m, _| cursors.iter().any(|(c, _)| c == m));
        let due: Vec<(MountId, Cursor)> = cursors
            .iter()
            .filter(|(m, c)| {
                // On the timeline (`timeline`), which never goes back.
                self.acked
                    .get(m)
                    .is_none_or(|a| &a.cursor != c && now - a.at_ns >= ACK_PERIOD_NS)
            })
            .cloned()
            .collect();
        if due.is_empty() {
            return None;
        }
        let answer = env.remote.ack(&due);
        for (m, c) in due {
            self.acked.insert(
                m,
                Acked {
                    cursor: c,
                    at_ns: now,
                },
            );
        }
        match answer.map_err(|e| classify_feed(&e)) {
            Err(Failure::Stop(r)) => {
                self.stop(r.clone());
                Some(self.pause_for(r))
            }
            Ok(())
            | Err(
                Failure::Retry { .. }
                | Failure::Replan
                | Failure::WaitForChange(..)
                | Failure::Resync,
            ) => None,
        }
    }

    /// Forgets everything known of Hearth (a new instance the person
    /// confirmed): remote pictures, bases and mounts. Local pictures stay,
    /// so nothing is deleted; everything is compared again by content.
    pub(super) fn forget_remote_history(
        &mut self,
        new_instance: Option<String>,
    ) -> EngineResult<()> {
        let mut w = Vec::new();
        let nodes: std::collections::BTreeSet<NodeId> =
            self.store.all_nodes()?.into_iter().collect();
        for n in &nodes {
            w.push(Write::DelRemote(*n));
            w.push(Write::DelSynced(*n));
            w.push(Write::MarkDirty(*n));
        }
        // Two facts of the old mount rows outlive a new instance the person
        // confirmed (E49), by mount id, until the new instance's first
        // mounts answer is applied: the folder each mount had on the device,
        // and the person's yes to an ask mount. Nothing else of them does:
        // the new instance's mounts are read as new.
        let mut forgotten = Vec::new();
        for m in self.store.mounts()? {
            if !m.has_left() && !m.local_path.is_empty() {
                forgotten.push(ForgottenMount {
                    id: m.id.clone(),
                    root: m.root_node,
                    allowed: m.prompt_ask && m.selected,
                });
            }
            w.push(Write::DelMount(m.id));
        }
        if forgotten.is_empty() || new_instance.is_none() {
            w.push(Write::DelMeta(MetaKey::ForgottenMounts));
        } else {
            w.push(Write::PutMeta(
                MetaKey::ForgottenMounts,
                ForgottenMount::encode(&forgotten),
            ));
        }
        for f in self.store.folder_lists()? {
            w.push(Write::DelFolderList(f.mount, f.folder));
        }
        match new_instance {
            Some(i) => w.push(Write::PutMeta(MetaKey::InstanceId, i)),
            None => w.push(Write::DelMeta(MetaKey::InstanceId)),
        }
        // Hearth holds a device to `X-Hearth-Epoch` once it has sent it
        // (8.1); another instance knows nothing of that, and its own hello
        // says whether it wants the header.
        w.push(Write::DelMeta(MetaKey::EpochWrites));
        // Nothing the old instance answered stands for anything (R22):
        // every hold kept in memory because of it ends (`memory`).
        let ops = self.store.ops()?.into_iter().map(|o| o.id).collect();
        self.forget(&super::memory::Void::HearthPast {
            nodes: &nodes,
            ops: &ops,
            mount: None,
        });
        self.commit(w)?;
        self.mounts_stale = true;
        Ok(())
    }
}

/// A folder a mount left that could not be set aside (`try_old_copy`).
#[derive(Clone, Debug)]
pub(super) struct OldCopyTry {
    /// When it is tried again.
    next_ns: i64,
    /// Why it stays, for the listing.
    why: String,
    /// Where it stood.
    at: Option<crate::names::LocalPath>,
}

/// What became of a folder a mount left at the place of one that arrives
/// (`Engine::set_old_copy_aside`).
enum OldCopy {
    /// Nothing of it stands there.
    NotInTheWay,
    /// It was moved in this step.
    SetAside,
    /// It could not be moved, and why.
    Stays(String),
}

/// Where Hearth puts a mount in the person's files.
fn place_of(info: &crate::remote::MountInfo) -> Vec<String> {
    info.path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(crate::names::to_nfc)
        .collect()
}

/// A mount of an instance the person replaced by confirming a new one, as
/// `MetaKey::ForgottenMounts` keeps it (E49).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ForgottenMount {
    /// Its id, under which the new instance may list it again.
    id: MountId,
    /// The node of its folder on the device.
    root: NodeId,
    /// An ask mount the person allowed.
    allowed: bool,
}

impl ForgottenMount {
    /// One line each: the id's bytes in hex (a mount id is an opaque string,
    /// contract 1.4, that could hold any separator), the root node, and `1`
    /// for an allowed ask mount or `0`.
    fn encode(all: &[ForgottenMount]) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for f in all {
            for b in f.id.0.as_bytes() {
                let _ = write!(out, "{b:02x}");
            }
            let _ = writeln!(out, " {} {}", f.root.0, u8::from(f.allowed));
        }
        out
    }

    /// The mounts `encode` wrote. A line that is not in its form (a
    /// database another build wrote) names no mount and is skipped: that
    /// mount is then new on both counts, its folder decided by the planner
    /// and an ask mount asked about again, the cautious side.
    fn decode(v: &str) -> Vec<ForgottenMount> {
        v.lines()
            .filter_map(|line| {
                let mut parts = line.split(' ');
                let (hex, root, allowed) = (parts.next()?, parts.next()?, parts.next()?);
                if parts.next().is_some() || hex.len() % 2 != 0 {
                    return None;
                }
                let bytes: Option<Vec<u8>> = (0..hex.len())
                    .step_by(2)
                    .map(|i| {
                        hex.get(i..i + 2)
                            .and_then(|h| u8::from_str_radix(h, 16).ok())
                    })
                    .collect();
                Some(ForgottenMount {
                    id: MountId(String::from_utf8(bytes?).ok()?),
                    root: NodeId(root.parse().ok()?),
                    allowed: match allowed {
                        "1" => true,
                        "0" => false,
                        _ => return None,
                    },
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::ForgottenMount;
    use crate::ids::{MountId, NodeId};

    /// Any id, one holding the separators included, comes back as it went;
    /// a line in another form is skipped.
    #[test]
    fn forgotten_mounts_round_trip() {
        let all: Vec<ForgottenMount> =
            [("ext:1", 4, true), ("a\nb c", 9, false), ("ü 9", 12, false)]
                .into_iter()
                .map(|(id, n, allowed)| ForgottenMount {
                    id: MountId(id.into()),
                    root: NodeId(n),
                    allowed,
                })
                .collect();
        assert_eq!(ForgottenMount::decode(&ForgottenMount::encode(&all)), all);
        assert_eq!(
            ForgottenMount::decode("zz 1 1\n0 1 1\n61 x 1\n61 1 2"),
            Vec::new()
        );
    }
}
