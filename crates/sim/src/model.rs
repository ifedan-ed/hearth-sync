//! The reference model's adapter (feature `model`): the second judge.
//!
//! The runner reports every event through `Recorder`; this recorder turns
//! them into the model's `Trace` exactly as docs/model-needs.md asks: one
//! step per event with a snapshot of Hearth and of every device, the
//! device's tree read from the simulated disk (never from the engine's
//! picture of it), the engine's synced tree and view of Hearth from its
//! documented observation (docs/observation.md), and every request with
//! its outcome, etags translated to the content of the version they named.
//! At the end the model's own checkers judge the trace
//! (`check::check_trace`); their violations become findings of the judge
//! `Model`, beside those of the engine's guarantee functions.
//!
//! The model does not know the simulator's world-level faults. A scenario
//! that uses one is translated where the model has an equivalent (a power
//! cut is a crash to it, a 500 after acting a lost answer, a throttled or
//! refused request a drop, local bit rot a corruption, a file in use a
//! denied path); where it has none (a rebuilt instance, quota, a file
//! changed behind Hearth's back, a symbolic link), the model cannot judge
//! the run and only the engine's functions and the world checks do. Which
//! runs the model judged is counted (`RunReport::model_judged`,
//! `campaign::Stats`).
//!
//! Invariants:
//!
//! - The trace is built from the world alone: the simulated disk and
//!   Hearth, the requests, and the engine's documented observation. Of
//!   the engine's words one thing is read, the word a listing's reason
//!   begins with, which docs/observation.md documents; no sentence of a
//!   judge is read.
//! - Every step is recorded with the state after it, and a tree that did
//!   not change is the previous snapshot's own (`trace::share`).
//! - A scenario the model has no words for is run without it and counted
//!   as unjudged, with the reason; a scenario it should read and cannot
//!   is a finding. No run loses its second judge silently.

use std::collections::{BTreeMap, BTreeSet};

use hearth_sync_core::guarantees::DiskFile;
use hearth_sync_core::ids::{Hash, Kind as CoreKind, NodeId};
use hearth_sync_core::names::LocalPath;
use hearth_sync_core::observe::{NodeView, Observation, ProblemView};
use hearth_sync_core::tree::{ProblemKind, Side as TreeSide};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::generate::{GenConfig, generate};
use hearth_sync_model::scenario as ms;
use hearth_sync_model::trace as mt;
use hearth_sync_model::tree::{self as mt_tree, Kind as MKind, PathTree};

use crate::disk::{RootState, SimDisk};
use crate::hearth::{MountDef, Picture, name_refusal};
use crate::judge::{
    engine_path, holds_saved_content, in_recovered, in_tmp, is_temp_name, named_by_journal,
};
use crate::link::{CondFacts, Logged, Outcome, WriteFacts};
use crate::record::{Recorder, SimEvent, WorldView};
use crate::run::{Finding, Judge, RunConfig, RunReport, run};
use crate::scenario::{Act, Admin, Fault, Op, Scenario, Side, content_bytes, race_content};
use crate::volume::VolumeKind;

/// A scenario from the model's generator, in the simulator's form.
///
/// # Panics
///
/// When this crate's reader refuses the text the model's generator
/// wrote: the two readers of one format have drifted apart, which is a
/// fault to fix, not a scenario to skip.
#[must_use]
pub fn model_scenario(seed: u64) -> Scenario {
    let text = generate(seed, &GenConfig::small()).to_text();
    let mut sc = Scenario::parse(&text)
        .unwrap_or_else(|e| panic!("the model's scenario text does not parse here: {e}\n{text}"));
    // The engine refuses HFS+ at set-up until a real disk is measured (the
    // lead's ruling on the eighth review's N2): a device the model's
    // generator puts on HFS+ runs on APFS, as the simulator's own
    // generator puts it (`generate::ROOT_VOLUMES`). Said here, once.
    for d in &mut sc.devices {
        if d.volume == crate::volume::VolumeKind::HfsPlus {
            d.volume = crate::volume::VolumeKind::Apfs;
        }
    }
    sc
}

/// Translates a fault into the model's words: the faults it knows as
/// they are, the simulator's own where the model has an equivalent, none
/// where the fault leaves nothing for the model to see.
fn model_faults(f: &Fault) -> Vec<Fault> {
    match f {
        // The process dies (and with `crash-db-lost` its database is lost
        // before it starts again, which is told when it happens, as a
        // deleted database).
        Fault::PowerCut(n)
        | Fault::StoreCut(n)
        | Fault::DbCut(n)
        | Fault::KillAtRequest(n)
        | Fault::PowerCutAtRequest(n)
        | Fault::CrashDbLost(n) => vec![Fault::Crash((*n).max(1))],
        Fault::Throttle(n) | Fault::Unavailable(n) | Fault::Draining(n) => vec![Fault::Drop(*n)],
        Fault::ServerError(n) => vec![Fault::LoseAnswer(*n)],
        Fault::Bitrot(n) => vec![Fault::Corrupt(*n)],
        // A race is told to the model as the person's acts it makes, when
        // it makes them (`SimEvent::Person`); the watcher's lateness is
        // the engine's affair. A clean reboot loses nothing: it shows as
        // time that passed without the machine's time on (`on_time` in
        // every snapshot), and its restart as the process's end
        // (`SimEvent::Died`, recorded where the runner reboots); a reused number is the disk's own doing, which
        // the model expects of a disk (docs/model-needs.md, a folder's
        // birth time).
        Fault::WatcherOverflow
        | Fault::WatcherMiss
        | Fault::Race(..)
        | Fault::Place(..)
        | Fault::PlaceAtCopy(..)
        | Fault::AfterCrash(..)
        | Fault::Reboot(_)
        | Fault::ReuseNumber => Vec::new(),
        other => vec![other.clone()],
    }
}

/// Whether the model can judge a scenario.
pub enum ModelView {
    /// It can: the scenario in its own form.
    Reads(ms::Scenario),
    /// It has no words for something the scenario does (named here), so
    /// only the engine's functions and the world's judge do.
    NoWords(&'static str),
    /// It should be able to read the scenario and its reader refused the
    /// text: a fault of the adapter or of the model, reported as a
    /// finding, never passed over.
    Unreadable(String),
}

/// What in an op the model has no words for, if anything.
fn no_words(op: &Op) -> Option<&'static str> {
    match op {
        Op::Person { act, .. } => match act {
            Act::Symlink { .. } => Some("a symbolic link"),
            Act::Touch { .. } => Some("a touched modification time"),
            Act::Restore { .. } => Some("a restore from the trash"),
            _ => None,
        },
        Op::Admin(a) => match a {
            Admin::NewInstance | Admin::NewInstanceEmpty => Some("a rebuilt instance"),
            // Changelog (q)'s value `default` (review 2026-12-01 P10): the
            // model's words have `required` and `off` only.
            Admin::E2eeDefault => Some("the encryption policy `default`"),
            // The model's `restore` makes new epochs; a restore the guard
            // never finds has no word there.
            Admin::RestoreUnseen => Some("a restore the guard never finds"),
            Admin::Unrefuse(_) => Some("a refusal lifted"),
            Admin::Quota(_) => Some("a quota"),
            // A file's bytes changed on the backend, its hash unknown
            // until the hashing job runs: the model has delete and retype
            // for the backend's acts (docs/model-needs.md), no word for
            // this one.
            Admin::BackendChange(..) | Admin::HashAll => {
                Some("a file changed behind Hearth's back")
            }
            Admin::ShareMove(..) => Some("a mount changed"),
            Admin::Maintenance(_) => Some("maintenance"),
            Admin::BackendRename(..) | Admin::Scan => Some("a storage's far side"),
            Admin::LegacyName(_) => Some("a name made before changelog (o)"),
            // A right taken back is the mount's rights changing (contract
            // 5.2), which the model's `refuse ... forbidden` does not say.
            Admin::Refuse(_, crate::scenario::RefuseCode::Forbidden) => Some("a right taken back"),
            _ => None,
        },
        Op::AllowMount { .. } => Some("a mount synced only when allowed"),
        Op::Fault { fault, .. } => match fault {
            Fault::SignedOut
            | Fault::Revoked
            | Fault::ClientRefused
            | Fault::AccountDisabled
            | Fault::ApiUnsupported
            | Fault::Served => Some("a device Hearth does not serve"),
            Fault::CorruptUpload(_) => Some("an upload altered in flight"),
            // The network delivers a request a second time and Hearth
            // carries it out again: the model would see Hearth change with
            // no request of its trace for it (review N18).
            Fault::Duplicate(_) => Some("a request delivered twice"),
            Fault::ReadOnly(_) => Some("a place that may be read and not written"),
            Fault::ChangeDuringRead(..) => Some("a file changing while it is read"),
            Fault::VolumeChanged => Some("another volume at the root"),
            // The model's `no-trash` is the whole volume's.
            Fault::NoTrashBelow(_) => Some("a place without a trash"),
            _ => None,
        },
        _ => None,
    }
}

/// An operator's act in the model's words (docs/model-needs.md, "One
/// step"): a restore is `admin restore` whether the server notices it or
/// not; an act on the backend behind Hearth's back is the model's own
/// `backend-delete` or `backend-retype` (R37, R52: nothing of what it
/// removed is in what Hearth's writes kept); a storage that is down and
/// time passing change nothing a snapshot shows and are no event. The
/// owner's rename of a shared top is the model's own `share-top-rename`
/// (docs/model-needs.md; the simulator's MQ3).
fn model_op(a: &Admin) -> Option<Admin> {
    Some(match a {
        Admin::RestoreByHand => Admin::Restore,
        Admin::StorageDown(_) | Admin::StorageUp(_) | Admin::Wait(_) => return None,
        other => other.clone(),
    })
}

/// The scenario as the model can read it.
#[must_use]
pub fn model_view(sc: &Scenario) -> ModelView {
    // The model's mounts are shares of the primary store; it has no word
    // for a storage outside it (docs/model-needs.md, `server.mounts`).
    if sc.mounts.iter().any(|m| m.kind.is_outside()) {
        return ModelView::NoWords("a storage outside the primary store");
    }
    let mut ops = Vec::new();
    for op in &sc.ops {
        if let Some(what) = no_words(op) {
            return ModelView::NoWords(what);
        }
        match op {
            // The runner's own words: how long the engines run, and what
            // a named scenario expects of the world at a point.
            Op::Run(_) | Op::Expect(_) => {}
            Op::Fault { device, fault } => {
                ops.extend(model_faults(fault).into_iter().map(|f| Op::Fault {
                    device: device.clone(),
                    fault: f,
                }));
                // The lost database of `crash-db-lost` belongs in the
                // model's scenario too, after the crash.
                if matches!(fault, Fault::CrashDbLost(_)) {
                    ops.push(Op::Fault {
                        device: device.clone(),
                        fault: Fault::DbDeleted,
                    });
                }
            }
            // Time passing is the model's own `wait` (R1's quiet day):
            // in its scenario, though no step of its trace (`model_op`).
            Op::Admin(Admin::Wait(_)) => ops.push(op.clone()),
            Op::Admin(a) => ops.extend(model_op(a).map(Op::Admin)),
            other => ops.push(other.clone()),
        }
    }
    let view = Scenario { ops, ..sc.clone() };
    match ms::Scenario::parse(&view.to_text()) {
        Ok(s) => ModelView::Reads(s),
        Err(e) => ModelView::Unreadable(format!("{e:?}")),
    }
}

