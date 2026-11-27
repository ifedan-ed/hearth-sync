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
//!   Hearth, the requests, and the engine's documented observation. No
//!   sentence of the engine or of a judge is read.
//! - A scenario the model has no words for is run without it and counted
//!   as unjudged, with the reason; a scenario it should read and cannot
//!   is a finding. No run loses its second judge silently.

use std::collections::BTreeMap;

use hearth_sync_core::guarantees::DiskFile;
use hearth_sync_core::ids::Hash;
use hearth_sync_core::observe::{NodeView, Observation};
use hearth_sync_core::tree::ProblemKind;
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::generate::{GenConfig, generate};
use hearth_sync_model::scenario as ms;
use hearth_sync_model::trace as mt;
use hearth_sync_model::tree::{Kind as MKind, PathTree};

use crate::disk::{RootState, SimDisk};
use crate::hearth::name_refusal;
use crate::judge::{engine_path, holds_saved_content};
use crate::link::{CondFacts, Logged, Outcome, WriteFacts};
use crate::record::{Recorder, SimEvent, WorldView};
use crate::run::{Finding, Judge, RunConfig, RunReport, run};
use crate::scenario::{Act, Admin, Fault, Op, Scenario, Side, content_bytes};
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
    Scenario::parse(&text)
        .unwrap_or_else(|e| panic!("the model's scenario text does not parse here: {e}\n{text}"))
}

/// Translates a fault the model does not know into one it does, if any.
fn model_fault(f: &Fault) -> Option<Fault> {
    Some(match f {
        Fault::PowerCut(n) | Fault::StoreCut(n) | Fault::KillAtRequest(n) => {
            Fault::Crash((*n).max(1))
        }
        Fault::Throttle(n) | Fault::Unavailable(n) | Fault::Draining(n) => Fault::Drop(*n),
        Fault::ServerError(n) => Fault::LoseAnswer(*n),
        Fault::Bitrot(n) => Fault::Corrupt(*n),
        Fault::InUse(p) => Fault::Deny(p.clone()),
        Fault::Duplicate(_) | Fault::WatcherOverflow | Fault::WatcherMiss => return None,
        other => other.clone(),
    })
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
            Admin::Unrefuse(_) => Some("a refusal lifted"),
            Admin::Quota(_) => Some("a quota"),
            Admin::BackendChange(..)
            | Admin::HashAll
            | Admin::BackendRemove(_)
            | Admin::BackendRetype(..) => Some("a change behind Hearth's back"),
            Admin::StorageDown(_) | Admin::StorageUp(_) => Some("a storage that is down"),
            Admin::ShareTopRename(..) => Some("a share's top renamed by its owner"),
            Admin::RestoreByHand => Some("a restore without new epochs"),
            Admin::ShareMove(..) | Admin::SharePerms(..) => Some("a mount changed"),
            Admin::Maintenance(_) => Some("maintenance"),
            Admin::Wait(_) => Some("time passing"),
            // A right taken back is the mount's rights changing (contract
            // 5.2), which the model's `refuse ... forbidden` does not say.
            Admin::Refuse(_, crate::scenario::RefuseCode::Forbidden) => Some("a right taken back"),
            _ => None,
        },
        Op::Fault { fault, .. } => match fault {
            Fault::NetworkChange => Some("a network change"),
            Fault::SignedOut
            | Fault::Revoked
            | Fault::ClientRefused
            | Fault::AccountDisabled
            | Fault::ApiUnsupported
            | Fault::Served => Some("a device Hearth does not serve"),
            Fault::CorruptUpload(_) => Some("an upload altered in flight"),
            Fault::ChangeDuringRead(..) => Some("a file changing while it is read"),
            Fault::VolumeChanged => Some("another volume at the root"),
            Fault::CrashDbLost(_) => Some("a crash with the database lost"),
            _ => None,
        },
        _ => None,
    }
}

/// The scenario as the model can read it.
#[must_use]
pub fn model_view(sc: &Scenario) -> ModelView {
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
                if let Some(f) = model_fault(fault) {
                    ops.push(Op::Fault {
                        device: device.clone(),
                        fault: f,
                    });
                }
            }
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
    r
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
        for op in &sc.ops {
            match op {
                Op::Person {
                    act:
                        Act::Create { content, .. }
                        | Act::Edit { content, .. }
                        | Act::Retype { content, .. },
                    ..
                } => add(content),
                Op::Admin(Admin::BackendChange(_, c) | Admin::BackendRetype(_, c)) => add(c),
                _ => {}
            }
        }
        Names(m)
    }

    fn known(&self, h: &Hash) -> bool {
        self.0.contains_key(h)
    }

    fn name(&self, h: &Hash) -> String {
        self.0.get(h).cloned().unwrap_or_else(|| h.hex())
    }
}

