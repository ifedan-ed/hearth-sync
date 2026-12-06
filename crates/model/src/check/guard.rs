//! The mass-change guard (sync.md 3.11, 3.17 R1, R1W, R1 (b)) and the
//! approvals of its pauses (the lead's ruling MQ12): what one device's
//! engine deleted or overwrote, per mount and side, since the last
//! confirmation that named it, and which of those losses a confirmation
//! let through. A job of its own, split out of `check` (the third
//! review's note 16); the stand-in counts with the same functions.
//!
//! Invariants:
//! - A count is kept per device, mount and side, the mount known by its
//!   identity (a move of the mount by Hearth neither ends nor restarts
//!   it: the lead's ruling on the eleventh review's finding 1), and only an engine step
//!   of that device adds to it; a settled point, an operator's act, a web
//!   act, a person's act and a fault end none (R1W). A quiet day of the
//!   device's elapsed time ends one (R1 (b)).
//! - A loss is a content that left a path ([`super::disk`]), counted
//!   at the step it left, never netted against equal content elsewhere,
//!   in the mount the file is in then: on the disk by the device's synced
//!   rows, so that a mount Hearth moved holds its files where the device
//!   still has them ([`MountPlaces`]; the lead's ruling on case e2).
//!   A count holds files, each once as an item, by its identity and not
//!   its path (the lead's MR1, [`Items`]): a file replaced, moved, or
//!   replaced under a new entry id and later removed in one window is
//!   one file.
//! - A count is judged at the engine step that adds to it, against the
//!   synced tree its run began with: a step that removes or overwrites
//!   nothing in a mount and side takes no count there past the line.
//! - A confirmation counts only where a `mass_change` pause is shown when
//!   it is given, and approves exactly the plan that was shown: each loss
//!   it lets through is of an item the pause showed, due then, and
//!   unchanged since by anyone but the device's own engine
//!   ([`approved_loss`]); each approved item lets one loss go.
//! - An approval covers the change it was asked about and nothing after
//!   it (the lead's rulings of 2026-12-05): an item's approval ends when
//!   its change is carried out, when the device has heard that its plan
//!   no longer holds that change, or when it has heard of the item's
//!   place or content changed again (a backend act by the entry's version,
//!   also where the content stays); a removal that overtakes an approved
//!   replace, or a replace with a content the pause did not show, is not
//!   covered.
//! - The line of a count is 50 files and a quarter of the mount's files
//!   that are to stay now, with the count's own items that have already
//!   left ([`line_total`]): the device's synced tree at the start of the
//!   engine's present run, without the files its view of Hearth has moved
//!   out of the mount, and without the items whose removal an approval
//!   has let go and that are still pending then ([`pending_removals`]).

use std::collections::{BTreeMap, BTreeSet};

use super::disk::{DiskChange, disk_change, disk_losses, hearth_losses};
use super::{CheckConfig, Guarantee, Violation, violation};
use crate::scenario::{AdminOp, Side};
use crate::trace::{Crossing, Event, ListedAt, Shared, Snapshot, Trace};
use crate::tree::{EntryId, Hash, Kind, PathTree, is_within, nfc_path, parent_path};

/// The files deleted or overwritten, by side (`device`, `hearth`) and
/// mount: the unit R1 counts in. Each file once, as the item it is
/// ([`Items`]): a file replaced and later removed, or moved and later
/// removed, is one file of the count, not two (the lead, 2026-12-02,
/// MR1: "count each file once"; "count by item, its identity, not its
/// path"; E31 the same).
type Counted = BTreeMap<(&'static str, String), BTreeSet<ItemNo>>;

/// The number [`Items`] gives one file for as long as it can follow it.
pub type ItemNo = u64;

/// Which file is which, for the guard's count (the lead's MR1: "count by
/// item, its identity, not its path"). One per device; the checker and
/// the stand-in each keep their own, fed the same steps.
///
/// Invariants:
/// - A number stands for one file from the loss that first named it for
///   as long as the file can be followed; a number is never given twice.
/// - On Hearth a file is its entry (R50): it keeps its number through
///   every move, and through a replace that puts a new entry id at the
///   very path the old entry left in the same step (sync-api 6.2: a file
///   found to be a folder and back, a replace by delete and create).
/// - A disk has no ids: a file there is followed by its path, through
///   the moves a step's shape shows ([`disk_change`]), and keeps its
///   number while a file stands at its path (an overwrite in place); one
///   that leaves the disk otherwise is followed no further, and a new
///   file at its old path later is another item.
/// - Only files already named by a loss are followed, so a run with no
///   deletes costs nothing here.
/// - A file that left and comes back at the same place with the same
///   content (restored, put back) is the file it was: it takes its old
///   number again (the lead's ruling of 2026-12-05: "counts are of files,
///   each file once (a file removed, restored and removed again is not
///   counted twice)").
#[derive(Debug, Clone, Default)]
pub struct Items {
    /// The next step of the trace to follow.
    next_step: usize,
    /// The next number to give.
    next_no: ItemNo,
    /// The disk's files followed, by their path now, as spelled there.
    disk: BTreeMap<String, ItemNo>,
    /// Hearth's files followed, by their entry id now.
    hearth: BTreeMap<EntryId, ItemNo>,
    /// Each item's path when a loss first named it (for a pause that names
    /// its items, the lead's MR2).
    first_paths: BTreeMap<ItemNo, String>,
    /// Each item's content when a loss first named it (R1's line asks
    /// whether the synced tree still holds it there, [`Items::has_left`]).
    first_hashes: BTreeMap<ItemNo, Hash>,
    /// The files followed that left, by side, the place they left and the
    /// content they had: one that comes back there with that content is
    /// the same file.
    gone: BTreeMap<(&'static str, String, Hash), ItemNo>,
}

impl Items {
    /// Nothing followed yet.
    #[must_use]
    pub fn new() -> Self {
        Items::default()
    }

    /// Follows `device`'s disk and Hearth through every step of `trace`
    /// not yet followed, up to (not including) step `upto`.
    pub fn catch_up(&mut self, trace: &Trace, device: &str, upto: usize) {
        while self.next_step < upto.min(trace.steps.len()) {
            let i = self.next_step;
            self.next_step += 1;
            let (before, after) = (trace.before(i), &trace.steps[i].after);
            if let (Some(b), Some(a)) = (before.device(device), after.device(device))
                && !std::sync::Arc::ptr_eq(&b.tree, &a.tree)
            {
                self.follow_disk(&b.tree, &a.tree);
            }
            if !std::sync::Arc::ptr_eq(&before.server.tree, &after.server.tree) {
                self.follow_hearth(&before.server.tree, &after.server.tree);
            }
        }
    }

    /// Follows the disk's files through one change from `before` to
    /// `after`: a move of the file or a folder above it takes it along;
    /// a file still at its path keeps its number; any other is let go.
    pub fn follow_disk(&mut self, before: &PathTree, after: &PathTree) {
        if self.disk.is_empty() {
            return;
        }
        let moved = match disk_change(before, after) {
            DiskChange::Moved { from, to } => Some((from, to)),
            _ => None,
        };
        let followed = std::mem::take(&mut self.disk);
        for (path, no) in followed {
            let now = match &moved {
                Some((from, to)) if is_within(&path, from) => {
                    format!("{to}{}", &path[from.len()..])
                }
                _ => path.clone(),
            };
            if after.get(&now).is_some_and(|k| !k.is_folder()) {
                self.disk.insert(now, no);
            } else if let Some(hash) = before.hash_at(&path) {
                self.gone.insert(("device", path, hash.clone()), no);
            }
        }
    }

    /// Follows Hearth's files through one change from `before` to
    /// `after`, by entry id; an entry gone whose path holds, after, a file
    /// under an id new in this step goes on as that entry.
    pub fn follow_hearth(&mut self, before: &PathTree, after: &PathTree) {
        if self.hearth.is_empty() {
            return;
        }
        let now: BTreeSet<EntryId> = after.ids.values().copied().collect();
        let then: BTreeSet<EntryId> = before.ids.values().copied().collect();
        let followed = std::mem::take(&mut self.hearth);
        for (id, no) in followed {
            if now.contains(&id) {
                self.hearth.insert(id, no);
                continue;
            }
            let replaced_by = before
                .path_of(id)
                .filter(|p| after.get(p).is_some_and(|k| !k.is_folder()))
                .and_then(|p| after.id_at(p))
                .filter(|new| !then.contains(new));
            if let Some(new) = replaced_by {
                self.hearth.insert(new, no);
            } else if let Some(path) = before.path_of(id)
                && let Some(hash) = before.hash_at(path)
            {
                self.gone.insert(("hearth", path.clone(), hash.clone()), no);
            }
        }
    }

    /// The number of the file `loss` took content from, read where it
    /// stood before the step (`hearth_before`, Hearth's tree then): the
    /// number it was followed under, or a new one from now on.
    pub fn item(&mut self, loss: &Loss, hearth_before: &PathTree) -> ItemNo {
        let next = &mut self.next_no;
        let mut fresh = || {
            *next += 1;
            *next
        };
        // (A file back where it left, with the content it had, is the file
        // it was.)
        let back = self
            .gone
            .get(&(loss.side, loss.path.clone(), loss.hash.clone()))
            .copied();
        let mut known = || back.unwrap_or_else(&mut fresh);
        let no = if loss.side == "hearth" {
            match hearth_before.id_at(&loss.path) {
                Some(id) => *self.hearth.entry(id).or_insert_with(&mut known),
                // (An entry without an id: a runner that broke R50. It is
                // a file of its own, followed no further.)
                None => known(),
            }
        } else {
            *self.disk.entry(loss.path.clone()).or_insert_with(known)
        };
        self.first_paths
            .entry(no)
            .or_insert_with(|| loss.path.clone());
        self.first_hashes
            .entry(no)
            .or_insert_with(|| loss.hash.clone());
        no
    }

    /// The path item `no` had when a loss first named it.
    #[must_use]
    pub fn path_of(&self, no: ItemNo) -> Option<&str> {
        self.first_paths.get(&no).map(String::as_str)
    }

    /// Whether item `no`, known here, has left the synced tree `synced`:
    /// no file is followed under its number on the disk or on Hearth any
    /// more (removed, or gone where it can be followed no further), and
    /// `synced` no longer holds, at the place where a loss first named it,
    /// the content it had then (a removal carried out in this run, whose
    /// row the tree still holds, is still a file of the tree). A new file
    /// at its old name, with another content, is another item and does not
    /// bring it back (the eleventh review's finding 5). A number this
    /// record never gave (a plan's, not yet carried out) has not left.
    #[must_use]
    pub fn has_left(&self, no: ItemNo, synced: &PathTree) -> bool {
        let (Some(path), Some(hash)) = (self.first_paths.get(&no), self.first_hashes.get(&no))
        else {
            return false;
        };
        !self.disk.values().any(|n| *n == no)
            && !self.hearth.values().any(|n| *n == no)
            && synced.hash_at(&nfc_path(path)) != Some(hash)
    }
}

/// One file the guard counts (sync.md 3.11, R1): a content that left a
/// path at an engine step, on one side of one mount. The lead's ruling
/// MQ12 names an approved item by its entry, its content hash and its
/// place, so the guard keeps what was lost and where, not only how many.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    /// `device` (the disk) or `hearth`.
    pub side: &'static str,
    /// The mount the file is in when the change is carried out (the
    /// lead's ruling on case e2), by its identity (`MountView::id`: a
    /// count follows its mount wherever Hearth moves it), by Hearth's
    /// mounts before the step: on Hearth by the entry's path, on the disk
    /// by the device's synced rows ([`MountPlaces`]).
    pub mount: String,
    /// The path that held the content before the step: as spelled on
    /// the disk for the device's side, the entry's path for Hearth's.
    pub path: String,
    /// The content that left it.
    pub hash: Hash,
}

impl Loss {
    /// The side and mount it counts in.
    #[must_use]
    pub fn key(&self) -> (&'static str, String) {
        (self.side, self.mount.clone())
    }
}

/// Adds the file of each loss, with its item number, to `counted`,
/// once per item.
fn add_losses<'a>(counted: &mut Counted, losses: impl IntoIterator<Item = &'a (Loss, ItemNo)>) {
    for (loss, item) in losses {
        counted.entry(loss.key()).or_default().insert(*item);
    }
}