/// Runs a scenario with both judges: the engine's functions and the
/// world's judge in the runner, the model's checkers on the trace.
pub fn judged_run(sc: &Scenario, cfg: &RunConfig) -> RunReport {
    let mscen = match model_view(sc) {
        ModelView::Reads(s) => s,
        ModelView::NoWords(what) => {
            let mut r = run(sc, cfg, &mut crate::record::NoRecorder);
            r.model_judged = Some(false);
            r.log
                .push(format!("model: not judged (it has no words for {what})"));
            return r;
        }
        ModelView::Unreadable(why) => {
            let mut r = run(sc, cfg, &mut crate::record::NoRecorder);
            r.model_judged = Some(false);
            r.findings.push(Finding {
                guarantee: "model".to_owned(),
                judge: Judge::Run,
                tick: 0,
                device: None,
                path: None,
                detail: format!("the model's reader refused the scenario: {why}"),
            });
            return r;
        }
    };
    let mut rec = TraceRecorder::new(mscen, Names::of(sc));
    let mut r = run(sc, cfg, &mut rec);
    let mut trace = rec.finish();
    trace.log.clone_from(&r.log);
    let check = CheckConfig {
        settle_bound: usize::try_from(cfg.settle_bound).unwrap_or(usize::MAX),
        ..CheckConfig::plan_defaults()
    };
    for v in check_trace(&trace, &check) {
        r.findings.push(Finding {
            guarantee: v.guarantee.to_string(),
            judge: Judge::Model,
            tick: v.step.map_or(0, |s| s as u64),
            device: v.device.clone(),
            path: v.path.clone(),
            detail: format!("expected {}; found {}", v.expected, v.found),
        });
    }
    r.model_judged = Some(true);
    r.log.push("model: judged".into());
    // The model counts steps its own way (an act, a fault and a settled
    // point are steps too), so a finding's step number is not a line of
    // the log above: what the trace holds at each step a finding names
    // goes into the log, for whoever classes the finding.
    let named: BTreeSet<usize> = r
        .findings
        .iter()
        .filter(|f| f.judge == Judge::Model)
        .filter_map(|f| usize::try_from(f.tick).ok())
        .filter(|i| *i < trace.steps.len())
        .collect();
    // With each such step the few before it: what a step found wrong was
    // often made a step or two earlier.
    let shown: BTreeSet<usize> = if cfg.model_trace {
        (0..trace.steps.len()).collect()
    } else {
        named
            .iter()
            .flat_map(|i| i.saturating_sub(STEP_NOTE_BEFORE)..=*i)
            .collect()
    };
    for i in shown {
        r.log.extend(step_note(&trace, i));
    }
    r
}

/// The device whose engine a step is, if it is an engine's.
fn engine_of(event: &mt::Event) -> Option<&str> {
    match event {
        mt::Event::Engine { device, .. } => Some(device),
        _ => None,
    }
}

/// How many steps before a finding's step are noted with it.
const STEP_NOTE_BEFORE: usize = 12;

/// How many of a disk's paths a step's note names at most.
const STEP_NOTE_PATHS: usize = 24;

/// What the model's trace holds at step `i`, for the log of a run with a
/// finding there: the event, and everything the step changed in Hearth's
/// tree and record of kept contents and in each device's view (one line
/// per item that differs, `before => after`). Only a failed run pays for
/// it, and only for the steps its findings name.
fn step_note(trace: &mt::Trace, i: usize) -> Vec<String> {
    /// The lines of one map's differences.
    fn changed<K: Ord + std::fmt::Debug, V: PartialEq + std::fmt::Debug>(
        what: &str,
        before: &BTreeMap<K, V>,
        after: &BTreeMap<K, V>,
        out: &mut Vec<String>,
    ) {
        let keys: BTreeSet<&K> = before.keys().chain(after.keys()).collect();
        for k in keys {
            let (b, a) = (before.get(k), after.get(k));
            if b != a {
                out.push(format!("    {what} {k:?}: {b:?} => {a:?}"));
            }
        }
    }
    let (before, step) = (trace.before(i), &trace.steps[i]);
    let after = &step.after;
    let mut out = vec![format!("model step {i}: {:?}", step.event)];
    changed(
        "Hearth",
        &before.server.tree.entries,
        &after.server.tree.entries,
        &mut out,
    );
    changed(
        "Hearth's id at",
        &before.server.tree.ids,
        &after.server.tree.ids,
        &mut out,
    );
    changed(
        "Hearth kept of entry",
        &before.server.kept,
        &after.server.kept,
        &mut out,
    );
    let none = mt::DeviceView::default();
    for (name, a) in &after.devices {
        let b = before.devices.get(name).unwrap_or(&none);
        let mut d = Vec::new();
        changed("disk", &b.tree.entries, &a.tree.entries, &mut d);
        changed("synced", &b.synced.entries, &a.synced.entries, &mut d);
        changed("synced id at", &b.synced.ids, &a.synced.ids, &mut d);
        changed("listed", &b.listed, &a.listed, &mut d);
        for (what, b, a) in [
            (
                "temporary",
                format!("{:?}", b.temporary),
                format!("{:?}", a.temporary),
            ),
            (
                "recovered",
                format!("{:?}", b.recovered),
                format!("{:?}", a.recovered),
            ),
            ("trash", format!("{:?}", b.trash), format!("{:?}", a.trash)),
            (
                "paused",
                format!("{:?}", b.paused),
                format!("{:?}", a.paused),
            ),
            ("root", format!("{:?}", b.root), format!("{:?}", a.root)),
        ] {
            if b != a {
                d.push(format!("    {what}: {b} => {a}"));
            }
        }
        // The device's whole state in a line, so that a step that
        // changed nothing in a place still shows what stood there.
        let on_disk: Vec<&String> = a.tree.entries.keys().take(STEP_NOTE_PATHS).collect();
        if !d.is_empty() || engine_of(&step.event) == Some(name.as_str()) {
            out.push(format!(
                "  {name}: root {:?}, online {}, {} on the disk {on_disk:?}",
                a.root,
                a.online,
                a.tree.entries.len()
            ));
            out.extend(d);
        }
    }
    out
}

/// The model names a content by its token (`c17`: docs/model-needs.md,
/// "their hash is the token's hash everywhere in the trace"); bytes that
/// are no token's (torn, altered) keep their SHA-256 in hex.
struct Names(BTreeMap<Hash, String>);

impl Names {
    fn of(sc: &Scenario) -> Names {
        let mut m = BTreeMap::new();
        let mut add = |t: &str| {
            m.insert(Hash::of(&content_bytes(t)), t.to_owned());
        };
        let mut races = 0;
        for op in &sc.ops {
            match op {
                Op::Fault {
                    fault:
                        Fault::Race(..)
                        | Fault::Place(..)
                        | Fault::PlaceAtCopy(..)
                        | Fault::AfterCrash(..),
                    ..
                } => {
                    add(&race_content(races));
                    races += 1;
                }
                Op::Person {
                    act:
                        Act::Create { content, .. }
                        | Act::Edit { content, .. }
                        | Act::Retype { content, .. },
                    ..
                } => add(content),
                Op::Admin(
                    Admin::BackendChange(_, c)
                    | Admin::BackendEdit(_, c)
                    | Admin::BackendRetype(_, c),
                )
                | Op::Fault {
                    fault: Fault::EditAfterRename(_, c),
                    ..
                } => add(c),
                _ => {}
            }
        }
        Names(m)
    }

    fn name(&self, h: &Hash) -> String {
        self.0.get(h).cloned().unwrap_or_else(|| h.hex())
    }
}

/// Hearth's entry id of each engine node, per device, as last seen in
/// the node's remote picture. A base row stands for the entry its node
/// held (R50), and the engine drops a node's remote picture (Hearth's
/// entry left) before it settles the base: the id is then the one the
/// node last showed. Forgotten with the device's database: node numbers
/// start again in a new one.
type EntryMemory = BTreeMap<String, BTreeMap<NodeId, mt_tree::EntryId>>;

/// Builds the model's trace from the runner's events.
pub struct TraceRecorder {
    scenario: ms::Scenario,
    names: Names,
    start: Option<mt::Snapshot>,
    steps: Vec<mt::Step>,
    /// The device whose engine step is under way, as the step found it
    /// (`Recorder::step_begins`): what that step's requests are judged
    /// against (`Step::held`, the lead's ruling MI3).
    begun: Option<(String, mt::DeviceView)>,
    entries: EntryMemory,
}

impl TraceRecorder {
    /// A recorder for a scenario the model can read, with the names of its
    /// contents.
    fn new(scenario: ms::Scenario, names: Names) -> TraceRecorder {
        TraceRecorder {
            scenario,
            names,
            start: None,
            steps: Vec::new(),
            begun: None,
            entries: BTreeMap::new(),
        }
    }

    /// The trace so far.
    #[must_use]
    pub fn finish(self) -> mt::Trace {
        mt::Trace {
            scenario: self.scenario,
            start: self.start.unwrap_or_default(),
            steps: self.steps,
            log: Vec::new(),
        }
    }

    /// The snapshot the next step comes after.
    fn last(&self) -> Option<&mt::Snapshot> {
        self.steps.last().map(|s| &s.after).or(self.start.as_ref())
    }

    fn push(&mut self, event: mt::Event, world: &WorldView<'_>) {
        self.push_held(event, world, None);
    }

    /// A step, with the device as its engine held it when the engine step
    /// began, when the request is judged against that (`Step::held`).
    fn push_held(&mut self, event: mt::Event, world: &WorldView<'_>, held: Option<mt::DeviceView>) {
        let hearth = world.hearth.borrow().picture();
        self.push_at(event, world, Some(&hearth), None, held);
    }

    /// One request of an engine step, as the model's records of it (a
    /// write that sends content is two: the upload, then the write).
    fn request_event(&mut self, device: &str, logged: &Logged, last: bool, world: &WorldView<'_>) {
        // Hearth as this request left it; the link takes the
        // picture for every request when a recorder wants it.
        let hearth = logged.after.as_deref().cloned();
        let hearth = hearth.unwrap_or_else(|| world.hearth.borrow().picture());
        let kinds = request_kinds(logged, &self.names);
        let count = kinds.len();
        for (i, kind) in kinds.into_iter().enumerate() {
            // What the engine step did to its own device shows
            // from the step's last record on; before it, the
            // device is shown as the step found it, so no request
            // is shown a synced row the step wrote after it (R27)
            // and none is judged against one (MI3).
            let closing = last && i + 1 == count;
            let stand_in = if closing {
                None
            } else {
                self.begun.clone().filter(|(on, _)| on == device)
            };
            let held = if closing { self.held_for(device) } else { None };
            // An upload commits nothing (docs/model-needs.md): its
            // record shows Hearth as before the request.
            let commits = !matches!(kind, mt::RequestKind::Upload { .. });
            let r = mt::Request {
                kind,
                outcome: outcome(&logged.outcome),
            };
            let event = mt::Event::Engine {
                device: device.to_owned(),
                action: mt::EngineAction::Request(r),
            };
            let shown = commits.then_some(&hearth);
            self.push_at(event, world, shown, stand_in, held);
        }
    }

    /// A step whose Hearth is `hearth` (a request's: Hearth as that
    /// request left it, `Logged::after`), or Hearth as in the snapshot
    /// before when None (an upload commits nothing); with `stand_in` in
    /// place of what the world shows of that device (the device as its
    /// engine step found it, for a request before the step's last).
    fn push_at(
        &mut self,
        event: mt::Event,
        world: &WorldView<'_>,
        hearth: Option<&Picture>,
        stand_in: Option<(String, mt::DeviceView)>,
        held: Option<mt::DeviceView>,
    ) {
        // Trees are shared with the snapshot before (`trace::share`): a
        // trace costs memory for what changed, not a world per step.
        let previous = self.steps.last().map(|s| &s.after).or(self.start.as_ref());
        let mut after = if let Some(h) = hearth {
            snapshot(world, h, &self.names, previous, &mut self.entries)
        } else {
            let h = world.hearth.borrow().picture();
            let mut s = snapshot(world, &h, &self.names, previous, &mut self.entries);
            if let Some(p) = previous {
                s.server = p.server.clone();
                s.time = p.time;
            }
            s
        };
        if let Some((name, view)) = stand_in {
            after.devices.insert(name, view);
        }
        let mut step = mt::Step::new(event, after);
        step.held = held;
        self.steps.push(step);
    }