/// Builds the model's trace from the runner's events.
pub struct TraceRecorder {
    scenario: ms::Scenario,
    names: Names,
    start: Option<mt::Snapshot>,
    steps: Vec<mt::Step>,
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

    fn push(&mut self, event: mt::Event, world: &WorldView<'_>) {
        let after = snapshot(world, &self.names);
        self.steps.push(mt::Step { event, after });
    }
}

impl Recorder for TraceRecorder {
    fn start(&mut self, world: &WorldView<'_>) {
        self.start = Some(snapshot(world, &self.names));
    }

    fn event(&mut self, e: SimEvent, world: &WorldView<'_>) {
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
            SimEvent::Admin(a) => {
                if let Some(a) = model_admin(&a) {
                    self.push(mt::Event::Admin(a), world);
                }
            }
            SimEvent::Fault { device, fault } => {
                if let Some(f) = model_fault(&fault).and_then(|f| model_fault_op(&f)) {
                    self.push(mt::Event::Fault { device, fault: f }, world);
                }
            }
            SimEvent::Confirm { device } => self.push(mt::Event::Confirm { device }, world),
            SimEvent::Settled => self.push(mt::Event::Settled, world),
            SimEvent::Disk { device, what } => self.push(
                mt::Event::Engine {
                    device,
                    action: mt::EngineAction::Disk(what),
                },
                world,
            ),
            SimEvent::Purge { device } => self.push(
                mt::Event::Engine {
                    device,
                    action: mt::EngineAction::Purge,
                },
                world,
            ),
            SimEvent::Request { device, logged } => {
                for kind in request_kinds(&logged, &self.names) {
                    let r = mt::Request {
                        kind,
                        outcome: outcome(&logged.outcome),
                    };
                    self.push(
                        mt::Event::Engine {
                            device: device.clone(),
                            action: mt::EngineAction::Request(r),
                        },
                        world,
                    );
                }
            }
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
        _ => return None,
    })
}

fn model_fault_op(f: &Fault) -> Option<ms::FaultOp> {
    Some(match f.clone() {
        Fault::Offline => ms::FaultOp::Offline,
        Fault::Online => ms::FaultOp::Online,
        Fault::Drop(n) => ms::FaultOp::Drop(n),
        Fault::Stall(n) => ms::FaultOp::Stall(n),
        Fault::LoseAnswer(n) => ms::FaultOp::LoseAnswer(n),
        Fault::Crash(n) => ms::FaultOp::Crash(n),
        Fault::DiskFull(n) => ms::FaultOp::DiskFull(n),
        Fault::Deny(p) => ms::FaultOp::Deny(p),
        Fault::Skew(s) => ms::FaultOp::Skew(s),
        Fault::Corrupt(n) => ms::FaultOp::Corrupt(n),
        Fault::RootVanish => ms::FaultOp::RootVanish,
        Fault::RootBack => ms::FaultOp::RootBack,
        Fault::RootReplaced => ms::FaultOp::RootReplaced,
        Fault::DbDeleted => ms::FaultOp::DbDeleted,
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
    match (l.name, &l.write) {
        ("wait", _) => vec![mt::RequestKind::Wait],
        ("changes", _) => vec![mt::RequestKind::Changes],
        ("tree", _) => vec![mt::RequestKind::Tree],
        ("mounts", _) => vec![mt::RequestKind::Mounts],
        ("read", _) => match hash {
            Some(hash) => vec![mt::RequestKind::Download { path, hash }],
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
                    hash,
                });
            }
            out.push(mt::RequestKind::Write(mt::Write {
                op,
                path,
                condition,
                before: l.before.map(|h| names.name(&h)),
            }));
            out
        }
        (name, None) => vec![mt::RequestKind::Other(name.into())],
    }
}

