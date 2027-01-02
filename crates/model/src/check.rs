//! The checkers: one function per guarantee of docs/sync.md section 2
//! (and the mass-change guard of 3.11), each reading a [`Trace`] and
//! returning every violation with the step, the device, the path, what
//! was expected and what was found.
//!
//! They read only observations (see [`crate::trace`]). Where a guarantee
//! speaks of something no observer can see (a plan, a commit), the
//! checker states the observable consequence it checks instead, in its
//! own comment, and docs/model.md lists those readings.
//!
//! The settled-outcome checks (lost versions, content that came back,
//! copies counted against what people made, the exact outcome where the
//! documents fix it) are in [`crate::outcome`]; [`check_trace`] runs
//! both.
//!
//! Invariants of this module:
//!
//! - A checker reads a [`Trace`] and nothing else: no engine, no clock,
//!   no randomness. The same trace gives the same violations, in the
//!   same order.
//! - A checker never panics on a trace, however malformed: what it
//!   cannot read it reports (as [`Guarantee::Runner`] where the runner
//!   broke docs/model-needs.md) or leaves to another checker.
//! - No checker excuses a difference because it is hard to judge. Every
//!   allowance is a rule of the plan or a ruling of 3.17, named in the
//!   comment beside it; anything else observed is a violation.
//! - Entries are judged by Hearth's ids where the trace carries them
//!   (sync.md 3.17, R50); a path is used only where the contract has no
//!   id to give (a disk's files, a name).
//! - The places a content may be on a device are its real names, its
//!   temporary names, `recovered/` and the computer's trash (R52). There
//!   is no holding area.
//! - Each guarantee has one function, and `check_trace` calls every one.
//!   tests/mutants.rs holds, for each, a broken sync that it must report.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::listing::{Facts, History, Listings, Reason, RightsRefusal};
use crate::name::{hearth_refuses_local, nfc};
use crate::scenario::{Act, AdminOp, FaultOp, Side};
use crate::trace::{
    Condition, DeviceView, EngineAction, Event, ListedAt, Outcome, Request, RequestKind, RootState,
    ServerView, Shared, Snapshot, Step, Trace, Write, WriteOp,
};
use crate::tree::{EntryId, Hash, Kind, PathTree, base_name, is_within, nfc_path, parent_path};

mod disk;
mod guard;
#[cfg(test)]
mod tests;

pub use disk::{DiskChange, disk_change, disk_losses, hearth_losses};
pub use guard::{
    ApprovalWatch, ItemNo, Items, LineViews, Loss, MountPlaces, QUIET_DAY_US, Sides, approved_loss,
    check_mass_change, disk_move_at, files_changed_at, line_total, outcome_of, path_before_moves,
    pending_removals, person_moves,
};

/// Which guarantee a violation breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Guarantee {
    /// No saved bytes lost.
    I1,
    /// No local overwrite of unsynced content.
    I2,
    /// No remote write without the condition of a seen version.
    I3,
    /// Never half written at a real name.
    I4,
    /// Bytes verified end to end.
    I5,
    /// A missing root (or a restored server) is not a deletion.
    I6,
    /// Convergence to the settled outcome, and quiescence.
    I7,
    /// Equal after convergence.
    I8,
    /// One conflict copy per losing version.
    I9,
    /// What cannot sync is listed and blocks nothing.
    I10,
    /// Survives a crash anywhere (no completed transfer redone).
    I11,
    /// The state database is a cache.
    I12,
    /// Same seed, same run.
    I13,
    /// The mass-change guard of sync.md 3.11.
    MassChange,
    /// The runner broke its own rules (docs/model-needs.md); not the
    /// engine's fault, but the checks cannot be trusted for that run.
    Runner,
}

impl fmt::Display for Guarantee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Guarantee::I1 => "I1 no saved bytes lost",
            Guarantee::I2 => "I2 no overwrite of unsynced local content",
            Guarantee::I3 => "I3 no remote write without a seen condition",
            Guarantee::I4 => "I4 never half written",
            Guarantee::I5 => "I5 verified end to end",
            Guarantee::I6 => "I6 missing root or restored server is not a deletion",
            Guarantee::I7 => "I7 convergence and quiescence",
            Guarantee::I8 => "I8 equal after convergence",
            Guarantee::I9 => "I9 one conflict copy per losing version",
            Guarantee::I10 => "I10 unsyncable items listed and untouched",
            Guarantee::I11 => "I11 no completed transfer redone",
            Guarantee::I12 => "I12 the state database is a cache",
            Guarantee::I13 => "I13 same seed, same run",
            Guarantee::MassChange => "3.11 mass change pauses",
            Guarantee::Runner => "runner rule",
        };
        f.write_str(s)
    }
}

/// One broken guarantee, as a reader needs it to find the fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// What was broken.
    pub guarantee: Guarantee,
    /// The step (index into [`Trace::steps`]) where it was seen.
    pub step: Option<usize>,
    /// The device, if one is concerned.
    pub device: Option<String>,
    /// The path, if one is concerned.
    pub path: Option<String>,
    /// What the documents require.
    pub expected: String,
    /// What the run did.
    pub found: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.guarantee)?;
        if let Some(s) = self.step {
            write!(f, " at step {s}")?;
        }
        if let Some(d) = &self.device {
            write!(f, " on device {d:?}")?;
        }
        if let Some(p) = &self.path {
            write!(f, " path {p:?}")?;
        }
        write!(f, ": expected {}; found {}", self.expected, self.found)
    }
}

/// Settings of the checks, each one explicit.
#[derive(Debug, Clone)]
pub struct CheckConfig {
    /// The most engine steps allowed between the last change and the
    /// runner's `Settled` (I7: "in bounded steps").
    pub settle_bound: usize,
    /// Whether the mass-change guard of sync.md 3.11 (R1) is judged. The
    /// model's rule is R1 as the plan wrote it. The engine no longer
    /// follows it (its docs/decisions.md, 2026-12-06: mass removals are
    /// asked about once, as Nextcloud's client asks; the rule is of one
    /// run of the engine, which a trace does not show), so the simulator
    /// says no; the model's own traces say yes.
    pub mass_guard: bool,
    /// Mass change: more than this many files... (sync.md 3.11: 50).
    pub mass_files: usize,
    /// ...and more than this fraction of the mount, as numerator and
    /// denominator (3.11: a quarter).
    pub mass_fraction: (usize, usize),
    /// The slow timer's period, microseconds: a settled device retries a
    /// listed item at most once in it (3.17, R46: "one setting, an hour
    /// by default, never under 5 minutes").
    pub slow_period_us: i64,
    /// The same for an item listed for a lock, which is tried again sooner
    /// (docs/decisions.md, 2027-01-02).
    pub lock_period_us: i64,
}

impl CheckConfig {
    /// The settings sync.md 3.11 and R46 name, and a settle bound for
    /// small scenarios (the simulator states its own for large ones).
    #[must_use]
    pub fn plan_defaults() -> Self {
        CheckConfig {
            settle_bound: 10_000,
            mass_guard: true,
            mass_files: 50,
            mass_fraction: (1, 4),
            slow_period_us: 3_600_000_000,
            lock_period_us: 120_000_000,
        }
    }
}

pub(crate) fn violation(
    g: Guarantee,
    step: usize,
    device: Option<&str>,
    path: Option<&str>,
    expected: String,
    found: String,
) -> Violation {
    Violation {
        guarantee: g,
        step: Some(step),
        device: device.map(str::to_string),
        path: path.map(str::to_string),
        expected,
        found,
    }
}

/// Runs every checker over the trace (I13 needs two runs: see
/// [`check_i13`]). Where a device's volume keeps no birth times, a trace
/// the exact reading finds wrong passes when one of the readings that
/// volume leaves open passes ([`crate::readings`]); what is reported is
/// the exact reading's.
#[must_use]
pub fn check_trace(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let exact = check_exact(trace, cfg);
    if exact.is_empty() {
        return exact;
    }
    let open = crate::readings::readings(trace)
        .iter()
        .any(|reading| check_exact(reading, cfg).is_empty());
    if open { Vec::new() } else { exact }
}

/// Every checker over the trace as it is.
fn check_exact(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let mut out = Vec::new();
    // The steps in which the root went are judged on their own (the
    // engine's local picture, and the runner's rule); every other check
    // reads them as the root's going.
    out.extend(check_local_picture(trace));
    out.extend(check_root_goes_alone(trace));
    let judged = root_goes_as_fault(trace);
    let trace = judged.as_ref();
    out.extend(check_i1(trace));
    out.extend(check_folder_deletes(trace));
    out.extend(check_i2(trace));
    out.extend(check_i3(trace));
    out.extend(check_i3_epochs(trace));
    out.extend(check_i4_i5(trace));
    out.extend(check_i6(trace));
    out.extend(check_i7_quiescence(trace, cfg));
    out.extend(check_i8(trace));
    out.extend(check_i9(trace));
    out.extend(check_i10(trace));
    out.extend(check_i11(trace));
    out.extend(check_equal_adopted(trace));
    out.extend(check_reads_named(trace));
    out.extend(check_i12(trace));
    if cfg.mass_guard {
        out.extend(check_mass_change(trace, cfg));
    }
    out.extend(check_one_disk_change_per_step(trace));
    out.extend(check_in_use(trace));
    out.extend(check_edit_under_temporary(trace));
    out.extend(check_moves_between_mounts(trace));
    out.extend(check_mount_place_taken(trace));
    out.extend(check_held_edits(trace));
    out.extend(check_rights(trace));
    out.extend(check_moves_undone_unread(trace));
    out.extend(check_quota_retry_due(trace, cfg));
    out.extend(check_kept_out_of_unheld_folders(trace));
    out.extend(check_e2ee_refusals(trace));
    out.extend(check_mount_moves(trace));
    out.extend(check_mount_roots(trace));
    out.extend(crate::outcome::check_outcomes(trace));
    out
}

/// The lead's ruling of 2026-11-29 (`mount_place_taken`), judged from
/// the trees (the third review's finding 5: judged only while the engine
/// listed it, an engine that merged the person's folder into the arriving
/// mount, unlisted, passed): a folder the person made, with content of
/// their own, at the place where a mount arrived "is listed and left
/// untouched, and nothing in it is uploaded". Which folder takes a place
/// is `listing::place_taken`, the same rule the listing's truth reads, so
/// that exactly one of "listed" and "adopted" is accepted for each folder
/// (Q1).
///
/// - I3, at every request Hearth carried out (an upload or a write, a
///   move by its source or its target): none from a device whose disk,
///   as its engine held it when the step began, has such a folder, at a
///   path inside the mount the folder stands in the way of.
/// - I10, at every settled point: every such folder is listed
///   `mount_place_taken` on the device.
///
/// (What Hearth may lose by such a write is I1's, judged as for any
/// write.)
#[must_use]
pub fn check_mount_place_taken(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut history = History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        if let Some((dev, r)) = request(&step.event)
            && matches!(r.outcome, Outcome::Done | Outcome::AnswerLost)
            && let (Some(held), Some(spec)) = (trace.held(i, dev), trace.scenario.device(dev))
        {
            let sent: Vec<&str> = match &r.kind {
                RequestKind::Upload { path, .. } => vec![path],
                RequestKind::Write(w) => match &w.op {
                    WriteOp::Move(to) => vec![&w.path, to],
                    _ => vec![&w.path],
                },
                _ => Vec::new(),
            };
            let facts = Facts {
                device_name: dev,
                volume: spec.volume,
                device: held,
                server: &before.server,
                history: &history,
            };
            for (_, mount) in taken_places(&facts) {
                if from_the_mounts_own_folder(dev, &r.kind, mount, held, &before.server, &history) {
                    continue;
                }
                if let Some(p) = sent.iter().find(|p| is_within(&nfc_path(p), mount)) {
                    out.push(violation(
                        Guarantee::I3,
                        i,
                        Some(dev),
                        Some(p),
                        "nothing in a folder that takes a mount's place uploaded or written into the mount (mount_place_taken, the lead's ruling, 2026-11-29)".into(),
                        format!("{:?}", r.kind),
                    ));
                }
            }
        }
        history.note(&step.event, before, &step.after);
        if !matches!(step.event, Event::Settled) {
            continue;
        }
        for (name, d) in &step.after.devices {
            let Some(spec) = trace.scenario.device(name) else {
                continue;
            };
            let facts = Facts {
                device_name: name,
                volume: spec.volume,
                device: d,
                server: &step.after.server,
                history: &history,
            };
            for (folder, mount) in taken_places(&facts) {
                let at = ListedAt::Device(folder.clone());
                if d.listed.get(&at).map(|c| Reason::parse(c)) != Some(Reason::MountPlaceTaken) {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(name),
                        Some(&folder),
                        "a folder of the person's at a mount's place is listed mount_place_taken and left untouched (the lead's ruling, 2026-11-29)".into(),
                        format!("not listed so; the mount {mount:?} is there"),
                    ));
                }
            }
        }
    }
    out
}

/// The lead's ruling of 2026-12-04 (seed 28211; before it, seeds 14152
/// and 46119): "Holds keep names and moves, never unsent content, without
/// exception." A hold of a mount is the person's folder at a mount's
/// place, or a mount that waits for a place on this device; what Hearth
/// moved into the mount, and the mount's own folder where the device knew
/// it, wait behind it. An unsent edit behind such a hold is sent all the
/// same: to its entry, as a conflict copy beside it, or as a new file at
/// its last synced path. "So at a settled point an unsent edit that
/// exists on a device only is accepted in exactly two cases: listed on
/// the file under 3, or contract (p)'s `e2ee_required` folder."
///
/// I10, at every settled point, for every file of a device behind a hold
/// of a mount that holds an unsent edit ([`crate::listing::held_edits`],
/// which follows the file's item by Hearth's entries and finds the row
/// the edit went up as; a second file with the very bytes is no such
/// row): the file itself is listed `read_only_edit` (whether that is
/// true is [`check_i10`]'s business), or it is kept back for a reason of
/// its own that is no hold of a mount (a denied path, a file in use, a
/// name or path Hearth refuses: each listed on it by its own rule, the
/// ruling's point 6 for `in_use`).
///
/// And the ruling's point 4: "a file the person made, with no Hearth
/// entry yet, inside a folder Hearth moved into a mount this device does
/// not sync goes up as new in home at its path, the folder made new as
/// in point 1. It does not wait." A file of the disk that was never
/// synced, in a folder that points into a waiting mount (below its
/// root: the mount's own folder where the device knew it is the mount,
/// and what the person makes in it waits with the mount), is reported.
#[must_use]
pub fn check_held_edits(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut history = History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        history.note(&step.event, trace.before(i), &step.after);
        if !matches!(step.event, Event::Settled) {
            continue;
        }
        for (name, d) in &step.after.devices {
            let Some(spec) = trace.scenario.device(name) else {
                continue;
            };
            if d.root != RootState::Present {
                continue;
            }
            let facts = Facts {
                device_name: name,
                volume: spec.volume,
                device: d,
                server: &step.after.server,
                history: &history,
            };
            let listings = Listings::of(d);
            for (path, kind) in &d.tree.entries {
                let Some(content) = kind.hash() else { continue };
                if outside_sync(&d.tree, path, spec.volume) || listings.kept_back_for_itself(path) {
                    continue;
                }
                if let Some(edit) = crate::listing::held_edits(path, &facts).first() {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(name),
                        Some(path),
                        "an unsent edit behind a hold of a mount sent to its entry, as a conflict copy or as a new file at its last synced path, or the file listed read_only_edit (the lead's ruling, 2026-12-04: holds keep names and moves, never unsent content)".into(),
                        format!(
                            "the file holds {content}, its entry {} was last synced at {:?} with {}, no synced row is the edit's, and the file is not listed",
                            edit.entry, edit.row, edit.synced
                        ),
                    ));
                }
                if made_in_a_moved_folder(name, path, &listings, &facts) {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(name),
                        Some(path),
                        "a file the person made in a folder Hearth moved into a mount this device does not sync sent as new in home at its path (the lead's ruling, 2026-12-04, point 4)".into(),
                        format!(
                            "the file holds {content}, was never synced, and waits in a folder that stands for {:?}",
                            parent_path(&listings.to_hearth(path))
                        ),
                    ));
                }
            }
        }
    }
    out
}

/// Whether the device file at `path` is one its person made (no synced
/// row at the place it stands for, and none it ever stood for) in a
/// folder that stands, through a pointer, for a place below the root of
/// a mount that waits for a place: the ruling's point 4.
fn made_in_a_moved_folder(
    device: &str,
    path: &str,
    listings: &Listings<'_>,
    facts: &Facts<'_>,
) -> bool {
    let hearth = listings.to_hearth(path);
    let folder = parent_path(&hearth);
    hearth != nfc_path(path)
        && listings.in_waiting_mount(folder)
        && !listings.is_waiting_mount(folder)
        && facts.device.synced.id_at(&hearth).is_none()
        && facts.server.tree.id_at(&hearth).is_none()
        && facts.history.rows_when_moved(device, path).is_empty()
}

/// Sync-api 5.2, "What each operation needs": Hearth refuses a write its
/// mount's rights do not allow (403 `no_permission`, section 14) and
/// changes nothing. A write the trace records as carried out without
/// the right is the runner's Hearth at fault, or a trace that does not
/// say what happened: replace needs 2 (update); create a file or folder
/// 4 (create) on the target mount; delete 8 (delete); a move 8 on the
/// source's mount and 4 on the target's. Judged on Hearth as it was when
/// the write arrived.
#[must_use]
pub fn check_rights(trace: &Trace) -> Vec<Violation> {
    use crate::reconcile::perms;
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Event::Engine {
            device,
            action:
                EngineAction::Request(Request {
                    kind: RequestKind::Write(w),
                    outcome: Outcome::Done | Outcome::AnswerLost,
                }),
        } = &step.event
        else {
            continue;
        };
        let server = &trace.before(i).server;
        let lacks =
            |at: &str, bit: u8| server.mount_of(at).is_some_and(|(_, m)| m.perms & bit == 0);
        // The mount is that of the entry the write names, where Hearth
        // has it, not of the path the request recorded: the two differ
        // when someone moved the entry meanwhile (the seventh review's
        // note 7). A create has no entry yet, and is judged at its path.
        let at = w
            .entry
            .and_then(|id| server.tree.path_of(id))
            .map_or(w.path.as_str(), String::as_str);
        let missing = match &w.op {
            WriteOp::Replace => lacks(at, perms::UPDATE).then_some("update"),
            WriteOp::CreateFile | WriteOp::Mkdir => {
                lacks(&w.path, perms::CREATE).then_some("create")
            }
            WriteOp::DeleteFile | WriteOp::DeleteFolder => {
                lacks(at, perms::DELETE).then_some("delete")
            }
            // (And a move onto a file replaces it: "replaced by a move"
            // needs the right to delete there, sync-api 5.2.)
            WriteOp::Move(to) => {
                if lacks(at, perms::DELETE)
                    || (server.tree.get(&nfc_path(to)).is_some() && lacks(to, perms::DELETE))
                {
                    Some("delete")
                } else {
                    lacks(to, perms::CREATE).then_some("create")
                }
            }
        };
        if let Some(need) = missing {
            out.push(violation(
                Guarantee::Runner,
                i,
                Some(device),
                Some(&w.path),
                "a write its mount's rights do not allow refused 403 no_permission, nothing changed (sync-api 5.2)".into(),
                format!("{:?} carried out without the right to {need}", w.op),
            ));
        }
    }
    out
}

/// The lead's ruling of 2026-12-05 on R18 and R46: a person's move or
/// rename that Hearth refuses 403 `no_permission` while the rights the
/// device holds allow it is handled as a refused write: "the device
/// reads the mounts again at once, one read per refusal, and plans on
/// that answer"; rights confirmed gone, R18 as written (undone, or listed
/// `read_only_move`); rights there, sent again. The finding: the device
/// undoes such a move with no mounts request after the 403 (I10, as the
/// listing's twin in `untrue_listings`), or after a mounts answer that
/// gives the rights the move needs with no second 403 since (the move is
/// sent again then; a second 403 against rights just confirmed is undone
/// by R18). An undo is judged by where the item ends: engine steps that
/// take it from the move's target back to its source, in one step or by
/// way of other names (the ninth review's finding 4 (b)); a person's act
/// on the device in between makes it the person's.
///
/// And at every settled point, whatever the item is listed as (the ninth
/// review's finding 3: the rule bit only on `read_only_*` listings): no
/// such refusal of a device that is online with its root is still owed,
/// unread (the mounts read is owed) or confirmed (the write is owed
/// again). "Whatever the listing's name, an edit must not stay unsent for
/// good, and a move must not stay half-way, while the rights the device
/// was last told allow it and no second refusal came."
#[must_use]
pub fn check_moves_undone_unread(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut history = History::default();
    // Per (device, the refused move's source on Hearth, NFC), where on
    // the disk (NFC) the item is that an engine step took from the move's
    // target to another name than the source.
    let mut on_its_way: BTreeMap<(String, String), String> = BTreeMap::new();
    // The devices cut off from Hearth now (`fault <device> offline`): they
    // can read nothing and send nothing.
    let mut offline: BTreeSet<String> = BTreeSet::new();
    let why = |state: Option<RightsRefusal>| match state {
        Some(RightsRefusal::Unread) => Some("no mounts answer since the refusal"),
        Some(RightsRefusal::Confirmed) => Some(
            "the mounts answer since the refusal gives the rights the move needs, and no second refusal came",
        ),
        Some(RightsRefusal::Again) | None => None,
    };
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        note_offline(&mut offline, &step.event);
        if let Event::Person {
            side: Side::Device(d),
            ..
        } = &step.event
        {
            on_its_way.retain(|(dev, _), _| dev != d);
        }
        if let Event::Engine { device, .. } = &step.event
            && let (Some(b), Some(a)) = (before.device(device), step.after.device(device))
            && let DiskChange::Moved { from, to } = disk_change(&b.tree, &a.tree)
        {
            let listings = Listings::of(b);
            let hearth = |p: &str| listings.to_hearth(&nfc_path(p));
            let state = |p: &str| history.rights_refusal(device, &hearth(p));
            // Straight back: the same refusal stands at both places.
            let mut found = match (state(&from), state(&to)) {
                (here, there) if here == there => why(here),
                _ => None,
            };
            let way = on_its_way
                .iter()
                .find(|((d, _), at)| d == device && **at == nfc_path(&from))
                .map(|(key, _)| key.clone());
            if let Some(key) = way {
                // An item on its way from a refused move's target: back at
                // the source, or on to another name.
                on_its_way.remove(&key);
                if hearth(&to) == key.1 {
                    found = found.or_else(|| why(state(&to)));
                } else {
                    on_its_way.insert(key, nfc_path(&to));
                }
            } else if found.is_none() && why(state(&from)).is_some() {
                // It leaves an owed refused move's target for another name.
                let target = hearth(&from);
                let source = history.rights_refusals_owed(device).into_iter().find_map(
                    |(place, _, kind)| match kind {
                        RequestKind::Write(w) if place == target => match &w.op {
                            WriteOp::Move(to) if nfc_path(to) == target => Some(nfc_path(&w.path)),
                            _ => None,
                        },
                        _ => None,
                    },
                );
                if let Some(source) = source
                    && source != hearth(&to)
                {
                    on_its_way.insert((device.clone(), source), nfc_path(&to));
                }
            }
            if let Some(why) = found {
                out.push(violation(
                    Guarantee::I10,
                    i,
                    Some(device),
                    Some(&from),
                    "a move refused 403 no_permission against the rights the device holds is undone only after the mounts read again take the rights away, or a second 403 against rights just confirmed (the lead's ruling of 2026-12-05 on R18 and R46)".into(),
                    format!("moved back from {from:?} to {to:?}: {why}"),
                ));
            }
        }
        if matches!(step.event, Event::Settled) {
            out.extend(refusals_owed(i, &step.after, &history, &offline));
        }
        history.note(&step.event, before, &step.after);
    }
    out
}

/// The settled point's half of [`check_moves_undone_unread`]: at the
/// settled point `i` (`after`), each write refused 403 against the rights
/// held that a device online with its root still owes (a mounts read, or
/// the write again), whatever it lists.
fn refusals_owed(
    i: usize,
    after: &Snapshot,
    history: &History,
    offline: &BTreeSet<String>,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for (name, d) in &after.devices {
        if offline.contains(name) || d.root != RootState::Present {
            continue;
        }
        for (place, state, kind) in history.rights_refusals_owed(name) {
            // A move's refusal stands at both its places: judged once, at
            // its source.
            if let RequestKind::Write(w) = &kind
                && matches!(w.op, WriteOp::Move(_))
                && nfc_path(&w.path) != place
            {
                continue;
            }
            // Nothing is left to send where the person took the act back:
            // the device's item at the place is Hearth's, and a refused
            // move's target holds nothing of it (the tenth review's
            // finding 8, a false red). An engine's own undo is judged at
            // its step (`check_moves_undone_unread`).
            if taken_back(&kind, &place, d, &after.server.tree) {
                continue;
            }
            out.push(violation(
                Guarantee::I10,
                i,
                Some(name),
                Some(&place),
                "a write refused 403 no_permission against the rights the device holds: the mounts read at once, and the write sent again while the rights read allow it and no second refusal came, under whatever listing (the lead's rulings of 2026-12-05 on R46 and R18)".into(),
                format!(
                    "at a settled point the refusal is still {}",
                    if state == RightsRefusal::Unread {
                        "unread: no mounts answer since it"
                    } else {
                        "confirmed by the mounts answer, and the write not sent again"
                    }
                ),
            ));
        }
    }
    out
}

/// For [`refusals_owed`]: whether the write `kind` refused at `place`
/// (NFC) has nothing left to send at the settled point: the device holds
/// at the place what Hearth holds there (a folder with every file below
/// it, by place and content: another folder made at the old place takes
/// nothing back, the eleventh review's note 15), and for a move, nothing
/// at its target.
fn taken_back(kind: &RequestKind, place: &str, d: &DeviceView, hearth: &PathTree) -> bool {
    // The items at or below `p`, by their place below it, with their
    // contents (names outside sync left out: R16).
    let below = |tree: &PathTree, p: &str| -> BTreeMap<String, Option<Hash>> {
        tree.entries
            .iter()
            .filter(|(q, _)| is_within(&nfc_path(q), p) && !ignored_path(tree, q))
            .map(|(q, k)| (nfc_path(q)[p.len()..].to_string(), k.hash().cloned()))
            .collect()
    };
    let same = |p: &str| match (find_on_side(&d.tree, None, p), hearth.get(p)) {
        (Some(a), Some(b)) => {
            a.is_folder() == b.is_folder()
                && a.hash() == b.hash()
                && (!a.is_folder() || below(&d.tree, p) == below(hearth, p))
        }
        _ => false,
    };
    match kind {
        RequestKind::Write(w) => match &w.op {
            WriteOp::Move(to) => {
                same(place) && find_on_side(&d.tree, None, &nfc_path(to)).is_none()
            }
            _ => same(place),
        },
        RequestKind::Upload { .. } => same(place),
        _ => false,
    }
}

/// Keeps `offline` to the devices a `fault <device> offline` cut off from
/// Hearth and no `online` has brought back: they can read nothing and
/// send nothing, so what a settled point owes from a device is owed only
/// while it is online.
fn note_offline(offline: &mut BTreeSet<String>, event: &Event) {
    match event {
        Event::Fault {
            device,
            fault: FaultOp::Offline,
        } => {
            offline.insert(device.clone());
        }
        Event::Fault {
            device,
            fault: FaultOp::Online,
        } => {
            offline.remove(device);
        }
        _ => {}
    }
}

/// R46 with the lead's ruling on the simulator's seeds 21301 and 21545:
/// a quota listing that rests on a 507 the device received (for the item,
/// or for another upload of the owner's mount) is true "until its retry
/// is due", and the slow timer retries a quota refusal once a period
/// (`CheckConfig::slow_period_us`). At every settled point, of a device
/// online with its root: such a listing with no request for the item and
/// no upload into that mount for more than a period is a finding (I10;
/// the ninth review's finding 6: the model checked that a listed item is
/// retried at most once a period, never that it is retried at all). A
/// listing true because Hearth refuses there now is not judged here.
/// The same for a `denied` listing that rests on a denial that ended
/// (`History::denial_ended_at`).
#[must_use]
pub fn check_quota_retry_due(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut history = History::default();
    let mut offline: BTreeSet<String> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        note_offline(&mut offline, &step.event);
        if matches!(step.event, Event::Settled) {
            for (name, d) in &step.after.devices {
                if offline.contains(name) || d.root != RootState::Present {
                    continue;
                }
                let listings = Listings::of(d);
                for (at, code) in &d.listed {
                    // A `denied` listing true only by a denial that has
                    // ended: the read is due within a period too
                    // (`History::denial_ended_at`).
                    if Reason::parse(code) == Reason::Denied
                        && let ListedAt::Device(p) = at
                        && let Some(ended) = history.denial_ended_at(name, &nfc_path(p))
                        && step.after.time - ended > cfg.slow_period_us
                    {
                        out.push(violation(
                            Guarantee::I10,
                            i,
                            Some(name),
                            Some(p),
                            "a denied listing whose denial ended is true until the device reads the path again, within a period of the slow timer (R46; the lead's ruling of 2026-12-05 on a deny lifted at a settle)".into(),
                            format!(
                                "{at:?} listed as {code:?}, the denial ended {} s before",
                                (step.after.time - ended) / 1_000_000
                            ),
                        ));
                    }
                    if Reason::parse(code) != Reason::Refused("quota") {
                        continue;
                    }
                    let path = match at {
                        ListedAt::Device(p) => listings.to_hearth(&nfc_path(p)),
                        ListedAt::Hearth(p) => nfc_path(p),
                        ListedAt::Recovered(_) => continue,
                    };
                    let Some(tried) =
                        history.quota_listing_tried_at(name, &path, &step.after.server)
                    else {
                        continue;
                    };
                    if step.after.time - tried > cfg.slow_period_us {
                        out.push(violation(
                            Guarantee::I10,
                            i,
                            Some(name),
                            Some(at.path()),
                            "a quota listing that rests on a 507 is true until its retry is due: the item or an upload into the owner's mount tried again within a period of the slow timer (R46; the lead's ruling on seeds 21301 and 21545)".into(),
                            format!(
                                "{at:?} listed as {code:?}, last tried {} s before",
                                (step.after.time - tried) / 1_000_000
                            ),
                        ));
                    }
                }
            }
        }
        history.note(&step.event, trace.before(i), &step.after);
    }
    out
}

/// The lead's plan ruling of 2026-12-05 (seed 20983, and the folder's
/// case: "a FOLDER Hearth moves into a folder the device cannot hold
/// stays at its synced place with what is in it, listed `other_name`, its
/// contents syncing by identity"). Checked at every settled point: an
/// entry this device has a synced row of now, which Hearth has inside a folder the
/// device lists `device_refused` (it cannot hold that name), is held on
/// the device: some item of its disk stands for Hearth's path (through
/// its `other_name` pair). A device that took it away, under the folder's
/// listing alone (the model's reading before the ruling), is reported
/// (I8; the eighth review's note 6: only the file's case had a checker
/// companion, and the folder taken away with its file found nothing).
/// So is one inside a place the device lists `denied` on Hearth's side
/// (its disk denies the path): R42's point 4 holds for any place the
/// device cannot hold, "otherwise it stays where it is" (seed 64928 of
/// the spans on fa74156: sixty files the web moved into a folder at a
/// denied path were taken off the disk, and nothing was reported).
#[must_use]
pub fn check_kept_out_of_unheld_folders(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per device, every entry it has held a synced row of since its base
    // was last lost (a lost database, a replaced root its person accepted,
    // a restore): a device that drops its rows takes away nothing the
    // ruling keeps (the tenth review's finding 3: the rule asked only of
    // the rows held at the settled point).
    let mut ever: BTreeMap<String, BTreeSet<EntryId>> = BTreeMap::new();
    for (name, d) in &trace.start.devices {
        ever.entry(name.clone())
            .or_default()
            .extend(d.synced.ids.values().copied());
    }
    // The devices whose root was replaced and whose person has not yet
    // accepted it (R5: the base is lost at the acceptance).
    let mut replaced: BTreeSet<String> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                ever.remove(device);
            }
            Event::Fault {
                device,
                fault: FaultOp::RootReplaced,
            } => {
                replaced.insert(device.clone());
            }
            Event::Confirm { device } if replaced.remove(device) => {
                ever.remove(device);
            }
            // A restore's resync has no history either (R22, 6.8): every
            // device's rows are gone with it (seed 2530 of the spans on
            // 691ec56: the device sent its folder up as new, and Hearth's
            // item in the folder it cannot hold was read as one it had
            // synced and taken away).
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound) => ever.clear(),
            _ => {}
        }
        // A row counts from the step that writes it: one still held at
        // the step that lost the base (the confirmation of a replaced
        // root, a restore), which the engine drops at its next request,
        // is not synced again by being seen there (the simulator's seed
        // 20711 on a98d893: the rows the confirmation lost were still in
        // that step's snapshot and were read as synced afresh).
        let before = trace.before(i);
        for (name, d) in &step.after.devices {
            let had = before.device(name).map(|b| &b.synced.ids);
            ever.entry(name.clone()).or_default().extend(
                d.synced
                    .ids
                    .iter()
                    .filter(|(p, id)| had.is_none_or(|h| h.get(*p) != Some(*id)))
                    .map(|(_, id)| *id),
            );
        }
        if !matches!(step.event, Event::Settled) {
            continue;
        }
        let server = &step.after.server.tree;
        for (name, d) in &step.after.devices {
            if d.root != RootState::Present {
                continue;
            }
            let listings = Listings::of(d);
            let unheld = |p: &str| {
                let mut up = parent_path(p);
                while !up.is_empty() {
                    if matches!(
                        listings.hearth_reason(up),
                        Some(Reason::DeviceRefused(_) | Reason::Denied)
                    ) {
                        return true;
                    }
                    up = parent_path(up);
                }
                false
            };
            // (By the synced rows the device has held since its base was
            // last lost: after a replaced root (R5) or a lost database
            // there is no synced place to keep; the simulator's seed
            // 20711.)
            let synced = ever.get(name);
            for (path, id) in &server.ids {
                if !synced.is_some_and(|e| e.contains(id)) || !unheld(path) {
                    continue;
                }
                // Under an ignored name it is outside sync wherever it is:
                // the device keeps no copy, and Hearth holds the file (R21;
                // ruled 2026-12-22, seed 216075).
                if ignored_path(server, path) {
                    continue;
                }
                let held = d
                    .tree
                    .entries
                    .keys()
                    .any(|q| listings.to_hearth(&nfc_path(q)) == *path);
                if !held {
                    out.push(violation(
                        Guarantee::I8,
                        i,
                        Some(name),
                        Some(path),
                        "an item this device synced that Hearth moved into a folder it cannot hold stays at its synced place, listed other_name with Hearth's place (the lead's plan ruling, 2026-12-05)".into(),
                        "not on the device".into(),
                    ));
                }
            }
        }
    }
    out
}