    /// The device's root went inside its engine step under way
    /// (`SimEvent::RootWent`): an engine step of its own that sends no
    /// request (docs/model-needs.md), showing the device as the step
    /// found it but for what the disk shows now (the root missing, its
    /// tree out of sight) and the engine's local picture as the step
    /// leaves it, and Hearth as the snapshot before shows it. The local
    /// picture is shown here because I6 judges it across this very step,
    /// against the disk as the step found it with the root there
    /// (`check_local_picture`: what the person removed before the step
    /// may leave it, nothing else); a later record of the step would see
    /// only a root already missing. What else the step committed shows
    /// at its closing record, as for any step; requests the step sent
    /// after the root went are shown and judged against this view.
    fn root_went(&mut self, device: &str, world: &WorldView<'_>) {
        let Some(d) = world.devices.iter().find(|d| d.name == device) else {
            return;
        };
        let previous = self.last().and_then(|s| s.devices.get(device)).cloned();
        let memory = self.entries.entry(device.to_owned()).or_default();
        let hearth = world.hearth.borrow();
        let now = device_view(
            d,
            &hearth.state.mounts,
            &self.names,
            previous.as_ref(),
            memory,
        );
        drop(hearth);
        let view = match self.begun.as_ref().filter(|(on, _)| on == device) {
            Some((_, found)) => mt::DeviceView {
                tree: now.tree,
                temporary: now.temporary,
                recovered: now.recovered,
                trash: now.trash,
                root: now.root,
                local_view: now.local_view,
                ..found.clone()
            },
            None => now,
        };
        self.begun = Some((device.to_owned(), view.clone()));
        self.push_at(
            mt::Event::Engine {
                device: device.to_owned(),
                action: mt::EngineAction::Note("the sync root went".to_owned()),
            },
            world,
            None,
            Some((device.to_owned(), view)),
            None,
        );
    }

    /// What a request of `device` made in the engine step under way is
    /// judged against: the device as the step found it, when the snapshot
    /// before this trace step no longer shows that (an earlier request of
    /// the same step, or the step's commits, are in it); None when it
    /// still does (docs/model-needs.md, "One step": `Step::held`).
    fn held_for(&self, device: &str) -> Option<mt::DeviceView> {
        let (begun_on, view) = self.begun.as_ref()?;
        if begun_on != device {
            return None;
        }
        let before = self.last().and_then(|s| s.devices.get(device));
        match before {
            Some(b) if same_device(b, view) => None,
            _ => Some(view.clone()),
        }
    }
}

/// Whether two views of one device show the same state, field by field.
fn same_device(a: &mt::DeviceView, b: &mt::DeviceView) -> bool {
    a.tree == b.tree
        && a.temporary == b.temporary
        && a.recovered == b.recovered
        && a.trash == b.trash
        && a.listed == b.listed
        && a.synced == b.synced
        && a.remote_view == b.remote_view
        && a.local_view == b.local_view
        && a.root == b.root
        && a.online == b.online
        && a.paused == b.paused
        && a.pause_crossings == b.pause_crossings
}

impl Recorder for TraceRecorder {
    fn start(&mut self, world: &WorldView<'_>) {
        let hearth = world.hearth.borrow().picture();
        self.start = Some(snapshot(
            world,
            &hearth,
            &self.names,
            None,
            &mut self.entries,
        ));
    }

    fn wants_pictures(&self) -> bool {
        true
    }

    fn step_begins(&mut self, device: &str, world: &WorldView<'_>) {
        let before = self.last().and_then(|s| s.devices.get(device)).cloned();
        self.begun = world.devices.iter().find(|d| d.name == device).map(|d| {
            let memory = self.entries.entry(device.to_owned()).or_default();
            let hearth = world.hearth.borrow();
            let view = device_view(
                d,
                &hearth.state.mounts,
                &self.names,
                before.as_ref(),
                memory,
            );
            (device.to_owned(), view)
        });
    }

    #[allow(clippy::too_many_lines)] // one short arm per kind of event, in the order record.rs lists them
    fn event(&mut self, e: SimEvent, world: &WorldView<'_>) {
        if let SimEvent::Fault {
            device,
            fault: Fault::DbDeleted,
        } = &e
        {
            // A new database numbers its nodes afresh.
            self.entries.remove(device);
        }
        match e {
            SimEvent::Person { side, act, applied } => {
                let Some(act) = model_act(&act) else { return };
                self.push(
                    mt::Event::Person {
                        side: model_side(&side),
                        act,
                        applied,
                    },
                    world,
                );
            }
            SimEvent::Admin { op, .. } => {
                if let Some(a) = model_op(&op).and_then(|a| model_admin(&a)) {
                    self.push(mt::Event::Admin(a), world);
                }
            }
            SimEvent::Fault { device, fault } => {
                for f in model_faults(&fault).iter().filter_map(model_fault_op) {
                    let device = device.clone();
                    self.push(mt::Event::Fault { device, fault: f }, world);
                }
            }
            SimEvent::Confirm { device } => self.push(mt::Event::Confirm { device }, world),
            SimEvent::Remove { device, path } => {
                self.push(mt::Event::Remove { device, path }, world);
            }
            // The model's runner records it as the operator's restore at
            // that moment (docs/model.md, `restore-under-write`).
            // It lands inside the device's engine step, before the
            // request: the device is shown as the step found it (MI3),
            // never with what the step wrote after the request.
            SimEvent::RestoreUnderWrite { device, after } => {
                let stand_in = self.begun.clone().filter(|(on, _)| *on == device);
                self.push_at(
                    mt::Event::Admin(ms::AdminOp::Restore),
                    world,
                    Some(&after),
                    stand_in,
                    None,
                );
            }
            // A restore by hand is the model's `admin restore` where it
            // is made (`model_op`); its epochs change later, where the
            // guard finds it, and that moment is the model's own step
            // `admin restore-found` (the lead's ruling on MQ11). Found at
            // a request, it lands inside that device's engine step: the
            // device is shown as the step found it (MI3), as for a
            // restore under a write.
            SimEvent::RestoreFound { device, after } => {
                let stand_in = self
                    .begun
                    .clone()
                    .filter(|(on, _)| device.as_ref() == Some(on));
                self.push_at(
                    mt::Event::Admin(ms::AdminOp::RestoreFound),
                    world,
                    Some(&after),
                    stand_in,
                    None,
                );
            }
            SimEvent::Settled => self.push(mt::Event::Settled, world),
            SimEvent::Stuck { reason } => self.push(mt::Event::Stuck { reason }, world),
            SimEvent::Note { device, what } => self.push(
                mt::Event::Engine {
                    device,
                    action: mt::EngineAction::Note(what),
                },
                world,
            ),
            SimEvent::DiskRefused {
                device,
                path,
                reason,
            } => self.push(
                mt::Event::Engine {
                    device,
                    action: mt::EngineAction::DiskRefused { path, reason },
                },
                world,
            ),
            SimEvent::RootWent { device } => self.root_went(&device, world),
            SimEvent::Disk { device, what } => self.push(
                mt::Event::Engine {
                    device,
                    action: mt::EngineAction::Disk(what),
                },
                world,
            ),
            SimEvent::Died { device } => {
                self.begun = None;
                self.push(
                    mt::Event::Engine {
                        device,
                        action: mt::EngineAction::Died,
                    },
                    world,
                );
            }
            SimEvent::Request {
                device,
                logged,
                last,
            } => self.request_event(&device, &logged, last, world),
        }
    }
}

fn model_side(s: &Side) -> ms::Side {
    match s {
        Side::Web => ms::Side::Web,
        Side::Device(d) => ms::Side::Device(d.clone()),
    }
}

fn model_act(a: &Act) -> Option<ms::Act> {
    Some(match a.clone() {
        Act::Create { path, content } => ms::Act::Create { path, content },
        Act::Edit { path, content } => ms::Act::Edit { path, content },
        Act::Mkdir { path } => ms::Act::Mkdir { path },
        Act::Rename { from, to } => ms::Act::Rename { from, to },
        Act::Delete { path } => ms::Act::Delete { path },
        Act::Copy { from, to } => ms::Act::Copy { from, to },
        Act::Retype { path, content } => ms::Act::Retype { path, content },
        Act::Symlink { .. } | Act::Touch { .. } | Act::Restore { .. } => return None,
    })
}

fn model_admin(a: &Admin) -> Option<ms::AdminOp> {
    Some(match a.clone() {
        Admin::ShareArrive(path) => ms::AdminOp::ShareArrive { path },
        Admin::ShareLeave(path) => ms::AdminOp::ShareLeave { path },
        Admin::Restore => ms::AdminOp::Restore,
        Admin::Restart => ms::AdminOp::Restart,
        Admin::CursorExpire => ms::AdminOp::CursorExpire,
        Admin::EmptyTrash => ms::AdminOp::EmptyTrash,
        Admin::Refuse(path, code) => ms::AdminOp::Refuse {
            path,
            code: code.word().to_owned(),
        },
        Admin::BackendEdit(path, content) => ms::AdminOp::BackendEdit { path, content },
        Admin::BackendDelete(path) => ms::AdminOp::BackendDelete { path },
        Admin::BackendRetype(path, content) => ms::AdminOp::BackendRetype { path, content },
        // The model's words of its third review (contracts (o) and (p)).
        Admin::MountMove(mount, to) => ms::AdminOp::MountMove { mount, to },
        Admin::E2eeRequired(on) => ms::AdminOp::E2eeRequired { on },
        Admin::ShareTopRename(share, name) => ms::AdminOp::ShareTopRename { share, name },
        // The model's word since model-fix 3f54258 (docs/model-needs.md,
        // `admin share-perms`). Its parser refuses rights above its bits,
        // so a scenario `model_view` read has them in a byte.
        Admin::SharePerms(mount, bits) => ms::AdminOp::SharePerms {
            mount,
            perms: u8::try_from(bits).ok()?,
        },
        _ => return None,
    })
}

fn model_fault_op(f: &Fault) -> Option<ms::FaultOp> {
    Some(match f.clone() {
        Fault::Offline => ms::FaultOp::Offline,
        Fault::Online => ms::FaultOp::Online,
        Fault::NetworkChange => ms::FaultOp::NetworkChange,
        Fault::Drop(n) => ms::FaultOp::Drop(n),
        Fault::Stall(n) => ms::FaultOp::Stall(n),
        Fault::LoseAnswer(n) => ms::FaultOp::LoseAnswer(n),
        Fault::Crash(n) => ms::FaultOp::Crash(n),
        Fault::DiskFull(n) => ms::FaultOp::DiskFull(n),
        Fault::Deny(p) => ms::FaultOp::Deny(p),
        // The model's word since model-fix d4f7d64 (docs/model-needs.md):
        // a denial ends, by the scenario or at a settle.
        Fault::DenyEnd(p) => ms::FaultOp::DenyEnd(p),
        Fault::InUse(p) => ms::FaultOp::InUse(p),
        Fault::InUseEnd(p) => ms::FaultOp::InUseEnd(p),
        Fault::Skew(s) => ms::FaultOp::Skew(s),
        Fault::Corrupt(n) => ms::FaultOp::Corrupt(n),
        Fault::RootVanish => ms::FaultOp::RootVanish,
        // The model's words since model-fix 396aae3: the trace shows the
        // root going in an engine step of its own (`SimEvent::RootWent`),
        // and the program's write in the device's temporary places.
        Fault::RootVanishAt(n) => ms::FaultOp::RootVanishAt(n),
        Fault::EditAfterRename(n, c) => ms::FaultOp::EditAfterRename(n, c),
        Fault::RootBack => ms::FaultOp::RootBack,
        Fault::RootReplaced => ms::FaultOp::RootReplaced,
        Fault::DbDeleted => ms::FaultOp::DbDeleted,
        Fault::NoTrash => ms::FaultOp::NoTrash,
        Fault::RestoreUnderWrite => ms::FaultOp::RestoreUnderWrite,
        _ => return None,
    })
}