/// The model's snapshot of the whole world.
fn snapshot(world: &WorldView<'_>, names: &Names) -> mt::Snapshot {
    let h = world.hearth.borrow();
    let mut server = mt::ServerView::default();
    for (p, v) in h.person_tree() {
        server.tree.entries.insert(
            p,
            match v {
                Some((hash, mtime)) => MKind::File {
                    hash: names.name(&hash),
                    mtime,
                },
                None => MKind::Folder,
            },
        );
    }
    server.versions = h.state.versions.iter().map(|x| names.name(x)).collect();
    server.trash = h.trash_hashes().iter().map(|x| names.name(x)).collect();
    for m in h.state.mounts.iter().filter(|m| m.present) {
        server.mounts.insert(
            m.path.clone(),
            mt::MountView {
                trash: m.trash,
                versions: m.versions,
                // The five rights bits of sync-api.md 5.2.
                perms: u8::try_from(m.perms & 0x1f).unwrap_or(0x1f),
            },
        );
    }
    let time = h.time.now_us();
    drop(h);
    let mut devices = BTreeMap::new();
    for d in &world.devices {
        let files = d.disk.files();
        let mut v = mt::DeviceView {
            tree: disk_tree(&files, &d.disk.folders(), names),
            // The engine's holding area for I1 (sync.md 3.17, R17):
            // `.hearthsync/held/`, `.hearthsync/tmp/` and a `*.hearthtmp`
            // file beside a target, for files that were once at a real
            // name (`judge::holds_saved_content`: a download in progress,
            // an empty one just begun included, is no one's saved
            // content). R24 asks the model to tell the temporary places
            // from `held/`; the model on main has one list, so both are
            // in it until the model's rework merges.
            holding: files
                .iter()
                .filter(|f| {
                    engine_path(&f.path) && names.known(&f.hash) && holds_saved_content(d.disk, f)
                })
                .map(|f| names.name(&f.hash))
                .collect(),
            root: match d.disk.root_state() {
                RootState::Present => mt::RootState::Present,
                // The model has no word for another volume; such a
                // scenario is not judged by it (`no_words`).
                RootState::Missing | RootState::OtherVolume => mt::RootState::Missing,
                RootState::Replaced => mt::RootState::Replaced,
            },
            online: d.online,
            ..mt::DeviceView::default()
        };
        if let Some(obs) = d.obs {
            fill_from_observation(&mut v, obs, d.disk, names);
        }
        devices.insert(d.name.to_owned(), v);
    }
    mt::Snapshot {
        time,
        server,
        devices,
    }
}

/// The synced folder as a person lists it: names as on disk, without the
/// engine's own folder and temp names. Names that are not UTF-8 are shown
/// lossily (the model only compares them with listings).
fn disk_tree(
    files: &[DiskFile],
    folders: &[hearth_sync_core::names::LocalPath],
    names: &Names,
) -> PathTree {
    let mut t = PathTree::default();
    for f in files.iter().filter(|f| !engine_path(&f.path)) {
        t.entries.insert(
            f.path.display(),
            MKind::File {
                hash: names.name(&f.hash),
                mtime: f.mtime_ns / 1000,
            },
        );
    }
    for p in folders.iter().filter(|p| !engine_path(p)) {
        t.entries.insert(p.display(), MKind::Folder);
    }
    t
}

