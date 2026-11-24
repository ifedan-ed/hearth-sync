//! The runner: plays a scenario against real engines in the simulated
//! world, with faults, crashes and settling, and judges every step.
//!
//! A run, from one seed (docs/sync.md 7.3):
//!
//! 1. The world is built: Hearth with its mounts, one disk, link, clock
//!    and engine per device.
//! 2. The ops are played in order. Between two ops the engines run a
//!    number of steps the seed chooses (or `run n`), one device at a time,
//!    the device chosen by the seed; so people act at any moment, also in
//!    the middle of a transfer.
//! 3. After every engine step the guarantees that must always hold are
//!    judged (I1 to I6, I3 at every write, I11 after every crash).
//! 4. At `settle` (and at the end) faults stop, every device comes back,
//!    and the engines run until each is quiet: idle, and Hearth's wait has
//!    nothing new. Then convergence and quiet are judged (I7 to I10), and
//!    the world itself is compared: every device's disk against Hearth.
//!
//! A crash is the engine dropped and a new one built on the same store,
//! after the process died at a numbered disk call or request (with the
//! disk as a killed process or a power cut leaves it), or inside a commit
//! of the store. Deleting the database is a new engine on an empty store.
//!
//! The log (`RunReport::log`) is one line per event and per step, with no
//! address, pointer or real time in it, so two runs of one seed can be
//! compared byte for byte (I13).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hearth_sync_core::engine::{EngineError, Event, PauseReason, StepOutcome};
use hearth_sync_core::guarantees::{self, DiskFile, Violation, WorldHashes};
use hearth_sync_core::ids::Hash;
use hearth_sync_core::names::LocalPath;
use hearth_sync_core::observe::{Observation, Phase};
use hearth_sync_core::store::{Store, StoreError};
use hearth_sync_core::{Clock, Config, Engine, Env, MemStore};

use crate::clock::{SimClock, WorldTime};
use crate::disk::{RootState, SimDisk};
use crate::hearth::{Hearth, Refusal};
use crate::judge;
use crate::link::Link;
use crate::record::{DeviceView, Recorder, SimEvent, WorldView};
use crate::rng::SimRng;
use crate::scenario::{Act, Admin, DeviceSpec, Fault, Op, Scenario, Side, content_bytes};
use crate::store::SimStore;

/// Which judge found something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Judge {
    /// The engine's own guarantee functions (`hearth_sync_core::guarantees`)
    /// fed with the simulated world.
    Engine,
    /// The simulator's own checks of the world (disks against Hearth,
    /// quiet, the disk contract).
    World,
    /// The reference model's checkers.
    Model,
    /// The engine stopped with an error, or the run could not go on.
    Run,
}

/// One broken promise found in a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `I1` to `I13`, or `run`.
    pub guarantee: String,
    /// Who found it.
    pub judge: Judge,
    /// The engine step (counted over the run) it was found at.
    pub tick: u64,
    /// The device concerned.
    pub device: Option<String>,
    /// What was found.
    pub detail: String,
}

/// The settings of a run.
#[derive(Clone, Debug)]
pub struct RunConfig {
    /// The most engine steps one settle may take (I7's bound).
    pub settle_bound: u64,
    /// The most engine steps between two ops.
    pub max_interleave: u32,
}

impl Default for RunConfig {
    fn default() -> Self {
        RunConfig {
            settle_bound: 20_000,
            max_interleave: 12,
        }
    }
}

/// What a run did and found.
#[derive(Clone, Debug, Default)]
pub struct RunReport {
    /// The scenario's seed.
    pub seed: u64,
    /// Engine steps taken.
    pub steps: u64,
    /// Requests made by all engines.
    pub requests: u64,
    /// Simulated crashes, power cuts and deleted databases.
    pub crashes: u64,
    /// Settles carried out.
    pub settles: u64,
    /// What was found.
    pub findings: Vec<Finding>,
    /// The log, for people and for I13.
    pub log: Vec<String>,
}

impl RunReport {
    /// Whether anything was found.
    pub fn failed(&self) -> bool {
        !self.findings.is_empty()
    }

    /// A digest of the log (I13 compares two runs by it, and by the log).
    pub fn digest(&self) -> Hash {
        Hash::of(self.log.join("\n").as_bytes())
    }

