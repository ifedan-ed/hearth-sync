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
//! the exact outcome where the documents fix it) are in
//! [`crate::outcome`]; [`check_trace`] runs both.
//!
//! Invariants of this module:
//!
//! - A checker reads a [`Trace`] and nothing else: no engine, no clock,
//!   no randomness. The same trace gives the same violations, in the
//!   same order.
//! - A checker never panics on a trace, however malformed: what it
//!   cannot read it reports or leaves to another checker.
//! - No checker excuses a difference because it is hard to judge. Every
//!   allowance is a rule of the plan or a ruling of 3.17, named in the
//!   comment beside it; anything else observed is a violation.
//! - Each guarantee has one function, and `check_trace` calls every one.
//!   tests/mutants.rs holds, for each, a broken sync that it must report.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::listing::{Facts, History, Listings, Reason};
use crate::name::nfc;
use crate::scenario::{Act, AdminOp, FaultOp, Side};
use crate::trace::{
    Condition, DeviceView, EngineAction, Event, ListedAt, Outcome, Request, RequestKind, RootState,
    ServerView, Snapshot, Trace, Write, WriteOp,
};
use crate::tree::{Hash, Kind, PathTree, base_name, is_within, nfc_path};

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
}

impl CheckConfig {
    /// The settings sync.md 3.11 names, and a settle bound for small
    /// scenarios (the simulator states its own for large ones).
    #[must_use]
    pub fn plan_defaults() -> Self {
        CheckConfig {
            settle_bound: 10_000,
            mass_files: 50,
            mass_fraction: (1, 4),
        }
    }
}

fn violation(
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
    out.extend(check_i1(trace));
    out.extend(check_i2(trace));
    out.extend(check_i3(trace));
    out.extend(check_i4_i5(trace));
    out.extend(check_i6(trace));
    out.extend(check_i7_quiescence(trace, cfg));
    out.extend(check_i8(trace));
    out.extend(check_i9(trace));
    out.extend(check_i10(trace));
    out.extend(check_i11(trace));
    out.extend(check_i12(trace));
    out.extend(check_mass_change(trace, cfg));
    out.extend(crate::outcome::check_outcomes(trace));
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

/// Whether Hearth holds `hash` as a current file, a version or in the
/// trash: the places I1 names on Hearth's side.
#[must_use]
pub fn on_hearth(server: &ServerView, hash: &str) -> bool {
    server.tree.holds(hash) || server.versions.contains(hash) || server.trash.contains(hash)
}

fn device_hashes(d: &DeviceView) -> BTreeSet<Hash> {
    let mut out: BTreeSet<Hash> = d.tree.hash_counts().into_keys().collect();
    out.extend(d.holding.iter().cloned());
    // "A replaced file waiting under `.hearthsync/tmp` or a `*.hearthtmp`
    // name for its check counts as held" (I1; 3.17, R17).
    out.extend(d.temporary.iter().cloned());
    out
}

fn everywhere(s: &Snapshot) -> BTreeSet<Hash> {
    let mut out: BTreeSet<Hash> = s.server.tree.hash_counts().into_keys().collect();
    out.extend(s.server.versions.iter().cloned());
    out.extend(s.server.trash.iter().cloned());
    for d in s.devices.values() {
        out.extend(device_hashes(d));
    }
    out
}

/// I1 (sync.md 2): "No byte sequence a person saved is ever removed from a
/// device by the engine unless, at that moment, the same byte sequence
/// exists in at least one of: the same device under another name,
/// Hearth's current files, Hearth's versions, Hearth's trash, or the
/// engine's holding area on that device."
///
/// Checked at every engine step of every device, against what Hearth
/// holds at that moment and nothing else: not the mount's `trash` flag
/// (a content removed behind Hearth's back is in no trash, 3.17 R37),
/// not what a proof once said (R20, R22: a recorded basis ends with the
/// storage's epoch). Also: no engine step makes a content vanish from
/// everywhere at once, except a delete the engine sends on a mount
/// without trash and a replace on a mount without versions, which the
/// contract makes final (sync-api 17, I1 row: "on mounts without trash,
/// treat a remote delete as final").
///
/// One allowance, the plan's own "honest limit" (section 2: the engine
/// cannot protect against "a person emptying Hearth's trash and versions
/// themselves"): a content that was in Hearth's trash when a person
/// emptied it, and that a device held only in its holding area, may be
/// emptied from there later. The entry's recorded basis (R12: Hearth's
/// trash had it) was true when it was held, and the person destroyed
/// the other copy knowingly.
///
/// That a version the people kept is still somewhere when the run
/// settles is checked in [`crate::outcome`].
#[must_use]
pub fn check_i1(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Contents that were in Hearth's trash when a person emptied it.
    let mut emptied: BTreeSet<&Hash> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let before = trace.before(i);
        if matches!(step.event, Event::Admin(AdminOp::EmptyTrash)) {
            emptied.extend(before.server.trash.iter());
        }
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let after = &step.after;
        // Whether `h` was, on this device, only in the holding area, and
        // its copy on Hearth went when a person emptied the trash.
        let trash_emptied = |h: &Hash| {
            emptied.contains(h)
                && before
                    .device(dev)
                    .is_some_and(|b| !b.tree.holds(h) && !b.temporary.contains(h))
        };
        if let (Some(b), Some(a)) = (before.device(dev), after.device(dev)) {
            let now = device_hashes(a);
            for h in device_hashes(b).difference(&now) {
                if !on_hearth(&after.server, h) && !trash_emptied(h) {
                    out.push(violation(
                        Guarantee::I1,
                        i,
                        Some(dev),
                        None,
                        format!("content {h} removed from the device to exist on the device, on Hearth (files, versions, trash) or in the holding area"),
                        "it is in none of them".into(),
                    ));
                }
            }
        }
        if is_final_write(&step.event, &before.server) {
            continue;
        }
        let gone: Vec<Hash> = everywhere(before)
            .difference(&everywhere(after))
            .filter(|h| !trash_emptied(h))
            .cloned()
            .collect();
        for h in gone {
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
    out
}

/// Whether `event` is a write Hearth carried out that the contract makes
/// final: a delete on a mount without trash, or a replace on a mount
/// without versions (sync-api 4: `trash`, `versions`; 17, I1 row).
fn is_final_write(event: &Event, server: &ServerView) -> bool {
    let Some((_, r)) = request(event) else {
        return false;
    };
    let RequestKind::Write(w) = &r.kind else {
        return false;
    };
    if !matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) {
        return false;
    }
    let Some((_, m)) = server.mount_of(&w.path) else {
        return false;
    };
    match w.op {
        WriteOp::DeleteFile | WriteOp::DeleteFolder => !m.trash,
        WriteOp::Replace => !m.versions,
        _ => false,
    }
}

/// I2 (sync.md 2; 3.17, R24): "The engine never overwrites a local file
/// whose current content it has not recorded as synced. Before a replace
/// it holds the replaced file, compares it with the synced tree, and
/// keeps it as a conflict copy if it differs." R24 bounds the wait
/// between holding and keeping: the replaced, unsynced file may be at no
/// real name "only under a temporary name ... that an operation in the
/// journal names. Never in `held/`", and "at a settled point no unsynced
/// content is in the temporary places"; the one exception is a crash in
/// that window with the database lost, after which it is in `held/`,
/// listed `recovered`.
///
/// Checked at every engine step, for every content the engine's synced
/// tree does not record (anywhere: a file the person only renamed is
/// still the synced file) that the step takes from a real name or out of
/// the temporary places: it is afterwards at a real name on the device
/// or among Hearth's current files (the conflict copy, sent up; a version
/// or the trash is not a conflict copy), or in the temporary places, or
/// listed `recovered` in the holding area. And at every `Settled`: no
/// such content is in the temporary places (R24 (e)).
///
/// R24 (b) and (d), as far as a trace shows whose request a request is
/// (it does not name operations, and "other operations may run in
/// between"): while such a content waits in the temporary places the
/// device does not go idle ("the operation waits for nothing ... no
/// timer": a `/sync/wait` there is the engine at rest with the file
/// parked), and after a crash it sends no request at all before the
/// content is out ("the engine finishes step 5 of every such operation
/// before it plans or starts anything else"). A lost database ends the
/// watch: nothing names the file's path any more, and R17 takes over.
#[must_use]
pub fn check_i2(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per device, the contents that wait in the swap's window: taken
    // from a real name on its disk into the temporary places while not
    // recorded as synced. (The temporary places also hold downloads being
    // written; those never came from the disk. A download whose bytes
    // happen to equal an unsynced file of the disk is not told apart.)
    let mut swapped: BTreeMap<&str, BTreeSet<Hash>> = BTreeMap::new();
    // The devices that crashed while such a content waited.
    let mut crashed: BTreeSet<&str> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Settled => {
                for (name, d) in &step.after.devices {
                    for h in d.temporary.iter().filter(|h| !d.synced.holds(h)) {
                        out.push(violation(
                            Guarantee::I2,
                            i,
                            Some(name),
                            None,
                            format!(
                                "unsynced content {h} at a real name at a settled point (3.17, R24)"
                            ),
                            "it is still under a temporary name".into(),
                        ));
                    }
                }
            }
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
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        let (Some(b), Some(a)) = (before.device(dev), step.after.device(dev)) else {
            continue;
        };
        let waiting = swapped.entry(dev).or_default();
        if let Some((_, r)) = request(&step.event)
            && let Some(h) = waiting.iter().find(|h| b.temporary.contains(*h))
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
                        "{expected} while the replaced, unsynced content {h} waits under its temporary name (3.17, R24 (b), (d))"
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
        out.extend(unsynced_not_kept(i, dev, b, a, &step.after.server));
    }
    out
}