fn outcome(o: &Outcome) -> mt::Outcome {
    match o {
        Outcome::Done => mt::Outcome::Done,
        Outcome::Refused(s, c) => mt::Outcome::Refused(*s, contract_code(c)),
        Outcome::AnswerLost => mt::Outcome::AnswerLost,
        Outcome::Failed => mt::Outcome::Failed,
    }
}

/// `Precondition` -> `precondition` (the contract's words).
fn contract_code(debug: &str) -> String {
    let mut out = String::new();
    for (i, c) in debug.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// What one logged request is in the model's terms. A write that sends
/// content is two records: the write with its condition, and the upload.
fn request_kinds(l: &Logged, names: &Names) -> Vec<mt::RequestKind> {
    let path = l.path.clone().unwrap_or_default();
    let hash = l.content.map(|h| names.name(&h));
    let entry = l.entry.as_deref().and_then(entry_id);
    match (l.name, &l.write) {
        ("wait", _) => vec![mt::RequestKind::Wait],
        // `/sync/ack` (6.7): advice only, the model's own kind (R25).
        ("ack", _) => vec![mt::RequestKind::Ack],
        // A feed read answered names its mount and whether it reached the
        // last page (the model's 3.5 adopt check, E84, hears a mount's
        // paths only from such a read); one with no answer told nothing.
        ("changes" | "tree", _) if l.feed.is_some() => {
            let (mount, last_page) = l.feed.clone().unwrap_or_default();
            vec![mt::RequestKind::MountRead { mount, last_page }]
        }
        ("changes", _) => vec![mt::RequestKind::Changes],
        ("tree", _) => vec![mt::RequestKind::Tree],
        ("mounts", _) => vec![mt::RequestKind::Mounts],
        ("read", _) => match hash {
            Some(hash) => vec![mt::RequestKind::Download { path, entry, hash }],
            None => vec![mt::RequestKind::Other("read".into())],
        },
        (_, Some(w)) => {
            let op = match w {
                WriteFacts::CreateFile => mt::WriteOp::CreateFile,
                WriteFacts::Replace => mt::WriteOp::Replace,
                WriteFacts::Mkdir => mt::WriteOp::Mkdir,
                WriteFacts::Move(to) => mt::WriteOp::Move(to.clone()),
                WriteFacts::DeleteFile => mt::WriteOp::DeleteFile,
                WriteFacts::DeleteFolder => mt::WriteOp::DeleteFolder,
            };
            let condition = l.condition.as_ref().map(|c| match c {
                CondFacts::Version(h) => {
                    mt::Condition::Version(h.map_or_default(|h| names.name(&h)))
                }
                CondFacts::Absent => mt::Condition::Absent,
                CondFacts::UnchangedSince => mt::Condition::UnchangedSince,
                CondFacts::Seq => mt::Condition::Seq,
            });
            // The upload first: its checker compares with Hearth as it was
            // before the request (both records share the request's
            // outcome; the snapshot after them is the request's).
            let mut out = Vec::new();
            if let Some(hash) = hash
                && l.name != "copy"
                && matches!(w, WriteFacts::CreateFile | WriteFacts::Replace)
            {
                out.push(mt::RequestKind::Upload {
                    path: path.clone(),
                    entry,
                    hash,
                });
            }
            out.push(mt::RequestKind::Write(mt::Write {
                op,
                path,
                entry,
                condition,
                before: l.before.map(|h| names.name(&h)),
                epochs: l.epochs.clone(),
            }));
            out
        }
        (name, None) => vec![mt::RequestKind::Other(name.into())],
    }
}

/// Hearth's entry id as the model has it: the simulated server's ids are
/// its entry numbers written in decimal (`hearth::rid`).
fn entry_id(id: &str) -> Option<mt_tree::EntryId> {
    id.parse().ok()
}

/// A tree for a snapshot, shared with the one before when equal.
fn shared(before: Option<&mt::Shared>, tree: PathTree) -> mt::Shared {
    match before {
        Some(b) => mt::share(b, tree),
        None => mt::Shared::new(tree),
    }
}

/// The model's snapshot of the whole world. `previous` is the snapshot
/// before it, whose trees are handed on where nothing changed in them.
fn snapshot(
    world: &WorldView<'_>,
    h: &Picture,
    names: &Names,
    previous: Option<&mt::Snapshot>,
    entries: &mut EntryMemory,
) -> mt::Snapshot {
    let mut tree = PathTree {
        ids: h.ids.clone(),
        ..PathTree::default()
    };
    for (p, v) in &h.tree {
        let kind = match v {
            Some((hash, mtime)) => MKind::File {
                hash: names.name(hash),
                mtime: *mtime,
            },
            None => MKind::Folder,
        };
        tree.entries.insert(p.clone(), kind);
    }
    let mut server = mt::ServerView {
        tree: shared(previous.map(|p| &p.server.tree), tree),
        // The server's own record of what its writes put into each
        // entry's versions and trash (R52), never a mount's flag (R37).
        kept: h
            .kept
            .iter()
            .map(|(id, hashes)| (*id, hashes.iter().map(|x| names.name(x)).collect()))
            .collect(),
        mounts: BTreeMap::new(),
    };
    for m in &h.mounts {
        server.mounts.insert(
            m.path.clone(),
            mt::MountView {
                trash: m.trash,
                versions: m.versions,
                // The five rights bits of sync-api.md 5.2.
                perms: u8::try_from(m.perms & 0x1f).unwrap_or(0x1f),
                // The contract's word, as the mounts answer gives it.
                kind: m.kind.clone(),
                // Every mount's storage has an epoch (the server's
                // invariant); one per storage, and one storage per mount
                // here.
                epoch: h.epochs[&m.storage].clone(),
                // The mount's identity, as the mounts answer names it: its
                // `id`, `storage` and `root` together (sync-api 4, 6.6
                // rule 5). It stays when the mount's path changes or the
                // mount comes back.
                id: format!("{}|{}|{}", m.id, m.storage, m.root),
            },
        );
    }
    let time = h.time_us;
    let mut devices = BTreeMap::new();
    for d in &world.devices {
        let before = previous.and_then(|p| p.devices.get(d.name));
        let memory = entries.entry(d.name.to_owned()).or_default();
        devices.insert(
            d.name.to_owned(),
            device_view(d, &h.mounts, names, before, memory),
        );
    }
    mt::Snapshot {
        time,
        server,
        devices,
    }
}

/// One device in the model's words. `mounts` are Hearth's mounts (a
/// pause's crossings name each present one by its path there); `before` is
/// the device's view in the snapshot before, whose trees are handed on
/// where nothing changed in them; `memory` the entry ids its engine's
/// nodes last showed.
fn device_view(
    d: &crate::record::DeviceView<'_>,
    mounts: &[MountDef],
    names: &Names,
    before: Option<&mt::DeviceView>,
    memory: &mut BTreeMap<NodeId, mt_tree::EntryId>,
) -> mt::DeviceView {
    // The disk as the record shows it: at a moment inside the step when
    // a recorder is given one (another program's write splits the step,
    // `SimDisk::take_moment`), else as it stands.
    let (files, folders, trashed) = match d.moment {
        Some(m) => (m.files.clone(), m.folders.clone(), m.trashed),
        None => (d.disk.files(), d.disk.folders(), d.disk.trash().len()),
    };
    let (synced, remote_view, listed, paused) = match d.obs {
        Some(obs) => from_observation(obs, d.disk, &files, names, memory),
        None => Default::default(),
    };
    let local_view = d.obs.map_or_default(|o| local_tree(o, names));
    // Every content under `.hearthsync/recovered/` (R52: the one place
    // of the engine's own that keeps a content). Saved or not: after a
    // lost database the engine cannot tell its own download stub from a
    // person's file, and keeps either (the lead's ruling MQ9).
    let recovered: std::collections::BTreeSet<mt_tree::Hash> = files
        .iter()
        .filter(|f| in_recovered(&f.path))
        .map(|f| names.name(&f.hash))
        .collect();
    mt::DeviceView {
        tree: shared(
            before.map(|b| &b.tree),
            disk_tree(d.disk, d.obs, &files, &folders, names),
        ),
        // The temporary places while an operation of the journal names
        // them (R24; docs/model-needs.md), saved content only: a file the
        // engine made for itself there and that was never at a real name
        // (a download in progress, empty when it begins) is nobody's
        // saved bytes (plan section 2; the rule the world's I1 uses,
        // `holds_saved_content`).
        // And a program's write into a file there during the step being
        // recorded, though the step took the file back to its name before
        // it ended (docs/model-needs.md, `edit-after-rename`).
        temporary: files
            .iter()
            .filter(|f| {
                (in_tmp(&f.path) || is_temp_name(&f.path))
                    && named_by_journal(&f.path, d.obs)
                    && holds_saved_content(d.disk, f)
            })
            .map(|f| names.name(&f.hash))
            .chain(d.written_under_temporary.iter().map(|h| names.name(h)))
            .collect(),
        recovered,
        // The computer's trash (R52): what entered it from this root, by
        // the original path it records and the content, read from the
        // simulated disk (never emptied, as the trace asks).
        trash: d.disk.trash()[..trashed]
            .iter()
            .map(|t| (t.original.display(), names.name(&t.hash)))
            .collect(),
        listed,
        synced: shared(before.map(|b| &b.synced), synced),
        remote_view: shared(before.map(|b| &b.remote_view), remote_view),
        local_view: shared(before.map(|b| &b.local_view), local_view),
        root: match d.disk.root_state() {
            RootState::Present => mt::RootState::Present,
            // The model has no word for another volume; such a scenario
            // is not judged by it (`no_words`).
            RootState::Missing | RootState::OtherVolume => mt::RootState::Missing,
            RootState::Replaced => mt::RootState::Replaced,
        },
        online: d.online,
        paused,
        pause_crossings: Some(d.obs.map_or_default(|o| pause_crossings(o, mounts))),
        // The machine's time on over its boots (docs/model-needs.md,
        // `on_time`): R1's quiet day, time off left out.
        on_time: Some(d.on_time_us),
    }
}

/// The crossings the engine's mass-change pause names, in the model's
/// words (docs/model-needs.md, `devices[name].pause_crossings`; the
/// lead's MR2): one per mount and side of `Observation::mass_change`,
/// which is the view of `PauseReason::MassChange` while that pause stands
/// and none otherwise, so the list is empty exactly while no such pause
/// stands. It is read from the same observation as `paused`, so the two
/// never part; the confirmation the runner gives (`Run::answer_pause`)
/// approves that view's token.
///
/// - The side: the engine's `Local` is the model's `device`, `Remote` its
///   `hearth`.
/// - The mount: its path on Hearth now (`""` is home), by the mount's id.
///   A mount Hearth no longer has (a share that left) has no path there
///   and is named `<mount ID is not on Hearth>`, which is no path: the
///   model's own count has nothing under it, so such a crossing is judged
///   by the model's rule on a crossing with no count of its own and never
///   passes for home's or another mount's.
/// - The items: NOT every item the engine counted. They are the engine's
///   `examples`, the first paths it counted, ten at most a crossing; the
///   observation offers no more, and it is not to be widened for this
///   (the lead, 2026-12-04). The model judges by the side and the mount
///   and takes the items as examples (its own counts say which items).
fn pause_crossings(obs: &Observation, mounts: &[MountDef]) -> Vec<mt::Crossing> {
    let Some(pause) = &obs.mass_change else {
        return Vec::new();
    };
    pause
        .items
        .iter()
        .map(|i| mt::Crossing {
            side: match i.side {
                TreeSide::Local => "device",
                TreeSide::Remote => "hearth",
            }
            .to_owned(),
            mount: mounts
                .iter()
                .find(|m| m.present && m.id == i.mount.0)
                .map_or_else(
                    || format!("<mount {} is not on Hearth>", i.mount.0),
                    |m| m.path.clone(),
                ),
            items: i.examples.iter().cloned().collect(),
        })
        .collect()
}

/// The synced folder as a person lists it: names as on disk, without the
/// engine's own folder and temp names. A person's own item at an engine
/// name is the person's, not the engine's, and is shown, unless an
/// operation of the journal names its path (docs/model-needs.md,
/// `devices[d].tree`; the lead's ruling MQ5). Names that are not UTF-8
/// are shown lossily (the model only compares them with listings).
fn disk_tree(
    disk: &SimDisk,
    obs: Option<&Observation>,
    files: &[DiskFile],
    folders: &[LocalPath],
    names: &Names,
) -> PathTree {
    let shown = |p: &LocalPath| {
        // With no observation (a dead process) there is no journal to
        // name it: it is shown.
        !engine_path(p)
            || (disk.persons_at_engine_name(p)
                && !obs.is_some_and(|o| named_by_journal(p, Some(o))))
    };
    let mut t = PathTree::default();
    for f in files.iter().filter(|f| shown(&f.path)) {
        t.entries.insert(
            f.path.display(),
            MKind::File {
                hash: names.name(&f.hash),
                mtime: f.mtime_ns / 1000,
            },
        );
    }
    for p in folders.iter().filter(|p| shown(p)) {
        t.entries.insert(p.display(), MKind::Folder);
    }
    t
}

/// The engine's local tree (docs/model-needs.md, `devices[d].local_view`:
/// "what it last saw on disk"), by path under the sync root as the
/// engine's local picture names it, without ids: every node that has a
/// local picture whose parents reach the root (`NodeView::local_path`),
/// the root itself left out. A file's content is the hash the engine
/// recorded (empty while it has none yet), its time the one it read.
/// Read from the engine's documented observation as its state database
/// holds it at the end of the step, never from the disk.
fn local_tree(obs: &Observation, names: &Names) -> PathTree {
    let mut t = PathTree::default();
    for n in &obs.nodes {
        let (Some(l), Some(path)) = (&n.local, &n.local_path) else {
            continue;
        };
        if path.0.is_empty() {
            continue;
        }
        let kind = match l.kind {
            CoreKind::File => MKind::File {
                hash: l.hash.map_or_default(|h| names.name(&h)),
                mtime: l.mtime_ns / 1000,
            },
            CoreKind::Folder => MKind::Folder,
        };
        t.entries.insert(path.display(), kind);
    }
    t
}

/// What the model takes from the engine's observation.
type Observed = (
    PathTree,
    PathTree,
    BTreeMap<mt::ListedAt, String>,
    Option<String>,
);

/// The engine's synced tree, its view of Hearth, its listings and its
/// pause, from its observation (docs/model-needs.md, "Filling it from the
/// engine").
fn from_observation(
    obs: &Observation,
    disk: &SimDisk,
    files: &[DiskFile],
    names: &Names,
    memory: &mut BTreeMap<NodeId, mt_tree::EntryId>,
) -> Observed {
    let file = |hash: Option<Hash>, mtime: i64| MKind::File {
        hash: hash.map_or_default(|h| names.name(&h)),
        mtime,
    };
    let by_id: BTreeMap<_, _> = obs.nodes.iter().map(|n| (n.node, n)).collect();
    let roots: BTreeMap<_, _> = obs
        .mounts
        .iter()
        .map(|m| (m.root_node, m.local_path.join("/")))
        .collect();
    // Every node that shows Hearth's entry now is remembered with it
    // first, so a base row whose node lost its remote picture in this
    // very observation still names its entry.
    for n in &obs.nodes {
        if let Some(id) = n.remote.as_ref().and_then(|r| entry_id(&r.id.0)) {
            memory.insert(n.node, id);
        }
    }
    let (mut synced, mut remote_view) = (PathTree::default(), PathTree::default());
    // Each synced path written so far, with whether its node's entry has
    // left Hearth (no remote picture): see the rows below.
    let mut departed_at: BTreeMap<String, bool> = BTreeMap::new();
    for n in &obs.nodes {
        if let Some(rp) = &n.remote_path
            && let Some(r) = &n.remote
            && r.parent.is_some()
        {
            let kind = match r.kind {
                CoreKind::File => file(r.hash, r.mtime_us),
                CoreKind::Folder => MKind::Folder,
            };
            let path = rp.join("/");
            if let Some(id) = entry_id(&r.id.0) {
                remote_view.ids.insert(path.clone(), id);
            }
            remote_view.entries.insert(path, kind);
        }
        if let Some(s) = &n.synced
            && !roots.contains_key(&n.node)
            && let Some(path) = synced_path(n, &by_id, &roots)
        {
            // Two nodes may hold a base at one path for a while: the node
            // of an entry Hearth deleted or retyped, whose content the
            // person moved away on the device before the removal came,
            // and the node of Hearth's new item at that path, made on the
            // device first (quick 20258, 20335). A path tree holds one
            // row per path, and the row kept is the departed node's: it
            // is the synced record of a content still on the device,
            // which I1 and I2 judge its removal by (the entry whose kept
            // contents count; "recorded as synced"). The new item's row
            // shows once that removal has dropped the old base. Which
            // node the observation lists first is no reason for either.
            // The same from the device's side (quick 21099 on 0a9c495):
            // the person made a synced file a folder, the new folder is
            // made on Hearth and gets its base while the file's delete
            // still waits (another device had moved the entry, so the
            // first delete was refused). The row kept is again the
            // leaving node's, the file's: the synced record of the
            // content its delete takes from Hearth, which I3 judges that
            // request by.
            let departed = n.remote.is_none() || n.local.is_none();
            if departed_at.get(&path).is_some_and(|was| *was && !departed) {
                continue;
            }
            departed_at.insert(path.clone(), departed);
            let kind = match s.kind {
                CoreKind::File => file(s.hash, 0),
                CoreKind::Folder => MKind::Folder,
            };
            match memory.get(&n.node) {
                Some(id) => synced.ids.insert(path.clone(), *id),
                None => synced.ids.remove(&path),
            };
            synced.entries.insert(path, kind);
        }
    }
    // A mount's folder is part of the synced tree once the mount is
    // followed (its root has a base), with its root entry's id.
    for m in &obs.mounts {
        let path = m.local_path.join("/");
        if !path.is_empty() && by_id.get(&m.root_node).is_some_and(|n| n.synced.is_some()) {
            if let Some(id) = memory.get(&m.root_node) {
                synced.ids.insert(path.clone(), *id);
            }
            synced.entries.insert(path, MKind::Folder);
        }
    }
    let mut listed = BTreeMap::new();
    for p in &obs.problems {
        let node = p.node.and_then(|id| by_id.get(&id).copied());
        list_one(&mut listed, p, node, disk, files, names);
    }
    let paused = crate::run::paused_word(obs).map(str::to_owned);
    (synced, remote_view, listed, paused)
}

/// A node's path in the synced tree: the base's names up its parents to
/// its mount's folder; none when the chain does not reach a mount.
fn synced_path(
    n: &NodeView,
    by_id: &BTreeMap<NodeId, &NodeView>,
    roots: &BTreeMap<NodeId, String>,
) -> Option<String> {
    let mut parts = Vec::new();
    let mut cur = Some(n);
    // A chain longer than the tree is a cycle: no path.
    for _ in 0..=by_id.len() {
        let x = cur?;
        if let Some(root) = roots.get(&x.node) {
            if !root.is_empty() {
                parts.push(root.clone());
            }
            parts.reverse();
            return (!parts.is_empty()).then(|| parts.join("/"));
        }
        parts.push(x.synced.as_ref()?.name.clone());
        cur = x
            .synced
            .as_ref()?
            .parent
            .and_then(|p| by_id.get(&p).copied());
    }
    None
}

/// One listing of the engine as the model's: each item on its side
/// (docs/model-needs.md, "Listing reason codes" and "One item under two
/// paths").
fn list_one(
    listed: &mut BTreeMap<mt::ListedAt, String>,
    p: &ProblemView,
    node: Option<&NodeView>,
    disk: &SimDisk,
    files: &[DiskFile],
    names: &Names,
) {
    let local = node.and_then(|n| n.local_path.as_ref().map(LocalPath::display));
    let remote = node.and_then(|n| n.remote_path.as_ref().map(|rp| rp.join("/")));
    // A content found in the temporary places with nothing naming it,
    // put in `recovered/`: listed by what it holds (R24 (e)).
    if p.kind == ProblemKind::Recovered {
        let at = local.as_deref().unwrap_or(p.path.as_str());
        if let Some(f) = files.iter().find(|f| f.path.display() == at) {
            listed.insert(
                mt::ListedAt::Recovered(names.name(&f.hash)),
                "recovered".into(),
            );
        } else {
            listed.insert(mt::ListedAt::Device(at.to_owned()), "recovered".into());
        }
        return;
    }
    let name_of = |path: &str| path.rsplit('/').next().unwrap_or("").to_owned();
    let at_root = |path: &str| !path.contains('/');
    // The lead's ruling of 2026-12-02: a mount whose folder the person
    // removed is listed on Hearth's side, at the mount root's place
    // wherever Hearth moves it, whatever the person has put on the device
    // at the place since (that is the person's own, `mount_place_taken`).
    if p.kind == ProblemKind::MountRootMissing {
        let at = remote.unwrap_or_else(|| p.path.clone());
        let code = listing_code(p, &name_of(&at), at_root(&at), node, disk.kind());
        listed.insert(mt::ListedAt::Hearth(at), code);
        return;
    }
    match (local, remote) {
        // One item under two paths: the reason on the side where the
        // obstacle is, the pointer on the other.
        (Some(l), Some(r)) if l != r => {
            let on_device = matches!(
                p.kind,
                ProblemKind::NameRefused
                    | ProblemKind::ReadOnly
                    | ProblemKind::Denied
                    | ProblemKind::InUse
            );
            // For a name the device cannot hold, the part of Hearth's
            // path it cannot hold (`unholdable_part`).
            let (reason_name, top) = if on_device {
                (name_of(&l), at_root(&l))
            } else if p.kind == ProblemKind::NameNotHoldable {
                (unholdable_part(&r, disk.kind()), at_root(&r))
            } else {
                (name_of(&r), at_root(&r))
            };
            let code = listing_code(p, &reason_name, top, node, disk.kind());
            if on_device {
                listed.insert(mt::ListedAt::Hearth(r), format!("other_name:{l}"));
                listed.insert(mt::ListedAt::Device(l), code);
            } else {
                listed.insert(mt::ListedAt::Device(l), format!("other_name:{r}"));
                listed.insert(mt::ListedAt::Hearth(r), code);
            }
        }
        (l, r) => {
            // A name this device cannot hold, or one of the engine's
            // own, is Hearth's item; everything else is the device's
            // where the device has it. A listing with no node is of a
            // path on the device (`Subject::Path`, a local path: the
            // observation's `ProblemView::path`), so it is the device's
            // (quick 113: a spelling Hearth's NFC makes one with another,
            // listed `name_clash` by its device path, was read as Hearth's
            // item).
            let hearth_side =
                p.kind == ProblemKind::NameNotHoldable || (l.is_none() && node.is_some());
            let path =
                if hearth_side { r.or(l) } else { l.or(r) }.unwrap_or_else(|| p.path.clone());
            // The name the device cannot hold: the item's own, or, for an
            // item Hearth moved into a folder the volume cannot hold (the
            // lead's ruling on quick 20983), that folder's.
            let name = if p.kind == ProblemKind::NameNotHoldable {
                unholdable_part(&path, disk.kind())
            } else {
                name_of(&path)
            };
            let code = listing_code(p, &name, at_root(&path), node, disk.kind());
            let at = if hearth_side && p.kind != ProblemKind::NameRefused {
                mt::ListedAt::Hearth(path)
            } else {
                mt::ListedAt::Device(path)
            };
            listed.insert(at, code);
        }
    }
}

/// The word a listing's reason begins with, where the engine's
/// observation documents one (docs/observation.md: "it begins with the
/// ruling's word where one names it"). The one thing read from the
/// engine's words: the word is the engine's own account of which case of
/// its kind this is, which the adapter otherwise had to work out for it.
fn leading_word(reason: &str) -> &str {
    reason
        .split(|c: char| !(c.is_ascii_lowercase() || c == '_'))
        .next()
        .unwrap_or_default()
}

/// The model's reason code for a problem (docs/model-needs.md, the table,
/// which asks the adapter for this mapping by `ProblemKind`).
///
/// Where the engine's reason begins with a documented word that is one of
/// the model's codes (`engine_name`, `read_only_edit`, `read_only_move`,
/// `read_only_create`), the code is that word: the engine's own. Where
/// the model's code says more than the kind and the engine gives no word
/// (which Windows rule, which of Hearth's name rules), the rest is worked out here from the
/// world: the name, the volume and the node's pictures. What that cannot
/// check is
/// that the engine's reason is the right one of its kind:
/// docs/sim-findings.md, O1.
fn listing_code(
    p: &ProblemView,
    name: &str,
    at_root: bool,
    node: Option<&NodeView>,
    volume: VolumeKind,
) -> String {
    let word = leading_word(&p.reason);
    // The lead's ruling of 2026-12-02: a mount's folder the person moved
    // is the device's end of a pair whose Hearth end, the mount's root,
    // is listed `mount_root`, the contract's own word (sync-api 5.2); the
    // engine names it by that word.
    if word == "mount_root" {
        return word.to_owned();
    }
    match p.kind {
        ProblemKind::NameNotHoldable => {
            if word == "engine_name"
                || hearth_sync_core::names::is_engine_name(name, at_root, &volume.rules())
            {
                "engine_name".into()
            } else {
                format!("device_refused:{}", device_reason(name, volume))
            }
        }
        // Hearth judges a name in NFC (sync-api 13: the engine sends NFC,
        // the doors normalise), so the reason is the NFC name's: a device's
        // NFD name too long is `too_long`, never `not_nfc` (the simulator's
        // MR16, which was this adapter's).
        ProblemKind::NameRefused => {
            let nfc: String = unicode_normalization::UnicodeNormalization::nfc(name).collect();
            format!("name_refused:{}", name_refusal(&nfc).unwrap_or("unknown"))
        }
        ProblemKind::NameClash => "name_clash".into(),
        ProblemKind::ReadOnly => {
            if matches!(
                word,
                "read_only_edit" | "read_only_move" | "read_only_create"
            ) {
                return word.to_owned();
            }
            let code = match node {
                Some(n) if n.remote.is_none() => "read_only_create",
                Some(n)
                    if n.local.as_ref().and_then(|l| l.hash)
                        != n.synced.as_ref().and_then(|s| s.hash) =>
                {
                    "read_only_edit"
                }
                _ => "read_only_move",
            };
            code.into()
        }
        ProblemKind::Locked => "refused:locked".into(),
        ProblemKind::Quota => "refused:quota".into(),
        ProblemKind::Infected => "refused:virus".into(),
        // "Hearth refused for another reason (its code is in the text)":
        // the device's own refusal is `Denied` since core-fix b160360.
        ProblemKind::Refused => "refused:forbidden".into(),
        // Contract (p): a reason of its own (docs/model-needs.md).
        ProblemKind::E2eeRequired => "e2ee_required".into(),
        ProblemKind::Denied => "denied".into(),
        ProblemKind::InUse => "in_use".into(),
        ProblemKind::ScanUnavailable => "refused:scan_unavailable".into(),
        ProblemKind::HoldsListed => "holds_listed".into(),
        ProblemKind::MountGone => "no_longer_shared".into(),
        ProblemKind::KeptForIgnored => "kept_for_ignored".into(),
        // The lead's ruling on E49 (core-fix 81d155f): a folder of the
        // person's own at a mount's place, and the mount.
        ProblemKind::MountPlaceTaken => "mount_place_taken".into(),
        // The lead's ruling of 2026-12-02: the mount whose folder the
        // device's person deleted or made a file.
        ProblemKind::MountRootMissing => "mount_root_missing".into(),
        ProblemKind::Recovered => "recovered".into(),
        ProblemKind::NoTrash => "no_trash".into(),
        ProblemKind::SwapInterrupted => "swap_interrupted".into(),
        ProblemKind::HashMismatch => "transient:hash_mismatch".into(),
        ProblemKind::StillChanging => "transient:still_changing".into(),
        // Kinds the model has no code for: reported as they are, unknown
        // to it.
        other => format!("{other:?}").to_lowercase(),
    }
}

/// The part of a Hearth path the volume cannot hold, for the reason of a
/// `device_refused` listing: the item's own name where the volume cannot
/// hold it (or holds it, as an engine name is), else the first folder
/// above it that the volume cannot hold. The adapter gave the item's own
/// name always, and a holdable one fell through to `device_too_long`
/// (quick 20983 on model-fix 76e2486: `what?/f8.txt` was reported to the
/// model as too long).
fn unholdable_part(path: &str, volume: VolumeKind) -> String {
    let own = path.rsplit('/').next().unwrap_or("").to_owned();
    if volume.holds(own.as_bytes())
        && let Some(above) = path.split('/').find(|part| !volume.holds(part.as_bytes()))
    {
        return above.to_owned();
    }
    own
}

/// Which of the device refusals of docs/model-needs.md a name meets.
fn device_reason(name: &str, volume: VolumeKind) -> &'static str {
    if name
        .chars()
        .any(|c| (c as u32) < 32 || "<>:\"\\|?*".contains(c))
    {
        "windows_character"
    } else if name.ends_with('.') || name.ends_with(' ') {
        "windows_trailing"
    } else if !volume.holds(name.as_bytes())
        && name.encode_utf16().count() <= 255
        && name.len() <= 255
    {
        "windows_reserved"
    } else {
        "device_too_long"
    }
}

