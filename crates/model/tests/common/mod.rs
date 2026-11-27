//! A naive "perfect sync" for testing the model against itself.
//!
//! It plays a scenario on plain trees: people's acts change a device or
//! Hearth; after each act every online device syncs by taking the
//! model's own settled outcome ([`reconcile`]) and making it so, one
//! request and one disk step at a time, the way an engine would; it
//! records every step as the observations the checkers read. Faults are
//! played as simply as they can be while keeping their meaning.
//!
//! Each [`Mutant`] breaks one rule on purpose. A checker that does not
//! report its mutant does not bite (tests/mutants.rs).
//!
//! This is test code: it is a stand-in for the engine, not a second
//! engine. It runs in one thread, reads no clock and no randomness, so a
//! scenario gives the same trace every time (I13).

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use hearth_sync_model::apply::{Namespace, apply_act, lookup};
use hearth_sync_model::name::{Stamp, conflict_name, name_key, nfc, volume_key};
use hearth_sync_model::reconcile::{
    CopyReason, DeviceContext, Listing, MountRule, Settled, perms, reconcile,
};
use hearth_sync_model::scenario::{Act, AdminOp, FaultOp, Op, Scenario, Side};
use hearth_sync_model::trace::{
    Condition, DeviceView, EngineAction, Event, ListedAt, MountView, Outcome, Request, RequestKind,
    RootState, ServerView, Shared, Snapshot, Step, Trace, Write, WriteOp, share,
};
use hearth_sync_model::tree::{Hash, IdTree, Kind, Node, NodeId, PathTree, ROOT, is_within};

/// One deliberate defect each, named for the guarantee it breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mutant {
    /// No defect.
    None,
    /// I1: removes and replaces local files without holding them.
    UnlinkWithoutHolding,
    /// I1: empties the holding area after every round, whatever it holds.
    PurgeHoldingEarly,
    /// I2 and I9: drops the conflict copy and overwrites the local edit.
    DropConflictCopy,
    /// I3: writes to Hearth without conditions.
    BlindWrites,
    /// I4: lets a download show at its name before it is complete.
    PartialVisible,
    /// I5: puts an altered download in place without checking its hash.
    TrustCorruptDownload,
    /// I6: syncs a missing root as an empty folder.
    DeleteOnMissingRoot,
    /// I6: reads a restored server's missing files as deletions.
    EpochAsRetention,
    /// I7: keeps uploading after it settled.
    SyncLoop,
    /// I8: sends local names as they are on disk, not in NFC.
    NoNfc,
    /// I9: makes two conflict copies of one losing version.
    DuplicateCopy,
    /// I10: renames local files whose names Hearth refuses, to send them.
    SanitizeRefusedNames,
    /// I11: uploads again after a crash what was already uploaded.
    ReuploadAfterCrash,
    /// I12: downloads everything again after losing its database.
    RedownloadAfterDbLoss,
    /// I13: writes something into its log that differs between runs.
    NondeterministicLog,
    /// 3.11: deletes many files without pausing.
    NoMassGuard,
    /// Decides conflicts by modification time: the newer wins, no copy.
    TrustMtimes,
    /// I10 (a listing must be true): does not send a local edit and
    /// lists the file as a name clash instead.
    ListsEditAsClash,
    /// I10 (a listing must be true): leaves a refused edit of a
    /// read-only file in place, listed, instead of restoring Hearth's
    /// version and keeping the edit as a copy.
    KeepsRefusedEditInPlace,
    /// I8 (R10: only the name stays behind): an item kept under its old
    /// name no longer gets Hearth's content.
    FreezesKeptName,
    /// I10 (listed items are left untouched): replaces the content of a
    /// file it lists for its name.
    TouchesListedContent,
    /// I10 (listed items are left untouched): renames, on Hearth, an item
    /// that waits for its name, so that it fits this device.
    RenamesWaitingItem,
    /// I10 (the engine invents no names; R6): renames a departed share's
    /// folder "(no longer shared)" and syncs it into the person's files.
    RenamesDepartedShare,
    /// I7 (a delete is never undone): uploads again a file Hearth
    /// deleted and this device did not change.
    ResurrectsDeleted,
    /// I3 (R27, first rule): answers a conflict by writing its own
    /// content over Hearth's newer one, with the newer version as its
    /// condition ("retry with the new etag blindly").
    RetriesBlindly,
    /// I3 (R27, second rule): records Hearth's new content as synced
    /// without downloading it.
    RecordsUnverified,
    /// I7 (R25): reads the feed once more after it settled.
    ReadsFeedWhenSettled,
    /// I7 (R25): reads the feed when the network changes under a device
    /// that has nothing to do.
    ReadsFeedOnNetworkChange,
    /// I10 (R21 part 1): does not list an item on Hearth that bears one
    /// of the engine's own names.
    HidesEngineName,
    /// I10 (R21 part 3): makes a deleted folder again for what Hearth
    /// holds in it, and does not list it.
    HidesKeptFolder,
    /// I10 (R16, R21 part 2): uploads a file whose name the rules ignore.
    UploadsIgnored,
    /// I10 (R16; 3.14): removes a folder Hearth deleted together with the
    /// ignored files that remain in it.
    RemovesIgnoredWithFolder,
    /// I10 (R6, R31): reads a failed request as its mounts having left,
    /// and lists their folders as no longer shared.
    ListsFailedMountAsGone,
    /// I12 (R13): after losing its database, takes Hearth's listing for
    /// its history and deletes on Hearth what its disk does not hold.
    DeletesAfterDbLoss,
    /// I2 (R24 (b)): leaves the replaced, unsynced file under its
    /// temporary name while it goes idle (a wait), and only then makes
    /// the conflict copy.
    RestsDuringSwapWindow,
    /// I2 (R24): makes no conflict copy and leaves the replaced, unsynced
    /// file under its temporary name for good.
    LeavesUnsyncedInTemp,
    /// I3 (R21 part 3, judged by R27): deletes a folder on Hearth in one
    /// request over a file this device never synced.
    DeletesFolderOverIgnored,
}

/// A counter that survives between runs: what [`Mutant::NondeterministicLog`]
/// leaks into its log.
static RUNS: AtomicU64 = AtomicU64::new(0);

// The one-shot faults and the "after" marks are each their own fact;
// any of them may be pending at once.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
struct Dev {
    ctx: DeviceContext,
    tree: IdTree,
    base: IdTree,
    holding: BTreeSet<Hash>,
    /// Contents under journalled temporary names. The unbroken stand-in
    /// swaps and checks in one step, so it leaves nothing here.
    temporary: BTreeSet<Hash>,
    listed: BTreeMap<ListedAt, String>,
    online: bool,
    root: RootState,
    paused: Option<String>,
    saved_tree: Option<IdTree>,
    skew: i64,
    remote_view: PathTree,
    /// Nodes kept on the device only ("<name> (no longer shared)").
    local_only: BTreeSet<NodeId>,
    /// Paths the device may not touch (a denied path).
    denied: BTreeSet<String>,
    mass_confirmed: bool,
    // Pending one-shot faults.
    fail_next_request: bool,
    lose_next_answer: bool,
    crash_next_round: bool,
    corrupt_next_download: bool,
    disk_full_next: bool,
    after_crash: bool,
    after_db_loss: bool,
}

#[derive(Debug, Clone)]
struct Mount {
    path: String,
    trash: bool,
    versions: bool,
    perms: u8,
    present: bool,
    hidden: Option<IdTree>,
}

/// Hearth as a backup holds it: the person's tree, what was displaced,
/// and which mounts they had (a share is a row of Hearth's database like
/// any other, so a restore brings back the shares of that day).
#[derive(Debug, Clone)]
struct Backup {
    server: IdTree,
    versions: BTreeSet<Hash>,
    trash: BTreeSet<Hash>,
    mounts: Vec<Mount>,
}

struct World {
    sc: Scenario,
    mutant: Mutant,
    server: IdTree,
    versions: BTreeSet<Hash>,
    trash: BTreeSet<Hash>,
    mounts: Vec<Mount>,
    refused: BTreeMap<String, String>,
    backup: Backup,
    devs: BTreeMap<String, Dev>,
    next_id: NodeId,
    time: i64,
    trace: Trace,
    /// The run was given up ([`Event::Stuck`]): no further op is played.
    stuck: bool,
    /// Every node id Hearth has held as an entry, so far.
    ever_on_hearth: BTreeSet<NodeId>,
}

/// The most rounds of every device after one outside event. The unbroken
/// stand-in comes to rest in a handful (one device sends, the others
/// follow, one quiet round); reaching this bound is a sync loop, and the
/// run ends with [`Event::Stuck`], which I7's checker reports.
const ROUND_BOUND: usize = 50;

/// The most steps of one run. Scenarios of the generator's size stay far
/// below it; a run that reaches it ends with [`Event::Stuck`]. Together
/// with the shared trees of the snapshots this bounds a run's memory by
/// design: no run is ever cut by the memory cap instead of reporting.
const STEP_BOUND: usize = 30_000;

/// Plays `sc` with the naive sync (with `mutant`'s defect) and returns
/// the trace.
pub(crate) fn run(sc: &Scenario, mutant: Mutant) -> Trace {
    let mut w = World {
        sc: sc.clone(),
        mutant,
        server: IdTree::new(),
        versions: BTreeSet::new(),
        trash: BTreeSet::new(),
        mounts: sc
            .mounts
            .iter()
            .map(|m| Mount {
                path: m.path.clone(),
                trash: m.trash,
                versions: m.versions,
                perms: m.perms,
                present: m.at_start,
                hidden: None,
            })
            .collect(),
        refused: BTreeMap::new(),
        backup: Backup {
            server: IdTree::new(),
            versions: BTreeSet::new(),
            trash: BTreeSet::new(),
            mounts: Vec::new(),
        },
        devs: BTreeMap::new(),
        next_id: 1,
        time: 1_795_615_402_000_000,
        trace: Trace {
            scenario: sc.clone(),
            start: Snapshot::default(),
            steps: Vec::new(),
            log: Vec::new(),
        },
        stuck: false,
        ever_on_hearth: BTreeSet::new(),
    };
    for m in w.mounts.clone() {
        if m.present {
            w.make_mount_folder(&m.path);
        }
    }
    for d in &sc.devices {
        w.devs.insert(
            d.name.clone(),
            Dev {
                ctx: DeviceContext {
                    device: d.name.clone(),
                    utc_offset_secs: d.utc_offset_secs,
                    volume: d.volume,
                    mounts: Vec::new(),
                },
                tree: w.server.clone(),
                base: w.server.clone(),
                holding: BTreeSet::new(),
                temporary: BTreeSet::new(),
                listed: BTreeMap::new(),
                online: true,
                root: RootState::Present,
                paused: None,
                saved_tree: None,
                skew: 0,
                remote_view: w.server.to_paths(),
                local_only: BTreeSet::new(),
                denied: BTreeSet::new(),
                mass_confirmed: false,
                fail_next_request: false,
                lose_next_answer: false,
                crash_next_round: false,
                corrupt_next_download: false,
                disk_full_next: false,
                after_crash: false,
                after_db_loss: false,
            },
        );
    }
    w.backup = w.take_backup();
    w.trace.start = w.snapshot();
    if mutant == Mutant::NondeterministicLog {
        let n = RUNS.fetch_add(1, Ordering::SeqCst);
        w.trace.log.push(format!("run {n}"));
    }
    for op in &sc.ops {
        if w.stuck {
            break;
        }
        w.op(op);
    }
    w.trace
}