/// Adds every file of `more` to `counted`.
fn add_counts(counted: &mut Counted, more: &Counted) {
    for (key, files) in more {
        counted
            .entry(key.clone())
            .or_default()
            .extend(files.iter().copied());
    }
}

/// What an approval reads of one moment (the lead's ruling MQ12):
/// Hearth's tree with its entry ids, a device's disk and its synced
/// tree, and the device's listings (which say what has left sync for it).
#[derive(Debug, Clone, Copy)]
pub struct Sides<'a> {
    /// Hearth's tree, with its entry ids (R50).
    pub hearth: &'a PathTree,
    /// The device's disk, by path as spelled there.
    pub disk: &'a PathTree,
    /// The device's synced tree, by Hearth path, with ids.
    pub synced: &'a PathTree,
    /// The device's listings.
    pub listed: &'a BTreeMap<ListedAt, String>,
}

impl<'a> Sides<'a> {
    /// The trees and listings of `device` in `s`, where the device is in
    /// it.
    #[must_use]
    pub fn of(s: &'a Snapshot, device: &str) -> Option<Self> {
        s.device(device).map(|d| Sides {
            hearth: &s.server.tree,
            disk: &d.tree,
            synced: &d.synced,
            listed: &d.listed,
        })
    }

    /// Whether Hearth's `path` has left sync for this device
    /// ([`left_sync`]).
    #[must_use]
    pub fn left_sync(&self, path: &str) -> bool {
        left_sync(self.hearth, self.listed, path)
    }
}

/// Whether Hearth's `path` (in `hearth`) has left sync for a device whose
/// listings are `listed`: a name on it is outside sync (R21 part 2; seed
/// 11710), or it lies in a mount whose folder the device's person removed,
/// listed `mount_root_missing` as its root. Such a mount is not synced on
/// that device, and what Hearth moves into it leaves the device by the
/// ordinary rows (the lead's ruling of 2026-12-03 on seeds 9157, 9276 and
/// 14315): a removal of the plan, as for an entry Hearth no longer has
/// (seed 65625 of the spans on fa74156: sixty files another device moved
/// into such a mount were paused for, and after the confirmation counted
/// afresh, pause after pause).
#[must_use]
fn left_sync(hearth: &PathTree, listed: &BTreeMap<ListedAt, String>, path: &str) -> bool {
    super::ignored_path(hearth, path)
        || listed.iter().any(|(at, code)| {
            matches!(at, ListedAt::Hearth(root)
                if code == "mount_root_missing" && is_within(path, &nfc_path(root)))
        })
}

/// What an approval follows from step to step (the lead's ruling MQ12):
/// what changed since the confirmation other than by the device's own
/// engine ("an approved item whose content or place Hearth or a person
/// changed since"): the entries and paths of Hearth that another device,
/// the web or the operator wrote, from the moment the device heard of
/// the write (a changes or tree answer it received after it: the lead's
/// ruling of 2026-12-05 on MQ12, seed 20619), and the disk's paths (in NFC) that the
/// device's person changed; and the moves on the disk that place an item
/// where the pause showed it: the engine's own since the confirmation,
/// and the person's in the whole run. The engine's own steps are the
/// approved plan at work and change nothing the approval holds (a move
/// it sends up for its person, then the deletes the plan holds).
#[derive(Debug, Clone)]
pub struct ApprovalWatch {
    /// The device whose approval this is.
    device: String,
    /// The step of the confirmation.
    at: usize,
    /// The next step to note.
    next: usize,
    /// Hearth's entries written since by others, before or after the
    /// write.
    entries: BTreeSet<EntryId>,
    /// Hearth's paths written since by others, before or after the write.
    hearth_paths: BTreeSet<String>,
    /// Hearth's writes by others that the device has not heard of yet:
    /// (entries, paths) of each, until its next changes or tree answer
    /// (the lead's ruling of 2026-12-05 on MQ12: "changed" binds a device
    /// from the moment it has heard of the change).
    unheard: (BTreeSet<EntryId>, BTreeSet<String>),
    /// The disk's paths the person changed since, in NFC.
    disk_paths: BTreeSet<String>,
    /// The engine's own moves on the disk since, in order.
    moves: Vec<(String, String)>,
    /// The person's moves on the disk in the run, in order (a step of the
    /// person's whose one change is a move, read from the disk: a volume
    /// may resolve the act's spelling to another name).
    renames: Vec<(String, String)>,
    /// The device's views of Hearth (its remote tree) after each of its
    /// engine's steps since the confirmation, each with that step, one per
    /// change of the view: what it had heard when (the lead's ruling of
    /// 2026-12-05 on an approval's end: "when the device's plan no longer
    /// holds that change of that item (e.g. the other side restored the
    /// file)").
    views: Vec<(usize, Shared)>,
}

impl ApprovalWatch {
    /// The watch of `device`'s confirmation at step `at`; nothing noted
    /// yet.
    #[must_use]
    pub fn new(device: &str, at: usize) -> Self {
        ApprovalWatch {
            device: device.to_string(),
            at,
            next: 0,
            entries: BTreeSet::new(),
            hearth_paths: BTreeSet::new(),
            unheard: (BTreeSet::new(), BTreeSet::new()),
            disk_paths: BTreeSet::new(),
            moves: Vec::new(),
            renames: Vec::new(),
            views: Vec::new(),
        }
    }

    /// The engine's own moves on the disk since the confirmation, as
    /// noted so far.
    #[must_use]
    pub fn moves(&self) -> &[(String, String)] {
        &self.moves
    }

    /// Notes every step of `trace` not yet noted, up to (not including)
    /// step `upto`.
    pub fn catch_up(&mut self, trace: &Trace, upto: usize) {
        while self.next < upto.min(trace.steps.len()) {
            let i = self.next;
            self.next += 1;
            let (before, step) = (trace.before(i), &trace.steps[i]);
            let disk = (before.device(&self.device), step.after.device(&self.device));
            let own_engine =
                matches!(&step.event, Event::Engine { device, .. } if *device == self.device);
            let persons = match &step.event {
                Event::Person {
                    side: Side::Device(d),
                    ..
                }
                | Event::Remove { device: d, .. } => *d == self.device,
                _ => false,
            };
            if persons {
                self.renames
                    .extend(disk_move_at(before, &step.after, &self.device));
            }
            if i < self.at {
                continue;
            }
            if own_engine {
                self.moves
                    .extend(disk_move_at(before, &step.after, &self.device));
                if let Some(d) = step.after.device(&self.device)
                    && self
                        .views
                        .last()
                        .is_none_or(|(_, v)| !std::sync::Arc::ptr_eq(v, &d.remote_view))
                {
                    self.views.push((i, std::sync::Arc::clone(&d.remote_view)));
                }
                // A changes or tree answer brings the device the news of
                // what others wrote: from here on it binds the approval.
                if matches!(
                    &step.event,
                    Event::Engine {
                        action: crate::trace::EngineAction::Request(crate::trace::Request {
                            kind: crate::trace::RequestKind::Changes
                                | crate::trace::RequestKind::Tree
                                | crate::trace::RequestKind::MountRead { .. },
                            outcome: crate::trace::Outcome::Done,
                        }),
                        ..
                    }
                ) {
                    let (entries, paths) = std::mem::take(&mut self.unheard);
                    self.entries.extend(entries);
                    self.hearth_paths.extend(paths);
                }
                // An answer about one entry tells the device of that
                // entry: a refusal of its own write for the entry's state
                // (404, 409, 412: the engine takes in the entry the
                // refusal carries) and its own download of it (the
                // content it brings). From there another's change of that
                // entry binds the approval (the ninth review's note 17).
                if let Event::Engine {
                    action: crate::trace::EngineAction::Request(request),
                    ..
                } = &step.event
                {
                    self.heard_through(request);
                }
            } else {
                if !std::sync::Arc::ptr_eq(&before.server.tree, &step.after.server.tree) {
                    for (path, ids) in tree_changes(&before.server.tree, &step.after.server.tree) {
                        self.unheard.1.insert(path);
                        self.unheard.0.extend(ids);
                    }
                }
                // A backend act is a new version of the entry it names,
                // also where it leaves the same content: Hearth reports no
                // hash for it, and the device judges by the version (the
                // lead's ruling of 2026-12-05 on a backend act).
                if let Event::Admin(
                    AdminOp::BackendEdit { path, .. }
                    | AdminOp::BackendRetype { path, .. }
                    | AdminOp::BackendDelete { path },
                ) = &step.event
                {
                    let path = nfc_path(path);
                    self.unheard.0.extend(before.server.tree.id_at(&path));
                    self.unheard.1.insert(path);
                }
            }
            if persons && let (Some(b), Some(a)) = disk {
                for (path, _) in tree_changes(&b.tree, &a.tree) {
                    self.disk_paths.insert(nfc_path(&path));
                }
            }
        }
    }
}

impl ApprovalWatch {
    /// Takes in what one request of the device's own told it of one
    /// entry: a write refused 404, 409 or 412, or a download done, makes
    /// another's unheard change of that entry (by its id or its path)
    /// heard.
    fn heard_through(&mut self, request: &crate::trace::Request) {
        use crate::trace::{Outcome, RequestKind};
        let (entry, path) = match (&request.kind, &request.outcome) {
            (RequestKind::Write(w), Outcome::Refused(404 | 409 | 412, _)) => (w.entry, &w.path),
            (RequestKind::Download { entry, path, .. }, Outcome::Done) => (*entry, path),
            _ => return,
        };
        let path = nfc_path(path);
        if let Some(id) = entry.filter(|id| self.unheard.0.remove(id)) {
            self.entries.insert(id);
        }
        if self.unheard.1.remove(&path) {
            self.hearth_paths.insert(path);
        }
    }