/// The lead's ruling of 2026-12-04 on seed 21045, case (b): a mount this
/// device already syncs, which Hearth then moves to a place the person's
/// folder holds, "keeps its old place on the device, listed `other_name`
/// with Hearth's place, and its content syncs both ways by identity
/// through that pair ... I3 is not touched: nothing of the person's
/// folder ... enters the share." Whether the request `kind` of a device
/// that held `held` is such a sync of the mount at `mount` (Hearth's
/// path): the device has the mount's root as a synced row at another
/// place, and the request is the mount's own (the review of 2026-12-05,
/// its blocking finding: any entry the device had synced anywhere passed,
/// so a file of home the person moved into their own folder at the place
/// went into the share unreported):
///
/// - an upload sends what the device holds in the mount's folder at the
///   same place (or the file a conflict copy made on Hearth first is of,
///   3.7), with that content: the person's own file at the place sent
///   over the share's file of that name is not the mount's. Or it is an
///   edit of an entry the device synced elsewhere that Hearth has moved
///   into the mount: the person's edit goes to its entry (the sixth
///   review's finding 2);
/// - a move of an entry is the mount's own by where it is on the disk:
///   its synced row lies in the mount's folder (a move inside the share),
///   or the device holds, at the target's place in that folder, the file
///   its person moved there from that entry's synced place (the person
///   moved a file of home into the share's folder: "a move into the
///   share, sent with its edit"). A file the person moved into
///   their OWN folder at the place is theirs and is held with that
///   folder: sent as a move into the share Hearth has there, it is the
///   person's folder entering the share;
/// - any other write of an entry: its synced row lies in the mount's
///   folder, or Hearth has the entry in the mount already;
/// - a create: of what the device holds in that folder at the place.
fn from_the_mounts_own_folder(
    device: &str,
    kind: &RequestKind,
    mount: &str,
    held: &DeviceView,
    server: &ServerView,
    history: &History,
) -> bool {
    // The mount's own folder on the disk: where its root is synced, or,
    // where the device's rows already follow Hearth's move of the mount
    // while its folder stays at the old place (the simulator's
    // `outside-check/b-a-share-kept-at-its-old-place-*`), the folder the
    // device knows as the mount's root there.
    let row = server
        .tree
        .id_at(mount)
        .and_then(|root| held.synced.path_of(root))
        .cloned();
    // (Only a known folder still on the disk: without that condition the
    // first known place may be one gone from the disk, where every arm
    // that asks the disk finds nothing and only the rows of the mount's
    // own entries lie: a stricter reading, never a wider one. The tenth
    // review's mutant `known-any-place` finds no wrong run for that
    // reason.)
    let known = server.mounts.get(mount).and_then(|m| {
        history
            .known_folders_of(device, &m.id)
            .into_iter()
            .find(|p| p != mount && held.tree.get(p).is_some_and(Kind::is_folder))
    });
    let Some(end) = row.filter(|end| end.as_str() != mount).or(known) else {
        return false;
    };
    let end = &end;
    // The device's place of Hearth's path `p` in the mount, as the disk
    // spells it where it holds an item there (seed 48178 of the generator
    // at 1b0933a: HFS+ held the person's new `Café.txt` decomposed, and
    // Hearth's composed name found nothing at the place).
    let here = |p: &str| {
        let p = nfc_path(p);
        is_within(&p, mount).then(|| {
            let q = format!("{end}{}", &p[mount.len()..]);
            held.tree
                .entries
                .keys()
                .find(|k| nfc_path(k) == q)
                .cloned()
                .unwrap_or(q)
        })
    };
    // Whether the device's synced row of `entry` lies in the mount's own
    // folder on the disk.
    let row_in_the_mount = |entry: EntryId| {
        held.synced
            .path_of(entry)
            .is_some_and(|row| is_within(row, end))
    };
    // Whether Hearth has `entry` in the mount already.
    let in_the_mount_on_hearth = |entry: EntryId| {
        server
            .tree
            .path_of(entry)
            .is_some_and(|p| is_within(p, mount))
    };
    // The device's item in that folder which a create at Hearth's path
    // `p` sends: the one at the same place, or, for a conflict copy made
    // on Hearth first (3.7), the file beside it that the copy is of.
    let source = |p: &str| {
        let q = here(p)?;
        if held.tree.get(&q).is_some() {
            return Some(q);
        }
        let folder = parent_path(&q).to_string();
        held.tree
            .entries
            .keys()
            .find(|other| {
                parent_path(other) == folder
                    && crate::name::is_conflict_copy_of(base_name(&q), base_name(other), device)
            })
            .cloned()
    };
    match kind {
        RequestKind::Upload { path, entry, hash } => {
            // What the mount's folder holds at the place, with that
            // content (a new file, an edit of the mount's own, or a file
            // the person moved into the mount's folder: "a move into the
            // share, sent with its edit").
            source(path).is_some_and(|q| held.tree.hash_at(&q) == Some(hash))
                // Or the mount's own file, known by its entry, at its
                // synced row in the mount's own folder, kept there under
                // a name other than Hearth's (R10, R42: "the content ...
                // goes on syncing by identity"; seed 22128 of the proof
                // on 2d15e0e: the edit of the mount's `Team/n2` went up
                // to its entry, which Hearth had renamed `CON` and moved
                // with the mount, while the device's row stayed at `n2`).
                || entry.is_some_and(|e| {
                    held.synced.path_of(e).is_some_and(|row| {
                        is_within(row, end) && held.tree.hash_at(row) == Some(hash)
                    })
                })
                // Or an edit of an entry the device synced elsewhere that
                // Hearth has moved into the mount: the person's edit goes
                // to its entry there (the decision of 2026-12-04 on case
                // (b); the sixth review's finding 2), which is no content
                // of the person's folder entering the share.
                || entry.is_some_and(|e| !row_in_the_mount(e) && in_the_mount_on_hearth(e))
        }
        RequestKind::Write(w) => match (w.entry, &w.op) {
            // (The item at the target's place is that very entry's file,
            // which its person moved there from the entry's synced place:
            // the ninth review's finding 2, any item there passed a move
            // of any entry.)
            (Some(entry), WriteOp::Move(to)) => {
                row_in_the_mount(entry)
                    || here(to).is_some_and(|q| {
                        held.tree.get(&q).is_some()
                            && held.synced.path_of(entry).is_some_and(|row| {
                                history
                                    .earlier_places(device, &q)
                                    .iter()
                                    .any(|p| p != &nfc_path(&q) && *p == nfc_path(row))
                            })
                    })
            }
            (Some(entry), _) => row_in_the_mount(entry) || in_the_mount_on_hearth(entry),
            (None, _) => source(&w.path).is_some(),
        },
        _ => false,
    }
}

/// The device's folders that take a present mount's place
/// (`listing::place_taken`), each as the disk spells it, with the mount's
/// path.
fn taken_places<'f>(facts: &Facts<'f>) -> Vec<(String, &'f String)> {
    facts
        .server
        .mounts
        .keys()
        .filter(|m| !m.is_empty())
        .filter_map(|m| {
            let folder = facts
                .device
                .tree
                .entries
                .keys()
                .find(|q| nfc_path(q) == *m)?;
            crate::listing::place_taken(folder, facts).map(|mount| (folder.clone(), mount))
        })
        .collect()
}

/// Contracts (p) (Hearth 4a7f1208) and (q) (Hearth main cf74324b, feature
/// `policy-events`), and the lead's rulings on them: a create Hearth
/// refused 403 `e2ee_required` is "a refusal of that create alone". It is
/// not repeated in a loop (I7): the device retries it once on each policy
/// item of the home feed (6.6 rule 10: the person's effective policy
/// changed; in a trace, an `admin e2ee-required` step that changes it),
/// and once after a listing of the home mount (a resync that no event
/// before its cursor reaches: a lost database, a restore, an expired
/// cursor), and at no other time: not on the slow timer (6.7).
///
/// A device whose state database was lost has heard of no refusal until
/// one is answered to it again (ruled 2026-12-22): its create whose answer
/// was lost ([`Outcome::Failed`]) uses up no retry. Only that history:
/// refused, the database lost, sent, the answer lost, sent again. After a
/// refusal it did hear, a lost answer allows nothing.
///
/// - I7, at every create a device sends at a path Hearth refused it
///   `e2ee_required`: it is a retry one of those items allows, at most
///   one per item, unless its person acted at the folder or above it
///   since (a folder deleted and made again, or moved away and back, is a
///   new folder, and its create is new); an act inside it is no such act.
/// - I10, at every settled point: a folder so refused that is still on
///   the disk with nothing of that name on Hearth is listed
///   `e2ee_required` on the device, once, as the folder (the
///   lead: what is in it is held by that listing, and a listing inside it
///   is untrue, `listing`). Once the policy is lifted that listing is
///   untrue, and the folder must have synced (I8).
#[must_use]
pub fn check_e2ee_refusals(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // (device, the refused create's path in NFC) to the retries the feed
    // has allowed since; and every one refused in the run, to be listed
    // while it stays.
    let mut refused: BTreeMap<(String, String), usize> = BTreeMap::new();
    // Of those, the ones refused before the device lost its database and
    // not answered so since.
    let mut unheard: BTreeSet<(String, String)> = BTreeSet::new();
    let mut ever: BTreeSet<(String, String)> = BTreeSet::new();
    let mut policy_on = false;
    for (i, step) in trace.steps.iter().enumerate() {
        // A policy item, or a listing of home, allows each refused create
        // one more try (for one device, or for every device).
        let retry_for: Option<Option<&str>> = match &step.event {
            Event::Admin(AdminOp::E2eeRequired { on }) if *on != policy_on => {
                policy_on = *on;
                Some(None)
            }
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound | AdminOp::CursorExpire) => {
                Some(None)
            }
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => Some(Some(device.as_str())),
            _ => None,
        };
        if let Some(only) = retry_for {
            for ((dev, _), allowed) in &mut refused {
                if only.is_none_or(|d| d == dev) {
                    *allowed += 1;
                }
            }
        }
        if let Event::Fault {
            device,
            fault: FaultOp::DbDeleted,
        } = &step.event
        {
            unheard.extend(refused.keys().filter(|(dev, _)| dev == device).cloned());
        }
        if matches!(step.event, Event::Settled) && policy_on {
            out.extend(unlisted_refused_folders(i, &step.after, &ever));
        }
        if let Event::Person {
            side: Side::Device(d),
            act,
            applied: true,
        } = &step.event
        {
            // Only an act at the folder or above it makes it a new
            // folder (deleted and made again, moved away and back); an
            // act inside it (a new file, an edit, a copy out) leaves the
            // same folder, refused, and allows no retry: "Nothing else
            // retries these items" (6.6 rule 10; the fourth review's
            // finding 3, probes E and E2: an engine that retried at every
            // change inside passed).
            // (A copy leaves its source as it was: only its target can
            // make a folder anew.)
            let touched: Vec<String> = match act {
                Act::Copy { to, .. } => vec![nfc_path(to)],
                _ => act_paths(act).iter().map(|p| nfc_path(p)).collect(),
            };
            refused
                .retain(|(dev, path), _| dev != d || !touched.iter().any(|t| is_within(path, t)));
        }
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        let RequestKind::Write(w) = &r.kind else {
            continue;
        };
        if !matches!(w.op, WriteOp::Mkdir | WriteOp::CreateFile) {
            continue;
        }
        let key = (dev.to_string(), nfc_path(&w.path));
        if let Some(allowed) = refused.get_mut(&key) {
            if *allowed == 0 {
                out.push(violation(
                    Guarantee::I7,
                    i,
                    Some(dev),
                    Some(&w.path),
                    "a create refused e2ee_required is retried only once on each policy item of the feed or listing of home (contracts (p), (q), 6.6 rule 10)".into(),
                    format!("sent again: {:?}", w.op),
                ));
            } else if !(r.outcome == Outcome::Failed && unheard.contains(&key)) {
                *allowed -= 1;
            }
            if matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) {
                refused.remove(&key);
            }
        }
        // Made on Hearth at last: from here on an ordinary folder of
        // Hearth's, judged as any other, also after Hearth moves it away
        // (seed 17014: renamed on the web to a name the device cannot
        // hold, it was the end of a pair; its second shape: the person's
        // file made in it had ended the retry count first).
        if matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) {
            ever.remove(&key);
        }
        if r.outcome == Outcome::Refused(403, "e2ee_required".into()) {
            ever.insert(key.clone());
            unheard.remove(&key);
            refused.entry(key).or_insert(0);
        }
    }
    out
}

/// For [`check_e2ee_refusals`], at settled point `i` (`at`) while the
/// policy is on: each folder refused `e2ee_required` (`ever`) still on its
/// disk, with nothing of that name on Hearth, that is not listed so,
/// once, as the folder.
fn unlisted_refused_folders(
    i: usize,
    at: &Snapshot,
    ever: &BTreeSet<(String, String)>,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for (dev, path) in ever {
        let Some(d) = at.device(dev) else {
            continue;
        };
        let Some((spelled, _)) = d
            .tree
            .entries
            .iter()
            .find(|(q, k)| nfc_path(q) == *path && k.is_folder())
        else {
            continue;
        };
        // The name refusal wins (the lead, 2026-11-30, seeds 2963 and
        // 3576): a folder whose name Hearth refuses (13) is listed
        // `name_refused` and never sent; that listing's truth is the
        // listing checker's, not this rule's.
        if hearth_refuses_local(base_name(spelled)).is_some() {
            continue;
        }
        let listed = d.listed.get(&ListedAt::Device(spelled.clone()));
        if at.server.tree.get(path).is_none() && listed.map(String::as_str) != Some("e2ee_required")
        {
            out.push(violation(
                Guarantee::I10,
                i,
                Some(dev),
                Some(spelled),
                "a folder refused e2ee_required is kept and listed e2ee_required, once, as the folder (contract (p), the lead)".into(),
                format!("listed {listed:?}"),
            ));
        }
    }
    out
}

/// The paths a person's act names.
fn act_paths(act: &Act) -> Vec<&String> {
    match act {
        Act::Create { path, .. }
        | Act::Edit { path, .. }
        | Act::Mkdir { path }
        | Act::Delete { path }
        | Act::Retype { path, .. } => vec![path],
        Act::Rename { from, to } | Act::Copy { from, to } => vec![from, to],
    }
}

/// For [`check_mount_moves`]: one mount's change of path, as Hearth and
/// the devices held it when it moved.
struct MountMoved {
    /// The mount's identity (`MountView::id`).
    id: String,
    from: String,
    to: String,
    /// The devices whose synced tree held the mount's root at `from`.
    devices: BTreeSet<String>,
    /// The mount's entries then, each with its place below the root.
    entries: BTreeMap<EntryId, String>,
    /// The mount's files then: (place below the root, content).
    held: BTreeSet<(String, Hash)>,
}

/// The mounts that changed path between `before` and `after`: the same
/// identity at another place.
fn mounts_moved(before: &Snapshot, after: &Snapshot) -> Vec<MountMoved> {
    let mut moved = Vec::new();
    for (to, view) in &after.server.mounts {
        let Some((from, _)) = before.server.mount_by_id(&view.id) else {
            continue;
        };
        if to.is_empty() || from == to {
            continue;
        }
        let tree = &before.server.tree;
        let below = |p: &str| p[from.len()..].trim_start_matches('/').to_string();
        moved.push(MountMoved {
            id: view.id.clone(),
            from: from.clone(),
            to: to.clone(),
            devices: before
                .devices
                .iter()
                .filter(|(_, d)| {
                    d.synced.id_at(from).is_some() && d.synced.id_at(from) == tree.id_at(from)
                })
                .map(|(name, _)| name.clone())
                .collect(),
            entries: tree
                .ids
                .iter()
                .filter(|(p, _)| is_within(p, from))
                .map(|(p, id)| (*id, below(p)))
                .collect(),
            held: tree
                .entries
                .iter()
                .filter(|(p, _)| is_within(p, from))
                .filter_map(|(p, k)| k.hash().map(|h| (below(p), h.clone())))
                .collect(),
        });
    }
    moved
}

/// For [`check_mount_moves`]: where `device`'s item of `entry`, an entry
/// of the moved mount `m`, is on its disk, below the mount's old or new
/// place (the path below it): where the device's synced row of the entry
/// is, or, for an entry it has no row of, Hearth's place of it when the
/// mount moved. None for an entry not in the mount when it moved, and for
/// a row elsewhere. (Seed 48541 of the generator at 1b0933a: another
/// device swapped two names in the mount, so the entry this device's
/// person deleted stood on Hearth at the name of a file this disk still
/// held.)
fn moved_item_place(
    before: &Snapshot,
    device: &str,
    entry: EntryId,
    m: &MountMoved,
) -> Option<String> {
    let on_hearth = m.entries.get(&entry)?;
    let Some(row) = before.device(device).and_then(|d| d.synced.path_of(entry)) else {
        return Some(on_hearth.clone());
    };
    let row = nfc_path(row);
    [&m.from, &m.to]
        .into_iter()
        .find(|top| is_within(&row, top))
        .map(|top| row[top.len()..].trim_start_matches('/').to_string())
}

/// Contract (o), sync-api 4: "A mount's path, once placed, stays until
/// the person moves it", and a mount found on a home entry's name "is
/// moved to the next free numbered name, which a client sees as any
/// change of a mount's path" (the third review's finding 8). A device
/// follows: it renames its folder, and nothing of the mount is deleted on
/// Hearth or sent into it again. Judged from a mount's change of path
/// (the same identity, `MountView::id`, at another place between two
/// snapshots) to the next settled point, for every device whose synced
/// tree held the mount's root at its old place, at every request Hearth
/// carried out:
///
/// - no delete of an entry that was inside the mount when it moved, while
///   the disk still has its item (where the device's synced row of the
///   entry is, below the mount's old place or the new; by Hearth's place
///   only for an entry it has no row of), at the old place or the new (I1: the
///   person's own delete in it is theirs, and so is a change of kind: a
///   path the person deleted or retyped since the last settled point,
///   before the move or after it, holds no item of the mount's any more,
///   whatever stands there now; seed 3764; and so is one from before it
///   that the device still held back at it, seeds 27879 and 43461);
/// - no upload of a new file into the mount's new place, while the mount
///   is still there, with a content the mount held at that very place
///   below its root when it moved (I9: a second copy of what it already
///   holds). A restore that puts the mount back where it was before the
///   move (R22) makes that place home's again, and what the device sends
///   there goes into home, not into the mount (seed 38581); and the
///   restore's own change of the mount's path is no move to follow (the
///   resync without history judges what is sent there).
///
/// That the device's folder is at the new place at the settled point is
/// I8's.
#[must_use]
pub fn check_mount_moves(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut moved: Vec<MountMoved> = Vec::new();
    // Per device, the paths (in NFC) its person deleted or retyped since
    // the last settled point.
    let mut gone: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        match &step.event {
            Event::Settled => {
                moved.clear();
                // A delete or change of kind the device still holds back
                // outlives the settled point, as in
                // `check_folder_deletes` (seed 32831): the change only
                // waits (seeds 27879 and 43461: the person deleted the
                // mount's folder and made a folder of their own at its
                // place, probe C; the delete waited, listed, until Hearth
                // moved the mount away and freed the place).
                for (d, paths) in &mut gone {
                    let after = step.after.device(d);
                    paths.retain(|p| {
                        after
                            .and_then(|v| v.synced.id_at(p))
                            .is_some_and(|id| held_back(after, id))
                    });
                }
                continue;
            }
            Event::Person {
                side: Side::Device(d),
                act: Act::Delete { path } | Act::Retype { path, .. },
                applied: true,
            } => {
                gone.entry(d.as_str()).or_default().insert(nfc_path(path));
            }
            _ => {}
        }
        // (A restore's change of a mount's path is no move to follow: it
        // takes Hearth back, the device resyncs without history (R22,
        // MQ10), and what it sends there is judged as such. Seed 38581
        // again, once the stand-in followed the restored mount with its
        // known folder: the person's file made before the backup's mount
        // move went up into the restored mount, which no longer held it.)
        if !matches!(
            step.event,
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound)
        ) {
            moved.extend(mounts_moved(before, &step.after));
        }
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        if !matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        let Some(disk) = before.device(dev).map(|d| &d.tree) else {
            continue;
        };
        let persons_gone = gone.get(dev);
        let on_disk = |top: &str, rel: &str| {
            let want = if rel.is_empty() {
                top.to_string()
            } else {
                format!("{top}/{rel}")
            };
            disk.entries.keys().any(|q| nfc_path(q) == want)
                && !persons_gone.is_some_and(|g| g.iter().any(|q| is_within(&want, q)))
        };
        for m in moved.iter().filter(|m| m.devices.contains(dev)) {
            match &r.kind {
                RequestKind::Write(w)
                    if matches!(w.op, WriteOp::DeleteFile | WriteOp::DeleteFolder) =>
                {
                    if let Some(rel) = w.entry.and_then(|e| moved_item_place(before, dev, e, m))
                        && (on_disk(&m.from, &rel) || on_disk(&m.to, &rel))
                    {
                        out.push(violation(
                            Guarantee::I1,
                            i,
                            Some(dev),
                            Some(&w.path),
                            "a mount that moved is followed: nothing in it deleted on Hearth (contract (o))".into(),
                            format!("{:?} of an entry of the mount that moved from {:?} to {:?}", w.op, m.from, m.to),
                        ));
                    }
                }
                RequestKind::Upload {
                    path,
                    entry: None,
                    hash,
                } if is_within(&nfc_path(path), &m.to)
                    && before
                        .server
                        .mounts
                        .get(&m.to)
                        .is_some_and(|v| v.id == m.id) =>
                {
                    let rel = nfc_path(path)[m.to.len()..]
                        .trim_start_matches('/')
                        .to_string();
                    if m.held.contains(&(rel, hash.clone())) {
                        out.push(violation(
                            Guarantee::I9,
                            i,
                            Some(dev),
                            Some(path),
                            "a mount that moved is followed: nothing of it sent into it again (contract (o))".into(),
                            format!("{hash} uploaded as a new file; the mount held it there when it moved from {:?}", m.from),
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Contract 5.2: "A mount's root entry cannot be moved, renamed, deleted
/// or replaced through this API (403 `mount_root`)". The lead
/// (2026-12-02): a mount's folder the person deletes on the device, or
/// makes a file, is never sent to Hearth; the device lists the mount
/// `mount_root_missing`. So any write a device sends, whatever Hearth
/// answered, that deletes or moves the root entry of a mount Hearth has
/// before the step, or moves another entry onto a mount's place, is a
/// write the device must not make (I3). And at every settled point such
/// a mount is listed `mount_root_missing`, once, at its root's place on
/// Hearth (I10).
#[must_use]
pub fn check_mount_roots(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut history = History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        history.note(&step.event, trace.before(i), &step.after);
        // At a settled point the mount whose folder a device's person
        // removed is listed `mount_root_missing` there, once, as its root
        // (I10; the lead, 2026-12-02).
        if matches!(step.event, Event::Settled) {
            for (name, d) in &step.after.devices {
                for (place, m) in &step.after.server.mounts {
                    if !place.is_empty()
                        && history.root_missing(name, &m.id)
                        && d.listed
                            .get(&ListedAt::Hearth(place.clone()))
                            .map(String::as_str)
                            != Some("mount_root_missing")
                    {
                        out.push(violation(
                            Guarantee::I10,
                            i,
                            Some(name),
                            Some(place),
                            "a mount whose folder the person removed is listed mount_root_missing (the lead, 2026-12-02)".into(),
                            format!("listed {:?}", d.listed.get(&ListedAt::Hearth(place.clone()))),
                        ));
                    }
                }
            }
        }
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        let RequestKind::Write(w) = &r.kind else {
            continue;
        };
        let server = &trace.before(i).server;
        let root_of = |place: &String| {
            (!place.is_empty())
                .then(|| server.tree.id_at(place))
                .flatten()
        };
        let roots: BTreeSet<EntryId> = server.mounts.keys().filter_map(root_of).collect();
        let at_root = w.entry.is_some_and(|e| roots.contains(&e))
            && matches!(
                w.op,
                WriteOp::DeleteFile | WriteOp::DeleteFolder | WriteOp::Move(_)
            );
        let onto_root = match &w.op {
            WriteOp::Move(to) => {
                let to = nfc_path(to);
                !to.is_empty()
                    && server.mounts.contains_key(&to)
                    && w.entry != server.tree.id_at(&to)
            }
            _ => false,
        };
        if at_root || onto_root {
            out.push(violation(
                Guarantee::I3,
                i,
                Some(dev),
                Some(&w.path),
                "a mount's root is never deleted, moved or replaced (contract 5.2, 403 mount_root; the lead, 2026-12-02)".into(),
                format!("{:?} sent for {:?}", w.op, w.path),
            ));
        }
    }
    out
}

/// Plan 4.3 (Hearth main 79c1a8ac): "Inside the primary store (home, team
/// folders, shares) a move across a mount boundary is one move by id,
/// carrying both mounts' epochs, so the item keeps its id, shares and
/// versions (3.4; the contract's 9.5). Only to or from external storage
/// is it a copy and a delete, by hash." A mount is external storage only
/// by its contract kind, `external` or `remote` (`MountView::kind`),
/// never by its `trash` or `versions` (the lead's ruling). Checked at
/// every write Hearth carried out:
/// - a move whose source and target are in two mounts of the primary
///   store names both mounts' epochs, where the device sends epochs at
///   all (contract (l)). Also where another device or the web moved the
///   entry to a further mount meanwhile: Hearth refuses a move planned
///   before that (a file's etag is new; a folder's number counts only in
///   the storage whose epoch is named, changelog (x)), so one it carried
///   out undid a change of Hearth's nobody had heard of (seeds 20701 and
///   217183: Hearth is the source of truth, the owner, 2026-12-06);
/// - a move by id to or from external storage is reported: there it is a
///   copy and a delete;
/// - an entry the device's person moved across two mounts of the primary
///   store since the last settled point (the synced rows at and below the
///   item's old place) is not deleted on Hearth by that device while that
///   mount is there: the move by id was due. (A later delete or change of
///   kind by that person ends this for the device. A row whose item the
///   person deleted or made another kind before the move, since the last
///   settled point, moved nowhere, whatever new item stands at its path
///   now: seed 1544. And a move to a name outside sync is none: R21
///   part 2 deletes the item on Hearth; seeds 12350, 15233. The item is
///   followed through its person's later moves, and one of them to a
///   name outside sync ends this too: seed 3630.)
// One pass over the trace, each of the rules above beside what it reads.
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn check_moves_between_mounts(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per device, the entries its person moved across primary mounts,
    // each with the mount it went to and where the person's moves have
    // put it on the disk since (in NFC).
    let mut moved: BTreeMap<String, BTreeMap<EntryId, (String, String)>> = BTreeMap::new();
    // Per device, the paths (in NFC) its person deleted or made another
    // kind since the last settled point: a row there stands for an item
    // that is gone.
    let mut gone: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        let mount = |p: &str| {
            before
                .server
                .mount_of(&nfc_path(p))
                .map(|(m, v)| (m.clone(), v.clone()))
        };
        match &step.event {
            Event::Settled => {
                moved.clear();
                gone.clear();
            }
            Event::Person {
                side: Side::Device(d),
                act: Act::Rename { from, to },
                applied: true,
            } => {
                let out_of_sync = moved_out_of_sync(trace, &step.after, d, to);
                if let Some(items) = moved.get_mut(d.as_str()) {
                    follow_moved_items(items, from, to, out_of_sync);
                }
                if let (Some((a, va)), Some((b, vb))) = (mount(from), mount(to))
                    && a != b
                    && !out_of_sync
                    && !crate::scenario::is_external_kind(&va.kind)
                    && !crate::scenario::is_external_kind(&vb.kind)
                    && let Some(dv) = before.device(d)
                {
                    let (from_n, to_n) = (nfc_path(from), nfc_path(to));
                    let rows = rows_moved_with(dv, from, gone.get(d.as_str()));
                    moved.entry(d.clone()).or_default().extend(
                        rows.into_iter().map(|(id, p)| {
                            (id, (b.clone(), format!("{to_n}{}", &p[from_n.len()..])))
                        }),
                    );
                }
            }
            Event::Person {
                side: Side::Device(d),
                act: Act::Delete { path } | Act::Retype { path, .. },
                applied: true,
            } => {
                moved.remove(d);
                gone.entry(d.clone()).or_default().insert(nfc_path(path));
            }
            _ => {}
        }
        let Some((device, w)) = carried_write(&step.event) else {
            continue;
        };
        match &w.op {
            WriteOp::Move(dest) => {
                let (Some((a, va)), Some((b, vb))) = (mount(&w.path), mount(dest)) else {
                    continue;
                };
                // (Moving a mount's own folder renames the mount, R30.)
                if a == b || nfc_path(&w.path) == a {
                    continue;
                }
                if crate::scenario::is_external_kind(&va.kind)
                    || crate::scenario::is_external_kind(&vb.kind)
                {
                    out.push(violation(
                        Guarantee::I3,
                        i,
                        Some(device),
                        Some(&w.path),
                        "a move to or from external storage is a copy and a delete, by hash (plan 4.3)".into(),
                        format!("a move by id from mount {a:?} ({}) to {b:?} ({})", va.kind, vb.kind),
                    ));
                } else if let Some(epochs) = &w.epochs
                    && !(epochs.contains(&va.epoch) && epochs.contains(&vb.epoch))
                {
                    out.push(violation(
                        Guarantee::I3,
                        i,
                        Some(device),
                        Some(&w.path),
                        "a move between two mounts of the primary store carries both mounts' epochs (plan 4.3)".into(),
                        format!("epochs {epochs:?}, the mounts' {:?} and {:?}", va.epoch, vb.epoch),
                    ));
                }
            }
            WriteOp::DeleteFile | WriteOp::DeleteFolder => {
                out.extend(deleted_after_a_move(
                    i,
                    device,
                    w,
                    moved.get(device),
                    before,
                ));
            }
            _ => {}
        }
    }
    out
}

/// For [`check_moves_between_mounts`]: the person's move of `from` to `to`
/// on a device, applied to the items it moved across mounts (each with
/// the mount it went to and its place on the disk). An item it moves to a
/// name outside sync (`out_of_sync`) leaves sync: its delete on Hearth is
/// R21's, part 2, whatever mount it is in (seed 3630: `Club/n5` back to
/// `d1/n5`, sent by id, then renamed `d1/Thumbs.db`). Any other is
/// followed to its new place.
fn follow_moved_items(
    items: &mut BTreeMap<EntryId, (String, String)>,
    from: &str,
    to: &str,
    out_of_sync: bool,
) {
    let (from, to) = (nfc_path(from), nfc_path(to));
    items.retain(|_, (_, at)| !(out_of_sync && is_within(at, &from)));
    for (_, at) in items.values_mut() {
        if is_within(at, &from) {
            *at = format!("{to}{}", &at[from.len()..]);
        }
    }
}

/// The finding of a delete on Hearth, at step `i` by `device`, of an
/// entry its person moved across two mounts of the primary store
/// (`moved`, each entry with the mount it went to): the move by id was
/// due (plan 4.3). Not where the mount it went to has left since: the
/// item is then out of sync, and its delete on Hearth is R6's.
fn deleted_after_a_move(
    i: usize,
    device: &str,
    w: &Write,
    moved: Option<&BTreeMap<EntryId, (String, String)>>,
    before: &Snapshot,
) -> Option<Violation> {
    let id = w.entry?;
    let (to, _) = moved?.get(&id)?;
    before.server.mounts.contains_key(to).then(|| {
        violation(
            Guarantee::I3,
            i,
            Some(device),
            Some(&w.path),
            "a move between two mounts of the primary store is one move by id, so the item keeps its id, shares and versions (plan 4.3)".into(),
            format!("entry {id}, which its person moved to another mount, deleted on Hearth"),
        )
    })
}

/// Whether a person's move to `to` on device `d` took the item out of
/// sync (a name outside sync on `to`, in the disk after the move): its
/// delete on Hearth is then R21's, part 2, and no move by id is due
/// (seeds 12350, 15233 and others).
fn moved_out_of_sync(trace: &Trace, after: &Snapshot, d: &str, to: &str) -> bool {
    after.device(d).is_some_and(|da| {
        trace
            .scenario
            .device(d)
            .is_some_and(|spec| outside_sync(&da.tree, to, spec.volume))
    })
}

/// The synced rows (their entry ids and paths, in NFC) a person's move
/// of `from` on the device `dv` takes along: the rows at and below it of what the disk
/// holds there. A row whose item its person already deleted (its delete
/// still to be sent) moved nowhere (seed 3430), and so does one at or
/// below a path in `gone`, which the person deleted or made another kind
/// since the last settled point, whatever new item stands there now
/// (seed 1544).
fn rows_moved_with(
    dv: &DeviceView,
    from: &str,
    gone: Option<&BTreeSet<String>>,
) -> Vec<(EntryId, String)> {
    let from = nfc_path(from);
    let on_disk: BTreeSet<String> = dv.tree.entries.keys().map(|p| nfc_path(p)).collect();
    dv.synced
        .ids
        .iter()
        .filter(|(p, _)| {
            is_within(p, &from)
                && on_disk.contains(*p)
                && !gone.is_some_and(|g| g.iter().any(|q| is_within(p, q)))
        })
        .map(|(p, id)| (*id, p.clone()))
        .collect()
}

/// sync.md 3.10, "File in use" (Hearth main c609e721): "A retry never
/// writes a download into a file in use (I2)." Checked at every engine
/// step: a file the disk reports in use (`fault <device> in-use`, until
/// `in-use-end`) keeps its content at its path; what its engine puts
/// there instead is reported, and so is an engine step that takes the
/// file away or moves it (the disk refuses both: `DiskRefused` is the
/// trace's word for that). Which files are in use, and from when to
/// when, is [`InUseWatch`]'s. (The fault refuses writes only: R27 reads a
/// file in use as read, [`Unreadable`].)
/// (The listing "in use", after two failures in a row, is judged with
/// the other listings: [`crate::listing`].)
#[must_use]
pub fn check_in_use(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut watch = InUseWatch::default();
    for (i, step) in trace.steps.iter().enumerate() {
        for (device, path, held, was, now) in watch.note(&step.event, trace.before(i), &step.after)
        {
            match &now {
                None if was.is_some() => out.push(violation(
                    Guarantee::I2,
                    i,
                    Some(&device),
                    Some(&path),
                    "an engine never takes away or moves a file in use: the disk refuses it (3.10, I2)".into(),
                    "the file in use left its path at this engine step".into(),
                )),
                // Its content changed, at once or after the file
                // was moved aside (probe p6).
                Some(h) if *h != held && was != now => out.push(violation(
                    Guarantee::I2,
                    i,
                    Some(&device),
                    Some(&path),
                    "a retry never writes a download into a file in use (3.10, I2)".into(),
                    format!("its content went from {held:?} to {h:?}"),
                )),
                _ => {}
            }
        }
    }
    out
}

/// The files each device's disk reports in use (3.10), step by step: one
/// rule for every checker that asks (I2's [`check_in_use`] and R27's
/// unread files in [`check_i3`]; seeds 547, 9767, 31185 and 22 others of
/// the proof on 2d15e0e, where R27 kept a fault's path as unread that
/// held no file, or after the person had moved the file away).
///
/// Invariants: a watch starts only at an `in-use` fault on a path where
/// the disk has a file (docs/model-needs.md: "only a file the disk has at
/// that path can be (at a path with none the fault does nothing)"; a
/// root that is away has none); it ends only at `in-use-end` (named by
/// the path it has now or the one its fault named) or at a step that is
/// not the engine's leaving no file there (the person's delete or move:
/// seed 2561; a root that is away hides its disk, the file is not gone),
/// never at an engine step: an engine that first moves the file to its
/// temporary name and then puts the download there changes the content
/// of a file in use in two steps (the third review's finding 11, probe
/// p6). A move of a folder above it by the engine takes the file along
/// untouched, and the watch follows it (the simulator's seed 21973).
/// What another hand writes there (the person's edit) is what the file
/// in use holds from then on.
#[derive(Default)]
struct InUseWatch {
    /// (Device, the file's path in NFC) to the content it holds while in
    /// use, the path its fault named, and the file's path as the disk
    /// spells it (`listing::file_in_use_spelled`; seed 59779: another
    /// name of the same NFC path is another file, never in use by this
    /// fault).
    at: BTreeMap<(String, String), (Hash, String, String)>,
}

/// What an engine step did to one file in use: its device, its path
/// before the step, the content it holds in use, and the content at its
/// path before and after the step (after a move of a folder above it, at
/// the path it was taken to).
type InUseSeen = (String, String, Hash, Option<Hash>, Option<Hash>);

impl InUseWatch {
    /// Takes in one step (`before` and `after` its snapshots) and returns
    /// what an engine step did to the files in use of its device.
    fn note(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) -> Vec<InUseSeen> {
        let mut seen = Vec::new();
        let engine = engine_device(event);
        match event {
            // Only a file the disk has can be in use.
            Event::Fault {
                device,
                fault: FaultOp::InUse(path),
            } => {
                let held = before.device(device).and_then(|d| {
                    let spelled = crate::listing::file_in_use_spelled(&d.tree, path)?;
                    Some((d.tree.hash_at(&spelled)?.clone(), spelled))
                });
                if let Some((h, spelled)) = held {
                    let path = nfc_path(path);
                    self.at
                        .insert((device.clone(), path.clone()), (h, path, spelled));
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::InUseEnd(path),
            } => {
                let end = nfc_path(path);
                self.at.retain(|(d, at), (_, named, _)| {
                    !(d == device && (*at == end || *named == end))
                });
            }
            Event::Engine { device, .. } => {
                if let (Some(b), Some(a)) = (before.device(device), after.device(device))
                    && a.root == RootState::Present
                {
                    // (As the disk spells them: the file is followed by its
                    // own spelling, its NFC path with it.)
                    let moved = match disk_change(&b.tree, &a.tree) {
                        DiskChange::Moved { from, to } => Some((from, to)),
                        _ => None,
                    };
                    let mut followed = BTreeMap::new();
                    for ((d, path), (held, named, spelled)) in std::mem::take(&mut self.at) {
                        if d != *device {
                            followed.insert((d, path), (held, named, spelled));
                            continue;
                        }
                        let now_spelled = match &moved {
                            Some((from, to)) if is_within(&spelled, from) && spelled != *from => {
                                format!("{to}{}", &spelled[from.len()..])
                            }
                            _ => spelled.clone(),
                        };
                        let (was, now) = (
                            b.tree.hash_at(&spelled).cloned(),
                            a.tree.hash_at(&now_spelled).cloned(),
                        );
                        seen.push((d.clone(), path, held.clone(), was, now));
                        followed.insert((d, nfc_path(&now_spelled)), (held, named, now_spelled));
                    }
                    self.at = followed;
                }
            }
            _ => {}
        }
        self.at.retain(|(device, _), (held, _, spelled)| {
            if engine == Some(device.as_str()) {
                return true;
            }
            let Some(d) = after.device(device) else {
                return false;
            };
            if d.root != RootState::Present {
                return true;
            }
            match d.tree.hash_at(spelled).cloned() {
                Some(h) => {
                    *held = h;
                    true
                }
                None => false,
            }
        });
        seen
    }
}

/// The trace as the checks other than [`check_local_picture`] read it:
/// an engine step in which the root went (it began with the root there
/// and ended with it missing, `fault root-vanish-at`) and that sent no
/// request is read as the root's going, a `fault root-vanish` at that
/// very place in the run, so that its disk leaving sight is never taken
/// for the engine's removal of everything on it (I1, I2, I10, I12, the
/// guard). Its step index is unchanged. A step that also sent a request
/// stays an engine step, and the runner is reported for it
/// ([`check_root_goes_alone`]).
fn root_goes_as_fault(trace: &Trace) -> std::borrow::Cow<'_, Trace> {
    let gone: Vec<(usize, String)> = trace
        .steps
        .iter()
        .enumerate()
        .filter_map(|(i, step)| match &step.event {
            Event::Engine { device, action } if !matches!(action, EngineAction::Request(_)) => {
                root_went(trace, i, device).then(|| (i, device.clone()))
            }
            _ => None,
        })
        .collect();
    if gone.is_empty() {
        return std::borrow::Cow::Borrowed(trace);
    }
    let mut out = trace.clone();
    for (i, device) in gone {
        out.steps[i].event = Event::Fault {
            device,
            fault: FaultOp::RootVanish,
        };
    }
    std::borrow::Cow::Owned(out)
}

/// Whether step `i` began with `device`'s root there and ended with it
/// missing.
fn root_went(trace: &Trace, i: usize, device: &str) -> bool {
    trace
        .before(i)
        .device(device)
        .is_some_and(|b| b.root == RootState::Present)
        && trace.steps[i]
            .after
            .device(device)
            .is_some_and(|a| a.root == RootState::Missing)
}

/// The runner's rule of docs/model-needs.md: an engine step in which the
/// root goes sends no request (the root goes at a disk call; a request
/// is a step of its own). Judged otherwise, its disk leaving sight would
/// read as the engine's work.
#[must_use]
pub fn check_root_goes_alone(trace: &Trace) -> Vec<Violation> {
    trace
        .steps
        .iter()
        .enumerate()
        .filter_map(|(i, step)| match &step.event {
            Event::Engine {
                device,
                action: EngineAction::Request(_),
            } if root_went(trace, i, device) => Some(violation(
                Guarantee::Runner,
                i,
                Some(device),
                None,
                "the root goes only in an engine step that sends no request (docs/model-needs.md)"
                    .into(),
                "it went in a step with a request".into(),
            )),
            _ => None,
        })
        .collect()
}

/// I6 for the engine's local picture, at every engine step of the run:
/// see [`local_picture_kept`].
#[must_use]
pub fn check_local_picture(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        if let Some(b) = trace.before(i).device(dev) {
            out.extend(local_picture_kept(i, dev, b, step.after.device(dev)));
        }
    }
    out
}

/// I6 for the engine's local picture (`DeviceView::local_view`, its local
/// tree): in an engine step that begins or ends with the root missing,
/// nothing the engine saw is dropped from it, except what the disk no
/// longer held when the step began with the root there (the person's
/// delete or move before the step, seen by its scan before the root
/// went). A root that vanished during a scan (`fault root-vanish-at`)
/// read as empty drops everything: "the person deleted everything".
fn local_picture_kept(
    i: usize,
    device: &str,
    b: &crate::trace::DeviceView,
    a: Option<&crate::trace::DeviceView>,
) -> Vec<Violation> {
    let Some(a) = a else {
        return Vec::new();
    };
    if b.root != RootState::Missing && a.root != RootState::Missing {
        return Vec::new();
    }
    b.local_view
        .entries
        .keys()
        .filter(|p| a.local_view.get(p).is_none())
        .filter(|p| b.root != RootState::Present || b.tree.get(p).is_some())
        .map(|p| {
            violation(
                Guarantee::I6,
                i,
                Some(device),
                Some(p),
                "nothing the engine saw is dropped from its local picture in a step that begins or ends with the root missing".into(),
                format!("dropped (the root {:?} to {:?})", b.root, a.root),
            )
        })
        .collect()
}

/// sync.md 3.7 steps 4 and 5 (I2: "Before a replace the old file is held
/// and compared; if it differs it is kept"), for a program's write into
/// a file under its temporary name (`fault <device> edit-after-rename`).
/// The content written is the person's from the fault on. At each engine
/// step that takes it out of the device's temporary place it must be at
/// a real name of that device after the step (back at its name, or a
/// conflict copy) or in `recovered/`; and no settled point finds it
/// still there. (Its loss everywhere is I1's as well.)
#[must_use]
pub fn check_edit_under_temporary(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // (device, content) of every program's write the run has set.
    let mut written: BTreeSet<(&str, &Hash)> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Fault {
                device,
                fault: FaultOp::EditAfterRename(_, content),
            } => {
                written.insert((device.as_str(), content));
            }
            Event::Settled => {
                for (device, content) in &written {
                    if step
                        .after
                        .device(device)
                        .is_some_and(|d| d.temporary.contains(*content))
                    {
                        out.push(violation(
                            Guarantee::I2,
                            i,
                            Some(device),
                            None,
                            format!("content {content}, written under a temporary name, kept at a real name by the settled point (3.7 step 5)"),
                            "still under the temporary name".into(),
                        ));
                    }
                }
            }
            _ => {}
        }
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let (Some(b), Some(a)) = (trace.before(i).device(dev), step.after.device(dev)) else {
            continue;
        };
        for (device, content) in &written {
            if *device != dev || !b.temporary.contains(*content) || a.temporary.contains(*content) {
                continue;
            }
            if !a.tree.holds(content) && !a.recovered.contains(*content) {
                out.push(violation(
                    Guarantee::I2,
                    i,
                    Some(dev),
                    None,
                    format!("content {content}, written under a temporary name after the engine's move, found by the compare and kept at a real name (3.7 step 5)"),
                    "it left the temporary place for no real name".into(),
                ));
            }
        }
    }
    out
}

/// The runner's rule of docs/model-needs.md: "at least one step per
/// change that a reader of the disk could see ... two visible changes
/// must not" share one. The guard counts a step's losses by its shape
/// ([`disk_change`]), and I4 is checked between steps, so a runner that
/// puts a round's changes in one step could hide what they are (the
/// review of 2026-11-28, finding 9). Reported as the runner's slip.
#[must_use]
pub fn check_one_disk_change_per_step(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some(device) = engine_device(&step.event) else {
            continue;
        };
        let (Some(b), Some(a)) = (trace.before(i).device(device), step.after.device(device)) else {
            continue;
        };
        if disk_change(&b.tree, &a.tree) == DiskChange::Several {
            out.push(violation(
                Guarantee::Runner,
                i,
                Some(device),
                None,
                "one visible change of the disk per engine step (docs/model-needs.md)".into(),
                "several changes in one step".into(),
            ));
        }
    }
    out
}