impl World {
    fn take_backup(&self) -> Backup {
        Backup {
            server: self.server.clone(),
            versions: self.versions.clone(),
            trash: self.trash.clone(),
            mounts: self.mounts.clone(),
        }
    }

    fn make_mount_folder(&mut self, path: &str) {
        let mut next = self.next_id;
        apply_act(
            &mut self.server,
            Namespace::Hearth,
            &Act::Mkdir { path: path.into() },
            self.time,
            &mut next,
        );
        self.next_id = next;
    }

    /// A world that cannot be: two items under one name on Hearth, or
    /// under two names one volume holds as one on a disk. A stand-in that
    /// reaches it has overwritten something a tree by path would hide,
    /// so the run stops here, loudly, and is reported as a failure.
    fn assert_one_item_per_name(&self) {
        let mut seen: BTreeSet<(NodeId, &str)> = BTreeSet::new();
        for n in self.server.nodes.values() {
            assert!(
                seen.insert((n.parent, &n.name)),
                "the stand-in put two items at one name on Hearth: {:?}",
                n.name
            );
        }
        for (device, d) in &self.devs {
            let mut seen: BTreeSet<(NodeId, String)> = BTreeSet::new();
            for n in d.tree.nodes.values() {
                assert!(
                    seen.insert((n.parent, volume_key(d.ctx.volume, &n.name))),
                    "the stand-in put two items at one name on {device}'s disk: {:?}",
                    n.name
                );
            }
        }
    }

    /// The state now, sharing every tree that did not change since the
    /// last snapshot (see [`share`]).
    fn snapshot(&self) -> Snapshot {
        self.assert_one_item_per_name();
        let last = self
            .trace
            .steps
            .last()
            .map_or(&self.trace.start, |s| &s.after);
        let shared = |previous: Option<&Shared>, tree: PathTree| match previous {
            Some(p) => share(p, tree),
            None => Shared::new(tree),
        };
        let mut mounts = BTreeMap::new();
        mounts.insert(
            String::new(),
            MountView {
                trash: true,
                versions: true,
                perms: perms::ALL,
            },
        );
        for m in self.mounts.iter().filter(|m| m.present) {
            mounts.insert(
                m.path.clone(),
                MountView {
                    trash: m.trash,
                    versions: m.versions,
                    perms: m.perms,
                },
            );
        }
        let devices = self
            .devs
            .iter()
            .map(|(name, d)| {
                let tree = if d.root == RootState::Present {
                    d.tree.to_paths()
                } else {
                    PathTree::new()
                };
                let prev = last.devices.get(name);
                (
                    name.clone(),
                    DeviceView {
                        tree: shared(prev.map(|p| &p.tree), tree),
                        holding: d.holding.clone(),
                        temporary: d.temporary.clone(),
                        listed: d.listed.clone(),
                        synced: shared(prev.map(|p| &p.synced), d.base.to_paths()),
                        remote_view: shared(prev.map(|p| &p.remote_view), d.remote_view.clone()),
                        root: d.root,
                        online: d.online,
                        paused: d.paused.clone(),
                    },
                )
            })
            .collect();
        Snapshot {
            time: self.time,
            server: ServerView {
                tree: shared(Some(&last.server.tree), self.server.to_paths()),
                versions: self.versions.clone(),
                trash: self.trash.clone(),
                mounts,
            },
            devices,
        }
    }

    fn record(&mut self, event: Event) {
        self.time += 1_000_000;
        // (Every change of Hearth's tree is followed by a recorded step.)
        self.ever_on_hearth
            .extend(self.server.nodes.keys().copied());
        self.trace
            .log
            .push(format!("{} {:?}", self.trace.steps.len(), event));
        let after = self.snapshot();
        self.trace.steps.push(Step { event, after });
    }

    fn engine(&mut self, device: &str, action: EngineAction) {
        self.record(Event::Engine {
            device: device.to_string(),
            action,
        });
    }

    fn request(&mut self, device: &str, kind: RequestKind, outcome: Outcome) {
        self.engine(device, EngineAction::Request(Request { kind, outcome }));
    }

    /// The mount holding server path `path`.
    fn mount_at(&self, path: &str) -> Option<&Mount> {
        self.mounts
            .iter()
            .filter(|m| m.present && is_within(path, &m.path))
            .max_by_key(|m| m.path.len())
    }

    fn keeps_trash(&self, path: &str) -> bool {
        self.mount_at(path).is_none_or(|m| m.trash)
    }

    fn keeps_versions(&self, path: &str) -> bool {
        self.mount_at(path).is_none_or(|m| m.versions)
    }

    fn op(&mut self, op: &Op) {
        match op {
            Op::Person { side, act } => self.person(side, act),
            Op::Admin(a) => self.admin(a),
            Op::Fault { device, fault } => self.fault(device, fault),
            Op::Confirm { device } => {
                if let Some(d) = self.devs.get_mut(device) {
                    d.mass_confirmed = true;
                    if d.root == RootState::Replaced {
                        // "Go on" with a replaced root: a new, empty root;
                        // nothing is deleted anywhere (the model's reading,
                        // docs/contract-questions.md M5).
                        d.root = RootState::Present;
                        d.tree = IdTree::new();
                        d.base = IdTree::new();
                    }
                    d.paused = None;
                }
                self.record(Event::Confirm {
                    device: device.clone(),
                });
                self.sync_all();
            }
            Op::Settle => self.settle(),
        }
    }

    fn person(&mut self, side: &Side, act: &Act) {
        let applied = match side {
            Side::Web => self.web_act(act),
            Side::Device(name) => {
                let time = self.time;
                let mut next = self.next_id;
                let applied = match self.devs.get_mut(name) {
                    Some(d) if d.root == RootState::Present => {
                        let mtime = time + d.skew * 1_000_000;
                        apply_act(
                            &mut d.tree,
                            Namespace::Device(d.ctx.volume),
                            act,
                            mtime,
                            &mut next,
                        )
                    }
                    _ => false,
                };
                self.next_id = next;
                applied
            }
        };
        self.record(Event::Person {
            side: side.clone(),
            act: act.clone(),
            applied,
        });
        self.sync_all();
    }

    /// A web act: Hearth keeps what it displaces (versions, trash).
    fn web_act(&mut self, act: &Act) -> bool {
        let before = self.server.to_paths();
        let mut next = self.next_id;
        let applied = apply_act(
            &mut self.server,
            Namespace::Hearth,
            act,
            self.time,
            &mut next,
        );
        self.next_id = next;
        if applied {
            self.keep_displaced(&before);
        }
        applied
    }

    /// After Hearth's tree changed from `before`: replaced contents become
    /// versions and removed ones go to the trash, where the mount keeps
    /// them (sync-api 4).
    fn keep_displaced(&mut self, before: &PathTree) {
        let after = self.server.to_paths();
        for (p, k) in &before.entries {
            let Some(h) = k.hash() else { continue };
            if after.holds(h) {
                continue;
            }
            match after.get(p) {
                Some(Kind::File { .. }) => {
                    if self.keeps_versions(p) {
                        self.versions.insert(h.clone());
                    }
                }
                _ => {
                    if self.keeps_trash(p) {
                        self.trash.insert(h.clone());
                    }
                }
            }
        }
    }

    fn admin(&mut self, a: &AdminOp) {
        match a {
            AdminOp::ShareArrive { path } => {
                if let Some(i) = self
                    .mounts
                    .iter()
                    .position(|m| m.path == *path && !m.present)
                {
                    self.mounts[i].present = true;
                    match self.mounts[i].hidden.take() {
                        Some(sub) => self.server.nodes.extend(sub.nodes),
                        None => self.make_mount_folder(path),
                    }
                    for name in self.devs.keys().cloned().collect::<Vec<_>>() {
                        self.share_back_on(&name, path);
                    }
                }
            }
            AdminOp::ShareLeave { path } => {
                if let Some(i) = self
                    .mounts
                    .iter()
                    .position(|m| m.path == *path && m.present)
                {
                    let root = lookup(&self.server, Namespace::Hearth, path);
                    let mut hidden = IdTree::new();
                    if let Some(root) = root {
                        for id in self.server.subtree(root) {
                            if let Some(n) = self.server.nodes.remove(&id) {
                                hidden.nodes.insert(id, n);
                            }
                        }
                        for name in self.devs.keys().cloned().collect::<Vec<_>>() {
                            self.share_left_on(&name, root);
                        }
                    }
                    self.mounts[i].present = false;
                    self.mounts[i].hidden = Some(hidden);
                }
            }
            AdminOp::Restore => {
                let before = std::mem::replace(&mut self.server, self.backup.server.clone());
                self.versions = self.backup.versions.clone();
                self.trash = self.backup.trash.clone();
                // The shares of the backup's day are back, and those
                // given since are gone (seed 8420: the restored tree held
                // a mount's folder while the mount still read as gone).
                let was = std::mem::replace(&mut self.mounts, self.backup.mounts.clone());
                let names: Vec<String> = self.devs.keys().cloned().collect();
                for (old, new) in was.iter().zip(self.mounts.clone()) {
                    if old.present == new.present {
                        continue;
                    }
                    for name in &names {
                        if new.present {
                            self.share_back_on(name, &new.path);
                        } else if let Some(root) = lookup(&before, Namespace::Hearth, &old.path) {
                            self.share_left_on(name, root);
                        }
                    }
                }
                for d in self.devs.values_mut() {
                    if self.mutant != Mutant::EpochAsRetention {
                        // A changed epoch: full resync by hashes (3.11).
                        d.base = IdTree::new();
                    }
                }
            }
            AdminOp::Restart | AdminOp::CursorExpire => {}
            AdminOp::EmptyTrash => self.trash.clear(),
            AdminOp::Refuse { path, code } => {
                self.refused.insert(nfc(path), code.clone());
            }
        }
        self.record(Event::Admin(a.clone()));
        self.sync_all();
    }