    /// The first findings, one line each.
    pub fn summary(&self, n: usize) -> String {
        self.findings
            .iter()
            .take(n)
            .map(|f| {
                format!(
                    "{} [{:?}] step {} {}: {}",
                    f.guarantee,
                    f.judge,
                    f.tick,
                    f.device.as_deref().unwrap_or("-"),
                    f.detail
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The engine settings every simulated device uses: the plan's values,
/// with transfer sizes small enough that files of a few kilobytes take the
/// paths a large file takes (sessions, chunks, ranges, the hash check).
pub fn sim_config(spec: &DeviceSpec) -> Config {
    let mut c = Config::recommended(&spec.name, spec.volume.rules());
    c.small_file_max = 4 << 10;
    c.chunk_size = 2 << 10;
    c.range_size = 4 << 10;
    c.copy_check_min = 1 << 10;
    c.disk_reserve_bytes = 0;
    c
}

/// How far ahead a timer may be for a settling run to wait for it: the
/// longest backoff (`Config::backoff_cap_ms`, five minutes) and a margin.
const RETRY_HORIZON_NS: i64 = 600 * 1_000_000_000;

/// One device of a run.
struct Device {
    spec: DeviceSpec,
    cfg: Config,
    disk: SimDisk,
    link: Link,
    clock: Rc<SimClock>,
    dead: Rc<Cell<bool>>,
    random: SimRng,
    sched: SimRng,
    engine: Option<Engine<SimStore>>,
    obs: Option<Observation>,
    paused: Option<PauseReason>,
    /// Idle, and the last wait said nothing was new.
    quiet: bool,
    /// The last step was idle and a wait followed it.
    waited: bool,
    /// The next process death is a power cut.
    power_on_death: bool,
    /// A store power cut is armed.
    store_cut: bool,
    /// The watcher misses the next change.
    watcher_miss: bool,
}

/// The world of one run.
pub struct World<'r> {
    hearth: Rc<RefCell<Hearth>>,
    time: WorldTime,
    devices: Vec<Device>,
    rng: SimRng,
    cfg: RunConfig,
    report: RunReport,
    recorder: &'r mut dyn Recorder,
    /// Every content a person made, or Hearth held at some moment: what I1
    /// and I4 call saved, or whole.
    saved: BTreeSet<Hash>,
    tick: u64,
}

/// Runs one scenario to its end and reports.
pub fn run(sc: &Scenario, cfg: &RunConfig, recorder: &mut dyn Recorder) -> RunReport {
    let mut w = World::new(sc, cfg, recorder);
    w.record_start();
    for op in &sc.ops {
        if w.stop() {
            break;
        }
        match op {
            Op::Run(n) => w.run_steps(u64::from(*n)),
            _ => {
                let k = w.rng.below(u64::from(w.cfg.max_interleave) + 1);
                w.run_steps(k);
                w.play(op);
            }
        }
    }
    if !w.stop() && !matches!(sc.ops.last(), Some(Op::Settle)) {
        w.play(&Op::Settle);
    }
    w.report
}

impl<'r> World<'r> {
    fn new(sc: &Scenario, cfg: &RunConfig, recorder: &'r mut dyn Recorder) -> World<'r> {
        let time = WorldTime::new();
        let shares: Vec<(String, u32, bool, bool, bool)> = sc
            .mounts
            .iter()
            .map(|m| (m.path.clone(), m.perms, m.trash, m.versions, m.at_start))
            .collect();
        let hearth = Rc::new(RefCell::new(Hearth::new(time.clone(), sc.seed, &shares)));
        let devices = sc
            .devices
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let dead = Rc::new(Cell::new(false));
                let clock = Rc::new(SimClock::new(time.clone(), spec.utc_offset as i32));
                let cfg = sim_config(spec);
                let store = SimStore::new(MemStore::new(), dead.clone());
                Device {
                    disk: SimDisk::new(spec.volume, 7000 + i as u64, clock.clone(), dead.clone()),
                    link: Link::new(hearth.clone(), sc.seed, &spec.name, dead.clone()),
                    engine: Some(
                        Engine::new(store, cfg.clone())
                            .expect("the simulator's settings are valid"),
                    ),
                    random: SimRng::split(sc.seed, &format!("random:{}", spec.name)),
                    sched: SimRng::split(sc.seed, &format!("sched:{}", spec.name)),
                    spec: spec.clone(),
                    cfg,
                    clock,
                    dead,
                    obs: None,
                    paused: None,
                    quiet: false,
                    waited: false,
                    power_on_death: false,
                    store_cut: false,
                    watcher_miss: false,
                }
            })
            .collect();
        World {
            hearth,
            time,
            devices,
            rng: SimRng::split(sc.seed, "runner"),
            cfg: cfg.clone(),
            report: RunReport {
                seed: sc.seed,
                ..RunReport::default()
            },
            recorder,
            saved: BTreeSet::new(),
            tick: 0,
        }
    }

    /// Whether the run must stop (a finding was made: the first failure is
    /// what is shrunk and replayed).
    fn stop(&self) -> bool {
        !self.report.findings.is_empty()
    }

    fn log(&mut self, line: String) {
        self.report.log.push(line);
    }

    fn find(&mut self, g: &str, judge: Judge, device: Option<&str>, detail: String) {
        self.log(format!(
            "FINDING {g} {judge:?} {}: {detail}",
            device.unwrap_or("-")
        ));
        self.report.findings.push(Finding {
            guarantee: g.to_owned(),
            judge,
            tick: self.tick,
            device: device.map(str::to_owned),
            detail,
        });
    }

    fn find_all(&mut self, judge: Judge, device: Option<&str>, vs: Vec<Violation>) {
        for v in vs {
            self.find(v.guarantee, judge, device, v.detail);
        }
    }

    fn record_start(&mut self) {
        let view = world_view(&self.hearth, &self.devices);
        self.recorder.start(&view);
    }

    fn record(&mut self, e: SimEvent) {
        let view = world_view(&self.hearth, &self.devices);
        self.recorder.event(e, &view);
    }

    fn device_index(&self, name: &str) -> Option<usize> {
        self.devices.iter().position(|d| d.spec.name == name)
    }

    fn note_hearth_contents(&mut self) {
        let all = self.hearth.borrow().all_hashes();
        self.saved.extend(all);
    }

    // ----- engine steps -------------------------------------------------

    /// Runs up to `n` engine steps, each on a device the seed picks among
    /// those with work to do.
    fn run_steps(&mut self, n: u64) {
        for _ in 0..n {
            if self.stop() {
                return;
            }
            let ready: Vec<usize> = (0..self.devices.len())
                .filter(|i| self.devices[*i].paused.is_none() && !self.devices[*i].quiet)
                .collect();
            let Some(&d) = self.rng.pick(&ready) else {
                return;
            };
            self.step(d);
        }
    }

    /// One engine step on device `d`, judged.
    fn step(&mut self, d: usize) {
        self.tick += 1;
        self.report.steps += 1;
        self.time.advance(1_000_000);
        let tick = self.tick;
        let before_files = self.devices[d].disk.files();
        let before_obs = self.devices[d].obs.clone();
        let mark = self.hearth.borrow().change_mark();
        let dev = &mut self.devices[d];
        let Some(engine) = dev.engine.as_mut() else {
            return;
        };
        let mut env = Env {
            fs: &mut dev.disk,
            remote: &mut dev.link,
            clock: &*dev.clock,
            random: &mut dev.random,
            scheduler: &mut dev.sched,
        };
        let out = engine.step(&mut env);
        let line = match &out {
            Ok(StepOutcome::Worked) => {
                dev.waited = false;
                "worked".to_owned()
            }
            Ok(StepOutcome::Idle { wake_at }) => {
                let wake_at = *wake_at;
                if dev.waited {
                    // Idle twice with a wait between: quiet, unless a timer
                    // of a retry is near (within the longest backoff, five
                    // minutes: docs/sync.md 3.10); then time moves on to
                    // it. The hourly retry of listed problems and the
                    // six-hourly rescan are not waited for.
                    // A clock moved back delays a timer set before by as
                    // much (docs/sim-findings.md, E8): that delay is waited
                    // out too.
                    let horizon = RETRY_HORIZON_NS + dev.clock.moved_back_ns();
                    match wake_at {
                        Some(t) if t - dev.clock.now_ns() <= horizon => {
                            let skew = dev.clock.skew_ns();
                            self.time.advance_to(t - skew);
                            dev.waited = false;
                            format!("idle, timer at {t}")
                        }
                        _ => {
                            dev.quiet = true;
                            "quiet".to_owned()
                        }
                    }
                } else {
                    let mut env = Env {
                        fs: &mut dev.disk,
                        remote: &mut dev.link,
                        clock: &*dev.clock,
                        random: &mut dev.random,
                        scheduler: &mut dev.sched,
                    };
                    let r = engine.wait_remote(&mut env, 0);
                    dev.waited = true;
                    match r {
                        Ok(()) => "idle, waited".to_owned(),
                        Err(e) => format!("idle, wait failed: {e}"),
                    }
                }
            }
            Ok(StepOutcome::Paused(p)) => {
                dev.paused = Some(p.clone());
                format!("paused: {}", pause_word(p))
            }
            Err(e) => format!("error: {e}"),
        };
        let name = dev.spec.name.clone();
        let died = dev.dead.get() || matches!(out, Err(EngineError::Store(StoreError::Injected)));
        let other_error = match &out {
            Err(EngineError::Store(StoreError::Injected)) => None,
            Err(e) if !dev.dead.get() => Some(e.to_string()),
            _ => None,
        };
        let logged = dev.link.take_log();
        let i3 = dev.link.take_i3();
        let breaches = dev.disk.take_breaches();
        self.log(format!("t{tick} {name}: {line}"));
        for l in &logged {
            self.log(format!(
                "t{tick} {name} -> {} {:?} {:?}",
                l.name, l.path, l.outcome
            ));
        }
        self.report.requests += logged.len() as u64;
        self.find_all(Judge::Engine, Some(&name), i3);
        for b in breaches {
            self.find("I1", Judge::World, Some(&name), b);
        }
        if let Some(e) = other_error {
            self.find(
                "run",
                Judge::Run,
                Some(&name),
                format!("the engine stopped: {e}"),
            );
        }
        // The request events, then what changed on the disk.
        for l in logged {
            self.record(SimEvent::Request {
                device: name.clone(),
                logged: l,
            });
        }
        if died {
            self.crash(d, "process died");
        } else {
            self.observe(d);
        }
        self.note_hearth_contents();
        if self.hearth.borrow().change_mark() != mark {
            // The others' open wait would answer now (F7).
            for (i, other) in self.devices.iter_mut().enumerate() {
                if i != d {
                    other.quiet = false;
                    other.waited = false;
                }
            }
        }
        let after_files = self.devices[d].disk.files();
        if before_files != after_files {
            self.record(SimEvent::Disk {
                device: name.clone(),
                what: disk_change(&before_files, &after_files),
            });
        }
        if !died && let Some(obs) = before_obs {
            self.judge_step(d, &obs, &before_files, &after_files);
        }
    }

    /// Reads the engine's observation of device `d`.
    fn observe(&mut self, d: usize) {
        let dev = &mut self.devices[d];
        match dev.engine.as_ref().map(Engine::observe) {
            Some(Ok(o)) => dev.obs = Some(o),
            Some(Err(e)) => {
                let name = dev.spec.name.clone();
                self.find(
                    "run",
                    Judge::Run,
                    Some(&name),
                    format!("observe failed: {e}"),
                );
            }
            None => {}
        }
    }

    /// The guarantees that hold after every step (I1, I2, I4, I5, I6).
    fn judge_step(
        &mut self,
        d: usize,
        before_obs: &Observation,
        before: &[DiskFile],
        after: &[DiskFile],
    ) {
        let name = self.devices[d].spec.name.clone();
        let hearth_hashes = self.hearth.borrow().all_hashes();
        let finally = self.hearth.borrow().finally_removed.clone();
        // I1: what was on the device and saved is still on it or on Hearth;
        // a holding-area entry may go once Hearth's trash was emptied by
        // the person (the plan's stated limit, docs/sync.md 2).
        let candidates: BTreeSet<Hash> = before
            .iter()
            .filter(|f| self.saved.contains(&f.hash))
            .filter(|f| !(judge::in_held(&f.path) && finally.contains(&f.hash)))
            // A download just begun is an empty temp file, not saved bytes.
            .filter(|f| !(judge::in_tmp(&f.path) && f.size == 0))
            .map(|f| f.hash)
            .collect();
        let world = WorldHashes {
            device: after.iter().map(|f| f.hash).collect(),
            hearth: hearth_hashes,
        };
        let v = guarantees::i1_saved_bytes_present(&candidates, &world);
        self.find_all(Judge::Engine, Some(&name), v);
        // I2 speaks of files at real names; the engine's temp files and
        // holding area are its own.
        let real = |fs: &[DiskFile]| -> Vec<DiskFile> {
            fs.iter()
                .filter(|f| !judge::engine_path(&f.path))
                .cloned()
                .collect()
        };
        let v = guarantees::i2_no_unsynced_overwrite(before_obs, &real(before), after);
        // Only what a person saved counts (the engine's half-made temp files
        // and a power cut's torn leftovers are not saved bytes).
        let v: Vec<Violation> = v
            .into_iter()
            .filter(|x| self.saved.iter().any(|h| x.detail.contains(&h.hex())))
            .collect();
        self.find_all(Judge::Engine, Some(&name), v);
        let v = guarantees::i4_nothing_half_written(after, &self.saved);
        let root_present = self.devices[d].disk.root_state() == RootState::Present;
        let obs = self.devices[d].obs.clone();
        self.find_all(Judge::Engine, Some(&name), v);
        if let Some(obs) = obs {
            let dev = &self.devices[d];
            // The function judges "unchanged" by id, size and mtime; a
            // person's program may keep both size and mtime across an
            // edit (docs/sync.md 7.3, "time"), which the change time shows
            // and the engine sees. Such a file has changed.
            let v: Vec<Violation> = guarantees::i5_hashes_verified(&obs, after)
                .into_iter()
                .filter(|x| !judge::changed_since_recorded(&x.detail, &obs, &dev.disk))
                .collect();
            self.find_all(Judge::Engine, Some(&name), v);
            let v = guarantees::i6_no_deletion_from_missing_root(&obs, root_present);
            self.find_all(Judge::Engine, Some(&name), v);
        }
    }

    /// The process of device `d` died (or its power went): a new engine on
    /// the same store, the disk as the death left it.
    fn crash(&mut self, d: usize, why: &str) {
        self.report.crashes += 1;
        let dev = &mut self.devices[d];
        let power = dev.power_on_death || dev.store_cut;
        dev.power_on_death = false;
        dev.store_cut = false;
        let mut line = format!("{}: {why}", dev.spec.name);
        if power {
            line.push_str("; ");
            line.push_str(&dev.disk.power_cut(&mut dev.random));
        }
        dev.disk.faults.kill_at = None;
        let mut store = dev
            .engine
            .take()
            .map(Engine::into_store)
            .expect("an engine runs");
        store.fail_writes_after(None);
        dev.dead.set(false);
        let consistent = guarantees::i11_store_consistent(&store);
        dev.engine = Some(Engine::new(store, dev.cfg.clone()).expect("valid settings"));
        dev.quiet = false;
        dev.waited = false;
        dev.paused = None;
        let name = dev.spec.name.clone();
        self.log(line);
        match consistent {
            Ok(v) => self.find_all(Judge::Engine, Some(&name), v),
            Err(e) => self.find(
                "I11",
                Judge::Engine,
                Some(&name),
                format!("store unreadable: {e}"),
            ),
        }
        self.observe(d);
    }

    // ----- ops --------------------------------------------------------------

    fn play(&mut self, op: &Op) {
        self.log(format!("op {}", crate::scenario::op_text(op)));
        match op {
            Op::Person { side, act } => {
                let applied = match side {
                    Side::Web => self.web_act(act),
                    Side::Device(name) => self.device_act(name, act),
                };
                self.note_hearth_contents();
                self.log(format!("  applied {applied}"));
                self.record(SimEvent::Person {
                    side: side.clone(),
                    act: act.clone(),
                    applied,
                });
            }
            Op::Admin(a) => {
                self.admin(a);
                self.note_hearth_contents();
                self.record(SimEvent::Admin(a.clone()));
            }
            Op::Fault { device, fault } => {
                self.fault(device, fault);
                self.record(SimEvent::Fault {
                    device: device.clone(),
                    fault: fault.clone(),
                });
            }
            Op::Confirm { device } => {
                self.confirm(device);
                self.record(SimEvent::Confirm {
                    device: device.clone(),
                });
            }
            Op::Settle => self.settle(),
            Op::Run(n) => self.run_steps(u64::from(*n)),
        }
    }

    fn wake_all(&mut self) {
        for dev in &mut self.devices {
            dev.quiet = false;
            dev.waited = false;
        }
    }

    fn web_act(&mut self, act: &Act) -> bool {
        let mut h = self.hearth.borrow_mut();
        let done = match act {
            Act::Create { path, content } => h.web_write(path, content_bytes(content), true),
            Act::Edit { path, content } => {
                h.at_path(path).is_some() && h.web_write(path, content_bytes(content), false)
            }
            Act::Mkdir { path } => h.web_mkdir(path),
            Act::Rename { from, to } => h.web_rename(from, to),
            Act::Delete { path } => h.web_delete(path),
            Act::Copy { from, to } => h.web_copy(from, to),
            Act::Retype { path, content } => match h.content_at(path) {
                Some(_) => h.web_delete(path) && h.web_mkdir(path),
                None => {
                    h.at_path(path).is_some()
                        && h.web_delete(path)
                        && h.web_write(path, content_bytes(content), true)
                }
            },
            Act::Symlink { .. } | Act::Touch { .. } => false,
        };
        drop(h);
        if let Act::Create { content, .. }
        | Act::Edit { content, .. }
        | Act::Retype { content, .. } = act
        {
            self.saved.insert(Hash::of(&content_bytes(content)));
        }
        if done {
            self.wake_all();
        }
        done
    }

    fn device_act(&mut self, name: &str, act: &Act) -> bool {
        let Some(d) = self.device_index(name) else {
            return false;
        };
        let shift = self.mtime_shift();
        let now_ns = self.time.now_ns();
        let dev = &mut self.devices[d];
        let lp = |s: &str| LocalPath::from_strs(&s.split('/').collect::<Vec<_>>());
        let disk = &mut dev.disk;
        let mut touched: Vec<LocalPath> = Vec::new();
        let ok = match act {
            Act::Create { path, content } => {
                let p = lp(path);
                touched.push(p.clone());
                !disk.exists(&p)
                    && disk
                        .person_write(&p, &content_bytes(content), shift)
                        .is_ok()
            }
            Act::Edit { path, content } => {
                let p = lp(path);
                touched.push(p.clone());
                disk.content(&p).is_some()
                    && disk
                        .person_write(&p, &content_bytes(content), shift)
                        .is_ok()
            }
            Act::Mkdir { path } => {
                let p = lp(path);
                touched.push(p.clone());
                disk.person_mkdir(&p).is_ok()
            }
            Act::Rename { from, to } => {
                let (a, b) = (lp(from), lp(to));
                touched.push(a.clone());
                touched.push(b.clone());
                disk.person_rename(&a, &b).is_ok()
            }
            Act::Delete { path } => {
                let p = lp(path);
                touched.push(p.clone());
                disk.person_delete(&p).is_ok()
            }
            Act::Copy { from, to } => {
                let (a, b) = (lp(from), lp(to));
                touched.push(b.clone());
                match disk.content(&a) {
                    Some(bytes) if !disk.exists(&b) => disk.person_write(&b, &bytes, shift).is_ok(),
                    _ => false,
                }
            }
            Act::Retype { path, content } => {
                let p = lp(path);
                touched.push(p.clone());
                if disk.content(&p).is_some() {
                    disk.person_delete(&p).is_ok() && disk.person_mkdir(&p).is_ok()
                } else {
                    disk.is_folder(&p)
                        && disk.person_delete(&p).is_ok()
                        && disk
                            .person_write(&p, &content_bytes(content), shift)
                            .is_ok()
                }
            }
            Act::Symlink { path, target } => {
                let p = lp(path);
                touched.push(p.clone());
                disk.person_symlink(&p, target).is_ok()
            }
            Act::Touch { path, when } => {
                let p = lp(path);
                touched.push(p.clone());
                let t = match when.as_str() {
                    "zero" => 0,
                    "future" => now_ns + 40 * 365 * 86_400 * 1_000_000_000,
                    _ => now_ns - 365 * 86_400 * 1_000_000_000,
                };
                disk.content(&p).is_some() && disk.person_set_mtime(&p, t).is_ok()
            }
        };
        if let Act::Create { content, .. }
        | Act::Edit { content, .. }
        | Act::Retype { content, .. } = act
        {
            self.saved.insert(Hash::of(&content_bytes(content)));
        }
        let dev = &mut self.devices[d];
        if ok {
            dev.quiet = false;
            dev.waited = false;
            if dev.watcher_miss {
                dev.watcher_miss = false;
            } else if let Some(e) = dev.engine.as_mut() {
                for p in touched {
                    e.notify(Event::FolderChanged(
                        p.parent().unwrap_or_else(LocalPath::root),
                    ));
                }
            }
        }
        ok
    }

    /// The modification time a person's program gives a save: usually now,
    /// sometimes in the future, at zero, or equal to the previous one
    /// ("time: mtimes in the future, at zero, and equal across a content
    /// change", docs/sync.md 7.3).
    fn mtime_shift(&mut self) -> i64 {
        match self.rng.below(20) {
            0 => 400 * 86_400 * 1_000_000_000,
            1 => -self.time.now_ns(),
            2 => -1_000_000,
            _ => 0,
        }
    }

    fn admin(&mut self, a: &Admin) {
        let mut h = self.hearth.borrow_mut();
        match a {
            Admin::ShareArrive(p) => {
                h.set_share_present(p, true);
            }
            Admin::ShareLeave(p) => {
                h.set_share_present(p, false);
            }
            Admin::Restore => {
                h.restore();
            }
            Admin::Restart => h.restart(),
            Admin::CursorExpire => h.expire_cursors(),
            Admin::EmptyTrash => h.empty_trash(),
            Admin::Refuse(p, code) => {
                let r = match code.as_str() {
                    "locked" => Refusal::Locked,
                    "quota" => Refusal::Quota,
                    "virus" => Refusal::Infected,
                    _ => Refusal::Forbidden,
                };
                h.refused.insert(p.clone(), r);
            }
            Admin::Unrefuse(p) => {
                h.refused.remove(p);
            }
            Admin::NewInstance => h.new_instance(),
            Admin::Quota(n) => h.quota = Some(*n),
            Admin::BackendChange(p, c) => {
                h.backend_change(p, content_bytes(c));
            }
            Admin::HashAll => h.web_hash_all(),
        }
        drop(h);
        if let Admin::BackendChange(_, c) = a {
            self.saved.insert(Hash::of(&content_bytes(c)));
        }
        self.wake_all();
    }

    fn fault(&mut self, name: &str, f: &Fault) {
        let Some(d) = self.device_index(name) else {
            return;
        };
        let dev = &mut self.devices[d];
        dev.quiet = false;
        dev.waited = false;
        let disk_at = |dev: &Device, n: u32| dev.disk.calls() + u64::from(n.max(1));
        match f {
            Fault::Offline => dev.link.faults.offline = true,
            Fault::Online => {
                dev.link.faults.offline = false;
                if let Some(e) = dev.engine.as_mut() {
                    e.notify(Event::NetworkChanged);
                }
            }
            Fault::Drop(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.drop_at.insert(at);
            }
            Fault::Stall(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.stall_at.insert(at);
            }
            Fault::LoseAnswer(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.lose_at.insert(at);
            }
            Fault::Throttle(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.throttle_at.insert(at);
            }
            Fault::ServerError(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.error_at.insert(at);
            }
            Fault::Unavailable(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.unavailable_at.insert(at);
            }
            Fault::Duplicate(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.duplicate_at.insert(at);
            }
            Fault::KillAtRequest(n) => {
                let at = dev.link.at(u64::from(*n));
                dev.link.faults.kill_at.insert(at);
            }
            Fault::Corrupt(n) => {
                let at = dev.link.download_at(u64::from(*n));
                dev.link.faults.corrupt_read_at.insert(at);
            }
            Fault::Crash(n) => {
                dev.disk.faults.kill_at = Some(disk_at(dev, *n));
                dev.power_on_death = false;
            }
            Fault::PowerCut(n) => {
                dev.disk.faults.kill_at = Some(disk_at(dev, *n));
                dev.power_on_death = true;
            }
            Fault::StoreCut(n) => {
                if let Some(e) = dev.engine.as_mut() {
                    e.store_mut().fail_writes_after(Some(*n as usize));
                    dev.store_cut = true;
                }
            }
            Fault::DiskFull(n) => {
                dev.disk.faults.full_at = Some(dev.disk.writes() + u64::from((*n).max(1)));
            }
            Fault::Deny(p) => {
                let keys = path_keys(&dev.disk, p);
                dev.disk.faults.denied.insert(keys);
            }
            Fault::InUse(p) => {
                let keys = path_keys(&dev.disk, p);
                dev.disk.faults.in_use.insert(keys);
            }
            Fault::Bitrot(n) => {
                dev.disk.faults.bitrot_at = Some(dev.disk.reads() + u64::from((*n).max(1)))
            }
            Fault::Skew(s) => dev.clock.skew(*s),
            Fault::RootVanish => dev.disk.root_vanish(),
            Fault::RootBack => dev.disk.root_back(),
            Fault::RootReplaced => dev.disk.root_replace(),
            Fault::WatcherOverflow => {
                if let Some(e) = dev.engine.as_mut() {
                    e.notify(Event::WatcherOverflow);
                }
            }
            Fault::WatcherMiss => dev.watcher_miss = true,
            Fault::DbDeleted => {
                self.report.crashes += 1;
                dev.engine = None;
                let store = SimStore::new(MemStore::new(), dev.dead.clone());
                dev.engine = Some(Engine::new(store, dev.cfg.clone()).expect("valid settings"));
                dev.link.forget_seen();
                dev.paused = None;
                dev.obs = None;
            }
        }
    }

    fn confirm(&mut self, name: &str) {
        let Some(d) = self.device_index(name) else {
            return;
        };
        let dev = &mut self.devices[d];
        let Some(e) = dev.engine.as_mut() else { return };
        match dev.paused.take() {
            Some(PauseReason::MassChange(v)) => e.approve_mass_change(v.token),
            Some(PauseReason::InstanceChanged { .. }) => {
                if let Err(err) = e.confirm_new_instance() {
                    let name = name.to_owned();
                    self.find(
                        "run",
                        Judge::Run,
                        Some(&name),
                        format!("confirm failed: {err}"),
                    );
                    return;
                }
            }
            Some(_) => e.resume(),
            None => {}
        }
        let dev = &mut self.devices[d];
        dev.quiet = false;
        dev.waited = false;
    }

    // ----- settling ---------------------------------------------------------

    /// Faults stop, everything comes back and settles; then convergence and
    /// quiet are judged.
    fn settle(&mut self) {
        self.report.settles += 1;
        for d in 0..self.devices.len() {
            let dev = &mut self.devices[d];
            dev.link.clear_faults();
            dev.disk.faults = Default::default();
            dev.watcher_miss = false;
            if dev.disk.root_state() != RootState::Present {
                dev.disk.root_back();
            }
            if dev.store_cut {
                if let Some(e) = dev.engine.as_mut() {
                    e.store_mut().fail_writes_after(None);
                }
                dev.store_cut = false;
            }
            if let Some(e) = dev.engine.as_mut() {
                e.notify(Event::NetworkChanged);
            }
            dev.quiet = false;
            dev.waited = false;
            // The host fixes what it can: the disk is back, space is free.
            if matches!(
                dev.paused,
                Some(PauseReason::RootUnavailable | PauseReason::DiskFull)
            ) && let Some(e) = dev.engine.as_mut()
            {
                e.resume();
                dev.paused = None;
            }
        }
        let start = self.tick;
        loop {
            if self.stop() {
                return;
            }
            let busy = self.devices.iter().any(|d| d.paused.is_none() && !d.quiet);
            if !busy {
                break;
            }
            if self.tick - start > self.cfg.settle_bound {
                let busy: Vec<String> = self
                    .devices
                    .iter()
                    .filter(|d| d.paused.is_none() && !d.quiet)
                    .map(|d| d.spec.name.clone())
                    .collect();
                self.find(
                    "I7",
                    Judge::World,
                    None,
                    format!(
                        "not settled within {} steps: {busy:?} still busy",
                        self.cfg.settle_bound
                    ),
                );
                return;
            }
            self.run_steps(1);
        }
        self.log(format!("settled after {} steps", self.tick - start));
        self.judge_settled();
        if !self.stop() {
            self.judge_quiet();
        }
        self.hearth.borrow_mut().take_backup();
        self.record(SimEvent::Settled);
    }

    /// I8, I9, I10 from the engine's functions, and the world compared:
    /// every device's disk against Hearth.
    fn judge_settled(&mut self) {
        let tree = self.hearth.borrow().person_tree();
        for d in 0..self.devices.len() {
            let name = self.devices[d].spec.name.clone();
            if let Some(p) = &self.devices[d].paused {
                let word = pause_word(p);
                self.find(
                    "I7",
                    Judge::World,
                    Some(&name),
                    format!("paused at settle ({word}) without a confirmation in the scenario"),
                );
                continue;
            }
            let Some(obs) = self.devices[d].obs.clone() else {
                continue;
            };
            for p in &obs.problems {
                self.log(format!(
                    "  {name} lists {:?} {:?}: {}",
                    p.kind, p.path, p.reason
                ));
            }
            let copies = self.devices[d]
                .engine
                .as_ref()
                .map(Engine::conflict_copies)
                .and_then(Result::ok)
                .unwrap_or_default();
            self.find_all(Judge::Engine, Some(&name), guarantees::i8_converged(&obs));
            self.find_all(
                Judge::Engine,
                Some(&name),
                guarantees::i9_conflict_copies(&obs, &copies),
            );
            self.find_all(
                Judge::Engine,
                Some(&name),
                guarantees::i10_problems_listed(&obs),
            );
            if let Some(store) = self.devices[d].engine.as_ref().map(Engine::store) {
                match guarantees::i11_store_consistent(store) {
                    Ok(v) => self.find_all(Judge::Engine, Some(&name), v),
                    Err(e) => self.find("I11", Judge::Engine, Some(&name), e.to_string()),
                }
            }
            let v = judge::disk_matches_hearth(
                &tree,
                &self.devices[d].disk,
                &obs,
                &self.devices[d].cfg,
            );
            for x in v {
                self.find("I8", Judge::World, Some(&name), x);
            }
        }
    }

    /// I7's second half: once settled, an engine makes no request but the
    /// wait and changes nothing on its disk.
    fn judge_quiet(&mut self) {
        for d in 0..self.devices.len() {
            if self.devices[d].paused.is_some() {
                continue;
            }
            self.devices[d].quiet = false;
            self.devices[d].waited = false;
            let before = self.devices[d].disk.files();
            let mut requests = Vec::new();
            for _ in 0..4 {
                let dev = &mut self.devices[d];
                let Some(e) = dev.engine.as_mut() else { break };
                let mut env = Env {
                    fs: &mut dev.disk,
                    remote: &mut dev.link,
                    clock: &*dev.clock,
                    random: &mut dev.random,
                    scheduler: &mut dev.sched,
                };
                let out = e.step(&mut env);
                if let Ok(StepOutcome::Idle { .. }) = out {
                    let _ = e.wait_remote(&mut env, 0);
                }
                requests.extend(dev.link.take_log());
            }
            let dev = &mut self.devices[d];
            dev.quiet = true;
            let name = dev.spec.name.clone();
            let busy: Vec<String> = requests
                .iter()
                .filter(|r| r.name != "wait")
                .map(|r| format!("{} {:?}", r.name, r.path))
                .collect();
            let after = dev.disk.files();
            if !busy.is_empty() {
                self.find(
                    "I7",
                    Judge::World,
                    Some(&name),
                    format!("requests after settling: {busy:?}"),
                );
            }
            if before != after {
                self.find(
                    "I7",
                    Judge::World,
                    Some(&name),
                    format!(
                        "disk changed after settling: {}",
                        disk_change(&before, &after)
                    ),
                );
            }
            self.report.requests += requests.len() as u64;
        }
    }

    /// For the determinism test: the log so far.
    pub fn log_lines(&self) -> &[String] {
        &self.report.log
    }
}

/// The world as a recorder sees it.
fn world_view<'a>(hearth: &'a Rc<RefCell<Hearth>>, devices: &'a [Device]) -> WorldView<'a> {
    WorldView {
        hearth,
        devices: devices
            .iter()
            .map(|d| DeviceView {
                name: &d.spec.name,
                disk: &d.disk,
                obs: d.obs.as_ref(),
                online: !d.link.faults.offline,
            })
            .collect(),
    }
}

fn path_keys(disk: &SimDisk, p: &str) -> Vec<Vec<u8>> {
    p.split('/')
        .map(|c| disk.kind().key(c.as_bytes()))
        .collect()
}

/// One word for a pause, for logs.
pub fn pause_word(p: &PauseReason) -> &'static str {
    match p {
        PauseReason::RootUnavailable => "root",
        PauseReason::InstanceChanged { .. } => "instance",
        PauseReason::MassChange(_) => "mass_change",
        PauseReason::SignedOut(_) => "signed_out",
        PauseReason::ClientRefused(_) => "client_refused",
        PauseReason::ApiVersion => "api_version",
        PauseReason::DiskFull => "disk_full",
        PauseReason::NoHomeMount => "no_home_mount",
    }
}

/// A line saying what changed between two lists of files.
fn disk_change(before: &[DiskFile], after: &[DiskFile]) -> String {
    let b: BTreeMap<String, Hash> = before.iter().map(|f| (f.path.display(), f.hash)).collect();
    let a: BTreeMap<String, Hash> = after.iter().map(|f| (f.path.display(), f.hash)).collect();
    let mut parts = Vec::new();
    for (p, h) in &a {
        match b.get(p) {
            None => parts.push(format!("+{p}")),
            Some(x) if x != h => parts.push(format!("~{p}")),
            _ => {}
        }
    }
    for p in b.keys() {
        if !a.contains_key(p) {
            parts.push(format!("-{p}"));
        }
    }
    parts.join(" ")
}

/// Whether the phase is paused (for recorders).
pub fn paused_word(obs: &Observation) -> Option<&'static str> {
    match &obs.phase {
        Phase::Paused(p) => Some(pause_word(p)),
        _ => None,
    }
}