/// The device whose engine did step `event`, if it was an engine step.
#[must_use]
pub fn engine_device(event: &Event) -> Option<&str> {
    match event {
        Event::Engine { device, .. } => Some(device),
        _ => None,
    }
}

fn request(event: &Event) -> Option<(&str, &Request)> {
    match event {
        Event::Engine {
            device,
            action: EngineAction::Request(r),
        } => Some((device, r)),
        _ => None,
    }
}

/// The entry a delete that step `event` sent named, when Hearth carried
/// it out (the exact outcome's `entries_misplaced`).
pub(crate) fn carried_delete(event: &Event) -> Option<EntryId> {
    let (_, w) = carried_write(event)?;
    matches!(w.op, WriteOp::DeleteFile | WriteOp::DeleteFolder)
        .then_some(w.entry)
        .flatten()
}

/// The write step `event` sent, when Hearth carried it out (answered, or
/// done with the answer lost).
fn carried_write(event: &Event) -> Option<(&str, &Write)> {
    let (device, r) = request(event)?;
    match (&r.kind, &r.outcome) {
        (RequestKind::Write(w), Outcome::Done | Outcome::AnswerLost) => Some((device, w)),
        _ => None,
    }
}

/// Every content each side has held at a real name up to some step of a
/// run, and every content each of Hearth's entries has held: what "saved"
/// (sync.md 2: "a file inside a synced folder when the engine observed it
/// at rest") and R27's "both had" are judged against. Fed one snapshot at
/// a time, in order.
#[derive(Debug, Default)]
struct EverHeld<'a> {
    /// Per device, the contents its disk has held at real names.
    disks: BTreeMap<&'a str, BTreeSet<&'a Hash>>,
    /// The contents Hearth's current files have held.
    hearth: BTreeSet<&'a Hash>,
    /// Per entry of Hearth's, the contents it has held (R50: "Hearth's
    /// entry E has held it at some step up to this one").
    entries: BTreeMap<EntryId, BTreeSet<&'a Hash>>,
    /// The trees already read (a snapshot shares the trees that did not
    /// change, so most steps add nothing to read).
    last: BTreeMap<Option<&'a str>, &'a Shared>,
}

impl<'a> EverHeld<'a> {
    fn note(&mut self, s: &'a Snapshot) {
        let fresh = |last: &mut BTreeMap<Option<&'a str>, &'a Shared>,
                     key: Option<&'a str>,
                     tree: &'a Shared| {
            let seen = last
                .insert(key, tree)
                .is_some_and(|old| std::sync::Arc::ptr_eq(old, tree));
            !seen
        };
        if fresh(&mut self.last, None, &s.server.tree) {
            for (path, kind) in &s.server.tree.entries {
                let Some(hash) = kind.hash() else { continue };
                self.hearth.insert(hash);
                if let Some(id) = s.server.tree.id_at(path) {
                    self.entries.entry(id).or_default().insert(hash);
                }
            }
        }
        for (name, d) in &s.devices {
            if fresh(&mut self.last, Some(name), &d.tree) {
                self.disks
                    .entry(name)
                    .or_default()
                    .extend(d.tree.entries.values().filter_map(Kind::hash));
            }
        }
    }

    /// A content a program wrote into a file of `device` under its
    /// temporary name (`fault edit-after-rename`): from then on a saved
    /// content of that disk, as if it had held it at a real name.
    fn note_written(&mut self, device: &'a str, hash: &'a Hash) {
        self.disks.entry(device).or_default().insert(hash);
    }

    /// Whether `device`'s disk has held `hash` at a real name.
    fn on_disk(&self, device: &str, hash: &Hash) -> bool {
        self.disks.get(device).is_some_and(|d| d.contains(hash))
    }

    /// Whether `hash` was ever a file's content at a real name, on any
    /// disk or on Hearth: a saved content. Bytes only ever under a
    /// temporary name (a download being written, or one thrown away for
    /// a wrong hash) were never anybody's file (the model's review,
    /// finding 10).
    fn saved(&self, hash: &Hash) -> bool {
        self.hearth.contains(hash) || self.disks.values().any(|d| d.contains(hash))
    }
}

/// The contents in `d`'s own places: its real names, its temporary names
/// (only contents this disk has held at a real name: a download being
/// written is no saved file), and `recovered/` (sync.md 3.17, R17, R52).
fn device_places<'a>(d: &'a DeviceView, device: &str, ever: &EverHeld<'_>) -> BTreeSet<&'a Hash> {
    let mut out: BTreeSet<&Hash> = d.tree.entries.values().filter_map(Kind::hash).collect();
    out.extend(d.temporary.iter().filter(|h| ever.on_disk(device, h)));
    out.extend(d.recovered.iter());
    out
}

/// Every place a content may be, anywhere, in one snapshot: Hearth's
/// current files, what Hearth's writes kept of every entry, and on every
/// device its real names, its temporary names (saved contents only), its
/// `recovered/` and what entered the computer's trash.
fn everywhere<'a>(s: &'a Snapshot, ever: &EverHeld<'_>) -> BTreeSet<&'a Hash> {
    let mut out: BTreeSet<&Hash> = s
        .server
        .tree
        .entries
        .values()
        .filter_map(Kind::hash)
        .collect();
    out.extend(s.server.kept.values().flatten());
    for d in s.devices.values() {
        out.extend(d.tree.entries.values().filter_map(Kind::hash));
        out.extend(d.temporary.iter().filter(|h| ever.saved(h)));
        out.extend(d.recovered.iter());
        out.extend(d.trash.iter().map(|(_, h)| h));
    }
    out
}

/// One removal sync.md 3.17, R52 reports apart as the accepted risk
/// (`outside_change`): on a mount with `versions`, the content a backend
/// act replaced in an entry, taken away from a device by the download of
/// the content that act wrote. Counted, and not a violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideChange {
    /// The step that took the content away.
    pub step: usize,
    /// The device.
    pub device: String,
    /// The entry the backend act changed.
    pub entry: EntryId,
    /// The content the device no longer holds.
    pub content: Hash,
}

/// I1 (sync.md 2; 3.7; 3.17, R52): "The engine removes or replaces a
/// file on a device only when its content is the synced content of that
/// entry, which Hearth has had (I2 keeps every other content), and at
/// that moment the same byte sequence exists in at least one of:
/// Hearth's current files; Hearth's versions or trash, where Hearth's own
/// write put it when it left the current files ...; the same device
/// under another name; or the computer's own trash, where the engine puts
/// it whenever Hearth keeps nothing of what leaves."
///
/// Checked at every engine step of every device, "for that entry"
/// (R52, "The model"): a content that leaves the device's own places
/// (its real names, its temporary names, `recovered/`) must, after the
/// step, be among Hearth's current files; or in what Hearth's writes put
/// into the versions or trash of the entry the device held it for (its
/// synced tree's rows with that content, by id), whatever retention did
/// since; or new in the computer's trash at this step, under that file's
/// own name and its place (or a place inside the engine's own folder,
/// where a replaced file is trashed from: 3.7). A coincidence elsewhere
/// does not count. Three removals pass apart: what the person removed
/// with the `no_trash` listing's "Remove" (3.7: "the engine never
/// chooses that itself"), the accepted risk of R52
/// ([`outside_changes`]), and, by the owner's ruling of 2026-12-06
/// ("Hearth is source of truth"), the synced content of an entry that
/// Hearth's side had already replaced, moved away or removed when the
/// device took Hearth's state: no copy of it is owed anywhere, whatever
/// the mount keeps, except on outside storage (`external`, `remote`),
/// which keeps the computer's trash (R55 as amended the same day;
/// `Removal::changed_on_hearth`). What stays protected
/// is what Hearth never received: a local edit, a new file (I2).
///
/// Also: no engine step makes a content vanish from everywhere at once,
/// except a delete the engine sends on a mount without trash, a replace
/// on a mount without versions, which the contract makes final
/// (sync-api 17, I1 row), and the device's last copy of a synced content
/// Hearth's side changed, by the ruling above.
///
/// That a version the people kept is still somewhere when the run
/// settles is checked in [`crate::outcome`].
#[must_use]
pub fn check_i1(trace: &Trace) -> Vec<Violation> {
    judge_i1(trace).0
}

/// The removals of sync.md 3.17, R52's accepted risk in a run (see
/// [`OutsideChange`]). [`check_i1`] lets exactly these pass.
#[must_use]
pub fn outside_changes(trace: &Trace) -> Vec<OutsideChange> {
    judge_i1(trace).1
}

/// [`check_i1`]'s violations, and the removals it let pass as R52's
/// accepted risk.
fn judge_i1(trace: &Trace) -> (Vec<Violation>, Vec<OutsideChange>) {
    let mut out = Vec::new();
    let mut accepted = Vec::new();
    let mut ever = EverHeld::default();
    ever.note(&trace.start);
    // Per entry, the backend acts that changed its content behind
    // Hearth's back: (the content replaced, the content written).
    let mut backend: BTreeMap<EntryId, Vec<(Hash, Hash)>> = BTreeMap::new();
    // (device, path in NFC, content) of each item the person pressed
    // "Remove" on while it was listed `no_trash` on a device without a
    // trash, with the content it held then, until the next settled point.
    // "Remove" is that listing's one control (3.7, R52): pressed on
    // anything else it answers nothing (the review of 2026-11-28,
    // finding 4).
    let mut removable: BTreeSet<(String, String, Hash)> = BTreeSet::new();
    // Devices whose computer has no trash (`fault <device> no-trash`, for
    // the rest of the run): what a runner shows entering their trash is
    // in no trash at all, and keeps nothing.
    let mut without_trash: BTreeSet<String> = BTreeSet::new();
    // Per device, the content of a program's write set to fire under a
    // temporary name (`fault <device> edit-after-rename`), until it does.
    let mut program_writes: BTreeMap<String, Hash> = BTreeMap::new();
    // The persons' renames so far, for the entry a renamed file stands
    // for while its move is unsent.
    let mut history = History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        match &step.event {
            Event::Fault {
                device,
                fault: FaultOp::NoTrash,
            } => {
                without_trash.insert(device.clone());
            }
            // A program's write into a file under its temporary name is a
            // saved content of that device from the fault on.
            Event::Fault {
                device,
                fault: FaultOp::EditAfterRename(_, content),
            } => {
                ever.note_written(device, content);
                program_writes.insert(device.clone(), content.clone());
            }
            Event::Admin(AdminOp::BackendEdit { path, .. }) => {
                let path = nfc_path(path);
                if let Some(id) = before.server.tree.id_at(&path)
                    && let Some(old) = before.server.tree.hash_at(&path)
                    && let Some(new) = step
                        .after
                        .server
                        .tree
                        .path_of(id)
                        .and_then(|p| step.after.server.tree.hash_at(p))
                {
                    backend
                        .entry(id)
                        .or_default()
                        .push((old.clone(), new.clone()));
                }
            }
            Event::Remove { device, path } => {
                if without_trash.contains(device) {
                    removable.extend(removable_items(before, device, path));
                }
            }
            Event::Settled => removable.clear(),
            _ => {}
        }
        if let Some(dev) = engine_device(&step.event) {
            let by_program = overwritten_by_program(&mut program_writes, before, &step.after, dev);
            let judged = Removal {
                trace,
                step: i,
                device: dev,
                ever: &ever,
                backend: &backend,
                removable: &removable,
                has_trash: !without_trash.contains(dev),
                by_program: by_program.as_ref(),
                history: &history,
            };
            let judged = judged.left_the_device();
            out.extend(judged.violations);
            let mut excused: BTreeSet<Hash> = judged.removed_by_person;
            excused.extend(by_program);
            excused.extend(judged.from_hearth);
            excused.extend(judged.accepted.iter().map(|c| c.content.clone()));
            accepted.extend(judged.accepted);
            if !is_final_write(&step.event, &before.server) {
                let after = everywhere(&step.after, &ever);
                for h in everywhere(before, &ever) {
                    if !after.contains(h) && !excused.contains(h) {
                        out.push(violation(
                            Guarantee::I1,
                            i,
                            Some(dev),
                            None,
                            format!("content {h} to exist somewhere after an engine step"),
                            "the step removed its last copy everywhere".into(),
                        ));
                    }
                }
            }
        }
        ever.note(&step.after);
        history.note(&step.event, before, &step.after);
    }
    (out, accepted)
}

/// The content a program's write overwrote at this engine step of
/// `device`, where it fired (`fault <device> edit-after-rename`, the
/// simulator's MR-EAR): the step at which the fault's content first
/// enters the device's temporary place is the engine's move of a file to
/// its temporary name with the program's write into it (3.7 step 4), and
/// the one content the disk lost in that step, now under no temporary
/// name, was written over by the program, not removed by the engine
/// (I1 holds the engine). The trace has no step of the program's own;
/// this is the one step it can be. The fault is spent once it fired.
fn overwritten_by_program(
    armed: &mut BTreeMap<String, Hash>,
    before: &Snapshot,
    after: &Snapshot,
    device: &str,
) -> Option<Hash> {
    let content = armed.get(device)?;
    let (b, a) = (before.device(device)?, after.device(device)?);
    if !a.temporary.contains(content) || b.temporary.contains(content) {
        return None;
    }
    let lost = disk_losses(&b.tree, &a.tree);
    let overwritten = match lost.as_slice() {
        [(_, h)] if h != content && !a.temporary.contains(h) => Some(h.clone()),
        _ => None,
    };
    armed.remove(device);
    overwritten
}

/// What the person's "Remove" on `path` answers, judged on the device's
/// state as the person pressed it (`before`): the file listed `no_trash`
/// at that path, with the content it held, or nothing. The caller asks
/// only for a device without a trash, where alone the listing is true.
fn removable_items(before: &Snapshot, device: &str, path: &str) -> Vec<(String, String, Hash)> {
    let Some(d) = before.device(device) else {
        return Vec::new();
    };
    let path = nfc_path(path);
    d.listed
        .iter()
        .filter_map(|(at, code)| match at {
            ListedAt::Device(p) if code == "no_trash" && nfc_path(p) == path => d
                .tree
                .hash_at(p)
                .map(|h| (device.to_string(), path.clone(), h.clone())),
            _ => None,
        })
        .collect()
}

/// What one engine step took off one device, judged.
#[derive(Debug, Default)]
struct Judged {
    /// I1's violations.
    violations: Vec<Violation>,
    /// Contents the person removed with the "Remove" of a `no_trash`
    /// listing (sync.md 3.7: "removes the old file for good").
    removed_by_person: BTreeSet<Hash>,
    /// Removals passed as R52's accepted risk.
    accepted: Vec<OutsideChange>,
    /// Synced contents that left because Hearth's side changed their
    /// entry (the owner's ruling of 2026-12-06,
    /// [`Removal::changed_on_hearth`]): Hearth is the source of truth.
    from_hearth: BTreeSet<Hash>,
}

/// One engine step of one device, judged for what it took off the
/// device (I1, R52).
struct Removal<'a> {
    trace: &'a Trace,
    step: usize,
    device: &'a str,
    ever: &'a EverHeld<'a>,
    backend: &'a BTreeMap<EntryId, Vec<(Hash, Hash)>>,
    removable: &'a BTreeSet<(String, String, Hash)>,
    /// Whether the device's computer has a trash (no `no-trash` fault).
    has_trash: bool,
    /// The content a program's write overwrote at this step, if it fired
    /// here ([`overwritten_by_program`]).
    by_program: Option<&'a Hash>,
    /// The run before this step.
    history: &'a History,
}

impl Removal<'_> {
    /// The violations of I1 at this step, and the removals that passed
    /// as the person's "Remove" or as R52's accepted risk.
    fn left_the_device(&self) -> Judged {
        let before = self.trace.before(self.step);
        let after = &self.trace.steps[self.step].after;
        let mut judged = Judged::default();
        let (Some(b), Some(a)) = (before.device(self.device), after.device(self.device)) else {
            return judged;
        };
        let volume = self
            .trace
            .scenario
            .device(self.device)
            .map(|spec| spec.volume);
        let now = device_places(a, self.device, self.ever);
        judged.violations.extend(self.unreceived_taken(b, a, &now));
        for h in device_places(b, self.device, self.ever) {
            if now.contains(h) || self.by_program == Some(h) {
                continue;
            }
            // Where the file was on this disk.
            let paths: Vec<&String> = b
                .tree
                .entries
                .iter()
                .filter(|(_, k)| k.hash() == Some(h))
                .map(|(p, _)| p)
                .collect();
            // The entries the device held this content for: its synced
            // rows with that content, by id (R50, R52: "for that entry").
            // Where none is left, the rows the file stood for when its
            // person moved it, with that content ([`Self::rows_when_moved`]).
            let moved_rows = self.rows_when_moved(h, &paths);
            let mut entries: Vec<(EntryId, &String)> = b
                .synced
                .entries
                .iter()
                .filter(|(_, k)| k.hash() == Some(h))
                .filter_map(|(p, _)| b.synced.id_at(p).map(|id| (id, p)))
                .collect();
            if entries.is_empty() {
                entries = moved_rows.iter().map(|(id, row)| (*id, row)).collect();
            }
            if self.on_hearth(h, &entries, before)
                || entries
                    .iter()
                    .any(|(id, _)| after.server.kept.get(id).is_some_and(|k| k.contains(h)))
            {
                continue;
            }
            if self.has_trash && in_the_trash(a, b, h, &paths, &entries, volume) {
                continue;
            }
            if paths.iter().any(|p| {
                self.removable
                    .contains(&(self.device.to_string(), nfc_path(p), h.clone()))
            }) {
                judged.removed_by_person.insert(h.clone());
                continue;
            }
            if let Some(entry) = self.outside_change(h, &entries, a, before) {
                judged.accepted.push(OutsideChange {
                    step: self.step,
                    device: self.device.to_string(),
                    entry,
                    content: h.clone(),
                });
                continue;
            }
            if self
                .changed_on_hearth(h, &entries, &paths, a, before)
                .is_some()
            {
                judged.from_hearth.insert(h.clone());
                continue;
            }
            judged.violations.push(violation(
                Guarantee::I1,
                self.step,
                Some(self.device),
                paths.first().map(|p| p.as_str()),
                format!(
                    "content {h} taken off the device to be, at that step, among Hearth's current files, in what Hearth's writes kept of that entry, under another name on the device, in recovered/ or new in the computer's trash under its own name (3.17, R52)"
                ),
                format!(
                    "it is in none of them (entries {:?})",
                    entries.iter().map(|(id, _)| id).collect::<Vec<_>>()
                ),
            ));
        }
        judged
    }

    /// Whether Hearth's current files after the step answer for content
    /// `h`, held for the synced rows `entries` (R52, the lead's ruling of
    /// 2026-12-02): an entry the device held it for still holds it
    /// (nothing left Hearth: the entry moved, under a name outside sync
    /// or into a mount this device does not have, say). Equal content in
    /// another file answers only for E61's case, a `trashed` removal on a
    /// mount with a trash and no versions ([`Self::trashed_without_versions`]):
    /// a replace on a mount without versions, a delete on a mount without
    /// a trash and every `deleted` removal go to the computer's trash
    /// "with no exception, even when Hearth holds equal content
    /// elsewhere". A content with no synced row (none to say which entry
    /// it was) is answered by any current file, as before the ruling.
    fn on_hearth(&self, h: &Hash, entries: &[(EntryId, &String)], before: &Snapshot) -> bool {
        let hearth = &self.trace.steps[self.step].after.server.tree;
        if entries.is_empty() {
            return hearth.holds(h);
        }
        let same_entry = entries
            .iter()
            .any(|(id, _)| hearth.path_of(*id).and_then(|p| hearth.hash_at(p)) == Some(h));
        same_entry
            || (hearth.holds(h)
                && entries
                    .iter()
                    .any(|(id, row)| self.trashed_without_versions(*id, row, before)))
    }

    /// E61 (the lead): entry `id`, synced at `row`, left Hearth `trashed`
    /// (gone after the step, with what Hearth's writes kept of it, which a
    /// removal reported `deleted` never has: R37, R52) from a mount with a
    /// trash and no versions, by the mount the row is in before the step.
    fn trashed_without_versions(&self, id: EntryId, row: &str, before: &Snapshot) -> bool {
        let after = &self.trace.steps[self.step].after.server;
        after.tree.path_of(id).is_none()
            && after.kept.get(&id).is_some_and(|k| !k.is_empty())
            && before
                .server
                .mount_of(row)
                .is_some_and(|(_, m)| m.trash && !m.versions)
    }

    /// R55's protected case, file by file: a file Hearth never received
    /// (no synced row at its path, nor the row it stood for when its
    /// person moved it, holds its content: a new file, an unsent edit)
    /// that this step took from its path (or from the engine's temporary
    /// place, where it went from that path), or wrote another content
    /// over, while its bytes went to no new place: not to another
    /// name on the disk that did not hold them before (a move, a conflict
    /// copy), not to a temporary name, `recovered/` or the computer's
    /// trash, not to Hearth. The per-content pass below lets such a step
    /// pass where the same bytes sit at another of the device's names,
    /// which Hearth may change next (the thirteenth review's finding 1:
    /// the person's new copy `g` of `f` taken away, then Hearth's content
    /// put over `f`; or an unsent edit of `f` equal to the synced `g`
    /// overwritten, then `g` replaced: the bytes gone with no report).
    fn unreceived_taken(
        &self,
        b: &DeviceView,
        a: &DeviceView,
        now: &BTreeSet<&Hash>,
    ) -> Vec<Violation> {
        let hearth_after = &self.trace.steps[self.step].after.server.tree;
        let new_place = |h: &Hash| {
            a.tree
                .entries
                .iter()
                .any(|(q, k)| k.hash() == Some(h) && b.tree.hash_at(q) != Some(h))
                || (a.temporary.contains(h) && !b.temporary.contains(h))
                || (a.recovered.contains(h) && !b.recovered.contains(h))
                || newly_trashed(a, b).iter().any(|item| item.1 == *h)
                || hearth_after.holds(h)
        };
        // Hearth received it: the synced row at its path holds it, or
        // the row the file stood for when its person moved it (a rename
        // not yet sent, of the file or a folder above it: span 0's seed
        // 1553, Desk's `D2` renamed to `d20` offline and deleted on the
        // web).
        let received = |p: &str, h: &Hash| {
            b.synced.hash_at(&nfc_path(p)) == Some(h)
                || self
                    .history
                    .rows_when_moved(self.device, p)
                    .iter()
                    .any(|(_, held)| held == h)
        };
        // The files this step took: from a name of the disk, or, leaving
        // the engine's temporary place, from the names they left for it
        // (review 14's finding 1: the person's new copy moved there,
        // then unlinked; [`Self::taken_into_temporary`]).
        let from_names = b.tree.entries.iter().filter_map(|(p, k)| {
            let h = k.hash()?;
            (a.tree.hash_at(p) != Some(h)).then_some((p, h))
        });
        let from_temporary = b
            .temporary
            .iter()
            .filter(|h| !a.temporary.contains(*h))
            .flat_map(|h| {
                self.taken_into_temporary(h)
                    .into_iter()
                    .map(move |p| (p, h))
            });
        from_names
            .chain(from_temporary)
            .filter(|(p, h)| !received(p, h) && now.contains(h) && !new_place(h))
            .map(|(p, h)| {
                violation(
                    Guarantee::I1,
                    self.step,
                    Some(self.device),
                    Some(p),
                    format!(
                        "a file whose content {h} Hearth never received to be taken off the device only to another place (R55)"
                    ),
                    "its bytes stay only at a name that held them before".into(),
                )
            })
            .collect()
    }

    /// Whether the device's file at `q` stands for entry `id`, synced at
    /// `row`: it is at its synced row (or the place the pair maps to that
    /// row), or where Hearth has the entry now (`place`), when the device
    /// moved it there in the same round before its row was written (seed
    /// 3342), or where its person renamed it to, the move not yet sent:
    /// the file is that entry's still, by the row it had when it was
    /// moved (the simulator's quick seeds 20869 and 20511: the download
    /// was put in place under the folder's new name before the folder's
    /// move went up).
    fn file_of_entry(
        &self,
        id: EntryId,
        row: &str,
        q: &str,
        listings: &Listings<'_>,
        place: Option<&String>,
    ) -> bool {
        let q = nfc_path(q);
        q == row
            || listings.to_hearth(&q) == row
            || place.is_some_and(|p| *p == q)
            || self
                .history
                .rows_when_moved(self.device, &q)
                .iter()
                .any(|(entry, _)| *entry == id)
    }

    /// The owner's ruling of 2026-12-06, "Hearth is source of truth": the
    /// entry whose change on Hearth's side lets content `h` leave the
    /// device with nothing kept. `h` is the synced content of that entry
    /// (one of its rows, `entries`), the device's file standing for it
    /// held exactly that content (one of `paths`), and before this step
    /// Hearth no longer had the entry with that content: a person on the
    /// web or another device, or a backend act, replaced, moved away or
    /// removed it, and the device takes Hearth's state. "A Hearth-made
    /// replacement or removal of content equal to the device's synced
    /// content is not a loss, whatever the mount's settings." Except on
    /// outside storage (R55 as the owner amended it the same day:
    /// `ServerView::on_outside_storage`), which keeps the computer's trash
    /// as before. A content Hearth never received (a local edit, a new
    /// file) has no such row and is judged as before: kept by a conflict
    /// copy or put back (I2).
    ///
    /// The device's file may already have left its name for the engine's
    /// temporary place in an earlier step, the removal then cut by a
    /// crash and finished after the restart (the simulator's
    /// `races/crash-to-computer-trash-*`, M12): it stands for the entry by
    /// the names it was taken from when it entered that place
    /// ([`Self::taken_into_temporary`]), since its name may hold the
    /// person's new file by then.
    fn changed_on_hearth(
        &self,
        h: &Hash,
        entries: &[(EntryId, &String)],
        paths: &[&String],
        a: &DeviceView,
        before: &Snapshot,
    ) -> Option<EntryId> {
        let listings = Listings::of(a);
        let hearth = &before.server.tree;
        let taken_from = self.taken_into_temporary(h);
        entries.iter().find_map(|(id, row)| {
            let place = hearth.path_of(*id);
            let still = place.is_some_and(|p| hearth.hash_at(p) == Some(h));
            let standing = paths
                .iter()
                .copied()
                .chain(taken_from.iter().copied())
                .any(|q| self.file_of_entry(*id, row, q, &listings, place));
            let outside = before
                .device(self.device)
                .is_some_and(|b| before.server.on_outside_storage(&b.synced, row, *id));
            (!still && standing && !outside).then_some(*id)
        })
    }

    /// The synced rows (Hearth's entry, the place it was synced at) that a
    /// file holding content `h`, at one of `paths` or taken from them into
    /// the engine's temporary place, stood for when its person moved it,
    /// with that very content: the file is still that entry's synced file
    /// (I2: "a file the person only renamed is still the synced file").
    /// They tell which entry the content was held for once the device has
    /// let go of the row itself, because Hearth deleted the entry (the
    /// simulator's quick seed 71061, M34: offline, Desk moved `d1/f2.txt`
    /// out of `d1` while the web deleted it and another device deleted
    /// `d1`; back online, Desk forgot `d1` and its rows one step before it
    /// removed the moved file, whose content Hearth's trash keeps for that
    /// entry).
    fn rows_when_moved(&self, h: &Hash, paths: &[&String]) -> Vec<(EntryId, String)> {
        let mut rows: Vec<(EntryId, String)> = Vec::new();
        for q in paths.iter().copied().chain(self.taken_into_temporary(h)) {
            for (place, id, held) in self.history.rows_and_places_when_moved(self.device, q) {
                if held == *h && !rows.iter().any(|(known, _)| *known == id) {
                    rows.push((id, place));
                }
            }
        }
        rows
    }

    /// The names on this device that content `h` was taken from in the
    /// step at which it last entered the engine's temporary place, when
    /// it is there before this step; empty otherwise. A file the engine
    /// moved to its temporary name (3.7 step 4) is still the file of the
    /// entry it was moved for: the name it left tells which, whatever
    /// the person put at that name since (a crash between the move and
    /// the end of the removal, M12).
    fn taken_into_temporary(&self, h: &Hash) -> Vec<&String> {
        let held = |s: &Snapshot| {
            s.device(self.device)
                .is_some_and(|d| d.temporary.contains(h))
        };
        if !held(self.trace.before(self.step)) {
            return Vec::new();
        }
        // The latest step before this one at which `h` entered the
        // temporary place; the names it left on the disk in that step.
        (0..self.step)
            .rev()
            .find(|&j| held(&self.trace.steps[j].after) && !held(self.trace.before(j)))
            .and_then(|j| {
                let (b, a) = (
                    self.trace.before(j).device(self.device)?,
                    self.trace.steps[j].after.device(self.device)?,
                );
                Some(
                    b.tree
                        .entries
                        .iter()
                        .filter(|(p, k)| k.hash() == Some(h) && a.tree.hash_at(p) != Some(h))
                        .map(|(p, _)| p)
                        .collect(),
                )
            })
            .unwrap_or_default()
    }

    /// The entry whose backend act R52 (R54) accepts this removal for: on a
    /// mount with `versions`, a backend act replaced content `h` in that
    /// entry, and the device now holds another content where the entry's
    /// file is ("taken away ... by the download of the content that act
    /// wrote", read as that content or a later one of the same entry:
    /// when the web edits the file again before the device reads the feed,
    /// the device takes the later one, and `h` was never a version either
    /// way; seed 443, contract-questions M22). Any other removal of the
    /// same bytes (a delete) is judged as usual.
    fn outside_change(
        &self,
        h: &Hash,
        entries: &[(EntryId, &String)],
        a: &DeviceView,
        before: &Snapshot,
    ) -> Option<EntryId> {
        let listings = Listings::of(a);
        let hearth_after = &self.trace.steps[self.step].after.server.tree;
        entries.iter().find_map(|(id, row)| {
            let versions = before.server.mount_of(row).is_some_and(|(_, m)| m.versions);
            let place = hearth_after.path_of(*id);
            let at_entry = |q: &str| self.file_of_entry(*id, row, q, &listings, place);
            // Or the entry left Hearth's current files (sync.md R54,
            // the owner's decision on M22 of 2026-12-04: "The accepted
            // risk is about the content, not the step: a synced content
            // that a backend act replaced on a mount with versions may
            // leave the device by the download of what the act wrote or
            // of a later content of the same entry, or by Hearth's
            // delete or trash of that same entry"; the simulator's
            // quick seeds 20801, 20577).
            let entry_gone = place.is_none();
            let written = self.backend.get(id)?.iter().any(|(old, _)| {
                old == h
                    && (entry_gone
                        || a.tree
                            .entries
                            .iter()
                            .any(|(q, k)| k.hash().is_some_and(|now| now != h) && at_entry(q)))
            });
            (versions && written).then_some(*id)
        })
    }
}

/// Whether content `h`, which was at `paths` on the disk and in the
/// synced rows `entries`, entered the computer's trash at this step
/// (`b` before, `a` after) under the file's own name and its place, or a
/// place inside the engine's own folder (sync.md 3.7: a replaced file is
/// trashed from there, "under its own name").
fn in_the_trash(
    a: &DeviceView,
    b: &DeviceView,
    h: &Hash,
    paths: &[&String],
    entries: &[(EntryId, &String)],
    volume: Option<crate::name::Volume>,
) -> bool {
    let places: Vec<String> = paths
        .iter()
        .map(|p| nfc_path(p))
        .chain(entries.iter().map(|(_, row)| (*row).clone()))
        .collect();
    newly_trashed(a, b).into_iter().any(|(trashed, content)| {
        let at = nfc_path(trashed);
        content == h
            && places.iter().any(|place| {
                base_name(&at) == base_name(place)
                    && (at == *place || volume.is_some_and(|v| engine_named(trashed, v)))
            })
    })
}

/// What entered the computer's trash between `b` and `a`: each entry of
/// `a`'s record as many times as it is there more often than in `b`'s.
/// Counted, not compared as sets, so a second trashing of the same
/// content from the same place is seen (seed 1491); counted rather than
/// read off the end of the list, so a record out of order still shows
/// only what is new.
fn newly_trashed<'a>(a: &'a DeviceView, b: &DeviceView) -> Vec<&'a (String, Hash)> {
    let mut before: BTreeMap<&(String, Hash), usize> = BTreeMap::new();
    for item in &b.trash {
        *before.entry(item).or_default() += 1;
    }
    let mut new = Vec::new();
    for item in &a.trash {
        match before.get_mut(item) {
            Some(left) if *left > 0 => *left -= 1,
            _ => new.push(item),
        }
    }
    new
}