#[cfg(test)]
mod tests {

    //! The adapter's own promises to the model (docs/model-needs.md): a
    //! request judged against the device as its step found it, a death as
    //! a step of its device, and Hearth's entry ids in every tree that
    //! carries them.

    use std::fmt::Write as _;

    use super::*;

    fn recorded(ops: &str) -> mt::Trace {
        recorded_with("", ops)
    }

    /// As `recorded`, with more lines of the scenario's head (`mounts`,
    /// each ending in a newline).
    fn recorded_with(mounts: &str, ops: &str) -> mt::Trace {
        let sc = Scenario::parse(&format!(
            "{}\nseed 3\ndevice \"Lap\" ext4 +0\n{mounts}---\n{ops}",
            crate::scenario::HEADER
        ))
        .expect("the test's scenario parses");
        let ModelView::Reads(m) = model_view(&sc) else {
            panic!("the model reads the test's scenario")
        };
        let mut rec = TraceRecorder::new(m, Names::of(&sc));
        let report = run(&sc, &RunConfig::named(), &mut rec);
        assert!(!report.failed(), "{}", report.summary(5));
        rec.finish()
    }

    fn view_with_synced(path: &str) -> mt::DeviceView {
        let mut t = PathTree::default();
        t.entries.insert(path.to_owned(), MKind::Folder);
        mt::DeviceView {
            synced: mt::Shared::new(t),
            ..mt::DeviceView::default()
        }
    }

