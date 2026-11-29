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

use crate::listing::{Facts, History, Listings, Reason};
use crate::name::nfc;
use crate::scenario::{Act, AdminOp, FaultOp, Side};
use crate::trace::{
    Condition, DeviceView, EngineAction, Event, ListedAt, Outcome, Request, RequestKind, RootState,
    ServerView, Shared, Snapshot, Trace, Write, WriteOp,
};
use crate::tree::{EntryId, Hash, Kind, PathTree, base_name, is_within, nfc_path, parent_path};

mod disk;
#[cfg(test)]
mod tests;

pub use disk::{DiskChange, disk_change, disk_losses, hearth_losses};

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
    /// Mass change: more than this many files... (sync.md 3.11: 50).
    pub mass_files: usize,
    /// ...and more than this fraction of the mount, as numerator and
    /// denominator (3.11: a quarter).
    pub mass_fraction: (usize, usize),
    /// The slow timer's period, microseconds: a settled device retries a
    /// listed item at most once in it (3.17, R46: "one setting, an hour
    /// by default, never under 5 minutes").
    pub slow_period_us: i64,
}

impl CheckConfig {
    /// The settings sync.md 3.11 and R46 name, and a settle bound for
    /// small scenarios (the simulator states its own for large ones).
    #[must_use]
    pub fn plan_defaults() -> Self {
        CheckConfig {
            settle_bound: 10_000,
            mass_files: 50,
            mass_fraction: (1, 4),
            slow_period_us: 3_600_000_000,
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
/// [`check_i13`]).
#[must_use]
pub fn check_trace(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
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
    out.extend(check_i12(trace));
    out.extend(check_mass_change(trace, cfg));
    out.extend(check_one_disk_change_per_step(trace));
    out.extend(check_in_use(trace));
    out.extend(check_edit_under_temporary(trace));
    out.extend(check_moves_between_mounts(trace));
    out.extend(check_mount_place_taken(trace));
    out.extend(crate::outcome::check_outcomes(trace));
    out
}

/// I3, the lead's ruling of 2026-11-29 (`mount_place_taken`): a folder
/// the person made, with content of their own, at the place where a mount
/// arrived "is listed and left untouched, and nothing in it is uploaded"
/// into the mount. Checked at every request Hearth carried out (an upload
/// or a write): none comes from a device while it lists such a folder
/// and the request's path is inside it. (What Hearth may lose by such a
/// write is I1's, judged as for any write.)
#[must_use]
pub fn check_mount_place_taken(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        if !matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        let sent: Vec<&str> = match &r.kind {
            RequestKind::Upload { path, .. } => vec![path],
            RequestKind::Write(w) => match &w.op {
                WriteOp::Move(to) => vec![&w.path, to],
                _ => vec![&w.path],
            },
            _ => Vec::new(),
        };
        let Some(held) = trace.held(i, dev) else {
            continue;
        };
        for (at, code) in &held.listed {
            let ListedAt::Device(folder) = at else {
                continue;
            };
            if Reason::parse(code) != Reason::MountPlaceTaken {
                continue;
            }
            let folder = nfc_path(folder);
            if let Some(p) = sent.iter().find(|p| is_within(&nfc_path(p), &folder)) {
                out.push(violation(
                    Guarantee::I3,
                    i,
                    Some(dev),
                    Some(p),
                    "nothing in a folder listed mount_place_taken uploaded into the mount (the lead's ruling, 2026-11-29)".into(),
                    format!("{:?}", r.kind),
                ));
            }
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
///   all (contract (l));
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
///   part 2 deletes the item on Hearth; seeds 12350, 15233.)
#[must_use]
pub fn check_moves_between_mounts(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per device, the entries its person moved across primary mounts,
    // each with the mount it went to.
    let mut moved: BTreeMap<String, BTreeMap<EntryId, String>> = BTreeMap::new();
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
                if let (Some((a, va)), Some((b, vb))) = (mount(from), mount(to))
                    && a != b
                    && !moved_out_of_sync(trace, &step.after, d, to)
                    && !crate::scenario::is_external_kind(&va.kind)
                    && !crate::scenario::is_external_kind(&vb.kind)
                    && let Some(dv) = before.device(d)
                {
                    let ids = rows_moved_with(dv, from, gone.get(d.as_str()));
                    moved
                        .entry(d.clone())
                        .or_default()
                        .extend(ids.into_iter().map(|id| (id, b.clone())));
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

/// The finding of a delete on Hearth, at step `i` by `device`, of an
/// entry its person moved across two mounts of the primary store
/// (`moved`, each entry with the mount it went to): the move by id was
/// due (plan 4.3). Not where the mount it went to has left since: the
/// item is then out of sync, and its delete on Hearth is R6's.
fn deleted_after_a_move(
    i: usize,
    device: &str,
    w: &Write,
    moved: Option<&BTreeMap<EntryId, String>>,
    before: &Snapshot,
) -> Option<Violation> {
    let id = w.entry?;
    let to = moved?.get(&id)?;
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

/// The synced rows (their entry ids) a person's move of `from` on the
/// device `dv` takes along: the rows at and below it of what the disk
/// holds there. A row whose item its person already deleted (its delete
/// still to be sent) moved nowhere (seed 3430), and so does one at or
/// below a path in `gone`, which the person deleted or made another kind
/// since the last settled point, whatever new item stands there now
/// (seed 1544).
fn rows_moved_with(dv: &DeviceView, from: &str, gone: Option<&BTreeSet<String>>) -> Vec<EntryId> {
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
        .map(|(_, id)| *id)
        .collect()
}

/// sync.md 3.10, "File in use" (Hearth main c609e721): "A retry never
/// writes a download into a file in use (I2)." Checked at every engine
/// step: a file the disk reports in use (`fault <device> in-use`, until
/// `in-use-end`) keeps its content at its path; what its engine puts
/// there instead is reported. (The listing "in use", after two failures
/// in a row, is judged with the other listings: [`crate::listing`].)
#[must_use]
pub fn check_in_use(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // (device, the file's path in NFC) while the disk reports it in use.
    let mut in_use: BTreeSet<(String, String)> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            // Only a file the disk has can be in use, and only while it
            // has it ([`crate::listing::has_file`]).
            Event::Fault {
                device,
                fault: FaultOp::InUse(path),
            } => {
                let path = nfc_path(path);
                if trace
                    .before(i)
                    .device(device)
                    .is_some_and(|d| crate::listing::has_file(&d.tree, &path))
                {
                    in_use.insert((device.clone(), path));
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::InUseEnd(path),
            } => {
                in_use.remove(&(device.clone(), nfc_path(path)));
            }
            Event::Engine { device, .. } => {
                let (Some(b), Some(a)) =
                    (trace.before(i).device(device), step.after.device(device))
                else {
                    continue;
                };
                for (d, path) in &in_use {
                    if d != device {
                        continue;
                    }
                    let at = |t: &PathTree| {
                        t.entries
                            .iter()
                            .find(|(p, _)| nfc_path(p) == *path)
                            .and_then(|(_, k)| k.hash().cloned())
                    };
                    let (was, now) = (at(&b.tree), at(&a.tree));
                    if was.is_some() && now.is_some() && was != now {
                        out.push(violation(
                            Guarantee::I2,
                            i,
                            Some(device),
                            Some(path),
                            "a retry never writes a download into a file in use (3.10, I2)".into(),
                            format!("its content went from {was:?} to {now:?}"),
                        ));
                    }
                }
            }
            _ => {}
        }
        // (A root that is away hides its disk; the file is not gone.)
        in_use.retain(|(device, path)| {
            step.after.device(device).is_some_and(|d| {
                d.root != RootState::Present || crate::listing::has_file(&d.tree, path)
            })
        });
    }
    out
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
/// does not count. Two removals pass apart: what the person removed
/// with the `no_trash` listing's "Remove" (3.7: "the engine never
/// chooses that itself"), and the accepted risk of R52
/// ([`outside_changes`]).
///
/// Also: no engine step makes a content vanish from everywhere at once,
/// except a delete the engine sends on a mount without trash and a
/// replace on a mount without versions, which the contract makes final
/// (sync-api 17, I1 row).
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
            };
            let judged = judged.left_the_device();
            out.extend(judged.violations);
            let mut excused: BTreeSet<Hash> = judged.removed_by_person;
            excused.extend(by_program);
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
        for h in device_places(b, self.device, self.ever) {
            if now.contains(h) || after.server.tree.holds(h) || self.by_program == Some(h) {
                continue;
            }
            // The entries the device held this content for: its synced
            // rows with that content, by id (R50, R52: "for that entry").
            let entries: Vec<(EntryId, &String)> = b
                .synced
                .entries
                .iter()
                .filter(|(_, k)| k.hash() == Some(h))
                .filter_map(|(p, _)| b.synced.id_at(p).map(|id| (id, p)))
                .collect();
            if entries
                .iter()
                .any(|(id, _)| after.server.kept.get(id).is_some_and(|k| k.contains(h)))
            {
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

    /// The entry whose backend act R52 accepts this removal for: on a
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
            // Where the entry's file is: at its synced row, or where
            // Hearth has the entry now, when the device moved it there in
            // the same round before its row was written (seed 3342).
            let place = hearth_after.path_of(*id);
            let at_entry = |q: &str| {
                let q = nfc_path(q);
                q == **row || listings.to_hearth(&q) == **row || place.is_some_and(|p| *p == q)
            };
            let written = self.backend.get(id)?.iter().any(|(old, _)| {
                old == h
                    && a.tree
                        .entries
                        .iter()
                        .any(|(q, k)| k.hash().is_some_and(|now| now != h) && at_entry(q))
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
/// content is in the temporary places"; the one exception is a crash in
/// that window with the database lost, after which it is in
/// `recovered/`, listed `recovered`.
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
                ));
            }
        }
        ever.note(&step.after);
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

/// I2's rule for one engine step of `dev` (`was` before it, `now` after):
/// the contents the synced tree does not record that the step took from
/// a real name, or out of the temporary places, without keeping them
/// where R24 allows. `by_program` is the content a program's write
/// overwrote in this step ([`overwritten_by_program`]): the program's
/// act, not the engine's.
fn unsynced_not_kept(
    step: usize,
    dev: &str,
    (was, now): (&DeviceView, &DeviceView),
    hearth: &ServerView,
    ever: &EverHeld<'_>,
    by_program: Option<&Hash>,
) -> Vec<Violation> {
    let mut out = Vec::new();
    // Where an unsynced content may be after the step.
    let kept = |old: &Hash| {
        by_program == Some(old)
            || now.tree.holds(old)
            || hearth.tree.holds(old)
            || now.temporary.contains(old)
            || (now.recovered.contains(old)
                && now
                    .listed
                    .get(&ListedAt::Recovered(old.clone()))
                    .map(String::as_str)
                    == Some("recovered"))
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
        // (seed 3852).
        if was.synced.holds(old) || kept(old) {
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
    let mut windows: BTreeMap<&str, ItemWindow> = BTreeMap::new();
    for name in trace.start.devices.keys() {
        windows.insert(name.as_str(), ItemWindow::default());
    }
    for (i, step) in trace.steps.iter().enumerate() {
        held.note(&step.after);
        match &step.event {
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
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        out.extend(synced_without_both(
            i,
            dev,
            &step.event,
            before,
            &step.after,
            &held,
            windows.get(dev),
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
/// - after a 412 `epoch`, the device sends no write that names the epoch
///   it was refused for: "it drops the operation, and resyncs every mount
///   whose epoch it sent ... before it plans anything there again", and
///   the resync reads the listing, which carries the new epoch.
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
    // Per device, the epochs a 412 `epoch` refused it for.
    let mut refused_for: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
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
            refused_for.entry(dev).or_default().extend(stale);
        }
        if w.epochs.is_some() {
            sent_epochs.insert(dev);
        }
    }
    out
}

/// A storage's epoch changes only where Hearth was restored (`admin
/// restore`, the one event of a restore to a judge) or where Hearth found
/// a restore made by hand at a later request and renewed the epochs there
/// (`admin restore-found`; the lead's ruling MQ11). An epoch changed at
/// any other step is a finding: a write planned before it would be
/// refused for no restore, and one planned on a restored past would not.
/// Each mount is compared with the epoch it last had, also across a time
/// it was away (a share that leaves and comes back keeps its storage's
/// epoch); a restore gives every storage a new one, present or not.
fn epochs_renewed_only_by_a_restore(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut last: BTreeMap<&str, &str> = trace
        .start
        .server
        .mounts
        .iter()
        .map(|(m, v)| (m.as_str(), v.epoch.as_str()))
        .collect();
    for (i, step) in trace.steps.iter().enumerate() {
        if matches!(
            step.event,
            Event::Admin(AdminOp::Restore | AdminOp::RestoreFound)
        ) {
            last.clear();
        }
        for (m, v) in &step.after.server.mounts {
            if let Some(was) = last.insert(m.as_str(), v.epoch.as_str())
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
/// on the disk, which is followed back through the person's own renames
/// since the last settled point to the device's synced rows; every row at
/// or below one of those places is an entry the person removed. (The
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
    // Per device, since the last settled point: its person's renames, in
    // order (NFC), the entries its person removed, and of those the
    // folders its person deleted or made files.
    let mut renames: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    let mut removed: BTreeMap<&str, BTreeSet<EntryId>> = BTreeMap::new();
    let mut deleted_folders: BTreeMap<&str, BTreeSet<EntryId>> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        forget_folders_back_on_disk(trace, i, &mut deleted_folders);
        match &step.event {
            Event::Settled => {
                renames.clear();
                removed.clear();
                deleted_folders.clear();
            }
            Event::Person {
                side: Side::Device(d),
                act,
                applied: true,
            } => {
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
                    // Every synced row whose item, followed through the
                    // person's renames since the settled point, is now at
                    // or below the place the act takes away (an item
                    // moved into the folder goes with it: seed 3871).
                    let at = meant_on_disk(&dv.tree, volume, path);
                    let moves = renames.get(d.as_str()).map_or(&[][..], Vec::as_slice);
                    let ids = removed.entry(d.as_str()).or_default();
                    // A rename out of sync is not a delete: the folder
                    // keeps its birth time and may come back by its id.
                    let deleted = matches!(act, Act::Delete { .. } | Act::Retype { .. });
                    for (row, id) in &dv.synced.ids {
                        if current_place(&nfc_path(row), moves)
                            .is_some_and(|now| is_within(&now, &at))
                        {
                            ids.insert(*id);
                            if deleted && dv.synced.get(row).is_some_and(Kind::is_folder) {
                                deleted_folders.entry(d.as_str()).or_default().insert(*id);
                            }
                        }
                    }
                }
                if let Act::Rename { from, to } = act {
                    let from = before.device(d).map_or_else(
                        || nfc_path(from),
                        |dv| meant_on_disk(&dv.tree, volume, from),
                    );
                    renames
                        .entry(d.as_str())
                        .or_default()
                        .push((from, nfc_path(to)));
                }
            }
            _ => {}
        }
        let Some((dev, w)) = carried_write(&step.event) else {
            continue;
        };
        if let WriteOp::Move(to) = &w.op
            && let Some(entry) = w.entry
            && deleted_folders
                .get(dev)
                .is_some_and(|ids| ids.contains(&entry))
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
        let moved_out = moved_into_departed(
            trace.before(i).device(dev),
            entry,
            renames.get(dev).map_or(&[][..], Vec::as_slice),
        );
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
        }
    }
    out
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

/// Whether the person of device `d` moved the item of `entry` (its
/// synced row, followed through the person's renames) into a folder the
/// device now lists `no_longer_shared`: that folder is shut out of sync
/// like a folder chosen as not synced (3.17, R6), so the move took the
/// item out of sync, as a rename to a name outside sync does (R21 part
/// 2), and its entry's delete on Hearth is the person's (seed 5685).
fn moved_into_departed(
    d: Option<&DeviceView>,
    entry: EntryId,
    renames: &[(String, String)],
) -> bool {
    let Some(d) = d else {
        return false;
    };
    let Some(now) = d
        .synced
        .path_of(entry)
        .and_then(|row| current_place(row, renames))
    else {
        return false;
    };
    d.listed.iter().any(|(at, why)| {
        why == "no_longer_shared"
            && matches!(at, ListedAt::Device(p) if is_within(&now, &nfc_path(p)) && now != nfc_path(p))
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
    reason = "one rule's inputs: the step, its device, the snapshots around it, what Hearth held, the person's renames"
)]
fn synced_without_both(
    step: usize,
    dev: &str,
    event: &Event,
    before: &Snapshot,
    after: &Snapshot,
    held: &EverHeld<'_>,
    window: Option<&ItemWindow>,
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
        if was == Some(hash) {
            continue;
        }
        let hearth_had = held.entries.get(&id).is_some_and(|s| s.contains(hash));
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
        };
        // Or the item held it when its latest read in the window took it,
        // the read being what Hearth then confirmed (the sequel to MR27,
        // races/upload-edit-12 and upload-delete-12): a later edit or
        // delete is the person's new change, judged at the next settled
        // point; an older content of the file is no such read.
        let in_window = window.is_some_and(|w| w.last_read(&places, id) == Some(hash));
        let file_has = holds(&a.tree)
            || holds(&b.tree)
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
                    "Hearth's entry {id} has held it: {hearth_had}; the device's file at that path holds it: {file_has}"
                ),
            ));
        }
    }
    out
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
    let mut corrupted: BTreeSet<&str> = BTreeSet::new();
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
            }
            Event::Fault {
                device,
                fault: FaultOp::Corrupt(_),
            } => {
                corrupted.insert(device);
            }
            // A program's write into a file under its temporary name is
            // saved by its person (`fault edit-after-rename`).
            Event::Fault {
                fault: FaultOp::EditAfterRename(_, content),
                ..
            } => {
                known.insert(content.clone());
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
                if let Some(h) = kind.hash()
                    && !known.contains(h)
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
            let recent = starts
                .iter()
                .filter(|t| time - **t < cfg.slow_period_us)
                .count();
            starts.push(time);
            let allowed = if code == "refused:locked" { 2 } else { 1 };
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
    // The person's renames, for the items a `no_trash` listing is on
    // (E35; seed 7525: the person moved the item after its row).
    let mut history = History::default();
    for (i, step) in trace.steps.iter().enumerate() {
        history.note(&step.event, trace.before(i), &step.after);
        if !matches!(step.event, Event::Settled) {
            continue;
        }
        let server = &step.after.server.tree;
        for path in server.entries.keys() {
            if nfc_path(path) != *path {
                out.push(violation(
                    Guarantee::I8,
                    i,
                    None,
                    Some(path),
                    "names on Hearth in NFC".into(),
                    "a name not in NFC".into(),
                ));
            }
        }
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
                let same = server.get(&hearth).is_some_and(|k| k.same_content(kind));
                if listings.explains_device(path) {
                    if same {
                        listed_and_held.push(hearth);
                    }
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
                let recorded = synced_as_held(d, &listings, path, &hearth, kind);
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
                    || outside_sync(server, path, volume)
                    || listings.explains_hearth(path)
                    || waits_for_remove(name, d, &listings, &history, server, path)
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
            out.extend(synced_rows_unexplained(
                i, name, d, server, &listings, &history, volume,
            ));
        }
    }
    out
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
    server: &PathTree,
    listings: &Listings<'_>,
    history: &History,
    volume: crate::name::Volume,
) -> Vec<Violation> {
    let mut out = Vec::new();
    for (row, kind) in &d.synced.entries {
        let Some(h) = kind.hash() else { continue };
        let hearth_path = d.synced.id_at(row).and_then(|id| server.path_of(id));
        let on_hearth = hearth_path.is_some_and(|p| server.hash_at(p) == Some(h));
        let here: Vec<&String> = d
            .tree
            .entries
            .keys()
            .filter(|q| nfc_path(q) == *row || listings.to_hearth(q) == *row)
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
            || no_trash_item_of_row(device, listings, history, row);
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
/// as a conflict copy is well formed and names a device of the run. (How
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
            Event::Person {
                act:
                    Act::Create { path, .. }
                    | Act::Rename { to: path, .. }
                    | Act::Copy { to: path, .. }
                    | Act::Mkdir { path },
                applied: true,
                ..
            } => {
                person_names.insert(nfc(base_name(path)));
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
        departed.note(trace, i);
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
            // (At the place the mount has or had, which contract (o) may
            // have numbered; the scenario's name besides.)
            Event::Admin(AdminOp::ShareLeave { path } | AdminOp::ShareArrive { path }) => {
                let (before, after) = (trace.before(i), &trace.steps[i].after);
                let changed: Vec<String> = before
                    .server
                    .mounts
                    .keys()
                    .filter(|m| !after.server.mounts.contains_key(*m))
                    .chain(
                        after
                            .server
                            .mounts
                            .keys()
                            .filter(|m| !before.server.mounts.contains_key(*m)),
                    )
                    .map(|m| nfc_path(m))
                    .chain(std::iter::once(nfc_path(path)))
                    .collect();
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
    /// (device, the folder's path as on that disk).
    watched: BTreeSet<(String, String)>,
}

impl DepartedShares {
    /// Takes note of step `i`.
    fn note(&mut self, trace: &Trace, i: usize) {
        let before = trace.before(i);
        let after = &trace.steps[i].after;
        for mount in before.server.mounts.keys() {
            if mount.is_empty() || after.server.mounts.contains_key(mount) {
                continue;
            }
            for (device, d) in &after.devices {
                if let Some(here) = d.tree.entries.keys().find(|p| nfc_path(p) == *mount) {
                    self.watched.insert((device.clone(), here.clone()));
                }
            }
        }
        for mount in after.server.mounts.keys() {
            if !before.server.mounts.contains_key(mount) {
                self.watched
                    .retain(|(_, folder)| nfc_path(folder) != *mount);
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
                self.watched.retain(|(d, folder)| {
                    d != device || !is_within(&nfc_path(folder), &nfc_path(path))
                });
            }
            Event::Fault {
                device,
                fault: FaultOp::RootReplaced,
            } => self.watched.retain(|(d, _)| d != device),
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
            for (device, folder) in &self.watched {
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
        for (device, folder) in &self.watched {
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
    a.listed
        .iter()
        .filter(|(at, code)| {
            Reason::parse(code) == Reason::NoLongerShared && b.listed.get(*at) != Some(*code)
        })
        .filter(|(at, _)| !history.has_left(&nfc_path(at.path())))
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
/// - a request about a path outside sync for this device: a download,
///   an upload or a write there, or a move to there (a local rename to
///   an ignored name is a delete for Hearth, never a move);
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
    if let Some((_, r)) = request(&step.event) {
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
    hearth
        .entries
        .keys()
        .filter(|path| engine_name_top(hearth, path, facts.volume))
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
/// with the entry's content under it (seeds 1439, 1819).
fn moved_back(b: &DeviceView, a: &DeviceView, listed: &str, p: &str, kind: &Kind) -> bool {
    let mut moved = p;
    while moved != listed && is_within(moved, listed) {
        let below = &p[moved.len()..];
        let folder = b.tree.get(moved).is_some_and(Kind::is_folder);
        let back = b.synced.entries.iter().any(|(home, synced)| {
            synced.is_folder() == folder
                && !b.tree.entries.keys().any(|q| nfc_path(q) == *home)
                && a.tree.entries.iter().any(|(q, k)| {
                    nfc_path(q) == format!("{home}{}", nfc_path(below)) && k.same_content(kind)
                })
        });
        if back {
            return true;
        }
        moved = crate::tree::parent_path(moved);
    }
    false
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
        if !always && !still.contains_key(at) {
            continue;
        }
        match at {
            ListedAt::Device(path) => {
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
                for (touched, kind) in touched_device_item(was, now, end, &listings, path, reason) {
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
/// this run of its engine.
fn touched_device_item<'a>(
    was: &'a DeviceView,
    now: &DeviceView,
    end: &DeviceView,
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
                    || (entry.as_str() != path && moved_back(was, now, path, entry, kind))
            };
            !kept
        })
        .collect()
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

/// The files deleted or overwritten, by side (`device`, `hearth`) and
/// mount: the unit R1 counts in.
type Counted = BTreeMap<(&'static str, String), usize>;

/// One file the guard counts (sync.md 3.11, R1): a content that left a
/// path at an engine step, on one side of one mount. The lead's ruling
/// MQ12 names an approved item by its entry, its content hash and its
/// place, so the guard keeps what was lost and where, not only how many.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    /// `device` (the disk) or `hearth`.
    pub side: &'static str,
    /// The mount the path is in, by Hearth's tree before the step.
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

/// Adds one file per loss to `counted`.
fn add_losses<'a>(counted: &mut Counted, losses: impl IntoIterator<Item = &'a Loss>) {
    for loss in losses {
        *counted.entry(loss.key()).or_insert(0) += 1;
    }
}

/// Adds every count of `more` to `counted`.
fn add_counts(counted: &mut Counted, more: &Counted) {
    for (key, n) in more {
        *counted.entry(key.clone()).or_insert(0) += n;
    }
}

/// What an approval reads of one moment (the lead's ruling MQ12):
/// Hearth's tree with its entry ids, a device's disk and its synced
/// tree.
#[derive(Debug, Clone, Copy)]
pub struct Sides<'a> {
    /// Hearth's tree, with its entry ids (R50).
    pub hearth: &'a PathTree,
    /// The device's disk, by path as spelled there.
    pub disk: &'a PathTree,
    /// The device's synced tree, by Hearth path, with ids.
    pub synced: &'a PathTree,
}

impl<'a> Sides<'a> {
    /// The three trees of `device` in `s`, where the device is in it.
    #[must_use]
    pub fn of(s: &'a Snapshot, device: &str) -> Option<Self> {
        s.device(device).map(|d| Sides {
            hearth: &s.server.tree,
            disk: &d.tree,
            synced: &d.synced,
        })
    }
}

/// What an approval follows from step to step (the lead's ruling MQ12):
/// what changed since the confirmation other than by the device's own
/// engine ("an approved item whose content or place Hearth or a person
/// changed since"): the entries and paths of Hearth that another device,
/// the web or the operator wrote, and the disk's paths (in NFC) that the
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
    /// The disk's paths the person changed since, in NFC.
    disk_paths: BTreeSet<String>,
    /// The engine's own moves on the disk since, in order.
    moves: Vec<(String, String)>,
    /// The person's moves on the disk in the run, in order (a step of the
    /// person's whose one change is a move, read from the disk: a volume
    /// may resolve the act's spelling to another name).
    renames: Vec<(String, String)>,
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
            disk_paths: BTreeSet::new(),
            moves: Vec::new(),
            renames: Vec::new(),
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
            } else if !std::sync::Arc::ptr_eq(&before.server.tree, &step.after.server.tree) {
                for (path, ids) in tree_changes(&before.server.tree, &step.after.server.tree) {
                    self.hearth_paths.insert(path);
                    self.entries.extend(ids);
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
///   the same synced row then and now, and no write by another device,
///   the web or the operator touched that row's entry since.
/// - A loss on Hearth is approved when the entry held that content when
///   the pause was shown, no such write touched the entry since, and the
///   person changed nothing on the disk at the entry's synced row, nor
///   at a folder above it.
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
) -> bool {
    let changed = watch;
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
            Some(id) => !changed.entries.contains(&id),
            None => {
                untouched_up(&changed.hearth_paths, &nfc_path(&then))
                    && untouched_up(&changed.hearth_paths, &nfc_path(&loss.path))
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
        if changed.entries.contains(&id) || held_then != Some(&loss.hash) {
            return false;
        }
        match now.synced.path_of(id).or_else(|| shown.synced.path_of(id)) {
            Some(row) => untouched_up(&changed.disk_paths, row),
            None => untouched_up(&changed.disk_paths, &nfc_path(&loss.path)),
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
/// content count sixty (the review's finding 15). The denominator is the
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
/// A trace names no pause's mounts yet (docs/model-needs.md asks for
/// them), so which mounts and sides the pause named is read from the
/// counts: those that the count before the confirmation and the approved
/// plan together take past both thresholds. Those restart from nothing
/// at the confirmation; every other count runs on, with the approved
/// plan's files in it. That is known only once the plan is done, so the
/// steps an approval covers are judged when it ends ([`Approval::end`]),
/// each at its own place in the run: the files counted afresh in a mount
/// and side the pause named from the confirmation on, those of any other
/// with the count before it and the approved files.
///
/// And the guard pauses for nothing else: a mass-change pause confirmed
/// with no outside event between the pause and the end of its approval
/// must name at least one mount and side so read; a pause not due is a
/// finding. (Not judged where an outside event came between, another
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
                let was_paused = before.device(device).is_some_and(|d| d.paused.is_some());
                if !was_paused
                    && step.after.device(device).and_then(|d| d.paused.as_deref())
                        == Some("mass_change")
                {
                    g.paused_at = Some(i);
                    // The plan it asks about was made now: the counts it
                    // was judged against are those after any quiet day
                    // up to this moment, and they stay while it asks.
                    g.quiet_days_end_all(elapsed(&step.after, device));
                }
                let start = *g.run_start.get_or_insert(i);
                let (mut losses, waiting) = changed_files(before, &step.after, device);
                losses.extend(released(&mut g.waiting, before, &step.after, device));
                g.waiting.extend(waiting);
                g.quiet_days_end(&losses, elapsed(&step.after, device));
                if let Some(approval) = &mut g.approval {
                    approval.count(trace, i, start, device, &losses);
                    continue;
                }
                add_losses(&mut g.counted, &losses);
                g.judge(trace, i, start, device, cfg, &mut out);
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
                g.end_approval(trace, device, cfg, &mut out);
                let owed = g.paused_at.take().is_some();
                g.approval = Some(Approval {
                    at: i,
                    owed,
                    counted_before: std::mem::take(&mut g.counted),
                    approved: Counted::new(),
                    taken: BTreeSet::new(),
                    watch: ApprovalWatch::new(device, i),
                    steps: Vec::new(),
                });
                g.run_start = None;
            }
            // A settled point ends the approved plan (the engines are at
            // rest), and no count.
            Event::Settled => {
                for (device, g) in &mut guards {
                    g.end_approval(trace, device, cfg, &mut out);
                    g.paused_at = None;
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
    /// The plan a confirmation approved, while it runs.
    approval: Option<Approval>,
    /// Per mount and side, the device's elapsed time ([`elapsed`]) at its
    /// last counted change there.
    last_change: BTreeMap<(&'static str, String), (bool, i64)>,
    /// Losses of the disk whose content went into the engine's temporary
    /// place, until it leaves it ([`released`]).
    waiting: Vec<Loss>,
}

/// A confirmation's approved plan, while it runs (the lead's rulings R1W
/// and MQ12).
struct Approval {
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
    /// The approved items already let through: each lets one loss go.
    taken: BTreeSet<Loss>,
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
}

impl Approval {
    /// Sorts the losses of engine step `i` into the approved plan and
    /// what counts afresh ([`approved_loss`]), and keeps the step to be
    /// judged at the end.
    fn count(&mut self, trace: &Trace, i: usize, run_start: usize, device: &str, losses: &[Loss]) {
        self.watch.catch_up(trace, i);
        let shown = Sides::of(trace.before(self.at), device);
        let now = Sides::of(trace.before(i), device);
        let mut step = ApprovedStep {
            at: i,
            run_start,
            approved: Counted::new(),
            afresh: Counted::new(),
        };
        for loss in losses {
            let approved = !self.taken.contains(loss)
                && shown.zip(now).is_some_and(|(shown, now)| {
                    approved_loss(shown, now, &self.watch, self.watch.moves(), loss)
                });
            if approved {
                self.taken.insert(loss.clone());
                add_losses(&mut step.approved, [loss]);
            } else {
                add_losses(&mut step.afresh, [loss]);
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
        cfg: &CheckConfig,
    ) -> BTreeSet<(&'static str, String)> {
        let mut total = self.counted_before.clone();
        add_counts(&mut total, &self.approved);
        past_thresholds(trace.before(self.at), device, &total, cfg)
            .into_iter()
            .map(|(side, mount, _, _)| (side, mount))
            .collect()
    }
}

impl Guard {
    /// After engine step `i` of `device` outside an approval: one finding
    /// for the step that takes a count past the line, however many mounts
    /// and sides it takes there (a delete sent to Hearth leaves both sides
    /// at once), against the synced tree before `run_start`.
    fn judge(
        &mut self,
        trace: &Trace,
        i: usize,
        run_start: usize,
        device: &str,
        cfg: &CheckConfig,
        out: &mut Vec<Violation>,
    ) {
        let mut first = None;
        for (side, mount, n, total) in
            past_thresholds(trace.before(run_start), device, &self.counted, cfg)
        {
            if self.flagged.insert((side, mount.clone())) && first.is_none() {
                first = Some(unasked(i, device, &mount, side, n, total, cfg));
            }
        }
        out.extend(first);
    }

    /// Before the losses at elapsed time `now` are counted: each mount and
    /// side they change whose last counted change is a quiet day or more
    /// before `now`, on the same clock, starts again from nothing (option
    /// (b) of R1). Then `now` is the last change there.
    ///
    /// Not while a confirmation's plan runs: a pause already asking never
    /// runs out (sync.md 3.17, R1, the quiet day), so the counts its plan
    /// was judged against stay until the plan is done.
    fn quiet_days_end(&mut self, losses: &[Loss], now: (bool, i64)) {
        for loss in losses {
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
        let named = approval.named(trace, device, cfg);
        if named.is_empty() && approval.owed {
            out.push(violation(
                Guarantee::MassChange,
                approval.at,
                Some(device),
                None,
                "a pause only before deleting or overwriting more than the guard lets go unasked (3.11)".into(),
                "paused, and the count with what the confirmation let go stayed under that".into(),
            ));
        }
        self.counted = approval.counted_before;
        for key in &named {
            self.counted.remove(key);
            self.flagged.remove(key);
        }
        for step in &approval.steps {
            for (key, n) in &step.approved {
                if !named.contains(key) {
                    *self.counted.entry(key.clone()).or_insert(0) += n;
                }
            }
            add_counts(&mut self.counted, &step.afresh);
            self.judge(trace, step.at, step.run_start, device, cfg, out);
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
            "a pause before deleting or overwriting more than {} files and a quarter of the mount ({total} synced files) on {side}",
            cfg.mass_files
        ),
        format!("{n} files deleted or overwritten since the last confirmation, without one"),
    )
}

/// The (side, mount, files changed, synced files of the mount) of the
/// counts that pass both of the guard's thresholds (3.11, R1), against
/// the device's synced tree in `at`.
fn past_thresholds(
    at: &Snapshot,
    device: &str,
    counted: &Counted,
    cfg: &CheckConfig,
) -> Vec<(&'static str, String, usize, usize)> {
    let synced = at.device(device).map(|d| &d.synced);
    counted
        .iter()
        .filter_map(|((side, mount), n)| {
            let total = synced
                .map_or(0, |t| {
                    t.entries
                        .iter()
                        .filter(|(p, k)| {
                            !k.is_folder()
                                && at.server.mount_of(p).map(|(m, _)| m.as_str())
                                    == Some(mount.as_str())
                        })
                        .count()
                })
                .max(1);
            (*n > cfg.mass_files && n * cfg.mass_fraction.1 > total * cfg.mass_fraction.0)
                .then(|| (*side, mount.clone(), *n, total))
        })
        .collect()
}

/// The files an engine step of `device` deleted or overwrote, one
/// [`Loss`] each, counted per path on the disk ([`disk_losses`]) and per
/// entry on Hearth ([`hearth_losses`]): a move and a conflict copy keep
/// the old content, sixty files of one content deleted are sixty, and an
/// equal content arriving at another path cancels nothing (the review of
/// 2026-11-28, finding 9). Mounts by Hearth's tree before the step; a
/// device's paths are read in NFC, as they stand for Hearth's. Shared
/// with the stand-in, which counts its own steps by it, so that the two
/// judges cannot part (the review's note 19).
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
    let mount = |p: &str| {
        before
            .server
            .mount_of(&nfc_path(p))
            .map_or_default(|(m, _)| m.clone())
    };
    let mut losses = Vec::new();
    let mut waiting = Vec::new();
    if let (Some(b), Some(a)) = (before.device(device), after.device(device)) {
        for (path, hash) in disk_losses(&b.tree, &a.tree) {
            let to_temporary = a.temporary.contains(&hash) && !b.temporary.contains(&hash);
            let loss = Loss {
                side: "device",
                mount: mount(&path),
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
            mount: mount(&path),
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
    waiting: &mut Vec<Loss>,
    before: &Snapshot,
    after: &Snapshot,
    device: &str,
) -> Vec<Loss> {
    let (Some(b), Some(a)) = (before.device(device), after.device(device)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for h in b.temporary.difference(&a.temporary) {
        let Some(at) = waiting.iter().position(|w| w.hash == *h) else {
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