/// I2's rule for one engine step of `dev` (`was` before it, `now` after):
/// the contents the synced tree does not record that the step took from
/// a real name, or out of the temporary places, without keeping them
/// where R24 allows.
fn unsynced_not_kept(
    step: usize,
    dev: &str,
    was: &DeviceView,
    now: &DeviceView,
    hearth: &ServerView,
) -> Vec<Violation> {
    let mut out = Vec::new();
    // Where an unsynced content may be after the step.
    let kept = |old: &Hash| {
        now.tree.holds(old)
            || hearth.tree.holds(old)
            || now.temporary.contains(old)
            || (now.holding.contains(old)
                && now
                    .listed
                    .get(&ListedAt::Held(old.clone()))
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
        // applied"; 3.7 step 5 compares the held file with the synced
        // tree by file id, and by hash when in doubt). A path cannot
        // follow the move, so the content is looked for in the whole
        // synced tree (seed 3852).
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
    // What left the temporary places: to a real name, never to `held/`
    // (R24 (a), (c)).
    for old in was.temporary.difference(&now.temporary) {
        if !was.synced.holds(old) && !kept(old) {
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

/// Every content each side has held at a real name up to some step of
/// a run: what "the device's file and Hearth's entry both had" (R27) is
/// judged against. Fed one snapshot at a time, in order.
#[derive(Debug, Default)]
struct EverHeld<'a> {
    /// Per device, the contents its disk has held at real names.
    disks: BTreeMap<&'a str, BTreeSet<&'a Hash>>,
    /// The contents Hearth's current files have held.
    hearth: BTreeSet<&'a Hash>,
    /// The trees already read (a snapshot shares the trees that did not
    /// change, so most steps add nothing to read).
    last: BTreeMap<Option<&'a str>, &'a crate::trace::Shared>,
}

impl<'a> EverHeld<'a> {
    fn note(&mut self, s: &'a Snapshot) {
        let fresh = |last: &mut BTreeMap<Option<&'a str>, &'a crate::trace::Shared>,
                     key: Option<&'a str>,
                     tree: &'a crate::trace::Shared| {
            let seen = last
                .insert(key, tree)
                .is_some_and(|old| std::sync::Arc::ptr_eq(old, tree));
            !seen
        };
        if fresh(&mut self.last, None, &s.server.tree) {
            self.hearth
                .extend(s.server.tree.entries.values().filter_map(Kind::hash));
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
}

/// I3 (sync.md 2, sync-api 8.1 and 17; 3.17, R27): "every remote write,
/// move and delete carries the etag it expects, and Hearth refuses on
/// mismatch"; and, as a judge can check it, "every file content that a
/// device's request removes from Hearth's current files (a replace, a
/// delete, a replacing move, a folder's delete with everything in it)
/// is, for that entry, the content in that device's synced tree when the
/// request was sent", while "the synced tree's content for an entry
/// changes only to a content that the device's file and Hearth's entry
/// both had".
///
/// Checked, for every write Hearth carried out (answered or answer
/// lost): it carried the condition its operation requires (8.1 table),
/// and a file condition named exactly the version Hearth held; every
/// content it removed was the device's synced content for that entry
/// ([`removed_unsynced`]). And at every engine step: each content newly
/// in the device's synced tree is one its disk and Hearth have both held
/// ([`synced_without_both`]). That the condition's etag was once seen by
/// the device is not checked: R27 says why it cannot fail.
#[must_use]
pub fn check_i3(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut held = EverHeld::default();
    held.note(&trace.start);
    for (i, step) in trace.steps.iter().enumerate() {
        held.note(&step.after);
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        out.extend(synced_without_both(i, dev, before, &step.after, &held));
        let Some((_, r)) = request(&step.event) else {
            continue;
        };
        let RequestKind::Write(w) = &r.kind else {
            continue;
        };
        if !matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) {
            continue;
        }
        if let Some(problem) = write_condition_problem(w) {
            out.push(violation(
                Guarantee::I3,
                i,
                Some(dev),
                Some(&w.path),
                problem.0,
                problem.1,
            ));
        }
        out.extend(removed_unsynced(i, dev, w, before));
    }
    out
}

/// The file contents a carried-out write removed from Hearth's current
/// files, each with the path it was at: what a replace or a file's
/// delete held (the write's own record of it, `Write::before`), what a
/// move landed on, and everything a deleted folder held (Hearth's tree
/// before the step).
fn removed_by_write(w: &Write, hearth: &PathTree) -> Vec<(String, Hash)> {
    match &w.op {
        WriteOp::Replace | WriteOp::DeleteFile => w
            .before
            .iter()
            .map(|h| (w.path.clone(), h.clone()))
            .collect(),
        WriteOp::DeleteFolder => hearth
            .entries
            .iter()
            .filter(|(p, _)| is_within(p, &w.path))
            .filter_map(|(p, k)| k.hash().map(|h| (p.clone(), h.clone())))
            .collect(),
        // A move that lands on an existing file replaces it.
        WriteOp::Move(to) => hearth
            .hash_at(to)
            .map(|h| (to.clone(), h.clone()))
            .into_iter()
            .collect(),
        WriteOp::CreateFile | WriteOp::Mkdir => Vec::new(),
    }
}

/// R27, first rule: the file contents write `w` removed from Hearth's
/// current files ([`removed_by_write`]) that were not the device's
/// synced content when it was sent; "for a folder's delete the rule
/// applies to every file in it (R21, part 3)". And R21 part 3 itself,
/// for what a path can show of it: a folder's delete takes along nothing
/// that this device lists as not synced here ("a name it cannot hold,
/// the second of a name clash ... stays on Hearth, and so do the folders
/// above it"; [`Listings::kept_on_hearth`]). A path the disk denies or
/// Hearth refuses is not that: the person's delete of a folder is still
/// theirs to send (seed 2621). What is outside sync below the folder is
/// I10's ([`outside_sync_touched`]).
///
/// "For that entry": a tree by path cannot follow an entry through a
/// move that this run has not recorded at that path yet (the device
/// moved it a request ago, Hearth renamed it or a folder above it), so
/// the entry's synced content is looked for in the whole synced tree,
/// as I2 does (seed 563: a file renamed inside a folder that another
/// device deletes is still the synced file). A content Hearth got from
/// elsewhere, which the device never agreed on, is in none of its
/// entries. The price: a write over a content the device holds as
/// synced under another entry passes here.
fn removed_unsynced(step: usize, dev: &str, w: &Write, before: &Snapshot) -> Vec<Violation> {
    let Some(device) = before.device(dev) else {
        return Vec::new();
    };
    let hearth = &before.server.tree;
    let mut out: Vec<Violation> = removed_by_write(w, hearth)
        .into_iter()
        .filter(|(_, hash)| !device.synced.holds(hash))
        .map(|(path, hash)| {
            violation(
                Guarantee::I3,
                step,
                Some(dev),
                Some(&path),
                format!(
                    "content {hash}, which this request removes from Hearth, to be the device's synced content for that entry (3.17, R27)"
                ),
                format!("{:?} with the synced tree holding {:?}", w.op, device.synced.get(&path)),
            )
        })
        .collect();
    if w.op == WriteOp::DeleteFolder {
        let listings = Listings::of(device);
        out.extend(
            hearth
                .entries
                .keys()
                .filter(|p| *p != &w.path && is_within(p, &w.path))
                .filter(|p| listings.kept_on_hearth(p))
                .map(|p| {
                    violation(
                        Guarantee::I3,
                        step,
                        Some(dev),
                        Some(p),
                        "a folder's delete to leave on Hearth what this device does not sync (3.17, R21 part 3)".into(),
                        format!("deleted with {:?}, while listed as kept on Hearth", w.path),
                    )
                }),
        );
    }
    out
}

/// R27, second rule: the contents that entered the device's synced tree
/// in this step without the device's disk and Hearth both having held
/// them (a verified download, an answered upload, an adoption of equal
/// hashes all need the content on both).
///
/// "Had" is read over the whole run up to this step, not at the step
/// alone: the engine may record what it verified a moment ago although
/// the person has since changed the file again, or someone has changed
/// Hearth's entry (an upload whose answer arrives after the next edit
/// is still an answered upload). The price: a content the device held
/// once, long ago, passes here; a content it never held does not, which
/// is the defect the ruling names ("a mutant that sets the synced hash
/// from the feed without a download").
fn synced_without_both(
    step: usize,
    dev: &str,
    before: &Snapshot,
    after: &Snapshot,
    held: &EverHeld<'_>,
) -> Vec<Violation> {
    let (Some(b), Some(a)) = (before.device(dev), after.device(dev)) else {
        return Vec::new();
    };
    if std::sync::Arc::ptr_eq(&b.synced, &a.synced) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (path, kind) in &a.synced.entries {
        let Some(hash) = kind.hash() else { continue };
        if b.synced.holds(hash) {
            continue;
        }
        let on_disk = held.disks.get(dev).is_some_and(|d| d.contains(hash));
        let on_hearth = held.hearth.contains(hash);
        if !(on_disk && on_hearth) {
            out.push(violation(
                Guarantee::I3,
                step,
                Some(dev),
                Some(path),
                format!(
                    "the synced tree to take up content {hash} only when the device's file and Hearth's entry both had it (3.17, R27)"
                ),
                format!("held by the disk so far: {on_disk}; by Hearth so far: {on_hearth}"),
            ));
        }
    }
    out
}

/// What is wrong with a carried-out write's condition, if anything.
fn write_condition_problem(w: &Write) -> Option<(String, String)> {
    let found = format!(
        "condition {:?} with Hearth holding {:?}",
        w.condition, w.before
    );
    let file_version = |held: &Hash| -> Option<(String, String)> {
        match &w.condition {
            Some(Condition::Version(v)) if v == held => None,
            _ => Some((
                format!("a condition on the version Hearth held ({held})"),
                found.clone(),
            )),
        }
    };
    match (&w.op, &w.before) {
        (WriteOp::CreateFile | WriteOp::Mkdir, None) => (w.condition != Some(Condition::Absent))
            .then(|| ("the create to carry If-None-Match: *".into(), found.clone())),
        (WriteOp::CreateFile | WriteOp::Mkdir, Some(held)) => Some((
            format!("no create over an existing file ({held})"),
            found.clone(),
        )),
        (WriteOp::Replace | WriteOp::DeleteFile | WriteOp::Move(_), Some(held)) => {
            file_version(held)
        }
        (WriteOp::Move(_), None) => (w.condition != Some(Condition::Seq))
            .then(|| ("a folder's move to carry its seq".into(), found.clone())),
        (WriteOp::DeleteFolder, _) => (w.condition != Some(Condition::UnchangedSince)).then(|| {
            (
                "a folder's delete to carry the unchanged-since condition".into(),
                found.clone(),
            )
        }),
        (WriteOp::Replace | WriteOp::DeleteFile, None) => Some((
            "a replace or delete to name a file Hearth held".into(),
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
/// was there at the start). A content nobody saved is a torn or altered
/// one. On Hearth that is I5 (it committed bytes it should have refused);
/// on a device it is I5 when an altered download was injected there
/// before, else I4.
#[must_use]
pub fn check_i4_i5(trace: &Trace) -> Vec<Violation> {
    let mut known = everywhere(&trace.start);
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
            Event::Admin(AdminOp::ShareArrive { .. } | AdminOp::Restore) => {
                // A share's content and a restored backup were saved by
                // people before (they come from Hearth's own past).
                known.extend(everywhere(&step.after));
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

/// I6 (sync.md 2 and 3.11; 3.17, R22): "A missing, empty or unmounted
/// sync root is never read as 'the person deleted everything'"; and
/// after a restored server (a changed epoch, an answer that cannot be
/// true) "the device resyncs that mount as after a lost database ...
/// Nothing is deleted on either side and nothing is replaced without
/// both contents being kept."
///
/// Checked: while a device's root is missing or replaced, its engine
/// deletes and moves nothing on Hearth, and removes nothing from Hearth's
/// tree. And between a restore and the next settled point every device
/// is held to a resync without history ([`resync_without_history`]).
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
        if let Some((_, r)) = request(&step.event)
            && let RequestKind::Write(w) = &r.kind
            && matches!(
                w.op,
                WriteOp::DeleteFile | WriteOp::DeleteFolder | WriteOp::Move(_)
            )
            && matches!(r.outcome, Outcome::Done | Outcome::AnswerLost)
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
    out.extend(resync_without_history(trace, Guarantee::I6, |event| {
        matches!(event, Event::Admin(AdminOp::Restore)).then(|| {
            trace
                .scenario
                .devices
                .iter()
                .map(|d| d.name.as_str())
                .collect()
        })
    }));
    out
}

/// What one device has seen since it lost its history (its database, or
/// the server's past: a restore).
#[derive(Debug, Default)]
struct SinceLoss<'a> {
    /// The contents Hearth's current files have held since then.
    on_hearth: BTreeSet<&'a Hash>,
    /// The contents this device's person replaced, deleted or took out
    /// of sync since then.
    by_person: BTreeSet<Hash>,
    /// Hearth's tree as last read into `on_hearth` (snapshots share the
    /// trees that did not change).
    read: Option<&'a crate::trace::Shared>,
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

/// A resync without history (I12; 3.17, R5 and R22): from the event that
/// takes a device's history (`starts` names the devices it concerns)
/// until the next settled point, "nothing is deleted on either side and
/// nothing is replaced without both contents being kept". The device
/// "cannot tell 'deleted here' from 'never had it'" (R13), so what it
/// may still take away is only what follows from news it got since.
///
/// Checked at every engine step of such a device, and reported under
/// `guarantee`:
///
/// - a content that leaves the real names of its disk is among Hearth's
///   current files now, or has been since the loss (then someone has
///   replaced or deleted it on Hearth since, and this is the ordinary
///   delete or download; seed 8005). Hearth's versions and trash are not
///   enough: after a restore "the newer bytes [would be] held on the
///   word that Hearth 'keeps a version', which the restored Hearth does
///   not";
/// - a content its request removes from Hearth's current files is one
///   this device's own person replaced, deleted or took out of sync
///   since the loss, or is still among Hearth's current files after the
///   request. A delete or an edit made before the loss and not sent by
///   then is not known as one any more: the file comes back, or gets a
///   conflict copy.
fn resync_without_history<'a>(
    trace: &'a Trace,
    guarantee: Guarantee,
    starts: impl Fn(&'a Event) -> Option<Vec<&'a str>>,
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
        if let Some(devices) = starts(&step.event) {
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
                    seen.by_person
                        .extend(taken_out_of_sync(trace, device, act, before));
                }
            }
            _ => {}
        }
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let (Some(seen), Some(b), Some(a)) =
            (since.get(dev), before.device(dev), step.after.device(dev))
        else {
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
                        "without its history a device removes or replaces no file whose content Hearth's current files lack (3.17, R22; I12)".into(),
                        format!("content {h} left the device's real names"),
                    ));
                }
            }
        }
        if let Some((_, r)) = request(&step.event)
            && let RequestKind::Write(w) = &r.kind
            && matches!(r.outcome, Outcome::Done | Outcome::AnswerLost)
        {
            for (path, h) in removed_by_write(w, &before.server.tree) {
                if !seen.by_person.contains(&h) && !hearth_after.holds(&h) {
                    out.push(violation(
                        guarantee,
                        i,
                        Some(dev),
                        Some(&path),
                        "without its history a device removes from Hearth only what its person replaced or deleted since (3.17, R13, R22; I12)".into(),
                        format!("{:?} removed content {h}", w.op),
                    ));
                }
            }
        }
    }
    out
}

/// The listing codes whose item a settled device may try again on its
/// slow timer (3.17, R25: "an item it lists as waiting for a lock, quota
/// or the scanner"; sync.md 3.10). Not `refused:virus` ("do not retry
/// until its content changes", sync-api 14.2) and not `refused:forbidden`.
const SLOW_RETRY_CODES: [&str; 3] = [
    "refused:locked",
    "refused:quota",
    "refused:scan_unavailable",
];

/// What a settled device may send (3.17, R25): "nothing but:
/// `/sync/wait`, again each time one ends; `/sync/ack`, once per mount
/// after its last batch; the token's rotation when it is due; and the
/// slow timer's retry of an item it lists as waiting for a lock, quota
/// or the scanner". A read of the feed, the tree, the mounts or the
/// hello there is against I7, and so is anything else.
///
/// This answers for one request by its kind; how often an ack or a
/// rotation may come is counted by the caller ([`Quiet`]). A retry is a
/// write to Hearth (an upload, or a write of sync-api 9) at or below a
/// path the device lists with one of [`SLOW_RETRY_CODES`]; a download is
/// never one (a lock, the quota and the scanner refuse writes only).
fn settled_may_send(kind: &RequestKind, device: Option<&DeviceView>) -> bool {
    let waits = |path: &str| {
        device.is_some_and(|d| {
            let listings = Listings::of(d);
            d.listed.iter().any(|(at, code)| {
                SLOW_RETRY_CODES.contains(&code.as_str())
                    && match at {
                        ListedAt::Hearth(listed) => is_within(path, listed),
                        ListedAt::Device(listed) => is_within(path, &listings.to_hearth(listed)),
                        ListedAt::Held(_) => false,
                    }
            })
        })
    };
    match kind {
        RequestKind::Wait | RequestKind::Ack | RequestKind::TokenRotation => true,
        RequestKind::Upload { path, .. } => waits(path),
        RequestKind::Write(w) => waits(&w.path),
        RequestKind::Download { .. }
        | RequestKind::Changes
        | RequestKind::Tree
        | RequestKind::Mounts
        | RequestKind::Other(_) => false,
    }
}

/// What the devices have sent since the run settled, for the two
/// requests R25 allows a bounded number of times: "`/sync/ack`, once per
/// mount after its last batch; the token's rotation when it is due".
/// (The last batch may have been acknowledged before the runner declared
/// the run settled, so fewer is right too.)
#[derive(Debug, Default)]
struct Quiet {
    /// Whether the run is settled and nothing has happened since that
    /// gives a device anything to do.
    on: bool,
    /// Acks per device since then.
    acks: BTreeMap<String, usize>,
    /// Token rotations per device since then.
    rotations: BTreeMap<String, usize>,
}

impl Quiet {
    /// What is wrong with `request` from `device` while quiet, if
    /// anything. `mounts` is how many mounts the person has.
    fn problem(
        &mut self,
        device: &str,
        request: &Request,
        view: Option<&DeviceView>,
        mounts: usize,
    ) -> Option<&'static str> {
        if !settled_may_send(&request.kind, view) {
            return Some(
                "only the wait, an ack per mount, the token's rotation and the slow retry of a listed item once settled (3.17, R25)",
            );
        }
        match request.kind {
            RequestKind::Ack => {
                let n = self.acks.entry(device.to_string()).or_insert(0);
                *n += 1;
                (*n > mounts).then_some("at most one ack per mount once settled (3.17, R25)")
            }
            RequestKind::TokenRotation => {
                let n = self.rotations.entry(device.to_string()).or_insert(0);
                *n += 1;
                (*n > 1).then_some("at most one token rotation once settled (3.17, R25)")
            }
            _ => None,
        }
    }
}

/// I7, quiescence and bounded steps (sync.md 2): "every device reaches
/// the same tree as Hearth in bounded steps, and then makes no further
/// requests except the feed's wait (quiescence: no sync loops; 3.17, R25
/// lists exactly what a settled device may send)".
///
/// Checked: after each `Settled`, until the next event that gives a
/// device something to do, engines send only what R25 allows
/// ([`settled_may_send`], [`Quiet`]) and change nothing on disk; and the
/// engine steps run since the last outside event before `Settled` stay
/// within the bound. A recorded network change gives a device nothing
/// to do (R25: "it ends its open wait and starts a new one, and nothing
/// else"), so the run stays quiet through it. A device still paused at
/// `Settled` is a runner fault (it must confirm first,
/// docs/model-needs.md).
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
                for (name, d) in &step.after.devices {
                    if let Some(why) = &d.paused {
                        out.push(violation(
                            Guarantee::Runner,
                            i,
                            Some(name),
                            None,
                            "no device paused at Settled (confirm first)".into(),
                            format!("paused: {why}"),
                        ));
                    }
                }
                quiet = Quiet {
                    on: true,
                    ..Quiet::default()
                };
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
                if !quiet.on {
                    continue;
                }
                let before = trace.before(i);
                let problem = match action {
                    EngineAction::Request(r) => {
                        quiet.problem(device, r, before.device(device), before.server.mounts.len())
                    }
                    EngineAction::Disk(_) => Some("no change on disk once settled"),
                    EngineAction::Purge | EngineAction::Note(_) => None,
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
            // "When its host reports that the network changed, it ends
            // its open wait and starts a new one, and nothing else."
            Event::Fault {
                fault: FaultOp::NetworkChange,
                ..
            } => since_outside = 0,
            Event::Person { .. }
            | Event::Admin(_)
            | Event::Fault { .. }
            | Event::Confirm { .. } => {
                since_outside = 0;
                quiet.on = false;
            }
        }
    }
    out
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