    /// The reason of a `device_refused` listing is that of the part the
    /// volume cannot hold: the item's own name, or the folder above it
    /// (quick 20983: `what?/f8.txt` on fat is `windows_character`, not
    /// `device_too_long`).
    #[test]
    fn a_device_refusal_names_the_part_the_volume_cannot_hold() {
        let fat = VolumeKind::Fat;
        let reason = |path: &str| super::device_reason(&super::unholdable_part(path, fat), fat);
        assert_eq!(reason("what?/f8.txt"), "windows_character");
        assert_eq!(reason("d/a<b"), "windows_character");
        assert_eq!(reason("what?/a<b"), "windows_character");
        assert_eq!(super::unholdable_part("what?/a<b", fat), "a<b");
    }

    /// `Step::held` is the device as the step found it, and only where
    /// the snapshot before the request no longer shows that.
    #[test]
    fn a_request_is_held_to_the_device_as_its_step_found_it() {
        let sc = Scenario::parse(&format!(
            "{}\nseed 3\ndevice \"Lap\" ext4 +0\n---\nsettle\n",
            crate::scenario::HEADER
        ))
        .expect("parses");
        let ModelView::Reads(m) = model_view(&sc) else {
            panic!()
        };
        let mut rec = TraceRecorder::new(m, Names::of(&sc));
        let mut start = mt::Snapshot::default();
        start.devices.insert("Lap".into(), view_with_synced("a"));
        rec.start = Some(start);
        rec.begun = Some(("Lap".into(), view_with_synced("a")));
        assert!(
            rec.held_for("Lap").is_none(),
            "the snapshot before shows it"
        );
        rec.begun = Some(("Lap".into(), view_with_synced("b")));
        let held = rec
            .held_for("Lap")
            .expect("the step wrote before its request");
        assert!(held.synced.entries.contains_key("b"));
        assert!(rec.held_for("Desk").is_none(), "another device's step");
    }

    /// A restore by hand is the model's `admin restore` where it is made,
    /// and the guard's finding of it, later, is the model's own step
    /// `admin restore-found` with the renewed epochs (the lead's ruling on
    /// MQ11); the model judges the run and finds nothing.
    #[test]
    fn a_restore_by_hand_and_its_finding_are_the_models_two_steps() {
        let sc = Scenario::parse(&format!(
            "{}\nseed 3\ndevice \"Lap\" ext4 +0\n---\n\
             web create \"old.txt\" c1\nsettle\n\"Lap\" create \"since.txt\" c3\nrun 60\n\
             admin restore-by-hand\n\"Lap\" edit \"since.txt\" c5\nsettle\n",
            crate::scenario::HEADER
        ))
        .expect("parses");
        let ModelView::Reads(m) = model_view(&sc) else {
            panic!("the model reads a restore by hand")
        };
        let mut rec = TraceRecorder::new(m, Names::of(&sc));
        let report = run(&sc, &RunConfig::named(), &mut rec);
        assert!(!report.failed(), "{}", report.summary(5));
        let trace = rec.finish();
        let admin = |op: &ms::AdminOp| {
            trace
                .steps
                .iter()
                .position(|s| matches!(&s.event, mt::Event::Admin(a) if a == op))
        };
        let made = admin(&ms::AdminOp::Restore).expect("the restore is a step");
        let found = admin(&ms::AdminOp::RestoreFound).expect("its finding is a step");
        assert!(made < found, "found after it was made");
        let epochs = |i: usize| -> Vec<String> {
            trace.steps[i]
                .after
                .server
                .mounts
                .values()
                .map(|v| v.epoch.clone())
                .collect()
        };
        assert_eq!(epochs(made), epochs(found - 1), "unchanged until found");
        assert_ne!(epochs(found - 1), epochs(found), "renewed when found");
        let r = judged_run(&sc, &RunConfig::named());
        assert_eq!(r.model_judged, Some(true));
        assert!(!r.failed(), "{}", r.summary(5));
    }