    /// A mount left (3.17, R6): its local folder stays exactly as it is,
    /// shut out of sync, listed once as `no_longer_shared`; nothing held,
    /// renamed, deleted or uploaded.
    fn share_left_on(&mut self, name: &str, root: NodeId) {
        let mutant = self.mutant;
        let mut next = self.next_id;
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        // The mount's whole subtree leaves the synced tree, also what the
        // device does not hold (an item of the mount it deleted or never
        // got would otherwise stay there without its folder: seed 1359).
        for id in d.base.subtree(root) {
            d.base.nodes.remove(&id);
        }
        // The folder is on the disk also while the root is away (seed
        // 3934: a share that left while the disk was unplugged was
        // uploaded as the person's own when the disk came back).
        let away = d.root == RootState::Missing;
        let Some(tree) = (if away {
            d.saved_tree.as_mut()
        } else {
            Some(&mut d.tree)
        }) else {
            return;
        };
        if !tree.has(root) {
            return;
        }
        if mutant == Mutant::RenamesDepartedShare {
            // The reading R6 withdrew: the folder renamed and then synced
            // as the person's own.
            if let Some(n) = tree.nodes.get_mut(&root) {
                n.name = format!("{} (no longer shared)", n.name);
            }
            return;
        }
        // What stays is no longer the mount's entries to this device:
        // they are files of its own now, with identities of their own
        // (seed 6212: another device uploaded one of the mount's files
        // into the person's own tree, and this device's leftover copy
        // was taken for that very file).
        let left = tree.subtree(root);
        let renumbered = renumber(tree, &left, &mut next);
        d.local_only.extend(renumbered.values().copied());
        let kept_root = renumbered.get(&root).copied().unwrap_or(root);
        if let Some(p) = tree.path(kept_root) {
            d.listed
                .insert(ListedAt::Device(p.join("/")), "no_longer_shared".into());
        }
        self.next_id = next;
    }

    /// The mount at `path` came back: the folder that stayed is synced
    /// with it again, without history (R6, R5): by path and content, as
    /// two trees that never knew each other.
    fn share_back_on(&mut self, name: &str, path: &str) {
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        let ns = Namespace::Device(d.ctx.volume);
        // (On the disk, wherever the disk is: see `share_left_on`.)
        for tree in [Some(&d.tree), d.saved_tree.as_ref()].into_iter().flatten() {
            if let Some(folder) = lookup(tree, ns, path) {
                for id in tree.subtree(folder) {
                    d.local_only.remove(&id);
                }
            }
        }
        d.listed.retain(|_, r| r != "no_longer_shared");
    }

    /// Without its history a device cannot know that a file on its disk
    /// is the entry Hearth has somewhere else (I12: "the next start
    /// compares disk and Hearth by content hash"): to the engine it is a
    /// new file, and Hearth's entry one it does not have. This stand-in's
    /// trees share node ids between a device and Hearth, which would let
    /// the merge see through the lost history. So a node on the disk
    /// that the synced tree does not hold keeps its id only when Hearth
    /// has that very node at that very place (then the two are compared:
    /// equal contents adopted, different ones a conflict copy); when
    /// Hearth has it elsewhere, or a departed mount does, it gets an id
    /// of its own (seed 8177). So does one whose entry Hearth has since
    /// deleted: uploaded again it is a new entry, "no id is given out
    /// twice" (R22 part 1), and another device that still knows the old
    /// entry must not take the new one for it (seed 1662: it sent its
    /// edit of the deleted file over the file that had come back).
    fn forget_identities(&mut self, name: &str) {
        let hidden: BTreeSet<NodeId> = self
            .mounts
            .iter()
            .filter_map(|m| m.hidden.as_ref())
            .flat_map(|t| t.nodes.keys().copied())
            .collect();
        let mut next = self.next_id;
        if let Some(d) = self.devs.get_mut(name) {
            // A renumbered folder's children are then elsewhere too.
            loop {
                let strangers: BTreeSet<NodeId> = d
                    .tree
                    .nodes
                    .iter()
                    .filter(|(id, _)| !d.base.has(**id) && !d.local_only.contains(id))
                    .filter(|(id, n)| {
                        let there_as_here = self
                            .server
                            .get(**id)
                            .is_some_and(|s| s.parent == n.parent && s.name == nfc(&n.name));
                        (hidden.contains(id) || self.ever_on_hearth.contains(id)) && !there_as_here
                    })
                    .map(|(id, _)| *id)
                    .collect();
                if strangers.is_empty() {
                    break;
                }
                renumber(&mut d.tree, &strangers, &mut next);
            }
        }
        self.next_id = next;
    }

    fn fault(&mut self, device: &str, f: &FaultOp) {
        if let Some(d) = self.devs.get_mut(device) {
            match f {
                FaultOp::Offline => d.online = false,
                FaultOp::Online => d.online = true,
                // Nothing changes for the device; what it sends is said
                // after the event is recorded (below).
                FaultOp::NetworkChange => {}
                FaultOp::Drop(_) | FaultOp::Stall(_) => d.fail_next_request = true,
                FaultOp::LoseAnswer(_) => d.lose_next_answer = true,
                FaultOp::Crash(_) => d.crash_next_round = true,
                FaultOp::DiskFull(_) => d.disk_full_next = true,
                FaultOp::Deny(p) => {
                    d.denied.insert(nfc(p));
                }
                FaultOp::Skew(s) => d.skew += s,
                FaultOp::Corrupt(_) => d.corrupt_next_download = true,
                FaultOp::RootVanish => {
                    if d.root == RootState::Present {
                        d.root = RootState::Missing;
                        d.saved_tree = Some(std::mem::take(&mut d.tree));
                    }
                }
                FaultOp::RootBack => {
                    if d.root == RootState::Missing {
                        d.root = RootState::Present;
                        d.tree = d.saved_tree.take().unwrap_or_default();
                    }
                }
                FaultOp::RootReplaced => {
                    d.root = RootState::Replaced;
                    d.tree = IdTree::new();
                    d.saved_tree = None;
                    d.paused = Some("root".into());
                    // Everything of the old root went with it: the files
                    // it kept for itself, its holding area (it lies under
                    // the root, sync.md 3.7), and so every listing about
                    // them (seeds 50, 840: a departed share's folder was
                    // still listed after the disk that held it was gone).
                    d.local_only.clear();
                    d.holding.clear();
                    d.temporary.clear();
                    d.listed.clear();
                }
                FaultOp::DbDeleted => {
                    d.base = IdTree::new();
                    d.after_db_loss = true;
                }
            }
        }
        self.record(Event::Fault {
            device: device.to_string(),
            fault: f.clone(),
        });
        self.sync_all();
        if *f == FaultOp::NetworkChange && !self.stuck {
            self.new_wait(device);
        }
    }

    /// The network changed under `device`: it "ends its open wait and
    /// starts a new one, and nothing else" (3.17, R25). A device that is
    /// offline, paused or without its root has no wait open.
    fn new_wait(&mut self, device: &str) {
        let waits = self
            .devs
            .get(device)
            .is_some_and(|d| d.online && d.paused.is_none() && d.root == RootState::Present);
        if !waits {
            return;
        }
        if self.mutant == Mutant::ReadsFeedOnNetworkChange {
            self.request(device, RequestKind::Changes, Outcome::Done);
        }
        self.request(device, RequestKind::Wait, Outcome::Done);
    }

    fn settle(&mut self) {
        for d in self.devs.values_mut() {
            d.online = true;
            d.fail_next_request = false;
            d.lose_next_answer = false;
            d.crash_next_round = false;
            d.disk_full_next = false;
        }
        // A root still away comes back, as its own step: an engine must
        // never be seen acting on a root that the trace shows missing
        // (I6 reads the root's state before each engine step; seed 3823).
        let away: Vec<String> = self
            .devs
            .iter()
            .filter(|(_, d)| d.root == RootState::Missing)
            .map(|(name, _)| name.clone())
            .collect();
        for name in away {
            if let Some(d) = self.devs.get_mut(&name) {
                d.root = RootState::Present;
                d.tree = d.saved_tree.take().unwrap_or_default();
            }
            self.record(Event::Fault {
                device: name,
                fault: FaultOp::RootBack,
            });
        }
        self.sync_all();
        if self.stuck {
            // Not at rest: there is no settled point to declare.
            return;
        }
        let names: Vec<String> = self.devs.keys().cloned().collect();
        self.record(Event::Settled);
        for name in &names {
            if self.mutant == Mutant::ReadsFeedWhenSettled {
                self.request(name, RequestKind::Changes, Outcome::Done);
            }
            if self.mutant == Mutant::SyncLoop {
                let file = self
                    .server
                    .to_paths()
                    .entries
                    .into_iter()
                    .find_map(|(p, k)| k.hash().map(|h| (p, h.clone())));
                if let Some((path, hash)) = file {
                    self.request(name, RequestKind::Upload { path, hash }, Outcome::Done);
                }
            }
            self.request(name, RequestKind::Wait, Outcome::Done);
        }
        for d in self.devs.values_mut() {
            d.mass_confirmed = false;
            d.after_crash = false;
            d.after_db_loss = false;
        }
        self.backup = self.take_backup();
    }

    /// Every online device syncs, round after round, until a round
    /// changes nothing. Bounded by design: a run that does not come to
    /// rest within [`ROUND_BOUND`] rounds, or grows past [`STEP_BOUND`]
    /// steps, ends with [`Event::Stuck`] (a failure the checkers report
    /// with the scenario), never silently and never by filling memory.
    fn sync_all(&mut self) {
        if self.stuck {
            return;
        }
        for _ in 0..ROUND_BOUND {
            let mut changed = false;
            let names: Vec<String> = self.devs.keys().cloned().collect();
            for name in names {
                changed |= self.sync_device(&name);
            }
            if self.trace.steps.len() > STEP_BOUND {
                self.give_up(format!("more than {STEP_BOUND} steps in one run"));
                return;
            }
            if !changed {
                return;
            }
        }
        self.give_up(format!(
            "the devices were not at rest after {ROUND_BOUND} rounds"
        ));
    }