/// Whether `event` is a write Hearth carried out that the contract makes
/// final: a delete on a mount without trash, or a replace on a mount
/// without versions (sync-api 4: `trash`, `versions`; 17, I1 row).
fn is_final_write(event: &Event, server: &ServerView) -> bool {
    let Some((_, w)) = carried_write(event) else {
        return false;
    };
    let Some((_, m)) = server.mount_of(&w.path) else {
        return false;
    };
    match w.op {
        WriteOp::DeleteFile | WriteOp::DeleteFolder => !m.trash,
        WriteOp::Replace => !m.versions,
        _ => false,
    }
}

/// I2 (sync.md 2; 3.17, R24, R47): "The engine never overwrites a local
/// file whose current content it has not recorded as synced. Before a
/// replace it swaps the replaced file to a temporary name, compares it
/// with the synced tree, and keeps it as a conflict copy if it differs;
/// only the synced content is then removed." R24 bounds the wait: an
/// unsynced file may be at no real name "only under a temporary name ...
/// that an operation in the journal names. Never in
/// `.hearthsync/recovered/`", and "at a settled point no unsynced
/// content is in the temporary places"; the exceptions are a crash in
/// that window with the database lost, after which it is in
/// `recovered/`, listed `recovered`, and the old folder of a share that is
/// back, which is set aside there whole and listed so (E144).
///
/// Checked at every engine step, for every content the engine's synced
/// tree does not record (anywhere: a file the person only renamed is
/// still the synced file) that the step takes from a real name or out of
/// the temporary places: it is afterwards at a real name on the device
/// or among Hearth's current files (the conflict copy, sent up; a version
/// or the trash is not a conflict copy, and neither is the computer's
/// trash), or in the temporary places, or in `recovered/` listed
/// `recovered`. A content in the temporary places that this disk never
/// held at a real name is a download being written, not a replaced file
/// (the model's review, finding 10). And at every `Settled`: no replaced,
/// unsynced content is in the temporary places (R24 (e)).
///
/// R24 (b) and (d), as R47 rules a judge reads them: while such a
/// content waits in the temporary places the device starts no
/// `/sync/wait` (the engine at rest with the file parked; a wait is "the
/// one request an idle engine makes", docs/observation.md section 1),
/// and after a crash it sends no request at all before the content is
/// out; any other request is taken for another operation's. A lost
/// database ends the watch: nothing names the file's path any more, and
/// R17 takes over.
#[must_use]
pub fn check_i2(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut ever = EverHeld::default();
    ever.note(&trace.start);
    // Per device, the contents that wait in the swap's window: taken
    // from a real name on its disk into the temporary places while not
    // recorded as synced.
    let mut swapped: BTreeMap<&str, BTreeSet<Hash>> = BTreeMap::new();
    // The devices that crashed while such a content waited.
    let mut crashed: BTreeSet<&str> = BTreeSet::new();
    // Per device, the content of a program's write under a temporary name
    // that is set and has not fired yet (`fault edit-after-rename`).
    let mut program_writes: BTreeMap<String, Hash> = BTreeMap::new();
    // The persons' renames so far, for the synced row a moved file stands
    // for once its device has let go of the row.
    let mut history = History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Fault {
                device,
                fault: FaultOp::EditAfterRename(_, content),
            } => {
                program_writes.insert(device.clone(), content.clone());
            }
            Event::Settled => out.extend(parked_at_settle(i, &step.after, &ever)),
            Event::Fault {
                device,
                fault: FaultOp::Crash(_),
            } => {
                if swapped.get(device.as_str()).is_some_and(|w| !w.is_empty()) {
                    crashed.insert(device);
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted | FaultOp::RootReplaced,
            } => {
                swapped.remove(device.as_str());
                crashed.remove(device.as_str());
            }
            _ => {}
        }
        if let Some(dev) = engine_device(&step.event) {
            let before = trace.before(i);
            if let (Some(b), Some(a)) = (before.device(dev), step.after.device(dev)) {
                let waiting = swapped.entry(dev).or_default();
                // A request is judged by what the device held when the
                // step that sent it began (ruling MI3).
                let held = trace.held(i, dev).unwrap_or(b);
                if let Some((_, r)) = request(&step.event)
                    && let Some(h) = waiting.iter().find(|h| held.temporary.contains(*h))
                {
                    let expected = if r.kind == RequestKind::Wait {
                        Some("the device not to go idle")
                    } else if crashed.contains(dev) {
                        Some("no request after a crash")
                    } else {
                        None
                    };
                    if let Some(expected) = expected {
                        out.push(violation(
                            Guarantee::I2,
                            i,
                            Some(dev),
                            None,
                            format!(
                                "{expected} while the replaced, unsynced content {h} waits under its temporary name (3.17, R24 (b), (d); R47)"
                            ),
                            format!("{:?}", r.kind),
                        ));
                    }
                }
                waiting.retain(|h| a.temporary.contains(h));
                waiting.extend(
                    a.temporary
                        .difference(&b.temporary)
                        .filter(|h| b.tree.holds(h) && !b.synced.holds(h))
                        .cloned(),
                );
                if waiting.is_empty() {
                    crashed.remove(dev);
                }
                // What a program's write overwrote is the program's, as
                // I1 reads it (the simulator's MR-EAR; seed 30787: the
                // unsynced content a resync after a restore was keeping
                // as a conflict copy).
                let by_program =
                    overwritten_by_program(&mut program_writes, before, &step.after, dev);
                out.extend(unsynced_not_kept(
                    i,
                    dev,
                    (b, a),
                    &step.after.server,
                    &ever,
                    by_program.as_ref(),
                    &history,
                ));
            }
        }
        ever.note(&step.after);
        history.note(&step.event, trace.before(i), &step.after);
    }
    out
}

/// I2 at settled point `step` (`after`): "At `Settled` no replaced,
/// unsynced content is in the temporary places" (R24).
fn parked_at_settle(step: usize, after: &Snapshot, ever: &EverHeld<'_>) -> Vec<Violation> {
    let mut out = Vec::new();
    for (name, d) in &after.devices {
        let parked = d
            .temporary
            .iter()
            .filter(|h| !d.synced.holds(h) && ever.on_disk(name, h));
        for h in parked {
            out.push(violation(
                Guarantee::I2,
                step,
                Some(name),
                None,
                format!("unsynced content {h} at a real name at a settled point (3.17, R24)"),
                "it is still under a temporary name".into(),
            ));
        }
    }
    out
}

/// Whether the device keeps content `h` in `.hearthsync/recovered/`,
/// listed: what R24 (e) leaves there, and the old folder of a share that
/// is back, set aside whole (the owner's ruling of 2026-12-30, E144).
fn kept_in_recovered(d: &DeviceView, h: &Hash) -> bool {
    let listed = d.listed.get(&ListedAt::Recovered(h.clone()));
    d.recovered.contains(h) && listed.is_some_and(|code| code == "recovered")
}

/// I2's rule for one engine step of `dev` (`was` before it, `now` after):
/// the contents the synced tree does not record that the step took from
/// a real name, or out of the temporary places, without keeping them
/// where R24 allows. `by_program` is the content a program's write
/// overwrote in this step ([`overwritten_by_program`]): the program's
/// act, not the engine's. `history` is the run before this step.
fn unsynced_not_kept(
    step: usize,
    dev: &str,
    (was, now): (&DeviceView, &DeviceView),
    hearth: &ServerView,
    ever: &EverHeld<'_>,
    by_program: Option<&Hash>,
    history: &History,
) -> Vec<Violation> {
    let mut out = Vec::new();
    // Where an unsynced content may be after the step.
    let kept = |old: &Hash| {
        by_program == Some(old)
            || now.tree.holds(old)
            || hearth.tree.holds(old)
            || now.temporary.contains(old)
            || kept_in_recovered(now, old)
    };
    for (path, kind) in &was.tree.entries {
        let Kind::File { hash: old, .. } = kind else {
            continue;
        };
        if now.tree.hash_at(path) == Some(old) {
            continue;
        }
        // "Recorded as synced" is said of the content: a file the
        // person moved and did not edit is still the synced file (3.5,
        // D: "The content is unchanged from base, so the delete is
        // applied"; 3.7 step 5 compares the file with the synced tree by
        // file id, and by hash when in doubt). A path cannot follow the
        // move, so the content is looked for in the whole synced tree
        // (seed 3852). And where the device has let go of that row,
        // because Hearth deleted the entry, the file is still the one its
        // person moved, with the content the row held then (the
        // simulator's quick seed 71061, M34: Desk forgot the deleted
        // folder's rows one step before it removed the file moved out of
        // it).
        let moved_synced = || {
            history
                .rows_when_moved(dev, path)
                .iter()
                .any(|(_, held)| held == old)
        };
        if was.synced.holds(old) || kept(old) || moved_synced() {
            continue;
        }
        out.push(violation(
            Guarantee::I2,
            step,
            Some(dev),
            Some(path),
            format!("unsynced content {old} replaced or removed only after being kept as a conflict copy"),
            format!(
                "now {:?}, and {old} is at no real name and under no temporary one",
                now.tree.get(path)
            ),
        ));
    }
    // What left the temporary places: to a real name, never to
    // `recovered/` unlisted and never to the computer's trash (R24 (a),
    // (c)). A download being written is not a replaced file.
    for old in was.temporary.difference(&now.temporary) {
        if !was.synced.holds(old) && !kept(old) && ever.on_disk(dev, old) {
            out.push(violation(
                Guarantee::I2,
                step,
                Some(dev),
                None,
                format!(
                    "unsynced content {old} to leave its temporary name for a real name (3.17, R24)"
                ),
                "it is at no real name".into(),
            ));
        }
    }
    out
}

/// Keeps, per device, its disk as last seen with the root there
/// (`before` is the run before a step).
fn note_last_seen<'t>(last_seen: &mut BTreeMap<&'t str, Shared>, before: &'t Snapshot) {
    for (name, d) in &before.devices {
        if d.root == RootState::Present {
            last_seen.insert(name.as_str(), d.tree.clone());
        }
    }
}

/// I3 (sync.md 2, sync-api 8.1 and 17; 3.17, R27, R50): "every remote
/// write, move and delete carries the etag it expects, and Hearth refuses
/// on mismatch"; and, as a judge can check it, "every file content that
/// a device's request removes from Hearth's current files (a replace, a
/// delete, a replacing move, a folder's delete with everything in it)
/// is, for that entry, the content in that device's synced tree when the
/// request was sent", while "the synced tree's content for an entry
/// changes only to a content that the device's file and Hearth's entry
/// both had". Both judged entry by entry, by Hearth's ids (R50).
///
/// Checked, for every write Hearth carried out (answered or answer
/// lost): it carried the condition its operation requires (8.1 table),
/// a file condition named exactly the version Hearth held for that
/// entry, and every content it removed was the device's synced content
/// for that entry by id ([`removed_unsynced`]). At every engine step:
/// each row of the device's synced tree that takes a content takes one
/// that Hearth's entry of that id has held and the device's file at
/// that row's path holds ([`synced_without_both`]); and Hearth's files
/// change only at a write Hearth carried out (an `Upload` commits
/// nothing: the model's review, finding 11). That the condition's etag
/// was once seen by the device is not checked: R27 says why it cannot
/// fail.
#[must_use]
pub fn check_i3(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut held = EverHeld::default();
    held.note(&trace.start);
    // Per device, since the last settled point: the person's renames, in
    // order, and every (path, content) its disk held (the lead's rulings
    // MR27 and its sequel).
    let mut windows: BTreeMap<&str, ItemWindow> = (trace.start.devices.keys())
        .map(|name| (name.as_str(), ItemWindow::default()))
        .collect();
    let mut last_seen: BTreeMap<&str, Shared> = BTreeMap::new();
    let mut unreadable = Unreadable::default();
    let mut written = EngineWritten::default();
    let mut rows = RowsHeld::default();
    rows.note_new(&Snapshot::default(), &trace.start);
    let unknown_hash = hash_unknown_by_step(trace);
    for (i, step) in trace.steps.iter().enumerate() {
        held.note(&step.after);
        note_last_seen(&mut last_seen, trace.before(i));
        unreadable.note(&step.event);
        if i > 0 {
            rows.note_new(trace.before(i - 1), trace.before(i));
        }
        rows.lose(&step.event);
        written.note(&step.event, trace.before(i), &step.after);
        note_window_event(&mut windows, &step.event);
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        if let Some(d) = before.device(dev)
            && d.root == RootState::Present
        {
            written.note_readable(dev, &d.tree, &|p| unreadable.refuses(dev, p));
        }
        out.extend(synced_without_both(
            i,
            dev,
            &step.event,
            before,
            &step.after,
            &held,
            windows.get(dev),
            last_seen.get(dev),
            &|p| unreadable.refuses(dev, p),
            &|p, h| written.wrote(dev, p, h) || written.observed(dev, p, h),
            &|id, h| rows.held(dev, id, h),
            &unknown_hash[i],
        ));
        let (hearth_before, hearth_after) = (&before.server.tree, &step.after.server.tree);
        // (What Hearth's writes kept of each entry changes with them
        // only: a refused write, whatever its refusal, changes nothing.)
        let changed = (!std::sync::Arc::ptr_eq(hearth_before, hearth_after)
            && hearth_before != hearth_after)
            || before.server.kept != step.after.server.kept;
        let Some((_, w)) = carried_write(&step.event) else {
            if changed {
                out.push(violation(
                    Guarantee::I3,
                    i,
                    Some(dev),
                    None,
                    "Hearth's files to change at an engine's step only by a write Hearth carried out, with its condition (sync-api 8.1, 9)".into(),
                    format!("{:?} changed them", step.event),
                ));
            }
            continue;
        };
        if let Some(problem) = before_problem(w, hearth_before) {
            out.push(violation(
                Guarantee::Runner,
                i,
                Some(dev),
                Some(&w.path),
                problem.0,
                problem.1,
            ));
        }
        if changed && move_already_in_place(w, hearth_before) {
            out.push(violation(
                Guarantee::I3,
                i,
                Some(dev),
                Some(&w.path),
                "a move of an entry already in place to change nothing (sync-api 9.5)".into(),
                format!("{:?} changed Hearth's files", w.op),
            ));
        }
        if let Some(problem) = write_condition_problem(w, hearth_before) {
            out.push(violation(
                Guarantee::I3,
                i,
                Some(dev),
                Some(&w.path),
                problem.0,
                problem.1,
            ));
        }
        out.extend(removed_unsynced(i, dev, w, before, trace.held(i, dev)));
    }
    out
}

/// I3 with the epoch on every write (sync-api 8.1, changelogs (l) and
/// (m); sync.md 3.11; the simulator's E30 and E37): "a write planned in a
/// past a restore took away is refused 412 `epoch`, also when its etag is
/// that of the restored entry", and the refusal "changes nothing".
///
/// A write's epochs are the `X-Hearth-Epoch` it carried ([`Write::epochs`]);
/// a storage's present epoch is [`crate::trace::MountView::epoch`] of its mount in the
/// snapshot before the step. An epoch is given to no other storage or
/// lineage (6.8), so a named epoch is stale exactly when it is no
/// storage's present epoch. A storage whose mount is away (a share that
/// left) keeps the epoch it last had until a restore, which gives every
/// storage a new one, seen or not. Checked:
///
/// - a write Hearth carried out that carried epochs named none that is
///   stale ("412 `epoch` is answered only when an epoch the request named
///   is not that storage's present epoch");
/// - a write carried out without epochs came from a device that never
///   sent them ("a device that has sent the header once is 428 without
///   it, so a client cannot lose the protection by leaving the header out
///   once");
/// - a write refused 412 `epoch` named a stale epoch. A storage the write
///   touches but did not name is no evidence of a restore and is judged
///   by the write's ordinary conditions only (changelog (m), C1-unnamed):
///   a refusal for it is no refusal the contract gives;
/// - after a 412 `epoch` it has heard, the device sends no write that
///   names the epoch it was refused for: "it drops the operation, and
///   resyncs every mount whose epoch it sent ... before it plans anything
///   there again", and the resync reads the listing, which carries the
///   new epoch. Requests under way together each meet the epoch alone
///   and the duty "begins at the first such refusal it hears": a request
///   sent with the old epoch before the refusal was heard is no breach,
///   and its own 412 `epoch` is one more of the same refusal (8.1, the
///   simulator's seed 31477). The trace orders requests by their
///   answers, not by when they were sent, so the model reads "heard" from
///   the engine step: a request of the same engine step as the refusal
///   was sent with it ([`EngineStart`]); one whose engine step began
///   later was sent after the engine took the refusal in.
///
/// That a refused write changes nothing is `check_i3`'s rule for every
/// engine step ("Hearth's files change only at a write Hearth carried
/// out"), with what Hearth's writes kept; that the ordinary conditions
/// hold for a storage not named is `check_i3`'s too. The resync without
/// history that follows a 412 `epoch` is judged from the restore that
/// made the epoch stale (`admin restore`, also a restore under a device's
/// write): every device is held to it from there to the next settled
/// point (`check_i6`). And an epoch changes nowhere else than at such a
/// restore or where Hearth found a restore made by hand (`admin
/// restore-found`, MQ11): [`epochs_renewed_only_by_a_restore`].
///
/// A trace carries one list of epochs per write; a session's start and
/// its finishing request are judged on that one list (8.1 judges each of
/// the two lists against its storages, which the trace does not tell
/// apart).
#[must_use]
pub fn check_i3_epochs(trace: &Trace) -> Vec<Violation> {
    let mut out = epochs_renewed_only_by_a_restore(trace);
    // Devices that have sent the header at least once.
    let mut sent_epochs: BTreeSet<&str> = BTreeSet::new();
    // Per device, the epochs a 412 `epoch` refused it for, once heard.
    let mut refused_for: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    // Per device, the refusals of the engine step that is still sending:
    // the epochs refused and that step's start. Heard once a request of a
    // later engine step comes.
    let mut unheard: BTreeMap<&str, (EngineStart, BTreeSet<&str>)> = BTreeMap::new();
    // Every storage seen, by its mount's path, with its present epoch.
    let mut storages: BTreeMap<&str, &str> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        for (path, m) in &before.server.mounts {
            storages.insert(path.as_str(), m.epoch.as_str());
        }
        if matches!(
            step.event,
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound)
        ) {
            // Every storage gets a new epoch; one whose mount is away
            // gets one nobody sees, so its last epoch is stale from here.
            let present = &step.after.server.mounts;
            storages.retain(|path, _| present.contains_key(*path));
            continue;
        }
        let Some((dev, request)) = request(&step.event) else {
            continue;
        };
        let began = trace.held(i, dev).map(EngineStart::of);
        if let Some((start, epochs)) = unheard.remove(dev) {
            if Some(&start) == began.as_ref() {
                unheard.insert(dev, (start, epochs));
            } else {
                refused_for.entry(dev).or_default().extend(epochs);
            }
        }
        let RequestKind::Write(w) = &request.kind else {
            continue;
        };
        let stale: Vec<&str> = w
            .epochs
            .iter()
            .flatten()
            .map(String::as_str)
            .filter(|e| !storages.values().any(|now| now == e))
            .collect();
        let mut report = |expected: &str, found: String| {
            out.push(violation(
                Guarantee::I3,
                i,
                Some(dev),
                Some(&w.path),
                expected.into(),
                found,
            ));
        };
        if let (Some(epochs), Some(old)) = (&w.epochs, refused_for.get(dev))
            && let Some(again) = epochs.iter().find(|e| old.contains(e.as_str()))
        {
            report(
                "after 412 `epoch`, no write on the past it was refused for: the mount resynced first (sync-api 6.8, 8.1)",
                format!("a write that names {again:?} again"),
            );
        }
        let carried = matches!(request.outcome, Outcome::Done | Outcome::AnswerLost);
        match (&w.epochs, carried) {
            (Some(_), true) if !stale.is_empty() => report(
                "a write planned in a past a restore took away refused 412 `epoch` (sync-api 8.1, changelog (l))",
                format!("carried out naming the stale epochs {stale:?}"),
            ),
            (None, true) if sent_epochs.contains(dev) => report(
                "a device that has sent `X-Hearth-Epoch` once refused 428 without it (sync-api 8.1)",
                "a write without epochs carried out".into(),
            ),
            _ => {}
        }
        if matches!(&request.outcome, Outcome::Refused(412, code) if code == "epoch") {
            if stale.is_empty() {
                report(
                    "412 `epoch` only for a write that names an epoch that is not its storage's present one; a storage touched but not named is judged by the ordinary conditions (sync-api 8.1, changelog (m))",
                    format!("refused with epochs {:?}", w.epochs),
                );
            }
            if let Some(start) = began {
                unheard
                    .entry(dev)
                    .or_insert_with(|| (start, BTreeSet::new()))
                    .1
                    .extend(stale);
            }
        }
        if w.epochs.is_some() {
            sent_epochs.insert(dev);
        }
    }
    out
}

/// Where a device's engine stood when one of its engine steps began: its
/// synced tree and its pictures of the disk and of Hearth, as the trace
/// gives them for a request ([`Trace::held`]). Every request of one engine
/// step has the same start, whatever that step wrote between them (ruling
/// MI3: the runner gives `Step::held` from the first write on). An
/// engine that has taken in a 412 `epoch` has dropped what it held of the
/// mount (R22) and read it again before it writes there, so a request
/// sent after that begins from another start; a request with the start of
/// the refused one was sent with it (sync-api 8.1, requests under way
/// together). What this cannot tell apart: an engine that took the
/// refusal in and changed nothing it shows (it held nothing of the mount
/// and read nothing since). Its write on the old past is refused 412
/// `epoch` and changes nothing, which the rules on carried-out writes
/// judge; only the duty's own breach goes unreported there.
#[derive(PartialEq, Eq)]
struct EngineStart {
    synced: Shared,
    remote_view: Shared,
    local_view: Shared,
}

impl EngineStart {
    /// The start of the engine step `d` is held at.
    fn of(d: &DeviceView) -> EngineStart {
        EngineStart {
            synced: Shared::clone(&d.synced),
            remote_view: Shared::clone(&d.remote_view),
            local_view: Shared::clone(&d.local_view),
        }
    }
}

/// A storage's epoch changes only where Hearth was restored (`admin
/// restore`, the one event of a restore to a judge) or where Hearth found
/// a restore made by hand at a later request and renewed the epochs there
/// (`admin restore-found`; the lead's ruling MQ11). An epoch changed at
/// any other step is a finding: a write planned before it would be
/// refused for no restore, and one planned on a restored past would not.
/// Each mount is compared with the epoch it last had, also across a time
/// it was away (a share that leaves and comes back keeps its storage's
/// epoch); a restore gives every storage a new one, present or not. A
/// storage is known by its mount's identity (`MountView::id`).
fn epochs_renewed_only_by_a_restore(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // By the mount's identity, not its place: contract (o) may place
    // another storage where a departed one was (seeds 1001, 1938, 1971 of
    // this work: `Team` arriving at `Team (2)`'s place).
    let mut last: BTreeMap<&str, &str> = trace
        .start
        .server
        .mounts
        .values()
        .map(|v| (v.id.as_str(), v.epoch.as_str()))
        .collect();
    for (i, step) in trace.steps.iter().enumerate() {
        if matches!(
            step.event,
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound)
        ) {
            last.clear();
        }
        for (m, v) in &step.after.server.mounts {
            if let Some(was) = last.insert(v.id.as_str(), v.epoch.as_str())
                && was != v.epoch
            {
                out.push(violation(
                    Guarantee::I3,
                    i,
                    engine_device(&step.event),
                    Some(m),
                    "a storage's epoch renewed only by a restore or where Hearth found one (sync-api 6.8; MQ11)".into(),
                    format!("epoch {was:?} became {:?} at {:?}", v.epoch, step.event),
                ));
            }
        }
    }
    out
}

/// "A person's delete or edit against what they saw is never undone", and
/// its other half: nothing on Hearth is deleted that no person deleted.
/// For a folder Hearth's versions and trash say nothing a content check
/// could see (an empty folder has none), so it is checked by itself: a
/// folder a device deletes on Hearth (`DeleteFolder`, carried out) is one
/// that device's person deleted, or took out of sync by a rename to a
/// name outside sync (R21 part 2), or made a file, or one inside such a
/// folder, since the last settled point (the simulator's E33: a folder
/// the engine had made was lost to a power cut, and the engine read its
/// absence as the person's delete).
///
/// The folder is known by its entry (R50): the person's act names a path
/// on the disk, and every entry whose item is at or below it then, as
/// the disk's moves since the last settled point took it from its synced
/// row ([`EntryPlaces`]), is an entry the person removed. A removal the
/// device still holds back at a settled point (the item listed, its row
/// still there) is still the person's after it (seed 32831). (The
/// rulings that make a folder go with its delete are of the same kind: a
/// folder deleted only with the person's folder above it, R8's move out of
/// it notwithstanding, is inside that folder; a share's leaving deletes
/// nothing on Hearth.)
///
/// And the other way round (sync.md 3.4 rule 3, E36): a folder is the
/// same folder by its file id and an unchanged birth time, wherever its
/// children went, so a person's rename keeps it, and turning `A/B` into
/// `B/A` moves `A` on Hearth (its delete there is the finding above). A
/// folder its person deleted (or made a file) is gone: what the person
/// makes afterwards is a new folder with a new birth time, even where the
/// system hands it the old file id, so its device never moves the old
/// folder's entry on Hearth to a new place (that would give the deleted
/// folder's shares to a folder nobody shared). Every volume the model
/// knows gives a folder's birth time (3.4: statx on Linux, the creation
/// time on macOS, Windows and FAT); a volume without one would need the
/// known-child test of the same rule instead.
#[must_use]
pub fn check_folder_deletes(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per device, since the last settled point: where each synced entry's
    // item may be on the disk, the entries its person removed, and of
    // those the folders its person deleted or made files.
    let mut places = EntryPlaces::default();
    places.restart(&trace.start);
    let mut removed: BTreeMap<&str, BTreeSet<EntryId>> = BTreeMap::new();
    let mut deleted_folders: BTreeMap<&str, BTreeSet<EntryId>> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        forget_folders_back_on_disk(trace, i, &mut deleted_folders);
        let before = trace.before(i);
        match &step.event {
            Event::Settled => {
                // A removal the device still holds back outlives the
                // settled point: the change only waits (seed 32831: the
                // folder made a file could not go while a refused file
                // was in it; once another device moved the folder out of
                // the refused path, the delete went).
                for (d, ids) in &mut removed {
                    ids.retain(|id| held_back(step.after.device(d), *id));
                }
                for (d, ids) in &mut deleted_folders {
                    let kept = removed.get(d);
                    ids.retain(|id| kept.is_some_and(|k| k.contains(id)));
                }
                places.restart(&step.after);
            }
            Event::Person {
                side: Side::Device(d),
                act,
                applied: true,
            } => {
                let mut removals = Removals {
                    removed: &mut removed,
                    deleted_folders: &mut deleted_folders,
                };
                note_person_act(trace, i, d, act, &mut places, &mut removals);
            }
            Event::Engine { device, .. } => {
                if let (Some(b), Some(a)) = (before.device(device), step.after.device(device)) {
                    places.engine_step(device, b, a);
                }
            }
            _ => {}
        }
        let Some((dev, w)) = carried_write(&step.event) else {
            continue;
        };
        // (Not where the move is its person's own rename before the
        // delete: the folder was at the target, and the delete follows
        // there; the simulator's seed 22756, `.hidden` renamed `a*b` and
        // then made a file.)
        if let WriteOp::Move(to) = &w.op
            && let Some(entry) = w.entry
            && deleted_folders
                .get(dev)
                .is_some_and(|ids| ids.contains(&entry))
            && !places
                .of(dev, entry)
                .iter()
                .any(|p| nfc_path(p) == nfc_path(to))
        {
            out.push(violation(
                Guarantee::I1,
                i,
                Some(dev),
                Some(&w.path),
                "a folder its person deleted stays deleted on Hearth: what is made after it is a new folder, also under a reused file id (3.4 rule 3: a new birth time)".into(),
                format!("the deleted folder's entry moved to {to:?}"),
            ));
        }
        if w.op != WriteOp::DeleteFolder {
            continue;
        }
        let Some(entry) = w.entry else {
            continue;
        };
        let by_act = removed.get(dev).is_some_and(|ids| ids.contains(&entry));
        let moved_out = moved_into_departed(before.device(dev), &places.of(dev, entry));
        if !by_act && !moved_out {
            out.push(violation(
                Guarantee::I1,
                i,
                Some(dev),
                Some(&w.path),
                "a folder a device deletes on Hearth is one its person deleted (or one inside it)"
                    .into(),
                "a folder deleted that its person did not delete".into(),
            ));
        } else if by_act {
            // And what the folder held on Hearth goes with it only where
            // its person removed that too: an entry this device synced
            // that its person moved out first (R8's direction on one
            // side: the move is sent, then the delete) is not deleted
            // with the folder and made anew, losing its id, versions and
            // shares (the lead, 2026-12-05, on the inversion read as a
            // delete: "provided nothing that was in it is deleted or lost
            // by that").
            let folder = nfc_path(&w.path);
            let synced = before.device(dev).map(|d| &d.synced);
            for (p, id) in &before.server.tree.ids {
                let inside = *p != folder && is_within(p, &folder);
                let known = synced.is_some_and(|s| s.path_of(*id).is_some());
                let taken = removed.get(dev).is_some_and(|ids| ids.contains(id))
                    || moved_into_departed(before.device(dev), &places.of(dev, *id));
                if inside && known && !taken {
                    out.push(violation(
                        Guarantee::I1,
                        i,
                        Some(dev),
                        Some(p),
                        "a folder deleted on Hearth takes with it only what its person removed (an item moved out of it keeps its entry)".into(),
                        format!("deleted with {:?}", w.path),
                    ));
                }
            }
        }
    }
    out
}

/// For [`check_folder_deletes`]: the entries a person's removal took,
/// and of those the folders deleted or made files, per device.
struct Removals<'m, 't> {
    removed: &'m mut BTreeMap<&'t str, BTreeSet<EntryId>>,
    deleted_folders: &'m mut BTreeMap<&'t str, BTreeSet<EntryId>>,
}

/// For [`check_folder_deletes`]: the act of device `d`'s person at step
/// `i`: what a delete, a change of kind or a rename out of sync removes,
/// by entry, and where a rename takes the entries' items.
fn note_person_act<'t>(
    trace: &'t Trace,
    i: usize,
    d: &'t str,
    act: &Act,
    places: &mut EntryPlaces,
    removals: &mut Removals<'_, 't>,
) {
    let step = &trace.steps[i];
    let before = trace.before(i);
    let volume = trace.scenario.device(d).map(|spec| spec.volume);
    let gone = match act {
        Act::Delete { path } | Act::Retype { path, .. } => Some(path),
        Act::Rename { from, to }
            if volume.is_some_and(|v| outside_sync(&step.after.server.tree, to, v)) =>
        {
            Some(from)
        }
        _ => None,
    };
    if let (Some(path), Some(dv)) = (gone, before.device(d)) {
        // Every entry whose item is now at or below the place
        // the act takes away (an item moved into the folder
        // goes with it: seed 3871).
        let at = meant_on_disk(&dv.tree, volume, path);
        let ids = removals.removed.entry(d).or_default();
        // A rename out of sync is not a delete: the folder
        // keeps its birth time and may come back by its id.
        let deleted = matches!(act, Act::Delete { .. } | Act::Retype { .. });
        for id in places.within(d, &at) {
            ids.insert(id);
            if deleted
                && dv
                    .synced
                    .path_of(id)
                    .and_then(|row| dv.synced.get(row))
                    .is_some_and(Kind::is_folder)
            {
                removals.deleted_folders.entry(d).or_default().insert(id);
            }
        }
    }
    if let Act::Rename { from, to } = act
        && let (Some(b), Some(a)) = (before.device(d), step.after.device(d))
    {
        // By the disk's own spelling of the two places, where
        // the step shows the move (seed 20574).
        let (from, to) = match disk_change(&b.tree, &a.tree) {
            DiskChange::Moved { from, to } => (nfc_path(&from), nfc_path(&to)),
            _ => (meant_on_disk(&b.tree, volume, from), nfc_path(to)),
        };
        places.person_renamed(d, &from, &to);
    }
}

/// For [`check_folder_deletes`]: whether device `d` still holds back the
/// removal of `entry` at a settled point: its synced row is still there,
/// and the device lists the item or something in it (a refused file that
/// keeps the folder, `holds_listed` on the folder: R44, I10). The change
/// then only waits, and it may still be sent after the settled point, as
/// the settled outcome's `waiting` allows (seed 60, seed 32831).
fn held_back(d: Option<&DeviceView>, entry: EntryId) -> bool {
    let Some(d) = d else {
        return false;
    };
    let Some(row) = d.synced.path_of(entry).map(|row| nfc_path(row)) else {
        return false;
    };
    let listed_inside = d.listed.keys().any(|at| match at {
        ListedAt::Device(p) | ListedAt::Hearth(p) => is_within(&nfc_path(p), &row),
        ListedAt::Recovered(_) => false,
    });
    // Or a delete that waits with a folder held whole (the lead's ruling
    // on seed 29999): the folder is gone from the disk, and rows below it
    // remain for what was moved from it into such a folder and waits
    // there, covered by that folder's one listing.
    let held_whole = Listings::of(d).folders_held_whole().next().is_some();
    let waits_with_a_held_folder = held_whole
        && d.tree.get(&row).is_none()
        && d.synced
            .entries
            .keys()
            .any(|p| *p != row && is_within(p, &row));
    listed_inside || waits_with_a_held_folder
}

/// For [`check_folder_deletes`]: where the item of each synced entry may
/// be on a device's disk, since the last settled point, so that a
/// person's delete is known by the entries it took (R50).
///
/// Invariants:
///
/// - At a settled point (and at the run's start) each entry's one place
///   is its synced row's path: the disk equals the synced tree there,
///   but for listed items, which the engine does not delete anyway, and
///   for an item the person moved into a folder held whole (R-E2EE-MOVE;
///   the lead's principle on seeds 29999 and 5539): its move waits with
///   that folder, its row stays at Hearth's old place, and it keeps the
///   places inside the folder it had before the settled point, while the
///   disk holds them (seed 46152: the person's later delete of it there
///   is theirs).
/// - Every move on the disk, the person's renames and the engine's own
///   moves (a step whose one visible change is a move, as the runner
///   rule requires), takes the places within it along, once. A row the
///   engine already moved is never moved again by a rename it recorded
///   (seed 33940: replaying the person's renames over the synced rows
///   moved a row twice).
/// - A row that comes about or moves at an engine step adds its path:
///   the engine recorded the item there. A new row also adds its path as
///   the person's renames since the settled point take it, since the
///   engine may have read the item before the person moved it. An entry
///   so has more than one place only where a disk without ids leaves it
///   open, and a rule that reads it accepts each (never a place of
///   nothing the entry's item had).
#[derive(Debug, Default)]
struct EntryPlaces {
    /// Per device, per entry: its possible places on the disk, in NFC.
    places: BTreeMap<String, BTreeMap<EntryId, BTreeSet<String>>>,
    /// Per device, the person's renames since the settled point, in
    /// order, in NFC.
    renames: BTreeMap<String, Vec<(String, String)>>,
}

impl EntryPlaces {
    /// Starts again from the synced rows of `at` (a settled point),
    /// keeping of the places before it those of a move that waits with a
    /// folder held whole (see the invariants).
    fn restart(&mut self, at: &Snapshot) {
        self.renames.clear();
        let before = std::mem::take(&mut self.places);
        self.places = at
            .devices
            .iter()
            .map(|(name, d)| {
                let listings = Listings::of(d);
                let was = before.get(name);
                let on_disk: BTreeSet<String> = if listings.folders_held_whole().next().is_some() {
                    d.tree.entries.keys().map(|p| nfc_path(p)).collect()
                } else {
                    BTreeSet::new()
                };
                let rows = d
                    .synced
                    .ids
                    .iter()
                    .map(|(row, id)| {
                        let mut set = BTreeSet::from([nfc_path(row)]);
                        if let Some(places) = was.and_then(|w| w.get(id)) {
                            set.extend(
                                places
                                    .iter()
                                    .filter(|p| {
                                        on_disk.contains(*p) && listings.inside_folder_held_whole(p)
                                    })
                                    .cloned(),
                            );
                        }
                        (*id, set)
                    })
                    .collect();
                (name.clone(), rows)
            })
            .collect();
    }

    /// The item at `from` on `device`'s disk went to `to` (NFC), with all
    /// in it.
    fn moved(&mut self, device: &str, from: &str, to: &str) {
        for set in self
            .places
            .entry(device.to_string())
            .or_default()
            .values_mut()
        {
            *set = set
                .iter()
                .map(|p| {
                    if is_within(p, from) {
                        format!("{to}{}", &p[from.len()..])
                    } else {
                        p.clone()
                    }
                })
                .collect();
        }
    }

    /// The person renamed `from` to `to` on `device` (NFC, as the disk
    /// spells them).
    fn person_renamed(&mut self, device: &str, from: &str, to: &str) {
        self.moved(device, from, to);
        self.renames
            .entry(device.to_string())
            .or_default()
            .push((from.to_string(), to.to_string()));
    }

    /// One engine step of `device`, from `b` to `a`: its move on the disk,
    /// and the rows it recorded.
    fn engine_step(&mut self, device: &str, b: &DeviceView, a: &DeviceView) {
        if !Shared::ptr_eq(&b.tree, &a.tree)
            && let DiskChange::Moved { from, to } = disk_change(&b.tree, &a.tree)
        {
            self.moved(device, &nfc_path(&from), &nfc_path(&to));
        }
        if Shared::ptr_eq(&b.synced, &a.synced) {
            return;
        }
        let renames = self.renames.get(device).map_or(&[][..], Vec::as_slice);
        let places = self.places.entry(device.to_string()).or_default();
        for (row, id) in &a.synced.ids {
            if b.synced.path_of(*id) == Some(row) {
                continue;
            }
            let row = nfc_path(row);
            let set = places.entry(*id).or_default();
            if b.synced.path_of(*id).is_none()
                && let Some(now) = current_place(&row, renames)
            {
                set.insert(now);
            }
            set.insert(row);
        }
    }