    /// An upload that sends its bytes and then writes is judged clean by
    /// the model: the `Upload` step shows Hearth as before the write (the
    /// request's own picture), the `Write` step the file made; and a
    /// second device's edit goes up as a replace of the entry the first
    /// one made.
    #[test]
    fn a_plain_upload_and_replace_pass_the_model() {
        let sc = Scenario::parse(&format!(
            "{}\nseed 3\ndevice \"Lap\" ext4 +0\ndevice \"Desk\" ntfs +0\n---\n\
             \"Lap\" create \"a\" c1\nweb mkdir \"D\"\nsettle\n\"Desk\" edit \"a\" c2\nsettle\n",
            crate::scenario::HEADER
        ))
        .expect("parses");
        let r = judged_run(&sc, &RunConfig::named());
        assert_eq!(r.model_judged, Some(true));
        assert!(!r.failed(), "{}", r.summary(5));
    }

    /// The settled point comes before the quiet steps that follow it: the
    /// wait of those steps is recorded after `Settled` (quick seed 148: a
    /// power cut in the quiet steps was before the settled point in the
    /// trace, so the restart's hello was judged as a settled engine's).
    #[test]
    fn the_quiet_steps_follow_the_settled_point() {
        let trace = recorded("\"Lap\" create \"a\" c1\nsettle\n");
        let settled = trace
            .steps
            .iter()
            .position(|s| matches!(s.event, mt::Event::Settled))
            .expect("settled");
        let waits_after = trace.steps[settled..].iter().any(|s| {
            matches!(
                &s.event,
                mt::Event::Engine {
                    action: mt::EngineAction::Request(mt::Request {
                        kind: mt::RequestKind::Wait,
                        ..
                    }),
                    ..
                }
            )
        });
        assert!(waits_after, "the quiet steps' wait is after Settled");
    }

    /// A feed read answered is the model's `MountRead`, naming the mount
    /// by its identity and whether the answer was the last page: the 3.5
    /// adopt check (E84) hears a mount's paths only from such a read.
    /// Before, every feed read was a bare `Changes` or `Tree`, and the
    /// check judged nothing in the simulator's runs.
    #[test]
    fn a_feed_read_names_its_mount_and_last_page() {
        let trace = recorded("web create \"a\" c1\nsettle\n");
        let reads: Vec<(String, bool)> = trace
            .steps
            .iter()
            .filter_map(|s| match &s.event {
                mt::Event::Engine {
                    action:
                        mt::EngineAction::Request(mt::Request {
                            kind: mt::RequestKind::MountRead { mount, last_page },
                            ..
                        }),
                    ..
                } => Some((mount.clone(), *last_page)),
                _ => None,
            })
            .collect();
        assert!(
            reads
                .iter()
                .any(|(m, last)| m.starts_with("home|") && *last),
            "a last page of home's feed read: {reads:?}"
        );
    }

    /// A crash is recorded as `Died`, a step of its device's engine. The
    /// fault is armed before the act, so the engine's next disk call (its
    /// look at the new file) meets it however many steps the seed puts
    /// between the ops; armed after it, an engine that finished the
    /// upload first made no disk call again and the crash never came.
    #[test]
    fn a_death_is_a_step_of_its_device() {
        let trace =
            recorded("settle\nfault \"Lap\" crash 1\n\"Lap\" create \"a\" c1\nrun 10\nsettle\n");
        let died = trace.steps.iter().filter(|s| {
            matches!(&s.event, mt::Event::Engine { device, action: mt::EngineAction::Died } if device == "Lap")
        });
        assert_eq!(died.count(), 1);
    }

    /// `fault restore-under-write` (contract (l)): the operator's restore
    /// is recorded just before the write it landed under, with the new
    /// epoch in that snapshot's mounts, and the request it landed under
    /// is refused 412 `epoch` (E30).
    #[test]
    fn a_restore_under_a_write_comes_just_before_that_write() {
        let trace = recorded(
            "web create \"f.txt\" c1\nsettle\nfault \"Lap\" restore-under-write\n\"Lap\" edit \"f.txt\" c2\nconfirm \"Lap\"\nsettle\n",
        );
        let at = trace
            .steps
            .iter()
            .position(|s| matches!(s.event, mt::Event::Admin(ms::AdminOp::Restore)))
            .expect("the restore is recorded");
        let next = &trace.steps[at + 1];
        // The request it landed under: a write, or here an upload
        // session's start (the content is larger than one request),
        // refused for its epochs either way.
        assert!(
            matches!(&next.event, mt::Event::Engine { device, action: mt::EngineAction::Request(r) }
                if device == "Lap" && r.outcome == mt::Outcome::Refused(412, "epoch".into())),
            "{:?}",
            next.event
        );
        let epoch = |i: usize| trace.steps[i].after.server.mounts[""].epoch.clone();
        assert_ne!(epoch(at), epoch(at - 1), "a restore gives a new epoch");
    }

    /// The runner's rule of docs/model-needs.md for a root that goes
    /// inside a step (`root-vanish-at`, model-fix 396aae3): the step in
    /// which it went begins with the root present, ends with it missing
    /// and sends no request; the engine's local picture is in the trace
    /// (`local_view`), whole at the step the root went in, which the
    /// model's I6 judges.
    #[test]
    fn a_root_that_goes_inside_a_step_goes_in_a_step_of_its_own() {
        let trace = recorded(
            "web mkdir \"d1\"\nweb create \"d1/a.txt\" c1\nweb create \"c.txt\" c3\nsettle\n\
             fault \"Lap\" root-vanish-at 6\nfault \"Lap\" watcher-overflow\nrun 40\n\
             fault \"Lap\" root-back\nsettle\n",
        );
        let went: Vec<usize> = (0..trace.steps.len())
            .filter(|&i| {
                trace
                    .before(i)
                    .device("Lap")
                    .is_some_and(|b| b.root == mt::RootState::Present)
                    && trace.steps[i]
                        .after
                        .device("Lap")
                        .is_some_and(|a| a.root == mt::RootState::Missing)
            })
            .collect();
        assert_eq!(went.len(), 1, "the root goes once");
        let step = &trace.steps[went[0]];
        assert!(
            matches!(&step.event, mt::Event::Engine { device, action }
                if device == "Lap" && !matches!(action, mt::EngineAction::Request(_))),
            "{:?}",
            step.event
        );
        let local = &step.after.devices["Lap"].local_view;
        for p in ["d1", "d1/a.txt", "c.txt"] {
            assert!(local.get(p).is_some(), "{p} in the engine's local picture");
        }
        assert_eq!(hearth_sync_model::check::check_root_goes_alone(&trace), []);
        assert_eq!(hearth_sync_model::check::check_local_picture(&trace), []);
    }

    /// The second rule (docs/model-needs.md, `edit-after-rename`): a
    /// program's write into a file under the engine's temporary name
    /// shows in the device's temporary places at the step it happened
    /// in, though that step put the file back at its name; the model
    /// counts it as the person's content from there.
    #[test]
    fn a_programs_write_under_the_temporary_name_shows_there() {
        let trace = recorded(
            "web create \"f.txt\" c1\nsettle\nfault \"Lap\" edit-after-rename 1 c2\n\
             web delete \"f.txt\"\nsettle\n",
        );
        let shown = trace.steps.iter().position(|s| {
            matches!(&s.event, mt::Event::Engine { device, .. } if device == "Lap")
                && s.after.devices["Lap"].temporary.contains("c2")
        });
        let shown = shown.expect("the write shows under the temporary name");
        let next = trace.steps[shown + 1..]
            .iter()
            .find(|s| matches!(&s.event, mt::Event::Engine { device, .. } if device == "Lap"))
            .expect("a later step of the engine");
        assert!(
            !next.after.devices["Lap"].temporary.contains("c2"),
            "shown once"
        );
        assert_eq!(
            hearth_sync_model::check::check_edit_under_temporary(&trace),
            []
        );
    }

    /// A program's write under the temporary name of a download's swap
    /// splits the engine step it falls in (quick 7015, 20139, 20383):
    /// the download put in place and the conflict copy of the program's
    /// content are two records, one visible change each
    /// (docs/model-needs.md), not one record of both.
    #[test]
    fn a_programs_write_inside_a_downloads_swap_splits_its_step() {
        let trace = recorded(
            "web create \"f.txt\" c1\nsettle\nfault \"Lap\" edit-after-rename 1 c2\n\
             web edit \"f.txt\" c3\nsettle\n",
        );
        assert!(
            trace
                .steps
                .iter()
                .any(|s| s.after.devices["Lap"].temporary.contains("c2")),
            "the program's write happens and shows under the temporary name"
        );
        assert_eq!(
            hearth_sync_model::check::check_one_disk_change_per_step(&trace),
            []
        );
    }

    /// A file the backend retypes into a folder while the device's person
    /// renames it: for a while the device holds two bases at the old name
    /// (the file's, whose entry left, and the new folder's). The synced
    /// tree keeps the file's row until the device removes the renamed
    /// file, so the model judges that removal as of synced content
    /// (quick 20258, 20335).
    #[test]
    #[ignore = "M11: the model's I1 still keeps what Hearth's own change took (before R55, the owner's ruling of 2026-12-06); with the model's author"]
    fn a_departed_base_keeps_its_row_beside_a_new_item_at_its_path() {
        // The named scenario's own run: the rename must land before the
        // device follows the retype, which its seed's timing gives.
        let sc = Scenario::parse(include_str!(
            "../scenarios/regressions/sim-a-departed-base-keeps-its-row-beside-a-new-item.txt"
        ))
        .expect("the scenario parses");
        let ModelView::Reads(m) = model_view(&sc) else {
            panic!("the model reads the scenario")
        };
        let mut rec = TraceRecorder::new(m, Names::of(&sc));
        let report = run(&sc, &RunConfig::named(), &mut rec);
        assert!(!report.failed(), "{}", report.summary(5));
        let trace = rec.finish();
        let found = check_trace(&trace, &CheckConfig::plan_defaults());
        assert!(
            found.iter().all(|v| !matches!(
                v.guarantee,
                hearth_sync_model::check::Guarantee::I1 | hearth_sync_model::check::Guarantee::I2
            )),
            "{found:?}"
        );
    }

    /// The same from the device's side: the person makes a synced file
    /// a folder while another device renames the file. The device's
    /// first delete is refused, the new folder goes up first, and for a
    /// while the device holds two bases at the old name. The synced tree
    /// keeps the file's row until its delete is done, so the model judges
    /// that request as of the device's synced content (quick 21099).
    #[test]
    fn a_base_whose_file_the_person_took_keeps_its_row_beside_the_new_folder() {
        let sc = Scenario::parse(include_str!(
            "../scenarios/regressions/sim-a-retyped-files-base-keeps-its-row-until-its-delete.txt"
        ))
        .expect("the scenario parses");
        let ModelView::Reads(m) = model_view(&sc) else {
            panic!("the model reads the scenario")
        };
        let mut rec = TraceRecorder::new(m, Names::of(&sc));
        let report = run(&sc, &RunConfig::named(), &mut rec);
        assert!(!report.failed(), "{}", report.summary(5));
        let trace = rec.finish();
        // The case is there: the device deleted the renamed entry.
        assert!(
            trace.steps.iter().any(|s| matches!(
                &s.event,
                mt::Event::Engine {
                    device,
                    action: mt::EngineAction::Request(mt::Request {
                        kind: mt::RequestKind::Write(w),
                        outcome: mt::Outcome::Done,
                    }),
                } if device == "Desk" && w.op == mt::WriteOp::DeleteFile && w.path == "d3/f15.txt"
            )),
            "Desk deletes the entry at the name the other device gave it"
        );
        let found = check_trace(&trace, &CheckConfig::plan_defaults());
        assert_eq!(found, [], "every checker of the model passes");
    }