/// The engine's synced tree, view of Hearth, listings and pause, from its
/// observation (docs/model-needs.md, "Filling it from the engine").
fn fill_from_observation(v: &mut mt::DeviceView, obs: &Observation, disk: &SimDisk, names: &Names) {
    let kind = disk.kind();
    v.paused = crate::run::paused_word(obs).map(str::to_owned);
    let by_id: BTreeMap<_, _> = obs.nodes.iter().map(|n| (n.node, n)).collect();
    let roots: BTreeMap<_, _> = obs
        .mounts
        .iter()
        .map(|m| (m.root_node, m.local_path.join("/")))
        .collect();
    for n in &obs.nodes {
        if let Some(rp) = &n.remote_path
            && let Some(r) = &n.remote
            && r.parent.is_some()
        {
            v.remote_view.entries.insert(
                rp.join("/"),
                match r.kind {
                    hearth_sync_core::ids::Kind::File => MKind::File {
                        hash: r.hash.map_or_default(|h| names.name(&h)),
                        mtime: r.mtime_us,
                    },
                    hearth_sync_core::ids::Kind::Folder => MKind::Folder,
                },
            );
        }
        // The synced path: the base's names up its parents.
        let mut parts = Vec::new();
        let mut cur = Some(n);
        let mut ok = false;
        let mut guard = 0;
        while let Some(x) = cur {
            guard += 1;
            if guard > 10_000 {
                break;
            }
            if let Some(root) = roots.get(&x.node) {
                if !root.is_empty() {
                    parts.push(root.clone());
                }
                ok = true;
                break;
            }
            let Some(s) = &x.synced else { break };
            parts.push(s.name.clone());
            cur = s.parent.and_then(|p| by_id.get(&p).copied());
        }
        if ok
            && !parts.is_empty()
            && !roots.contains_key(&n.node)
            && let Some(s) = &n.synced
        {
            parts.reverse();
            v.synced.entries.insert(
                parts.join("/"),
                match s.kind {
                    hearth_sync_core::ids::Kind::File => MKind::File {
                        hash: s.hash.map_or_default(|h| names.name(&h)),
                        mtime: 0,
                    },
                    hearth_sync_core::ids::Kind::Folder => MKind::Folder,
                },
            );
        }
    }
    // A mount's folder is part of the synced tree once the mount is
    // followed (its root has a base).
    for m in &obs.mounts {
        let path = m.local_path.join("/");
        if !path.is_empty() && by_id.get(&m.root_node).is_some_and(|n| n.synced.is_some()) {
            v.synced.entries.insert(path, MKind::Folder);
        }
    }
    let mut listed = BTreeMap::new();
    for p in &obs.problems {
        let node = p.node.and_then(|id| by_id.get(&id).copied());
        let local = node.and_then(|n| {
            n.local_path
                .as_ref()
                .map(hearth_sync_core::names::LocalPath::display)
        });
        let remote = node.and_then(|n| n.remote_path.as_ref().map(|rp| rp.join("/")));
        match (local, remote) {
            // One item under two names (docs/model-needs.md, `other_name`):
            // the name one side cannot take is listed with the reason, the
            // other with `other_name`.
            (Some(l), Some(r)) if l != r => {
                let rname = r.rsplit('/').next().unwrap_or("").to_owned();
                let lname = l.rsplit('/').next().unwrap_or("").to_owned();
                let code = listing_code(p.kind, &rname, node, kind, disk.was_blocked_text(&l));
                if matches!(p.kind, ProblemKind::NameRefused) {
                    let lcode = listing_code(p.kind, &lname, node, kind, disk.was_blocked_text(&l));
                    listed.insert(l, lcode);
                    listed.insert(r, "other_name".into());
                } else {
                    listed.insert(r, code);
                    listed.insert(l, "other_name".into());
                }
            }
            (l, r) => {
                let path = l.or(r).unwrap_or_else(|| p.path.clone());
                let name = path.rsplit('/').next().unwrap_or("").to_owned();
                let blocked = disk.was_blocked_text(&path);
                listed.insert(path, listing_code(p.kind, &name, node, kind, blocked));
            }
        }
    }
    v.listed = listed;
}

/// The model's reason code for a problem (docs/model-needs.md, the table,
/// which asks the adapter for this mapping by `ProblemKind`).
///
/// The engine's observation carries the kind and a sentence for people,
/// no code. So where the model's code says more than the kind (which
/// Windows rule, which of Hearth's name rules, which read-only case,
/// denied by the device or refused by Hearth), the rest is worked out
/// here from the world: the name, the volume, the node's pictures, and
/// whether a fault of the run blocked the path (`blocked`). The sentence
/// is never read. What this cannot check is that the engine's own reason
/// is the right one of its kind: docs/sim-findings.md, O1, asks for the
/// code in the observation.
fn listing_code(
    k: ProblemKind,
    name: &str,
    node: Option<&NodeView>,
    volume: VolumeKind,
    blocked: bool,
) -> String {
    match k {
        ProblemKind::NameNotHoldable => {
            if hearth_sync_core::names::is_engine_name(name, true, &volume.rules())
                || hearth_sync_core::names::is_engine_name(name, false, &volume.rules())
            {
                "engine_name".into()
            } else {
                format!("device_refused:{}", device_reason(name, volume))
            }
        }
        ProblemKind::NameRefused => {
            format!("name_refused:{}", name_refusal(name).unwrap_or("unknown"))
        }
        ProblemKind::NameClash => "name_clash".into(),
        ProblemKind::ReadOnly => {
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
        // "Hearth refused for another reason (its code is in the text)", or
        // the device's own refusal of access.
        ProblemKind::Refused => {
            if blocked {
                "denied".into()
            } else {
                "refused:forbidden".into()
            }
        }
        ProblemKind::MountGone => "no_longer_shared".into(),
        ProblemKind::HashMismatch => "transient:hash_mismatch".into(),
        ProblemKind::StillChanging => "transient:still_changing".into(),
        other => format!("{other:?}").to_lowercase(),
    }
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