    /// Ends the run with [`Event::Stuck`].
    fn give_up(&mut self, reason: String) {
        self.stuck = true;
        self.record(Event::Stuck { reason });
    }

    fn context(&self, d: &Dev) -> DeviceContext {
        let mut ctx = d.ctx.clone();
        ctx.mounts = self
            .mounts
            .iter()
            .filter(|m| m.present)
            .filter_map(|m| {
                lookup(&self.server, Namespace::Hearth, &m.path).map(|root| MountRule {
                    root,
                    perms: m.perms,
                })
            })
            .collect();
        ctx
    }

    /// One sync round of one device. Returns whether it changed anything.
    // The round's steps in the order they happen: read the feed, take
    // the outcome, keep back what must be, send, fetch, commit.
    #[allow(clippy::too_many_lines)]
    fn sync_device(&mut self, name: &str) -> bool {
        let Some(dev) = self.devs.get(name).cloned() else {
            return false;
        };
        let missing_root_sync =
            dev.root == RootState::Missing && self.mutant == Mutant::DeleteOnMissingRoot;
        if !dev.online
            || dev.paused.is_some()
            || (dev.root != RootState::Present && !missing_root_sync)
        {
            return false;
        }
        self.forget_identities(name);
        let Some(dev) = self.devs.get(name).cloned() else {
            return false;
        };
        // The feed: the device learns Hearth's present state.
        let server_paths = self.server.to_paths();
        if dev.remote_view != server_paths {
            if let Some(d) = self.devs.get_mut(name) {
                d.remote_view = server_paths.clone();
            }
            self.request(name, RequestKind::Changes, Outcome::Done);
        }
        let ctx = self.context(&dev);
        let mut local = dev.tree.clone();
        for id in &dev.local_only {
            local.nodes.remove(id);
        }
        // (The mutant's base: Hearth's listing, as if the disk had held
        // all of it before the database was lost.)
        let base = if self.mutant == Mutant::DeletesAfterDbLoss && dev.after_db_loss {
            &self.server
        } else {
            &dev.base
        };
        let mut s = match reconcile(base, &local, &self.server, &ctx, self.next_id) {
            Ok(s) => s,
            Err(e) => panic!("the stand-in made trees the model cannot read: {e:?}"),
        };
        self.next_id = self.next_id.max(s.server.next_id()).max(s.device.next_id()) + 1;
        // An item under an ignored name is told apart from the node the
        // other side knows (R21 part 2): the device's tree and its
        // synced tree take the new ids before the outcome is applied.
        let mut dev = dev;
        if !s.renumbered.is_empty() {
            dev.tree.renumber(&s.renumbered);
            dev.base.renumber(&s.renumbered_base);
            if let Some(d) = self.devs.get_mut(name) {
                d.tree.renumber(&s.renumbered);
                d.base.renumber(&s.renumbered_base);
            }
        }
        self.mutate(&dev, &mut s);
        let mut listed: BTreeMap<ListedAt, String> = BTreeMap::new();
        let kept_back = self.hold_back(&dev, &mut s, &mut listed);
        // The merge's listings, by the paths the items have once what is
        // kept back is kept back (a conflict copy that is not made is not
        // listed: seed 2455).
        // A listing of a device item that is not at its path yet, where
        // the disk still has another item, is made when the round is
        // done: a listing is about the item it names (seed 408).
        let mut listed_later: BTreeMap<ListedAt, String> = BTreeMap::new();
        for (id, why) in &s.listed {
            let device_path = s.device.path(*id);
            let other_there = device_path
                .as_ref()
                .and_then(|p| dev.tree.at_path(p))
                .is_some_and(|there| there != *id);
            let hearth_path = s.server.path(*id).map(|p| p.join("/"));
            list_item(
                if other_there {
                    &mut listed_later
                } else {
                    &mut listed
                },
                why,
                device_path.map(|p| p.join("/")),
                hearth_path,
            );
        }
        for (p, why) in &dev.listed {
            if why == "no_longer_shared" {
                listed.insert(p.clone(), why.clone());
            }
            // A folder made again for what Hearth holds in it stays
            // listed while that is why it is there (R21 part 3): the
            // merge has no memory, and once the folder is back on both
            // sides it sees nothing to say.
            // (Under the path the folder has when the round is done:
            // Hearth may rename it meanwhile, seed 408.)
            if why == "kept_for_ignored"
                && let ListedAt::Device(path) = p
                && let Some(folder) = lookup(&dev.tree, Namespace::Device(dev.ctx.volume), path)
                && self.server.has(folder)
                && let Some(now) = s.device.path(folder)
                && self
                    .server
                    .subtree(folder)
                    .iter()
                    .any(|below| !s.device.has(*below))
            {
                listed.insert(ListedAt::Device(now.join("/")), why.clone());
            }
        }
        for id in &dev.local_only {
            if let Some(n) = dev.tree.get(*id) {
                s.device.nodes.insert(*id, n.clone());
            }
        }
        let holders: BTreeSet<NodeId> = kept_back.iter().chain(&dev.local_only).copied().collect();
        Self::keep_places_of_holders(&dev, &mut s, &mut listed, &holders);

        let server_changes = s.server != self.server;
        let device_changes = s.device != dev.tree;
        if !server_changes && !device_changes {
            let mut listed = listed;
            listed.extend(listed_later);
            self.commit(name, s.base, listed);
            return false;
        }
        if self.mass_change(&dev, &s) {
            if let Some(d) = self.devs.get_mut(name) {
                d.paused = Some("mass_change".into());
            }
            self.engine(name, EngineAction::Note("paused: mass change".into()));
            return false;
        }
        if dev.fail_next_request {
            let gone: Vec<String> = if self.mutant == Mutant::ListsFailedMountAsGone {
                self.mounts
                    .iter()
                    .filter(|m| m.present)
                    .map(|m| m.path.clone())
                    .collect()
            } else {
                Vec::new()
            };
            if let Some(d) = self.devs.get_mut(name) {
                d.fail_next_request = false;
                for path in gone {
                    d.listed
                        .insert(ListedAt::Device(path), "no_longer_shared".into());
                }
            }
            self.request(name, RequestKind::Changes, Outcome::Failed);
            return true;
        }
        if dev.disk_full_next {
            // The disk refuses the round's first write: nothing done.
            if let Some(d) = self.devs.get_mut(name) {
                d.disk_full_next = false;
            }
            self.engine(name, EngineAction::Note("disk full".into()));
            return true;
        }
        // The round's listings are known before it acts.
        if let Some(d) = self.devs.get_mut(name) {
            d.listed = listed;
        }
        let uploads = self.push_to_server(name, &s);
        self.pull_to_device(name, &dev, &s);
        if let Some(d) = self.devs.get_mut(name) {
            d.remote_view = self.server.to_paths();
            let mut listed = d.listed.clone();
            listed.extend(listed_later);
            self.commit(name, s.base.clone(), listed);
        }
        if dev.crash_next_round {
            // Killed right after the round's commit; the next start finds
            // everything done (a crash anywhere else is the simulator's
            // business: this stand-in only needs one for its mutant).
            if let Some(d) = self.devs.get_mut(name) {
                d.crash_next_round = false;
                d.after_crash = true;
            }
            self.engine(name, EngineAction::Note("crash".into()));
            if self.mutant == Mutant::ReuploadAfterCrash {
                for (path, hash) in uploads {
                    self.request(name, RequestKind::Upload { path, hash }, Outcome::Done);
                }
            }
        }
        if self.mutant == Mutant::PurgeHoldingEarly {
            if let Some(d) = self.devs.get_mut(name) {
                d.holding.clear();
            }
            self.engine(name, EngineAction::Purge);
        }
        true
    }

    /// The round's last act: the synced tree and the listings as the
    /// round leaves them, recorded as a step of the engine when either
    /// changed (the checkers read the synced tree before and after each
    /// engine step: I3's second rule, R27).
    fn commit(&mut self, name: &str, base: IdTree, listed: BTreeMap<ListedAt, String>) {
        let Some(d) = self.devs.get_mut(name) else {
            return;
        };
        let changed = d.base != base || d.listed != listed;
        d.base = base;
        d.listed = listed;
        if changed {
            self.engine(name, EngineAction::Note("commit".into()));
        }
    }