    /// Hearth's tree carries every entry's id, and at the settled point a
    /// device's synced tree and view of Hearth name the same entries.
    #[test]
    fn trees_carry_hearths_entry_ids() {
        let trace = recorded("web mkdir \"D\"\n\"Lap\" create \"a\" c1\nsettle\n");
        let at = trace
            .steps
            .iter()
            .find(|s| matches!(s.event, mt::Event::Settled))
            .expect("settled")
            .after
            .clone();
        let server = &at.server.tree;
        assert!(server.entries.keys().all(|p| server.ids.contains_key(p)));
        let lap = &at.devices["Lap"];
        for p in ["D", "a"] {
            assert_eq!(lap.synced.id_at(p), server.id_at(p), "synced {p}");
            assert_eq!(lap.remote_view.id_at(p), server.id_at(p), "remote {p}");
        }
    }

    /// MR2: a mass-change pause is shown with the crossings the engine
    /// names, each mount by its path on Hearth and each side in the
    /// model's word, from the snapshot the confirmation answers; and with
    /// an empty list wherever no such pause stands (never `None`: the
    /// model then reads the engine's crossings, not its own inference).
    /// Fifty-one files deleted on the web are a crossing of home on the
    /// device's side; fifty-one deleted on the device in a share are one
    /// of that share on Hearth's.
    #[test]
    fn a_mass_change_pause_names_its_crossings() {
        let files = |dir: &str| {
            (0..51).fold(String::new(), |mut all, i| {
                writeln!(all, "web create \"{dir}/f{i}.txt\" c{}", i + 1).expect("a string");
                all
            })
        };
        let crossing_at_confirm = |trace: &mt::Trace| {
            let i = trace
                .steps
                .iter()
                .position(|s| matches!(s.event, mt::Event::Confirm { .. }))
                .expect("the pause was confirmed");
            let lap = &trace.before(i).devices["Lap"];
            assert_eq!(lap.paused.as_deref(), Some("mass_change"));
            let named = lap.pause_crossings.clone().expect("the runner reports");
            assert_eq!(named.len(), 1, "{named:?}");
            for s in &trace.steps {
                let lap = &s.after.devices["Lap"];
                if lap.paused.as_deref() != Some("mass_change") {
                    assert_eq!(lap.pause_crossings, Some(Vec::new()));
                }
            }
            named[0].clone()
        };

        let home = recorded(&format!(
            "web mkdir \"M\"\n{}settle\nweb delete \"M\"\nrun 300\nconfirm \"Lap\"\nsettle\n",
            files("M")
        ));
        let c = crossing_at_confirm(&home);
        assert_eq!((c.side.as_str(), c.mount.as_str()), ("device", ""));
        // The engine's examples: the first ten paths it counted.
        assert_eq!(c.items.len(), 10);
        assert!(c.items.iter().all(|p| p.starts_with("M/f")), "{c:?}");

        let share = recorded_with(
            "mount \"Team\" kind=share trash=yes versions=yes perms=31 at-start=yes\n",
            &format!(
                "web mkdir \"Team/M\"\n{}settle\n\"Lap\" delete \"Team/M\"\nrun 300\nconfirm \"Lap\"\nsettle\n",
                files("Team/M")
            ),
        );
        let c = crossing_at_confirm(&share);
        assert_eq!((c.side.as_str(), c.mount.as_str()), ("hearth", "Team"));
    }

    /// Every device as the trace shows it: at the start, after each step,
    /// and as its engine held it where a step says so.
    fn each_device_view(trace: &mut mt::Trace, mut f: impl FnMut(&mut mt::DeviceView)) {
        trace.start.devices.values_mut().for_each(&mut f);
        for s in &mut trace.steps {
            s.after.devices.values_mut().for_each(&mut f);
            if let Some(d) = &mut s.held {
                f(d);
            }
        }
    }

    /// MR2's witness, in two scenes. First: the scenario's confirmed plan
    /// removes fewer files than its pause showed, and five more go
    /// afterwards; with the engine's crossings in the trace the model
    /// finds nothing (quick seed 20619 on f15af99 failed for want of
    /// them). Second, the model author's scene (the lead's held item of
    /// 2026-12-05), where the crossings decide the verdict: home's folder
    /// `e` of 40 files and the share's `Team/d` of 60 are deleted on the
    /// web, so a pause is due for Team alone. As recorded (the engine
    /// names Team) the model finds nothing; the same trace with the pause
    /// made to name home too is reported, a pause naming a count that is
    /// not due; with the crossings taken out (`None`: "the runner does
    /// not report it") the model infers Team alone and finds nothing.
    #[test]
    fn a_confirmed_pause_restarts_the_count_the_engine_names() {
        let sc = Scenario::parse(include_str!(
            "../scenarios/regressions/sim-a-confirmed-pause-restarts-the-count-it-names.txt"
        ))
        .expect("the scenario parses");
        let ModelView::Reads(m) = model_view(&sc) else {
            panic!("the model reads the scenario")
        };
        let mut rec = TraceRecorder::new(m, Names::of(&sc));
        let report = run(&sc, &RunConfig::named(), &mut rec);
        assert!(!report.failed(), "{}", report.summary(5));
        let found = check_trace(&rec.finish(), &CheckConfig::plan_defaults());
        assert!(found.is_empty(), "{found:?}");

        let files = |dir: &str, n: usize, first: usize| {
            (0..n).fold(String::new(), |mut all, i| {
                writeln!(all, "web create \"{dir}/f{i}.txt\" c{}", first + i).expect("a string");
                all
            })
        };
        let trace = recorded_with(
            "mount \"Team\" kind=share trash=yes versions=yes perms=31 at-start=yes\n",
            &format!(
                "web mkdir \"e\"\n{}web mkdir \"Team/d\"\n{}settle\nweb delete \"e\"\nweb delete \"Team/d\"\nrun 300\nconfirm \"Lap\"\nsettle\n",
                files("e", 40, 1),
                files("Team/d", 60, 101)
            ),
        );
        let named = trace
            .steps
            .iter()
            .find_map(|s| {
                s.after.devices["Lap"]
                    .pause_crossings
                    .clone()
                    .filter(|c| !c.is_empty())
            })
            .expect("the engine paused and named its crossings");
        let named: Vec<(&str, &str)> = named
            .iter()
            .map(|c| (c.side.as_str(), c.mount.as_str()))
            .collect();
        assert_eq!(named, [("device", "Team")]);
        let found = check_trace(&trace, &CheckConfig::plan_defaults());
        assert!(found.is_empty(), "{found:?}");

        let home = mt::Crossing {
            side: "device".to_owned(),
            mount: String::new(),
            items: (0..40).map(|i| format!("e/f{i}.txt")).collect(),
        };
        let mut both = trace.clone();
        each_device_view(&mut both, |d| {
            if d.paused.as_deref() == Some("mass_change") {
                d.pause_crossings
                    .get_or_insert_with(Vec::new)
                    .push(home.clone());
            }
        });
        let found = check_trace(&both, &CheckConfig::plan_defaults());
        assert!(
            found
                .iter()
                .any(|v| v.guarantee == hearth_sync_model::check::Guarantee::MassChange),
            "a pause naming home, whose count is not due, is reported: {found:?}"
        );

        let mut stripped = both;
        each_device_view(&mut stripped, |d| d.pause_crossings = None);
        let found = check_trace(&stripped, &CheckConfig::plan_defaults());
        assert!(found.is_empty(), "{found:?}");
    }

    /// The model's words since model-fix 3f54258 (docs/model-needs.md):
    /// `admin share-perms` is the trace's `Admin(SharePerms)` step, and a
    /// device on `nfs` is judged like any other. Before, both were runs
    /// the model had no words for.
    #[test]
    fn share_perms_and_nfs_are_the_models_words() {
        let trace_of = |head: &str, ops: &str| {
            let sc = Scenario::parse(&format!(
                "{}\nseed 3\n{head}---\n{ops}",
                crate::scenario::HEADER
            ))
            .expect("the test's scenario parses");
            let ModelView::Reads(m) = model_view(&sc) else {
                panic!("the model reads {head}{ops}")
            };
            let mut rec = TraceRecorder::new(m, Names::of(&sc));
            let report = run(&sc, &RunConfig::named(), &mut rec);
            assert!(!report.failed(), "{}", report.summary(5));
            rec.finish()
        };
        let perms = trace_of(
            "device \"Lap\" ext4 +0\nmount \"Team\" kind=share trash=yes versions=yes perms=31 at-start=yes\n",
            "web create \"Team/f.txt\" c1\nsettle\nadmin share-perms \"Team\" 1\nsettle\n",
        );
        assert!(perms.steps.iter().any(|s| matches!(
            &s.event,
            mt::Event::Admin(ms::AdminOp::SharePerms { mount, perms: 1 }) if mount == "Team"
        )));
        let found = check_trace(&perms, &CheckConfig::plan_defaults());
        assert!(found.is_empty(), "{found:?}");

        let nfs = trace_of(
            "device \"Lap\" nfs +0\n",
            "web mkdir \"D\"\nweb create \"D/f.txt\" c1\nsettle\n\"Lap\" edit \"D/f.txt\" c2\nsettle\n",
        );
        let found = check_trace(&nfs, &CheckConfig::plan_defaults());
        assert!(found.is_empty(), "{found:?}");
    }

    /// A settle lifts every denial of the disk, and the trace says so: one
    /// `deny-end` for each path it lifts (docs/model-needs.md, model-fix
    /// d4f7d64), as `in-use-end` for a file in use; a scenario's own
    /// `deny-end` is the model's word too. Before, the model held a deny
    /// for the rest of the run while the disk had lifted it (quick 21655
    /// and 21844: a read after the settle, judged as one the disk refused).
    #[test]
    fn a_settle_that_lifts_a_denial_records_its_end() {
        let trace = recorded(
            "web create \"f.txt\" c1\nsettle\nfault \"Lap\" deny \"f.txt\"\nweb edit \"f.txt\" c2\nsettle\n",
        );
        let at =
            |want: &dyn Fn(&mt::Event) -> bool| trace.steps.iter().position(|s| want(&s.event));
        let is_deny = |e: &mt::Event| matches!(e, mt::Event::Fault { fault: ms::FaultOp::Deny(p), .. } if p == "f.txt");
        let is_end = |e: &mt::Event| matches!(e, mt::Event::Fault { fault: ms::FaultOp::DenyEnd(p), .. } if p == "f.txt");
        let deny = at(&is_deny).expect("the deny is recorded");
        let end = at(&is_end).expect("the settle records the denial's end");
        assert!(deny < end);
        let text = "fault \"Lap\" deny-end \"f.txt\"";
        let sc = Scenario::parse(&format!(
            "{}\nseed 3\ndevice \"Lap\" ext4 +0\n---\n{text}\n",
            crate::scenario::HEADER
        ))
        .expect("the word parses");
        assert!(sc.to_text().contains(text), "and is written back");
        let ModelView::Reads(_) = model_view(&sc) else {
            panic!("the model reads a deny-end")
        };
    }

    /// MR16: a `name_refused` listing's reason is judged on the NFC name, as
    /// Hearth judges names: a device's decomposed name too long once
    /// composed is `too_long`, not `not_nfc`.
    #[test]
    fn a_refused_names_reason_is_its_nfc_names() {
        let p = ProblemView {
            node: None,
            path: String::new(),
            kind: ProblemKind::NameRefused,
            reason: String::new(),
            count: 1,
        };
        let long_nfd = "e\u{301}".repeat(300);
        assert_eq!(
            listing_code(&p, &long_nfd, false, None, VolumeKind::HfsPlus),
            "name_refused:too_long"
        );
        assert_eq!(
            listing_code(&p, "Cafe\u{301}", false, None, VolumeKind::HfsPlus),
            "name_refused:unknown",
            "a decomposed name Hearth takes once composed has no refusal"
        );
    }
}