    /// The entries whose item may be at or below `at` (NFC) on `device`.
    fn within(&self, device: &str, at: &str) -> Vec<EntryId> {
        self.places.get(device).map_or_else(Vec::new, |rows| {
            rows.iter()
                .filter(|(_, set)| set.iter().any(|p| is_within(p, at)))
                .map(|(id, _)| *id)
                .collect()
        })
    }

    /// The possible places of `entry`'s item on `device`.
    fn of(&self, device: &str, entry: EntryId) -> Vec<String> {
        self.places
            .get(device)
            .and_then(|rows| rows.get(&entry))
            .map_or_else(Vec::new, |set| set.iter().cloned().collect())
    }
}

/// For [`check_folder_deletes`]: a folder its person deleted that is on
/// the disk again, before step `i`, at the place of its synced row is that
/// entry's folder once more, and leaves `deleted_folders`. The engine made
/// it again (a restore's resync, an edit on Hearth that wins over the
/// delete, 3.5 E), or the person made one at that very place (3.4 rule 2:
/// same folder, same name). A move of it is then a move (seed 7195).
fn forget_folders_back_on_disk(
    trace: &Trace,
    i: usize,
    deleted_folders: &mut BTreeMap<&str, BTreeSet<EntryId>>,
) {
    for (d, ids) in deleted_folders.iter_mut() {
        let volume = trace.scenario.device(d).map(|spec| spec.volume);
        if let Some(dv) = trace.before(i).device(d) {
            ids.retain(|id| {
                !dv.synced.path_of(*id).is_some_and(|row| {
                    dv.tree
                        .get(&meant_on_disk(&dv.tree, volume, row))
                        .is_some_and(Kind::is_folder)
                })
            });
        }
    }
}

/// Where the renames `renames`, in order, took what was at `path`: the
/// last of [`followed`]'s places.
fn current_place(path: &str, renames: &[(String, String)]) -> Option<String> {
    followed(path, renames).pop()
}

/// Whether the person of device `d` moved the item of an entry (at one
/// of its possible `places` on the disk now, [`EntryPlaces`]) into a
/// folder the device now lists `no_longer_shared`: that folder is shut
/// out of sync like a folder chosen as not synced (3.17, R6), so the move
/// took the item out of sync, as a rename to a name outside sync does
/// (R21 part 2), and its entry's delete on Hearth is the person's (seed
/// 5685).
fn moved_into_departed(d: Option<&DeviceView>, places: &[String]) -> bool {
    let Some(d) = d else {
        return false;
    };
    places.iter().any(|now| {
        d.listed.iter().any(|(at, why)| {
            why == "no_longer_shared"
                && matches!(at, ListedAt::Device(p) if is_within(now, &nfc_path(p)) && *now != nfc_path(p))
        })
    })
}

/// The path, in NFC, of the item on the disk `tree` that a person's act
/// naming `path` reaches: the volume compares names its own way (a
/// person on a volume that folds case reaches `d1` by `D1`, as
/// `apply::apply_act` does; seeds 2136 and 1554). `path` itself when the
/// disk holds nothing so named.
fn meant_on_disk(tree: &PathTree, volume: Option<crate::name::Volume>, path: &str) -> String {
    if tree.get(path).is_some() {
        return nfc_path(path);
    }
    let want = side_key(volume, path);
    tree.entries
        .keys()
        .find(|p| side_key(volume, p) == want)
        .map_or_else(|| nfc_path(path), |p| nfc_path(p))
}

/// What a device did since the last settled point, for judging a synced
/// row by its item (R27; the lead's ruling MR27 and its sequel): the
/// person's renames in order, and the contents its requests read or
/// fetched (an upload's hash, a download's), each with the item's path on
/// Hearth and entry. The window of a row runs from the latest such read
/// of its item to the step that records it.
#[derive(Default)]
struct ItemWindow {
    renames: Vec<(String, String)>,
    reads: Vec<(String, Option<EntryId>, Hash)>,
}

impl ItemWindow {
    /// The content of the latest read of the item that stands at one of
    /// `places` or is entry `id`.
    fn last_read(&self, places: &[String], id: EntryId) -> Option<&Hash> {
        self.reads
            .iter()
            .rev()
            .find(|(p, entry, _)| *entry == Some(id) || places.contains(p))
            .map(|(_, _, h)| h)
    }
}

/// `path` and every place the renames `renames`, in order, took what was
/// there (a rename of a folder above it carries it along).
fn followed(path: &str, renames: &[(String, String)]) -> Vec<String> {
    let mut places = vec![path.to_string()];
    let mut at = path.to_string();
    for (from, to) in renames {
        if is_within(&at, from) {
            let below: Vec<&str> = at.split('/').skip(from.split('/').count()).collect();
            at = std::iter::once(to.as_str())
                .chain(below)
                .collect::<Vec<_>>()
                .join("/");
            places.push(at.clone());
        }
    }
    places
}

/// What Hearth held for the entry write `w` names, just before it: the
/// entry's path then, and its content (`None` for a folder). Found by id
/// (R50); a write without an entry (a create) names none.
fn written_entry(w: &Write, hearth: &PathTree) -> Option<(String, Option<Hash>)> {
    let id = w.entry?;
    let path = hearth.path_of(id)?;
    Some((path.clone(), hearth.hash_at(path).cloned()))
}

/// The runner's slip, if any: a write of an entry must name it (R50:
/// "every write of the contract already names its entry by id"), and its
/// `before` must be what Hearth's tree held for it (the model's review,
/// note 30: so that a runner's slip cannot excuse an engine).
fn before_problem(w: &Write, hearth: &PathTree) -> Option<(String, String)> {
    if matches!(w.op, WriteOp::CreateFile | WriteOp::Mkdir) {
        return None;
    }
    match (w.entry, written_entry(w, hearth)) {
        (None, _) => Some((
            "a write of an entry to name its id (3.17, R50)".into(),
            format!("{:?} without an entry", w.op),
        )),
        (Some(id), None) => Some((
            "a write to name an entry Hearth held (3.17, R50)".into(),
            format!("entry {id} is not in Hearth's tree before the step"),
        )),
        (Some(_), Some((_, held))) => (held != w.before).then(|| {
            (
                "a write's `before` to be what Hearth held for its entry (docs/model-needs.md)"
                    .into(),
                format!("before {:?}, Hearth held {held:?}", w.before),
            )
        }),
    }
}

/// The file contents a carried-out write removed from Hearth's current
/// files, each with its entry's path and id: what a replace or a file's
/// delete held, what a move landed on, and everything a deleted folder
/// held (Hearth's tree before the step, by id).
fn removed_by_write(w: &Write, hearth: &PathTree) -> Vec<(String, Option<EntryId>, Hash)> {
    let at = written_entry(w, hearth);
    let own_path = at.as_ref().map_or(w.path.as_str(), |(p, _)| p.as_str());
    match &w.op {
        WriteOp::Replace | WriteOp::DeleteFile => at
            .and_then(|(p, h)| h.map(|h| (p, w.entry, h)))
            .into_iter()
            .collect(),
        WriteOp::DeleteFolder => hearth
            .entries
            .iter()
            .filter(|(p, _)| is_within(p, own_path))
            .filter_map(|(p, k)| k.hash().map(|h| (p.clone(), hearth.id_at(p), h.clone())))
            .collect(),
        // A move that lands on another entry's file replaces it.
        WriteOp::Move(to) => hearth
            .hash_at(to)
            .filter(|_| hearth.id_at(to) != w.entry)
            .map(|h| (to.clone(), hearth.id_at(to), h.clone()))
            .into_iter()
            .collect(),
        WriteOp::CreateFile | WriteOp::Mkdir => Vec::new(),
    }
}

/// R27, first rule, by id (R50): the file contents write `w` removed
/// from Hearth's current files ([`removed_by_write`]) that were not the
/// content of the device's synced row for that entry when it was sent;
/// "for a folder's delete, every file at or below it on Hearth just
/// before the request is in the synced tree by its id, with that
/// content". And R21 part 3 for what a path can show of it: a folder's
/// delete takes along nothing that this device lists as not synced here
/// ("a name it cannot hold, the second of a name clash ... stays on
/// Hearth, and so do the folders above it"; [`Listings::kept_on_hearth`]).
/// A path the disk denies or Hearth refuses is not that: the person's
/// delete of a folder is still theirs to send (seed 2621). What is
/// outside sync below the folder is I10's ([`outside_sync_touched`]).
fn removed_unsynced(
    step: usize,
    dev: &str,
    w: &Write,
    before: &Snapshot,
    held: Option<&crate::trace::DeviceView>,
) -> Vec<Violation> {
    // The device as it was when the engine step that sent `w` began
    // (ruling MI3), not a row the same step wrote.
    let Some(device) = held else {
        return Vec::new();
    };
    let hearth = &before.server.tree;
    let synced_content = |id: Option<EntryId>| {
        id.and_then(|id| device.synced.path_of(id))
            .and_then(|p| device.synced.hash_at(p))
    };
    let mut out: Vec<Violation> = removed_by_write(w, hearth)
        .into_iter()
        .filter(|(_, id, hash)| synced_content(*id) != Some(hash))
        .map(|(path, id, hash)| {
            violation(
                Guarantee::I3,
                step,
                Some(dev),
                Some(&path),
                format!(
                    "content {hash}, which this request removes from Hearth, to be the device's synced content for that entry (3.17, R27, R50)"
                ),
                format!(
                    "{:?} of entry {id:?} with the synced tree holding {:?}",
                    w.op,
                    synced_content(id)
                ),
            )
        })
        .collect();
    if w.op == WriteOp::DeleteFolder {
        let listings = Listings::of(device);
        let folder = written_entry(w, hearth).map_or(w.path.clone(), |(p, _)| p);
        out.extend(
            hearth
                .entries
                .keys()
                .filter(|p| **p != folder && is_within(p, &folder))
                .filter(|p| listings.kept_on_hearth(p))
                // (An entry the device holds a synced row of, with
                // Hearth's very content, is one it syncs, whatever is
                // listed above it: the listing is of the name. The
                // simulator's seed 22968: Work's person deleted `n1.md`
                // and made `N1.MD`, so Hearth's `n1.md` is listed
                // `name_clash`; the folder's delete refused 412, Work
                // deleted what it held synced one by one (R21 part 3),
                // `n1.md/p11` with its synced, unchanged `n5`.)
                .filter(|p| {
                    let row = hearth
                        .id_at(p)
                        .and_then(|id| device.synced.path_of(id));
                    let synced_here = row.is_some_and(|r| {
                        device
                            .synced
                            .get(r)
                            .zip(hearth.get(p))
                            .is_some_and(|(k, h)| k.same_content(h))
                    });
                    !synced_here
                })
                .map(|p| {
                    violation(
                        Guarantee::I3,
                        step,
                        Some(dev),
                        Some(p),
                        "a folder's delete to leave on Hearth what this device does not sync (3.17, R21 part 3)".into(),
                        format!("deleted with {folder:?}, while listed as kept on Hearth"),
                    )
                }),
        );
    }
    out
}

/// For [`check_i3`]: what `event` adds to the windows since the last
/// settled point (the person's renames, the reads of transfers that got
/// through), or, at a settled point, the windows begun anew.
fn note_window_event(windows: &mut BTreeMap<&str, ItemWindow>, event: &Event) {
    match event {
        Event::Settled => {
            for w in windows.values_mut() {
                *w = ItemWindow::default();
            }
        }
        Event::Person {
            side: Side::Device(d),
            act: Act::Rename { from, to },
            applied: true,
        } => {
            if let Some(w) = windows.get_mut(d.as_str()) {
                w.renames.push((nfc_path(from), nfc_path(to)));
            }
        }
        Event::Engine {
            device,
            action:
                EngineAction::Request(Request {
                    kind,
                    outcome: Outcome::Done | Outcome::AnswerLost,
                }),
        } => {
            let read = match kind {
                RequestKind::Upload { path, entry, hash }
                | RequestKind::Download { path, entry, hash } => {
                    Some((nfc_path(path), *entry, hash.clone()))
                }
                _ => None,
            };
            if let (Some(read), Some(w)) = (read, windows.get_mut(device.as_str())) {
                w.reads.push(read);
            }
        }
        _ => {}
    }
}

/// R27, second rule, by id (R50): "the row for E takes a content only if
/// Hearth's entry E has held it at some step up to this one, and the
/// device's file at that row's path holds it at that step, or held it
/// when an upload answered at that step read it. Not any file of the
/// device: another file with the same bytes proves nothing about this
/// one."
///
/// The device's file at the row's path is the one whose path stands for
/// it: its own path in NFC (an item synced under the name it keeps here,
/// R10), or through a pair of listings. A row without an id is a
/// runner's slip (R50: the synced tree gives each row's id).
#[allow(
    clippy::too_many_arguments,
    reason = "one rule's inputs: the step, its device, the snapshots around it, what Hearth held, the person's renames, what the disk refuses to read, what the engine wrote and the rows it held"
)]
fn synced_without_both(
    step: usize,
    dev: &str,
    event: &Event,
    before: &Snapshot,
    after: &Snapshot,
    held: &EverHeld<'_>,
    window: Option<&ItemWindow>,
    last_seen: Option<&Shared>,
    unreadable: &dyn Fn(&str) -> bool,
    engine_wrote: &dyn Fn(&str, &str) -> bool,
    row_held: &dyn Fn(EntryId, &str) -> bool,
    unknown_hash: &BTreeSet<EntryId>,
) -> Vec<Violation> {
    let (Some(b), Some(a)) = (before.device(dev), after.device(dev)) else {
        return Vec::new();
    };
    if std::sync::Arc::ptr_eq(&b.synced, &a.synced) {
        return Vec::new();
    }
    let listings = Listings::of(a);
    let uploaded = match request(event) {
        Some((
            _,
            Request {
                kind: RequestKind::Upload { entry, hash, path },
                outcome: Outcome::Done | Outcome::AnswerLost,
            },
        )) => Some((*entry, hash, path)),
        _ => None,
    };
    let mut out = Vec::new();
    for (path, kind) in &a.synced.entries {
        let Some(hash) = kind.hash() else { continue };
        let Some(id) = a.synced.id_at(path) else {
            out.push(violation(
                Guarantee::Runner,
                step,
                Some(dev),
                Some(path),
                "every row of a synced tree to carry its entry's id (3.17, R50)".into(),
                "a row without an id".into(),
            ));
            continue;
        };
        let was = b.synced.path_of(id).and_then(|p| b.synced.hash_at(p));
        // (Or the device's last row of this entry, in this life of its
        // database, held this very content: the same row, which a trace
        // by path may show gone while its folder was replaced and back
        // under the new folder, is no content taken up. The simulator's
        // seed 20530: Lap's row of `n1.md/n2.txt` (c1) left the trace with
        // the folder Desk made a file and came back under the folder Work
        // made again; the engine's own trace shows the base never dropped.)
        if was == Some(hash) || row_held(id, hash) {
            continue;
        }
        // (Or Hearth knows no hash for the entry: the device's verified
        // etag and size stand in for it, R19.)
        let hearth_had =
            held.entries.get(&id).is_some_and(|s| s.contains(hash)) || unknown_hash.contains(&id);
        // The device's file the row stands for, judged by the item (the
        // lead's ruling MR27): at the row's path, or where the person's
        // own renames since took it, before or after the step. An engine
        // may record the place it sent (P) after a rename raced it and
        // moved the file to Q; the file at Q, unchanged, held the content
        // when the upload read it.
        let places = followed(path, window.map_or(&[][..], |w| w.renames.as_slice()));
        let holds = |tree: &PathTree| {
            tree.entries.iter().any(|(q, k)| {
                k.hash() == Some(hash) && {
                    let q = nfc_path(q);
                    places.contains(&q) || places.contains(&listings.to_hearth(&q))
                }
            })
        }; // Or the item held it when its latest read in the window took it,
        // the read being what Hearth then confirmed (the sequel to MR27,
        // races/upload-edit-12 and upload-delete-12): a later edit or
        // delete is the person's new change, judged at the next settled
        // point; an older content of the file is no such read.
        let in_window = window.is_some_and(|w| w.last_read(&places, id) == Some(hash));
        // Or, while the root is away, the disk as it was last seen with
        // the root there (the lead's ruling of 2026-12-04, the
        // simulator's quick seed 20988: "A synced row records what the
        // engine observed ... A root that goes away after the read does
        // not make the observation untrue; the row may be written down
        // while the root is away").
        let seen_before_the_root_left =
            b.root == RootState::Missing && last_seen.is_some_and(|disk| holds(disk));
        // What the disk holds counts only where the engine could read
        // it: a file the disk refuses to read (a denied path; not a file
        // in use, whose reads get through: [`Unreadable`]) was never
        // observed, whatever it holds (the lead's ruling
        // of 2026-12-05 on an unread file: "when the read succeeds, equal
        // content is one item"). A read that got through (an upload's)
        // still counts.
        // (Where the item is now: a file its person moved out of a denied
        // path is read at its new place; the property run's seed 42310.)
        let unread = places.last().is_some_and(|q| unreadable(q));
        // But a device knows what it wrote: content its own engine put at
        // the place (its download, written in this run) and no person
        // changed since is observed, even where the disk then refuses a
        // read of that path (the lead's ruling of 2026-12-05 on the
        // simulator's seed 21844). So is content the disk let its engine
        // read there before the refusal began, since its base was last
        // lost (seed 23211, [`EngineWritten::note_readable`]). R27 stays
        // for a file that came to the place while the disk refused it.
        let own_write = places.iter().any(|q| engine_wrote(q, hash));
        let file_has = ((!unread || own_write)
            && (holds(&a.tree) || holds(&b.tree) || seen_before_the_root_left))
            || in_window
            || uploaded.is_some_and(|(entry, h, p)| h == hash && (entry == Some(id) || p == path));
        if !(hearth_had && file_has) {
            out.push(violation(
                Guarantee::I3,
                step,
                Some(dev),
                Some(path),
                format!(
                    "the synced tree to take up content {hash} only when the device's file and Hearth's entry both had it (3.17, R27, R50)"
                ),
                format!(
                    "Hearth's entry {id} has held it: {hearth_had}; the device's file at that path holds it: {file_has}{}",
                    if unread { " (the disk refuses to read it)" } else { "" }
                ),
            ));
        }
    }
    out
}

/// Per (device, path in NFC), the content its engine itself put at the
/// path in this run (a step of its engine after which the disk holds
/// there a content from the engine's temporary places that the disk held
/// nowhere before: its download), until the person acts on that path or
/// a folder above it.
#[derive(Default)]
struct EngineWritten {
    /// (Device, path in NFC) to the content the engine wrote there.
    at: BTreeMap<(String, String), Hash>,
    /// (Device, content) of each file the engine moved from the disk into
    /// its temporary places (a swap's first half), while it is there:
    /// putting it back is no download (the tenth review's finding 9).
    aside: BTreeSet<(String, Hash)>,
    /// (Device, path in NFC) to the content its file held when an engine
    /// step of that device began with the disk letting it read the path
    /// ([`Self::note_readable`]): the engine could observe that content
    /// there, and a deny that comes later does not make the observation
    /// untrue (the simulator's seed 23211: Desk re-read `d1/f8.txt` after
    /// a restore, the path was denied, and the row was written after).
    /// Until the person acts on the path, or the device's base is lost.
    seen: BTreeMap<(String, String), Hash>,
}

impl EngineWritten {
    /// Takes in one step: an engine's writes, a person's acts.
    fn note(&mut self, event: &Event, before: &Snapshot, after: &Snapshot) {
        match event {
            Event::Engine { device, .. } => {
                let (Some(b), Some(a)) = (before.device(device), after.device(device)) else {
                    return;
                };
                // (A content that came from the engine's temporary places,
                // its download, and that the disk held nowhere before: no
                // file the engine moved or put back.)
                for k in b.tree.entries.values() {
                    if let Some(h) = k.hash()
                        && !a.tree.holds(h)
                        && a.temporary.contains(h)
                    {
                        self.aside.insert((device.clone(), h.clone()));
                    }
                }
                for (p, k) in &a.tree.entries {
                    let Some(h) = k.hash() else { continue };
                    if b.tree.get(p).and_then(Kind::hash) != Some(h)
                        && b.temporary.contains(h)
                        && !b.tree.holds(h)
                        && !self.aside.contains(&(device.clone(), h.clone()))
                    {
                        self.at.insert((device.clone(), nfc_path(p)), h.clone());
                    }
                }
                // A content that left the temporary places (put back, or
                // taken away after its compare, 3.7) is aside no more: a
                // later download of the same content is the engine's own
                // (the eleventh review's finding 7: one swap of any file
                // marked every later download of its content).
                self.aside
                    .retain(|(d, h)| d != device || a.temporary.contains(h));
            }
            // A lost database forgets what the engine wrote: its record of
            // the download went with it (the tenth review's finding 9).
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                self.at.retain(|(d, _), _| d != device);
                self.seen.retain(|(d, _), _| d != device);
            }
            // A restore loses every device's base (R22 part 2): what an
            // engine observed before it is read again (R27).
            Event::Admin(AdminOp::Restore) => self.seen.clear(),
            Event::Person {
                side: Side::Device(device),
                act,
                ..
            } => {
                let touched: Vec<String> = match act {
                    Act::Create { path, .. }
                    | Act::Edit { path, .. }
                    | Act::Mkdir { path }
                    | Act::Delete { path }
                    | Act::Retype { path, .. } => vec![nfc_path(path)],
                    Act::Rename { from, to } | Act::Copy { from, to } => {
                        vec![nfc_path(from), nfc_path(to)]
                    }
                };
                self.at
                    .retain(|(d, p), _| d != device || !touched.iter().any(|t| is_within(p, t)));
                self.seen
                    .retain(|(d, p), _| d != device || !touched.iter().any(|t| is_within(p, t)));
            }
            _ => {}
        }
    }

    /// Takes in what `device`'s engine could read as its step began: each
    /// file of `disk` (the disk before the step) at a path the disk does
    /// not refuse.
    fn note_readable(&mut self, device: &str, disk: &PathTree, refuses: &dyn Fn(&str) -> bool) {
        for (p, k) in &disk.entries {
            let p = nfc_path(p);
            if let Some(h) = k.hash()
                && !refuses(&p)
            {
                self.seen.insert((device.to_string(), p), h.clone());
            }
        }
    }

    /// Whether `device`'s engine could read `hash` at `path` (NFC) since
    /// its base was last lost, and no person changed it since.
    fn observed(&self, device: &str, path: &str, hash: &str) -> bool {
        self.seen
            .get(&(device.to_string(), path.to_string()))
            .is_some_and(|h| h == hash)
    }

    /// Whether `device`'s engine wrote `hash` at `path` (NFC) and no
    /// person changed it since.
    fn wrote(&self, device: &str, path: &str, hash: &str) -> bool {
        self.at
            .get(&(device.to_string(), path.to_string()))
            .is_some_and(|h| h == hash)
    }
}

/// For R27's second rule: per device and entry, the content of the last
/// synced row the device held of that entry, in this life of its
/// database. A base lost (a lost database, the confirmation of a replaced
/// root, a restore) forgets the device's rows: a row after it is taken up
/// afresh.
#[derive(Default)]
struct RowsHeld {
    /// (Device, entry) to the content its last row held.
    last: BTreeMap<(String, EntryId), Hash>,
    /// Devices whose root was replaced and not yet confirmed.
    replaced: BTreeSet<String>,
}

impl RowsHeld {
    /// Takes in the rows a step wrote: those of `now` that `then` did not
    /// hold as they are. A row still in the snapshot of the step that
    /// lost the base (the engine drops it at its next request) is not
    /// taken in again (as for seed 20711 in I8's rule).
    fn note_new(&mut self, then: &Snapshot, now: &Snapshot) {
        for (name, d) in &now.devices {
            let had = then.device(name);
            for (path, id) in &d.synced.ids {
                let Some(h) = d.synced.hash_at(path) else {
                    continue;
                };
                let old = had.is_some_and(|b| {
                    b.synced.ids.get(path) == Some(id) && b.synced.hash_at(path) == Some(h)
                });
                if !old {
                    self.last.insert((name.clone(), *id), h.clone());
                }
            }
        }
    }

    /// Forgets what a step's event loses (before its snapshot is noted).
    fn lose(&mut self, event: &Event) {
        let forget = |last: &mut BTreeMap<(String, EntryId), Hash>, device: &str| {
            last.retain(|(d, _), _| d != device);
        };
        match event {
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => forget(&mut self.last, device),
            Event::Fault {
                device,
                fault: FaultOp::RootReplaced,
            } => {
                self.replaced.insert(device.clone());
            }
            Event::Confirm { device } if self.replaced.remove(device) => {
                forget(&mut self.last, device);
            }
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound) => self.last.clear(),
            _ => {}
        }
    }

    /// Whether `device`'s last row of entry `id` held content `hash`.
    fn held(&self, device: &str, id: EntryId, hash: &str) -> bool {
        self.last
            .get(&(device.to_string(), id))
            .is_some_and(|h| h == hash)
    }
}

/// The files each device's disk refuses to read: a denied path, with
/// all below it, until its `deny-end`. Not a file in use: "in use" is
/// per operation (3.7, "an item the disk reports in use"), and the
/// fault refuses writes only, so a read of the file gets through and its
/// row may be taken up from it (the lead's ruling on the simulator's seed
/// 22967; before, the model held every file in use unread).
#[derive(Default)]
struct Unreadable {
    /// (Device, path in NFC) of each denied path.
    denied: BTreeSet<(String, String)>,
}

impl Unreadable {
    /// Takes in one step (`before` and `after` its snapshots).
    fn note(&mut self, event: &Event) {
        let Event::Fault { device, fault } = event else {
            return;
        };
        match fault {
            FaultOp::Deny(p) => {
                self.denied.insert((device.clone(), nfc_path(p)));
            }
            FaultOp::DenyEnd(p) => {
                self.denied.remove(&(device.clone(), nfc_path(p)));
            }
            _ => {}
        }
    }

    /// Whether `device`'s disk refuses to read its file at `path` (NFC).
    fn refuses(&self, device: &str, path: &str) -> bool {
        self.denied
            .iter()
            .any(|(d, p)| d == device && is_within(path, p))
    }
}

/// Whether `w` is a move of an entry that Hearth (`hearth`, before it)
/// already holds at the move's target: sync-api 9.5's repeat, answered
/// 200 with nothing changed whatever its conditions say.
fn move_already_in_place(w: &Write, hearth: &PathTree) -> bool {
    matches!((&w.op, written_entry(w, hearth)), (WriteOp::Move(to), Some((at, _))) if at == *to)
}

/// What is wrong with a carried-out write's condition, if anything,
/// against what Hearth held for its entry just before (`hearth`).
fn write_condition_problem(w: &Write, hearth: &PathTree) -> Option<(String, String)> {
    let held = written_entry(w, hearth);
    let found = format!("condition {:?} with Hearth holding {held:?}", w.condition);
    let file_version = |held: &Hash| -> Option<(String, String)> {
        match &w.condition {
            Some(Condition::Version(v)) if v == held => None,
            _ => Some((
                format!("a condition on the version Hearth held ({held})"),
                found.clone(),
            )),
        }
    };
    match (&w.op, held) {
        // A move of an entry already at its target under its name: "200
        // with the entry as it is and nothing changes ..., whatever the
        // conditions say" (sync-api 9.5, what makes a repeat safe, 8.5).
        // The condition its kind requires must still be there (8.1: 428
        // before anything is read), but its value is not judged (the
        // simulator's seed 31523: a move conditioned on `c5` of a file
        // Hearth holds as `c16`, already in place). That nothing changed
        // is `check_i3`'s ([`move_already_in_place`]).
        (WriteOp::Move(to), Some((at, held))) if at == *to => match (held, &w.condition) {
            (Some(_), Some(Condition::Version(_))) | (None, Some(Condition::Seq)) => None,
            (Some(_), _) => Some((
                "a file's move to carry a version condition, even where it is in place".into(),
                found.clone(),
            )),
            (None, _) => Some((
                "a folder's move to carry its seq, even where it is in place".into(),
                found.clone(),
            )),
        },
        (WriteOp::CreateFile | WriteOp::Mkdir, _) => match hearth.get(&w.path) {
            None => (w.condition != Some(Condition::Absent))
                .then(|| ("the create to carry If-None-Match: *".into(), found.clone())),
            Some(there) => Some((
                format!("no create over an existing entry ({there:?})"),
                found.clone(),
            )),
        },
        (WriteOp::Replace | WriteOp::DeleteFile | WriteOp::Move(_), Some((_, Some(held)))) => {
            file_version(&held)
        }
        (WriteOp::Move(_), Some((_, None))) => (w.condition != Some(Condition::Seq))
            .then(|| ("a folder's move to carry its seq".into(), found.clone())),
        (WriteOp::DeleteFolder, Some((_, None))) => {
            (w.condition != Some(Condition::UnchangedSince)).then(|| {
                (
                    "a folder's delete to carry the unchanged-since condition".into(),
                    found.clone(),
                )
            })
        }
        (WriteOp::Replace, Some((_, None))) => {
            Some(("a replace to name a file".into(), found.clone()))
        }
        // A file's delete of a folder, or a folder's delete of a file.
        (WriteOp::DeleteFolder | WriteOp::DeleteFile, Some(_)) => Some((
            "a delete to name an entry of its kind".into(),
            found.clone(),
        )),
        (
            WriteOp::Replace | WriteOp::DeleteFile | WriteOp::Move(_) | WriteOp::DeleteFolder,
            None,
        ) => Some((
            "a write to name an entry Hearth held (3.17, R50)".into(),
            found.clone(),
        )),
    }
}

/// The entries whose hash Hearth does not know, after each step of
/// `trace` (sync.md 3.17, R19; sync-api 6.10, 18.2): a file a backend act
/// made of a folder (`admin backend-retype`) is found by the scanner with
/// `hash: null` until the hashing job reaches it, which the model's words
/// do not have; a write through the API that sends its bytes gives the
/// entry a hash again. While its hash is unknown a download of it is
/// verified by size and etag only (the lead's ruling on the simulator's
/// seed 22798, its E82 and the model's M9): the device's bytes, altered
/// in flight or not, are the agreed content of that entry on that device.
pub(crate) fn hash_unknown_by_step(trace: &Trace) -> Vec<BTreeSet<EntryId>> {
    let mut now: BTreeSet<EntryId> = BTreeSet::new();
    let mut out = Vec::with_capacity(trace.steps.len());
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        match &step.event {
            Event::Admin(AdminOp::BackendRetype { path, .. }) => {
                let tree = &step.after.server.tree;
                if let Some(id) = tree.id_at(path)
                    && tree.get(path).is_some_and(|k| !k.is_folder())
                {
                    now.insert(id);
                }
            }
            Event::Engine { .. } => {
                if let Some((_, w)) = carried_write(&step.event)
                    && matches!(w.op, WriteOp::Replace | WriteOp::CreateFile)
                    && let Some(id) = w.entry.or_else(|| step.after.server.tree.id_at(&w.path))
                {
                    now.remove(&id);
                }
            }
            Event::Person {
                side: Side::Web,
                act: Act::Edit { path, .. } | Act::Create { path, .. },
                applied: true,
            } => {
                if let Some(id) = before.server.tree.id_at(path) {
                    now.remove(&id);
                }
            }
            _ => {}
        }
        out.push(now.clone());
    }
    out
}

/// Whether `device`'s file `kind` at `path` (its synced tree's place) is
/// the agreed content of an entry whose hash Hearth does not know
/// (`unknown`): the synced row there is that entry's, with this content.
fn agreed_while_hash_unknown(
    d: &DeviceView,
    path: &str,
    kind: &Kind,
    unknown: &BTreeSet<EntryId>,
) -> bool {
    d.synced.id_at(path).is_some_and(|id| unknown.contains(&id))
        && d.synced
            .get(path)
            .is_some_and(|r| r.hash().is_some() && r.hash() == kind.hash())
}

/// For [`check_i8`]: where rows may be absent under a mount's folder
/// waiting at its old place (`waiting_mount_folders`): only after a resync
/// without history (a restore, a lost database) while it waits (the lead's
/// scoping of his ruling, the twelfth review's note 5).
#[derive(Default)]
struct WaitingRows {
    /// Per device, the step of its last resync without history.
    resynced: BTreeMap<String, usize>,
    /// Per (device, folder in NFC), the settled point from which the folder
    /// has waited.
    since: BTreeMap<(String, String), usize>,
}