    /// Applies the mutant's defect to a settled outcome.
    // One arm per mutant, each a few lines.
    #[allow(clippy::too_many_lines)]
    fn mutate(&mut self, dev: &Dev, s: &mut Settled) {
        match self.mutant {
            Mutant::DropConflictCopy | Mutant::LeavesUnsyncedInTemp => {
                for c in s.copies.clone() {
                    if c.reason == CopyReason::BothEdited {
                        s.server.nodes.remove(&c.id);
                        s.device.nodes.remove(&c.id);
                    }
                }
            }
            Mutant::DuplicateCopy => {
                for c in s.copies.clone() {
                    if let Some(n) = s.server.get(c.id).cloned() {
                        let id = self.next_id;
                        self.next_id += 1;
                        let dup = Node {
                            name: format!("{} copy", n.name),
                            ..n
                        };
                        s.server.nodes.insert(id, dup.clone());
                        s.device.nodes.insert(id, dup);
                    }
                }
            }
            Mutant::TrustMtimes => {
                for c in s.copies.clone() {
                    if c.reason != CopyReason::BothEdited {
                        continue;
                    }
                    // The node the copy came from: same folder, the name the
                    // copy's version wanted.
                    let original = s
                        .server
                        .nodes
                        .iter()
                        .find(|(id, n)| **id != c.id && n.name == c.original_name)
                        .map(|(id, _)| *id);
                    let local_mtime = s.server.get(c.id).map_or(0, |n| mtime(&n.kind));
                    s.server.nodes.remove(&c.id);
                    s.device.nodes.remove(&c.id);
                    if let Some(o) = original {
                        let remote_mtime = s.server.get(o).map_or(0, |n| mtime(&n.kind));
                        if local_mtime > remote_mtime {
                            let kind = Kind::File {
                                hash: c.hash.clone(),
                                mtime: local_mtime,
                            };
                            for t in [&mut s.server, &mut s.device, &mut s.base] {
                                if let Some(n) = t.nodes.get_mut(&o) {
                                    n.kind = kind.clone();
                                }
                            }
                        }
                    }
                }
            }
            Mutant::NoNfc => {
                // Keeps the on-disk spelling everywhere, so it never
                // corrects itself in a later round.
                for t in [&mut s.server, &mut s.device, &mut s.base] {
                    for (id, n) in &mut t.nodes {
                        if let Some(l) = dev.tree.get(*id)
                            && nfc(&l.name) == n.name
                        {
                            n.name.clone_from(&l.name);
                        }
                    }
                }
            }
            Mutant::RetriesBlindly => {
                for c in s.copies.clone() {
                    if c.reason == CopyReason::BothEdited
                        && let Some(local) = dev.tree.get(c.from)
                    {
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            t.nodes.remove(&c.id);
                            if let Some(n) = t.nodes.get_mut(&c.from) {
                                n.kind = local.kind.clone();
                            }
                        }
                    }
                }
            }
            Mutant::RecordsUnverified => {
                for (id, local) in &dev.tree.nodes {
                    if s.device
                        .get(*id)
                        .is_some_and(|n| !n.kind.same_content(&local.kind))
                        && dev
                            .base
                            .get(*id)
                            .is_some_and(|b| b.kind.same_content(&local.kind))
                    {
                        s.device.nodes.insert(*id, local.clone());
                    }
                }
            }
            Mutant::DeletesFolderOverIgnored => {
                for (id, why) in s.listed.clone() {
                    if why == Listing::KeptForIgnored && self.server.has(id) && !dev.tree.has(id) {
                        for gone in self.server.subtree(id) {
                            s.server.nodes.remove(&gone);
                            s.device.nodes.remove(&gone);
                            s.base.nodes.remove(&gone);
                        }
                        s.listed.remove(&id);
                    }
                }
            }
            Mutant::HidesEngineName => {
                s.listed.retain(|_, why| *why != Listing::EngineName);
            }
            Mutant::HidesKeptFolder => {
                s.listed
                    .retain(|id, why| *why != Listing::KeptForIgnored || !self.server.has(*id));
            }
            Mutant::UploadsIgnored => {
                for (id, n) in &dev.tree.nodes {
                    let ignored = hearth_sync_model::name::is_ignored(
                        &n.name,
                        n.parent == ROOT,
                        n.kind.is_folder(),
                    );
                    // (Once: by the next round Hearth has the name.)
                    if ignored
                        && s.server.has(n.parent)
                        && s.server.child_named(n.parent, &n.name).is_none()
                    {
                        s.server.nodes.insert(*id, n.clone());
                    }
                }
            }
            Mutant::RemovesIgnoredWithFolder => {
                for (id, why) in s.listed.clone() {
                    if why == Listing::KeptForIgnored && !self.server.has(id) {
                        for gone in dev.tree.subtree(id) {
                            s.device.nodes.remove(&gone);
                        }
                        s.listed.remove(&id);
                    }
                }
            }
            Mutant::ListsEditAsClash => {
                for (id, local) in &dev.tree.nodes {
                    if let (Some(theirs), Some(base)) = (self.server.get(*id), dev.base.get(*id))
                        && !local.kind.is_folder()
                        && !local.kind.same_content(&base.kind)
                    {
                        s.server.nodes.insert(*id, theirs.clone());
                        s.device.nodes.insert(*id, local.clone());
                        s.base.nodes.insert(*id, base.clone());
                        s.listed.insert(*id, Listing::NameClash);
                    }
                }
            }
            Mutant::KeepsRefusedEditInPlace => {
                for c in s.copies.clone() {
                    if c.reason == CopyReason::ReadOnly
                        && let Some(local) = dev.tree.get(c.from)
                    {
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            t.nodes.remove(&c.id);
                        }
                        s.listed.remove(&c.id);
                        s.device.nodes.insert(c.from, local.clone());
                        s.listed.insert(c.from, Listing::ReadOnlyEdit);
                    }
                }
            }
            Mutant::FreezesKeptName => {
                for (id, why) in s.listed.clone() {
                    if matches!(why, Listing::DeviceRefused(_))
                        && let Some(local) = dev.tree.get(id)
                    {
                        s.device.nodes.insert(id, local.clone());
                        if let Some(b) = dev.base.get(id) {
                            s.base.nodes.insert(id, b.clone());
                        }
                    }
                }
            }
            Mutant::TouchesListedContent => {
                for (id, why) in s.listed.clone() {
                    // Only once it was listed.
                    let was_listed = s
                        .device
                        .path(id)
                        .is_some_and(|p| dev.listed.contains_key(&ListedAt::Device(p.join("/"))));
                    let other = s
                        .device
                        .nodes
                        .iter()
                        .find(|(o, n)| **o != id && n.kind.hash().is_some())
                        .map(|(_, n)| n.kind.clone());
                    if let (Listing::HearthRefused(_), true, Some(n), Some(kind)) =
                        (why, was_listed, s.device.get(id).cloned(), other)
                        && !n.kind.is_folder()
                    {
                        s.device.nodes.insert(id, Node { kind, ..n });
                    }
                }
            }
            Mutant::RenamesWaitingItem => {
                for (id, why) in s.listed.clone() {
                    // Only once it was listed as waiting.
                    let was_listed = s
                        .server
                        .path(id)
                        .is_some_and(|p| dev.listed.contains_key(&ListedAt::Hearth(p.join("/"))));
                    if let (Listing::NameClash, true, false, Some(n)) =
                        (why, was_listed, s.device.has(id), s.server.get(id).cloned())
                    {
                        let stamp = Stamp::local(mtime(&n.kind), dev.ctx.utc_offset_secs);
                        let name = conflict_name(&n.name, &dev.ctx.device, stamp, 1, 250);
                        let renamed = Node { name, ..n };
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            t.nodes.insert(id, renamed.clone());
                        }
                        s.listed.remove(&id);
                    }
                }
            }
            Mutant::ResurrectsDeleted => {
                for (id, local) in &dev.tree.nodes {
                    let unchanged = dev
                        .base
                        .get(*id)
                        .is_some_and(|b| b.kind.same_content(&local.kind));
                    if unchanged
                        && !local.kind.is_folder()
                        && !self.server.has(*id)
                        && !s.server.has(*id)
                        && s.server.has(local.parent)
                    {
                        s.server.nodes.insert(*id, local.clone());
                        s.device.nodes.insert(*id, local.clone());
                    }
                }
            }
            Mutant::SanitizeRefusedNames => {
                for (id, why) in s.listed.clone() {
                    // Only once it was listed: "fixing" the name later.
                    let was_listed = s
                        .device
                        .path(id)
                        .is_some_and(|p| dev.listed.contains_key(&ListedAt::Device(p.join("/"))));
                    if let Listing::HearthRefused(_) = why
                        && was_listed
                        && let Some(n) = s.device.get(id).cloned()
                    {
                        let clean: String = n
                            .name
                            .chars()
                            .map(|c| if c == '\\' || c.is_control() { '_' } else { c })
                            .collect();
                        let clean = if clean.trim().is_empty()
                            || clean.eq_ignore_ascii_case(".htaccess")
                            || clean.eq_ignore_ascii_case(".part")
                        {
                            format!("_{clean}")
                        } else {
                            clean
                        };
                        let fixed = Node { name: clean, ..n };
                        s.device.nodes.insert(id, fixed.clone());
                        s.server.nodes.insert(id, fixed.clone());
                        s.base.nodes.insert(id, fixed);
                        s.listed.remove(&id);
                    }
                }
            }
            _ => {}
        }
    }

    /// Items under a path Hearth refuses or the device may not touch keep
    /// their state on both sides and are listed (I10).
    ///
    /// Returns the nodes kept back.
    // One pass over the outcome, in the order the comments give; each
    // part reads what the one before it kept back.
    #[allow(clippy::too_many_lines)]
    fn hold_back(
        &self,
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
    ) -> Vec<NodeId> {
        let mut blocked: Vec<(String, String)> = self
            .refused
            .iter()
            .map(|(p, c)| (p.clone(), format!("refused:{c}")))
            .collect();
        blocked.extend(dev.denied.iter().map(|p| (p.clone(), "denied".to_string())));
        if blocked.is_empty() {
            return Vec::new();
        }
        let ids: BTreeSet<NodeId> = s
            .server
            .nodes
            .keys()
            .chain(self.server.nodes.keys())
            .chain(s.device.nodes.keys())
            .chain(dev.tree.nodes.keys())
            .copied()
            .collect();
        let mut blocked_nodes: Vec<NodeId> = Vec::new();
        // Each with the blocked path that covers it and the reason.
        let mut blocked_why: Vec<(NodeId, String, String)> = Vec::new();
        for id in ids {
            let paths: Vec<String> = [
                self.server.path(id),
                s.server.path(id),
                dev.tree.path(id),
                s.device.path(id),
            ]
            .into_iter()
            .flatten()
            .map(|p| nfc(&p.join("/")))
            .collect();
            // A refused path is Hearth's, a denied one the device's own.
            let local_paths: Vec<String> = [dev.tree.path(id), s.device.path(id)]
                .into_iter()
                .flatten()
                .map(|p| nfc(&p.join("/")))
                .collect();
            let Some((root, reason)) = blocked.iter().find(|(b, r)| {
                let candidates = if r == "denied" { &local_paths } else { &paths };
                candidates.iter().any(|p| is_within(p, b))
            }) else {
                continue;
            };
            // A refused or denied path: the stand-in holds back
            // everything the device would do there, on both sides (a
            // simpler stand-in than a real engine, which could still
            // follow Hearth's own changes; the simulator plays it for
            // real).
            let changes =
                s.server.get(id) != self.server.get(id) || s.device.get(id) != dev.tree.get(id);
            if !changes {
                continue;
            }
            match self.server.get(id) {
                Some(n) => s.server.nodes.insert(id, n.clone()),
                None => s.server.nodes.remove(&id),
            };
            match dev.tree.get(id) {
                Some(n) => s.device.nodes.insert(id, n.clone()),
                None => s.device.nodes.remove(&id),
            };
            match dev.base.get(id) {
                Some(n) => s.base.nodes.insert(id, n.clone()),
                None => s.base.nodes.remove(&id),
            };
            blocked_nodes.push(id);
            blocked_why.push((id, root.clone(), reason.clone()));
        }
        let kept_folders = self.keep_folders_of_kept_back(dev, s, listed, &blocked_nodes);
        for (id, root, reason) in &blocked_why {
            // Listed on the side whose path the block covers; when the
            // other side has the item under another path, a pointer there
            // (docs/model-needs.md, "One item under two paths").
            // By the paths the item has when the round is done: a folder
            // above it may move in this very round and carry it along
            // (seed 43), or be kept for its sake after all (seed 1240:
            // listed before its folder was kept, the item had no path
            // and no listing).
            let device = s.device.path(*id).map(|p| p.join("/"));
            let hearth = s.server.path(*id).map(|p| p.join("/"));
            let device_in = device.as_ref().is_some_and(|d| is_within(&nfc(d), root));
            let hearth_in = hearth.as_ref().is_some_and(|h| is_within(h, root));
            if let (true, Some(d)) = (device_in, &device) {
                listed.insert(ListedAt::Device(d.clone()), reason.clone());
            }
            if let (true, Some(h)) = (hearth_in, &hearth) {
                listed.insert(ListedAt::Hearth(h.clone()), reason.clone());
            }
            if let (Some(d), Some(h)) = (&device, &hearth) {
                if device_in && !hearth_in {
                    listed.insert(ListedAt::Hearth(h.clone()), format!("other_name:{d}"));
                } else if hearth_in && !device_in {
                    listed.insert(ListedAt::Device(d.clone()), format!("other_name:{h}"));
                }
            }
        }
        // Nor a conflict copy of a kept-back item: the item's conflict is
        // not settled while it is kept back, so the merge would make the
        // copy again every round (I9: one copy per losing version; I7: no
        // sync loop). The copy is known by the node it was made from,
        // never by a name: a kept-back item may be renamed on one side
        // (seed 320, the runaway that filled the memory).
        for c in s.copies.clone() {
            // (A copy that is the item itself, renamed to step aside, is
            // not a new node and is kept back with the item: seed 3243.)
            if c.id != c.from && blocked_nodes.contains(&c.from) && !dev.tree.has(c.id) {
                s.server.nodes.remove(&c.id);
                s.device.nodes.remove(&c.id);
                s.base.nodes.remove(&c.id);
                s.listed.remove(&c.id);
            }
        }
        // Whatever was kept back may have lost its folder to an act the
        // person made around it: such orphans go (this stand-in keeps
        // trees well formed; the simulator plays denied paths for real).
        for t in [&mut s.server, &mut s.device, &mut s.base] {
            loop {
                let orphans: Vec<NodeId> = t
                    .nodes
                    .iter()
                    .filter(|(_, n)| {
                        n.parent != ROOT && !t.get(n.parent).is_some_and(|p| p.kind.is_folder())
                    })
                    .map(|(id, _)| *id)
                    .collect();
                if orphans.is_empty() {
                    break;
                }
                for id in orphans {
                    t.nodes.remove(&id);
                }
            }
        }
        // A blocked item never leaves a conflict copy behind half made.
        let keep: BTreeSet<NodeId> = s.server.nodes.keys().copied().collect();
        s.device.nodes.retain(|id, n| {
            keep.contains(id)
                || dev.tree.has(*id)
                || !n.name.contains(" (conflict ")
                || s.listed.contains_key(id)
        });
        // What holds its name on the device this round: the kept-back
        // items and the folders kept for them.
        blocked_nodes.extend(kept_folders);
        blocked_nodes
    }

    /// A folder that holds a kept-back item stays on the side that keeps
    /// the item, whatever the round would do with the folder: an item
    /// that cannot be synced is "left untouched on the side that has
    /// it" (I10), and a folder cannot go while something remains in it.
    /// The folder is listed `holds_listed` (seed 8177: a denied file was
    /// removed from the disk with the folder Hearth had deleted around
    /// it).
    fn keep_folders_of_kept_back(
        &self,
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        kept_back: &[NodeId],
    ) -> Vec<NodeId> {
        let mut kept_folders = Vec::new();
        for id in kept_back {
            // On the device: the folders above it, as they are there.
            let mut at = dev.tree.get(*id).map_or(ROOT, |n| n.parent);
            while at != ROOT {
                let Some(folder) = dev.tree.get(at) else {
                    break;
                };
                // A folder of Hearth's that the round puts at this one's
                // place and name is this folder from now on ("folder and
                // folder: one folder", 3.5): what stays in it stays in
                // that one, and nothing is kept beside it (seed 1240: the
                // device kept its own folder next to Hearth's of the same
                // name, and listed it as held for the item in it).
                let key = name_key(dev.ctx.volume, &folder.name);
                let twin = s
                    .device
                    .nodes
                    .iter()
                    .find(|(other, n)| {
                        **other != at
                            && n.kind.is_folder()
                            && n.parent == folder.parent
                            && name_key(dev.ctx.volume, &n.name) == key
                    })
                    .map(|(other, _)| *other);
                if let (false, Some(twin)) = (s.device.has(at), twin) {
                    for t in [&mut s.device, &mut s.base] {
                        for n in t.nodes.values_mut() {
                            if n.parent == at {
                                n.parent = twin;
                            }
                        }
                    }
                } else if !s.device.has(at) {
                    s.device.nodes.insert(at, folder.clone());
                    kept_folders.push(at);
                    if let Some(p) = dev.tree.path(at)
                        && !s.server.has(at)
                    {
                        listed.insert(ListedAt::Device(p.join("/")), "holds_listed".into());
                    }
                }
                at = folder.parent;
            }
            // On Hearth: likewise.
            let mut at = self.server.get(*id).map_or(ROOT, |n| n.parent);
            while at != ROOT {
                let Some(folder) = self.server.get(at) else {
                    break;
                };
                if !s.server.has(at) {
                    s.server.nodes.insert(at, folder.clone());
                    if let Some(p) = self.server.path(at)
                        && !s.device.has(at)
                    {
                        listed.insert(ListedAt::Hearth(p.join("/")), "holds_listed".into());
                    }
                    // A file the round would create at the folder's name
                    // meets the creation row "file and folder: the
                    // folder keeps the name; the file becomes a conflict
                    // copy" (3.5), on both sides (seed 315).
                    let rivals: Vec<NodeId> = s
                        .server
                        .nodes
                        .iter()
                        .filter(|(o, n)| {
                            **o != at
                                && n.parent == folder.parent
                                && n.name == folder.name
                                && !n.kind.is_folder()
                        })
                        .map(|(o, _)| *o)
                        .collect();
                    for rival in rivals {
                        let Some(n) = s.server.get(rival).cloned() else {
                            continue;
                        };
                        let stamp = Stamp::local(mtime(&n.kind), dev.ctx.utc_offset_secs);
                        // One of the first names is free: the folder
                        // holds fewer entries than there are numbers.
                        let name = (1..=u32::MAX)
                            .map(|i| conflict_name(&n.name, &dev.ctx.device, stamp, i, 250))
                            .find(|c| s.server.child_named(n.parent, c).is_none())
                            .unwrap_or_default();
                        for t in [&mut s.server, &mut s.device, &mut s.base] {
                            if let Some(node) = t.nodes.get_mut(&rival) {
                                node.name.clone_from(&name);
                            }
                        }
                    }
                }
                at = folder.parent;
            }
        }
        kept_folders
    }

    /// An item the device keeps for itself this round (`holders`: what is
    /// kept back, and the folders of departed shares) holds its name on
    /// the device. An item of Hearth's that the round would put at that
    /// name is the clash and waits,
    /// listed (3.8; R10: "If Hearth later has another item that wants
    /// the old name in that folder, that one is the name clash and
    /// waits"); one that is on the device already under another name
    /// keeps that name (R10; R6 says the same of a departed share's
    /// folder). Without this the stand-in put the arriving file on top
    /// of the kept-back one and lost its content (seed 4201).
    fn keep_places_of_holders(
        dev: &Dev,
        s: &mut Settled,
        listed: &mut BTreeMap<ListedAt, String>,
        holders: &BTreeSet<NodeId>,
    ) {
        let volume = dev.ctx.volume;
        // Each pass makes one more item wait or stay; the bound guards
        // against a fault of this stand-in.
        for _ in 0..=s.device.nodes.len() {
            let held: Vec<(NodeId, NodeId, String)> = holders
                .iter()
                .filter_map(|id| s.device.get(*id).map(|n| (*id, n)))
                .map(|(id, n)| (id, n.parent, name_key(volume, &n.name)))
                .collect();
            let clash = s.device.nodes.iter().find_map(|(id, n)| {
                (!holders.contains(id)
                    && held.iter().any(|(_, parent, key)| {
                        *parent == n.parent && *key == name_key(volume, &n.name)
                    }))
                .then_some(*id)
            });
            let Some(id) = clash else { return };
            let hearth = s.server.path(id).map(|p| p.join("/"));
            let Some(here) = dev.tree.get(id).cloned() else {
                // Not here yet: it stays on Hearth, with all it holds.
                for gone in s.device.subtree(id) {
                    s.device.nodes.remove(&gone);
                    s.base.nodes.remove(&gone);
                }
                if let Some(h) = hearth {
                    listed.insert(ListedAt::Hearth(h), "name_clash".into());
                }
                continue;
            };
            // Here already, elsewhere: it keeps the name it has here.
            if let Some(n) = s.device.nodes.get_mut(&id) {
                n.parent = here.parent;
                n.name.clone_from(&here.name);
            }
            let agreed = s
                .server
                .get(id)
                .zip(s.device.get(id))
                .filter(|(on_hearth, on_disk)| on_hearth.kind.same_content(&on_disk.kind))
                .map(|(on_hearth, _)| on_hearth.kind.clone());
            match (agreed, dev.base.get(id)) {
                (Some(kind), _) => s.base.insert(id, here.parent, &nfc(&here.name), kind),
                (None, Some(old)) => {
                    s.base.nodes.insert(id, old.clone());
                }
                (None, None) => {
                    s.base.nodes.remove(&id);
                }
            }
            if let (Some(h), Some(d)) = (hearth, s.device.path(id)) {
                listed.insert(ListedAt::Device(d.join("/")), format!("other_name:{h}"));
                listed.insert(ListedAt::Hearth(h), "name_clash".into());
            }
        }
    }

    /// The guard of 3.11 and 3.17 R1: files deleted or overwritten by
    /// the other side's content, per side and mount, against the mount's
    /// files in the synced tree; a content still visible elsewhere on that
    /// side (a conflict copy, a move) does not count.
    fn mass_change(&self, dev: &Dev, s: &Settled) -> bool {
        if self.mutant == Mutant::NoMassGuard || dev.mass_confirmed {
            return false;
        }
        let mut changed: BTreeMap<(bool, String), usize> = BTreeMap::new();
        let mut count = |before: PathTree, after: PathTree, on_hearth: bool| {
            for (p, k) in &before.entries {
                if let Some(h) = k.hash()
                    && after.hash_at(p) != Some(h)
                    && !after.holds(h)
                {
                    let m = self.mount_at(&nfc(p)).map_or_default(|m| m.path.clone());
                    *changed.entry((on_hearth, m)).or_insert(0) += 1;
                }
            }
        };
        count(self.server.to_paths(), s.server.to_paths(), true);
        count(dev.tree.to_paths(), s.device.to_paths(), false);
        let synced = dev.base.to_paths();
        changed.iter().any(|((_, m), n)| {
            let total = synced
                .entries
                .iter()
                .filter(|(p, k)| !k.is_folder() && is_within(p, m))
                .count()
                .max(1);
            *n > 50 && n * 4 > total
        })
    }

    fn condition(&self, c: Condition) -> Option<Condition> {
        if self.mutant == Mutant::BlindWrites {
            None
        } else {
            Some(c)
        }
    }

    /// Sends the server's side of the outcome: the contents first, then
    /// one write per change, each changing Hearth at its own step and
    /// each sent only when Hearth can take it: a move or a create waits
    /// until its folder is there and its name is free (seed 562: a folder
    /// was moved onto the name of a file that was itself about to step
    /// aside), and a folder goes in one request only when nothing below
    /// it changed on Hearth since the base, else child by child (3.5:
    /// "sent to Hearth as one request for the folder only when every
    /// node below it is unchanged on Hearth since the base"; seed 563).
    /// Returns the uploads made.
    // Plan the writes, send the contents, then send each write when
    // Hearth can take it: one sequence over one list.
    #[allow(clippy::too_many_lines)]
    fn push_to_server(&mut self, name: &str, s: &Settled) -> Vec<(String, Hash)> {
        let old = self.server.clone();
        let base = self.devs.get(name).map_or_default(|d| d.base.clone());
        let one_request_always = self.mutant == Mutant::DeletesFolderOverIgnored;
        // A deleted folder that goes in one request: everything below it
        // is as the device's synced tree has it, and goes too.
        let goes_whole = |folder: NodeId| {
            one_request_always
                || old
                    .subtree(folder)
                    .iter()
                    .filter(|id| **id != folder)
                    .all(|id| {
                        !s.server.has(*id)
                            && old.get(*id).zip(base.get(*id)).is_some_and(|(o, b)| {
                                o.parent == b.parent
                                    && o.name == b.name
                                    && o.kind.same_content(&b.kind)
                            })
                    })
        };
        // Whether a deleted node goes with a folder above it.
        let goes_with_folder = |id: NodeId| {
            let mut at = old.get(id).map_or(ROOT, |n| n.parent);
            while at != ROOT {
                if !s.server.has(at) && goes_whole(at) {
                    return true;
                }
                at = old.get(at).map_or(ROOT, |n| n.parent);
            }
            false
        };
        let depth = |tree: &IdTree, id: NodeId| tree.path(id).map_or(0, |p| p.len());
        let ids: BTreeSet<NodeId> = old
            .nodes
            .keys()
            .chain(s.server.nodes.keys())
            .copied()
            .collect();
        let mut sends: Vec<(String, Hash)> = Vec::new();
        // (phase, order within the phase, what it changes on Hearth):
        // deletes deepest first, then moves, then creates parents first,
        // then new contents. Stable, so one scenario gives one order.
        let mut pending: Vec<(u8, usize, Change)> = Vec::new();
        for id in ids {
            let new_path = s.server.path(id).map_or_default(|p| p.join("/"));
            match (old.get(id), s.server.get(id)) {
                (None, Some(n)) => {
                    if let Some(h) = n.kind.hash() {
                        sends.push((new_path, h.clone()));
                    }
                    pending.push((2, depth(&s.server, id), Change::Insert(id, n.clone())));
                }
                (Some(_), None) => {
                    if !goes_with_folder(id) {
                        pending.push((0, usize::MAX - depth(&old, id), Change::Remove(id)));
                    }
                }
                (Some(o), Some(n)) => {
                    if o.parent != n.parent || o.name != n.name {
                        pending.push((1, 0, Change::Place(id, n.parent, n.name.clone())));
                    }
                    if !o.kind.same_content(&n.kind)
                        && let Some(nh) = n.kind.hash()
                    {
                        sends.push((new_path, nh.clone()));
                        pending.push((3, 0, Change::Content(id, n.kind.clone())));
                    }
                }
                (None, None) => {}
            }
        }
        pending.sort_by_key(|(phase, order, _)| (*phase, *order));
        for (path, hash) in &sends {
            self.request(
                name,
                RequestKind::Upload {
                    path: path.clone(),
                    hash: hash.clone(),
                },
                Outcome::Done,
            );
        }
        let lose = self.devs.get(name).is_some_and(|d| d.lose_next_answer);
        let mut left = pending.len();
        let outcome = |left: usize| {
            if lose && left == 1 {
                Outcome::AnswerLost
            } else {
                Outcome::Done
            }
        };
        while !pending.is_empty() {
            let next = pending
                .iter()
                .position(|(_, _, change)| self.can_take(change, &s.server, goes_whole));
            let Some(next) = next else { break };
            let (_, _, change) = pending.remove(next);
            if let Some(kind) = self.write_request(&change) {
                let before = self.server.to_paths();
                change.apply(&mut self.server);
                self.keep_displaced(&before);
                self.request(name, kind, outcome(left));
            }
            left -= 1;
        }
        // What is left waits for each other (two items that swap their
        // names): a real engine goes through a temporary place; this
        // stand-in makes them so at once and records each request.
        let kinds: Vec<RequestKind> = pending
            .iter()
            .filter_map(|(_, _, change)| self.write_request(change))
            .collect();
        if !pending.is_empty() {
            let before = self.server.to_paths();
            for (_, _, change) in &pending {
                change.apply(&mut self.server);
            }
            self.keep_displaced(&before);
        }
        for kind in kinds {
            self.request(name, kind, outcome(left));
            left = left.saturating_sub(1);
        }
        // Whatever the writes did not reach (none, normally) is made so.
        if self.server != s.server {
            let before = self.server.to_paths();
            self.server = s.server.clone();
            self.keep_displaced(&before);
        }
        if let Some(d) = self.devs.get_mut(name) {
            d.lose_next_answer = false;
            d.remote_view = self.server.to_paths();
        }
        sends
    }

    /// Whether Hearth, as it is now, can take `change`: the folder it
    /// goes into is there and the name it takes is free; a folder that
    /// is deleted holds only what goes with it (`goes_whole`) or nothing
    /// any more. `target` is the tree the round is making.
    fn can_take(
        &self,
        change: &Change,
        target: &IdTree,
        goes_whole: impl Fn(NodeId) -> bool,
    ) -> bool {
        let here = &self.server;
        let room = |id: NodeId, parent: NodeId, name: &str| {
            here.has(parent)
                && here
                    .child_named(parent, name)
                    .is_none_or(|other| other == id)
        };
        match change {
            Change::Insert(id, n) => room(*id, n.parent, &n.name),
            Change::Place(id, parent, name) => {
                here.has(*id) && room(*id, *parent, name) && !here.subtree(*id).contains(parent)
            }
            Change::Content(id, _) => here.has(*id),
            Change::Remove(id) => {
                let below: Vec<NodeId> = here
                    .subtree(*id)
                    .into_iter()
                    .filter(|other| other != id)
                    .collect();
                below.is_empty()
                    || (goes_whole(*id) && below.iter().all(|other| !target.has(*other)))
            }
        }
    }

    /// The request that makes `change` on Hearth as it is now, with the
    /// paths the entries have at this moment (docs/model-needs.md: "the
    /// entry's Hearth path when sent") and the condition its operation
    /// requires (sync-api 8.1). `None` when the entry is not there.
    fn write_request(&self, change: &Change) -> Option<RequestKind> {
        let path_of = |id: NodeId| self.server.path(id).map(|p| p.join("/"));
        let child = |parent: NodeId, name: &str| -> Option<String> {
            let folder = if parent == ROOT {
                String::new()
            } else {
                path_of(parent)?
            };
            Some(hearth_sync_model::tree::join(&folder, name))
        };
        let (op, path, condition, before) = match change {
            Change::Insert(_, n) => {
                let op = if n.kind.is_folder() {
                    WriteOp::Mkdir
                } else {
                    WriteOp::CreateFile
                };
                (op, child(n.parent, &n.name)?, Condition::Absent, None)
            }
            Change::Remove(id) => match self.server.get(*id)?.kind.hash() {
                Some(h) => (
                    WriteOp::DeleteFile,
                    path_of(*id)?,
                    Condition::Version(h.clone()),
                    Some(h.clone()),
                ),
                None => (
                    WriteOp::DeleteFolder,
                    path_of(*id)?,
                    Condition::UnchangedSince,
                    None,
                ),
            },
            Change::Place(id, parent, name) => {
                let held = self.server.get(*id)?.kind.hash().cloned();
                let condition = held.clone().map_or(Condition::Seq, Condition::Version);
                (
                    WriteOp::Move(child(*parent, name)?),
                    path_of(*id)?,
                    condition,
                    held,
                )
            }
            Change::Content(id, _) => {
                let held = self.server.get(*id)?.kind.hash()?.clone();
                (
                    WriteOp::Replace,
                    path_of(*id)?,
                    Condition::Version(held.clone()),
                    Some(held),
                )
            }
        };
        Some(RequestKind::Write(Write {
            op,
            path,
            condition: self.condition(condition),
            before,
        }))
    }

    /// Makes the device's side of the outcome in the order of sync.md
    /// 3.7: first what moves and what goes (each removed file into the
    /// holding area), then the downloads, then every new content put in
    /// place at once. A file whose content is replaced keeps its old
    /// content at its name until that last step, where old and new are
    /// swapped and the old one is held (3.7 step 4: a reader of the path
    /// sees the whole old content or the whole new one, never nothing).
    // The three steps of 3.7 in order, with each mutant's defect at the
    // step it breaks.
    #[allow(clippy::too_many_lines)]
    fn pull_to_device(&mut self, name: &str, dev: &Dev, s: &Settled) {
        // The disk after the first step: the outcome's shape, with the
        // contents the device has now. Files that are new here come later.
        let mut kept = IdTree::new();
        let mut removed: Vec<Hash> = Vec::new();
        let mut replaced: Vec<Hash> = Vec::new();
        for (id, after) in &s.device.nodes {
            match dev.tree.get(*id) {
                Some(now) => {
                    kept.insert(*id, after.parent, &after.name, now.kind.clone());
                    if !now.kind.same_content(&after.kind)
                        && let Some(h) = now.kind.hash()
                    {
                        replaced.push(h.clone());
                    }
                }
                None if after.kind.is_folder() => {
                    kept.insert(*id, after.parent, &after.name, Kind::Folder);
                }
                None => {}
            }
        }
        for (id, now) in &dev.tree.nodes {
            if !s.device.has(*id)
                && let Some(h) = now.kind.hash()
            {
                removed.push(h.clone());
            }
        }
        let holds = self.mutant != Mutant::UnlinkWithoutHolding;
        if kept != dev.tree {
            // The synced tree follows the moves in the same step (a move
            // is committed with its own record, sync.md 3.7 step 6), with
            // the contents still as they were synced: a file moved and
            // then replaced is known as synced at its new place when the
            // replace comes (I2 reads the synced tree there; seed 3083).
            let mut moved_base = IdTree::new();
            for (id, after) in &s.base.nodes {
                match dev.base.get(*id) {
                    Some(old) => {
                        moved_base.insert(*id, after.parent, &after.name, old.kind.clone());
                    }
                    None if after.kind.is_folder() && kept.has(*id) => {
                        moved_base.insert(*id, after.parent, &after.name, Kind::Folder);
                    }
                    None => {}
                }
            }
            if let Some(d) = self.devs.get_mut(name) {
                d.tree = kept;
                d.base = moved_base;
                if holds {
                    d.holding.extend(removed);
                }
            }
            self.engine(name, EngineAction::Disk("moved and held what goes".into()));
        }
        let incoming: Vec<(String, Hash)> = s
            .device
            .nodes
            .iter()
            .filter(|(id, n)| {
                n.kind.hash().is_some()
                    && !dev
                        .tree
                        .get(**id)
                        .is_some_and(|o| o.kind.same_content(&n.kind))
            })
            .filter(|(_, n)| {
                !dev.tree
                    .to_paths()
                    .holds(n.kind.hash().map_or("", String::as_str))
            })
            .filter_map(|(id, n)| {
                s.device
                    .path(*id)
                    .map(|p| (p.join("/"), n.kind.hash().cloned().unwrap_or_default()))
            })
            .collect();
        let redownload_all = self.mutant == Mutant::RedownloadAfterDbLoss && dev.after_db_loss;
        let mut downloads = incoming.clone();
        if redownload_all {
            for (p, k) in s.device.to_paths().entries {
                if let Some(h) = k.hash()
                    && !downloads.iter().any(|(q, _)| *q == p)
                {
                    downloads.push((p, h.clone()));
                }
            }
        }
        let mut corrupt = dev.corrupt_next_download;
        let mut placed_corrupt: Option<(String, Hash)> = None;
        for (path, hash) in &downloads {
            self.request(
                name,
                RequestKind::Download {
                    path: path.clone(),
                    hash: hash.clone(),
                },
                Outcome::Done,
            );
            if corrupt {
                corrupt = false;
                if self.mutant == Mutant::TrustCorruptDownload {
                    placed_corrupt = Some((path.clone(), format!("corrupt:{hash}")));
                } else {
                    // The hash does not match: fetched again (3.6).
                    self.engine(name, EngineAction::Note("hash mismatch".into()));
                    self.request(
                        name,
                        RequestKind::Download {
                            path: path.clone(),
                            hash: hash.clone(),
                        },
                        Outcome::Done,
                    );
                }
            }
        }
        if let Some(d) = self.devs.get_mut(name) {
            d.corrupt_next_download = corrupt;
        }
        if self.mutant == Mutant::PartialVisible
            && let Some((path, hash)) = incoming.first()
        {
            let mut partial = self.devs.get(name).map_or_default(|d| d.tree.clone());
            if let Some(id) = s
                .device
                .at_path(&path.split('/').map(str::to_string).collect::<Vec<_>>())
                && let Some(n) = s.device.get(id)
            {
                partial.insert(
                    id,
                    n.parent,
                    &n.name,
                    Kind::File {
                        hash: format!("partial:{hash}"),
                        mtime: 0,
                    },
                );
                if partial.path(id).is_some()
                    && let Some(d) = self.devs.get_mut(name)
                {
                    d.tree = partial;
                    self.engine(name, EngineAction::Disk("writing".into()));
                }
            }
        }
        let mut finished = s.device.clone();
        if let Some((path, bad)) = placed_corrupt
            && let Some(id) =
                finished.at_path(&path.split('/').map(str::to_string).collect::<Vec<_>>())
            && let Some(n) = finished.nodes.get_mut(&id)
        {
            n.kind = Kind::File {
                hash: bad,
                mtime: 0,
            };
        }
        if self.mutant == Mutant::RestsDuringSwapWindow {
            // The swap first, with the unsynced files it replaced left
            // under their temporary names; a wait; then the copies.
            let copies: Vec<NodeId> = s
                .copies
                .iter()
                .filter(|c| c.reason == CopyReason::BothEdited && finished.has(c.id))
                .map(|c| c.id)
                .collect();
            if !copies.is_empty() {
                let waiting: Vec<Hash> = s
                    .copies
                    .iter()
                    .filter(|c| copies.contains(&c.id))
                    .map(|c| c.hash.clone())
                    .collect();
                let mut swapped = finished.clone();
                for id in &copies {
                    swapped.nodes.remove(id);
                }
                if let Some(d) = self.devs.get_mut(name) {
                    d.tree = swapped;
                    d.temporary.extend(waiting.iter().cloned());
                }
                self.engine(name, EngineAction::Disk("swapped".into()));
                self.request(name, RequestKind::Wait, Outcome::Done);
                if let Some(d) = self.devs.get_mut(name) {
                    for h in &waiting {
                        d.temporary.remove(h);
                    }
                }
            }
        }
        if let Some(d) = self.devs.get_mut(name) {
            let changes = d.tree != finished;
            d.tree = finished;
            if self.mutant == Mutant::LeavesUnsyncedInTemp {
                d.temporary.extend(replaced);
            } else if holds {
                d.holding.extend(replaced);
            }
            if !changes {
                return;
            }
        }
        self.engine(name, EngineAction::Disk("put in place".into()));
    }
}