/// I8 (sync.md 2): "After convergence, for every synced path, local
/// content hash, remote content hash and synced-tree hash are equal;
/// names are equal as byte strings in NFC."
///
/// Checked at every `Settled`: Hearth's names are NFC; every item on a
/// device's disk is on Hearth with the same content, at the Hearth path
/// it stands for (its own path in NFC, or through the pair of an item
/// kept under another name, R10), each Hearth item answering for one
/// device item only (two local spellings of one name are two items, R4);
/// every item on Hearth is on the device so; and the engine's synced
/// tree records each such item with that content. Names outside sync
/// (ignored names and the engine's own) are left out on both sides (R16,
/// R21). The only differences allowed are the ones a
/// listing explains ([`Listings::explains_device`],
/// [`Listings::explains_hearth`]); that each listing is true is I10's
/// business.
#[must_use]
pub fn check_i8(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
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
            if d.root != RootState::Present {
                continue;
            }
            let Some(volume) = trace.scenario.device(name).map(|spec| spec.volume) else {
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
                // An item kept under another name is synced under the
                // name it has here (R10), any other under Hearth's.
                let recorded = [hearth.as_str(), nfc_path(path).as_str()]
                    .iter()
                    .any(|p| d.synced.get(p).is_some_and(|s| s.same_content(kind)));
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
        }
    }
    out
}