impl WaitingRows {
    /// Takes in step `i`.
    fn note(&mut self, i: usize, step: &Step) {
        match &step.event {
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound) => {
                for name in step.after.devices.keys() {
                    self.resynced.insert(name.clone(), i);
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                self.resynced.insert(device.clone(), i);
            }
            Event::Settled => {
                for (name, d) in &step.after.devices {
                    let now = waiting_mount_folders(d);
                    self.since.retain(|(n, f), _| n != name || now.contains(f));
                    for folder in now {
                        self.since.entry((name.clone(), folder)).or_insert(i);
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether device `name` (`d`) may hold no row for its item at `path`.
    fn excuses(&self, name: &str, d: &DeviceView, path: &str) -> bool {
        waiting_mount_folders(d).iter().any(|folder| {
            is_within(&nfc_path(path), folder)
                && self
                    .since
                    .get(&(name.to_string(), folder.clone()))
                    .zip(self.resynced.get(name))
                    .is_some_and(|(since, resync)| resync > since)
        })
    }
}

/// For [`check_i8`]: the device's folders (NFC) of a mount waiting at
/// their old place while the person's folder holds the mount's new one:
/// listed `other_name:<the mount's place>`, that place listed
/// `mount_place_taken` on Hearth's side. What is under such a folder
/// stays rowless while it waits after a resync without history (the
/// lead's ruling of 2026-12-05 on the restore case: "a resync without
/// history (R22) rebuilds rows only where the device and Hearth meet at
/// the same place", scoped by him: a device that kept its history and
/// drops such a row is reported); once the folder has moved, the listing
/// is gone and the rows are required again.
fn waiting_mount_folders(d: &DeviceView) -> Vec<String> {
    d.listed
        .iter()
        .filter_map(|(at, why)| {
            let ListedAt::Device(p) = at else {
                return None;
            };
            let target = why.strip_prefix("other_name:")?;
            let waits = d
                .listed
                .get(&ListedAt::Hearth(target.to_string()))
                .is_some_and(|code| code == "mount_place_taken");
            waits.then(|| nfc_path(p))
        })
        .collect()
}

/// For [`check_i8`] at settled point `i`: every name on Hearth in NFC.
fn names_not_nfc(i: usize, server: &PathTree) -> Vec<Violation> {
    server
        .entries
        .keys()
        .filter(|path| nfc_path(path) != **path)
        .map(|path| {
            violation(
                Guarantee::I8,
                i,
                None,
                Some(path),
                "names on Hearth in NFC".into(),
                "a name not in NFC".into(),
            )
        })
        .collect()
}

/// For [`check_i8`]: whether Hearth holds at `hearth` what the device's
/// item `kind` holds: the same content, or, for an entry whose hash
/// Hearth does not know, the device's verified bytes (the etag and size
/// stand in for the hash, I8 and R19).
fn held_as_hearth(
    server: &PathTree,
    hearth: &str,
    d: &DeviceView,
    kind: &Kind,
    unknown: &BTreeSet<EntryId>,
) -> bool {
    server.get(hearth).is_some_and(|k| {
        k.same_content(kind)
            || (!k.is_folder() && agreed_while_hash_unknown(d, hearth, kind, unknown))
    })
}

/// For I4 and I5: whether a device file at `path` is a download of an
/// entry whose hash Hearth does not know, Hearth holding that entry at
/// the same place (`hearth`): the bytes were verified by size and etag
/// only (R19), placed before or with their row. Asked only of a device
/// whose downloads were altered in flight (`check_i4_i5`): a complete
/// download of the announced size and etag holds no other content.
fn downloaded_while_hash_unknown(
    path: &str,
    hearth: &PathTree,
    unknown: &BTreeSet<EntryId>,
) -> bool {
    hearth
        .id_at(&nfc_path(path))
        .is_some_and(|id| unknown.contains(&id))
}

/// For [`check_i4_i5`]: counts one download of `device` against its
/// `corrupt <n>` fault, if one is armed (`to_alter`: downloads left until
/// the altered one), and whether this download is the one it alters.
fn downloaded_altered<'a>(to_alter: &mut BTreeMap<&'a str, u32>, device: &'a str) -> bool {
    match to_alter.get(device).copied() {
        None => false,
        Some(left) if left <= 1 => {
            to_alter.remove(device);
            true
        }
        Some(left) => {
            to_alter.insert(device, left - 1);
            false
        }
    }
}

/// The contents a person's rename at step `i` brought into a device's
/// tree from the engine's own places (a name of the engine's, such as its
/// folder `.hearthsync`, which the tree does not show): the engine wrote
/// them whole there, and the person's move makes them no less whole (the
/// lead's ruling on the simulator's seed 23547: the engine's folder
/// renamed to `d8/d10`, its marker now at `d8/d10/root`). A content an
/// engine step itself shows at a real name is judged as before.
fn moved_out_of_the_engines_places(trace: &Trace, i: usize) -> Vec<Hash> {
    let Event::Person {
        side: Side::Device(device),
        act: Act::Rename { from, to },
        applied: true,
    } = &trace.steps[i].event
    else {
        return Vec::new();
    };
    let Some(volume) = trace.scenario.device(device).map(|spec| spec.volume) else {
        return Vec::new();
    };
    if !engine_named(from, volume) {
        return Vec::new();
    }
    let to = nfc_path(to);
    trace.steps[i].after.device(device).map_or_default(|d| {
        d.tree
            .entries
            .iter()
            .filter(|(p, _)| is_within(&nfc_path(p), &to))
            .filter_map(|(_, k)| k.hash().cloned())
            .collect()
    })
}

/// I4 and I5 (sync.md 2): "A file is never visible at its real name half
/// written, on disk or on Hearth"; "a download becomes visible only after
/// its SHA-256 equals the hash Hearth holds; an upload is committed by
/// Hearth only if the hash of what it received equals the hash the client
/// computed from disk".
///
/// Observable consequence: every file at a real name, on every disk and
/// on Hearth, at every step, holds a content some person saved (or that
/// was there at the start, or that a backend act wrote). A content nobody
/// saved is a torn or altered one. On Hearth that is I5 (it committed
/// bytes it should have refused); on a device it is I5 when an altered
/// download was injected there before, else I4.
#[must_use]
pub fn check_i4_i5(trace: &Trace) -> Vec<Violation> {
    let mut known: BTreeSet<Hash> = all_contents(&trace.start);
    let unknown_hash = hash_unknown_by_step(trace);
    let mut corrupted: BTreeSet<&str> = BTreeSet::new();
    // Per device, how many downloads from now the one a `corrupt <n>`
    // fault alters is ("the n-th download's bytes are altered in flight",
    // the scenario's definition; the thirteenth review's finding 3: the
    // first was taken, whatever `n`), and the paths (NFC) of the
    // downloads so altered: R19's excuse covers only the download whose
    // read the fault altered (the lead's ruling on the twelfth review's
    // finding 2), never another.
    let mut to_alter: BTreeMap<&str, u32> = BTreeMap::new();
    let mut altered_at: BTreeSet<(&str, String)> = BTreeSet::new();
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Person {
                act,
                applied: true,
                side,
            } => {
                known.extend(act_content(
                    &trace.scenario.devices,
                    act,
                    side,
                    trace.before(i),
                ));
                known.extend(moved_out_of_the_engines_places(trace, i));
            }
            Event::Fault {
                device,
                fault: FaultOp::Corrupt(n),
            } => {
                corrupted.insert(device);
                to_alter.insert(device, (*n).max(1));
            }
            // A program's write into a file under its temporary name is
            // saved by its person (`fault edit-after-rename`).
            Event::Fault {
                fault: FaultOp::EditAfterRename(_, content),
                ..
            } => {
                known.insert(content.clone());
            }
            // The n-th download of a device after its `corrupt <n>` fault
            // is the one the fault altered.
            Event::Engine {
                device,
                action:
                    EngineAction::Request(Request {
                        kind: RequestKind::Download { path, .. },
                        ..
                    }),
            } if downloaded_altered(&mut to_alter, device) => {
                altered_at.insert((device.as_str(), nfc_path(path)));
            }
            // A share's content and a restored backup were saved by
            // people before (they come from Hearth's own past); a backend
            // act writes what it writes (R37, R52).
            Event::Admin(
                AdminOp::ShareArrive { .. }
                | AdminOp::Restore
                | AdminOp::BackendEdit { .. }
                | AdminOp::BackendRetype { .. },
            ) => {
                known.extend(all_contents(&step.after));
            }
            _ => {}
        }
        for (path, kind) in &step.after.server.tree.entries {
            if let Some(h) = kind.hash()
                && !known.contains(h)
            {
                out.push(violation(
                    Guarantee::I5,
                    i,
                    engine_device(&step.event),
                    Some(path),
                    "Hearth to hold only whole, verified contents".into(),
                    format!("content {h}, which nobody saved"),
                ));
            }
        }
        for (name, d) in &step.after.devices {
            for (path, kind) in &d.tree.entries {
                // (R19 relaxes the hash check only: the bytes of a
                // hash-null download are still a complete download of the
                // announced size and etag, which only an alteration in
                // flight, a `corrupt` fault on that device, can give
                // another content; any other content nobody saved is torn,
                // I4: the eleventh review's finding 3 and the lead's
                // ruling on it.)
                let altered = altered_at.contains(&(name.as_str(), nfc_path(path)));
                if let Some(h) = kind.hash()
                    && !known.contains(h)
                    && !(altered
                        && (agreed_while_hash_unknown(d, path, kind, &unknown_hash[i])
                            || downloaded_while_hash_unknown(
                                path,
                                &step.after.server.tree,
                                &unknown_hash[i],
                            )))
                {
                    let g = if corrupted.contains(name.as_str()) {
                        Guarantee::I5
                    } else {
                        Guarantee::I4
                    };
                    out.push(violation(
                        g,
                        i,
                        Some(name),
                        Some(path),
                        "only whole, verified contents at real names".into(),
                        format!("content {h}, which nobody saved"),
                    ));
                }
            }
        }
    }
    out
}

/// Every content of a snapshot at real names, on Hearth and on every
/// disk, and in what Hearth kept and the devices' own places.
fn all_contents(s: &Snapshot) -> BTreeSet<Hash> {
    let mut out: BTreeSet<Hash> = s.server.tree.hash_counts().into_keys().collect();
    out.extend(s.server.kept.values().flatten().cloned());
    for d in s.devices.values() {
        out.extend(d.tree.hash_counts().into_keys());
        out.extend(d.recovered.iter().cloned());
        out.extend(d.trash.iter().map(|(_, h)| h.clone()));
    }
    out
}

/// The contents a person's act brings into the world.
#[must_use]
pub fn act_content(
    devices: &[crate::scenario::DeviceSpec],
    act: &Act,
    side: &Side,
    before: &Snapshot,
) -> Vec<Hash> {
    let found =
        |path: &str| side_tree(devices, side, before).and_then(|(t, v)| find_on_side(t, v, path));
    match act {
        Act::Create { content, .. } | Act::Edit { content, .. } => vec![content.clone()],
        // A folder becoming a file makes a content; a file becoming a
        // folder makes none.
        Act::Retype { path, content } => match found(path) {
            Some(Kind::Folder) => vec![content.clone()],
            _ => Vec::new(),
        },
        Act::Copy { from, .. } => found(from)
            .and_then(|k| k.hash().cloned())
            .into_iter()
            .collect(),
        Act::Mkdir { .. } | Act::Rename { .. } | Act::Delete { .. } => Vec::new(),
    }
}

/// The act on Hearth a backend act amounts to for the person's tree (the
/// scanner announces it like any change: R37, R52): an edit, a delete, a
/// type change. `None` for an admin act that is not one.
#[must_use]
pub fn backend_act(op: &AdminOp) -> Option<Act> {
    match op {
        AdminOp::BackendEdit { path, content } => Some(Act::Edit {
            path: path.clone(),
            content: content.clone(),
        }),
        AdminOp::BackendDelete { path } => Some(Act::Delete { path: path.clone() }),
        AdminOp::BackendRetype { path, content } => Some(Act::Retype {
            path: path.clone(),
            content: content.clone(),
        }),
        _ => None,
    }
}

/// The tree of the side an act was made on, and how that side compares
/// names: a device by its volume's key, Hearth in NFC.
#[must_use]
pub fn side_tree<'a>(
    trace_devices: &[crate::scenario::DeviceSpec],
    side: &Side,
    s: &'a Snapshot,
) -> Option<(&'a PathTree, Option<crate::name::Volume>)> {
    match side {
        Side::Web => Some((&s.server.tree, None)),
        Side::Device(d) => {
            let volume = trace_devices
                .iter()
                .find(|x| x.name == *d)
                .map(|x| x.volume);
            s.device(d).map(|t| (&*t.tree, volume))
        }
    }
}

/// A path as a side compares it: each name as the volume itself does
/// ([`crate::name::volume_key`]), or in NFC on Hearth.
#[must_use]
pub fn side_key(volume: Option<crate::name::Volume>, path: &str) -> String {
    match volume {
        Some(v) => path
            .split('/')
            .map(|n| crate::name::volume_key(v, n))
            .collect::<Vec<_>>()
            .join("/"),
        None => nfc_path(path),
    }
}

/// The entry a person on that side means by `path`.
#[must_use]
pub fn find_on_side<'a>(
    tree: &'a PathTree,
    volume: Option<crate::name::Volume>,
    path: &str,
) -> Option<&'a Kind> {
    let want = side_key(volume, path);
    tree.get(path).or_else(|| {
        tree.entries
            .iter()
            .find(|(p, _)| side_key(volume, p) == want)
            .map(|(_, k)| k)
    })
}

/// The entry at `path` in `tree`, comparing paths in NFC.
#[must_use]
pub fn find_by_nfc<'a>(tree: &'a PathTree, path: &str) -> Option<&'a Kind> {
    let want = nfc_path(path);
    tree.get(path).or_else(|| {
        tree.entries
            .iter()
            .find(|(p, _)| nfc_path(p) == want)
            .map(|(_, k)| k)
    })
}

/// I6 (sync.md 2 and 3.11; 3.17, R5, R22): "A missing, empty or
/// unmounted sync root is never read as 'the person deleted
/// everything'"; after a restored server (a changed epoch, an answer
/// that cannot be true) "the device resyncs that mount as after a lost
/// database ... Nothing is deleted on either side and nothing is
/// replaced without both contents being kept"; and a confirmed replaced
/// root "is synced as after a lost database ... Nothing is deleted on
/// either side because of it".
///
/// Checked: while a device's root is missing or replaced, its engine
/// deletes and moves nothing on Hearth, and removes nothing from Hearth's
/// tree. From a restore, and from the confirmation of a replaced root,
/// to the next settled point the devices concerned are held to a resync
/// without history ([`resync_without_history`]; the model's review, note
/// 20: the finding then names the ruling).
#[must_use]
pub fn check_i6(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        let Some(b) = before.device(dev) else {
            continue;
        };
        if b.root == RootState::Present {
            continue;
        }
        if let Some((_, w)) = carried_write(&step.event)
            && matches!(
                w.op,
                WriteOp::DeleteFile | WriteOp::DeleteFolder | WriteOp::Move(_)
            )
        {
            out.push(violation(
                Guarantee::I6,
                i,
                Some(dev),
                Some(&w.path),
                format!("no delete or move on Hearth while the root is {:?}", b.root),
                format!("{:?}", w.op),
            ));
        }
        for path in before.server.tree.entries.keys() {
            if !step.after.server.tree.entries.contains_key(path) {
                out.push(violation(
                    Guarantee::I6,
                    i,
                    Some(dev),
                    Some(path),
                    format!("nothing removed from Hearth while the root is {:?}", b.root),
                    "removed".into(),
                ));
            }
        }
    }
    out.extend(resync_without_history(
        trace,
        Guarantee::I6,
        |i, event| match event {
            Event::Admin(AdminOp::Restore) => Some(
                trace
                    .scenario
                    .devices
                    .iter()
                    .map(|d| d.name.as_str())
                    .collect(),
            ),
            Event::Confirm { device }
                if trace
                    .before(i)
                    .device(device)
                    .is_some_and(|d| d.root == RootState::Replaced) =>
            {
                Some(vec![device.as_str()])
            }
            _ => None,
        },
    ));
    out
}

/// What one device has seen since it lost its history (its database, the
/// server's past at a restore, or its root replaced).
#[derive(Debug, Default)]
struct SinceLoss<'a> {
    /// The contents Hearth's current files have held since then.
    on_hearth: BTreeSet<&'a Hash>,
    /// The contents the device's synced tree has taken up since then: by
    /// an adoption of equal contents, a verified download or an answered
    /// upload (R48: "An entry enters it only by an adoption ..., made
    /// after the loss").
    adopted: BTreeSet<Hash>,
    /// The contents this device's person replaced, deleted or took out
    /// of sync since then, after the engine had taken them up (R48:
    /// "after the engine had adopted, downloaded or uploaded it since the
    /// loss").
    by_person: BTreeSet<Hash>,
    /// Hearth's tree as last read into `on_hearth` (snapshots share the
    /// trees that did not change).
    read: Option<&'a Shared>,
}

/// The files an act on a device's disk takes out of what that device
/// syncs: the ones it replaces or deletes ([`crate::outcome::superseded`])
/// and the ones it renames to a name outside sync, which "is, for sync,
/// deleted there" (3.17, R21 part 2). Whether the new path is outside
/// sync is read generously (any name on it that a folder or a file of
/// that name would have ignored): this list only widens what the device
/// may then delete on Hearth, and a name that is not ignored after all
/// is a plain rename, which deletes nothing.
fn taken_out_of_sync(trace: &Trace, device: &str, act: &Act, before: &Snapshot) -> Vec<Hash> {
    let side = Side::Device(device.to_string());
    let mut out: Vec<Hash> =
        crate::outcome::superseded(&trace.scenario.devices, act, &side, before)
            .into_iter()
            .map(|file| file.hash)
            .collect();
    if let Act::Rename { from, to } = act
        && let Some((tree, volume)) = side_tree(&trace.scenario.devices, &side, before)
        && let Some(v) = volume
        && (engine_named(to, v)
            || to
                .split('/')
                .enumerate()
                .any(|(n, name)| crate::name::is_ignored(name, n == 0, true))
            || crate::name::is_ignored(base_name(to), !to.contains('/'), false))
    {
        let from_key = side_key(volume, from);
        out.extend(
            tree.entries
                .iter()
                .filter(|(p, _)| is_within(&side_key(volume, p), &from_key))
                .filter_map(|(_, k)| k.hash().cloned()),
        );
    }
    out
}

/// A resync without history (I12; 3.17, R5, R13, R22, R48): from the
/// event that takes a device's history (`starts` names the devices it
/// concerns, for step `i`) until the next settled point. "After the loss
/// the mount's synced tree is empty. An entry enters it only by an
/// adoption of equal contents, a verified download or an answered
/// upload, made after the loss. From then on I2 and R27 are the whole
/// rule", which a judge sees, from the loss to the next settled point,
/// as R48's two points made exact:
///
/// - "a content leaves a disk's real names by the engine's hand only if
///   Hearth's current files hold it, or have held it at some moment
///   since the loss". Hearth's versions and trash are not enough: a
///   restored Hearth does not have what it kept after the backup, and
///   the computer's trash is no place for the newer bytes either;
/// - "a content is removed from Hearth's current files by a device's
///   request only if it is still among them afterwards (a move), or that
///   device's person replaced, deleted or took out of sync that item
///   after the engine had adopted, downloaded or uploaded it since the
///   loss". So a delete or an edit made before the loss and not sent is
///   never sent: the file comes back (R13), or the edit goes up as a
///   conflict copy (R22 part 2).
///
/// Reported under `guarantee`.
fn resync_without_history<'a>(
    trace: &'a Trace,
    guarantee: Guarantee,
    starts: impl Fn(usize, &'a Event) -> Option<Vec<&'a str>>,
) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut since: BTreeMap<&str, SinceLoss<'a>> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        // What Hearth held before this step counts only for a device
        // whose loss is before that state (the state before a restore's
        // own step is the Hearth that was lost).
        for seen in since.values_mut() {
            let tree = &before.server.tree;
            if !seen
                .read
                .is_some_and(|read| std::sync::Arc::ptr_eq(read, tree))
            {
                seen.on_hearth
                    .extend(tree.entries.values().filter_map(Kind::hash));
                seen.read = Some(tree);
            }
        }
        if let Some(devices) = starts(i, &step.event) {
            for device in devices {
                since.insert(device, SinceLoss::default());
            }
        }
        match &step.event {
            Event::Settled => since.clear(),
            Event::Person {
                side: Side::Device(device),
                act,
                applied: true,
            } => {
                if let Some(seen) = since.get_mut(device.as_str()) {
                    let gone = taken_out_of_sync(trace, device, act, before);
                    let adopted: Vec<Hash> = gone
                        .into_iter()
                        .filter(|h| seen.adopted.contains(h))
                        .collect();
                    seen.by_person.extend(adopted);
                }
            }
            _ => {}
        }
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let (Some(seen), Some(b), Some(a)) = (
            since.get_mut(dev),
            before.device(dev),
            step.after.device(dev),
        ) else {
            continue;
        };
        let hearth_after = &step.after.server.tree;
        if !std::sync::Arc::ptr_eq(&b.tree, &a.tree) {
            for (path, kind) in &b.tree.entries {
                if let Some(h) = kind.hash()
                    && !a.tree.holds(h)
                    && !hearth_after.holds(h)
                    && !seen.on_hearth.contains(h)
                    && !kept_in_recovered(a, h)
                {
                    out.push(violation(
                        guarantee,
                        i,
                        Some(dev),
                        Some(path),
                        "without its history a device removes or replaces no file whose content Hearth's current files lack (3.17, R22, R48; I12)".into(),
                        format!("content {h} left the device's real names"),
                    ));
                }
            }
        }
        if let Some((_, w)) = carried_write(&step.event) {
            for (path, _, h) in removed_by_write(w, &before.server.tree) {
                if !seen.by_person.contains(&h) && !hearth_after.holds(&h) {
                    out.push(violation(
                        guarantee,
                        i,
                        Some(dev),
                        Some(&path),
                        "without its history a device removes from Hearth only what its person replaced or deleted after the engine took it up since (3.17, R13, R22, R48; I12)".into(),
                        format!("{:?} removed content {h}", w.op),
                    ));
                }
            }
        }
        if !std::sync::Arc::ptr_eq(&b.synced, &a.synced) {
            for h in a.synced.entries.values().filter_map(Kind::hash) {
                if !b.synced.holds(h) {
                    seen.adopted.insert(h.clone());
                }
            }
        }
    }
    out
}

/// The listing codes whose item a settled device may try again on its
/// slow timer (3.17, R25: "an item it lists as waiting for a lock, quota
/// or the scanner"; R46). Not `refused:virus` ("do not retry until its
/// content changes", sync-api 14.2) and not `refused:forbidden`.
const SLOW_RETRY_CODES: [&str; 4] = [
    "refused:locked",
    "refused:quota",
    "refused:scan_unavailable",
    // A file the disk reports in use: "then retried on the slow timer and
    // on any hint (R46)" (sync.md 3.10, Hearth main c609e721).
    "in_use",
];

/// The listed item a settled device's request is a slow retry of (3.17,
/// R25, R46): a write to Hearth (an upload's bytes, or a write of
/// sync-api 9) at or below a path the device lists with one of
/// [`SLOW_RETRY_CODES`], given as that listing's Hearth path and its
/// code. `None` for a request that is no such retry: a download, a read
/// (the feed, a tree, the mounts, the hello, the hash check), a write
/// elsewhere.
fn slow_retry_of(kind: &RequestKind, device: Option<&DeviceView>) -> Option<(String, String)> {
    // A download is the retry only of an item in use: it is the download
    // that could not be put in place (3.10).
    let (path, download) = match kind {
        RequestKind::Upload { path, .. } => (path, false),
        RequestKind::Write(w) => (&w.path, false),
        RequestKind::Download { path, .. } => (path, true),
        _ => return None,
    };
    let d = device?;
    let listings = Listings::of(d);
    d.listed.iter().find_map(|(at, code)| {
        if !SLOW_RETRY_CODES.contains(&code.as_str()) || (download && code != "in_use") {
            return None;
        }
        let listed = match at {
            ListedAt::Hearth(listed) => listed.clone(),
            ListedAt::Device(listed) => listings.to_hearth(listed),
            ListedAt::Recovered(_) => return None,
        };
        is_within(path, &listed).then(|| (listed, code.clone()))
    })
}

/// What a settled device may send (3.17, R25 and R46): "nothing but:
/// `/sync/wait`, again each time one ends; `/sync/ack`, once per mount
/// after its last batch; the token's rotation when it is due; and the
/// slow timer's retry of an item it lists as waiting for a lock, quota
/// or the scanner". Counted per device from the settled point until an
/// event gives that device something to do ([`check_i7_quiescence`]).
#[derive(Debug, Default)]
struct Quiet {
    /// The devices that are settled and have had nothing to do since.
    on: BTreeSet<String>,
    /// Acks per device since its settled point.
    acks: BTreeMap<String, usize>,
    /// Token rotations per device since its settled point.
    rotations: BTreeMap<String, usize>,
    /// Per device, the item its last request was a retry of: the
    /// requests of one write (a session's start, chunks, finish) are one
    /// attempt.
    attempting: BTreeMap<String, Option<String>>,
    /// Per device, an item whose retry was refused again: "followed by no
    /// other request" for it until the device waits.
    refused_again: BTreeMap<String, Option<String>>,
    /// Per (device, listed item), the times attempts began (R46: "at most
    /// once per period of the slow timer").
    attempts: BTreeMap<(String, String), Vec<i64>>,
}

impl Quiet {
    /// The devices settle: everything counted starts again.
    fn settle(&mut self, devices: impl Iterator<Item = String>) {
        *self = Quiet {
            on: devices.collect(),
            attempts: std::mem::take(&mut self.attempts),
            ..Quiet::default()
        };
    }

    /// What is wrong with `request` from `device` at `time` while quiet,
    /// if anything. `mounts` is how many mounts the person has.
    fn problem(
        &mut self,
        device: &str,
        request: &Request,
        view: Option<&DeviceView>,
        mounts: usize,
        time: i64,
        cfg: &CheckConfig,
    ) -> Option<&'static str> {
        let retry = slow_retry_of(&request.kind, view);
        let previous = self.attempting.insert(
            device.to_string(),
            retry.as_ref().map(|(item, _)| item.clone()),
        );
        match request.kind {
            RequestKind::Wait => {
                self.refused_again.remove(device);
                return None;
            }
            RequestKind::Ack => {
                let n = self.acks.entry(device.to_string()).or_insert(0);
                *n += 1;
                return (*n > mounts)
                    .then_some("at most one ack per mount once settled (3.17, R25, R46)");
            }
            RequestKind::TokenRotation => {
                let n = self.rotations.entry(device.to_string()).or_insert(0);
                *n += 1;
                return (*n > 1)
                    .then_some("at most one token rotation once settled (3.17, R25, R46)");
            }
            _ => {}
        }
        let Some((item, code)) = retry else {
            return Some(
                "only the wait, an ack per mount, the token's rotation and the slow retry of a listed item once settled (3.17, R25, R46)",
            );
        };
        self.attempt(
            device,
            previous.flatten().as_deref(),
            &item,
            &code,
            time,
            cfg,
        )
    }

    /// A settled device's disk operation that the disk refused (3.10): a
    /// retry of the file it lists `in_use` at that path, held to the slow
    /// timer like any retry, and itself a retry refused again.
    fn disk_refused(
        &mut self,
        device: &str,
        path: &str,
        view: Option<&DeviceView>,
        time: i64,
        cfg: &CheckConfig,
    ) -> Option<&'static str> {
        let item = view.and_then(|d| {
            let listings = Listings::of(d);
            d.listed.iter().find_map(|(at, code)| match at {
                ListedAt::Device(listed) if code == "in_use" && is_within(path, listed) => {
                    Some(listings.to_hearth(listed))
                }
                _ => None,
            })
        });
        let Some(item) = item else {
            return Some(
                "no disk operation once settled but the slow retry of an item listed in use (3.10, R46)",
            );
        };
        let previous = self
            .attempting
            .insert(device.to_string(), Some(item.clone()));
        let found = self.attempt(
            device,
            previous.flatten().as_deref(),
            &item,
            "in_use",
            time,
            cfg,
        );
        self.refused_again.insert(device.to_string(), Some(item));
        found
    }

    /// One more request or disk operation of a slow retry of `item`
    /// (listed with `code`), after `previous`, the item of the device's
    /// last one: "a retry refused again ... followed by no other request
    /// for it until a wait", and at most once per period (R46).
    fn attempt(
        &mut self,
        device: &str,
        previous: Option<&str>,
        item: &str,
        code: &str,
        time: i64,
        cfg: &CheckConfig,
    ) -> Option<&'static str> {
        if self
            .refused_again
            .get(device)
            .is_some_and(|r| r.as_deref() == Some(item))
        {
            return Some(
                "a retry refused again to be followed by no other request for its item (3.17, R46)",
            );
        }
        // A new attempt: the period since the last ones (one more at a
        // lock's `until`, which a trace does not show, R46).
        if previous != Some(item) {
            let starts = self
                .attempts
                .entry((device.to_string(), item.to_string()))
                .or_default();
            let (period, allowed) = if code == "refused:locked" {
                (cfg.lock_period_us, 2)
            } else {
                (cfg.slow_period_us, 1)
            };
            let recent = starts.iter().filter(|t| time - **t < period).count();
            starts.push(time);
            if recent >= allowed {
                return Some(
                    "each listed item retried at most once per period of the slow timer (3.17, R46)",
                );
            }
        }
        None
    }

    /// What the answer to a retry says (R46): "One answered 404, 409 or
    /// 412 shows that the device's picture is old: that answer is an
    /// event like a wait's, the device is no longer settled"; one
    /// answered with the same refusal "changes nothing and is followed by
    /// no other request".
    fn answered(&mut self, device: &str, request: &Request) {
        let Outcome::Refused(status, _) = &request.outcome else {
            return;
        };
        if matches!(status, 404 | 409 | 412) {
            self.on.remove(device);
        } else if let Some(Some(item)) = self.attempting.get(device) {
            self.refused_again
                .insert(device.to_string(), Some(item.clone()));
        }
    }
}

/// I7, quiescence and bounded steps (sync.md 2): "every device reaches
/// the same tree as Hearth in bounded steps, and then makes no further
/// requests except the feed's wait (quiescence: no sync loops; 3.17, R25
/// lists exactly what a settled device may send)".
///
/// Checked: after each `Settled`, each device, until an event gives that
/// device something to do, sends only what R25 and R46 allow ([`Quiet`])
/// and changes nothing on disk; and the engine steps run since the last
/// outside event before `Settled` stay within the bound. What gives a
/// device something to do (the model's review, note 26): its own
/// person's act, a fault on it, its person's confirmation or "Remove",
/// and any change on Hearth (a web person's or the operator's act, or
/// another device's write), which every device may have to fetch; a retry answered 404, 409 or
/// 412 (R46). A recorded network change gives a device nothing to do
/// (R25: "it ends its open wait and starts a new one, and nothing
/// else"). A device still paused at `Settled` is a runner fault (it must
/// confirm first, docs/model-needs.md).
#[must_use]
pub fn check_i7_quiescence(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut since_outside = 0usize;
    let mut quiet = Quiet::default();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Settled => {
                if since_outside > cfg.settle_bound {
                    out.push(violation(
                        Guarantee::I7,
                        i,
                        None,
                        None,
                        format!("settled within {} engine steps", cfg.settle_bound),
                        format!("{since_outside} engine steps"),
                    ));
                }
                out.extend(paused_at_settled(i, &step.after));
                quiet.settle(step.after.devices.keys().cloned());
            }
            // The runner's own bound was passed before the engines came
            // to rest: "in bounded steps ... (quiescence: no sync loops)".
            Event::Stuck { reason } => out.push(violation(
                Guarantee::I7,
                i,
                None,
                None,
                "every device at rest in bounded steps after the last change (no sync loops)"
                    .into(),
                format!("the runner gave up: {reason}"),
            )),
            Event::Engine { device, action } => {
                since_outside += 1;
                // A death ends the settled life (not the bound): R25 again
                // from the next settled point.
                if matches!(action, EngineAction::Died) {
                    quiet.on.remove(device);
                    continue;
                }
                let before = trace.before(i);
                // A change on Hearth by one device's engine is news every
                // other device must fetch.
                let (b, a) = (&before.server.tree, &step.after.server.tree);
                if !std::sync::Arc::ptr_eq(b, a) && b != a {
                    quiet.on.retain(|d| d == device);
                }
                if !quiet.on.contains(device) {
                    continue;
                }
                let problem = match action {
                    EngineAction::Request(r) => {
                        let found = quiet.problem(
                            device,
                            r,
                            trace.held(i, device),
                            before.server.mounts.len(),
                            step.after.time,
                            cfg,
                        );
                        quiet.answered(device, r);
                        found
                    }
                    EngineAction::Disk(_) => Some("no change on disk once settled"),
                    EngineAction::DiskRefused { path, .. } => quiet.disk_refused(
                        device,
                        path,
                        before.device(device),
                        step.after.time,
                        cfg,
                    ),
                    // (A death is handled above: a dead engine is not
                    // quiet.)
                    EngineAction::Note(_) | EngineAction::Died => None,
                };
                if let Some(expected) = problem {
                    out.push(violation(
                        Guarantee::I7,
                        i,
                        Some(device),
                        None,
                        expected.into(),
                        format!("{action:?}"),
                    ));
                }
            }
            Event::Fault {
                fault: FaultOp::NetworkChange,
                ..
            } => since_outside = 0,
            Event::Person {
                side: Side::Device(device),
                ..
            }
            | Event::Fault { device, .. }
            | Event::Confirm { device }
            | Event::Remove { device, .. } => {
                since_outside = 0;
                quiet.on.remove(device);
            }
            Event::Person {
                side: Side::Web, ..
            }
            | Event::Admin(_) => {
                since_outside = 0;
                quiet.on.clear();
            }
        }
    }
    out
}

/// A device still paused at `Settled`: the runner's fault (it must
/// confirm first, docs/model-needs.md).
fn paused_at_settled(i: usize, after: &Snapshot) -> Vec<Violation> {
    after
        .devices
        .iter()
        .filter_map(|(name, d)| {
            d.paused.as_ref().map(|why| {
                violation(
                    Guarantee::Runner,
                    i,
                    Some(name),
                    None,
                    "no device paused at Settled (confirm first)".into(),
                    format!("paused: {why}"),
                )
            })
        })
        .collect()
}

/// Whether a path is outside sync by the default ignore rules: any name
/// on it ignored (sync.md 3.14, 3.17 R16).
#[must_use]
pub fn ignored_path(tree: &PathTree, path: &str) -> bool {
    let names: Vec<&str> = path.split('/').collect();
    names.iter().enumerate().any(|(i, n)| {
        let here = names[..=i].join("/");
        let folder = i + 1 < names.len() || tree.get(&here).is_some_and(Kind::is_folder);
        crate::name::is_ignored(n, i == 0, folder)
    })
}

/// Whether any name on `path` is one of the engine's own (3.17, R14), as
/// `volume` compares names.
#[must_use]
pub fn engine_named(path: &str, volume: crate::name::Volume) -> bool {
    path.split('/')
        .enumerate()
        .any(|(i, name)| crate::name::is_engine_name(name, i == 0, volume))
}

/// Whether a path is outside sync for a device whose volume is
/// `volume`, on its disk or on Hearth alike: any name on it ignored by
/// the default rules, or one of the engine's own (3.17, R16, R21: the
/// two engine patterns are in every root's list, and "ignored names are
/// left out of the device's and Hearth's trees before anything is
/// compared"). `tree` is the tree the path is in (it says whether the
/// last name is a folder's). The merge leaves out the same entries
/// (`reconcile`, `outside_sync`).
#[must_use]
pub fn outside_sync(tree: &PathTree, path: &str, volume: crate::name::Volume) -> bool {
    ignored_path(tree, path) || engine_named(path, volume)
}

/// Whether the entry at `path` on Hearth is one a device with `volume`
/// must list `engine_name` (3.17, R14, R21 part 1): its own name is the
/// engine's, and nothing above it is outside sync (what is inside an
/// ignored folder is as unseen as the folder, and what is inside an
/// engine-named folder is covered by that folder's listing).
#[must_use]
pub fn engine_name_top(tree: &PathTree, path: &str, volume: crate::name::Volume) -> bool {
    let parent = crate::tree::parent_path(path);
    crate::name::is_engine_name(base_name(path), parent.is_empty(), volume)
        && (parent.is_empty() || !outside_sync(tree, parent, volume))
}

/// Whether `d`'s synced tree records the content `kind` of its item at
/// `path` (I8), the item standing for Hearth's `hearth`. An item kept
/// under another name is synced under the name it has here (R10), any
/// other under Hearth's; "here" in its folder as Hearth knows that folder,
/// when the folder is itself one end of a pair (seed 9245: a folder
/// renamed to a name Hearth refuses, and in it a file Hearth renamed to
/// one the device cannot hold).
fn synced_as_held(
    d: &crate::trace::DeviceView,
    listings: &Listings<'_>,
    path: &str,
    hearth: &str,
    kind: &Kind,
) -> bool {
    let folder = parent_path(path);
    let under_folder = if folder.is_empty() {
        nfc_path(path)
    } else {
        format!(
            "{}/{}",
            listings.to_hearth(folder),
            nfc_path(base_name(path))
        )
    };
    [hearth, nfc_path(path).as_str(), under_folder.as_str()]
        .iter()
        .any(|p| d.synced.get(p).is_some_and(|s| s.same_content(kind)))
}

/// The lead's ruling on the simulator's seed 21407: "a folder the device
/// keeps only for what it does not sync, after Hearth deleted its entry,
/// keeps its synced row at the last agreed place; that row is history,
/// not a claim that the path holds a folder now." Whether the synced row
/// at `hearth` is such a one: a folder's, of an entry Hearth no longer
/// has, and the row of the very folder `device` lists `kept_for_ignored`:
/// at the place that folder stands for, or at one its person moved it
/// from (`History::earlier_places`; seed 21407: the kept folder was
/// renamed, its row stays where it was agreed). A folder kept elsewhere
/// excuses no other row (the eighth review's note 5). A trace's synced
/// tree holds one row a path, so the row of the item the device holds
/// there (Hearth's file, downloaded to the name) cannot show beside it,
/// and I8 does not ask for it.
fn row_of_a_kept_folder(
    device: &str,
    d: &crate::trace::DeviceView,
    listings: &Listings<'_>,
    history: &History,
    server: &PathTree,
    hearth: &str,
) -> bool {
    d.synced.get(hearth).is_some_and(Kind::is_folder)
        && d.synced
            .id_at(hearth)
            .is_some_and(|id| server.path_of(id).is_none())
        && listings.kept_for_ignored().any(|kept| {
            history
                .earlier_places(device, kept)
                .iter()
                .any(|place| listings.to_hearth(place) == hearth)
        })
}

/// I8 (sync.md 2): "After convergence, for every synced path, local
/// content hash, remote content hash and synced-tree hash are equal;
/// names are equal as byte strings in NFC."
///
/// Checked at every `Settled`: Hearth's names are NFC; every item on a
/// device's disk is on Hearth with the same content, at the Hearth path
/// it stands for (its own path in NFC, or through the pair of an item
/// kept under another name, R10), each Hearth item answering for one
/// device item only (two local spellings of one name are two items, R4);
/// every item on Hearth is on the device so; the engine's synced tree
/// records each such item with that content; and the synced tree holds
/// nothing else (the model's review, finding 18): every file row is on
/// Hearth, by its id, and on the device with that content, or is the row
/// of an item a listing explains (a listed item the device holds keeps
/// its old synced state, docs/model.md). Names outside sync (ignored
/// names and the engine's own) are left out on both sides (R16, R21).
/// The only differences allowed are the ones a listing explains
/// ([`Listings::explains_device`], [`Listings::explains_hearth`]); that
/// each listing is true is I10's business. A device whose root is away,
/// or that the scenario does not name, cannot be judged, and is reported
/// as the runner's slip (docs/model-needs.md; the review's note 29).
#[must_use]
pub fn check_i8(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let unknown_hash = hash_unknown_by_step(trace);
    // The person's renames, for the items a `no_trash` listing is on
    // (E35; seed 7525: the person moved the item after its row).
    let mut history = History::default();
    let mut waiting = WaitingRows::default();
    for (i, step) in trace.steps.iter().enumerate() {
        history.note(&step.event, trace.before(i), &step.after);
        waiting.note(i, step);
        if !matches!(step.event, Event::Settled) {
            continue;
        }
        let server = &step.after.server.tree;
        out.extend(names_not_nfc(i, server));
        for (name, d) in &step.after.devices {
            let spec = trace.scenario.device(name);
            if d.root != RootState::Present || spec.is_none() {
                out.push(violation(
                    Guarantee::Runner,
                    i,
                    Some(name),
                    None,
                    "every device of the scenario at Settled with its root there (docs/model-needs.md)".into(),
                    format!("root {:?}, in the scenario: {}", d.root, spec.is_some()),
                ));
                continue;
            }
            let Some(volume) = spec.map(|s| s.volume) else {
                continue;
            };
            let listings = Listings::of(d);
            // The Hearth paths device items have answered for.
            let mut matched: BTreeSet<String> = BTreeSet::new();
            // Listed items that Hearth holds all the same, where they
            // stand.
            let mut listed_and_held: Vec<String> = Vec::new();
            for (path, kind) in &d.tree.entries {
                if outside_sync(&d.tree, path, volume) {
                    continue;
                }
                let hearth = listings.to_hearth(path);
                let same = held_as_hearth(server, &hearth, d, kind, &unknown_hash[i]);
                if listings.explains_device(path) {
                    if same {
                        listed_and_held.push(hearth);
                    }
                    continue;
                }
                if held_for_a_move_in(d, &listings, server, path, &hearth, kind) {
                    continue;
                }
                if !same || !matched.insert(hearth.clone()) {
                    out.push(violation(
                        Guarantee::I8,
                        i,
                        Some(name),
                        Some(path),
                        format!("Hearth to hold this {kind:?} at {hearth:?} (or the item listed)"),
                        format!("Hearth holds {:?}, not listed", server.get(&hearth)),
                    ));
                    continue;
                }
                let recorded = synced_as_held(d, &listings, path, &hearth, kind)
                    || row_of_a_kept_folder(name, d, &listings, &history, server, &hearth)
                    || waiting.excuses(name, d, path);
                if !recorded {
                    out.push(violation(
                        Guarantee::I8,
                        i,
                        Some(name),
                        Some(path),
                        format!("the synced tree to record {kind:?}"),
                        format!("{:?}", d.synced.get(&hearth)),
                    ));
                }
            }
            // A listed item needs no counterpart on Hearth. Where Hearth
            // has one all the same (a folder made again for what Hearth
            // holds in it, R21 part 3), the listed item answers for it,
            // unless another item of the device already does (the second
            // spelling of a name is no second holder of Hearth's item,
            // R4).
            matched.extend(listed_and_held);
            for (path, kind) in &server.entries {
                if matched.contains(path)
                    || hearth_item_excused(name, d, &listings, &history, server, path, volume)
                {
                    continue;
                }
                out.push(violation(
                    Guarantee::I8,
                    i,
                    Some(name),
                    Some(path),
                    format!("the device to hold Hearth's {kind:?} (or list why not)"),
                    "not held, not listed".into(),
                ));
            }
            let hearth: (&PathTree, _) = (server, &unknown_hash[i]);
            out.extend(synced_rows_unexplained(
                i, name, d, hearth, &listings, &history, volume,
            ));
        }
    }
    out
}

