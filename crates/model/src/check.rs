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
    Condition, DeviceView, EngineAction, Event, ListedAt, Outcome, Request, RequestKind,
    RootState, ServerView, Snapshot, Trace, Write, WriteOp,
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
/// Checked at every engine step of every device. Also: no engine step
/// makes a content vanish from everywhere at once, except a delete the
/// engine sends on a mount without trash and a replace on a mount without
/// versions, which the contract makes final (sync-api 17, I1 row: "on
/// mounts without trash, treat a remote delete as final"). That a version the people kept is still
/// somewhere when the run settles is checked in [`crate::outcome`].
pub fn check_i1(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        let after = &step.after;
        if let (Some(b), Some(a)) = (before.device(dev), after.device(dev)) {
            let now = device_hashes(a);
            for h in device_hashes(b).difference(&now) {
                if !on_hearth(&after.server, h) {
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
/// listed `recovered` in the holding area. While such a content waits in
/// the temporary places the device sends no request (R24 (b): "the
/// operation waits for nothing between the two steps: no request ...
/// Step 5 is its next action, with or without a network"; and (d), after
/// a crash, step 5 comes first). And at every `Settled`: no such content
/// is in the temporary places (R24 (e)).
pub fn check_i2(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    // Per device, the contents that waited in the swap's window: taken
    // from a real name on its disk into the temporary places while not
    // recorded as synced. (The temporary places also hold downloads being
    // written; those never came from the disk. A download whose bytes
    // happen to equal an unsynced file of the disk is not told apart.)
    let mut swapped: BTreeMap<&str, BTreeSet<Hash>> = BTreeMap::new();
    for (i, step) in trace.steps.iter().enumerate() {
        if matches!(step.event, Event::Settled) {
            for (name, d) in &step.after.devices {
                for h in d.temporary.iter().filter(|h| !d.synced.holds(h)) {
                    out.push(violation(
                        Guarantee::I2,
                        i,
                        Some(name),
                        None,
                        format!("unsynced content {h} at a real name at a settled point (3.17, R24)"),
                        "it is still under a temporary name".into(),
                    ));
                }
            }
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
            out.push(violation(
                Guarantee::I2,
                i,
                Some(dev),
                None,
                format!(
                    "no request while the replaced, unsynced content {h} waits under its temporary name (3.17, R24 (b), (d))"
                ),
                format!("{:?}", r.kind),
            ));
        }
        waiting.retain(|h| a.temporary.contains(h));
        waiting.extend(
            a.temporary
                .difference(&b.temporary)
                .filter(|h| b.tree.holds(h) && !b.synced.holds(h))
                .cloned(),
        );
        // Where an unsynced content may be after the step.
        let kept = |old: &Hash| {
            a.tree.holds(old)
                || step.after.server.tree.holds(old)
                || a.temporary.contains(old)
                || (a.holding.contains(old)
                    && a.listed.get(&ListedAt::Held(old.clone())).map(String::as_str)
                        == Some("recovered"))
        };
        for (path, kind) in &b.tree.entries {
            let Kind::File { hash: old, .. } = kind else {
                continue;
            };
            if a.tree.hash_at(path) == Some(old) {
                continue;
            }
            // "Recorded as synced" is said of the content: a file the
            // person moved and did not edit is still the synced file
            // (3.5, D: "The content is unchanged from base, so the delete
            // is applied"; 3.7 step 5 compares the held file with the
            // synced tree by file id, and by hash when in doubt). A path
            // cannot follow the move, so the content is looked for in
            // the whole synced tree (seed 3852).
            if b.synced.holds(old) || kept(old) {
                continue;
            }
            out.push(violation(
                Guarantee::I2,
                i,
                Some(dev),
                Some(path),
                format!("unsynced content {old} replaced or removed only after being kept as a conflict copy"),
                format!("now {:?}, and {old} is at no real name and under no temporary one", a.tree.get(path)),
            ));
        }
        // What left the temporary places: to a real name, never to
        // `held/` (R24 (a), (c)).
        for old in b.temporary.difference(&a.temporary) {
            if !b.synced.holds(old) && !kept(old) {
                out.push(violation(
                    Guarantee::I2,
                    i,
                    Some(dev),
                    None,
                    format!("unsynced content {old} to leave its temporary name for a real name (3.17, R24)"),
                    "it is at no real name".into(),
                ));
            }
        }
    }
    out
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
/// in the device's synced tree is one its disk and Hearth both hold
/// ([`synced_without_both`]). That the condition's etag was once seen by
/// the device is not checked: R27 says why it cannot fail.
pub fn check_i3(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    for (i, step) in trace.steps.iter().enumerate() {
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        out.extend(synced_without_both(i, dev, before, &step.after));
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

/// R27, first rule: the file contents write `w` removed from Hearth's
/// current files that were not the device's synced content when it was
/// sent. What Hearth held is the write's own record of it
/// (`Write::before`) for a file, and Hearth's tree before the step for
/// what a folder held or a move landed on. A folder's delete is held to
/// R21 part 3 as well: "a folder is deleted on Hearth in one request
/// ... only when every entry the device's remote tree holds below it,
/// unfiltered, is in its synced tree with the same content"
/// ([`folder_delete_unsynced`]).
fn removed_unsynced(step: usize, dev: &str, w: &Write, before: &Snapshot) -> Vec<Violation> {
    let Some(device) = before.device(dev) else {
        return Vec::new();
    };
    let hearth = &before.server.tree;
    let landed_on = |path: &str| {
        hearth
            .entries
            .get_key_value(path)
            .and_then(|(p, k)| k.hash().map(|h| (p.clone(), h.clone())))
    };
    let removed: Vec<(String, Hash)> = match &w.op {
        WriteOp::Replace | WriteOp::DeleteFile => w
            .before
            .iter()
            .map(|h| (w.path.clone(), h.clone()))
            .collect(),
        WriteOp::DeleteFolder => {
            if let Some(v) = folder_delete_unsynced(step, dev, w, hearth, &device.synced) {
                return vec![v];
            }
            Vec::new()
        }
        // A move that lands on an existing file replaces it.
        WriteOp::Move(to) => landed_on(to).into_iter().collect(),
        WriteOp::CreateFile | WriteOp::Mkdir => Vec::new(),
    };
    // "For that entry": a tree by path cannot follow an entry through a
    // move that this run has not recorded at that path yet (the device
    // moved it a request ago, or Hearth renamed a folder above it), so
    // the entry's synced content is looked for in the whole synced tree,
    // as I2 does. A content Hearth got from elsewhere, which the device
    // never agreed on, is in none of its entries.
    removed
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
        .collect()
}

/// R21 part 3 and R27 for a folder's delete in one request: every entry
/// Hearth held below the folder (its files with their contents, its
/// folders) is in the device's synced tree, below the synced place of
/// that folder, under the same relative path. The synced place is looked
/// for by shape, not by path: Hearth may have renamed the folder, or one
/// above it, since the device last recorded it (the server's condition
/// still holds the delete to "unchanged since" the device's cursor).
/// Returns the violation, if any.
fn folder_delete_unsynced(
    step: usize,
    dev: &str,
    w: &Write,
    hearth: &PathTree,
    synced: &PathTree,
) -> Option<Violation> {
    let below: Vec<(&str, &Kind)> = hearth
        .entries
        .iter()
        .filter(|(p, _)| *p != &w.path && is_within(p, &w.path))
        .map(|(p, k)| (&p[w.path.len()..], k))
        .collect();
    let holds_all = |place: &str| {
        below.iter().all(|(rel, kind)| {
            synced
                .get(&format!("{place}{rel}"))
                .is_some_and(|s| s.same_content(kind))
        })
    };
    let candidates = std::iter::once(w.path.as_str()).chain(
        synced
            .entries
            .iter()
            .filter(|(_, k)| k.is_folder())
            .map(|(p, _)| p.as_str()),
    );
    let mut places = candidates.filter(|p| synced.get(p).is_some_and(Kind::is_folder));
    if places.any(holds_all) {
        return None;
    }
    let unsynced: Vec<&str> = below
        .iter()
        .filter(|(rel, kind)| {
            !synced
                .get(&format!("{}{rel}", w.path))
                .is_some_and(|s| s.same_content(kind))
        })
        .map(|(rel, _)| *rel)
        .take(3)
        .collect();
    Some(violation(
        Guarantee::I3,
        step,
        Some(dev),
        Some(&w.path),
        "a folder deleted on Hearth in one request only when everything below it is in the device's synced tree with the same content (3.17, R21 part 3, R27)".into(),
        format!("below it, not as synced: {unsynced:?}"),
    ))
}

/// R27, second rule: the contents that entered the device's synced tree
/// in this step without the device's disk and Hearth both holding them
/// (before or after the step: a verified download, an answered upload,
/// an adoption of equal hashes all leave the content on both).
fn synced_without_both(
    step: usize,
    dev: &str,
    before: &Snapshot,
    after: &Snapshot,
) -> Vec<Violation> {
    let (Some(b), Some(a)) = (before.device(dev), after.device(dev)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (path, kind) in &a.synced.entries {
        let Some(hash) = kind.hash() else { continue };
        if b.synced.holds(hash) {
            continue;
        }
        let on_disk = a.tree.holds(hash) || b.tree.holds(hash);
        let on_hearth = after.server.tree.holds(hash) || before.server.tree.holds(hash);
        if !(on_disk && on_hearth) {
            out.push(violation(
                Guarantee::I3,
                step,
                Some(dev),
                Some(path),
                format!(
                    "the synced tree to take up content {hash} only when the device's file and Hearth's entry both had it (3.17, R27)"
                ),
                format!("on the disk: {on_disk}; on Hearth: {on_hearth}"),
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
        (WriteOp::Replace | WriteOp::DeleteFile, Some(held)) => file_version(held),
        (WriteOp::Move(_), Some(held)) => file_version(held),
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
pub fn find_by_nfc<'a>(tree: &'a PathTree, path: &str) -> Option<&'a Kind> {
    let want = nfc_path(path);
    tree.get(path).or_else(|| {
        tree.entries
            .iter()
            .find(|(p, _)| nfc_path(p) == want)
            .map(|(_, k)| k)
    })
}

/// I6 (sync.md 2 and 3.11): "A missing, empty or unmounted sync root is
/// never read as 'the person deleted everything'"; and a restored server
/// (a changed epoch, sync-api 6.8) "means full resync by hashes, where
/// files missing on the server are uploaded again, not deleted locally".
///
/// Checked: while a device's root is missing or replaced, its engine
/// deletes and moves nothing on Hearth, and removes nothing from Hearth's
/// tree. Between a restore and the next settled point, no engine step
/// removes from a device a content that Hearth does not hold at all and
/// has not held again since the restore.
pub fn check_i6(trace: &Trace) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut after_restore = false;
    // Contents Hearth has held again since the restore.
    let mut back_on_hearth: BTreeSet<Hash> = BTreeSet::new();
    for (i, step) in trace.steps.iter().enumerate() {
        // What Hearth held before this step counts as "held again" only
        // when that state is itself after the restore (the state before
        // the restore's own step is the Hearth that was lost).
        if after_restore {
            back_on_hearth.extend(trace.before(i).server.tree.hash_counts().into_keys());
        }
        match &step.event {
            Event::Admin(AdminOp::Restore) => {
                after_restore = true;
                back_on_hearth.clear();
            }
            Event::Settled => after_restore = false,
            _ => {}
        }
        let Some(dev) = engine_device(&step.event) else {
            continue;
        };
        let before = trace.before(i);
        let Some(b) = before.device(dev) else {
            continue;
        };
        if b.root != RootState::Present {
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
        if after_restore && let Some(a) = step.after.device(dev) {
            for (path, kind) in &b.tree.entries {
                // A removal: the path is gone (a newer version from Hearth
                // taking its place is not a deletion).
                // A file that was uploaded again has had what the plan
                // asks for it; if it is removed later, a person deleted
                // it on Hearth after that, and this is an ordinary
                // delete (seed 8005).
                if let Some(h) = kind.hash()
                    && !a.tree.entries.contains_key(path)
                    && !a.tree.holds(h)
                    && !on_hearth(&step.after.server, h)
                    && !back_on_hearth.contains(h)
                {
                    out.push(violation(
                        Guarantee::I6,
                        i,
                        Some(dev),
                        Some(path),
                        "after a restore, files Hearth lacks are uploaded again, not deleted locally".into(),
                        format!("content {h} removed from the device"),
                    ));
                }
            }
        }
    }
    out
}

/// What a settled device may send (3.17, R25): "nothing but:
/// `/sync/wait`, again each time one ends; `/sync/ack`, once per mount
/// after its last batch; the token's rotation when it is due; and the
/// slow timer's retry of an item it lists as waiting for a lock, quota
/// or the scanner". A read of the feed, the tree, the mounts or the
/// hello there is against I7, and so is anything else.
fn settled_may_send(kind: &RequestKind, device: Option<&DeviceView>) -> bool {
    let waits = |path: &str| {
        device.is_some_and(|d| {
            d.listed.iter().any(|(at, code)| {
                is_within(path, &nfc_path(at.path()))
                    && (code == "refused:locked"
                        || code == "refused:quota"
                        || code.starts_with("transient:"))
            })
        })
    };
    match kind {
        RequestKind::Wait | RequestKind::Ack | RequestKind::TokenRotation => true,
        RequestKind::Upload { path, .. } | RequestKind::Download { path, .. } => waits(path),
        RequestKind::Write(w) => waits(&w.path),
        RequestKind::Changes | RequestKind::Tree | RequestKind::Mounts | RequestKind::Other(_) => {
            false
        }
    }
}

/// I7, quiescence and bounded steps (sync.md 2): "every device reaches
/// the same tree as Hearth in bounded steps, and then makes no further
/// requests except the feed's wait".
///
/// Checked: after each `Settled`, until the next thing that is not an
/// engine step, engines send only what R25 allows ([`settled_may_send`])
/// and change nothing on disk; and the engine steps run since
/// the last outside event before `Settled` stay within the bound. A
/// device still paused at `Settled` is a runner fault (it must confirm
/// first, docs/model-needs.md).
pub fn check_i7_quiescence(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut since_outside = 0usize;
    let mut quiet = false;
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
                quiet = true;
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
                if quiet {
                    let bad = match action {
                        EngineAction::Request(r) => !settled_may_send(
                            &r.kind,
                            trace.before(i).device(device),
                        ),
                        EngineAction::Disk(_) => true,
                        EngineAction::Purge | EngineAction::Note(_) => false,
                    };
                    if bad {
                        out.push(violation(
                            Guarantee::I7,
                            i,
                            Some(device),
                            None,
                            "only the feed's wait once settled".into(),
                            format!("{action:?}"),
                        ));
                    }
                }
            }
            _ => {
                since_outside = 0;
                quiet = false;
            }
        }
    }
    out
}

/// Whether a path is outside sync by the default ignore rules: any name
/// on it ignored (sync.md 3.14, 3.17 R16).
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
pub fn engine_named(path: &str, volume: crate::name::Volume) -> bool {
    path.split('/')
        .enumerate()
        .any(|(i, name)| crate::name::is_engine_name(name, i == 0, volume))
}

/// Whether a path on a device's disk is outside sync: ignored by the
/// default rules, or under one of the engine's own names, which "is
/// counted among the ignored and never listed" there (3.17, R21 part 1).
pub fn outside_sync_on_device(tree: &PathTree, path: &str, volume: crate::name::Volume) -> bool {
    ignored_path(tree, path) || engine_named(path, volume)
}

/// Whether a path on Hearth is left out before anything is compared. The
/// engine's names are a rule above the ignore list (R21 part 1): one on
/// Hearth "is listed `engine_name` and never downloaded", so it is
/// compared, and only its listing explains it (with what is in it). An
/// ignored name is left out with everything below it (R21 part 2). The
/// name nearest the root that is either decides: `x.tmp/a.hearthtmp` is
/// inside an ignored folder and outside sync, `.hearthsync/x.tmp` is
/// inside an engine name and explained by that one's listing. The merge
/// filters Hearth's tree the same way (`reconcile`, `ignored_nodes`).
pub fn outside_sync_on_hearth(tree: &PathTree, path: &str, volume: crate::name::Volume) -> bool {
    let names: Vec<&str> = path.split('/').collect();
    for (i, name) in names.iter().enumerate() {
        if crate::name::is_engine_name(name, i == 0, volume) {
            return false;
        }
        let here = names[..=i].join("/");
        let folder = i + 1 < names.len() || tree.get(&here).is_some_and(Kind::is_folder);
        if crate::name::is_ignored(name, i == 0, folder) {
            return true;
        }
    }
    false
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
/// tree records each such item with that content. Ignored names are left
/// out on both sides (R16). The only differences allowed are the ones a
/// listing explains ([`Listings::explains_device`],
/// [`Listings::explains_hearth`]); that each listing is true is I10's
/// business.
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
            for (path, kind) in &d.tree.entries {
                if outside_sync_on_device(&d.tree, path, volume)
                    || listings.explains_device(path)
                {
                    continue;
                }
                let hearth = listings.to_hearth(path);
                let same = server.get(&hearth).is_some_and(|k| k.same_content(kind));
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
            for (path, kind) in &server.entries {
                if matched.contains(path)
                    || outside_sync_on_hearth(server, path, volume)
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
/// Checked, in three parts:
///
/// - At every settled point each listing is true of its item
///   ([`crate::listing::is_true`]): a reason the documents give, on the
///   side it belongs to, for a cause that holds. (Between settled points
///   a listing may lag the round that resolves it.) No ignored name is
///   listed (3.17, R16), and every name on Hearth is one a person gave or
///   a conflict copy name (R15: the engine invents no names).
/// - At every engine step, an item that stays listed through that run of
///   the device's engine is left untouched ([`touched_listed_items`]).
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
    for (i, step) in trace.steps.iter().enumerate() {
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
        history.note(&step.event);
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
            }
        }
        if let Some(dev) = engine_device(&step.event) {
            out.extend(touched_listed_items(trace, i, dev));
        }
    }
    out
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
        // either side, and the engine's own names on a device. One of
        // the engine's names on Hearth is compared and listed (R21 part
        // 1), so it is judged like any listing.
        let outside = match at {
            ListedAt::Device(p) => outside_sync_on_device(&facts.device.tree, p, facts.volume),
            ListedAt::Hearth(p) => outside_sync_on_hearth(&facts.server.tree, p, facts.volume),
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
/// - A Hearth item listed because it waits for its name, because its
///   name is the engine's own (R14: "never uploaded or downloaded"), or
///   as the other end of an item kept back on the device, is not written
///   by this device.
fn touched_listed_items(trace: &Trace, i: usize, dev: &str) -> Vec<Violation> {
    let mut out = Vec::new();
    let step = &trace.steps[i];
    let (Some(b), Some(a)) = (trace.before(i).device(dev), step.after.device(dev)) else {
        return out;
    };
    let mut end = i;
    while trace
        .steps
        .get(end + 1)
        .is_some_and(|s| engine_device(&s.event) == Some(dev))
    {
        end += 1;
    }
    let Some(still) = trace.steps[end].after.device(dev).map(|d| &d.listed) else {
        return out;
    };
    let listings = Listings::of(b);
    let written = match request(&step.event) {
        Some((_, r)) if matches!(r.outcome, Outcome::Done | Outcome::AnswerLost) => match &r.kind {
            RequestKind::Write(w) => Some(w.path.as_str()),
            _ => None,
        },
        _ => None,
    };
    for (at, code) in &b.listed {
        let reason = Reason::parse(code);
        // A Hearth item that waits for its name, or bears one of the
        // engine's own, is never written by the device that lists it,
        // also not in the run that stops listing it: the device has
        // nothing of it to send, and a rename that makes it fit is what
        // 3.8 forbids. Everything else is held only while it stays
        // listed through this run.
        let always = match (at, reason) {
            (ListedAt::Hearth(_), Reason::EngineName) | (ListedAt::Held(_), _) => true,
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
                let name_only = match reason {
                    Reason::Transient | Reason::Unknown => continue,
                    Reason::OtherName(hearth) => matches!(
                        listings.hearth_reason(hearth),
                        Some(Reason::DeviceRefused(_) | Reason::EngineName | Reason::NameClash)
                    ),
                    _ => false,
                };
                let alone = listings.covers_alone(path, reason);
                for (p, kind) in b
                    .tree
                    .entries
                    .iter()
                    .filter(|(p, _)| if alone { *p == path } else { is_within(p, path) })
                {
                    let kept = if name_only {
                        a.tree
                            .get(p)
                            .is_some_and(|k| k.is_folder() == kind.is_folder())
                    } else {
                        a.tree.get(p) == Some(kind)
                            || (p != path && moved_back(b, a, path, p, kind))
                    };
                    if !kept {
                        out.push(violation(
                            Guarantee::I10,
                            i,
                            Some(dev),
                            Some(p),
                            format!("listed item ({code}) left untouched: {kind:?}"),
                            format!("{:?}", a.tree.get(p)),
                        ));
                    }
                }
            }
            ListedAt::Hearth(path) => {
                let covered = match reason {
                    // The item itself: what another device or the web
                    // later moves into a waiting folder is not it (seed
                    // 2552).
                    Reason::EngineName => written == Some(path.as_str()),
                    Reason::NameClash => {
                        !listings.hearth_end_of_pair(path) && written == Some(path.as_str())
                    }
                    Reason::OtherName(_) => written == Some(path.as_str()),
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
                if b.holding.contains(hash) && !a.holding.contains(hash) {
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
/// no content that both sides hold at the same path at that moment.
/// (A file the person deletes meanwhile is rightly fetched again: without
/// its history the device cannot tell a delete from a file it never had.)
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
        let (path, hash) = match &r.kind {
            RequestKind::Download { path, hash } | RequestKind::Upload { path, hash } => {
                (path, hash)
            }
            _ => continue,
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
    out
}

/// I13 (sync.md 2): "The same seed gives the same run in the simulator,
/// byte for byte in its log." Compares the logs of two runs of one seed;
/// the first differing line is the counterexample.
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
pub fn check_mass_change(trace: &Trace, cfg: &CheckConfig) -> Vec<Violation> {
    let mut out = Vec::new();
    // device -> (snapshot index at burst start, files changed per side
    // and mount)
    type Counted = BTreeMap<(&'static str, String), BTreeSet<String>>;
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
                        .map(|(m, _)| m.clone())
                        .unwrap_or_default();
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
            Event::Fault { device, .. } => {
                bursts.remove(device);
            }
            Event::Person {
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