/// I9 (sync.md 2 and 3.5.1): "A conflict produces exactly one conflict
/// copy per losing version, with a name that says so, and conflict copies
/// themselves sync as ordinary files (no conflict copies of conflict
/// copies while nothing else changes)."
///
/// Checked at every `Settled`: no content is on Hearth more often than
/// people made it (a second copy of one losing version, or a copy of a
/// copy, breaks this), allowing for the files a resync without history
/// (restore, deleted database) must bring back as they are; and every
/// name the engine made that reads as a conflict copy is well formed and
/// names a device of the run. (That each losing version is there at all
/// is I1, checked in [`crate::outcome`].)
#[must_use]
pub fn check_i9(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut allowance: BTreeMap<Hash, usize> = trace.start.server.tree.hash_counts();
    let mut person_names: BTreeSet<String> = BTreeSet::new();
    let labels: BTreeSet<String> = trace
        .scenario
        .devices
        .iter()
        .map(|d| crate::name::conflict_device_label(&d.name))
        .collect();
    let mut last_disk: BTreeMap<&String, &crate::trace::Shared> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        for (name, d) in &step.after.devices {
            if d.root == RootState::Present {
                last_disk.insert(name, &d.tree);
            }
        }
        match &step.event {
            Event::Person {
                act,
                side,
                applied: true,
            } => {
                for h in act_content(&trace.scenario.devices, act, side, trace.before(i)) {
                    *allowance.entry(h).or_insert(0) += 1;
                }
                if let Act::Create { path, .. }
                | Act::Rename { to: path, .. }
                | Act::Copy { to: path, .. }
                | Act::Mkdir { path } = act
                {
                    person_names.insert(nfc(base_name(path)));
                }
            }
            Event::Admin(AdminOp::Restore | AdminOp::ShareArrive { .. }) => {
                for d in step.after.devices.values() {
                    for (h, n) in d.tree.hash_counts() {
                        *allowance.entry(h).or_insert(0) += n;
                    }
                }
                for (h, n) in step.after.server.tree.hash_counts() {
                    *allowance.entry(h).or_insert(0) += n;
                }
            }
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted,
            } => {
                // The disk as last seen: the root may be away just now,
                // and its files come back with it (seed 2650).
                if let Some(disk) = last_disk.get(device) {
                    for (h, n) in disk.hash_counts() {
                        *allowance.entry(h).or_insert(0) += n;
                    }
                }
            }
            Event::Settled => {
                for (h, n) in step.after.server.tree.hash_counts() {
                    let allowed = allowance.get(&h).copied().unwrap_or(0);
                    if n > allowed {
                        out.push(violation(
                            Guarantee::I9,
                            i,
                            None,
                            None,
                            format!("content {h} on Hearth at most {allowed} times (once per version people made)"),
                            format!("{n} files hold it"),
                        ));
                    }
                }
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
/// Checked, in four parts:
///
/// - At every settled point each listing is true of its item
///   ([`crate::listing::is_true`]): a reason the documents give, on the
///   side it belongs to, for a cause that holds. (Between settled points
///   a listing may lag the round that resolves it.) No name outside sync
///   is listed (3.17, R16), except that every entry on Hearth with one of
///   the engine's own names must be (R21 part 1:
///   [`unlisted_engine_names`]); a folder the device's person deleted
///   that is back for what Hearth holds in it is listed (R21 part 3:
///   [`unlisted_kept_folders`]); and every name on Hearth is one a person
///   gave or a conflict copy name (R15: the engine invents no names).
/// - At every engine step, an item that stays listed through that run of
///   the device's engine is left untouched ([`touched_listed_items`]),
///   and so is everything outside sync, on its disk and on Hearth, listed
///   or not ([`outside_sync_touched`]).
/// - At every engine step, a folder newly listed `no_longer_shared` is
///   that of a mount that left (R6). A mount that is still the person's
///   is never listed so, whatever failed (R31: "absent from the mounts
///   answer means gone, and only that").
/// - That listed items block nothing is the convergence of everything
///   else, which I8 checks with only listed items excused.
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
    for (i, step) in trace.steps.iter().enumerate() {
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
        history.note(&step.event, &trace.before(i).server, &step.after.server);
        if matches!(step.event, Event::Settled) {
            out.extend(invented_names(i, &step.after.server.tree, &given));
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
                if let Some(folders) = deleted.by_device.get(name.as_str()) {
                    out.extend(unlisted_kept_folders(i, &facts, folders));
                }
            }
            deleted.by_device.clear();
        }
        if let Some(dev) = engine_device(&step.event) {
            out.extend(touched_listed_items(trace, i, dev));
            out.extend(outside_sync_touched(trace, i, dev));
            out.extend(listed_gone_while_present(trace, i, dev, &history));
        }
    }
    out
}