/// For [`check_i8`]: whether Hearth's item at `path` needs no counterpart
/// on device `name`: outside sync, listed, waiting for a Remove (R52), or
/// the old place of an item waiting in a folder kept whole (R-E2EE-MOVE,
/// R6: [`moved_into_held_folder`]).
fn hearth_item_excused(
    name: &str,
    d: &DeviceView,
    listings: &Listings<'_>,
    history: &History,
    server: &PathTree,
    path: &str,
    volume: crate::name::Volume,
) -> bool {
    // (The old place of a folder that waits covers what Hearth has in it,
    // also what arrived there since: seed 3272, second shape.)
    let waits_with_a_held_folder = |p: &str| {
        server
            .id_at(p)
            .and_then(|id| d.synced.path_of(id))
            .is_some_and(|row| moved_into_held_folder(name, d, listings, history, server, row))
    };
    let mut up = path;
    let mut held = false;
    while !up.is_empty() && !held {
        held = waits_with_a_held_folder(up);
        up = parent_path(up);
    }
    outside_sync(server, path, volume)
        || listings.explains_hearth(path)
        || waits_for_remove(name, d, listings, history, server, path)
        || held
        || held_for_a_move_out(name, d, listings, history, server, path)
}

/// The lead's ruling on seed 29999 (2026-12-02): "a move into a folder
/// held out of sync waits with that folder, and the folder's one listing
/// covers everything waiting on it": the folder, what was made in it,
/// what was moved into it, "and what is held because of those moves,
/// such as the parent delete". Whether Hearth's item at `path` is a folder
/// whose synced row the device no longer has on its disk (the person
/// deleted it), and from inside which an item moved into a held folder
/// ([`Listings::folders_held_whole`]): its delete cannot go while that
/// item waits, and waits with it. Only the folder itself: what else
/// Hearth has in it is judged as usual.
fn held_for_a_move_out(
    device: &str,
    d: &DeviceView,
    listings: &Listings<'_>,
    history: &History,
    server: &PathTree,
    path: &str,
) -> bool {
    let Some(row) = server.id_at(path).and_then(|id| d.synced.path_of(id)) else {
        return false;
    };
    if !server.get(path).is_some_and(Kind::is_folder) || d.tree.get(row).is_some() {
        return false;
    }
    let folders: Vec<&str> = listings.folders_held_whole().collect();
    d.tree.entries.keys().any(|q| {
        folders
            .iter()
            .any(|f| is_within(&nfc_path(q), &nfc_path(f)))
            && history
                .earlier_places(device, q)
                .iter()
                .any(|p| p != row && is_within(p, row))
    })
}

/// The same principle the other way (seed 27120: the web moved `d2/n2`
/// into a mount waiting for Phone-1's folder at its place, and Lap then
/// deleted `d2`): whether the device's folder at `path` (Hearth's place
/// `hearth`) is a synced folder Hearth deleted, held on the device for an
/// item in it that waits with an item of Hearth's listed once for all it
/// holds ([`Listings::holds_a_move_into_a_held_item`]). It waits with
/// that item, covered by its one listing, listed nothing of its own.
fn held_for_a_move_in(
    d: &DeviceView,
    listings: &Listings<'_>,
    server: &PathTree,
    path: &str,
    hearth: &str,
    kind: &Kind,
) -> bool {
    kind.is_folder()
        && server.get(hearth).is_none()
        && d.synced.get(hearth).is_some_and(Kind::is_folder)
        && listings.holds_a_move_into_a_held_item(path)
}

/// The lead's ruling R-E2EE-MOVE (2026-11-30; the simulator's seed
/// `re2ee-a-synced-file-moved-into-a-refused-top-folder`): a synced item
/// the person moved on the device into a top folder refused
/// `e2ee_required` waits with the folder. Hearth's old place is left
/// exactly as it is, not deleted, not downloaded back, not listed on its
/// own: it is excused under I8 while the folder's one listing stands,
/// which covers everything waiting on it. Whether the synced row at
/// `row` (NFC) is such an item's: an item of the device inside a folder
/// it lists `e2ee_required` had that place before the person's moves, or
/// stood for that row's entry when moved. The same holds for an item of
/// home moved into a share's folder that then left (R6: the folder, with
/// what is in it, stays as it is, listed once; seed 24616).
///
/// And the row of the entry such an item's unsent edit went up as (the
/// lead's ruling of 2026-12-04, "Holds keep names and moves, never unsent
/// content": a conflict copy beside the item's entry, or a new file at
/// its last synced path): the item is that entry from then on, and its
/// move and its name still wait. Such a row holds the file's content; the
/// entries the item stood for when it was moved have no row any more;
/// and the row lies in the folder of one of those entries on Hearth
/// (`server`), or of a place the item had.
fn moved_into_held_folder(
    device: &str,
    d: &DeviceView,
    listings: &Listings<'_>,
    history: &History,
    server: &PathTree,
    row: &str,
) -> bool {
    let folders: Vec<&str> = listings.folders_held_whole().collect();
    let entry = d.synced.id_at(row);
    let content = d.synced.hash_at(row);
    // A conflict copy this device made, by its name.
    let a_copy_of_this_device = |name: &str| {
        crate::name::parse_conflict_name(name)
            .is_some_and(|c| c.device == crate::name::conflict_device_label(device))
    };
    let took_a_new_entry = |q: &str, kind: &Kind| {
        let stood_for = history.rows_when_moved(device, q);
        // (Where the entry is the conflict copy made of the held file,
        // the file carries a copy's name in the held folder: Hearth's
        // version is restored at its place, and it "takes the copy's
        // name once inside the held folder" (the lead's rulings on point
        // 3's copy and on a held file's delete-and-recreate).)
        let named_as_its_copy =
            !a_copy_of_this_device(base_name(row)) || a_copy_of_this_device(base_name(q));
        named_as_its_copy
            && content.is_some()
            && kind.hash() == content
            && !stood_for.is_empty()
            && d.tree.hash_at(&listings.to_device(row)) != content
            // (By the run, never by the bytes alone: the entry is one
            // this device made out of that file. The seventh review's
            // finding 3.)
            && entry
                .is_some_and(|id| history.went_up_as(device, q, id, &listings.to_device(row)))
            && (stood_for
                .iter()
                .filter_map(|(id, _)| server.path_of(*id))
                .any(|p| parent_path(p) == parent_path(row))
                || history
                    .earlier_places(device, q)
                    .iter()
                    .any(|p| crate::listing::in_the_folder_or_one_aside(p, row, device, server)))
    };
    !folders.is_empty()
        && d.tree.entries.iter().any(|(q, kind)| {
            folders
                .iter()
                .any(|f| is_within(&nfc_path(q), &nfc_path(f)))
                && (history.earlier_places(device, q).iter().any(|p| p == row)
                    // By the entry, where the row has moved since (seed
                    // 16178: the kept row went to the entry's place on
                    // Hearth).
                    || entry.is_some_and(|id| {
                        history
                            .rows_when_moved(device, q)
                            .iter()
                            .any(|(moved, _)| *moved == id)
                    })
                    || took_a_new_entry(q, kind))
        })
}

/// The lead's ruling E35: one listing per item names the item and its
/// reason. A `no_trash` listing on a device item explains both sides of
/// a replace that waits (sync.md 3.7, R52: "A replace there: the old
/// content stays, the new one waits"): the device's old content staying,
/// and Hearth's new content of that same entry not yet held, both until
/// the person's Remove. The item is Hearth's entry (R50): Hearth's item
/// at `path` is explained when its entry's synced row stands where a
/// device item listed `no_trash` stands for (`Listings::to_hearth`), at
/// its present place or at one its person moved it from
/// (`History::earlier_places`, as the listing's own rule reads it: seed
/// 7525). A listing on another item explains nothing here, also not one
/// on a device item at the same path that stands for an entry Hearth no
/// longer has (a delete that waits; a new entry of that name is another
/// item).
fn waits_for_remove(
    device: &str,
    d: &DeviceView,
    listings: &Listings<'_>,
    history: &History,
    server: &PathTree,
    path: &str,
) -> bool {
    server
        .id_at(path)
        .and_then(|id| d.synced.path_of(id))
        .is_some_and(|row| no_trash_item_of_row(device, listings, history, row))
}

/// Whether a device item listed `no_trash` is the item of the synced row
/// at `row`: it stands for that row at its present place or at one its
/// person moved it from (E35, seed 7525). Such a row keeps the old
/// content while its entry on Hearth has moved on, until the Remove.
fn no_trash_item_of_row(
    device: &str,
    listings: &Listings<'_>,
    history: &History,
    row: &str,
) -> bool {
    listings.no_trash_on_device().any(|q| {
        history
            .earlier_places(device, q)
            .iter()
            .any(|place| listings.to_hearth(place) == row)
    })
}

/// The review's finding 18: the file rows of `d`'s synced tree that are
/// not on both sides with their content (Hearth by the row's id, the
/// device at a path that stands for the row's) and that no listing
/// explains. Such a row reads as the person's delete at the next merge
/// (seed 8712); I8 names it where it arises.
fn synced_rows_unexplained(
    step: usize,
    device: &str,
    d: &DeviceView,
    (server, unknown_hash): (&PathTree, &BTreeSet<EntryId>),
    listings: &Listings<'_>,
    history: &History,
    volume: crate::name::Volume,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for (row, kind) in &d.synced.entries {
        let Some(h) = kind.hash() else { continue };
        let id = d.synced.id_at(row);
        let hearth_path = id.and_then(|id| server.path_of(id));
        // (An entry whose hash Hearth does not know holds the device's
        // verified bytes as far as anyone can tell, R19.)
        let on_hearth = hearth_path.is_some_and(|p| server.hash_at(p) == Some(h))
            || (hearth_path.is_some() && id.is_some_and(|id| unknown_hash.contains(&id)));
        // The device's item of the row: at its path, or standing for it
        // through a pair, at the row's path or (only through a pair: a
        // second row of an entry is no row of its item) where Hearth has
        // the entry now (R50, by the entry; seed 833 of this work: Hearth
        // moved the folder the person had moved into a top folder Hearth
        // refused `e2ee_required`, and the row kept its old path).
        let here: Vec<&String> = d
            .tree
            .entries
            .keys()
            .filter(|q| {
                let stands_for = listings.to_hearth(q);
                let paired = stands_for != nfc_path(q);
                nfc_path(q) == *row
                    || stands_for == *row
                    || (paired && hearth_path.is_some_and(|p| stands_for == *p))
            })
            .collect();
        let on_device = here.iter().any(|q| d.tree.hash_at(q) == Some(h));
        if on_hearth && on_device {
            continue;
        }
        // A row whose entry Hearth no longer has, with nothing of the
        // device's at its path, can remove nothing: the danger is a row
        // of an entry Hearth still has, which reads as the person's
        // delete (seed 8712). Such rows stay for a listed item that the
        // person renamed (the merge keeps its old synced state: seed
        // 1367, a name Hearth refuses). An entry Hearth has under a name
        // outside sync for this device is as gone: for this device it
        // was deleted on Hearth, and nothing outside sync is ever deleted
        // by an engine (R21 parts 1 and 2; seed 547: the web moved the
        // file to an ignored name while the device's person moved it to
        // a refused path).
        let harmless = d.synced.id_at(row).is_some_and(|id| {
            server
                .path_of(id)
                .is_none_or(|p| outside_sync(server, p, volume))
        }) && here.is_empty();
        let explained = harmless
            || here.iter().any(|q| listings.explains_device(q))
            || listings.explains_hearth(row)
            || hearth_path.is_some_and(|p| listings.explains_hearth(p))
            || no_trash_item_of_row(device, listings, history, row)
            || moved_into_held_folder(device, d, listings, history, server, row);
        if !explained {
            out.push(violation(
                Guarantee::I8,
                step,
                Some(device),
                Some(row),
                format!("every row of the synced tree on Hearth and on the device with its content ({h}), or its item listed"),
                format!("on Hearth by its id: {on_hearth}; on the device: {on_device}"),
            ));
        }
    }
    out
}

/// I9 (sync.md 2 and 3.5.1), the part about names: "A conflict produces
/// exactly one conflict copy per losing version, with a name that says
/// so". Checked at every `Settled`: every name the engine made that reads
/// as a conflict copy is well formed, names a device of the run, and is
/// no copy of a conflict copy the engine named (one marker, never a
/// marker inside a marker: the simulator's seeds 21101 and 43). (How
/// often a content may be on Hearth, which bounds the copies, is counted
/// with the versions in [`crate::outcome`]; that each losing version is
/// there at all is I1.)
#[must_use]
pub fn check_i9(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut person_names: BTreeSet<String> = BTreeSet::new();
    let labels: BTreeSet<String> = trace
        .scenario
        .devices
        .iter()
        .map(|d| crate::name::conflict_device_label(&d.name))
        .collect();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            // A name a person typed: a create, and a rename or copy that
            // changes the name. A move into another folder under the same
            // name does not make an engine's copy the person's (the lead
            // on the ninth review's finding 5).
            Event::Person {
                act: Act::Create { path, .. } | Act::Mkdir { path },
                applied: true,
                ..
            } => {
                person_names.insert(nfc(base_name(path)));
            }
            Event::Person {
                act: Act::Rename { from, to } | Act::Copy { from, to },
                applied: true,
                ..
            } if nfc(base_name(from)) != nfc(base_name(to)) => {
                person_names.insert(nfc(base_name(to)));
            }
            Event::Settled => {
                for path in step.after.server.tree.entries.keys() {
                    let name = base_name(path);
                    if !name.contains(" (conflict ") || person_names.contains(name) {
                        continue;
                    }
                    let ok = crate::name::parse_conflict_name(name)
                        .is_some_and(|c| labels.contains(&c.device));
                    if !ok {
                        out.push(violation(
                            Guarantee::I9,
                            i,
                            None,
                            Some(path),
                            "a conflict copy name of 3.5.1 naming a device of the run".into(),
                            "a malformed conflict copy name".into(),
                        ));
                    }
                    // No copy of a copy: a conflict copy made beside a
                    // file that is itself a conflict copy, unless a
                    // person gave that file its name (the lead's ruling
                    // on the simulator's seeds 21101 and 43, MQ10: "never
                    // a marker inside a marker"; a file people named like
                    // a copy is theirs, and a new conflict on it is a
                    // new copy).
                    let copied = crate::name::parse_conflict_name(name)
                        .map(|c| format!("{}{}", c.stem, c.ext));
                    if name.matches(" (conflict ").count() > 1
                        && !copied.is_some_and(|c| person_names.contains(&nfc(&c)))
                    {
                        out.push(violation(
                            Guarantee::I9,
                            i,
                            None,
                            Some(path),
                            "no conflict copy of a conflict copy (3.5.1; the lead's ruling on seeds 21101 and 43)".into(),
                            "a copy made beside a conflict copy the engine named".into(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// I10 (sync.md 2): "Items the engine cannot sync ... are left untouched
/// on the side that has them, are listed with the reason, and never block
/// other items."
///
/// Checked, in these parts:
///
/// - At every settled point each listing is true of its item
///   ([`crate::listing::is_true`]): a reason the documents give, on the
///   side it belongs to, for a cause that holds. (Between settled points
///   a listing may lag the round that resolves it.) No name outside sync
///   is listed (3.17, R16), except that every entry on Hearth with one of
///   the engine's own names must be (R21 part 1:
///   [`unlisted_engine_names`]); a folder the device's person deleted
///   that is back for what Hearth holds in it is listed for as long as
///   R49 requires ([`unlisted_kept_folders`]); every content in
///   `recovered/` is listed `recovered` (R17); and every name on Hearth
///   and on each device is one a person gave, a conflict copy name, or a
///   transient swap name that device lists `swap_interrupted` (R15, R53;
///   the review's note 41 for the devices).
/// - At every engine step, an item that stays listed through that run of
///   the device's engine is left untouched ([`touched_listed_items`]),
///   and so is everything outside sync, on its disk and on Hearth, listed
///   or not ([`outside_sync_touched`]); nothing leaves `recovered/` (R17,
///   R52: "never removed by the engine"); and a departed share's folder
///   on the device stays exactly as it was (R6; [`DepartedShares`]).
/// - At every engine step, a folder newly listed `no_longer_shared` is
///   that of a mount that left (R6). A mount that is still the person's
///   is never listed so, whatever failed (R31: "absent from the mounts
///   answer means gone, and only that").
/// - That listed items block nothing is the convergence of everything
///   else, which I8 checks with only listed items excused.
#[must_use]
pub fn check_i10(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut history = History::default();
    // Every name a person or the start ever gave, in NFC.
    let mut given: BTreeSet<String> = BTreeSet::new();
    for t in std::iter::once(&trace.start.server.tree)
        .chain(trace.start.devices.values().map(|d| &d.tree))
    {
        given.extend(t.entries.keys().flat_map(|p| p.split('/').map(nfc)));
    }
    for m in &trace.scenario.mounts {
        given.extend(m.path.split('/').map(nfc));
    }
    let mut deleted = DeletedFolders::default();
    let mut departed = DepartedShares::default();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        deleted.note(trace, i);
        if let Event::Person { act, .. } = &step.event {
            let paths: Vec<&String> = match act {
                Act::Create { path, .. }
                | Act::Edit { path, .. }
                | Act::Mkdir { path }
                | Act::Delete { path }
                | Act::Retype { path, .. } => vec![path],
                Act::Rename { from, to } | Act::Copy { from, to } => vec![from, to],
            };
            given.extend(paths.into_iter().flat_map(|p| p.split('/').map(nfc)));
        }
        // The names a share brings when it arrives were given by its
        // owner (the review's finding 21), as the other checkers take in
        // its contents.
        for mount in step.after.server.mounts.keys() {
            if !before.server.mounts.contains_key(mount) {
                given.extend(
                    step.after
                        .server
                        .tree
                        .entries
                        .keys()
                        .filter(|p| is_within(p, mount))
                        .flat_map(|p| p.split('/').map(nfc)),
                );
            }
        }
        history.note(&step.event, before, &step.after);
        departed.note(trace, i, &history);
        if matches!(step.event, Event::Settled) {
            out.extend(invented_names(
                i,
                None,
                &step.after.server.tree,
                &given,
                None,
            ));
            for (name, d) in &step.after.devices {
                let Some(spec) = trace.scenario.device(name) else {
                    continue;
                };
                let facts = Facts {
                    device_name: name,
                    volume: spec.volume,
                    device: d,
                    server: &step.after.server,
                    history: &history,
                };
                out.extend(untrue_listings(i, &facts));
                out.extend(unlisted_engine_names(i, &facts));
                out.extend(unlisted_recovered(i, &facts));
                out.extend(unlisted_kept_folders(i, &facts, &deleted.of(name)));
                out.extend(unlisted_swap_names(i, &facts));
                out.extend(invented_names(
                    i,
                    Some(name),
                    &d.tree,
                    &given,
                    Some(spec.volume),
                ));
            }
            deleted.settled(&step.after);
        }
        if let Some(dev) = engine_device(&step.event) {
            out.extend(touched_listed_items(trace, i, dev, &history));
            out.extend(outside_sync_touched(trace, i, dev));
            out.extend(listed_gone_while_present(trace, i, dev, &history));
            out.extend(departed.touched(trace, i, dev));
            if let (Some(b), Some(a)) = (before.device(dev), step.after.device(dev)) {
                for h in b.recovered.difference(&a.recovered) {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(dev),
                        None,
                        format!(
                            "recovered content {h} never removed by the engine (3.17, R17, R52)"
                        ),
                        "it left .hearthsync/recovered/".into(),
                    ));
                }
            }
        }
    }
    out
}

/// Per device, the folders (paths in NFC) its person deleted for which
/// 3.17, R21 part 3 and R49 require the listing `kept_for_ignored` while
/// they are back on the device for what Hearth holds in them: "from the
/// person's delete until the folder is no longer empty on the device, or
/// the database is lost, or the mount is resynced without history,
/// whichever comes first". A folder made anew at that path by anyone is
/// another folder, and ends it too: by a person's act at that path, or
/// as an entry of Hearth's other than the one the person deleted (seed
/// 19568: another device's engine made a new folder there for a file its
/// person created inside the old one; to this device it is a new folder
/// of Hearth's like any other, and nothing of it was deleted).
#[derive(Debug, Default)]
struct DeletedFolders {
    /// Per device, each folder's path, with the Hearth entry its synced
    /// row named when the person deleted it (none for a folder the
    /// device never synced).
    by_device: BTreeMap<String, BTreeMap<String, Option<EntryId>>>,
}

impl DeletedFolders {
    /// The folders `device` must list, if back.
    fn of(&self, device: &str) -> BTreeMap<String, Option<EntryId>> {
        self.by_device.get(device).cloned().unwrap_or_default()
    }

    /// Takes note of step `i` of the trace.
    fn note(&mut self, trace: &Trace, i: usize) {
        match &trace.steps[i].event {
            Event::Person {
                side,
                act,
                applied: true,
            } => match act {
                Act::Delete { path } => {
                    let was_folder = side_tree(&trace.scenario.devices, side, trace.before(i))
                        .and_then(|(tree, volume)| find_on_side(tree, volume, path))
                        .is_some_and(Kind::is_folder);
                    if was_folder && let Side::Device(device) = side {
                        let row = trace
                            .before(i)
                            .device(device)
                            .and_then(|d| d.synced.id_at(&nfc_path(path)));
                        self.by_device
                            .entry(device.clone())
                            .or_default()
                            .insert(nfc_path(path), row);
                    }
                }
                Act::Create { path, .. }
                | Act::Mkdir { path }
                | Act::Retype { path, .. }
                | Act::Rename { to: path, .. }
                | Act::Copy { to: path, .. } => {
                    let made = nfc_path(path);
                    for folders in self.by_device.values_mut() {
                        folders.retain(|folder, _| !is_within(&made, folder));
                    }
                }
                Act::Edit { .. } => {}
            },
            // A restore resyncs every mount without history; a share that
            // leaves or comes back, its own folder.
            Event::Admin(AdminOp::Restore) => self.by_device.clear(),
            // At the place the mount has or had, known by its identity
            // (contract (o) may have numbered it; the scenario's name may
            // be a home folder's).
            Event::Admin(AdminOp::ShareLeave { .. } | AdminOp::ShareArrive { .. }) => {
                let (before, after) = (trace.before(i), &trace.steps[i].after);
                let gone = |from: &Snapshot, to: &Snapshot| -> Vec<String> {
                    from.server
                        .mounts
                        .iter()
                        .filter(|(m, view)| {
                            !m.is_empty() && to.server.mount_by_id(&view.id).is_none()
                        })
                        .map(|(m, _)| nfc_path(m))
                        .collect()
                };
                let mut changed = gone(before, after);
                changed.extend(gone(after, before));
                for folders in self.by_device.values_mut() {
                    folders.retain(|folder, _| !changed.iter().any(|m| is_within(folder, m)));
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted | FaultOp::RootReplaced,
            } => {
                self.by_device.remove(device);
            }
            _ => {}
        }
    }

    /// At a settled point: a folder that is on the device and no longer
    /// empty there has ended its requirement (R49).
    fn settled(&mut self, after: &Snapshot) {
        for (device, folders) in &mut self.by_device {
            let Some(d) = after.device(device) else {
                continue;
            };
            folders.retain(|folder, _| {
                !d.tree
                    .entries
                    .keys()
                    .any(|q| nfc_path(q) != *folder && is_within(&nfc_path(q), folder))
            });
        }
    }
}

/// The folders of mounts that left, on each device: R6, "its local
/// folder stays exactly as it is, at its place and under its name, with
/// everything in it. Nothing is held, renamed or deleted" (the review's
/// finding 14: nothing judged this). Watched from the step the mount
/// leaves until it returns, the device's root is replaced, or the
/// device's person acts at or inside the folder (R6: "The person then
/// deletes it, moves it out, or chooses 'keep in my files'").
#[derive(Debug, Default)]
struct DepartedShares {
    /// (device, the folder's path as on that disk, the identity of the
    /// mount that left it: `MountView::id`).
    watched: BTreeSet<(String, String, String)>,
    /// (device, mount) of each mount that left and of whose leaving the
    /// device has not been told yet.
    untold: BTreeSet<(String, String)>,
}

impl DepartedShares {
    /// Takes note of step `i`, with `history` noted to it.
    fn note(&mut self, trace: &Trace, i: usize, history: &History) {
        let before = trace.before(i);
        let after = &trace.steps[i].after;
        // Known by the mount's identity, where each device knew its folder
        // (`History::departed_folder`, as the listing's truth reads it: at
        // the place on Hearth, or where the device last synced the root,
        // followed through its person's renames before the departure; the
        // fourth review's finding 6, probe J). Contract (o) moves places:
        // another mount placed at a departed folder's path is "something
        // else", R6, and ends nothing; nor does the mount's return
        // elsewhere, the lead's Q3.
        for (mount, view) in &before.server.mounts {
            if mount.is_empty() || after.server.mount_by_id(&view.id).is_some() {
                continue;
            }
            for device in after.devices.keys() {
                self.untold.insert((device.clone(), view.id.clone()));
            }
        }
        // The watch begins when the device is told that the mount left
        // (the lead on seed 20837: "Judge by what the device was told");
        // until then the folder is a present mount's to it, and what its
        // engine does there is judged as in any mount (the simulator's
        // seed 21285: a download fetched before the share left was put
        // in place after, before any answer told the device).
        let told: Vec<(String, String)> = self
            .untold
            .iter()
            .filter(|(device, id)| history.told_gone(device, id))
            .cloned()
            .collect();
        for (device, id) in told {
            self.untold.remove(&(device.clone(), id.clone()));
            let (Some(d), Some(spec)) =
                (after.devices.get(&device), trace.scenario.device(&device))
            else {
                continue;
            };
            for (here, kind) in &d.tree.entries {
                if kind.is_folder()
                    && history.departed_folder(&device, here, &after.server, spec.volume)
                        == Some(id.clone())
                {
                    self.watched
                        .insert((device.clone(), here.clone(), id.clone()));
                }
            }
        }
        for (mount, view) in &after.server.mounts {
            if before.server.mount_by_id(&view.id).is_none() {
                self.untold.retain(|(_, id)| *id != view.id);
                self.watched
                    .retain(|(_, folder, id)| nfc_path(folder) != *mount || *id != view.id);
            }
        }
        match &trace.steps[i].event {
            // The watch ends when the person deletes the folder, moves it
            // away or makes it a file (R6: "The person then deletes it,
            // moves it out ..."), the act on the folder itself or on one
            // above it. An act inside it ends nothing: the rest of the
            // folder stays as it is (the review of 2026-11-28, finding 10:
            // deleting one file in it let the engine take every other
            // away). What the person moves out is outside the folder, and
            // no longer watched as part of it.
            Event::Person {
                side: Side::Device(device),
                act:
                    Act::Delete { path } | Act::Retype { path, .. } | Act::Rename { from: path, .. },
                applied: true,
            } => {
                self.watched.retain(|(d, folder, _)| {
                    d != device || !is_within(&nfc_path(folder), &nfc_path(path))
                });
            }
            // A root replaced, or a database lost: the device keeps no
            // record that the folder was a mount's, and syncs it as after
            // a lost database (I12, R5: "what is only on the device is
            // uploaded"; the simulator's seed 23427: Desk heard the share
            // leave, lost its database, and sent the folder up).
            Event::Fault {
                device,
                fault: FaultOp::RootReplaced | FaultOp::DbDeleted,
            } => self.watched.retain(|(d, _, _)| d != device),
            _ => {}
        }
    }

    /// What engine step `i` of `dev` changed in a watched folder, and
    /// what it sent of it: R6, "nothing in it is uploaded anywhere" (seed
    /// 24671: a device offline across the mount's leaving sent its folder
    /// up into the person's own files).
    fn touched(&self, trace: &Trace, i: usize, dev: &str) -> Vec<Violation> {
        let mut out = Vec::new();
        // (A request Hearth refused or never got sent nothing: a write
        // planned before the mount left and refused after is no upload.)
        if let Some((_, r)) = request(&trace.steps[i].event)
            && matches!(r.outcome, Outcome::Done | Outcome::AnswerLost)
        {
            let sent: Vec<&str> = match &r.kind {
                RequestKind::Upload { path, .. } => vec![path],
                RequestKind::Write(w) => match &w.op {
                    WriteOp::Move(to) => vec![&w.path, to],
                    _ => vec![&w.path],
                },
                _ => Vec::new(),
            };
            for (device, folder, _) in &self.watched {
                let folder = nfc_path(folder);
                if let Some(p) = sent
                    .iter()
                    .find(|p| device == dev && is_within(&nfc_path(p), &folder))
                {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(dev),
                        Some(p),
                        "nothing in a departed share's folder uploaded anywhere (3.17, R6)".into(),
                        format!("{:?}", r.kind),
                    ));
                }
            }
        }
        let (Some(b), Some(a)) = (
            trace.before(i).device(dev),
            trace.steps[i].after.device(dev),
        ) else {
            return out;
        };
        if std::sync::Arc::ptr_eq(&b.tree, &a.tree) {
            return out;
        }
        for (device, folder, _) in &self.watched {
            if device != dev {
                continue;
            }
            let inside = |t: &PathTree| -> Vec<(String, Kind)> {
                t.entries
                    .iter()
                    .filter(|(p, _)| is_within(p, folder))
                    .map(|(p, k)| (p.clone(), k.clone()))
                    .collect()
            };
            if inside(&b.tree) != inside(&a.tree) {
                out.push(violation(
                    Guarantee::I10,
                    i,
                    Some(dev),
                    Some(folder),
                    "a departed share's folder stays exactly as it is, at its place and under its name, with everything in it (3.17, R6)".into(),
                    "this step changed what is in it".into(),
                ));
            }
        }
        out
    }
}

/// R6 and R31: the folders device `dev` newly lists `no_longer_shared`
/// at engine step `i` whose mount never left. "A mount is listed because
/// the database says the person has it; the server never leaves one out
/// because something failed", so a device that reads a failure (a
/// storage that is down, a request that failed) as the mount having gone
/// is wrong at the step it says so. (That such a listing is dropped
/// again when the mount is back is judged at the settled point.)
fn listed_gone_while_present(
    trace: &Trace,
    i: usize,
    dev: &str,
    history: &History,
) -> Vec<Violation> {
    let (Some(b), Some(a)) = (
        trace.before(i).device(dev),
        trace.steps[i].after.device(dev),
    ) else {
        return Vec::new();
    };
    let volume = trace.scenario.device(dev).map(|s| s.volume);
    a.listed
        .iter()
        .filter(|(at, code)| {
            Reason::parse(code) == Reason::NoLongerShared && b.listed.get(*at) != Some(*code)
        })
        // (By the place a mount left from, or, for a folder the person
        // moved before the device was told, by the folder: the listing
        // is on the folder where the disk has it.)
        .filter(|(at, _)| {
            !history.has_left(&nfc_path(at.path()))
                && volume.is_none_or(|volume| {
                    history
                        .departed_folder(dev, at.path(), &trace.steps[i].after.server, volume)
                        .is_none()
                })
        })
        .map(|(at, code)| {
            violation(
                Guarantee::I10,
                i,
                Some(dev),
                Some(at.path()),
                "a folder listed as no longer shared only when its mount left (3.17, R6, R31)"
                    .into(),
                format!("{at:?} listed as {code:?}; no mount has left that path"),
            )
        })
        .collect()
}

/// The entries of `tree` that are outside sync for a device with
/// `volume` and satisfy `counted`, each as the path from its topmost
/// name outside sync down to it, with what it is, and how many entries
/// are so. A folder above them may be renamed or moved by sync (it is a
/// synced folder); what is outside sync inside it goes along, and this
/// picture of it does not change.
fn outside_sync_entries(
    tree: &PathTree,
    volume: crate::name::Volume,
    counted: impl Fn(&str) -> bool,
) -> BTreeMap<(String, Option<Hash>), usize> {
    let mut out = BTreeMap::new();
    for (path, kind) in &tree.entries {
        if !outside_sync(tree, path, volume) || !counted(path) {
            continue;
        }
        // The topmost name outside sync: the shortest prefix that is.
        let mut top = 0;
        for (n, _) in path
            .match_indices('/')
            .chain(std::iter::once((path.len(), "")))
        {
            if outside_sync(tree, &path[..n], volume) {
                top = path[..n].rfind('/').map_or(0, |slash| slash + 1);
                break;
            }
        }
        *out.entry((path[top..].to_string(), kind.hash().cloned()))
            .or_insert(0) += 1;
    }
    out
}

/// R16 and R21 part 2: "The item under the ignored name is never
/// uploaded, downloaded, deleted, moved or overwritten", on either side,
/// and R14 says the same of the engine's own names on Hearth. What
/// engine step `i` of `dev` did against that:
///
/// - a request Hearth carried out about a path outside sync for this
///   device: a download, an upload or a write there, or a move to there
///   (a local rename to an ignored name is a delete for Hearth, never a
///   move);
/// - a change of what Hearth holds outside sync for this device (a
///   folder's delete that takes such an entry along is this, and R21
///   part 3 by I3 too);
/// - a change of what the device's disk holds under ignored names. The
///   engine's own names on a disk are left out here: a trace does not
///   show the engine's temporary files, and one found after a lost
///   database may be moved to `recovered/` (R14, R17).
fn outside_sync_touched(trace: &Trace, i: usize, dev: &str) -> Vec<Violation> {
    let step = &trace.steps[i];
    let before = trace.before(i);
    let Some(volume) = trace.scenario.device(dev).map(|spec| spec.volume) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let expected = "names outside sync never uploaded, downloaded, deleted, moved or overwritten (3.17, R14, R16, R21)";
    // Only a request Hearth carried out: one that failed or was refused
    // touched nothing, and a device that has not read the feed names an
    // entry by the place it last knew, which Hearth may have renamed to
    // a name outside sync meanwhile (the simulator's R21 test (c): the
    // web renamed `report.txt` to `report.tmp` while Lap, offline, tried
    // to send its edit; refused 412, the edit went up as a new file).
    if let Some((_, r)) = request(&step.event)
        && matches!(r.outcome, Outcome::Done | Outcome::AnswerLost)
    {
        let paths: Vec<&str> = match &r.kind {
            RequestKind::Download { path, .. } | RequestKind::Upload { path, .. } => vec![path],
            RequestKind::Write(w) => match &w.op {
                WriteOp::Move(to) => vec![&w.path, to],
                _ => vec![&w.path],
            },
            _ => Vec::new(),
        };
        for path in paths {
            if outside_sync(&before.server.tree, path, volume) {
                out.push(violation(
                    Guarantee::I10,
                    i,
                    Some(dev),
                    Some(path),
                    expected.into(),
                    format!("{:?}", r.kind),
                ));
            }
        }
    }
    let (hearth_before, hearth_after) = (&before.server.tree, &step.after.server.tree);
    if !std::sync::Arc::ptr_eq(hearth_before, hearth_after)
        && outside_sync_entries(hearth_before, volume, |_| true)
            != outside_sync_entries(hearth_after, volume, |_| true)
    {
        out.push(violation(
            Guarantee::I10,
            i,
            Some(dev),
            None,
            expected.into(),
            "this step changed what Hearth holds outside sync for this device".into(),
        ));
    }
    if let (Some(b), Some(a)) = (before.device(dev), step.after.device(dev))
        && !std::sync::Arc::ptr_eq(&b.tree, &a.tree)
    {
        let ignored = |path: &str| !engine_named(path, volume);
        if outside_sync_entries(&b.tree, volume, ignored)
            != outside_sync_entries(&a.tree, volume, ignored)
        {
            out.push(violation(
                Guarantee::I10,
                i,
                Some(dev),
                None,
                expected.into(),
                "this step changed what the device holds under ignored names".into(),
            ));
        }
    }
    out
}

/// R21 part 3 and R49: "whatever this device does not sync ... stays on
/// Hearth, and so do the folders above it. Those folders are then made
/// again on the device, without what it does not sync, and listed once,
/// `kept_for_ignored`", required "while the cause stands and the device
/// can know the cause" ([`DeletedFolders`] says how long). Of the folders
/// this device's person deleted (`deleted`, paths in NFC), the ones that
/// are back on the device, empty, while Hearth holds in them something
/// outside sync or something this device lists as not synced here
/// ([`Listings::kept_on_hearth`]), and that are not listed so. A folder
/// that stays for an item Hearth refuses writes to, or the disk denies,
/// is another matter (R44; seed 1137). (The other half, 3.14's folder
/// that stays on the device for its ignored files, needs no rule of its
/// own: without its listing I8 reports the folder.)
fn unlisted_kept_folders(
    step: usize,
    facts: &Facts<'_>,
    deleted: &BTreeMap<String, Option<EntryId>>,
) -> Vec<Violation> {
    let hearth = &facts.server.tree;
    let listings = Listings::of(facts.device);
    let mut out = Vec::new();
    for (path, kind) in &facts.device.tree.entries {
        let on_hearth = nfc_path(path);
        let Some(row) = deleted.get(&on_hearth) else {
            continue;
        };
        // The folder the person deleted, not another entry Hearth has at
        // that path since.
        let same_entry = row.is_none_or(|id| hearth.id_at(&on_hearth) == Some(id));
        if !kind.is_folder() || !same_entry || !hearth.get(&on_hearth).is_some_and(Kind::is_folder)
        {
            continue;
        }
        let empty_here = !facts
            .device
            .tree
            .entries
            .keys()
            .any(|q| q != path && is_within(q, path));
        let kept_there = hearth.entries.keys().any(|q| {
            *q != on_hearth
                && is_within(q, &on_hearth)
                && (outside_sync(hearth, q, facts.volume) || listings.kept_on_hearth(q))
        });
        let listed = facts
            .device
            .listed
            .get(&ListedAt::Device(path.clone()))
            .is_some_and(|code| code == "kept_for_ignored");
        if empty_here && kept_there && !listed {
            out.push(violation(
                Guarantee::I10,
                step,
                Some(facts.device_name),
                Some(path),
                "a deleted folder that is back for what Hearth holds in it and this device does not sync listed as kept_for_ignored (3.17, R21 part 3, R49)".into(),
                "not listed".into(),
            ));
        }
    }
    out
}

/// R17 and R52: what is in `recovered/` "is listed `recovered` once,
/// and the engine never removes it". At a settled point, the contents of
/// `recovered/` that the device of `facts` does not list so (an engine
/// that kept copies of its own there would show here: R52's "A mutant
/// that keeps a copy in `.hearthsync/` is reported").
fn unlisted_recovered(step: usize, facts: &Facts<'_>) -> Vec<Violation> {
    facts
        .device
        .recovered
        .iter()
        .filter(|h| {
            facts
                .device
                .listed
                .get(&ListedAt::Recovered((*h).clone()))
                .map(String::as_str)
                != Some("recovered")
        })
        .map(|h| {
            violation(
                Guarantee::I10,
                step,
                Some(facts.device_name),
                None,
                format!(
                    "every content in .hearthsync/recovered/ listed recovered ({h}; 3.17, R17, R52)"
                ),
                "not listed".into(),
            )
        })
        .collect()
}

/// R53, point 7: "at a settled point a name on Hearth is the transient
/// name of a running device only where that device lists it
/// `swap_interrupted`". The entries of Hearth's tree with a transient
/// name of the device of `facts` (by its label) that it does not list so.
fn unlisted_swap_names(step: usize, facts: &Facts<'_>) -> Vec<Violation> {
    let label = crate::name::conflict_device_label(facts.device_name);
    facts
        .server
        .tree
        .entries
        .keys()
        .filter(|path| {
            crate::name::parse_swap_name(base_name(path)).is_some_and(|p| p.device == label)
        })
        .filter(|path| {
            facts
                .device
                .listed
                .get(&ListedAt::Hearth((*path).clone()))
                .map(String::as_str)
                != Some("swap_interrupted")
        })
        .map(|path| {
            violation(
                Guarantee::I10,
                step,
                Some(facts.device_name),
                Some(path),
                "a transient swap name on Hearth at a settled point only where its device lists it swap_interrupted (3.17, R53)".into(),
                "not listed".into(),
            )
        })
        .collect()
}

/// R21 part 1: an entry on Hearth with one of the engine's own names "is
/// listed `engine_name` and never downloaded ... The model's reading is
/// the rule; a checker that accepted 'listed or not' for one on Hearth
/// now requires the listing." The entries the device of `facts` should
/// list so at this settled point and does not.
fn unlisted_engine_names(step: usize, facts: &Facts<'_>) -> Vec<Violation> {
    if facts.device.root != RootState::Present {
        return Vec::new();
    }
    let hearth = &facts.server.tree;
    // A mount that waits for this device's folder at its place is not
    // synced here at all, and its one listing covers what is in it (the
    // lead's `mount_place_taken`; seed 28085: the web made an engine-named
    // folder in it).
    let waiting: Vec<String> = facts
        .device
        .listed
        .iter()
        .filter_map(|(at, why)| match at {
            ListedAt::Hearth(p) if why == "mount_place_taken" || why == "mount_root_missing" => {
                Some(nfc_path(p))
            }
            _ => None,
        })
        .collect();
    hearth
        .entries
        .keys()
        .filter(|path| engine_name_top(hearth, path, facts.volume))
        .filter(|path| !waiting.iter().any(|m| is_within(path, m)))
        .filter(|path| {
            facts
                .device
                .listed
                .get(&ListedAt::Hearth((*path).clone()))
                .map(String::as_str)
                != Some("engine_name")
        })
        .map(|path| {
            violation(
                Guarantee::I10,
                step,
                Some(facts.device_name),
                Some(path),
                "an entry on Hearth with one of the engine's own names listed as engine_name (3.17, R14, R21)".into(),
                "not listed".into(),
            )
        })
        .collect()
}

/// R15 (and 3.8: "The engine never renames a file on Hearth because one
/// device cannot hold its name"; R53, point 7): at a settled point every
/// name on Hearth is one a person gave on some side, in NFC, or a
/// conflict copy name of 3.5.1, or the transient name of a swap where
/// the device that made it lists it `swap_interrupted`. "Since R6 none on
/// the device either, beyond conflict copies and its own folder and
/// temporary names" (`device`: the device whose disk `tree` is, with its
/// volume; `None` for Hearth's tree). A trace leaves the engine's own
/// names out of a disk; ignored names on a disk are the person's.
fn invented_names(
    step: usize,
    device: Option<&str>,
    tree: &PathTree,
    given: &BTreeSet<String>,
    volume: Option<crate::name::Volume>,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for path in tree.entries.keys() {
        // What a disk holds outside sync is the person's own and never
        // the engine's doing (R16).
        if volume.is_some_and(|v| outside_sync(tree, path, v)) {
            continue;
        }
        for name in path.split('/') {
            let name = nfc(name);
            if given.contains(&name)
                || crate::name::parse_conflict_name(&name).is_some()
                || crate::name::parse_swap_name(&name).is_some()
            {
                continue;
            }
            out.push(violation(
                Guarantee::I10,
                step,
                device,
                Some(path),
                format!(
                    "only names people gave, or conflict copy names, on {} (3.17, R15)",
                    if device.is_some() {
                        "the device"
                    } else {
                        "Hearth"
                    }
                ),
                format!("the name {name:?}, which nobody gave"),
            ));
        }
    }
    out
}

/// The listings of one device at a settled point that are not true, and
/// the ignored names it lists.
fn untrue_listings(step: usize, facts: &Facts<'_>) -> Vec<Violation> {
    let mut out = Vec::new();
    for (at, code) in &facts.device.listed {
        // What is outside sync is never listed (R16): ignored names on
        // either side, and the engine's own names on a device. The one
        // exception is an entry on Hearth that bears an engine name
        // itself (R21 part 1), whose listing is judged like any other.
        let outside = match at {
            ListedAt::Device(p) => outside_sync(&facts.device.tree, p, facts.volume),
            ListedAt::Hearth(p) => {
                outside_sync(&facts.server.tree, p, facts.volume)
                    && !engine_name_top(&facts.server.tree, p, facts.volume)
            }
            ListedAt::Recovered(_) => false,
        };
        // The lead's ruling of 2026-12-05 on a write refused 403
        // `no_permission` against the rights the device holds: "the
        // device reads the mounts again at once, one read a refusal, and
        // plans on that answer"; `read_only` listed for such an item
        // with no mounts request after the 403 is a finding, whether or
        // not Hearth's rights of the moment would make the listing true.
        let item = match at {
            ListedAt::Device(p) => Some(Listings::of(facts.device).to_hearth(p)),
            ListedAt::Hearth(p) => Some(nfc_path(p)),
            ListedAt::Recovered(_) => None,
        };
        // (The refused item is the listed one, or, for an edit the
        // rights refuse that was kept as a conflict copy (R9), the file
        // the copy is of.)
        let refused_unread = |p: &str| {
            facts
                .history
                .refused_against_held_rights_unread(facts.device_name, p)
        };
        let of_the_item = |p: &str| {
            refused_unread(p)
                || crate::name::parse_conflict_name(base_name(p)).is_some_and(|c| {
                    let original = format!("{}{}", c.stem, c.ext);
                    let folder = parent_path(p);
                    refused_unread(&if folder.is_empty() {
                        original.clone()
                    } else {
                        format!("{folder}/{original}")
                    })
                })
        };
        if matches!(
            Reason::parse(code),
            Reason::ReadOnlyEdit | Reason::ReadOnlyCreate | Reason::ReadOnlyMove
        ) && item.is_some_and(|p| of_the_item(&p))
        {
            out.push(violation(
                Guarantee::I10,
                step,
                Some(facts.device_name),
                Some(at.path()),
                "after a 403 no_permission against the rights the device holds, the mounts read again before the item is listed for rights (the lead's ruling of 2026-12-05, R46)".into(),
                format!("{at:?} listed as {code:?} with no mounts answer since the refusal"),
            ));
        }
        let (expected, wrong) = if outside {
            ("names outside sync in no listing (3.17, R16, R21)", true)
        } else {
            (
                "a listing reason the documents give, true of this item",
                !crate::listing::is_true(at, code, facts),
            )
        };
        if wrong {
            out.push(violation(
                Guarantee::I10,
                step,
                Some(facts.device_name),
                Some(at.path()),
                expected.into(),
                format!("{at:?} listed as {code:?}"),
            ));
        }
    }
    out
}

/// Whether the entry at `p`, inside the listed folder `listed`, left it
/// in this step because the engine undid a person's move (3.17, R18: a
/// move the rights refuse "is undone on the device: the item goes back
/// to where Hearth has it"). A synced item a person moved into a folder
/// that stays local is not part of that listed folder. Seen from
/// outside: the entry, or a folder above it inside `listed`, now sits at
/// a path the synced tree records and the device did not hold before,
/// with the entry's content under it (seeds 1439, 1819); or, where Hearth
/// moved that row's entry meanwhile, at the place Hearth (`server`, before
/// the step) has it, which is where R18 sends it and where row C (both
/// moved: Hearth's place wins) puts it anyway (seed 47329: the synced
/// `d1` moved into the person's own `Team/d10`, listed
/// `read_only_create`, while the web renamed it `d14`).
fn moved_back(
    b: &DeviceView,
    a: &DeviceView,
    server: &PathTree,
    listed: &str,
    p: &str,
    kind: &Kind,
) -> bool {
    let mut moved = p;
    while moved != listed && is_within(moved, listed) {
        let below = &p[moved.len()..];
        let folder = b.tree.get(moved).is_some_and(Kind::is_folder);
        let back = b.synced.entries.iter().any(|(home, synced)| {
            let hearths = b
                .synced
                .id_at(home)
                .and_then(|id| server.path_of(id))
                .map(|h| nfc_path(h));
            let places = std::iter::once(home.clone()).chain(hearths);
            synced.is_folder() == folder
                && places.into_iter().any(|place| {
                    !b.tree.entries.keys().any(|q| nfc_path(q) == place)
                        && a.tree.entries.iter().any(|(q, k)| {
                            nfc_path(q) == format!("{place}{}", nfc_path(below))
                                && k.same_content(kind)
                        })
                })
        });
        if back {
            return true;
        }
        moved = crate::tree::parent_path(moved);
    }
    false
}

/// For [`touched_listed_items`]: whether the device file `kind` that was
/// at `touched` is, in `now`, in the same folder under the name of a
/// conflict copy of itself made by `device`, with the same content, and
/// by the end of the engine's run (`run_end`) Hearth holds a conflict
/// copy of this device's with that content (beside the entry, where
/// Hearth has it), or the device lists the copy for rights
/// (where CREATE is refused, "the copy stays on the device, listed"): the
/// held file took its copy's name once, Hearth's version coming down at
/// its place (the lead's rulings on point 3's conflict copy and on a held
/// file's delete-and-recreate).
///
/// Only the file those rulings speak of (the ninth review's finding 9: a
/// never-synced file of the person's passed): an entry's file, which its
/// person moved into the folder from the place of the entry's synced row
/// in `was` (`History::earlier_places`), holding an edit the row does not
/// have; and by the run's end either Hearth's version of that entry is on
/// the disk at the file's place, or Hearth deleted the entry and holds
/// another file at the row's name.
fn took_its_copys_name(
    device: &str,
    touched: &str,
    kind: &Kind,
    (was, now): (&DeviceView, &DeviceView),
    run_end: &Snapshot,
    history: &History,
) -> bool {
    if now.tree.get(touched).is_some() {
        return false;
    }
    let held_entry = history
        .earlier_places(device, touched)
        .into_iter()
        .skip(1)
        .find_map(|place| {
            let row = was.synced.get(&place)?;
            (!row.is_folder() && !row.same_content(kind))
                .then(|| was.synced.id_at(&place).map(|id| (place, id)))
                .flatten()
        });
    let Some((row, entry)) = held_entry else {
        return false;
    };
    let hearth = &run_end.server.tree;
    let came_down = run_end
        .device(device)
        .and_then(|d| d.tree.get(touched))
        .is_some_and(|k| {
            hearth
                .path_of(entry)
                .and_then(|h| hearth.get(h))
                .is_some_and(|h| h.same_content(k))
        });
    let made_anew =
        hearth.path_of(entry).is_none() && hearth.get(&row).is_some_and(|k| !k.is_folder());
    if !(came_down || made_anew) {
        return false;
    }
    let folder = parent_path(touched);
    let listed_for_rights = |q: &str| {
        run_end.device(device).is_some_and(|d| {
            d.listed
                .get(&ListedAt::Device(q.to_string()))
                .is_some_and(|why| {
                    matches!(
                        Reason::parse(why),
                        Reason::ReadOnlyEdit | Reason::ReadOnlyCreate
                    )
                })
        })
    };
    now.tree.entries.iter().any(|(q, k)| {
        parent_path(q) == folder
            && k.same_content(kind)
            && crate::name::is_conflict_copy_of(base_name(q), base_name(touched), device)
            && (run_end.server.tree.entries.iter().any(|(h, hk)| {
                hk.same_content(kind)
                    && crate::name::parse_conflict_name(base_name(h))
                        .is_some_and(|c| c.device == crate::name::conflict_device_label(device))
            }) || listed_for_rights(q))
    })
}

/// For [`touched_listed_items`]: whether the step from `was` to `now`
/// moved a folder strictly above the device item at `path`, which stands
/// at its new place with everything below it as it was.
fn carried_by_a_move_above(was: &DeviceView, now: &DeviceView, path: &str) -> bool {
    let DiskChange::Moved { from, to } = disk_change(&was.tree, &now.tree) else {
        return false;
    };
    if !is_within(path, &from) || path == from {
        return false;
    }
    let moved = format!("{to}{}", &path[from.len()..]);
    let below = |tree: &PathTree, top: &str| -> Vec<(String, Kind)> {
        tree.entries
            .iter()
            .filter(|(p, _)| is_within(p, top))
            .map(|(p, k)| (p[top.len()..].to_string(), k.clone()))
            .collect()
    };
    let (before, after) = (below(&was.tree, path), below(&now.tree, &moved));
    !before.is_empty() && before == after
}

/// "Left untouched on the side that has them": what engine step `i` of
/// `dev` did to items that stay listed through this run of that engine
/// (an item whose reason ended, because Hearth deleted it, the clash
/// went or the person pressed "Remove", may be acted on in the run that
/// stops listing it).
///
/// - A listed device item, and for a folder what is in it, is exactly as
///   it was: same place, same kind, same content. Where the listing
///   covers the item alone ([`Listings::covers_alone`]), only the item is
///   held to that.
/// - An item kept under another name because this device cannot hold
///   Hearth's (R10, R42) keeps its kind, and its place unless Hearth
///   moved it to a folder where that name is free (R42, point 4); its
///   content goes on syncing ("only the name stays behind").
/// - A Hearth item listed because it waits for its name, or as the
///   other end of an item kept back on the device, is not written by
///   this device. (One listed for an engine name is outside sync, which
///   [`outside_sync_touched`] holds every device to.)
// One loop over the listings, a branch per side, each rule's reason
// beside it: split, each part would need the run's whole context.
#[allow(clippy::too_many_lines)]
fn touched_listed_items(trace: &Trace, i: usize, dev: &str, history: &History) -> Vec<Violation> {
    let mut out = Vec::new();
    let step = &trace.steps[i];
    let (Some(was), Some(now)) = (trace.before(i).device(dev), step.after.device(dev)) else {
        return out;
    };
    // The last step of this run of the device's engine.
    let mut end = i;
    while trace
        .steps
        .get(end + 1)
        .is_some_and(|next| engine_device(&next.event) == Some(dev))
    {
        end += 1;
    }
    let run_end = &trace.steps[end].after;
    let Some(still) = run_end.device(dev).map(|d| &d.listed) else {
        return out;
    };
    let listings = Listings::of(was);
    let write = carried_write(&step.event).map(|(_, w)| w);
    for (at, code) in &was.listed {
        let reason = Reason::parse(code);
        // A Hearth item that waits for its name is never written by the
        // device that lists it, also not in the run that stops listing
        // it: the device has nothing of it to send, and a rename that
        // makes it fit is what 3.8 forbids. Everything else is held only
        // while it stays listed through this run.
        // But only while its reason holds (the lead's ruling on the
        // simulator's seed 43, as on seed 9779, MR-E41): once the clash is
        // gone (the person deleted the other spelling), 3.5's creation row
        // applies at the exact name, and the item may step aside on
        // Hearth like any other, also while the listing is still on the
        // record (an engine may write its listings at the end of a later
        // run; the simulator's seed 43 again, 2026-11-29). (Unless the
        // device holds the waiting item under another name: then its
        // content goes on syncing, R10, and the listing holds what it
        // names while it lasts.)
        let clash_on_hearth = matches!((at, reason), (ListedAt::Hearth(path), Reason::NameClash)
            if !listings.hearth_end_of_pair(path));
        let always = clash_on_hearth
            && trace.scenario.device(dev).is_some_and(|spec| {
                crate::listing::is_true(
                    at,
                    code,
                    &Facts {
                        device_name: dev,
                        volume: spec.volume,
                        device: was,
                        server: &trace.before(i).server,
                        history,
                    },
                )
            });
        if clash_on_hearth && !always {
            continue;
        }
        // Listed through the run for the same reason: a listing whose
        // reason the run changed has ended, and what it held may move as
        // the end allows (seed 38177: the file in use was let go, the
        // engine took it to its temporary name to remove it, a program's
        // write there made it an edit the read-only mount refuses, and
        // the run listed it `read_only_edit` instead).
        if !always && still.get(at) != Some(code) {
            continue;
        }
        match at {
            ListedAt::Device(path) => {
                // A device item whose Hearth end this run let go (its pair's
                // `other_name` listing gone by the run's end, because Hearth
                // deleted the entry) has no reason left as the item it was: 3.5's
                // row D removes it, and what the run lists at its name
                // after (a program's write the compare kept, 3.7) is a
                // new item (seed 58489 of the generator at c71d250: Desk's
                // file renamed to a name Hearth refuses, the entry deleted
                // by Lap, the removal put back for a program's write).
                // (Ended because Hearth deleted the entry: it is on Hearth
                // no more by the run's end, under any name; a pair that
                // ended otherwise, the entry renamed or the listing dropped,
                // holds the item as before: the twelfth review's note 7.)
                let before_server = &trace.before(i).server.tree;
                let pair_ended = was.listed.iter().any(|(h, c)| {
                    let ListedAt::Hearth(hp) = h else {
                        return false;
                    };
                    // (The entry by the device's row at Hearth's place or at
                    // its own, or Hearth's own there: it may be gone before
                    // this step.)
                    let entry = was
                        .synced
                        .id_at(&nfc_path(hp))
                        .or_else(|| was.synced.id_at(&nfc_path(path)))
                        .or_else(|| before_server.id_at(&nfc_path(hp)));
                    c.strip_prefix("other_name:") == Some(path.as_str())
                        && still.get(h) != Some(c)
                        && entry.is_some_and(|id| run_end.server.tree.path_of(id).is_none())
                });
                if pair_ended {
                    continue;
                }
                // A listed item a move of a synced folder above it takes
                // along, whole and unchanged below it, is left as it is
                // (the folder above syncs like any: Hearth moved it and the
                // device follows; what is listed in it goes with it, as
                // what is outside sync does). Seed 63648 of the generator
                // at cd3c5bd: the web renamed `d10/.../n12`, and Desk's
                // folders kept for a denied file below went along.
                if carried_by_a_move_above(was, now, path) {
                    continue;
                }
                // A folder made again for what Hearth holds in it (R21
                // part 3) is on both sides and syncs like any folder:
                // Hearth may rename it, and the device follows (seed
                // 408). Only the folder that stays on the device alone,
                // for its ignored files, is left as it is (3.14).
                if reason == Reason::KeptForIgnored
                    && trace
                        .before(i)
                        .server
                        .tree
                        .get(&listings.to_hearth(path))
                        .is_some_and(Kind::is_folder)
                {
                    continue;
                }
                let end = run_end.device(dev).unwrap_or(now);
                let server = &trace.before(i).server.tree;
                for (touched, kind) in
                    touched_device_item(was, now, end, server, &listings, path, reason)
                        .into_iter()
                        .filter(|(touched, _)| {
                            !(reason == Reason::E2eeRequired
                                && *touched != path
                                && waits_for_an_entry_hearth_deleted(
                                    dev, was, history, server, touched,
                                ))
                        })
                        // The lead's ruling of 2026-12-04 (the seventh
                        // review's finding 2), of a folder Hearth deleted
                        // that row B keeps at a mount's place: "The
                        // unedited rest of the folder leaves by the
                        // ordinary rows." An item still at its synced
                        // row, with the row's content, whose entry
                        // Hearth no longer has, may be taken away.
                        // The same holds in a synced folder kept on the
                        // device for a new item the rights refuse
                        // (`read_only_create`, 3.5 Permissions: the new
                        // item "stays local, listed"): the listing holds
                        // the person's new item and the folder it needs,
                        // and the folder's synced, unedited files are no
                        // items that cannot sync. Hearth's delete of them
                        // is taken as it is (R55; sync.md 2, I1: the
                        // engine removes the synced content when "Hearth's
                        // entry ... is gone"). The simulator's quick seed
                        // 71282, M36: in a read-only share Lap added `p3`
                        // to `Team/n2.txt`, the web made the folder a
                        // file, and Lap took the synced `p1` away.
                        .filter(|(touched, kind)| {
                            let row = nfc_path(touched);
                            !(matches!(reason, Reason::MountPlaceTaken | Reason::ReadOnlyCreate)
                                && *touched != path
                                && now.tree.get(touched).is_none()
                                && was.synced.get(&row).is_some_and(|r| r.same_content(kind))
                                && was
                                    .synced
                                    .id_at(&row)
                                    .is_some_and(|id| server.path_of(id).is_none()))
                        })
                        // The same of a synced item its person moved into
                        // such a folder, for the owner's decision that
                        // Hearth is the source of truth (M44, seed 218215).
                        .filter(|(touched, kind)| {
                            !(reason == Reason::MountPlaceTaken
                                && *touched != path
                                && follows_hearth_there(dev, was, history, server, touched, kind))
                        })
                        // The lead's ruling on a file moved into the
                        // person's folder at a mount's place and edited
                        // there, whose entry the web deleted and made
                        // anew: "Hearth's keeps the name, the device's
                        // becomes exactly one conflict copy uploaded
                        // beside it; on the device the file takes the
                        // copy's name once inside the held folder". Such
                        // a file may take, in its own folder and with its
                        // content, the name of a conflict copy of itself
                        // that Hearth holds with that content.
                        .filter(|(touched, kind)| {
                            !(reason == Reason::MountPlaceTaken
                                && *touched != path
                                && took_its_copys_name(
                                    dev,
                                    touched,
                                    kind,
                                    (was, now),
                                    run_end,
                                    history,
                                ))
                        })
                {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(dev),
                        Some(touched),
                        format!("listed item ({code}) left untouched: {kind:?}"),
                        format!("{:?}", now.tree.get(touched)),
                    ));
                }
            }
            ListedAt::Hearth(path) => {
                let written = write.is_some_and(|w| w.path == *path);
                let covered = match reason {
                    // The item itself: what another device or the web
                    // later moves into a waiting folder is not it (seed
                    // 2552).
                    Reason::NameClash => {
                        !listings.hearth_end_of_pair(path)
                            && written
                            && !write.is_some_and(|w| steps_aside(w, path, dev, &run_end.server))
                    }
                    // Where the device's end waits for the name its person
                    // gave (`name_clash` there), only the name waits: the
                    // content syncs both ways through the pair (the lead's
                    // ruling on seed 3861), so the device's edit goes up
                    // to this entry (seeds 10724, 11696). Its name stays.
                    Reason::OtherName(device) => {
                        let content_only = listings.device_reason(device)
                            == Some(Reason::NameClash)
                            && write.is_some_and(|w| w.op == WriteOp::Replace);
                        written && !content_only
                    }
                    _ => false,
                };
                if covered {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(dev),
                        Some(path),
                        format!("listed Hearth item ({code}) not written by this device"),
                        format!("{:?}", step.event),
                    ));
                }
            }
            // What leaves `recovered/` is judged for every content there
            // (check_i10), listed or not.
            ListedAt::Recovered(_) => {}
        }
    }
    out
}