    /// Whether the device, by a view of Hearth it had before step `upto`,
    /// had heard that its plan no longer holds the change of the disk's
    /// file of synced row `id` (at `row` when the pause was shown) whose
    /// content is `hash`: Hearth again holds that content at the entry or
    /// at the row's place (a restore, an edit back), so nothing is to be
    /// removed or replaced there (a place that has left sync for the
    /// device, by its listings `listed`, keeps nothing: [`left_sync`]). The
    /// item's approval ended then, and a
    /// later change of it is a new one (the lead's ruling of 2026-12-05 on
    /// an approval's end; the review of the engine's fixes, F2).
    #[must_use]
    pub fn heard_kept(
        &self,
        id: EntryId,
        row: Option<&str>,
        hash: &Hash,
        listed: &BTreeMap<ListedAt, String>,
        upto: usize,
    ) -> bool {
        self.views
            .iter()
            .take_while(|(i, _)| *i < upto)
            .any(|(_, v)| {
                // (An entry that has left sync, under a name outside it (R21
                // part 2; seed 11710) or in a mount whose folder the person
                // removed (seed 65625): its content there keeps nothing on
                // the device.)
                let kept_at = |p: &str| v.hash_at(p) == Some(hash) && !left_sync(v, listed, p);
                v.path_of(id).is_some_and(|p| kept_at(p)) || row.is_some_and(kept_at)
            })
    }

    /// Whether a write of another at entry `id` has reached the device
    /// (MQ12, as heard).
    #[must_use]
    pub fn heard_written(&self, id: EntryId) -> bool {
        self.entries.contains(&id)
    }
}

/// The paths at which `before` and `after` differ (by kind and content,
/// or by entry id where they carry ids), each with the entry ids there
/// before and after.
fn tree_changes(before: &PathTree, after: &PathTree) -> Vec<(String, Vec<EntryId>)> {
    let differs = |p: &str| {
        before.id_at(p) != after.id_at(p)
            || match (before.get(p), after.get(p)) {
                (Some(a), Some(b)) => !a.same_content(b),
                (a, b) => a.is_some() != b.is_some(),
            }
    };
    before
        .entries
        .keys()
        .chain(
            after
                .entries
                .keys()
                .filter(|p| !before.entries.contains_key(*p)),
        )
        .filter(|p| differs(p))
        .map(|p| {
            let ids = before.id_at(p).into_iter().chain(after.id_at(p)).collect();
            (p.clone(), ids)
        })
        .collect()
}

/// The lead's ruling MQ12: whether `loss`, made at a step that began on
/// `now`, is an item of the plan the person approved, where the snapshot
/// before the confirmation showed `shown`. "A confirmation approves
/// exactly the plan that was shown: those items, with the contents they
/// had then"; an item stays approved while its entry, its content hash
/// and its place are as the pause showed them, and nobody but the
/// device's own engine, at work on the plan, changed them since.
///
/// - A loss on the disk is approved when the disk held that content
///   where the pause showed it (the path followed back through the
///   engine's own moves since: a folder it moved as Hearth's rename
///   asked, then its files overwritten; seed 239), the item stands for
///   the same synced row then and now, no write by another device, the
///   web or the operator touched that row's entry since, and the loss was
///   due when the pause was shown: Hearth then no longer had the row's
///   entry, held another content in it, or had it under a name outside
///   sync (R21 part 2: it has left sync; seed 11710) (an item with no row:
///   Hearth then held no file of that content at its path).
/// - A loss on Hearth is approved when the entry held that content when
///   the pause was shown, no such write touched the entry since, the
///   person changed nothing on the disk at the entry's synced row, nor at
///   a folder above it, and the loss was due when the pause was shown:
///   the disk then no longer had the row's content at the row (an entry
///   with no row: the disk then held no file of that content at its
///   path).
///
/// "Due" is what makes the item part of the plan that was shown: an item
/// the pause did not show, untouched by anyone, is no part of the plan,
/// and removing it counts afresh (the third review's finding 7: sixty
/// files of a folder nobody touched, removed under an approval for
/// another folder's deletes, passed).
///
/// A synced row is found through the person's moves (a file its person
/// moved before the pause keeps its row at the old path until the engine
/// records the move; seed 963). An item with no synced row (a file under
/// an ignored name that its folder takes along; seed 3183) has no entry
/// on the other side to stand for it: its place there is its path, and
/// it stays approved while nobody else wrote at that path or a folder
/// above it.
///
/// `watch` holds what changed since and the person's moves; `moves` are
/// the engine's own moves since the confirmation (the watch's, and for a
/// plan not yet made, those it makes before the loss).
///
/// An approval covers the change it was asked about, and only that (the
/// lead's rulings of 2026-12-05): `outcome` is what the loss's place holds
/// after it (on the disk the loss's path, on Hearth the entry), and a
/// loss of an item the pause showed to be replaced is approved only where
/// that place then holds the content the pause showed. A removal that
/// overtakes an approved replace is not covered ("overtaking"), nor is a
/// replace with a later content (the review of the engine's fixes, F3:
/// sixty files replaced again behind Hearth's back, then carried out with
/// the second content). And the approval of a disk's item ends where the
/// device heard that its plan no longer holds the change
/// ([`ApprovalWatch::heard_kept`]: the web put the files back; F2).
///
/// Anything else is outside the approved set, or an approved item that
/// changed since, and counts afresh. A write that touches neither side
/// of an item (another device's upload of a new file, say) leaves it
/// approved. The caller sees to it that each item lets one loss through.
#[must_use]
pub fn approved_loss(
    shown: Sides<'_>,
    now: Sides<'_>,
    watch: &ApprovalWatch,
    moves: &[(String, String)],
    loss: &Loss,
    outcome: Option<&Hash>,
) -> bool {
    let untouched_up = |paths: &BTreeSet<String>, path: &str| {
        let mut p = path;
        while !p.is_empty() {
            if paths.contains(p) {
                return false;
            }
            p = parent_path(p);
        }
        true
    };
    if loss.side == "device" {
        let then = path_before_moves(&loss.path, moves);
        if shown.disk.hash_at(&then) != Some(&loss.hash) {
            return false;
        }
        let id_then = synced_row(shown.synced, &then, &watch.renames);
        let id_now = synced_row(now.synced, &loss.path, &watch.renames)
            .or_else(|| synced_row(now.synced, &then, &watch.renames));
        if id_then != id_now {
            return false;
        }
        match id_now {
            Some(id) => {
                // Due also where Hearth then had the entry under a name
                // outside sync: it has left sync, and the device's copy
                // goes (R21 part 2; seed 11710: the web renamed a folder
                // of sixty files to `.DS_Store`, and the confirmed plan
                // never counted as the one shown).
                let at_then = shown.hearth.path_of(id);
                let hearth_then = at_then.and_then(|p| shown.hearth.hash_at(p));
                let left_sync = at_then.is_some_and(|p| shown.left_sync(p));
                // The change shown: a replace by the content Hearth held
                // then, or a removal (gone, or gone out of sync).
                let as_shown = match hearth_then.filter(|_| !left_sync) {
                    Some(replace) => outcome == Some(replace),
                    None => true,
                };
                let row = shown.synced.path_of(id).map(String::as_str);
                (hearth_then != Some(&loss.hash) || left_sync)
                    && as_shown
                    && !watch.entries.contains(&id)
                    && !watch.heard_kept(id, row, &loss.hash, shown.listed, usize::MAX)
            }
            None => {
                shown.hearth.hash_at(&nfc_path(&then)) != Some(&loss.hash)
                    && untouched_up(&watch.hearth_paths, &nfc_path(&then))
                    && untouched_up(&watch.hearth_paths, &nfc_path(&loss.path))
            }
        }
    } else {
        let Some(id) = now.hearth.id_at(&loss.path) else {
            return false;
        };
        let held_then = shown
            .hearth
            .path_of(id)
            .and_then(|p| shown.hearth.hash_at(p));
        if watch.entries.contains(&id) || held_then != Some(&loss.hash) {
            return false;
        }
        let due = match shown.synced.path_of(id) {
            Some(row) => shown.disk.hash_at(row) != shown.synced.hash_at(row),
            None => shown.disk.hash_at(&nfc_path(&loss.path)) != Some(&loss.hash),
        };
        // The change shown: an upload of the disk's content then, or a
        // removal; an upload overtaken by a removal is not covered.
        let shown_upload = shown
            .synced
            .path_of(id)
            .and_then(|row| shown.disk.hash_at(row));
        let as_shown = shown_upload.is_none_or(|upload| outcome == Some(upload));
        due && as_shown
            && match now.synced.path_of(id).or_else(|| shown.synced.path_of(id)) {
                Some(row) => untouched_up(&watch.disk_paths, row),
                None => untouched_up(&watch.disk_paths, &nfc_path(&loss.path)),
            }
    }
}

/// The entry id of the synced row the disk's `path` stands for: the row
/// at that path, or else at the first path it had before the person's
/// moves `renames`, undone last first.
fn synced_row(synced: &PathTree, path: &str, renames: &[(String, String)]) -> Option<EntryId> {
    let at = |p: &str| synced.id_at(&nfc_path(p));
    let mut p = path.to_string();
    if let Some(id) = at(&p) {
        return Some(id);
    }
    for (from, to) in renames.iter().rev() {
        let back = path_before_moves(&p, std::slice::from_ref(&(from.clone(), to.clone())));
        if back != p {
            p = back;
            if let Some(id) = at(&p) {
                return Some(id);
            }
        }
    }
    None
}

/// `path` on the disk as it was before the engine's own moves `moves`
/// (each `(from, to)`, in the order made), undone last first: a path at
/// or below a move's `to` goes back below its `from`.
#[must_use]
pub fn path_before_moves(path: &str, moves: &[(String, String)]) -> String {
    let mut p = path.to_string();
    for (from, to) in moves.iter().rev() {
        if p == *to {
            p.clone_from(from);
        } else if let Some(rest) = p.strip_prefix(&format!("{to}/")) {
            p = format!("{from}/{rest}");
        }
    }
    p
}

/// The move a step made on the disk of `device`, if its one visible
/// change is a move ([`disk_change`]): `(from, to)`.
#[must_use]
pub fn disk_move_at(before: &Snapshot, after: &Snapshot, device: &str) -> Option<(String, String)> {
    let (b, a) = (before.device(device)?, after.device(device)?);
    match disk_change(&b.tree, &a.tree) {
        DiskChange::Moved { from, to } => Some((from, to)),
        _ => None,
    }
}

/// The quiet that ends a mass-change count (Maintainer's option (b) of R1;
/// the lead: "at least 86,400 s with no counted removal or overwrite in
/// that mount and side"), in microseconds of the device's elapsed time.
pub const QUIET_DAY_US: i64 = 86_400 * 1_000_000;

/// The device's elapsed time at snapshot `s`, and whether it is its own
/// (`on_time`) or Hearth's clock standing in for it.
fn elapsed(s: &Snapshot, device: &str) -> (bool, i64) {
    match s.device(device).and_then(|d| d.on_time) {
        Some(t) => (true, t),
        None => (false, s.time),
    }
}