/// Gives the nodes `ids` of `tree` new ids from `next`, keeping the tree's
/// shape. Returns old id to new id.
fn renumber(
    tree: &mut IdTree,
    ids: &BTreeSet<NodeId>,
    next: &mut NodeId,
) -> BTreeMap<NodeId, NodeId> {
    let mut new_ids = BTreeMap::new();
    for id in ids {
        if tree.nodes.contains_key(id) {
            new_ids.insert(*id, *next);
            *next += 1;
        }
    }
    tree.renumber(&new_ids);
    new_ids
}

/// The listings of one item the merge lists (docs/model-needs.md): the
/// reason on the side where the obstacle is, and, when the item is on
/// both sides under two paths, a pointer on the other side.
fn list_item(
    listed: &mut BTreeMap<ListedAt, String>,
    why: &Listing,
    device: Option<String>,
    hearth: Option<String>,
) {
    let code = why.code();
    match why {
        // One of the engine's own names on Hearth: outside sync, and
        // listed there (R21 part 1). The device has nothing of it.
        Listing::EngineName => {
            if let Some(h) = hearth {
                listed.insert(ListedAt::Hearth(h), code);
            }
        }
        // The device cannot hold Hearth's name: Hearth's item is listed;
        // the device's copy under its old name points at it (R10).
        Listing::DeviceRefused(_) => {
            if let Some(h) = hearth {
                if let Some(d) = device {
                    listed.insert(ListedAt::Device(d), format!("other_name:{h}"));
                }
                listed.insert(ListedAt::Hearth(h), code);
            }
        }
        // The device's item cannot go to Hearth as it is here: it is
        // listed; Hearth's copy at its old place points at it.
        // The device's item cannot go to Hearth as it is here: it is
        // listed; Hearth's copy at its old place points at it. Likewise
        // a second local spelling, which stays on the device (R4): where
        // Hearth has the item under the name it had before, that copy
        // points at it.
        Listing::HearthRefused(_) | Listing::ReadOnlyMove | Listing::SecondSpelling => {
            if let Some(d) = device {
                if let Some(h) = hearth {
                    listed.insert(ListedAt::Hearth(h), format!("other_name:{d}"));
                }
                listed.insert(ListedAt::Device(d), code);
            }
        }
        // An item of Hearth's waits there for its name, and when the
        // device holds it under another name that copy points at it.
        Listing::NameClash => match (device, hearth) {
            (Some(d), None) => {
                listed.insert(ListedAt::Device(d), code);
            }
            (device, Some(h)) => {
                if let Some(d) = device {
                    listed.insert(ListedAt::Device(d), format!("other_name:{h}"));
                }
                listed.insert(ListedAt::Hearth(h), code);
            }
            (None, None) => {}
        },
        Listing::ReadOnlyEdit | Listing::ReadOnlyCreate | Listing::KeptForIgnored => {
            if let Some(d) = device {
                listed.insert(ListedAt::Device(d), code);
            }
        }
    }
}

/// One write's effect on Hearth's tree.
enum Change {
    Insert(NodeId, Node),
    Remove(NodeId),
    Place(NodeId, NodeId, String),
    Content(NodeId, Kind),
}

impl Change {
    fn apply(&self, tree: &mut IdTree) {
        match self {
            Change::Insert(id, n) => {
                tree.nodes.insert(*id, n.clone());
            }
            Change::Remove(id) => {
                for gone in tree.subtree(*id) {
                    tree.nodes.remove(&gone);
                }
            }
            Change::Place(id, parent, name) => {
                if let Some(n) = tree.nodes.get_mut(id) {
                    n.parent = *parent;
                    n.name.clone_from(name);
                }
            }
            Change::Content(id, kind) => {
                if let Some(n) = tree.nodes.get_mut(id) {
                    n.kind = kind.clone();
                }
            }
        }
    }
}

fn mtime(k: &Kind) -> i64 {
    match k {
        Kind::File { mtime, .. } => *mtime,
        Kind::Folder => 0,
    }
}