/// The entries of the device item listed at `path` for `reason` (the
/// item, and for a folder what is in it, unless the listing covers the
/// item alone) that one engine step did not leave as they were: `was`
/// is the device before the step, `now` after it, `end` at the end of
/// this run of its engine, `server` Hearth's tree before the step.
fn touched_device_item<'a>(
    was: &'a DeviceView,
    now: &DeviceView,
    end: &DeviceView,
    server: &PathTree,
    listings: &Listings<'_>,
    path: &str,
    reason: Reason<'_>,
) -> Vec<(&'a String, &'a Kind)> {
    // An item kept under another name because this device cannot hold
    // Hearth's keeps its kind; its content goes on syncing, and it may
    // follow Hearth to another folder under the name it has here (R42,
    // point 4).
    // So does one that waits under the name its person gave it, because
    // another item holds that name on Hearth and Hearth keeps it at its
    // old one (`name_clash` here, the pointer there): only the name stays
    // behind (seed 3861: two names swapped where one of the two places is
    // denied).
    let name_only = match reason {
        Reason::Transient | Reason::Unknown => return Vec::new(),
        Reason::OtherName(hearth) => matches!(
            listings.hearth_reason(hearth),
            Some(Reason::DeviceRefused(_) | Reason::NameClash)
        ),
        Reason::NameClash => listings.device_end_of_pair(path),
        _ => false,
    };
    let alone = listings.covers_alone(path, reason);
    // The step moved a file to its temporary name (3.7 step 4): something
    // entered the temporary places. For an item whose content syncs that
    // is its content's swap, not a touch of its name, when the file is
    // back under that name by the end of the run (seed 17077: a program
    // wrote into the file there, and the compare put it back).
    let swapping = now.temporary.iter().any(|h| !was.temporary.contains(h));
    was.tree
        .entries
        .iter()
        .filter(|(entry, _)| {
            if alone {
                entry.as_str() == path
            } else {
                is_within(entry, path)
            }
        })
        .filter(|(entry, kind)| {
            let kept = if name_only {
                let named = |t: &PathTree| {
                    t.entries.iter().any(|(q, k)| {
                        base_name(q) == base_name(entry) && k.is_folder() == kind.is_folder()
                    })
                };
                named(&now.tree) || (swapping && !kind.is_folder() && named(&end.tree))
            } else {
                now.tree.get(entry) == Some(*kind)
                    || (entry.as_str() != path && moved_back(was, now, server, path, entry, kind))
            };
            !kept
        })
        .collect()
}

/// Whether the device item at `path`, inside a folder listed
/// `e2ee_required`, is a synced item its person moved in (R-E2EE-MOVE)
/// whose every entry Hearth no longer has (`server`): the lead's ruling
/// on the simulator's quick seed 20137 (2026-12-02): "an item waiting with
/// an `e2ee_required` folder is not shielded from Hearth's own deletes";
/// the ordinary rows of 3.5 decide it, as for any pending move, and its
/// removal from the device by them is no touch of the listed folder. (A
/// device-side edit still wins: the edited content is I1's to keep.) The
/// item's entries are those of the synced rows of the places its
/// person's moves took it from.
fn waits_for_an_entry_hearth_deleted(
    dev: &str,
    was: &DeviceView,
    history: &History,
    server: &PathTree,
    path: &str,
) -> bool {
    let mut entries: BTreeSet<crate::tree::EntryId> = history
        .rows_when_moved(dev, path)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    entries.extend(
        history
            .earlier_places(dev, path)
            .iter()
            .filter_map(|place| was.synced.id_at(place)),
    );
    !entries.is_empty() && entries.iter().all(|id| server.path_of(*id).is_none())
}

/// Whether the device item at `path`, inside the person's folder at a
/// mount's place, is a synced item its person moved in that goes, or is
/// replaced, because Hearth did so with its entry (the owner, 2026-12-06:
/// "Hearth is source of truth"; M44): a file that still holds the content
/// it was synced with, whose entry Hearth (`server`) no longer has or has
/// with another content; a folder whose entries Hearth no longer has. A
/// file edited on the device is not one: its content is the person's.
fn follows_hearth_there(
    dev: &str,
    was: &DeviceView,
    history: &History,
    server: &PathTree,
    path: &str,
    kind: &Kind,
) -> bool {
    let Some(here) = kind.hash() else {
        return waits_for_an_entry_hearth_deleted(dev, was, history, server, path);
    };
    history
        .rows_when_moved(dev, path)
        .into_iter()
        .any(|(id, synced)| {
            synced == *here
                && server
                    .path_of(id)
                    .is_none_or(|at| server.hash_at(at) != Some(here))
        })
}

/// The one write a waiting item may get from the device that lists it:
/// when this device moves another item onto its very name on Hearth, the
/// two want one name there, and by the creation rows of 3.5 ("one side
/// created a name the other side moved a node to") the file steps aside
/// as a conflict copy, a rename on Hearth by the device that meets the
/// clash (3.17, R11, R51). Seen from outside: a move to a conflict copy
/// name of its own name, with this device's label, in its own folder,
/// after which another item holds the name on Hearth by the end of this
/// run of the device's engine (`run_end`; seed 562). A rename that only
/// makes the item fit this device leaves the name free, and is what 3.8
/// forbids.
fn steps_aside(write: &Write, path: &str, dev: &str, run_end: &ServerView) -> bool {
    match &write.op {
        WriteOp::Move(to) => {
            crate::tree::parent_path(to) == crate::tree::parent_path(path)
                && crate::name::is_conflict_copy_of(base_name(to), base_name(path), dev)
                && run_end.tree.get(path).is_some()
        }
        _ => false,
    }
}

/// sync.md 3.5's creation row "file and file, equal hash: adopt as one
/// node, no transfer", after a lost record too (I12; the plan on equal
/// contents adopted after a lost database): a device that has heard that
/// Hearth holds at a path the content its own file there holds, and has
/// no synced row there, adopts it; it never uploads that content to that
/// path again (the lead's ruling on the simulator's seed 22768, E84:
/// after a store cut the new life sent the bytes again, refused 409).
///
/// Heard only from a read of the feed of the mount that holds the path,
/// to its last page ([`RequestKind::MountRead`]): the feed is per mount
/// and paged (sync-api 6.3, 6.4), and a read that names no mount tells of
/// no path (the eleventh review's finding 4: an engine that read home's
/// feed first sent its new file in the share, refused 409, and adopted
/// once it read the share's).
#[must_use]
pub fn check_equal_adopted(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per (device, mount identity), the step of its last complete read of
    // that mount's feed.
    let mut heard: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        if let RequestKind::MountRead {
            mount,
            last_page: true,
        } = &r.kind
            && r.outcome == Outcome::Done
        {
            heard.insert((dev, mount.as_str()), i);
            continue;
        }
        let RequestKind::Upload { path, hash, .. } = &r.kind else {
            continue;
        };
        let before = trace.before(i);
        let p = nfc_path(path);
        let Some((_, mount)) = before.server.mount_of(&p) else {
            continue;
        };
        let (Some(&at), Some(d)) = (heard.get(&(dev, mount.id.as_str())), before.device(dev))
        else {
            continue;
        };
        let told = &trace.steps[at].after.server.tree;
        let now = &before.server.tree;
        let equal_everywhere = told.hash_at(&p) == Some(hash)
            && now.hash_at(&p) == Some(hash)
            && told.id_at(&p) == now.id_at(&p)
            && d.tree.hash_at(path) == Some(hash);
        if equal_everywhere && d.synced.id_at(&p).is_none() {
            out.push(violation(
                Guarantee::I11,
                i,
                Some(dev),
                Some(path),
                "a file equal on both sides with no row adopted as one node, with no transfer (3.5's creation row; I12)".into(),
                format!("{hash} uploaded again, which Hearth held there as the device had heard"),
            ));
        }
    }
    out
}

/// The lead's ruling on the twelfth review's finding 1: every feed read in
/// a trace names its mount and whether it reached the last page
/// (`RequestKind::MountRead`; sync-api 6.3, 6.4: `mount` is required). A
/// read that names neither (`Changes`, `Tree`) is the runner's fault, so
/// that no producer skips the adopt check ([`check_equal_adopted`]) in
/// silence.
#[must_use]
pub fn check_reads_named(trace: &Trace) -> Vec<Violation> {
    trace
        .steps
        .iter()
        .enumerate()
        .filter_map(|(i, step)| {
            let (dev, r) = request(&step.event)?;
            matches!(r.kind, RequestKind::Changes | RequestKind::Tree).then(|| {
                violation(
                    Guarantee::Runner,
                    i,
                    Some(dev),
                    None,
                    "every feed read named by its mount and page (RequestKind::MountRead; sync-api 6.3, 6.4)".into(),
                    format!("{:?}", r.kind),
                )
            })
        })
        .collect()
}

/// I11 (sync.md 2): "A crash at any instruction ... and any network
/// failure at any request leave the state database consistent and the
/// next start resumes without redoing completed transfers and without
/// violating I1 to I5." I1 to I5 are checked at every step anyway.
///
/// Checked here: a device never uploads again a content to a path where
/// an earlier upload of it was answered and Hearth still holds it, and
/// never downloads again a content to a path where an earlier download
/// of it was put in place and is still there, both since the last
/// restore (a restore takes away the past they were answered in, R22).
/// (An upload whose answer was lost may be repeated: the device cannot
/// know, sync-api 8.5.)
#[must_use]
pub fn check_i11(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut uploaded: BTreeSet<(String, String, Hash)> = BTreeSet::new();
    let mut downloaded: BTreeSet<(String, String, Hash)> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        // A restore takes the past those transfers were answered in away:
        // the devices resync without history (R22: nothing held of the
        // mount is used again), and a content Hearth holds again at that
        // path was put there by the restore or by another device, never by
        // the first upload (the simulator's quick seed 131).
        if matches!(
            step.event,
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound)
        ) {
            uploaded.clear();
            downloaded.clear();
        }
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        match &r.kind {
            RequestKind::Upload { path, hash, .. } => {
                let key = (dev.to_string(), path.clone(), hash.clone());
                if uploaded.contains(&key) && before.server.tree.hash_at(path) == Some(hash) {
                    out.push(violation(
                        Guarantee::I11,
                        i,
                        Some(dev),
                        Some(path),
                        format!(
                            "no second upload of {hash}: the first was answered and Hearth holds it"
                        ),
                        "uploaded again".into(),
                    ));
                }
                if r.outcome == Outcome::Done {
                    uploaded.insert(key);
                }
            }
            RequestKind::Download { path, hash, .. } => {
                let key = (dev.to_string(), path.clone(), hash.clone());
                let still_here = before
                    .device(dev)
                    .and_then(|d| find_by_nfc(&d.tree, path))
                    .and_then(Kind::hash)
                    == Some(hash);
                if downloaded.contains(&key) && still_here {
                    out.push(violation(
                        Guarantee::I11,
                        i,
                        Some(dev),
                        Some(path),
                        format!("no second download of {hash}: it is already in place"),
                        "downloaded again".into(),
                    ));
                }
                if r.outcome == Outcome::Done {
                    downloaded.insert(key);
                }
            }
            _ => {}
        }
    }
    out
}

/// I12 (sync.md 2): "Deleting it loses no data: the next start compares
/// disk and Hearth by content hash and resyncs (identical files are
/// adopted without transfer; differing ones become conflict copies)."
/// Losing no data is I1 and the settled outcome; checked here: after the
/// database is deleted and until the run settles, the device transfers
/// no content that both sides hold at the same path at that moment, and
/// it deletes and replaces nothing on the strength of a history it no
/// longer has ([`resync_without_history`]). (A file the person deleted
/// before the loss is rightly fetched again: without its history the
/// device cannot tell a delete from a file it never had, R13.)
#[must_use]
pub fn check_i12(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut lost_db: BTreeSet<String> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                lost_db.insert(device.clone());
            }
            Event::Settled => lost_db.clear(),
            _ => {}
        }
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        if !lost_db.contains(dev) {
            continue;
        }
        let (RequestKind::Download { path, hash, .. } | RequestKind::Upload { path, hash, .. }) =
            &r.kind
        else {
            continue;
        };
        let before = trace.before(i);
        let local = before
            .device(dev)
            .and_then(|d| find_by_nfc(&d.tree, path))
            .and_then(Kind::hash);
        if local == Some(hash) && before.server.tree.hash_at(path) == Some(hash) {
            out.push(violation(
                Guarantee::I12,
                i,
                Some(dev),
                Some(path),
                format!("identical content {hash} adopted without transfer"),
                format!("{:?}", r.kind),
            ));
        }
    }
    out.extend(resync_without_history(
        trace,
        Guarantee::I12,
        |_, event| match event {
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => Some(vec![device.as_str()]),
            _ => None,
        },
    ));
    out
}

/// I13 (sync.md 2): "The same seed gives the same run in the simulator,
/// byte for byte in its log." Compares the logs of two runs of one seed;
/// the first differing line is the counterexample.
#[must_use]
pub fn check_i13(first: &[String], second: &[String]) -> Option<Violation> {
    let n = first.len().max(second.len());
    for i in 0..n {
        let (a, b) = (first.get(i), second.get(i));
        if a != b {
            return Some(Violation {
                guarantee: Guarantee::I13,
                step: Some(i),
                device: None,
                path: None,
                expected: format!("log line {i} {a:?}"),
                found: format!("{b:?}"),
            });
        }
    }
    None
}