/// The mass-change guard (sync.md 3.11 and 3.17, R1): "a plan that would
/// delete or overwrite more than 50 files and more than a quarter of a
/// mount ... pauses and asks"; "Counted per mount and per side, against
/// the number of files of that mount in the synced tree when the plan is
/// made"; "A replace that keeps both versions under visible names (a
/// conflict copy) does not count." "Seen from outside: between two
/// confirmations, an engine that is not paused never removes or replaces
/// more than that in one mount on one side."
///
/// The window (the lead's ruling R1W): each device counts per mount and
/// side from the run's start, and a confirmation restarts only the counts
/// of the mounts and sides its pause named (the lead, answering the
/// model's question). A quiet day ends a count as well (Maintainer's option
/// (b), "fewer questions"): at least [`QUIET_DAY_US`] of the device's own
/// elapsed time with no counted change in that mount and side, and the
/// next counted change starts from nothing. The elapsed time is the
/// device's `on_time` where the trace gives it (time the machine was off
/// never counts), else Hearth's clock; where the two ends of a gap are
/// read on different clocks the model cannot tell, and keeps counting. A
/// skew of the device's wall clock touches neither, so it never ends a
/// count. Nothing else ends a count: not a settled point, not an
/// operator's act, not a web act, a person's act or a fault. So deletes
/// that reach a device a few at a time, settled in between, add up, and
/// the one that takes a count past both thresholds must come after a
/// pause. A file counts when a content leaves a path and no new path of
/// that side takes it in the same step: a move and a conflict copy (the
/// old content at a new name) do not count, and sixty deletes of one
/// content count sixty (the review's finding 15). Each file counts once
/// in a window, as the item it is ([`Items`]), not by its path: one
/// replaced, or moved, and then removed is one (the lead's MR1,
/// 2026-12-02). The denominator is the
/// mount's files in the device's synced tree at the start of the present
/// run of its engine (the last outside event concerning it, another
/// device's write among them): the plan that crosses is made within that
/// run, and the synced tree only shrinks in it by what the run removes,
/// so this is the largest number the engine may have counted against,
/// and the check never asks more than the plan does.
///
/// A confirmation counts only where the device shows a pause when it is
/// given: one given ahead, where nothing waits, lets nothing through (a
/// runner that confirms more often than a person would cannot so hide an
/// unguarded burst). What it lets through is the plan it approved, item
/// by item (the lead's ruling MQ12, [`approved_loss`]): each removal or
/// overwrite of an item the pause showed, with its entry, content and
/// place unchanged since, is not counted against the new window, however
/// many unrelated writes come between, another device's among them. Every
/// other removal or overwrite while the approval runs counts afresh, and
/// so does an approved item whose content or place changed since: an
/// old approval never lets a later burst through (the review of
/// 2026-11-28, finding 7: sixty Team deletes another device made after
/// the approval of home's deletes). The approval runs until the settled
/// point (the engines are at rest) or the device's next confirmation.
///
/// Which mounts and sides the pause named is what the trace says
/// (`DeviceView::pause_crossings`, the lead's MR2): a confirmation
/// restarts exactly those counts, from the confirmation on, and every
/// other count runs on, with the approved plan's files in it. Where a
/// trace does not give them, they are read from the counts: those that
/// the count before the confirmation and the approved plan together take
/// past both thresholds (the lead, answering the model's question). Both
/// are known only once the plan is done (the approved files go into the
/// counts that run on), so the steps an approval covers are judged when
/// it ends ([`Approval::end`]), each at its own place in the run: the
/// files counted afresh in a mount and side the pause named from the
/// confirmation on, those of any other with the count before it and the
/// approved files.
///
/// And the guard pauses for nothing else: a mass-change pause confirmed
/// with no outside event between the pause and the end of its approval
/// must name at least one mount and side so read (by the model's own
/// counts also where the trace gives its crossings: a runner's items are
/// not taken on trust); a pause not due is a finding, and so is a pause
/// whose crossings name a mount and side whose own count, by the model's
/// numbers, is not past both thresholds (the lead, 2026-12-04: "a pause
/// may name only a (mount, side) whose own count by the model's numbers
/// is over the thresholds at that moment; a confirmation restarts only
/// the counts that were over; a named crossing under the thresholds is a
/// finding, and so is a removal later that only passes because such a
/// count was restarted"). The confirmation restarts, of the crossings
/// the trace gives, those that were over; the others run on. A confirmation where no pause stands is a no-op: it
/// restarts no count (the lead's ruling on R1's window). (Not judged where an outside event came between, another
/// device's write among them: the plan the device paused on may then be
/// gone.)
#[must_use]
pub fn check_mass_change(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut guards: BTreeMap<String, Guard> = trace
        .scenario
        .devices
        .iter()
        .map(|d| (d.name.clone(), Guard::default()))
        .collect();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Engine { device, .. } => {
                let before = trace.before(i);
                // Another device's write changes Hearth: for every other
                // device that is new input, an outside event concerning
                // it. What a paused device was asked about has changed
                // (seed 7728: a device that lost its database sent its
                // files up again, and the confirmed delete had less left
                // to do), so its pause is not judged. An approval runs on
                // through it: the items it approved stay approved while
                // they are unchanged, and what the write changed counts
                // afresh (the lead's ruling MQ12).
                if *before.server.tree != *step.after.server.tree {
                    for (name, g) in &mut guards {
                        if name != device {
                            g.outside_event();
                        }
                    }
                }
                let g = guards.entry(device.clone()).or_default();
                // The engine's process died: an approval it was using may
                // be lost with it. It is, where the device, back, asks
                // again (the lead on the simulator's scenes
                // `races/crash-approved-*`: "Asking again for the same
                // crossing after a lost approval is right ... A count
                // restarts only by a confirmation the device took and
                // used").
                g.note_step(trace, i, device, cfg, &mut out);
                let was_paused = before.device(device).is_some_and(|d| d.paused.is_some());
                if !was_paused
                    && step.after.device(device).and_then(|d| d.paused.as_deref())
                        == Some("mass_change")
                {
                    if std::mem::take(&mut g.died_approved) {
                        g.lose_approval(trace, device, cfg, &mut out);
                    }
                    g.paused_at = Some(i);
                    g.plan_shown = plan_shown(&step.after, device);
                    // The plan it asks about was made now: the counts it
                    // was judged against are those after any quiet day
                    // up to this moment, and they stay while it asks.
                    g.quiet_days_end_all(elapsed(&step.after, device));
                }
                let start = *g.run_start.get_or_insert(i);
                let losses = g.losses_at(trace, i, device);
                g.quiet_days_end(&losses, elapsed(&step.after, device));
                if let Some(approval) = &mut g.approval {
                    approval.count(trace, i, start, device, &losses);
                    continue;
                }
                g.count_unapproved(trace, i, start, device, &losses, cfg, &mut out);
            }
            // A confirmation answers a pause the device shows, and only
            // that: pressed where nothing waits, it lets nothing through
            // (a person cannot answer a question not asked, and a
            // confirmation given ahead would let an unguarded burst pass).
            Event::Confirm { device } => {
                let paused = trace
                    .before(i)
                    .device(device)
                    .and_then(|d| d.paused.as_deref());
                if paused.is_none() {
                    continue;
                }
                let g = guards.entry(device.clone()).or_default();
                // Only the mass-change pause's confirmation approves a
                // plan of deletes and overwrites (3.11, R1). Confirming a
                // root or instance pause (R5, 3.11) approved no mass
                // change: it is an outside event concerning the device,
                // and ends no count (the review of 2026-11-28, finding 8).
                if paused != Some("mass_change") {
                    g.outside_event();
                    continue;
                }
                g.take_confirmation(trace, device, i, cfg, &mut out);
                g.run_start = None;
            }
            // A settled point ends the approved plan (the engines are at
            // rest), and no count.
            Event::Settled => {
                for (device, g) in &mut guards {
                    g.end_approval(trace, device, cfg, &mut out);
                    g.paused_at = None;
                    g.died_approved = false;
                }
            }
            Event::Fault { device, .. }
            | Event::Remove { device, .. }
            | Event::Person {
                side: Side::Device(device),
                ..
            } => {
                guards.entry(device.clone()).or_default().outside_event();
            }
            Event::Person {
                side: Side::Web, ..
            }
            | Event::Admin(_) => {
                for g in guards.values_mut() {
                    g.outside_event();
                }
            }
            // The run ends here; nothing is left to count.
            Event::Stuck { .. } => {}
        }
    }
    // An approval still open when the run ends (at `Event::Stuck`, which
    // I7 reports, or a trace cut short) is not judged as due or not: a
    // cut plan says nothing of its pause. What it counted afresh is
    // judged all the same, with the plan as far as it went.
    for (device, g) in &mut guards {
        if let Some(approval) = &mut g.approval {
            approval.owed = false;
        }
        g.end_approval(trace, device, cfg, &mut out);
    }
    // In the order of the steps (an approval's steps are judged at its
    // end); the sort is stable, so one step's findings keep their order.
    out.sort_by_key(|v| v.step);
    out
}