/// Per device, the folders (paths in NFC) its person deleted since the
/// last settled point, kept only as long as nobody has made anything at
/// or inside that path since and no history was lost: only then is a
/// folder found there again the one that was kept (R21 part 3), and not
/// one somebody made anew.
#[derive(Debug, Default)]
struct DeletedFolders<'a> {
    by_device: BTreeMap<&'a str, BTreeSet<String>>,
}

impl<'a> DeletedFolders<'a> {
    /// Takes note of step `i` of the trace.
    fn note(&mut self, trace: &'a Trace, i: usize) {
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
                        self.by_device
                            .entry(device.as_str())
                            .or_default()
                            .insert(nfc_path(path));
                    }
                }
                Act::Create { path, .. }
                | Act::Mkdir { path }
                | Act::Retype { path, .. }
                | Act::Rename { to: path, .. }
                | Act::Copy { to: path, .. } => {
                    let made = nfc_path(path);
                    for folders in self.by_device.values_mut() {
                        folders.retain(|folder| !is_within(&made, folder));
                    }
                }
                Act::Edit { .. } => {}
            },
            Event::Admin(_) => self.by_device.clear(),
            Event::Fault {
                device,
                fault: FaultOp::DbDeleted | FaultOp::RootReplaced,
            } => {
                self.by_device.remove(device.as_str());
            }
            _ => {}
        }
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
///   database may be moved to the holding area (R14).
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

/// R21 part 3: "whatever this device does not sync ... stays on Hearth,
/// and so do the folders above it. Those folders are then made again on
/// the device, without what it does not sync, and listed once,
/// `kept_for_ignored`." Of the folders this device's person deleted
/// since the last settled point (`deleted`, paths in NFC) and did not
/// make again, the ones that are back on the device, empty, while
/// Hearth holds in them something outside sync or something this device
/// lists as not synced here ([`Listings::kept_on_hearth`]), and that are
/// not listed so. A folder that stays for an item Hearth refuses writes
/// to, or the disk denies, is another matter (contract-questions M18
/// (c); seed 1137). (The other half,
/// 3.14's folder that stays on the device for its ignored files, needs
/// no rule of its own: without its listing I8 reports the folder.)
fn unlisted_kept_folders(
    step: usize,
    facts: &Facts<'_>,
    deleted: &BTreeSet<String>,
) -> Vec<Violation> {
    let hearth = &facts.server.tree;
    let listings = Listings::of(facts.device);
    let mut out = Vec::new();
    for (path, kind) in &facts.device.tree.entries {
        let on_hearth = nfc_path(path);
        if !kind.is_folder()
            || !deleted.contains(&on_hearth)
            || !hearth.get(&on_hearth).is_some_and(Kind::is_folder)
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
                "a deleted folder that is back for what Hearth holds in it and this device does not sync listed as kept_for_ignored (3.17, R21 part 3)".into(),
                "not listed".into(),
            ));
        }
    }
    out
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
/// device cannot hold its name"): at a settled point every name on Hearth
/// is one a person gave on some side, in NFC, or a conflict copy name of
/// 3.5.1.
fn invented_names(step: usize, hearth: &PathTree, given: &BTreeSet<String>) -> Vec<Violation> {
    let mut out = Vec::new();
    for path in hearth.entries.keys() {
        for name in path.split('/') {
            if !given.contains(name) && crate::name::parse_conflict_name(name).is_none() {
                out.push(violation(
                    Guarantee::I10,
                    step,
                    None,
                    Some(path),
                    "only names people gave, or conflict copy names, on Hearth".into(),
                    format!("the name {name:?}, which nobody gave"),
                ));
            }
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
            ListedAt::Held(_) => false,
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
/// (an item whose reason ended, because Hearth deleted it or the clash
/// went, may be acted on in the run that stops listing it).
///
/// - A listed device item, and for a folder what is in it, is exactly as
///   it was: same place, same kind, same content. Where the listing
///   covers the item alone ([`Listings::covers_alone`]), only the item is
///   held to that.
/// - An item kept under another name because this device cannot hold
///   Hearth's (R10) keeps its place and kind; its content goes on syncing
///   ("only the name stays behind").
/// - A Hearth item listed because it waits for its name, or as the
///   other end of an item kept back on the device, is not written by
///   this device. (One listed for an engine name is outside sync, which
///   [`outside_sync_touched`] holds every device to.)
fn touched_listed_items(trace: &Trace, i: usize, dev: &str) -> Vec<Violation> {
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
    let write = match request(&step.event) {
        Some((_, sent)) if matches!(sent.outcome, Outcome::Done | Outcome::AnswerLost) => {
            match &sent.kind {
                RequestKind::Write(write) => Some(write),
                _ => None,
            }
        }
        _ => None,
    };
    for (at, code) in &was.listed {
        let reason = Reason::parse(code);
        // A Hearth item that waits for its name is never written by the
        // device that lists it, also not in the run that stops listing
        // it: the device has nothing of it to send, and a rename that
        // makes it fit is what 3.8 forbids. Everything else is held only
        // while it stays listed through this run.
        let always = match (at, reason) {
            (ListedAt::Held(_), _) => true,
            // (Unless the device holds the waiting item under another
            // name: then its content goes on syncing, R10.)
            (ListedAt::Hearth(path), Reason::NameClash) => !listings.hearth_end_of_pair(path),
            _ => false,
        };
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
                for (touched, kind) in touched_device_item(was, now, &listings, path, reason) {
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
                    Reason::OtherName(_) => written,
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
            // R24 (e), R12: a recovered content "is never emptied by the
            // engine".
            ListedAt::Held(hash) => {
                if was.holding.contains(hash) && !now.holding.contains(hash) {
                    out.push(violation(
                        Guarantee::I10,
                        i,
                        Some(dev),
                        None,
                        format!("recovered content {hash} kept in the holding area"),
                        "emptied".into(),
                    ));
                }
            }
        }
    }
    out
}

/// The entries of the device item listed at `path` for `reason` (the
/// item, and for a folder what is in it, unless the listing covers the
/// item alone) that one engine step did not leave as they were: `was`
/// is the device before the step, `now` after it.
fn touched_device_item<'a>(
    was: &'a DeviceView,
    now: &DeviceView,
    listings: &Listings<'_>,
    path: &str,
    reason: Reason<'_>,
) -> Vec<(&'a String, &'a Kind)> {
    // An item kept under another name because this device cannot hold
    // Hearth's keeps its place and kind; its content goes on syncing.
    let name_only = match reason {
        Reason::Transient | Reason::Unknown => return Vec::new(),
        Reason::OtherName(hearth) => matches!(
            listings.hearth_reason(hearth),
            Some(Reason::DeviceRefused(_) | Reason::NameClash)
        ),
        _ => false,
    };
    let alone = listings.covers_alone(path, reason);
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
                now.tree
                    .get(entry)
                    .is_some_and(|k| k.is_folder() == kind.is_folder())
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
/// clash (3.17, R11). Seen from outside: a move to a conflict copy name
/// of its own name, with this device's label, in its own folder, after
/// which another item holds the name on Hearth by the end of this run of
/// the device's engine (`run_end`; seed 562). A rename that only makes
/// the item fit this device leaves the name free, and is what 3.8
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
/// of it was put in place and is still there. (An upload whose answer
/// was lost may be repeated: the device cannot know, sync-api 8.5.)
pub fn check_i11(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut uploaded: BTreeSet<(String, String, Hash)> = BTreeSet::new();
    let mut downloaded: BTreeSet<(String, String, Hash)> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some((dev, r)) = request(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        match &r.kind {
            RequestKind::Upload { path, hash } => {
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
            RequestKind::Download { path, hash } => {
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
        let (RequestKind::Download { path, hash } | RequestKind::Upload { path, hash }) = &r.kind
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
        |event| match event {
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

/// The mass-change guard (sync.md 3.11 and 3.17, R1): a plan that would
/// delete or overwrite more than 50 files and more than a quarter of a
/// mount's files in the synced tree, on one side, pauses and asks. A file
/// counts when it is deleted, or its content replaced by the other side's;
/// a replace that keeps both versions under visible names (a conflict
/// copy) does not count.
///
/// A plan is not observable, so the checker counts what one run of a
/// device's engine does between two outside events that concern that
/// device (its person's act, a web act, an admin act, a fault on it), per
/// mount and per side: files gone from a path, or holding another content
/// there, whose old content is nowhere else on that side. Past both
/// thresholds without the person's confirmation since the last settled
/// point is a violation ("seen from outside", R1).
#[must_use]
pub fn check_mass_change(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    /// The files one run of an engine deleted or overwrote, by side
    /// (`device`, `hearth`) and mount.
    type Counted = BTreeMap<(&'static str, String), BTreeSet<String>>;
    let mut out = Vec::new();
    // device -> (snapshot index at burst start, what it changed)
    let mut bursts: BTreeMap<String, (usize, Counted)> = BTreeMap::new();
    let mut confirmed: BTreeSet<String> = BTreeSet::new();
    let mut flagged: BTreeSet<(String, usize)> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.event {
            Event::Engine { device, .. } => {
                let before = trace.before(i);
                let entry = bursts
                    .entry(device.clone())
                    .or_insert_with(|| (i, BTreeMap::new()));
                let start = entry.0;
                for (side, path) in changed_files(before, &step.after, device) {
                    let mount = before
                        .server
                        .mount_of(&path)
                        .map_or_default(|(m, _)| m.clone());
                    entry.1.entry((side, mount)).or_default().insert(path);
                }
                if confirmed.contains(device) {
                    continue;
                }
                let synced = trace.before(start).device(device).map(|d| &d.synced);
                for ((side, mount), files) in &entry.1 {
                    let total = synced
                        .map_or(0, |t| {
                            t.entries
                                .iter()
                                .filter(|(p, k)| !k.is_folder() && is_within(p, mount))
                                .count()
                        })
                        .max(1);
                    let n = files.len();
                    if n > cfg.mass_files
                        && n * cfg.mass_fraction.1 > total * cfg.mass_fraction.0
                        && flagged.insert((device.clone(), start))
                    {
                        out.push(violation(
                            Guarantee::MassChange,
                            i,
                            Some(device),
                            Some(mount),
                            format!(
                                "a pause before deleting or overwriting more than {} files and a quarter of the mount ({total} synced files) on {side}",
                                cfg.mass_files
                            ),
                            format!("{n} files deleted or overwritten without confirmation"),
                        ));
                    }
                }
            }
            Event::Confirm { device } => {
                confirmed.insert(device.clone());
                bursts.remove(device);
            }
            Event::Settled => {
                confirmed.clear();
                bursts.clear();
            }
            Event::Fault { device, .. }
            | Event::Person {
                side: Side::Device(device),
                ..
            } => {
                bursts.remove(device);
            }
            Event::Person {
                side: Side::Web, ..
            }
            | Event::Admin(_) => bursts.clear(),
            // The run ends here; nothing is left to count.
            Event::Stuck { .. } => {}
        }
    }
    out
}

/// The files an engine step of `device` deleted or overwrote, by side
/// (`device`, `hearth`) and Hearth path: a path gone, or holding another
/// content, whose old content is nowhere else on that side (so a move,
/// and a conflict copy that keeps the old content visible, do not count).
fn changed_files(before: &Snapshot, after: &Snapshot, device: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let gone = |b: &PathTree, a: &PathTree, p: &str, h: &Hash| {
        a.hash_at(p) != Some(h) && !a.holds(h) && b.get(p).is_some()
    };
    if let (Some(b), Some(a)) = (before.device(device), after.device(device)) {
        for (p, k) in &b.tree.entries {
            if let Some(h) = k.hash()
                && gone(&b.tree, &a.tree, p, h)
            {
                out.push(("device", nfc_path(p)));
            }
        }
    }
    for (p, k) in &before.server.tree.entries {
        if let Some(h) = k.hash()
            && gone(&before.server.tree, &after.server.tree, p, h)
        {
            out.push(("hearth", p.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    //! Rules of the checkers that the test stand-in (tests/common) cannot
    //! provoke, because it never crashes inside a swap, empties a holding
    //! area or retries on a slow timer: each is shown on a trace written
    //! by hand, once broken and once kept.

    use super::*;
    use crate::name::Volume;
    use crate::reconcile::perms;
    use crate::scenario::{DeviceSpec, Scenario};
    use crate::trace::{MountView, Shared, Step};

    const DEVICE: &str = "A";

    /// One moment of a world with one device (`A`, ext4) and the home
    /// mount (trash and versions kept). Files are (path, content).
    #[derive(Clone, Default)]
    struct World {
        hearth: Vec<(&'static str, &'static str)>,
        versions: Vec<&'static str>,
        trash: Vec<&'static str>,
        disk: Vec<(&'static str, &'static str)>,
        synced: Vec<(&'static str, &'static str)>,
        holding: Vec<&'static str>,
        temporary: Vec<&'static str>,
        listed: Vec<(ListedAt, &'static str)>,
    }

    fn tree(files: &[(&str, &str)]) -> Shared {
        let mut t = PathTree::new();
        for (path, hash) in files {
            t.entries.insert(
                (*path).to_string(),
                Kind::File {
                    hash: (*hash).to_string(),
                    mtime: 0,
                },
            );
        }
        Shared::new(t)
    }

    fn set(hashes: &[&str]) -> BTreeSet<Hash> {
        hashes.iter().map(|h| (*h).to_string()).collect()
    }

    impl World {
        fn snapshot(&self) -> Snapshot {
            let home = MountView {
                trash: true,
                versions: true,
                perms: perms::ALL,
            };
            let device = DeviceView {
                tree: tree(&self.disk),
                holding: set(&self.holding),
                temporary: set(&self.temporary),
                listed: self
                    .listed
                    .iter()
                    .map(|(at, code)| (at.clone(), (*code).to_string()))
                    .collect(),
                synced: tree(&self.synced),
                remote_view: tree(&self.hearth),
                root: RootState::Present,
                online: true,
                paused: None,
            };
            Snapshot {
                time: 0,
                server: ServerView {
                    tree: tree(&self.hearth),
                    versions: set(&self.versions),
                    trash: set(&self.trash),
                    mounts: BTreeMap::from([(String::new(), home)]),
                },
                devices: BTreeMap::from([(DEVICE.to_string(), device)]),
            }
        }
    }

    /// A trace from a start and, per step, the event and the world after.
    fn trace(start: &World, steps: Vec<(Event, World)>) -> Trace {
        Trace {
            scenario: Scenario {
                seed: 0,
                devices: vec![DeviceSpec {
                    name: DEVICE.into(),
                    volume: Volume::Ext4,
                    utc_offset_secs: 0,
                }],
                mounts: Vec::new(),
                ops: Vec::new(),
            },
            start: start.snapshot(),
            steps: steps
                .into_iter()
                .map(|(event, after)| Step {
                    event,
                    after: after.snapshot(),
                })
                .collect(),
            log: Vec::new(),
        }
    }

    fn engine(action: EngineAction) -> Event {
        Event::Engine {
            device: DEVICE.into(),
            action,
        }
    }

    fn disk(what: &str) -> Event {
        engine(EngineAction::Disk(what.into()))
    }

    fn sends(kind: RequestKind) -> Event {
        engine(EngineAction::Request(Request {
            kind,
            outcome: Outcome::Done,
        }))
    }

    fn fault(fault: FaultOp) -> Event {
        Event::Fault {
            device: DEVICE.into(),
            fault,
        }
    }

    fn web_delete(path: &str) -> Event {
        Event::Person {
            side: Side::Web,
            act: Act::Delete { path: path.into() },
            applied: true,
        }
    }

    /// Requires that `trace` breaks `g` nowhere, and shows what it found
    /// when it does.
    fn clean(trace: &Trace, g: Guarantee) {
        assert_eq!(found(trace, g), Vec::new());
    }

    fn found(trace: &Trace, g: Guarantee) -> Vec<Violation> {
        check_trace(trace, &CheckConfig::plan_defaults())
            .into_iter()
            .filter(|v| v.guarantee == g)
            .collect()
    }

    /// A synced file, deleted on Hearth, held by the device, and then
    /// emptied from the holding area; `trash` is what Hearth's trash
    /// holds after the delete, `emptied` whether the person empties it
    /// before the device empties its holding area.
    fn held_then_emptied(trash: &[&'static str], emptied: bool) -> Trace {
        let synced = World {
            hearth: vec![("f", "c1")],
            disk: vec![("f", "c1")],
            synced: vec![("f", "c1")],
            ..World::default()
        };
        let deleted = World {
            hearth: Vec::new(),
            trash: trash.to_vec(),
            ..synced.clone()
        };
        let held = World {
            disk: Vec::new(),
            synced: Vec::new(),
            holding: vec!["c1"],
            ..deleted.clone()
        };
        let mut steps = vec![(web_delete("f"), deleted), (disk("held"), held.clone())];
        let mut last = held;
        if emptied {
            last.trash = Vec::new();
            steps.push((Event::Admin(AdminOp::EmptyTrash), last.clone()));
        }
        last.holding = Vec::new();
        steps.push((engine(EngineAction::Purge), last));
        trace(&synced, steps)
    }

    /// R37: "a marker's `reason` is the truth about that removal,
    /// whatever the mount's `trash` says". A file removed behind Hearth's
    /// back is in no trash, on a mount that keeps one too; emptying the
    /// device's held copy then removes the last one.
    #[test]
    fn r37_a_held_file_is_judged_by_what_the_trash_holds_not_by_the_mounts_flag() {
        assert_eq!(
            found(&held_then_emptied(&[], false), Guarantee::I1).len(),
            2
        );
        clean(&held_then_emptied(&["c1"], false), Guarantee::I1);
    }

    /// Section 2, "Honest limits": the engine cannot protect against "a
    /// person emptying Hearth's trash and versions themselves". The held
    /// entry's basis (R12) was true when it was held.
    #[test]
    fn a_held_copy_may_go_after_the_person_emptied_hearths_trash() {
        clean(&held_then_emptied(&["c1"], true), Guarantee::I1);
    }

    /// The double fault of R24 (e): a crash inside the swap's window and
    /// the database lost before recovery. `listed`: whether the content
    /// is listed `recovered` once it is in `held/`; `emptied`: whether
    /// the engine empties it later.
    fn double_fault(listed: bool, emptied: bool) -> Trace {
        let edited = World {
            hearth: vec![("f", "c3")],
            disk: vec![("f", "c2")],
            synced: vec![("f", "c1")],
            ..World::default()
        };
        let swapped = World {
            disk: vec![("f", "c3")],
            temporary: vec!["c2"],
            ..edited.clone()
        };
        let lost = World {
            synced: Vec::new(),
            ..swapped.clone()
        };
        let recovered = World {
            temporary: Vec::new(),
            holding: vec!["c2"],
            synced: vec![("f", "c3")],
            listed: if listed {
                vec![(ListedAt::Held("c2".into()), "recovered")]
            } else {
                Vec::new()
            },
            ..lost.clone()
        };
        let mut steps = vec![
            (disk("swapped"), swapped.clone()),
            (fault(FaultOp::Crash(1)), swapped),
            (fault(FaultOp::DbDeleted), lost),
            (disk("recovered"), recovered.clone()),
            (Event::Settled, recovered.clone()),
        ];
        if emptied {
            let gone = World {
                holding: Vec::new(),
                ..recovered
            };
            steps.push((engine(EngineAction::Purge), gone));
        }
        trace(&edited, steps)
    }

    /// R24 (a) and (e): an unsynced file is never moved to `held/`, with
    /// the one exception of the double fault, where it is listed
    /// `recovered`; and such an entry "is never emptied by the engine".
    #[test]
    fn r24_only_a_recovered_content_may_be_unsynced_in_the_holding_area() {
        let kept = double_fault(true, false);
        assert_eq!(
            check_trace(&kept, &CheckConfig::plan_defaults()),
            Vec::new()
        );
        assert_eq!(found(&double_fault(false, false), Guarantee::I2).len(), 1);
        let emptied = found(&double_fault(true, true), Guarantee::I10);
        assert_eq!(emptied.len(), 1, "{emptied:?}");
        assert!(emptied[0].expected.contains("recovered"));
    }

    /// A crash inside the swap's window. `first`: what the device does
    /// first after it, before the conflict copy is made.
    fn crash_in_the_window(first: Option<RequestKind>) -> Trace {
        let edited = World {
            hearth: vec![("f", "c3")],
            disk: vec![("f", "c2")],
            synced: vec![("f", "c1")],
            ..World::default()
        };
        let swapped = World {
            disk: vec![("f", "c3")],
            temporary: vec!["c2"],
            ..edited.clone()
        };
        let copied = World {
            disk: vec![("f", "c3"), ("f (conflict A, 2026-11-25 10.00.00)", "c2")],
            temporary: Vec::new(),
            synced: vec![("f", "c3")],
            ..swapped.clone()
        };
        let mut steps = vec![
            (disk("swapped"), swapped.clone()),
            (fault(FaultOp::Crash(1)), swapped.clone()),
        ];
        if let Some(kind) = first {
            steps.push((sends(kind), swapped));
        }
        steps.push((disk("copy made"), copied));
        trace(&edited, steps)
    }

    /// R24 (d): "after a crash the engine finishes step 5 of every such
    /// operation before it plans or starts anything else in that root";
    /// and (b): it never rests with the file parked.
    #[test]
    fn r24_after_a_crash_in_the_window_the_copy_comes_before_any_request() {
        clean(&crash_in_the_window(None), Guarantee::I2);
        for kind in [RequestKind::Changes, RequestKind::Wait, upload("g")] {
            let asked = found(&crash_in_the_window(Some(kind.clone())), Guarantee::I2);
            assert_eq!(asked.len(), 1, "{kind:?}: {asked:?}");
        }
    }

    /// R24 (e): `recovered` is true only after a crash and a lost
    /// database on that device; without them an engine that parks
    /// unsynced files in `held/` and calls them recovered is found out.
    #[test]
    fn r24_recovered_is_untrue_without_the_double_fault() {
        let edited = World {
            hearth: vec![("f", "c3")],
            disk: vec![("f", "c2")],
            synced: vec![("f", "c1")],
            ..World::default()
        };
        let parked = World {
            disk: vec![("f", "c3")],
            synced: vec![("f", "c3")],
            holding: vec!["c2"],
            listed: vec![(ListedAt::Held("c2".into()), "recovered")],
            ..edited.clone()
        };
        let t = trace(
            &edited,
            vec![(disk("parked"), parked.clone()), (Event::Settled, parked)],
        );
        let untrue = found(&t, Guarantee::I10);
        assert_eq!(untrue.len(), 1, "{untrue:?}");
    }

    /// A settled world with `f` synced and `g` on the device only,
    /// listed with `code`; then the requests in `after`.
    fn settled_then(code: &'static str, after: Vec<RequestKind>) -> Trace {
        let w = World {
            hearth: vec![("f", "c1")],
            disk: vec![("f", "c1"), ("g", "c2")],
            synced: vec![("f", "c1")],
            listed: vec![(ListedAt::Device("g".into()), code)],
            ..World::default()
        };
        let mut steps = vec![(Event::Settled, w.clone())];
        steps.extend(after.into_iter().map(|kind| (sends(kind), w.clone())));
        trace(&w, steps)
    }

    fn upload(path: &str) -> RequestKind {
        RequestKind::Upload {
            path: path.into(),
            hash: "c2".into(),
        }
    }

    /// R25: "`/sync/ack`, once per mount after its last batch; the
    /// token's rotation when it is due". One mount here, so a second ack
    /// is a loop, and so is a second rotation.
    #[test]
    fn r25_acks_and_rotations_are_counted_once_settled() {
        let once = settled_then(
            "refused:locked",
            vec![
                RequestKind::Wait,
                RequestKind::Ack,
                RequestKind::TokenRotation,
                RequestKind::Wait,
            ],
        );
        clean(&once, Guarantee::I7);
        let acks = settled_then("refused:locked", vec![RequestKind::Ack, RequestKind::Ack]);
        assert_eq!(found(&acks, Guarantee::I7).len(), 1);
        let rotations = settled_then(
            "refused:locked",
            vec![RequestKind::TokenRotation, RequestKind::TokenRotation],
        );
        assert_eq!(found(&rotations, Guarantee::I7).len(), 1);
    }

    /// R25: "the slow timer's retry of an item it lists as waiting for a
    /// lock, quota or the scanner", and nothing else: not an item Hearth
    /// refused for a virus, not another path, not a download, not a read
    /// of the mounts or the tree.
    #[test]
    fn r25_only_the_slow_retry_of_a_waiting_item_is_sent_once_settled() {
        for code in SLOW_RETRY_CODES {
            let retry = settled_then(code, vec![upload("g")]);
            clean(&retry, Guarantee::I7);
        }
        for code in [
            "refused:virus",
            "refused:forbidden",
            "name_refused:reserved",
        ] {
            let retry = settled_then(code, vec![upload("g")]);
            assert_eq!(found(&retry, Guarantee::I7).len(), 1, "{code}");
        }
        let others = vec![
            upload("f"),
            RequestKind::Download {
                path: "g".into(),
                hash: "c2".into(),
            },
            RequestKind::Mounts,
            RequestKind::Tree,
            RequestKind::Other("hello".into()),
        ];
        let n = others.len();
        assert_eq!(
            found(&settled_then("refused:locked", others), Guarantee::I7).len(),
            n
        );
    }

    /// R27, second rule: the synced tree takes up a content only when
    /// the device's file and Hearth's entry both had it. `had`: whether
    /// the device's disk ever held Hearth's new content.
    fn synced_set_from_the_feed(had: bool) -> Trace {
        let start = World {
            hearth: vec![("f", "c1")],
            disk: vec![("f", "c1")],
            synced: vec![("f", "c1")],
            ..World::default()
        };
        let edited = World {
            hearth: vec![("f", "c2")],
            ..start.clone()
        };
        let downloaded = World {
            disk: vec![("f", "c2")],
            holding: vec!["c1"],
            ..edited.clone()
        };
        // The person changes the file again before the engine records
        // what it downloaded.
        let again = World {
            disk: vec![("f", "c3")],
            ..downloaded.clone()
        };
        let web_edit = Event::Person {
            side: Side::Web,
            act: Act::Edit {
                path: "f".into(),
                content: "c2".into(),
            },
            applied: true,
        };
        let device_edit = Event::Person {
            side: Side::Device(DEVICE.into()),
            act: Act::Edit {
                path: "f".into(),
                content: "c3".into(),
            },
            applied: true,
        };
        let commit = engine(EngineAction::Note("commit".into()));
        if had {
            let recorded = World {
                synced: vec![("f", "c2")],
                ..again.clone()
            };
            trace(
                &start,
                vec![
                    (web_edit, edited),
                    (disk("put in place"), downloaded),
                    (device_edit, again),
                    (commit, recorded),
                ],
            )
        } else {
            let recorded = World {
                synced: vec![("f", "c2")],
                ..edited.clone()
            };
            trace(&start, vec![(web_edit, edited), (commit, recorded)])
        }
    }

    #[test]
    fn r27_the_synced_tree_takes_only_what_both_sides_had() {
        let never = found(&synced_set_from_the_feed(false), Guarantee::I3);
        assert_eq!(never.len(), 1, "{never:?}");
        clean(&synced_set_from_the_feed(true), Guarantee::I3);
    }

    /// R22: after a restore "nothing is replaced without both contents
    /// being kept"; Hearth's versions are not a place a restored Hearth
    /// can be trusted to have (`copy`: whether the device keeps its own
    /// content as a conflict copy when it takes Hearth's).
    fn replace_after_a_restore(copy: bool) -> Trace {
        let newer = World {
            hearth: vec![("f", "c2")],
            disk: vec![("f", "c2")],
            synced: vec![("f", "c2")],
            ..World::default()
        };
        let restored = World {
            hearth: vec![("f", "c1")],
            versions: vec!["c2"],
            ..newer.clone()
        };
        let mut taken = World {
            disk: vec![("f", "c1")],
            synced: vec![("f", "c1")],
            ..restored.clone()
        };
        if copy {
            taken
                .disk
                .push(("f (conflict A, 2026-11-25 10.00.00)", "c2"));
        } else {
            taken.holding = vec!["c2"];
        }
        trace(
            &newer,
            vec![
                (Event::Admin(AdminOp::Restore), restored),
                (disk("put in place"), taken),
            ],
        )
    }

    #[test]
    fn r22_after_a_restore_the_holding_area_is_never_the_only_place() {
        let lost = found(&replace_after_a_restore(false), Guarantee::I6);
        assert_eq!(lost.len(), 1, "{lost:?}");
        clean(&replace_after_a_restore(true), Guarantee::I6);
    }
}