/// What the mass-change check holds for one device (3.11, R1, R1W).
#[derive(Default)]
struct Guard {
    /// Files deleted or overwritten per side and mount since the last
    /// confirmation that named that mount and side, or since the run's
    /// start. Empty while an approval runs: it holds them then.
    counted: Counted,
    /// The mounts and sides already reported in their present window: one
    /// finding per window, not one per step past the line.
    flagged: BTreeSet<(&'static str, String)>,
    /// The step at which the present run of the device's engine began
    /// (after the last outside event concerning it): the synced tree
    /// before it is the denominator. `None` until the run's first step.
    run_start: Option<usize>,
    /// The step at which the device paused for a mass change, while no
    /// outside event has changed what it was asked about since.
    paused_at: Option<usize>,
    /// Whether the engine's process died while the approval now held was
    /// running: a new pause then finds it lost.
    died_approved: bool,
    /// What the plan of the pause now shown was to delete or overwrite,
    /// per side and mount ([`plan_shown`]); kept through outside events
    /// until the pause's confirmation.
    plan_shown: BTreeMap<(&'static str, String), usize>,
    /// The plan a confirmation approved, while it runs.
    approval: Option<Approval>,
    /// Per mount and side, the device's elapsed time ([`elapsed`]) at its
    /// last counted change there.
    last_change: BTreeMap<(&'static str, String), (bool, i64)>,
    /// Losses of the disk whose content went into the engine's temporary
    /// place, with their items, until it leaves it ([`released`]).
    waiting: Vec<(Loss, ItemNo)>,
    /// Which file is which (MR1).
    items: Items,
}

/// A confirmation's approved plan, while it runs (the lead's rulings R1W
/// and MQ12).
struct Approval {
    /// The sides and mounts its pause named, from the trace (the lead's
    /// MR2). `None` where the trace does not give them; they are then
    /// read from the counts ([`Approval::named`]).
    given: Option<BTreeSet<(&'static str, String)>>,
    /// The step of the confirmation: the snapshot before it is what the
    /// pause showed, and its synced tree the denominator the pause was
    /// judged against.
    at: usize,
    /// Whether the pause it answered must be shown due: a mass-change
    /// pause with no outside event between it and the confirmation, nor
    /// since.
    owed: bool,
    /// The device's counts when the confirmation was given.
    counted_before: Counted,
    /// What the approved plan deleted or overwrote.
    approved: Counted,
    /// Per side and mount, how many files the plan the pause showed was
    /// to delete or overwrite ([`plan_shown`]).
    plan_shown: BTreeMap<(&'static str, String), usize>,
    /// The approved items already let through: each lets one loss go.
    taken: BTreeSet<Loss>,
    /// The device's elapsed time ([`elapsed`]) at the confirmation or at
    /// the last step that counted a change while the approval ran: a quiet
    /// day from it ends the approval ([`Guard::note_step`]).
    last_change: (bool, i64),
    /// The items of the plan the pause showed, each with its change
    /// ([`plan_items`], read at the confirmation).
    items: Vec<PlanItem>,
    /// Per mount, the removals the approval before this one had let go
    /// and that were still pending when this one was confirmed: not files
    /// that were to stay when its pause was judged (the lead's ruling of
    /// 2026-12-05 on R1's denominator).
    pending_before: BTreeMap<String, usize>,
    /// What changed since other than by the engine, and the moves that
    /// place an item where the pause showed it.
    watch: ApprovalWatch,
    /// Each engine step of the device since the confirmation, with what
    /// it counted afresh and what it let through, judged at the end.
    steps: Vec<ApprovedStep>,
}

/// One engine step of a device while an approval runs.
struct ApprovedStep {
    /// The step.
    at: usize,
    /// The step at which the engine's present run began then (the
    /// denominator).
    run_start: usize,
    /// What the step deleted or overwrote of the approved plan.
    approved: Counted,
    /// What it deleted or overwrote outside it, or of an approved item
    /// that changed since: counted afresh.
    afresh: Counted,
    /// The sides and mounts where it removed an item the pause showed to
    /// be replaced (a removal that overtakes an approved replace: the
    /// lead's ruling of 2026-12-05).
    overtaking: BTreeSet<(&'static str, String)>,
}

impl Approval {
    /// Sorts the losses of engine step `i` into the approved plan and
    /// what counts afresh ([`approved_loss`]), and keeps the step to be
    /// judged at the end.
    fn count(
        &mut self,
        trace: &Trace,
        i: usize,
        run_start: usize,
        device: &str,
        losses: &[(Loss, ItemNo)],
    ) {
        self.watch.catch_up(trace, i);
        if !losses.is_empty() {
            self.last_change = elapsed(&trace.steps[i].after, device);
        }
        let shown = Sides::of(trace.before(self.at), device);
        let now = Sides::of(trace.before(i), device);
        let mut step = ApprovedStep {
            at: i,
            run_start,
            approved: Counted::new(),
            afresh: Counted::new(),
            overtaking: BTreeSet::new(),
        };
        for counted in losses {
            let loss = &counted.0;
            let outcome = outcome_of(trace.before(i), &trace.steps[i].after, device, loss);
            let approved = !self.taken.contains(loss)
                && shown.zip(now).is_some_and(|(shown, now)| {
                    approved_loss(
                        shown,
                        now,
                        &self.watch,
                        self.watch.moves(),
                        loss,
                        outcome.as_ref(),
                    )
                });
            if approved {
                self.taken.insert(loss.clone());
                add_losses(&mut step.approved, [counted]);
            } else {
                if outcome.is_none() && self.overtakes(loss) {
                    step.overtaking.insert(loss.key());
                }
                add_losses(&mut step.afresh, [counted]);
            }
        }
        add_counts(&mut self.approved, &step.approved);
        self.steps.push(step);
    }

    /// The mounts and sides its pause named, read from the counts (R1W):
    /// those that the count before the confirmation and the approved plan
    /// together take past both thresholds, against the synced tree the
    /// pause was judged on.
    fn named(
        &self,
        trace: &Trace,
        device: &str,
        items: &Items,
        cfg: &CheckConfig,
    ) -> BTreeSet<(&'static str, String)> {
        let asked = self.total();
        let at = trace.before(self.at);
        let line = Line {
            at,
            heard: at,
            moves: person_moves(trace, device, self.at),
            device,
            pending: &self.pending_before,
            items,
        };
        // And by the plan the pause showed, where less of it was carried
        // out (the lead's ruling on the simulator's seed 21253: "R1's
        // count is made from what the device KNOWS when it plans ... the
        // count is not taken back when the look finds the path empty.
        // The pause errs toward asking"; and the simulator's scene of a
        // pause for fifty-one deletes of which the person, by edits made
        // while it asked, took five back): the pause was a true crossing
        // when shown, and its confirmation restarts the count.
        let by_plan = self.plan_shown.iter().filter_map(|(key, n)| {
            let n = n + self.counted_before.get(key).map_or(0, BTreeSet::len);
            let total = line.total(&key.1, self.counted_before.get(key));
            over_line(n, total, cfg).then(|| key.clone())
        });
        past_thresholds(&line, &asked, cfg)
            .into_iter()
            .map(|(side, mount, _, _)| (side, mount))
            .chain(by_plan)
            .collect()
    }

    /// Whether `loss` takes away an item the pause showed to be replaced
    /// (by its synced row on the disk, its entry on Hearth) before that
    /// replace was carried out: the content it takes is still the synced
    /// one. A removal after the replace is a later, new change, counted as
    /// any other (proof seed 30253: Hearth's folder removed by another
    /// device after Lap had put the approved contents in place).
    fn overtakes(&self, loss: &Loss) -> bool {
        self.items.iter().any(|item| {
            !item.removal
                && item.side == loss.side
                && item.mount == loss.mount
                && item.hash == loss.hash
                && {
                    if loss.side == "hearth" {
                        item.row == nfc_path(&loss.path)
                    } else {
                        item.row == nfc_path(&path_before_moves(&loss.path, self.watch.moves()))
                    }
                }
        })
    }

    /// Per mount, the items whose removal this approval let go and that
    /// are still pending in snapshot `at`, the state before step `upto`:
    /// their synced row still there, nobody's write at the entry heard,
    /// and the device not heard that its plan no longer holds the removal
    /// (the lead's ruling of 2026-12-05 on R1's denominator: "items whose
    /// removal is already approved and pending are not counted").
    fn pending_removals(
        &self,
        at: &Snapshot,
        device: &str,
        upto: usize,
    ) -> BTreeMap<String, usize> {
        pending_of(&self.items, at, device, &self.watch, upto)
    }

    /// Per side and mount, the items the pause showed to be replaced that
    /// the device knows, in snapshot `at`, to be removed instead and has
    /// not yet removed: on the disk, an entry gone from its view of Hearth
    /// whose row is still synced; on Hearth, a file gone from the disk
    /// whose entry Hearth still has (the lead's ruling on overtaking: a
    /// plan that removes them past the line asks before the first).
    fn overtaking_known(
        &self,
        at: &Snapshot,
        device: &str,
    ) -> BTreeMap<(&'static str, String), usize> {
        let mut out = BTreeMap::new();
        let Some(d) = at.device(device) else {
            return out;
        };
        for item in self.items.iter().filter(|item| !item.removal) {
            let synced = d.synced.path_of(item.id).is_some();
            // (Not yet replaced: the side to lose it still holds the synced
            // content.)
            let known = if item.side == "device" {
                d.remote_view.path_of(item.id).is_none()
                    && d.tree.hash_at(&item.row) == Some(&item.hash)
            } else {
                at.server
                    .tree
                    .path_of(item.id)
                    .and_then(|p| at.server.tree.hash_at(p))
                    == Some(&item.hash)
                    && d.tree.hash_at(&item.row).is_none()
            };
            if synced && known {
                *out.entry((item.side, item.mount.clone())).or_insert(0) += 1;
            }
        }
        out
    }

    /// The model's own count of what the pause asked about: the count
    /// before the confirmation with the approved plan's files.
    fn total(&self) -> Counted {
        let mut total = self.counted_before.clone();
        add_counts(&mut total, &self.approved);
        total
    }
}

/// What the plan of a pause was to delete or overwrite, per side and
/// mount, read from the snapshot at which the pause shows, by what the
/// device knows then (the lead: "R1's count is made from what the device
/// KNOWS when it plans"): on the disk, each synced file its last look
/// (`local_view`) still holds as synced whose entry Hearth has changed
/// or no longer has; on Hearth, each synced file its look no longer
/// holds as synced whose entry Hearth still has with the synced content.
fn plan_shown(at: &Snapshot, device: &str) -> BTreeMap<(&'static str, String), usize> {
    let mut out = BTreeMap::new();
    for item in plan_items(at, device) {
        *out.entry((item.side, item.mount)).or_insert(0) += 1;
    }
    out
}

/// One file of the plan a pause showed ([`plan_items`]).
#[derive(Debug, Clone)]
struct PlanItem {
    /// The side it is taken from: `device` or `hearth`.
    side: &'static str,
    /// Its mount (its identity), by its synced row ([`MountPlaces::of_row`]).
    mount: String,
    /// The entry its synced row stands for.
    id: EntryId,
    /// The synced row's path (NFC).
    row: String,
    /// The synced content (what the disk's side loses on the device's
    /// side).
    hash: Hash,
    /// A removal; else a replace by the other side's content.
    removal: bool,
}

/// The files the plan of a pause shown in `at` was to delete or
/// overwrite, by what the device knows then ([`plan_shown`]'s reading),
/// each with whether it is a removal or a replace: on the disk, Hearth no
/// longer has the entry, or has it with another content; on Hearth, the
/// disk no longer has the file, or has another content.
fn plan_items(at: &Snapshot, device: &str) -> Vec<PlanItem> {
    let mut out = Vec::new();
    let Some(d) = at.device(device) else {
        return out;
    };
    let server = &at.server.tree;
    let mounts = MountPlaces::of(at);
    for (row, kind) in &d.synced.entries {
        let (Some(h), Some(id)) = (kind.hash(), d.synced.id_at(row)) else {
            continue;
        };
        let seen = d
            .local_view
            .entries
            .iter()
            .find(|(p, _)| nfc_path(p) == *row)
            .and_then(|(_, k)| k.hash());
        // (An entry that has left sync for the device is one its plan
        // removes from the disk, as one Hearth no longer has.)
        let hearth = server
            .path_of(id)
            .filter(|p| !left_sync(server, &d.listed, p))
            .and_then(|p| server.hash_at(p));
        let (side, removal) = match (seen == Some(h), hearth == Some(h)) {
            (true, false) => ("device", hearth.is_none()),
            (false, true) => ("hearth", seen.is_none()),
            _ => continue,
        };
        out.push(PlanItem {
            side,
            mount: mounts.of_row(&d.synced, row),
            id,
            row: row.clone(),
            hash: h.clone(),
            removal,
        });
    }
    out
}

/// Per mount, the removals of the plan a confirmation approved, the pause
/// showing `shown` (the snapshot before the confirmation), that are still
/// pending in snapshot `at`, as the device's watch has them before step
/// `upto` (R1's denominator, the lead's ruling of 2026-12-05). The
/// stand-in subtracts them as the checker does.
#[must_use]
pub fn pending_removals(
    shown: &Snapshot,
    at: &Snapshot,
    device: &str,
    watch: &ApprovalWatch,
    upto: usize,
) -> BTreeMap<String, usize> {
    pending_of(&plan_items(shown, device), at, device, watch, upto)
}

/// [`pending_removals`] of the plan's `items`: each removal whose synced
/// row `at` still holds, at whose entry no write of another was heard,
/// and of which the device did not hear that its plan no longer holds it.
fn pending_of(
    items: &[PlanItem],
    at: &Snapshot,
    device: &str,
    watch: &ApprovalWatch,
    upto: usize,
) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Some(d) = at.device(device) else {
        return out;
    };
    for item in items.iter().filter(|item| item.removal) {
        let still = d.synced.path_of(item.id).is_some()
            && !watch.heard_written(item.id)
            && !(item.side == "device"
                && watch.heard_kept(item.id, Some(&item.row), &item.hash, &d.listed, upto));
        if still {
            *out.entry(item.mount.clone()).or_insert(0) += 1;
        }
    }
    out
}

/// What the place of `loss`, made at a step of `device` from `before` to
/// `after`, holds after it: on the disk the content at its path, on
/// Hearth the content of the entry that held it (followed to where it is
/// after the step). [`approved_loss`] reads it; the stand-in reads its
/// own steps by it.
#[must_use]
pub fn outcome_of(before: &Snapshot, after: &Snapshot, device: &str, loss: &Loss) -> Option<Hash> {
    if loss.side == "hearth" {
        let id = before.server.tree.id_at(&loss.path);
        let place = id
            .and_then(|id| after.server.tree.path_of(id))
            .unwrap_or(&loss.path);
        after.server.tree.hash_at(place).cloned()
    } else {
        after
            .device(device)
            .and_then(|d| d.tree.hash_at(&loss.path))
            .cloned()
    }
}

impl Guard {
    /// What engine step `i` of `device` deleted or overwrote and counts
    /// now, each with the file it is (MR1), read where the files stood
    /// before the step; what went to the engine's temporary place waits
    /// ([`released`]).
    fn losses_at(&mut self, trace: &Trace, i: usize, device: &str) -> Vec<(Loss, ItemNo)> {
        let (before, after) = (trace.before(i), &trace.steps[i].after);
        self.items.catch_up(trace, device, i);
        let (found, waiting) = changed_files(before, after, device);
        let hearth = &before.server.tree;
        let mut losses: Vec<(Loss, ItemNo)> = found
            .into_iter()
            .map(|l| {
                let item = self.items.item(&l, hearth);
                (l, item)
            })
            .collect();
        losses.extend(released(&mut self.waiting, before, after, device));
        for l in waiting {
            let item = self.items.item(&l, hearth);
            self.waiting.push((l, item));
        }
        losses
    }

    /// After engine step `i` of `device` outside an approval: one finding
    /// for the step that takes a count past the line, however many mounts
    /// and sides it takes there (a delete sent to Hearth leaves both sides
    /// at once), against the synced tree before `run_start`. Only the
    /// counts the step itself added to (`changed`) are judged: R1's pause
    /// comes before a removal, and a step that removes nothing there
    /// passes no line, also where a later run's smaller synced tree makes
    /// an old count look larger (seed 47204: 51 files of 204 deleted
    /// unasked, within the line; the run after it, which removed nothing,
    /// was judged against the 153 left).
    // One more argument than clippy's default line: each is a distinct
    // input of the judgement, and a struct for them would be used once.
    #[allow(clippy::too_many_arguments)]
    fn judge(
        &mut self,
        trace: &Trace,
        i: usize,
        run_start: usize,
        device: &str,
        changed: &BTreeSet<(&'static str, String)>,
        pending: &BTreeMap<String, usize>,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        let mut first = None;
        let line = Line {
            at: trace.before(run_start),
            heard: trace.before(i),
            moves: person_moves(trace, device, i),
            device,
            pending,
            items: &self.items,
        };
        for (side, mount, n, total) in past_thresholds(&line, &self.counted, cfg)
            .into_iter()
            .filter(|(side, mount, _, _)| changed.contains(&(*side, mount.clone())))
        {
            if self.flagged.insert((side, mount.clone())) && first.is_none() {
                first = Some(unasked(i, device, &mount, side, n, total, cfg));
            }
        }
        out.extend(first);
    }

    /// Counts the losses of engine step `i` of `device` while no approval
    /// runs, and judges the step ([`Guard::judge`]: no approved removals
    /// are pending then).
    // As `judge`: each argument is a distinct input of the judgement.
    #[allow(clippy::too_many_arguments)]
    fn count_unapproved(
        &mut self,
        trace: &Trace,
        i: usize,
        run_start: usize,
        device: &str,
        losses: &[(Loss, ItemNo)],
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        add_losses(&mut self.counted, losses);
        let changed = losses.iter().map(|(l, _)| l.key()).collect();
        self.judge(
            trace,
            i,
            run_start,
            device,
            &changed,
            &BTreeMap::new(),
            cfg,
            out,
        );
    }

    /// Before the losses at elapsed time `now` are counted: each mount and
    /// side they change whose last counted change is a quiet day or more
    /// before `now`, on the same clock, starts again from nothing (option
    /// (b) of R1). Then `now` is the last change there.
    ///
    /// Not while a confirmation's plan runs: a pause already asking never
    /// runs out (sync.md 3.17, R1, the quiet day), so the counts its plan
    /// was judged against stay until the plan is done.
    fn quiet_days_end(&mut self, losses: &[(Loss, ItemNo)], now: (bool, i64)) {
        for (loss, _) in losses {
            let key = loss.key();
            if let Some((own, then)) = self.last_change.insert(key.clone(), now)
                && self.approval.is_none()
                && own == now.0
                && now.1 - then >= QUIET_DAY_US
            {
                self.counted.remove(&key);
                self.flagged.remove(&key);
            }
        }
    }

    /// At a pause: every mount and side whose last counted change is a
    /// quiet day or more before `now`, on the same clock, starts again
    /// from nothing, as the plan the pause asks about counted it.
    fn quiet_days_end_all(&mut self, now: (bool, i64)) {
        let quiet: Vec<(&'static str, String)> = self
            .last_change
            .iter()
            .filter(|(_, (own, then))| *own == now.0 && now.1 - then >= QUIET_DAY_US)
            .map(|(key, _)| key.clone())
            .collect();
        for key in quiet {
            self.counted.remove(&key);
            self.flagged.remove(&key);
        }
    }

    /// An outside event concerning the device: a new run begins, a pause
    /// shown before it answered a plan that may be gone, and an approval
    /// running is no longer judged as due or not. The approval itself
    /// runs on (MQ12), and the counts run on (R1W).
    fn outside_event(&mut self) {
        self.run_start = None;
        self.paused_at = None;
        if let Some(a) = &mut self.approval {
            a.owed = false;
        }
    }

    /// Before engine step `i` of `device` is counted: notes the death of
    /// the engine's process ([`Guard::note_death`]), and ends the approval
    /// running where a quiet day of the device's elapsed time has passed
    /// since its confirmation or its last counted change carried out, with
    /// none of its removals still waiting (the lead's ruling of
    /// 2026-12-05 from the seventh engine review: "an R1 count's quiet day
    /// runs from the last counted change CARRIED OUT (not planned); a
    /// count with removals still waiting never runs out; an answered
    /// count's approval ends by the same quiet day"). It is judged as at
    /// any other end; what follows counts as outside it.
    fn note_step(
        &mut self,
        trace: &Trace,
        i: usize,
        device: &str,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        self.note_death(&trace.steps[i].event);
        let now = elapsed(trace.before(i), device);
        let quiet = self.approval.as_ref().is_some_and(|a| {
            a.last_change.0 == now.0
                && now.1 - a.last_change.1 >= QUIET_DAY_US
                && a.pending_removals(trace.before(i), device, i)
                    .values()
                    .all(|n| *n == 0)
        });
        if quiet {
            self.end_approval(trace, device, cfg, out);
        }
    }

    /// Notes the death of the engine's process, if `event` is one, while
    /// an approval runs.
    fn note_death(&mut self, event: &Event) {
        if matches!(
            event,
            Event::Engine {
                action: crate::trace::EngineAction::Died,
                ..
            }
        ) {
            self.died_approved = self.approval.is_some();
        }
    }

    /// The confirmation of a mass-change pause at step `i`: the approval
    /// running ends (and is judged), and the new one begins. The removals
    /// the running approval let go and that are still pending are no files
    /// to stay for the pause now confirmed (the lead's ruling of 2026-12-05
    /// on R1's denominator).
    fn take_confirmation(
        &mut self,
        trace: &Trace,
        device: &str,
        i: usize,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        let pending = self
            .approval
            .as_ref()
            .map_or_default(|a| a.pending_removals(trace.before(i), device, i));
        self.end_approval(trace, device, cfg, out);
        self.begin_approval(trace, device, i, pending);
    }

    /// Begins the approval of the pause confirmed at step `i`.
    fn begin_approval(
        &mut self,
        trace: &Trace,
        device: &str,
        i: usize,
        pending_before: BTreeMap<String, usize>,
    ) {
        let owed = self.paused_at.take().is_some();
        self.approval = Some(Approval {
            given: given_crossings(trace.before(i), device),
            at: i,
            owed,
            counted_before: std::mem::take(&mut self.counted),
            approved: Counted::new(),
            plan_shown: {
                // (As shown when the pause appeared, or as it
                // stands now where the device asks again after a
                // lost approval and was paused all alonself.)
                let mut plan = std::mem::take(&mut self.plan_shown);
                for (key, n) in plan_shown(trace.before(i), device) {
                    let had = plan.entry(key).or_insert(0);
                    *had = (*had).max(n);
                }
                plan
            },
            taken: BTreeSet::new(),
            last_change: elapsed(trace.before(i), device),
            items: plan_items(trace.before(i), device),
            pending_before,
            watch: ApprovalWatch::new(device, i),
            steps: Vec::new(),
        });
    }

    /// Ends the approval the engine's death lost, if one runs: no count
    /// restarts. What the approval had let go so far was asked about and
    /// answered, and stays in the counts unjudged; what its steps
    /// counted afresh is judged as outside an approval.
    fn lose_approval(
        &mut self,
        trace: &Trace,
        device: &str,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        let Some(approval) = self.approval.take() else {
            return;
        };
        self.counted = approval.counted_before.clone();
        for step in &approval.steps {
            add_counts(&mut self.counted, &step.afresh);
            let changed = step.afresh.keys().cloned().collect();
            let pending =
                approval.pending_removals(trace.before(step.run_start), device, step.run_start);
            self.judge(
                trace,
                step.at,
                step.run_start,
                device,
                &changed,
                &pending,
                cfg,
                out,
            );
        }
        for step in &approval.steps {
            add_counts(&mut self.counted, &step.approved);
        }
    }

    /// Ends the approved plan, if one runs, and judges the steps it
    /// covered. The mounts and sides it named ([`Approval::named`])
    /// restart from nothing at the confirmation; every other count runs
    /// on with the plan's files in it. Then each step of the approval
    /// adds, in order, what it counted afresh (and, outside what was
    /// named, what it let through), and one that takes a count past the
    /// line is a finding at that step, as outside an approval. A pause
    /// owed its due that named nothing is a finding.
    fn end_approval(
        &mut self,
        trace: &Trace,
        device: &str,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        let Some(approval) = self.approval.take() else {
            return;
        };
        // Whether the pause was due is the model's own count's to say (a
        // runner's items are not taken on trust: an engine that counts
        // across a quiet day names more than it may); which counts the
        // confirmation restarts is what the pause named, where the trace
        // says (MR2), else as read from the counts.
        let counted_crossings = approval.named(trace, device, &self.items, cfg);
        let due = !counted_crossings.is_empty();
        // The lead's rule on named crossings (2026-12-04): "a pause may
        // name only a (mount, side) whose own count by the model's
        // numbers is over the thresholds at that moment; a confirmation
        // restarts only the counts that were over". So of the crossings
        // the trace gives, those the model's count has past both
        // thresholds restart; any other count runs on, and "a removal
        // later that only passes because such a count was restarted" is
        // found where the count that ran on crosses. This holds also
        // where an outside event came between the pause and the end of
        // its approval (the lead, closing the exception: "a count
        // restarts only by a confirmation the device took for a (mount,
        // side) that was truly over"): what was counted and what the
        // approval let go are facts of the run whatever became of the
        // plan, so a device that asked again with the count it had (ten
        // removed before the pause, forty-three to come) restarts, and
        // one whose plan shrank under the thresholds does not.
        let named: BTreeSet<(&'static str, String)> = match &approval.given {
            Some(given) => given.intersection(&counted_crossings).cloned().collect(),
            None => counted_crossings.clone(),
        };
        if !due && approval.owed {
            out.push(violation(
                Guarantee::MassChange,
                approval.at,
                Some(device),
                None,
                "a pause only before deleting or overwriting more than the guard lets go unasked (3.11)".into(),
                "paused, and the count with what the confirmation let go stayed under that".into(),
            ));
        }
        // "a named crossing under the thresholds is a finding" (the same
        // rule; before it, the lead's addition to MR2 reported only a
        // named count that held nothing). Judged, like the due-ness
        // above, only where no outside event came between: the plan may
        // then be gone.
        if approval.owed
            && let Some(given) = &approval.given
        {
            let total = approval.total();
            for (side, mount) in given.difference(&counted_crossings) {
                let n = total.get(&(*side, mount.clone())).map_or(0, BTreeSet::len);
                let found = if n == 0 {
                    format!("the pause named {side} of this mount, where nothing was counted")
                } else {
                    format!(
                        "the pause named {side} of this mount, where {n} files of {} to stay were counted: under the thresholds",
                        Line {
                            at: trace.before(approval.at),
                            heard: trace.before(approval.at),
                            moves: person_moves(trace, device, approval.at),
                            device,
                            pending: &approval.pending_before,
                            items: &self.items,
                        }
                        .total(mount, total.get(&(*side, mount.clone())))
                    )
                };
                out.push(violation(
                    Guarantee::MassChange,
                    approval.at,
                    Some(device),
                    Some(mount),
                    "a pause names only the mounts and sides whose own count is past both thresholds (3.11, MR2)".into(),
                    found,
                ));
            }
        }
        self.counted = approval.counted_before.clone();
        for key in &named {
            self.counted.remove(key);
            self.flagged.remove(key);
        }
        for step in &approval.steps {
            let pending =
                approval.pending_removals(trace.before(step.run_start), device, step.run_start);
            for (key, files) in &step.approved {
                if !named.contains(key) {
                    self.counted
                        .entry(key.clone())
                        .or_default()
                        .extend(files.iter().copied());
                }
            }
            add_counts(&mut self.counted, &step.afresh);
            let changed = step
                .approved
                .keys()
                .chain(step.afresh.keys())
                .cloned()
                .collect();
            self.judge(
                trace,
                step.at,
                step.run_start,
                device,
                &changed,
                &pending,
                cfg,
                out,
            );
            self.judge_overtaking(trace, &approval, step, &pending, device, cfg, out);
        }
    }

    /// The lead's ruling of 2026-12-05 on overtaking: "a removal that
    /// overtakes an approved replace of the same item is not covered by
    /// the replace's approval: any such removal before a question, past
    /// the line, is a finding." After `step` of `approval` is counted: where
    /// it removed such items in a side and mount, and the count there with
    /// the overtaking removals the device then knew of and had not yet made
    /// is past the line, the question was due before this removal (3.11:
    /// "the pause is judged before the first removal of the plan, not after
    /// some have run"; the review of the engine's fixes, F5: the question
    /// came at the fifty-first of sixty, with twenty-one to thirty-nine
    /// already gone). One finding per window, as for the count itself.
    // As `judge`: each argument is a distinct input of the judgement.
    #[allow(clippy::too_many_arguments)]
    fn judge_overtaking(
        &mut self,
        trace: &Trace,
        approval: &Approval,
        step: &ApprovedStep,
        pending: &BTreeMap<String, usize>,
        device: &str,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        if step.overtaking.is_empty() {
            return;
        }
        let known = approval.overtaking_known(&trace.steps[step.at].after, device);
        for key in &step.overtaking {
            let n = self.counted.get(key).map_or(0, BTreeSet::len)
                + known.get(key).copied().unwrap_or(0);
            let total = Line {
                at: trace.before(step.run_start),
                heard: trace.before(step.at),
                moves: person_moves(trace, device, step.at),
                device,
                pending,
                items: &self.items,
            }
            .total(&key.1, self.counted.get(key));
            if over_line(n, total, cfg) && self.flagged.insert(key.clone()) {
                out.push(violation(
                    Guarantee::MassChange,
                    step.at,
                    Some(device),
                    Some(&key.1),
                    format!(
                        "a pause before the first removal of a plan that overtakes approved replaces past the line ({} files and a quarter of the {total} to stay on {}; 3.11)",
                        cfg.mass_files, key.0
                    ),
                    format!(
                        "removed with no question while {n} such removals were counted or known"
                    ),
                ));
            }
        }
    }
}

/// The finding of a count past both thresholds without the person's
/// confirmation (3.11, R1).
fn unasked(
    step: usize,
    device: &str,
    mount: &str,
    side: &str,
    n: usize,
    total: usize,
    cfg: &CheckConfig,
) -> Violation {
    violation(
        Guarantee::MassChange,
        step,
        Some(device),
        Some(mount),
        format!(
            "a pause before deleting or overwriting more than {} files and a quarter of the mount ({total} files to stay) on {side}",
            cfg.mass_files
        ),
        format!("{n} files deleted or overwritten since the last confirmation, without one"),
    )
}

/// The sides and mounts (by identity) the pause `device` shows in `at`
/// names, where the trace gives its crossings (the lead's MR2); `None`
/// where it gives none.
/// A side the trace names otherwise than `device` or `hearth` is the
/// runner's slip and names nothing.
fn given_crossings(at: &Snapshot, device: &str) -> Option<BTreeSet<(&'static str, String)>> {
    let crossings: &[Crossing] = at.device(device)?.pause_crossings.as_ref()?;
    // (The trace names a crossing's mount by its place then; the counts
    // know mounts by identity, `MountPlaces`. A place no mount has is kept
    // as it is: it names a window where nothing was counted, which MR2
    // reports.)
    let mounts = MountPlaces::of(at);
    Some(
        crossings
            .iter()
            .filter_map(|c| {
                let side = match c.side.as_str() {
                    "device" => "device",
                    "hearth" => "hearth",
                    _ => return None,
                };
                let mount = mounts.at_place(&c.mount).unwrap_or_else(|| c.mount.clone());
                Some((side, mount))
            })
            .collect(),
    )
}

/// The (side, mount, files changed, files of the line) of the counts that
/// pass both of the guard's thresholds (3.11, R1), against `line`.
fn past_thresholds(
    line: &Line<'_>,
    counted: &Counted,
    cfg: &CheckConfig,
) -> Vec<(&'static str, String, usize, usize)> {
    counted
        .iter()
        .filter_map(|((side, mount), files)| {
            let n = files.len();
            let total = line.total(mount, Some(files));
            over_line(n, total, cfg).then(|| (*side, mount.clone(), n, total))
        })
        .collect()
}

/// Whether `n` files changed of `total` that were to stay is past both of
/// the guard's thresholds (3.11, R1): more than the files' line and more
/// than the fraction.
fn over_line(n: usize, total: usize, cfg: &CheckConfig) -> bool {
    n > cfg.mass_files && n * cfg.mass_fraction.1 > total * cfg.mass_fraction.0
}

/// What R1's denominator is read from for one judgement (the lead's
/// rulings of 2026-12-05): the device's synced tree when the plan was
/// made (`at`), its view of Hearth by then (`heard`), the removals an
/// approval let go that were pending then, and which file each counted
/// item is.
struct Line<'a> {
    /// The snapshot whose synced tree the plan was made on.
    at: &'a Snapshot,
    /// The snapshot whose view of Hearth says what the device had heard.
    heard: &'a Snapshot,
    /// The device.
    device: &'a str,
    /// Per mount, the approved removals still pending.
    pending: &'a BTreeMap<String, usize>,
    /// Which file each counted item is.
    items: &'a Items,
    /// The person's moves on the disk since the last settled point, up to
    /// the judgement ([`person_moves`]).
    moves: Vec<(String, String)>,
}

impl Line<'_> {
    /// The line's files for `mount` with the count `counted` there
    /// ([`line_total`]).
    fn total(&self, mount: &str, counted: Option<&BTreeSet<ItemNo>>) -> usize {
        let (Some(d), Some(h)) = (self.at.device(self.device), self.heard.device(self.device))
        else {
            return 1;
        };
        line_total(
            &LineViews {
                synced: &d.synced,
                remote_view: &h.remote_view,
                local_view: &h.local_view,
                moves: &self.moves,
            },
            &MountPlaces::of(self.at),
            mount,
            self.pending.get(mount).copied().unwrap_or(0),
            counted,
            self.items,
        )
    }
}

/// R1's denominator (the lead's rulings of 2026-12-05): the files of
/// `mount` that are to stay now, with the count's own items that have
/// already left. "The line's denominator is the files of that mount and
/// side that are to stay NOW plus this count's own items that have
/// already left: a count is measured against the mount as it was apart
/// from the count's own removals"; "everything that left the mount for
/// OTHER reasons ... is out of the denominator at once"; "files that the
/// same plan moves OUT of the mount are not files that are to stay: they
/// are out of the denominator from the moment the device knows of the
/// move (it has heard it), carried out or not"; and "items whose removal
/// is already approved and pending are not counted".
///
/// So: the files of the synced tree in the mount by their rows
/// ([`MountPlaces::of_row`]: a mount Hearth moved holds its files where
/// the device still has them, the ruling on case e2), less those moved out
/// of it: by Hearth, whose entry the device's view of Hearth has in
/// another mount (a move out, heard), and by the person, whose row's
/// place the disk's last look no longer holds while it holds that content
/// at a new place in another mount ([`moved_out_on_the_disk`]: the lead's
/// ruling on the eleventh review's finding 2, "ruling (a) holds on both
/// sides"); less `pending` approved removals, plus the items of `counted`
/// that have left, by item ([`Items::has_left`]: a new file at a departed
/// item's name is another item); at least one. `mounts` are Hearth's
/// when the plan was made. The stand-in reads its own line by this
/// function.
#[must_use]
pub fn line_total(
    views: &LineViews<'_>,
    mounts: &MountPlaces,
    mount: &str,
    pending: usize,
    counted: Option<&BTreeSet<ItemNo>>,
    items: &Items,
) -> usize {
    let synced = views.synced;
    let moved_out = moved_out_on_the_disk(views, mounts, mount);
    let to_stay = synced
        .entries
        .iter()
        .filter(|(p, k)| !k.is_folder() && mounts.of_row(synced, p) == mount)
        .filter(|(p, _)| {
            synced
                .id_at(p)
                .and_then(|id| views.remote_view.path_of(id))
                .is_none_or(|q| mounts.of_hearth(q) == mount)
        })
        .filter(|(p, _)| !moved_out.contains(p.as_str()))
        .count();
    let departed = counted.map_or(0, |files| {
        files
            .iter()
            .filter(|no| items.has_left(**no, synced))
            .count()
    });
    (to_stay.saturating_sub(pending) + departed).max(1)
}

/// What R1's line reads of one device ([`line_total`]): its synced tree
/// when the plan was made, its view of Hearth by then, and its last look
/// at its disk.
#[derive(Debug, Clone, Copy)]
pub struct LineViews<'a> {
    /// The synced tree the plan was made on.
    pub synced: &'a PathTree,
    /// The device's view of Hearth (its remote tree) by then.
    pub remote_view: &'a PathTree,
    /// The device's last look at its disk (its local tree).
    pub local_view: &'a PathTree,
    /// The person's moves on the disk since the last settled point, in
    /// order ([`person_moves`]): the disk's own identity of a file, which
    /// ties its places where the content alone cannot (the twelfth
    /// review's finding 3: moved out of the mount and edited).
    pub moves: &'a [(String, String)],
}

/// The person's moves on `device`'s disk (from, to, as the disk spells
/// them) from the last settled point before step `upto` to it, in order:
/// each step of that device's person whose one visible change is a move
/// ([`disk_move_at`]). The stand-in reads its line by the same moves.
#[must_use]
pub fn person_moves(trace: &Trace, device: &str, upto: usize) -> Vec<(String, String)> {
    let upto = upto.min(trace.steps.len());
    let from = trace.steps[..upto]
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .map_or(0, |at| at + 1);
    (from..upto)
        .filter(|j| {
            matches!(&trace.steps[*j].event,
                Event::Person { side: Side::Device(d), applied: true, .. } if d == device)
        })
        .filter_map(|j| disk_move_at(trace.before(j), &trace.steps[j].after, device))
        .collect()
}

/// For [`line_total`]: the synced rows (their paths) of files of `mount`
/// that the person moved out of it on the disk, as the device's last look
/// shows it. Where the person's moves (`views.moves`) take the row's place
/// to a place of another mount that the look holds as a file, the file is
/// that one, whatever its content now (the disk's identity of the file:
/// moved and edited, the twelfth review's finding 3). Else, where the
/// look no longer holds the row's place and holds the row's content at a
/// new place of another mount (one the synced tree does not hold with
/// that content), the content ties the two (each such file stands for one
/// row; the limit: a file both moved by a way the trace does not show and
/// edited is not found).
fn moved_out_on_the_disk<'s>(
    views: &LineViews<'s>,
    mounts: &MountPlaces,
    mount: &str,
) -> BTreeSet<&'s str> {
    let synced = views.synced;
    let look: BTreeMap<String, &Kind> = views
        .local_view
        .entries
        .iter()
        .map(|(p, k)| (nfc_path(p), k))
        .collect();
    let is_file = |p: &str| look.get(p).is_some_and(|k| !k.is_folder());
    let mut out = BTreeSet::new();
    // By the person's moves.
    for (p, k) in &synced.entries {
        if k.is_folder() || mounts.of_row(synced, p) != mount {
            continue;
        }
        let mut at = p.clone();
        for (from, to) in views.moves {
            let (from, to) = (nfc_path(from), nfc_path(to));
            if is_within(&at, &from) {
                at = format!("{to}{}", &at[from.len()..]);
            }
        }
        if at != *p && is_file(&at) && mounts.of_row(synced, &at) != mount {
            out.insert(p.as_str());
        }
    }
    // By content, for what the moves do not show.
    let mut elsewhere: BTreeMap<&Hash, usize> = BTreeMap::new();
    for (p, k) in &look {
        let Some(h) = k.hash() else { continue };
        if synced.get(p).and_then(Kind::hash) != Some(h) && mounts.of_row(synced, p) != mount {
            *elsewhere.entry(h).or_insert(0) += 1;
        }
    }
    for (p, k) in &synced.entries {
        let Some(h) = k.hash() else { continue };
        if out.contains(p.as_str())
            || look.contains_key(&nfc_path(p))
            || mounts.of_row(synced, p) != mount
        {
            continue;
        }
        if let Some(n) = elsewhere.get_mut(h).filter(|n| **n > 0) {
            *n -= 1;
            out.insert(p.as_str());
        }
    }
    out
}

/// Which mount a path is in, by Hearth's mounts at one moment: the unit
/// R1 counts in, named by the mount's identity (`MountView::id`), never
/// by its place: "a count belongs to the mount's IDENTITY; a mount move
/// does not end or restart it" (the lead's ruling on the eleventh
/// review's finding 1). A path of Hearth's tree is in the mount whose
/// place holds it ([`MountPlaces::of_hearth`]). A path of the device's
/// disk or synced tree is in the mount its synced rows say
/// ([`MountPlaces::of_row`]), by the lead's ruling on the engine's case e2
/// (2026-12-05): "a counted change belongs to the mount the file is in
/// when the change is carried out". Where Hearth has moved a mount and
/// the device's folder is still at the old place, the files there are
/// the mount's by their rows, not home's by their path.
///
/// Invariants: a mount is known by its place, its root entry and its
/// identity, all read from the same moment of Hearth; home's place is
/// `""`, it has no root, and its identity is home's `MountView::id`.
#[derive(Debug, Clone, Default)]
pub struct MountPlaces {
    /// Each present mount's place (in NFC), home left out, to its
    /// identity.
    places: BTreeMap<String, String>,
    /// Each present mount's root entry, to its identity.
    roots: BTreeMap<EntryId, String>,
    /// Home's identity.
    home: String,
}

impl MountPlaces {
    /// The mounts `mounts` (place, identity; home's place `""` among them)
    /// of Hearth's tree `hearth`, each with its root entry as that tree
    /// has it.
    pub fn new<'p>(
        hearth: &PathTree,
        mounts: impl IntoIterator<Item = (&'p String, &'p String)>,
    ) -> Self {
        let mut out = MountPlaces::default();
        for (place, id) in mounts {
            if place.is_empty() {
                out.home.clone_from(id);
                continue;
            }
            let place = nfc_path(place);
            if let Some(root) = hearth.id_at(&place) {
                out.roots.insert(root, id.clone());
            }
            out.places.insert(place, id.clone());
        }
        out
    }

    /// The mounts of the snapshot `s`'s Hearth.
    #[must_use]
    pub fn of(s: &Snapshot) -> Self {
        MountPlaces::new(
            &s.server.tree,
            s.server.mounts.iter().map(|(place, m)| (place, &m.id)),
        )
    }

    /// The mount (its identity) holding `path` of Hearth's tree (NFC).
    #[must_use]
    pub fn of_hearth(&self, path: &str) -> String {
        self.places
            .iter()
            .filter(|(m, _)| is_within(path, m))
            .max_by_key(|(m, _)| m.len())
            .map_or_else(|| self.home.clone(), |(_, id)| id.clone())
    }

    /// The mount (its identity) holding `path` of a device (as on its
    /// disk, or a row of its synced tree), by its rows in `synced`: walked
    /// up from the path itself, the first row that is a mount's root entry
    /// names that mount, wherever Hearth has placed it now. A path with a
    /// row at its top and no mount's root on the way is home's: the rows
    /// hold it in the person's own files, whatever Hearth has placed at
    /// its path (a mount moved onto a folder of the person's). A path
    /// whose top has no row (a device with no history, a folder Hearth has
    /// not seen) says nothing of itself: Hearth's mount at that path holds
    /// it.
    #[must_use]
    pub fn of_row(&self, synced: &PathTree, path: &str) -> String {
        let path = nfc_path(path);
        let mut at = path.as_str();
        loop {
            let row = synced.id_at(at);
            if let Some(mount) = row.and_then(|id| self.roots.get(&id)) {
                return mount.clone();
            }
            let up = parent_path(at);
            if up.is_empty() {
                return if row.is_some() {
                    self.home.clone()
                } else {
                    self.of_hearth(&path)
                };
            }
            at = up;
        }
    }

    /// The identity of the mount Hearth has at `place` (`""`: home), if
    /// any: a pause's crossing names its mount by its place then (the
    /// trace's `Crossing::mount`).
    #[must_use]
    pub fn at_place(&self, place: &str) -> Option<String> {
        if place.is_empty() {
            return Some(self.home.clone());
        }
        self.places.get(&nfc_path(place)).cloned()
    }
}

/// The files an engine step of `device` deleted or overwrote, one
/// [`Loss`] each, counted per path on the disk ([`disk_losses`]) and per
/// entry on Hearth ([`hearth_losses`]): a move and a conflict copy keep
/// the old content, sixty files of one content deleted are sixty, and an
/// equal content arriving at another path cancels nothing (the review of
/// 2026-11-28, finding 9). Mounts by Hearth's mounts before the step: on
/// Hearth by the entry's path, on the disk by the device's synced rows
/// before the step ([`MountPlaces::of_row`]: the lead's ruling on case
/// e2, a change counts in the mount the file is in when it is carried
/// out, also where the device's folder has not yet followed Hearth's move
/// of the mount). A device's paths are read in NFC, as they stand for
/// Hearth's. Shared with the stand-in, which counts its own steps by it,
/// so that the two judges cannot part (the review's note 19).
#[must_use]
pub fn files_changed_at(before: &Snapshot, after: &Snapshot, device: &str) -> Vec<Loss> {
    changed_files(before, after, device).0
}

/// [`files_changed_at`], and apart from it the disk's losses whose
/// content went to the engine's temporary name at this step (3.7: the
/// old file waits there for its check, R24): not counted until it
/// leaves the temporary place other than back to a real name (a
/// conflict copy, or a delete's way back).
fn changed_files(before: &Snapshot, after: &Snapshot, device: &str) -> (Vec<Loss>, Vec<Loss>) {
    let mounts = MountPlaces::of(before);
    let mut losses = Vec::new();
    let mut waiting = Vec::new();
    if let (Some(b), Some(a)) = (before.device(device), after.device(device)) {
        for (path, hash) in disk_losses(&b.tree, &a.tree) {
            let to_temporary = a.temporary.contains(&hash) && !b.temporary.contains(&hash);
            let loss = Loss {
                side: "device",
                mount: mounts.of_row(&b.synced, &path),
                path,
                hash,
            };
            if to_temporary {
                waiting.push(loss);
            } else {
                losses.push(loss);
            }
        }
    }
    for (path, hash) in hearth_losses(&before.server.tree, &after.server.tree) {
        losses.push(Loss {
            side: "hearth",
            mount: mounts.of_hearth(&nfc_path(&path)),
            path,
            hash,
        });
    }
    (losses, waiting)
}

/// Of the losses waiting under a temporary name (`waiting`), those whose
/// content left it at this step without coming back to a real name on
/// the disk: taken away after their check, so counted now (3.7 step 5),
/// as the loss of the path they left. Those kept come back at a path
/// that did not hold them before the step (a conflict copy beside the
/// target, or the delete's way back) and count nothing.
fn released(
    waiting: &mut Vec<(Loss, ItemNo)>,
    before: &Snapshot,
    after: &Snapshot,
    device: &str,
) -> Vec<(Loss, ItemNo)> {
    let (Some(b), Some(a)) = (before.device(device), after.device(device)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for h in b.temporary.difference(&a.temporary) {
        let Some(at) = waiting.iter().position(|(w, _)| w.hash == *h) else {
            continue;
        };
        let loss = waiting.remove(at);
        let back = a
            .tree
            .entries
            .iter()
            .any(|(p, k)| k.hash() == Some(h) && b.tree.hash_at(p) != Some(h));
        if !back {
            out.push(loss);
        }
    }
    out
}
