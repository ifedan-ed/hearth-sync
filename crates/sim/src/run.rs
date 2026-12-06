//! The runner: plays a scenario against real engines in the simulated
//! world, with faults, crashes and settling, and has every step judged.
//!
//! A run, from one seed (docs/sync.md 7.3):
//!
//! 1. The world is built: Hearth with its mounts, one disk, link, clock
//!    and engine per device.
//! 2. The ops are played in order. Between two ops the engines run a
//!    number of steps the seed chooses, or exactly n where the scenario
//!    says `run n` in between (`run 0`: none), one device at a time, the
//!    device chosen by the seed; so people act at any moment, also in the
//!    middle of a transfer, and a named scenario can say exactly when.
//! 3. Every engine step is judged, the step a process dies or the power
//!    is cut in included, and the first step after a deleted database
//!    (`judge::step`; I11 after every crash).
//! 4. At `settle` (and at the end) standing conditions are lifted (the
//!    network returns, the root comes back, space is freed, Hearth serves
//!    again) and the engines run until each is quiet: idle, and Hearth's
//!    wait has nothing new. Numbered faults stay armed until they happen.
//!    Then convergence and quiet are judged (`judge::settled`,
//!    `judge::quiet`).
//!
//! Invariants:
//!
//! - One thread, no real time, every choice from a generator split from
//!   the scenario's seed by a fixed label: the same scenario gives the
//!   same log, byte for byte (I13). The log has no address, pointer or
//!   real time in it.
//! - People, the operator and faults act only between engine steps, with
//!   one exception that is recorded as theirs: a file another program
//!   rewrites while the engine reads it (`SimDisk::take_replaced`).
//! - An engine is given no event the scenario does not name (R25): a
//!   network change is told to it when its network came back, or when
//!   the scenario says `fault network-change`.
//! - Every engine step is judged with the observation and the files from
//!   before it; there is always such an observation (it is read when the
//!   world is built and after a database is deleted). No step is left
//!   out because a process died in it.
//! - The first finding stops the run: what follows a broken guarantee
//!   says nothing more, and it is the first that is shrunk and replayed.
//! - A numbered fault is never cleared: it happens, or the run ends with
//!   it armed, and then it is counted (`RunReport::faults_armed`,
//!   `faults_fired`) and, where the run requires its faults, found.
//! - A paused device is not stepped, except for the two steps that check
//!   it does nothing (`judge::paused_step`).
//!
//! A crash is the engine dropped and a new one built on the same store,
//! after the process died at a numbered disk call or request (with the
//! disk as a killed process or a power cut leaves it), or inside a commit
//! of the store. Deleting the database is a new engine on an empty store.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hearth_sync_core::engine::{EngineError, Event, PauseReason, StepOutcome, WaitOutcome};
use hearth_sync_core::guarantees::{self, DiskFile, Violation};
use hearth_sync_core::ids::{Hash, MountId, NodeId, OpId};
use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath};
use hearth_sync_core::observe::{LocalView, Observation, Phase};
use hearth_sync_core::store::{Store, StoreError};
use hearth_sync_core::tree::{OpKind, OpState, ProblemKind};
use hearth_sync_core::{Clock, Config, Engine, Env, MemStore};

use crate::clock::{SimClock, WorldTime};
use crate::disk::{Death, DiskMoment, RootState, SimDisk};
pub use crate::finding::{Finding, Judge, Outcome};
use crate::hearth::{Hearth, Refusal, Service};
use crate::judge::{self, Found, Witness};
use crate::link::{
    Link, Logged, NetFault, Outcome as Answer, RESTORE_FOUND, RESTORE_UNDER_WRITE, Standing,
    WriteFacts,
};
use crate::record::{DeviceView, Recorder, SimEvent, WorldView};
use crate::rng::SimRng;
use crate::scenario::{
    Act, Admin, DeviceSpec, Expect, Fault, Item, Op, RaceKind, RaceOrder, RefuseCode, Scenario,
    Side, content_bytes, op_text, race_content,
};
use crate::store::{BoundaryWatch, SimStore};
use unicode_normalization::UnicodeNormalization;

/// A deliberate breach of a guarantee by the world itself, for the tests
/// that show the judges see it (tests/judges.rs). Never set by a set of
/// runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sabotage {
    /// In the step a device's process next dies, this file is removed
    /// from its disk as a faulty engine would remove it.
    RemoveAtDeath(String),
    /// In the first engine step after a device's database was deleted,
    /// this file is removed likewise.
    RemoveAfterLostDatabase(String),
    /// In the first engine step after this tick, this file is moved from
    /// its name straight into the computer's trash, unexamined, as an
    /// engine that never makes the conflict copy would move it.
    TrashAfter(u64, String),
    /// In the first engine step after this tick, this file is removed as
    /// a faulty engine would remove it: for a person's own file at an
    /// engine name, only the MQ5 judge sees it (an ordinary file's
    /// removal is the death sabotages' case).
    RemoveAfter(u64, String),
    /// At every settled point, the device's observation also lists this
    /// path with a reason nothing in the world gives (`NotSelected`): an
    /// untrue listing only I10 sees (review N37).
    FalseListing(String),
    /// At the first settled point after this tick, Hearth holds two
    /// conflict copies of this file's present content beside it, as an
    /// engine that copies one losing version twice would leave them: only
    /// I9 sees it (review N37).
    CopyTwiceAfter(u64, String),
    /// In the first engine step after this tick, one byte of this synced
    /// file changes on the disk with its size and times kept, as a
    /// download put in place unverified would leave it: only I5 sees it
    /// (review N37).
    FlipAfter(u64, String),
    /// At the first settled point, the person's move of the item now at
    /// the second path is put back to the first, on the device and on
    /// Hearth alike, as an engine that undoes a person's rename would
    /// leave both: the trees agree, and only the world's rule that a
    /// person's move is not undone sees it (`undone_moves`).
    UndoMove(String, String),
    /// A file the person moved from the first path to the second, across
    /// the edge of the primary store: in the first engine step after the
    /// move, while Hearth still holds the file at the first path and
    /// nothing at the second, its delete is sent on the device's link
    /// ahead of the engine's own requests, on the condition of its
    /// present content, as an engine that deletes the half the item left
    /// before copying it would send it. Home's trash keeps the bytes, so
    /// only the world's judge `edge` sees it.
    DeleteBeforeCopy(String, String),
}

/// The settings of a run.
#[derive(Clone, Debug)]
pub struct RunConfig {
    /// The most engine steps one settle may take (I7's bound).
    pub settle_bound: u64,
    /// The most engine steps between two ops.
    pub max_interleave: u32,
    /// Whether a numbered fault that never happened is a finding. Named
    /// scenarios are written to provoke their faults, so there it is; a
    /// generated scenario arms faults blindly, so there they are counted.
    pub require_faults: bool,
    /// Whether an act of a person or the operator that cannot be carried
    /// out is a finding (`scenario[Run]`, at the act). A named scenario
    /// says what happens, so an act it names that does not happen makes
    /// it untrue (review N25); a generated scenario's acts are drawn
    /// blindly and one that finds nothing to act on is only logged.
    pub require_acts: bool,
    /// See `Sabotage`.
    pub sabotage: Option<Sabotage>,
    /// Whether the log of a run the model judged carries what the model's
    /// trace holds at every step (`--model-trace`), not only at the steps
    /// its findings name: the whole trace for the model's author, whose
    /// own replay runs the stand-in and not the engine.
    pub model_trace: bool,
}

impl RunConfig {
    /// The settings for scenarios written by hand: each must meet the
    /// faults it arms.
    #[must_use]
    pub fn named() -> RunConfig {
        RunConfig {
            settle_bound: 20_000,
            max_interleave: 12,
            require_faults: true,
            require_acts: true,
            sabotage: None,
            model_trace: false,
        }
    }

    /// The settings for generated scenarios: faults that never happen are
    /// counted, not found.
    #[must_use]
    pub fn generated() -> RunConfig {
        RunConfig {
            require_faults: false,
            require_acts: false,
            ..RunConfig::named()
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
    /// The steps in which a process died.
    pub deaths: Vec<u64>,
    /// Settles carried out.
    pub settles: u64,
    /// Numbered faults armed.
    pub faults_armed: u64,
    /// Numbered faults that happened.
    pub faults_fired: u64,
    /// Power cuts that took at least one batch from the state database
    /// (`SimStore::power_cut`): that the cut reaches the window between a
    /// commit and its `sync` at all.
    pub db_cuts_losing: u64,
    /// Whether the reference model judged the run: none when it was not
    /// asked to, false when it has no words for something in the scenario.
    pub model_judged: Option<bool>,
    /// What was found.
    pub findings: Vec<Finding>,
    /// Calls the two judges of the durability boundary judged differently
    /// (`store::Crossed::disagreements`): reported with the set's
    /// disagreements, whatever the run's outcome.
    pub disagreements: Vec<String>,
    /// The log, for people and for I13.
    pub log: Vec<String>,
}

impl RunReport {
    /// Whether anything was found.
    #[must_use]
    pub fn failed(&self) -> bool {
        !self.findings.is_empty()
    }

    /// How the run ended, as the lists of expected failures write it.
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        Outcome::of(&self.findings)
    }

    /// A digest of the log (I13 compares two runs by it, and by the log).
    #[must_use]
    pub fn digest(&self) -> Hash {
        Hash::of(self.log.join("\n").as_bytes())
    }

    /// The first findings, one line each.
    #[must_use]
    pub fn summary(&self, n: usize) -> String {
        self.findings
            .iter()
            .take(n)
            .map(Finding::line)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The engine settings every simulated device uses: the plan's values,
/// with transfer sizes small enough that files of a few kilobytes take the
/// paths a large file takes (sessions, chunks, ranges, the hash check).
#[must_use]
pub fn sim_config(spec: &DeviceSpec) -> Config {
    let mut c = Config::recommended(&spec.name, crate::probe::sim_volume(spec.volume));
    c.small_file_max = 4 << 10;
    c.chunk_size = 2 << 10;
    c.range_size = 4 << 10;
    c.copy_check_min = 1 << 10;
    c.disk_reserve_bytes = 0;
    c
}

/// The items a race of `kind` may change: those of the operations in
/// flight that are on the disk outside the engine's own places, by op id
/// (the observation lists them in id order), each swap's other members
/// with its first; one per path. Each with its operation, the durable
/// point it stands at, its path, whether it is a file, and its node.
fn race_targets(
    obs: &Observation,
    disk: &SimDisk,
    kind: RaceKind,
    members: &BTreeMap<OpId, Vec<NodeId>>,
) -> Vec<(OpId, String, LocalPath, bool, NodeId)> {
    let in_flight = obs.ops.iter().flat_map(|o| {
        std::iter::once(o.node)
            .chain(members.get(&o.id).into_iter().flatten().copied())
            .map(move |node| (o, node))
    });
    let mut targets: Vec<(OpId, String, LocalPath, bool, NodeId)> = Vec::new();
    for (o, node) in in_flight {
        let Some(p) = obs.node(node).and_then(|n| n.local_path.clone()) else {
            continue;
        };
        // Only names a scenario's text can say (UTF-8, as acts are
        // written).
        let text = p.0.iter().all(|n| n.as_str().is_some());
        if p.0.is_empty() || !text || judge::engine_path(&p) || !disk.exists(&p) {
            continue;
        }
        let file = disk.content(&p).is_some();
        if kind == RaceKind::Edit && !file {
            continue;
        }
        if targets.iter().all(|t| t.2 != p) {
            targets.push((o.id, o.state.clone(), p, file, node));
        }
    }
    targets
}

/// The members of every swap of names in the journal that is still
/// carried out (not `Interrupted`, which keeps its first member alone),
/// by operation; the first member is the operation's own node, and is
/// left out here.
fn swap_members_in_flight(store: &dyn Store) -> Result<BTreeMap<OpId, Vec<NodeId>>, StoreError> {
    let mut out = BTreeMap::new();
    for o in store.ops()? {
        if o.kind != OpKind::SwapRemote || o.state == OpState::Interrupted {
            continue;
        }
        let nodes: Vec<NodeId> = store
            .swap_members(o.id)?
            .into_iter()
            .map(|m| m.node)
            .filter(|n| *n != o.node)
            .collect();
        out.insert(o.id, nodes);
    }
    Ok(out)
}

/// How many times in a row one request, for one path, with one answer
/// proves a loop while settling (I7). Far above anything that ends: the
/// largest file of a scenario is read or sent in a few dozen requests,
/// which is the most that one name, path and outcome repeat in a run
/// that makes progress.
const LOOP_PROOF: u64 = 1000;

/// How many steps of a device at a settled point are judged for quiet:
/// each is an ordinary step (`World::step`) that may only wait (I7).
const QUIET_STEPS: u8 = 4;

/// How far ahead a timer may be for a settling run to wait for it: the
/// longest backoff (`Config::backoff_cap_ms`, five minutes) and a margin.
/// The hourly retry of listed items and the six-hourly rescan are waited
/// for only when a scenario lets the time pass (`wait`) or a change
/// was missed by the watcher (then the rescan is what finds it).
const RETRY_HORIZON_NS: i64 = 600 * 1_000_000_000;

/// One device of a run.
#[allow(clippy::struct_excessive_bools)] // separate facts of a device's state, none a mode of another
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
    /// The engine's observation after its last step.
    obs: Option<Observation>,
    paused: Option<PauseReason>,
    /// Idle, and the last wait said nothing was new.
    quiet: bool,
    /// The last step was idle and a wait followed it.
    waited: bool,
    /// The time (ns on the device's clock) the last wait said Hearth may
    /// be asked again, when it could not be asked or did not answer.
    retry_at: Option<i64>,
    /// A cut inside the n-th write of the database is armed.
    store_cut: Option<u32>,
    /// The watcher misses the next change.
    watcher_miss: bool,
    /// Until this world time a change the watcher missed may be waiting
    /// for the periodic scan, or an item a closed file blocked for the
    /// engine's slow retry (`files_closed`): settling lets the time pass
    /// to it.
    missed_until: Option<i64>,
    /// The scenario's `confirm` stands: every pause of the device is
    /// answered, up to the end of the next settle.
    confirm_pending: bool,
    /// The root came back (the scenario's `root-back`, or the host
    /// plugging it in) and a pause for it has not been resumed since: the
    /// host resumes the engine once for it (`host_fixes`).
    root_came_back: bool,
    /// The device's database was lost and no settled point came since: a
    /// root pause with the root present is then the engine's question
    /// whether the folder there is its root (`answer_pause`).
    database_lost: bool,
    /// When this device's engine asked to be woken, on its own clock, as
    /// it last went quiet: a timer further off than the retry horizon. If
    /// the world's clock passes it while another device's timers move
    /// time on, the device runs again before the settled point (quick
    /// 24200: Desk's slow-timer retry fell in the two hours Lap's timers
    /// took, and ran in the quiet steps after the settled point).
    wake_at: Option<i64>,
    /// How many pauses the standing `confirm` has answered.
    answered: u32,
    /// The kinds of pause (`pause_word`) the standing `confirm` has
    /// answered: one for a standing condition is answered once, and a
    /// pause of another kind is a new question (quick 22158: a root pause
    /// answered, then the new instance found).
    answered_kinds: BTreeSet<&'static str>,
    /// Steps still to be judged for quiet after a network change at a
    /// settled point (R25).
    quiet_watch: u8,
    /// Acks this device sent since its quiet steps began: R25 lets a
    /// settled device send one per mount, after its last batch.
    quiet_acks: usize,
    /// Its database was just deleted and it has not stepped since.
    lost_database: bool,
    /// The next death of its process takes the database with it
    /// (`fault crash-db-lost`).
    lose_database_at_death: bool,
    /// The paths a standing `deny` covers (as the scenario gave them): when
    /// a settle lifts it, the watcher reports the change of permissions
    /// there, as inotify's `IN_ATTRIB` and its kin do.
    denied_paths: Vec<String>,
    /// The paths `fault in-use` holds open, in order, so a settle can say
    /// which it closes (the model's `in-use-end`).
    in_use_paths: Vec<String>,
    /// Joins Hearth carried out for this device while it was away, to be
    /// judged with its next step.
    joined: Vec<Logged>,
    /// Contents another program wrote into a file at one of the engine's
    /// places during the engine step being recorded (`fault
    /// edit-after-rename`): a recorder shows them in the device's
    /// temporary places at that step's records, though the step may have
    /// taken the file back to its name before it ended
    /// (docs/model-needs.md: "the write shows in the device's
    /// `temporary` at the engine step it happened in"). Set while the
    /// step's records are made, empty at every other moment.
    written_under_temporary: Vec<Hash>,
    /// The disk at the moment of that write, inside the step being
    /// recorded (`SimDisk::take_moment`): the step's records up to it
    /// show the disk as it stood then. Set while the step's records are
    /// made, none at every other moment.
    moment: Option<DiskMoment>,
    /// What the world's judge remembers of it.
    witness: Witness,
    /// Numbered faults armed, by word, with the scenario's line.
    armed: Vec<(&'static str, String)>,
    /// How many of each word happened.
    fired: BTreeMap<&'static str, usize>,
    /// How many requests of each name it has sent in the run so far.
    sent: BTreeMap<&'static str, u64>,
    /// `sent` as it stood when the last settle ended, and as it stood when
    /// the one before it ended (where the last round began):
    /// `expect sent-in-round` counts from the second.
    sent_at_settle: BTreeMap<&'static str, u64>,
    sent_at_round_start: BTreeMap<&'static str, u64>,
    /// Its last request (name, path, outcome) and how many times in a
    /// row it has now sent exactly that, with nothing else in between.
    repeated: (String, u64),
    /// An armed `race`: what the person will do, how many more engine
    /// steps that start with an operation in flight on an item of the
    /// disk come before it (1: the next such step), the content token it
    /// saves where it saves bytes (`race_content`), and when the engine
    /// hears of it.
    race: Option<(RaceKind, u32, String, RaceOrder)>,
    /// An armed `place`: whether a folder, the path, the content a file
    /// gets, and how many more steps with the operation in flight pass
    /// before it.
    place: Option<(bool, String, String, u32)>,
    /// An armed `place-at-copy`: whether a folder, the path of the file
    /// whose conflict copy is about to be made, and the content.
    place_at_copy: Option<(bool, String, String)>,
    /// An armed `after-crash`: the deaths still to come before it, the
    /// kind, the two paths, the content.
    after_crash: Option<(u32, RaceKind, String, String, String)>,
    /// The process died with an `after-crash` armed: the person acts
    /// before the device's next step.
    after_crash_due: bool,
    /// What a race changed that the watcher has not told the engine yet.
    late_watch: Option<LateWatch>,
    /// A `then-scan` race whose change the engine was told of at once,
    /// until the engine is seen to have read it before the raced step.
    then_scan: Option<ThenScan>,
    /// The person's own moves and renames on this device since the last
    /// settled point, by the item's file id: (where it was, where the
    /// person put it). The latest move of an item stands; a person's
    /// delete at or above where it went drops it (`undone_moves`).
    person_moves: BTreeMap<u128, (LocalPath, LocalPath, i64)>,
    /// Since the last settled point somebody other than this device's
    /// person may have moved its items on Hearth (a web act other than a
    /// create, edit or new folder; an operator's act; another device's
    /// move, delete or retype), or a move it sent was refused 403 and
    /// rightly rolled back (R18): no undone move is judged then.
    moves_excused: bool,
}

impl Device {
    /// The engine's process starts again on its store, as after a death
    /// or a clean stop: what the old process held in memory is gone, its
    /// database is kept. The store's consistency as the new process
    /// finds it (I11).
    fn start_again(&mut self) -> Result<Vec<hearth_sync_core::guarantees::Violation>, String> {
        let mut store = self
            .engine
            .take()
            .map(Engine::into_store)
            .expect("an engine runs");
        store.fail_writes_after(None);
        self.dead.set(false);
        let consistent = guarantees::i11_store_consistent(&store).map_err(|e| e.to_string());
        let mut engine = Engine::new(store, self.cfg.clone()).expect("valid settings");
        // A database cut armed and not yet met counts again from the
        // restart: the store keeps no count across one.
        if let Some(n) = self.store_cut {
            engine.store_mut().fail_writes_after(Some(n as usize));
        }
        self.engine = Some(engine);
        self.quiet = false;
        self.waited = false;
        self.paused = None;
        self.witness.restarted(false);
        consistent
    }
}

impl Device {
    /// Another program closed files it held open on this device, at world
    /// time `now_ns` (the scenario's `in-use-end`, or a settle lifting
    /// every `in-use`). Nothing tells the engine a file was closed: it
    /// tries the item again on its slow timer (3.10, R46), armed at its
    /// last failure and so due within `problem_retry_s` of now. Settling
    /// lets time pass to that retry, as to the periodic scan after a
    /// missed change (the model: a settled device lists `in_use` only
    /// while the file is in use). Quick seed 20307 closed its file before
    /// the settle and had no such wait: the listing stood at the settled
    /// point, for a file nobody held open.
    fn files_closed(&mut self, now_ns: i64) {
        let slow = i64::try_from(self.cfg.problem_retry_s)
            .unwrap_or(i64::MAX / 2)
            .saturating_mul(1_000_000_000);
        let until = now_ns.saturating_add(slow.saturating_add(1));
        self.missed_until = Some(self.missed_until.map_or(until, |t| t.max(until)));
    }

    /// A permission the disk refused the engine came back at world time
    /// `now_ns` (`deny-end`, or a settle lifting every `deny` and
    /// `read-only`). The host's event names the folder that holds the
    /// path (its attributes changed), and a read of that folder wakes only
    /// the denied items in it; a write refused deeper down the engine
    /// looks at again on its slow timer, within one `problem_retry_s`
    /// (E39, E47: `wake_denied_writes`). Settling lets time pass to that
    /// look, as for a file closed (quick seed 22598 on core-fix-hash
    /// 0eaf242: a folder refused inside a top folder made read-only stayed
    /// listed `denied` at the next settled point, the run giving the slow
    /// look no time).
    fn permission_back(&mut self, now_ns: i64) {
        self.files_closed(now_ns);
    }

    /// The root is there again after it was missing, replaced or another
    /// volume's (`root-back`, or the host plugging the disk in while
    /// settling). The host's watcher saw nothing while the volume was
    /// away, and a disk pulled or cut keeps or loses changes nobody was
    /// told of, so the host says it was not watching for a while:
    /// `WatcherOverflow`, which the engine answers with a full scan
    /// (docs/core-design.md, "Telling the engine what happened"). Quick
    /// seed 165 had no such word: a delete the cut undid stood on the
    /// disk unseen until the six-hourly scan.
    fn root_returned(&mut self) {
        self.quiet = false;
        self.root_came_back = true;
        if let Some(e) = self.engine.as_mut() {
            e.notify(Event::WatcherOverflow);
        }
    }
}

/// The watcher's word of a race's change, held back until the operation
/// it raced has run (`Fault::Race`).
struct LateWatch {
    /// The paths the person's acts touched.
    paths: Vec<LocalPath>,
    /// The operation raced, and the durable point it was at.
    op: OpId,
    state: String,
    /// The most further steps the word is held for: a watcher is late,
    /// not deaf.
    steps_left: u8,
}

/// A `then-scan` race waiting to be seen in its order: the engine reads
/// the change (its picture of the item changes) while the raced
/// operation is still at the point it was raced at.
struct ThenScan {
    /// The operation raced, and the durable point it was at.
    op: OpId,
    state: String,
    /// The raced item's node, and the engine's picture of it on the disk
    /// (its local view and path) when the person changed it.
    node: NodeId,
    picture: Option<(Option<LocalView>, Option<LocalPath>)>,
    /// The most further steps the engine may take to read it.
    steps_left: u8,
}

/// How many engine steps after the raced one the watcher's word of a
/// race may be held while the operation is still at the same point.
const LATE_WATCH_STEPS: u8 = 8;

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
    /// Every content Hearth held at some moment (R27's "a content both
    /// sides had").
    hearth_ever: BTreeSet<Hash>,
    /// Contents of downloads altered in flight whose answer
    /// carried no hash (R19): the plan verifies those by size and etag
    /// only, so they may be placed and recorded as synced (the lead's
    /// ruling on quick 22798, 2026-12-05; `Link::take_unverified`). R27
    /// and I4 take them as Hearth's side of the download; I8 at rest
    /// still holds the device to Hearth's bytes once Hearth knows their
    /// hash.
    unverified: BTreeSet<Hash>,
    /// Contents a backend act replaced behind Hearth's back on a mount
    /// with versions, until someone saves them again: R52's accepted risk
    /// (`judge::StepFacts::let_go`).
    outside_changed: BTreeSet<Hash>,
    /// Contents that left Hearth's files, versions and trash through a
    /// change made on Hearth, each with who made it ("hearth" for the web
    /// and the operator, else the device whose write it was): the owner's
    /// ruling of 2026-12-06, "Hearth is source of truth". A device takes
    /// Hearth's state; synced content Hearth replaced or removed is no
    /// loss for any other device (`judge::StepFacts::hearth_took`).
    hearth_took: BTreeMap<Hash, BTreeSet<String>>,
    /// Of those, the contents that left an outside storage (a mount of
    /// kind `external` or `remote`): there the device keeps the computer's
    /// trash (R55 as amended by the owner, 2026-12-06), so they are still
    /// judged by I1.
    outside_took: BTreeSet<Hash>,
    /// The steps and requests of the settle in progress, counted by
    /// device and by what they were (a request's name and outcome, or how
    /// a step ended): what a run that does not settle is busy with.
    settle_tally: BTreeMap<(String, String), u64>,
    /// How many pauses one `confirm` answers: one per mount and side
    /// (R1 counts per mount and per side).
    pause_allowance: u32,
    /// How many races the scenario has armed so far: the next one saves
    /// `race_content(races_armed)`.
    races_armed: usize,
    /// Every name a person's carried-out act gave a file or wrote a
    /// file's content under, on any side (`judge::person_file_name`):
    /// I9 tells a conflict of a file people named like a copy from a copy
    /// of the engine's own copy by it.
    person_names: BTreeSet<String>,
    /// The person's moves and renames in the web app since the last
    /// settled point, by Hearth's entry: (where it was, where the person
    /// put it). The latest move of an entry stands; a web delete or
    /// retype at or above where it went drops it (`undone_web_moves`,
    /// review 2026-12-01 P7).
    web_moves: BTreeMap<u64, (String, String)>,
    /// Since the last settled point somebody other than the web's person
    /// may have moved Hearth's items: a device's move, delete or retype,
    /// or an operator's act. Then no web move is judged until the next.
    web_moves_excused: bool,
    tick: u64,
}

/// What one step left for its judges, beside the files.
struct StepSeen {
    before_held: BTreeSet<u128>,
    before_persons: BTreeMap<u128, judge::PersonsFile>,
    power_cut: bool,
    root_before: RootState,
    requests: Vec<Logged>,
    replaced: BTreeSet<Hash>,
    /// Files another program wrote into during the step (`take_written`).
    written: Vec<DiskFile>,
}

/// Runs one scenario to its end and reports.
pub fn run(sc: &Scenario, cfg: &RunConfig, recorder: &mut dyn Recorder) -> RunReport {
    let mut w = World::new(sc, cfg, recorder);
    w.record_start();
    // `run n` stands in place of the number the seed would choose before
    // the next op: after it, that op is played at once.
    let mut exact = false;
    for op in &sc.ops {
        if w.stop() {
            break;
        }
        match op {
            Op::Run(n) => w.run_steps(u64::from(*n)),
            // An expectation is of the world as the op before it left it:
            // no engine runs in between.
            Op::Expect(_) => w.play(op),
            _ => {
                if !exact {
                    let k = w.rng.below(u64::from(w.cfg.max_interleave) + 1);
                    w.run_steps(k);
                }
                w.play(op);
            }
        }
        exact = matches!(op, Op::Run(_));
    }
    let last_act = sc.ops.iter().rev().find(|op| !matches!(op, Op::Expect(_)));
    if !w.stop() && !matches!(last_act, Some(Op::Settle)) {
        w.play(&Op::Settle);
    }
    w.finish();
    w.report
}

fn lp(s: &str) -> LocalPath {
    LocalPath::from_strs(&s.split('/').collect::<Vec<_>>())
}

fn found(guarantee: &'static str, detail: String) -> Found {
    Found {
        guarantee,
        path: None,
        detail,
    }
}

impl<'r> World<'r> {
    #[allow(clippy::too_many_lines)] // one device's fields, each set once
    fn new(sc: &Scenario, cfg: &RunConfig, recorder: &'r mut dyn Recorder) -> World<'r> {
        let time = WorldTime::new();
        let hearth = Rc::new(RefCell::new(Hearth::new(time.clone(), sc.seed, &sc.mounts)));
        let devices = (7000u64..)
            .zip(&sc.devices)
            .map(|(volume_id, spec)| {
                let dead = Rc::new(Cell::new(false));
                // A time zone is within UTC-12 to UTC+14 (the reader
                // refuses any other, review N21, and the generator picks
                // from five inside it): far inside an `i32`.
                let offset = i32::try_from(spec.utc_offset)
                    .expect("the reader keeps a time zone within UTC-12 to UTC+14");
                let clock = Rc::new(SimClock::new(time.clone(), offset));
                let cfg = sim_config(spec);
                let mut store = SimStore::new(MemStore::new(), dead.clone());
                // One watch of the durability boundary for the device's
                // disk and link (`BoundaryWatch`).
                let boundary = BoundaryWatch::default();
                boundary.attach(&mut store);
                let mut disk = SimDisk::new(spec.volume, volume_id, clock.clone(), dead.clone());
                disk.boundary = boundary.clone();
                Device {
                    link: {
                        let mut link = Link::new(hearth.clone(), sc.seed, &spec.name, dead.clone());
                        link.pictures = recorder.wants_pictures();
                        // Each request records whether the root was there
                        // when it was sent (a root that goes inside a step).
                        link.root_away = disk.root_away_flag();
                        link.boundary = boundary;
                        link
                    },
                    disk,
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
                    retry_at: None,
                    store_cut: None,
                    watcher_miss: false,
                    missed_until: None,
                    confirm_pending: false,
                    root_came_back: false,
                    database_lost: false,
                    wake_at: None,
                    answered_kinds: BTreeSet::new(),
                    answered: 0,
                    quiet_watch: 0,
                    quiet_acks: 0,
                    lost_database: false,
                    lose_database_at_death: false,
                    denied_paths: Vec::new(),
                    in_use_paths: Vec::new(),
                    joined: Vec::new(),
                    written_under_temporary: Vec::new(),
                    moment: None,
                    witness: Witness::default(),
                    armed: Vec::new(),
                    fired: BTreeMap::new(),
                    sent: BTreeMap::new(),
                    sent_at_settle: BTreeMap::new(),
                    sent_at_round_start: BTreeMap::new(),
                    repeated: (String::new(), 0),
                    race: None,
                    place: None,
                    place_at_copy: None,
                    after_crash: None,
                    after_crash_due: false,
                    then_scan: None,
                    person_moves: BTreeMap::new(),
                    moves_excused: false,
                    late_watch: None,
                }
            })
            .collect();
        let mut w = World {
            hearth,
            time,
            devices,
            rng: SimRng::split(sc.seed, "runner"),
            cfg: RunConfig {
                require_acts: cfg.require_acts && !sc.acts_may_fail,
                ..cfg.clone()
            },
            report: RunReport {
                seed: sc.seed,
                ..RunReport::default()
            },
            recorder,
            saved: BTreeSet::new(),
            hearth_ever: BTreeSet::new(),
            unverified: BTreeSet::new(),
            outside_changed: BTreeSet::new(),
            hearth_took: BTreeMap::new(),
            outside_took: BTreeSet::new(),
            settle_tally: BTreeMap::new(),
            races_armed: 0,
            person_names: BTreeSet::new(),
            web_moves: BTreeMap::new(),
            web_moves_excused: false,
            pause_allowance: 2 * (u32::try_from(sc.mounts.len()).unwrap_or(u32::MAX / 4) + 1),
            tick: 0,
        };
        for d in 0..w.devices.len() {
            w.observe(d);
        }
        w
    }

    /// Whether the run must stop: a finding was made.
    fn stop(&self) -> bool {
        !self.report.findings.is_empty()
    }

    fn log(&mut self, line: String) {
        self.report.log.push(line);
    }

    fn find(&mut self, judge: Judge, device: Option<&str>, x: Found) {
        let f = Finding {
            guarantee: x.guarantee.to_owned(),
            judge,
            tick: self.tick,
            device: device.map(str::to_owned),
            path: x.path,
            detail: x.detail,
        };
        self.log(format!("FINDING {}", f.line()));
        self.report.findings.push(f);
    }

    fn find_all(&mut self, judge: Judge, device: Option<&str>, all: Vec<Found>) {
        for x in all {
            self.find(judge, device, x);
        }
    }

    /// Findings of the engine's own guarantee functions.
    fn find_engine(&mut self, device: &str, vs: Vec<Violation>) {
        for v in vs {
            self.find(Judge::Engine, Some(device), found(v.guarantee, v.detail));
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

    /// The device a scenario's op names. The reader refuses a name the
    /// header does not have, so a miss here is a bug of the simulator.
    fn device_index(&self, name: &str) -> usize {
        self.devices
            .iter()
            .position(|d| d.spec.name == name)
            .unwrap_or_else(|| panic!("the scenario names a device it does not have: {name:?}"))
    }

    /// Hearth's files, versions and trash now (`Hearth::all_hashes`), and
    /// the contents of the files on outside storage.
    fn hearth_files(&self) -> (BTreeSet<Hash>, BTreeSet<Hash>) {
        let h = self.hearth.borrow();
        (h.all_hashes(), h.outside_hashes())
    }

    /// What a change made on Hearth (the web, the operator) took out of
    /// Hearth's files, versions and trash since `before` (`hearth_took`,
    /// `outside_took`).
    fn hearth_changed_from(&mut self, before: &(BTreeSet<Hash>, BTreeSet<Hash>)) {
        let (now, _) = self.hearth_files();
        for h in before.0.difference(&now) {
            self.hearth_took
                .entry(*h)
                .or_default()
                .insert("hearth".to_owned());
            if before.1.contains(h) {
                self.outside_took.insert(*h);
            }
        }
    }

    fn note_hearth_contents(&mut self) {
        let all = self.hearth.borrow().all_hashes();
        self.hearth_ever.extend(all.iter().copied());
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
    #[allow(clippy::too_many_lines)] // one engine step from start to judgement, in the order things happen
    fn step(&mut self, d: usize) {
        self.tick += 1;
        self.report.steps += 1;
        self.time.advance(1_000_000);
        // A race's change comes before the files the step is judged
        // against are read: it is the person's, between two steps.
        self.race_before_step(d);
        self.place_before_step(d);
        self.place_at_copy_before_step(d);
        if std::mem::take(&mut self.devices[d].after_crash_due) {
            self.after_crash_act(d);
        }
        // A cut is judged in the step it ends (`SimDisk::files_before_cut`).
        self.devices[d].disk.forget_cut();
        let tick = self.tick;
        let before_files = self.devices[d].disk.files();
        let before_held = judge::held_saved_content(&self.devices[d].disk, &before_files);
        let before_persons = judge::persons_at_engine_names(&self.devices[d].disk, &before_files);
        let before_obs = self.devices[d].obs.clone();
        let root_before = self.devices[d].disk.root_state();
        let was_paused = self.devices[d].paused.is_some();
        let mark = self.hearth.borrow().change_mark();
        if self.devices[d].engine.is_none() {
            return;
        }
        self.sabotage_delete_first(d);
        // A recorder keeps the device as the step finds it: a request of
        // the step is judged against that, never against what the same
        // step committed before sending it (the lead's ruling MI3).
        let view = world_view(&self.hearth, &self.devices);
        self.recorder.step_begins(&self.devices[d].spec.name, &view);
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
        let mut out = engine.step(&mut env);
        let mut newly_paused = None;
        // The host's half of an idle engine (docs/core-design.md, "What a
        // host must do"): ask the wait once, then sleep until the earliest
        // of the engine's timer and the time the wait named, never calling
        // either again before one of them has blocked.
        let mut wait_line = None;
        if matches!(out, Ok(StepOutcome::Idle { .. })) && !dev.waited {
            let mut env = Env {
                fs: &mut dev.disk,
                remote: &mut dev.link,
                clock: &*dev.clock,
                random: &mut dev.random,
                scheduler: &mut dev.sched,
            };
            dev.waited = true;
            dev.retry_at = None;
            wait_line = Some(match engine.wait_remote(&mut env, 0) {
                Ok(WaitOutcome::Answered { news: true }) => {
                    dev.waited = false;
                    "idle, waited: news"
                }
                Ok(WaitOutcome::Answered { news: false }) => "idle, waited",
                Ok(WaitOutcome::NotAsked) => "idle, not asked",
                Ok(WaitOutcome::BackingOff { until_ns }) => {
                    dev.retry_at = Some(until_ns);
                    "idle, backing off"
                }
                Ok(WaitOutcome::Unreachable { retry_at_ns }) => {
                    dev.retry_at = Some(retry_at_ns);
                    "idle, waited: unreachable"
                }
                Ok(WaitOutcome::Paused(p)) => {
                    out = Ok(StepOutcome::Paused(p));
                    "idle, waited: paused"
                }
                // The state database failed: as from `step`.
                Err(e) => {
                    out = Err(e);
                    "idle, the wait failed"
                }
            });
        }
        let line = match &out {
            Ok(StepOutcome::Worked) => {
                dev.waited = false;
                "worked".to_owned()
            }
            Ok(StepOutcome::Idle { .. }) if wait_line.is_some() => {
                wait_line.unwrap_or_default().to_owned()
            }
            Ok(StepOutcome::Idle { wake_at }) => {
                // The earliest of the engine's timer and the retry time
                // the last wait named.
                let wake_at = match (*wake_at, dev.retry_at.take()) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                {
                    // Idle twice with a wait between: quiet, unless a timer
                    // of a retry is near (within the longest backoff, five
                    // minutes: docs/sync.md 3.10); then time moves on to
                    // it. A change the watcher missed waits for the
                    // periodic scan, however far that is.
                    let now = dev.clock.now_ns();
                    let scan_due = dev.missed_until.is_some_and(|t| self.time.now_ns() < t);
                    match wake_at {
                        Some(t) if t - now <= RETRY_HORIZON_NS || scan_due => {
                            let skew = dev.clock.skew_ns();
                            self.time.advance_to(t - skew);
                            dev.waited = false;
                            format!("idle, timer at {t}")
                        }
                        _ => {
                            dev.quiet = true;
                            dev.wake_at = wake_at;
                            "quiet".to_owned()
                        }
                    }
                }
            }
            Ok(StepOutcome::Paused(p)) => {
                if dev.paused.is_none() {
                    newly_paused = Some(p.clone());
                    // A confirmation not yet acted on approved nothing
                    // where the engine asks again.
                    dev.witness.mass_asked(p);
                }
                dev.paused = Some(p.clone());
                // A mass change says what it counted, for whoever reads
                // the log (the world judges the numbers, `pause_is_due`).
                match p {
                    PauseReason::MassChange(v) if newly_paused.is_some() => format!(
                        "paused: mass_change {}",
                        v.items
                            .iter()
                            .map(|i| format!(
                                "{:?} {:?} {} of {} {:?}",
                                i.mount, i.side, i.count, i.total, i.examples
                            ))
                            .collect::<Vec<_>>()
                            .join("; ")
                    ),
                    _ => format!("paused: {}", pause_word(p)),
                }
            }
            Err(e) => format!("error: {e}"),
        };
        let name = dev.spec.name.clone();
        // How the process ended, if it did: at a numbered disk call, at a
        // request, or inside a write of the database (a power cut).
        let store_cut =
            !dev.dead.get() && matches!(out, Err(EngineError::Store(StoreError::Injected)));
        // `fault db-cut`: the store killed the process just after a commit
        // and before its sync; a power cut, not a kill.
        let db_cut = dev
            .engine
            .as_mut()
            .is_some_and(|e| e.store_mut().take_cut());
        if db_cut {
            *dev.fired.entry("db-cut").or_default() += 1;
        }
        // `fault power-cut-at-request`: the link killed the process at a
        // request; a power cut, not a kill (review P8).
        let request_cut = dev.link.take_cut();
        let death = match (dev.disk.take_death(), dev.dead.get(), store_cut) {
            (Some(death), _, _) => Some(death),
            (None, true, _) if db_cut || request_cut => Some(Death::PowerCut),
            (None, true, _) => Some(Death::Kill),
            (None, false, true) => Some(Death::PowerCut),
            (None, false, false) => None,
        };
        if store_cut {
            dev.store_cut = None;
            *dev.fired.entry("store-cut").or_default() += 1;
        }
        let other_error = match &out {
            Err(e) if death.is_none() => Some(e.to_string()),
            _ => None,
        };
        let still_paused = matches!(out, Ok(StepOutcome::Paused(_)));
        let sent = dev.link.take_log();
        let i3 = dev.link.take_i3();
        let breaches = dev.disk.take_breaches();
        let crossed = dev.disk.boundary.take();
        let misannounced = dev.link.take_misannounced();
        let e2ee_repeats = dev.link.take_e2ee_repeats();
        let replaced = dev.disk.take_replaced();
        let written = dev.disk.take_written();
        dev.written_under_temporary = written
            .iter()
            .filter(|f| judge::in_tmp(&f.path) || judge::is_temp_name(&f.path))
            .map(|f| f.hash)
            .collect();
        dev.moment = dev.disk.take_moment();
        // R19-local (the lead's ruling on quick 23208): what a bitrot
        // fault altered the read of, told to every device's witness, as
        // the conflict copy it may cause is on every device.
        for (h, outside) in dev.link.take_restore_took() {
            self.hearth_took
                .entry(h)
                .or_default()
                .insert("hearth".to_owned());
            if outside {
                self.outside_took.insert(h);
            }
        }
        let dev = &mut self.devices[d];
        let rotten = dev.disk.take_bitrot_read();
        if !rotten.is_empty() {
            for other in &mut self.devices {
                other.witness.bitrot_read.extend(rotten.iter().copied());
            }
        }
        let dev = &mut self.devices[d];
        let unverified = dev.link.take_unverified();
        dev.witness.unverified.extend(unverified.iter().copied());
        self.unverified.extend(unverified);
        for word in dev
            .link
            .take_fired()
            .into_iter()
            .chain(dev.disk.take_fired())
        {
            *dev.fired.entry(word).or_default() += 1;
        }
        if !replaced.is_empty() {
            dev.witness.altered();
        }
        // The step's requests in the order Hearth received them, with the
        // joins Hearth carried out while handling them (sessions answered
        // 202): a join is the write of its session's device, judged with
        // that device's step (this one, for its own) and recorded in its
        // place among this step's requests.
        let mut logged = Vec::new();
        let mut sequence = Vec::new();
        for l in sent {
            if l.name == RESTORE_FOUND {
                self.log(format!(
                    "  Hearth's guard found the restore by hand at {name}'s request"
                ));
                sequence.push((d, l));
                continue;
            }
            if l.name == RESTORE_UNDER_WRITE {
                self.log(format!(
                    "  Hearth restored under {name}'s write (restore-under-write)"
                ));
                self.history_lost_by(&Admin::Restore);
                sequence.push((d, l));
                continue;
            }
            if l.name != "upload-join" {
                logged.push(l.clone());
                sequence.push((d, l));
                continue;
            }
            let session = l.session.clone().unwrap_or_default();
            let Some(owner) = self
                .devices
                .iter()
                .position(|x| x.link.started_session(&session))
            else {
                continue;
            };
            self.log(format!(
                "  {} -> upload-join {:?} (after a 202)",
                self.devices[owner].spec.name, l.path
            ));
            self.devices[owner].joined.push(l.clone());
            sequence.push((owner, l));
        }
        // How the step ended, in one word, for the tally of a settle
        // that does not end.
        let ended = line.split([':', ',']).next().unwrap_or_default().to_owned();
        *self
            .settle_tally
            .entry((name.clone(), format!("step {ended}")))
            .or_default() += 1;
        self.log(format!("t{tick} {name}: {line}"));
        for l in &logged {
            self.log(format!(
                "t{tick} {name} -> {} {:?} {:?}{}",
                l.name,
                l.path,
                l.outcome,
                if l.accepted { " (202, joining)" } else { "" }
            ));
        }
        self.report.requests += logged.len() as u64;
        self.count_sent(d, &logged);
        self.find_engine(&name, i3);
        for b in breaches {
            self.find(Judge::World, Some(&name), found("I1", b));
        }
        // I11: a call to the outside made with a row its recovery depends
        // on not yet durable, whether or not a cut fell there: by the
        // world's own judge (`boundary.rs`) and by the core's witness
        // beside it (review 2026-12-01 P3, P4); where the two differ, the
        // disagreement is reported with the run.
        for b in crossed.world {
            self.find(Judge::World, Some(&name), found("I11", b));
        }
        for b in crossed.witness {
            self.find(Judge::Engine, Some(&name), found("I11", b));
        }
        self.report.disagreements.extend(
            crossed
                .disagreements
                .into_iter()
                .map(|d| format!("{name}, step {}: {d}", self.report.steps)),
        );
        // I7 under contract (q): a folder refused e2ee_required is not
        // sent again but on a `policy` item or a listing of home.
        for (path, detail) in e2ee_repeats {
            let x = Found {
                guarantee: "I7",
                path,
                detail,
            };
            self.find(Judge::World, Some(&name), x);
        }
        for (path, detail) in misannounced {
            let x = Found {
                guarantee: "I5",
                path,
                detail,
            };
            self.find(Judge::World, Some(&name), x);
        }
        if let Some(e) = other_error {
            self.find(
                Judge::Run,
                Some(&name),
                found("run", format!("the engine stopped: {e}")),
            );
        }
        // A root that went inside the step is this disk's power cut
        // (`SimDisk::leave`), though the process goes on.
        let power_cut = death == Some(Death::PowerCut)
            || (root_before == RootState::Present
                && self.devices[d].disk.root_state() != RootState::Present);
        self.sabotage(d, death.is_some());
        if let Some(death) = death {
            self.crash(d, death);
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
        // The step is recorded with the engine's state after it: what a
        // step committed (its synced tree, its listings) shows at a step
        // of that engine, never first at somebody else's
        // (docs/model-needs.md, "One step").
        //
        // A root that went inside the step (`fault root-vanish-at`) is a
        // record of its own, in its place among the step's requests: after
        // those sent while the root was there, before those sent after it.
        // No request's record shows it going (docs/model-needs.md: a step
        // in which the root goes sends no request). When no request came
        // after it, the step is closed by the records that follow (its
        // disk, or a note), never by a request.
        let root_went = root_before == RootState::Present
            && self.devices[d].disk.root_state() != RootState::Present;
        let mut root_recorded = false;
        let any_after_root = sequence.iter().any(|(_, l)| l.root_away);
        let count = sequence.len();
        for (i, (owner, l)) in sequence.into_iter().enumerate() {
            if root_went && !root_recorded && l.root_away {
                root_recorded = true;
                self.record(SimEvent::RootWent {
                    device: name.clone(),
                });
            }
            if l.name == RESTORE_FOUND
                && let Some(after) = l.after.clone()
            {
                self.record(SimEvent::RestoreFound {
                    device: Some(self.devices[owner].spec.name.clone()),
                    after,
                });
                continue;
            }
            if l.name == RESTORE_UNDER_WRITE
                && let Some(after) = l.after
            {
                self.record(SimEvent::RestoreUnderWrite {
                    device: self.devices[owner].spec.name.clone(),
                    after,
                });
                continue;
            }
            self.record(SimEvent::Request {
                device: self.devices[owner].spec.name.clone(),
                logged: l,
                last: i + 1 == count && (!root_went || any_after_root),
            });
        }
        if root_went && !root_recorded {
            self.record(SimEvent::RootWent {
                device: name.clone(),
            });
        }
        // Whether a request's record closed the step (showed what it did).
        let closed_by_request = !logged.is_empty() && (!root_went || any_after_root);
        let after_files = self.devices[d].disk.files();
        // A root that went inside the step took its files out of sight,
        // not off the disk: the step is judged against the unplugged
        // volume as its going left it, a power cut for this disk
        // (`SimDisk::files_while_away`). The recorder is shown the empty
        // folder in its place, as the world is.
        let judged_after = if root_went {
            self.devices[d].disk.files_while_away()
        } else {
            after_files.clone()
        };
        for path in self.devices[d].disk.take_refused_in_use() {
            self.record(SimEvent::DiskRefused {
                device: name.clone(),
                path: path.display(),
                reason: "in_use".to_owned(),
            });
        }
        // A program's write inside the step splits it in two visible
        // changes (docs/model-needs.md, "two visible changes must not"
        // share a step): the engine's up to the write, shown with the
        // write under the temporary name, and the rest of the step.
        let disk_changed = match self.devices[d].moment.clone() {
            Some(moment) => {
                let first = self.record_disk(d, &before_files, &moment.files);
                self.devices[d].moment = None;
                self.devices[d].written_under_temporary.clear();
                let rest = self.record_disk(d, &moment.files, &after_files);
                first || rest
            }
            None => self.record_disk(d, &before_files, &after_files),
        };
        if !closed_by_request && !disk_changed && before_obs != self.devices[d].obs {
            self.record(SimEvent::Note {
                device: name.clone(),
                what: "commit".to_owned(),
            });
        }
        // The step's own records are made: a program's write under a
        // temporary name shows no more, nor the disk as it left it.
        self.devices[d].written_under_temporary.clear();
        self.devices[d].moment = None;
        if death.is_some() {
            // After what the life that ended did in its last step: what
            // the engine does from here is its next life.
            self.record(SimEvent::Died {
                device: name.clone(),
            });
            if std::mem::take(&mut self.devices[d].lose_database_at_death) {
                self.log(format!(
                    "{name}: the state database is lost before the restart"
                ));
                self.lose_database(d);
                // The second half of `crash-db-lost`, at the moment it
                // happens: a recorder is told of it as of a deleted
                // database.
                self.record(SimEvent::Fault {
                    device: name.clone(),
                    fault: Fault::DbDeleted,
                });
            }
        }
        let mut requests = std::mem::take(&mut self.devices[d].joined);
        requests.extend(logged);
        if requests
            .iter()
            .any(|r| r.name == "move" && matches!(r.outcome, crate::link::Outcome::Refused(403, _)))
        {
            // R18: a move Hearth refused is rolled back on the device.
            self.devices[d].moves_excused = true;
        }
        let seen = StepSeen {
            before_held,
            before_persons,
            power_cut,
            root_before,
            requests,
            replaced,
            written,
        };
        if let Some(obs) = &before_obs {
            self.judge_step(d, obs, &before_files, &judged_after, &seen);
        }
        if was_paused {
            let all =
                judge::paused_step(still_paused, &seen.requests, &before_files, &judged_after);
            self.find_all(Judge::World, Some(&name), all);
        }
        if self.devices[d].quiet_watch > 0 && line.ends_with("waited: news") {
            // Hearth changed for this device (another device's write
            // reached it in the same settle): its wait was answered with
            // news, and reading it is right. R25 speaks of an engine told
            // only that the network changed; from here it is an ordinary
            // settle (seed 179 of the quick set on sim-fix 0c6c53d).
            self.devices[d].quiet_watch = 0;
        }
        if self.devices[d].quiet_watch > 0 {
            // At a settled point, and after a network change at one
            // (R25): a new wait and nothing else. An engine that pauses
            // there is not quiet either (finding 24 of the first review).
            self.devices[d].quiet_watch -= 1;
            let mounts = self.hearth.borrow().mounts_present();
            let acks = &mut self.devices[d].quiet_acks;
            let mut all = judge::quiet(&seen.requests, &before_files, &judged_after, acks, mounts);
            if let Some(p) = &newly_paused {
                all.push(found(
                    "I7",
                    format!("at a settled point, paused ({})", pause_word(p)),
                ));
            }
            self.find_all(Judge::World, Some(&name), all);
        }
        if let Some(p) = newly_paused {
            self.paused(d, &p);
        }
        self.late_watch_after_step(d, line.starts_with("worked"));
        self.then_scan_after_step(d);
    }

    /// `Fault::Race`: when armed and due, a person changes the item of
    /// an operation in flight on device `d` (the seed picks which), just
    /// before the engine's step, and the watcher's word of it is held
    /// back (`late_watch_after_step`). So the change lands between the
    /// planning pass that made the operation and the step that carries
    /// it out, as a real watcher's latency lets it (review N35).
    fn race_before_step(&mut self, d: usize) {
        let dev = &self.devices[d];
        let Some((kind, left, content, order)) = dev.race.clone() else {
            return;
        };
        if dev.paused.is_some()
            || dev.engine.is_none()
            || dev.late_watch.is_some()
            || dev.then_scan.is_some()
        {
            return;
        }
        // A swap of names acts on every member of its circle (R53 point
        // 3), so each member is an item in flight; the store names them,
        // the observation only the first (AGENTS.md: never `op.node`
        // alone).
        let members = match dev
            .engine
            .as_ref()
            .map(|e| swap_members_in_flight(e.store()))
        {
            Some(Ok(m)) => m,
            Some(Err(e)) => {
                let name = dev.spec.name.clone();
                self.find(
                    Judge::Run,
                    Some(&name),
                    found("run", format!("the journal could not be read: {e}")),
                );
                return;
            }
            None => return,
        };
        let dev = &self.devices[d];
        let Some(obs) = &dev.obs else { return };
        let mut targets = race_targets(obs, &dev.disk, kind, &members);
        if targets.is_empty() {
            return;
        }
        if left > 1 {
            self.devices[d].race = Some((kind, left - 1, content, order));
            return;
        }
        let pick = usize::try_from(self.rng.below(targets.len() as u64)).unwrap_or(0);
        let (op, state, path, file, node) = targets.swap_remove(pick);
        // What the engine knew of the item before the person's change.
        let picture = obs
            .node(node)
            .map(|n| (n.local.clone(), n.local_path.clone()));
        let acts = self.race_acts(d, kind, &path, file, &content);
        if acts.is_empty() {
            // Nothing that kind can do to this item now (no folder to
            // move it into): the race stays armed for the next step.
            return;
        }
        let name = self.devices[d].spec.name.clone();
        let mut touched = Vec::new();
        for act in &acts {
            let op_line = op_text(&Op::Person {
                side: Side::Device(name.clone()),
                act: act.clone(),
            });
            let done = self.person_on_device(d, act);
            self.log(format!(
                "  race {} before the step, on op {}: {op_line} (applied {})",
                kind.word(),
                op.0,
                done.is_some()
            ));
            self.record(SimEvent::Person {
                side: Side::Device(name.clone()),
                act: act.clone(),
                applied: done.is_some(),
            });
            let Some(paths) = done else {
                // The disk refused the person (a denied path, the root
                // away): the race waits for the next step.
                break;
            };
            self.person_names.extend(judge::person_file_name(act));
            touched.extend(paths);
        }
        if touched.is_empty() {
            return;
        }
        let dev = &mut self.devices[d];
        dev.race = None;
        match order {
            RaceOrder::Late => {
                *dev.fired.entry("race").or_default() += 1;
                dev.late_watch = Some(LateWatch {
                    paths: touched,
                    op,
                    state,
                    steps_left: LATE_WATCH_STEPS,
                });
            }
            RaceOrder::ThenScan => {
                // Told at once: the step that follows may read the folder
                // before the raced operation's step runs. Counted as
                // happened only once that order is seen
                // (`then_scan_after_step`).
                dev.then_scan = Some(ThenScan {
                    op,
                    state,
                    node,
                    picture,
                    steps_left: LATE_WATCH_STEPS,
                });
                self.tell_watcher(d, touched);
            }
        }
    }

    /// `Fault::Place`: when armed and an operation in flight is on the
    /// item Hearth has at the fault's path while nothing stands there on
    /// the disk, the person puts a file or an empty folder at that path
    /// just before the n-th such step, and the watcher's word of it is
    /// held back until the operation has run (`late_watch_after_step`).
    fn place_before_step(&mut self, d: usize) {
        let dev = &self.devices[d];
        let Some((folder, path, content, left)) = dev.place.clone() else {
            return;
        };
        if dev.paused.is_some() || dev.engine.is_none() || dev.late_watch.is_some() {
            return;
        }
        let Some(obs) = &dev.obs else { return };
        let at = lp(&path);
        if dev.disk.exists(&at) {
            return;
        }
        let wanted: String = path.nfc().collect();
        let Some(op) = obs.ops.iter().find(|o| {
            obs.node(o.node)
                .and_then(|n| n.remote_path.as_ref())
                .is_some_and(|r| r.join("/").nfc().collect::<String>() == wanted)
        }) else {
            return;
        };
        let (op, state) = (op.id, op.state.clone());
        if left > 1 {
            self.devices[d].place = Some((folder, path, content, left - 1));
            return;
        }
        if self.person_places(d, folder, &path, content.clone(), op, state, "place") {
            self.devices[d].place = None;
        }
    }

    /// `Fault::PlaceAtCopy`: when armed and an operation that makes the
    /// conflict copy of the file at the fault's path is in flight (the
    /// copy's own rename, or the download that replaces the file), the person puts a file or an empty folder at that name
    /// just before the step. The name is the plan's (3.5.1), worked out
    /// as the engine will: from the device's picture of the file (its
    /// name and its time of change, in the device's own time zone), the
    /// first of its numbered forms.
    fn place_at_copy_before_step(&mut self, d: usize) {
        let dev = &self.devices[d];
        let Some((folder, path, content)) = dev.place_at_copy.clone() else {
            return;
        };
        if dev.paused.is_some() || dev.engine.is_none() || dev.late_watch.is_some() {
            return;
        }
        let Some(obs) = &dev.obs else { return };
        let file = lp(&path);
        let Some((op, local)) = obs.ops.iter().find_map(|o| {
            let n = obs.node(o.node)?;
            // The copy is made by the rename of its own operation, or
            // inside the download that replaces the file.
            (matches!(o.kind, OpKind::ConflictAsideLocal | OpKind::Download)
                && n.local_path.as_ref() == Some(&file))
            .then(|| n.local.clone().map(|l| (o, l)))
            .flatten()
        }) else {
            return;
        };
        let (op, state) = (op.id, op.state.clone());
        let secs = local.mtime_ns.div_euclid(1_000_000_000)
            + i64::from(dev.clock.utc_offset_s(local.mtime_ns));
        let original: String = local.name.as_str().unwrap_or_default().nfc().collect();
        let Some(name) =
            hearth_sync_core::names::conflict_name(&original, &dev.cfg.device_name, secs, 1, 250)
        else {
            return;
        };
        let at = file
            .parent()
            .unwrap_or_else(LocalPath::root)
            .join(&LocalName(name.into_bytes()))
            .display();
        if dev.disk.exists(&lp(&at)) {
            return;
        }
        if self.person_places(d, folder, &at, content, op, state, "place-at-copy") {
            self.devices[d].place_at_copy = None;
        }
    }

    /// The person of device `d` puts a file or an empty folder at `path`
    /// just before the step of operation `op`, and the watcher's word of
    /// it is held back until the operation has run
    /// (`late_watch_after_step`). False when the disk refused the person
    /// (the folder above is not there yet): the fault stays armed.
    #[allow(clippy::too_many_arguments)] // one act with its place, its content and the operation raced
    fn person_places(
        &mut self,
        d: usize,
        folder: bool,
        path: &str,
        content: String,
        op: OpId,
        state: String,
        word: &'static str,
    ) -> bool {
        let act = if folder {
            Act::Mkdir {
                path: path.to_owned(),
            }
        } else {
            Act::Create {
                path: path.to_owned(),
                content,
            }
        };
        let name = self.devices[d].spec.name.clone();
        let op_line = op_text(&Op::Person {
            side: Side::Device(name.clone()),
            act: act.clone(),
        });
        let done = self.person_on_device(d, &act);
        self.log(format!(
            "  {word} before the step, on op {}: {op_line} (applied {})",
            op.0,
            done.is_some()
        ));
        self.record(SimEvent::Person {
            side: Side::Device(name),
            act: act.clone(),
            applied: done.is_some(),
        });
        let Some(paths) = done else { return false };
        self.person_names.extend(judge::person_file_name(&act));
        let dev = &mut self.devices[d];
        *dev.fired.entry(word).or_default() += 1;
        dev.late_watch = Some(LateWatch {
            paths,
            op,
            state,
            steps_left: LATE_WATCH_STEPS,
        });
        true
    }

    /// Watches a `then-scan` race after each step: it happened as meant
    /// when the engine's picture of the raced item changed while the
    /// operation is still at the point it was raced at, or gone without
    /// having moved on (the read put it aside). Not met, and so not
    /// counted, when the operation moved on first, or the engine took
    /// `LATE_WATCH_STEPS` steps without reading the change.
    fn then_scan_after_step(&mut self, d: usize) {
        let dev = &mut self.devices[d];
        let Some(watch) = dev.then_scan.as_mut() else {
            return;
        };
        let Some(obs) = dev.obs.as_ref() else {
            return;
        };
        let op_now = obs.ops.iter().find(|x| x.id == watch.op);
        let moved_on = op_now.is_some_and(|x| x.state != watch.state);
        let picture = obs
            .node(watch.node)
            .map(|n| (n.local.clone(), n.local_path.clone()));
        let read = picture != watch.picture;
        let line = if read && !moved_on {
            *dev.fired.entry("race-then-scan").or_default() += 1;
            "read by the engine before the raced step"
        } else if moved_on {
            "not met: the raced operation moved on before the engine read the change"
        } else if watch.steps_left == 0 {
            "not met: the engine did not read the change"
        } else {
            watch.steps_left -= 1;
            return;
        };
        let op = watch.op.0;
        dev.then_scan = None;
        self.log(format!("  race then-scan on op {op}: {line}"));
    }

    /// The person's acts of a race of `kind` on the item at `path`: none
    /// when that kind cannot act on it now.
    fn race_acts(
        &mut self,
        d: usize,
        kind: RaceKind,
        path: &LocalPath,
        file: bool,
        content: &str,
    ) -> Vec<Act> {
        let text = |p: &LocalPath| p.display();
        let fresh = content.to_owned();
        let disk = &self.devices[d].disk;
        let Some(leaf) = path.0.last().and_then(|n| n.as_str()).map(str::to_owned) else {
            return Vec::new();
        };
        let parent = path.parent().unwrap_or_else(LocalPath::root);
        let free = |p: &LocalPath| !disk.exists(p);
        match kind {
            RaceKind::Edit => vec![Act::Edit {
                path: text(path),
                content: fresh,
            }],
            RaceKind::Rename => {
                let to = parent.join(&LocalName(format!("{leaf} r{}", self.tick).into_bytes()));
                if !free(&to) {
                    return Vec::new();
                }
                vec![Act::Rename {
                    from: text(path),
                    to: text(&to),
                }]
            }
            RaceKind::Move => {
                // Another folder of the person's, not below the item.
                let mut dests: Vec<LocalPath> = disk
                    .folders()
                    .into_iter()
                    .filter(|f| !judge::engine_path(f))
                    .collect();
                dests.insert(0, LocalPath::root());
                let named = LocalName(leaf.clone().into_bytes());
                dests
                    .retain(|f| *f != parent && !f.0.starts_with(&path.0) && free(&f.join(&named)));
                let Some(dest) = self.rng.pick(&dests).cloned() else {
                    return Vec::new();
                };
                vec![Act::Rename {
                    from: text(path),
                    to: text(&dest.join(&LocalName(leaf.into_bytes()))),
                }]
            }
            RaceKind::Delete => vec![Act::Delete { path: text(path) }],
            RaceKind::Remake => {
                let again = if file {
                    Act::Create {
                        path: text(path),
                        content: fresh,
                    }
                } else {
                    Act::Mkdir { path: text(path) }
                };
                vec![Act::Delete { path: text(path) }, again]
            }
            RaceKind::RemakeFull => {
                let mut acts = vec![Act::Delete { path: text(path) }];
                if file {
                    acts.push(Act::Create {
                        path: text(path),
                        content: fresh,
                    });
                } else {
                    let inside = path.join(&LocalName(b"private.txt".to_vec()));
                    acts.push(Act::Mkdir { path: text(path) });
                    acts.push(Act::Create {
                        path: text(&inside),
                        content: fresh,
                    });
                }
                acts
            }
        }
    }

    /// Tells the engine of a race's change once the raced operation has
    /// run: it left the operations in flight or moved to another durable
    /// point, the step did no work, or the word was held for
    /// `LATE_WATCH_STEPS` steps.
    fn late_watch_after_step(&mut self, d: usize, worked: bool) {
        let dev = &mut self.devices[d];
        let Some(late) = dev.late_watch.as_mut() else {
            return;
        };
        let same_point = dev.obs.as_ref().is_some_and(|o| {
            o.ops
                .iter()
                .any(|x| x.id == late.op && x.state == late.state)
        });
        if worked && same_point && late.steps_left > 0 {
            late.steps_left -= 1;
            return;
        }
        let Some(late) = dev.late_watch.take() else {
            return;
        };
        self.tell_watcher(d, late.paths);
    }

    /// Carries out the configured sabotage, if this is its moment.
    fn sabotage(&mut self, d: usize, died: bool) {
        let lost_database = std::mem::take(&mut self.devices[d].lost_database);
        if let Some(Sabotage::FlipAfter(t, p)) = &self.cfg.sabotage
            && self.tick > *t
        {
            let p = p.clone();
            if self.devices[d].disk.rogue_flip(&lp(&p)) {
                self.cfg.sabotage = None;
                self.log(format!("  sabotage: a byte of {p:?} flipped"));
            }
            return;
        }
        let (path, trash) = match &self.cfg.sabotage {
            Some(Sabotage::RemoveAtDeath(p)) if died => (p.clone(), false),
            Some(Sabotage::RemoveAfterLostDatabase(p)) if lost_database => (p.clone(), false),
            Some(Sabotage::TrashAfter(t, p)) if self.tick > *t => (p.clone(), true),
            Some(Sabotage::RemoveAfter(t, p)) if self.tick > *t => (p.clone(), false),
            _ => return,
        };
        let disk = &mut self.devices[d].disk;
        let done = if trash {
            disk.rogue_trash(&lp(&path))
        } else {
            disk.rogue_remove(&lp(&path))
        };
        if done {
            self.cfg.sabotage = None;
            self.log(format!("  sabotage: {path:?} taken away"));
        }
    }

    /// The sabotage `DeleteBeforeCopy`: sent at the start of the step, so
    /// that it is the first of the step's requests.
    fn sabotage_delete_first(&mut self, d: usize) {
        use hearth_sync_core::ids::RemoteId;
        use hearth_sync_core::remote::{Epochs, FileCondition, Remote as _};
        let Some(Sabotage::DeleteBeforeCopy(from, to)) = self.cfg.sabotage.clone() else {
            return;
        };
        let moved = self.devices[d]
            .disk
            .files()
            .iter()
            .any(|f| f.path.display() == to);
        let (id, hash, epochs) = {
            let h = self.hearth.borrow();
            let (Some(id), Some(bytes), None) =
                (h.at_path(&from), h.content_at(&from), h.at_path(&to))
            else {
                return;
            };
            (id, Hash::of(&bytes), h.picture().epochs.into_values())
        };
        if !moved {
            return;
        }
        self.cfg.sabotage = None;
        let answer = self.devices[d].link.delete_file(
            &RemoteId(id.to_string()),
            &FileCondition::IfHash(hash),
            &Epochs::of(epochs),
        );
        self.log(format!(
            "  sabotage: {from:?} deleted on Hearth before its copy to {to:?}: {answer:?}"
        ));
    }

    /// Records what a step changed on a device's disk; whether it
    /// changed anything.
    fn record_disk(&mut self, d: usize, before: &[DiskFile], after: &[DiskFile]) -> bool {
        if before == after {
            return false;
        }
        let name = self.devices[d].spec.name.clone();
        self.record(SimEvent::Disk {
            device: name,
            what: judge::disk_change(before, after),
        });
        true
    }

    /// Reads the engine's observation of device `d`.
    fn observe(&mut self, d: usize) {
        let dev = &mut self.devices[d];
        match dev.engine.as_ref().map(Engine::observe) {
            Some(Ok(o)) => dev.obs = Some(o),
            Some(Err(e)) => {
                let name = dev.spec.name.clone();
                self.find(
                    Judge::Run,
                    Some(&name),
                    found("run", format!("observe failed: {e}")),
                );
            }
            None => {}
        }
    }

    /// Has one step judged: by the world's judge (I1, I2, I3, I5, I6) and
    /// by the engine's own functions where they add a second opinion (I4,
    /// I6).
    fn judge_step(
        &mut self,
        d: usize,
        before_obs: &Observation,
        before: &[DiskFile],
        after: &[DiskFile],
        seen: &StepSeen,
    ) {
        let name = self.devices[d].spec.name.clone();
        // Hearth's files, versions and trash now, and what its writes ever
        // kept (I1 since R52).
        let hearth_hashes: BTreeSet<Hash> = {
            let h = self.hearth.borrow();
            h.all_hashes().union(&h.kept_hashes()).copied().collect()
        };
        let tick = self.tick;
        let hearth_now = self.hearth.borrow();
        let dev = &mut self.devices[d];
        let person_moves: BTreeSet<u128> = dev.person_moves.keys().copied().collect();
        let facts = judge::StepFacts {
            hearth_now: &hearth_now,
            device: &name,
            before,
            before_held: &seen.before_held,
            before_persons: &seen.before_persons,
            power_cut: seen.power_cut,
            after,
            before_obs,
            after_obs: dev.obs.as_ref(),
            disk: &dev.disk,
            root_before: seen.root_before,
            saved: &self.saved,
            hearth: &hearth_hashes,
            hearth_ever: &self.hearth_ever,
            unverified: &self.unverified,
            let_go: &self.outside_changed,
            hearth_took: &self.hearth_took,
            outside_took: &self.outside_took,
            mass_change_count: dev.cfg.mass_change_count,
            mass_change_per_mille: dev.cfg.mass_change_per_mille,
            ignore: &dev.cfg.ignore,
            requests: &seen.requests,
            person_moves: &person_moves,
            replaced_meanwhile: &seen.replaced,
            written_meanwhile: &seen.written,
            tick,
            now_ns: dev.clock.on_time_ns(),
        };
        let all = judge::step(&mut dev.witness, &facts);
        // R19's accepted gap (`unverified`): bytes altered in a hash-null
        // download are whole as far as the plan can tell.
        let i4 = if self.unverified.is_empty() {
            guarantees::i4_nothing_half_written(after, &self.saved)
        } else {
            let whole: BTreeSet<Hash> = self.saved.union(&self.unverified).copied().collect();
            guarantees::i4_nothing_half_written(after, &whole)
        };
        let i6 = dev.obs.as_ref().map_or_else(Vec::new, |obs| {
            guarantees::i6_no_deletion_from_missing_root(
                before_obs,
                obs,
                seen.root_before == RootState::Present,
            )
        });
        drop(hearth_now);
        // What this device's writes changed on Hearth is another side's
        // change to every other device: an item one of them approved in a
        // mass-change pause and whose place or content this write changed
        // counts afresh there from the moment that device hears of it
        // (the lead's rulings on quick 20619 under MQ12, 2026-12-05;
        // `Witness::others_changed`). A move names both places; a create
        // changes no item that was approved.
        let changed: Vec<String> = seen
            .requests
            .iter()
            .filter(|l| matches!(l.outcome, Answer::Done | Answer::AnswerLost))
            .flat_map(|l| {
                let to = match &l.write {
                    Some(WriteFacts::Move(to)) => Some(to.clone()),
                    Some(
                        WriteFacts::Replace | WriteFacts::DeleteFile | WriteFacts::DeleteFolder,
                    ) => None,
                    _ => return Vec::new(),
                };
                l.path.iter().cloned().chain(to).collect()
            })
            .collect();
        for (i, other) in self.devices.iter_mut().enumerate() {
            if i != d {
                for p in &changed {
                    other.witness.others_changed(p);
                }
            }
        }
        for l in &seen.requests {
            for r in &l.removed {
                self.hearth_took
                    .entry(r.hash)
                    .or_default()
                    .insert(name.clone());
                if self.hearth.borrow().on_outside_storage(&r.path) {
                    self.outside_took.insert(r.hash);
                }
            }
        }
        self.find_all(Judge::World, Some(&name), all);
        self.find_engine(&name, i4);
        self.find_engine(&name, i6);
    }

    /// The process of device `d` died: a new engine on the same store, the
    /// disk as the death left it.
    fn crash(&mut self, d: usize, death: Death) {
        self.report.crashes += 1;
        self.report.deaths.push(self.tick);
        let dev = &mut self.devices[d];
        // A process that died is not a settled engine: its restart says
        // hello and reads the feed, as 3.6 asks, and R25's "a new wait
        // and nothing else" no longer applies (seed 65 of the quick set
        // on sim-fix 0c6c53d: a crash in the quiet steps, then a network
        // change).
        dev.quiet_watch = 0;
        dev.quiet = false;
        let mut line = format!(
            "{}: process died ({})",
            dev.spec.name,
            match death {
                Death::Kill => "killed",
                Death::PowerCut => "power cut",
            }
        );
        if death == Death::PowerCut {
            line.push_str("; ");
            line.push_str(&dev.disk.power_cut(&mut dev.random));
            // The database loses what it had not made durable, as the
            // disk does (`SimStore::power_cut`): the next start finds only
            // what a real store would have kept.
            if let Some(e) = dev.engine.as_mut() {
                let (said, lost) = e.store_mut().power_cut(&mut dev.random);
                line.push_str("; ");
                line.push_str(&said);
                if lost > 0 {
                    self.report.db_cuts_losing += 1;
                }
            }
        }
        let consistent = dev.start_again();
        let name = dev.spec.name.clone();
        self.log(line);
        match consistent {
            Ok(v) => self.find_engine(&name, v),
            Err(e) => self.find(
                Judge::Engine,
                Some(&name),
                found("I11", format!("store unreadable: {e}")),
            ),
        }
        // A database lost with the death (`crash-db-lost`) is lost by the
        // step, after the death is recorded.
        self.observe(d);
        // The person's act of an armed `after-crash` comes before the
        // device's next step, outside the step that died (a change made
        // inside a step would be judged as the engine's own).
        let dev = &mut self.devices[d];
        match dev.after_crash.as_mut() {
            Some((left, ..)) if *left > 1 => *left -= 1,
            Some(_) => dev.after_crash_due = true,
            None => {}
        }
    }

    /// `Fault::AfterCrash`: the process of device `d` died in its last
    /// step, and its person acts on the item before this one. No watcher
    /// was running, so nobody tells the engine: its start finds what is
    /// there.
    fn after_crash_act(&mut self, d: usize) {
        let Some((_, kind, old, new, content)) = self.devices[d].after_crash.take() else {
            return;
        };
        let disk = &self.devices[d].disk;
        let there = [&old, &new].into_iter().find(|p| disk.exists(&lp(p)));
        let mut acts = Vec::new();
        match (kind, there) {
            (RaceKind::Edit, Some(at)) if disk.content(&lp(at)).is_some() => {
                acts.push(Act::Edit {
                    path: at.clone(),
                    content,
                });
            }
            (RaceKind::Edit | RaceKind::Remake, at) => {
                acts.extend(at.map(|p| Act::Delete { path: p.clone() }));
                acts.push(Act::Create {
                    path: old.clone(),
                    content,
                });
            }
            (_, at) => {
                acts.extend(at.map(|p| Act::Delete { path: p.clone() }));
                acts.push(Act::Mkdir { path: old.clone() });
                acts.push(Act::Create {
                    path: format!("{old}/private.txt"),
                    content,
                });
            }
        }
        let name = self.devices[d].spec.name.clone();
        let mut applied = false;
        for act in &acts {
            let op_line = op_text(&Op::Person {
                side: Side::Device(name.clone()),
                act: act.clone(),
            });
            let done = self.person_on_device(d, act);
            self.log(format!(
                "  after the crash, before the restart's first step: {op_line} (applied {})",
                done.is_some()
            ));
            self.record(SimEvent::Person {
                side: Side::Device(name.clone()),
                act: act.clone(),
                applied: done.is_some(),
            });
            if done.is_some() {
                applied = true;
                self.person_names.extend(judge::person_file_name(act));
            }
        }
        if applied {
            *self.devices[d].fired.entry("after-crash").or_default() += 1;
        }
    }

    /// The state database of device `d` is gone: a new engine on an empty
    /// store (I12).
    fn lose_database(&mut self, d: usize) {
        self.report.crashes += 1;
        let dev = &mut self.devices[d];
        dev.database_lost = true;
        dev.engine = None;
        let mut store = SimStore::new(MemStore::new(), dev.dead.clone());
        // The disk and the link share the watch: it watches the new store.
        dev.disk.boundary.attach(&mut store);
        dev.engine = Some(Engine::new(store, dev.cfg.clone()).expect("valid settings"));
        dev.store_cut = None;
        dev.link.forget_seen();
        dev.paused = None;
        dev.quiet = false;
        dev.waited = false;
        dev.lost_database = true;
        dev.witness.restarted(true);
        // A new engine on an empty database starts R1's window afresh.
        dev.witness.mass_first_start();
        // What the new engine records (nothing) is what its first step is
        // judged against.
        self.observe(d);
    }

    /// A device has just paused: the pause is checked, the engine is
    /// shown to do nothing while paused, and a confirmation the scenario
    /// already gave is applied.
    fn paused(&mut self, d: usize, p: &PauseReason) {
        let name = self.devices[d].spec.name.clone();
        let (due, _) = self.pause_judged(d, p);
        self.find_all(Judge::World, Some(&name), due);
        for _ in 0..2 {
            if self.stop() || self.devices[d].paused.is_none() {
                return;
            }
            self.step(d);
        }
        // The person's "go on" stands until the next settled point: a
        // plan that pauses once per mount or per side is answered each
        // time (each pause was checked above to be due).
        if self.devices[d].confirm_pending && self.devices[d].paused.is_some() {
            // Only a plan is the person's to wave through more than once.
            // A pause for a standing condition (the root gone, the disk
            // full, the device not served) is answered once, as the
            // scenario wrote it; saying "go on" again while the condition
            // stands would only make the engine pause again.
            if !matches!(p, PauseReason::MassChange(_))
                && self.devices[d].answered_kinds.contains(pause_word(p))
            {
                return;
            }
            // One plan per mount and side at most (R1): an engine that
            // asks more often under one "go on" is asking about a plan
            // it was already told to carry out.
            if self.devices[d].answered >= self.pause_allowance {
                let n = self.devices[d].answered;
                self.find(
                    Judge::World,
                    Some(&name),
                    found(
                        "pause",
                        format!(
                            "paused again ({}) after {n} answers to one confirmation: more than one per mount and side",
                            pause_word(p)
                        ),
                    ),
                );
                return;
            }
            self.answer_pause(d);
        }
    }

    // ----- ops --------------------------------------------------------------

    fn play(&mut self, op: &Op) {
        self.log(format!("op {}", op_text(op)));
        match op {
            Op::Person { side, act } => {
                let before = self.hearth_files();
                let applied = match side {
                    Side::Web => self.web_act(act),
                    Side::Device(name) => self.device_act(name, act),
                };
                if matches!(side, Side::Web) {
                    self.hearth_changed_from(&before);
                }
                self.note_hearth_contents();
                self.log(format!("  applied {applied}"));
                if applied {
                    self.person_names.extend(judge::person_file_name(act));
                    self.excuse_moves(op);
                    self.note_web_move(side, act);
                    self.note_item_changed(side, act);
                }
                self.record(SimEvent::Person {
                    side: side.clone(),
                    act: act.clone(),
                    applied,
                });
                self.act_carried_out(op, applied);
            }
            Op::Admin(a) => {
                let before = self.hearth_files();
                let applied = self.admin(a);
                self.hearth_changed_from(&before);
                self.log(format!("  applied {applied}"));
                if applied {
                    self.excuse_moves(op);
                    self.web_moves_excused = true;
                    for dev in &mut self.devices {
                        dev.witness.others_acted(None);
                    }
                    // A change of a file's content or place behind Hearth's
                    // back is another side's change, heard at each device's
                    // next read of the feed (the lead on the mass-change
                    // guard, 2026-12-05; `Witness::others_changed`).
                    if let Admin::BackendEdit(path, _)
                    | Admin::BackendDelete(path)
                    | Admin::BackendRetype(path, _)
                    | Admin::BackendChange(path, _) = a
                    {
                        for dev in &mut self.devices {
                            dev.witness.others_changed(path);
                        }
                    }
                }
                self.note_hearth_contents();
                self.record(SimEvent::Admin {
                    op: a.clone(),
                    applied,
                });
                self.act_carried_out(op, applied);
            }
            Op::Fault { device, fault } => {
                self.fault(device, fault, &op_text(op));
                self.record(SimEvent::Fault {
                    device: device.clone(),
                    fault: fault.clone(),
                });
            }
            // The confirmation is recorded where it answers a pause
            // (`answer_pause`), not here: a "go on" said before the engine
            // has asked waits for the pause it is meant for.
            Op::Confirm { device } => self.confirm(device),
            Op::AllowMount { device, path } => {
                let allowed = self.allow_mount(device, path);
                self.log(format!("  applied {allowed}"));
                self.act_carried_out(op, allowed);
            }
            Op::Remove { device, path } => {
                let pressed = self.remove(device, path);
                self.record(SimEvent::Remove {
                    device: device.clone(),
                    path: path.clone(),
                });
                self.act_carried_out(op, pressed);
            }
            Op::Settle => {
                for dev in &mut self.devices {
                    dev.sent_at_round_start = dev.sent_at_settle.clone();
                }
                self.settle();
                for dev in &mut self.devices {
                    dev.sent_at_settle = dev.sent.clone();
                    // A restore under a write that no write met in the
                    // round and its settle ends unused (the model's word;
                    // here the write of the round may come while settling,
                    // the engine being slower than the model's rounds).
                    dev.link.faults.restore_under_write = false;
                }
            }
            Op::Run(n) => self.run_steps(u64::from(*n)),
            Op::Expect(e) => {
                if let Some(detail) = self.unmet(e) {
                    self.find(Judge::Run, None, found("expect", detail));
                }
            }
        }
    }

    /// A person's change of an item's content or place, for the world's
    /// R1 count (MQ12: an approved item changed since its confirmation
    /// counts afresh): the web's reaches every device when it hears of it,
    /// a device's own at once (and the others through its writes).
    fn note_item_changed(&mut self, side: &Side, act: &Act) {
        // The person's edit of a synced file whose replace by Hearth's
        // content is already waiting on Hearth: the device may have
        // counted that replace for R1 before it sees the edit
        // (`Witness::edited_over_waiting`).
        if let (Side::Device(name), Act::Edit { path, .. } | Act::Retype { path, .. }) = (side, act)
        {
            let h = self.hearth.borrow();
            let d = self.device_index(name);
            let dev = &mut self.devices[d];
            let waiting = dev.obs.as_ref().and_then(|obs| {
                let n = obs
                    .nodes
                    .iter()
                    .find(|n| n.local_path.as_ref().is_some_and(|l| l.display() == *path))?;
                let base = n.synced.as_ref().and_then(|s| s.hash)?;
                let entry = n.remote.as_ref()?.id.0.parse::<u64>().ok()?;
                let at = h.path_of(entry)?;
                let there = h.person_tree().get(&at).copied().flatten()?.0;
                (there != base).then(|| (n.mount.0.clone(), format!("node {}", n.node.0)))
            });
            if let Some((mount, item)) = waiting {
                dev.witness.edited_over_waiting(&mount, item);
            }
        }
        let paths: Vec<&String> = match act {
            Act::Edit { path, .. } | Act::Retype { path, .. } | Act::Delete { path } => vec![path],
            Act::Rename { from, to } => vec![from, to],
            _ => return,
        };
        for dev in &mut self.devices {
            let own = matches!(side, Side::Device(n) if *n == dev.spec.name);
            if !own {
                for p in &paths {
                    dev.witness.others_acted(Some(p));
                }
            }
            // Another device's act reaches this one through its writes on
            // Hearth (`judge_step`); the web's is on Hearth now and is
            // heard at this device's next read of Hearth; the person's own
            // act counts at once.
            match side {
                Side::Device(n) if *n != dev.spec.name => {}
                Side::Web => {
                    for p in &paths {
                        dev.witness.others_changed(p);
                    }
                }
                Side::Device(_) => {
                    for p in &paths {
                        dev.witness.item_changed(p);
                    }
                }
            }
        }
    }

    /// The person's "Remove" on a `no_trash` listing (3.7, R52): pressed on
    /// the item the device lists `NoTrash` at `path` (as on disk, or as
    /// Hearth's path for the new content of a replace that waits), it
    /// tells the engine (`Engine::remove_without_trash`), and the world's
    /// I1 lets the item's content go until the next settled point.
    /// Whether there was such a listing to press.
    fn remove(&mut self, device: &str, path: &str) -> bool {
        let d = self.device_index(device);
        let dev = &mut self.devices[d];
        let listed = dev.obs.as_ref().and_then(|o| {
            o.problems
                .iter()
                .filter(|p| p.kind == ProblemKind::NoTrash)
                .find(|p| {
                    p.path == path
                        || p.node.and_then(|n| o.node(n)).is_some_and(|n| {
                            n.local_path.as_ref().map(LocalPath::display).as_deref() == Some(path)
                        })
                })
                .and_then(|p| p.node)
        });
        let Some(node) = listed else {
            self.log(format!(
                "  remove {device:?} {path:?}: nothing listed no_trash there"
            ));
            return false;
        };
        // The content the person lets go: what the item holds on the
        // disk now (the engine may meanwhile have it under its temporary
        // name: the content is the same).
        let content = dev.obs.as_ref().and_then(|o| o.node(node)).and_then(|n| {
            n.local_path
                .as_ref()
                .and_then(|p| dev.disk.content(p))
                .map(|b| Hash::of(&b))
                .or_else(|| n.local.as_ref().and_then(|l| l.hash))
        });
        if let Some(h) = content {
            dev.witness.person_chose_remove(h);
        }
        let result = dev.engine.as_mut().map(|e| e.remove_without_trash(node));
        match result {
            Some(Ok(())) => {
                dev.quiet = false;
                self.log(format!("  remove {device:?} {path:?}: pressed"));
                true
            }
            Some(Err(e)) => {
                let name = self.devices[d].spec.name.clone();
                self.find(
                    Judge::Run,
                    Some(&name),
                    found("run", format!("remove_without_trash failed: {e}")),
                );
                false
            }
            None => false,
        }
    }

    /// N25: in a run that requires its acts, an act that could not be
    /// carried out ends the run with a finding, so a named scenario never
    /// passes without doing what it says.
    fn act_carried_out(&mut self, op: &Op, applied: bool) {
        if !applied && self.cfg.require_acts {
            self.find(
                Judge::Run,
                None,
                found(
                    "scenario",
                    format!("`{}` could not be carried out", op_text(op)),
                ),
            );
        }
    }

    fn count_sent(&mut self, d: usize, requests: &[Logged]) {
        for l in requests {
            *self.devices[d].sent.entry(l.name).or_default() += 1;
            let key = (
                self.devices[d].spec.name.clone(),
                format!("{} {:?}", l.name, l.outcome),
            );
            *self.settle_tally.entry(key).or_default() += 1;
            let this = format!("{} {:?} {:?}", l.name, l.path, l.outcome);
            let repeated = &mut self.devices[d].repeated;
            if repeated.0 == this {
                repeated.1 += 1;
            } else {
                *repeated = (this, 1);
            }
        }
    }

    /// Why an expectation of the scenario does not hold now, or none
    /// when it does. Read from the world: Hearth's tree and trash, the
    /// device's disk, its requests; a listing from the engine's
    /// observation, the one place a listing is.
    #[allow(clippy::too_many_lines)] // one arm per kind of expectation
    fn unmet(&self, e: &Expect) -> Option<String> {
        let says = |i: &Item| match i {
            Item::File(c) => format!("a file holding {c}"),
            Item::Folder => "a folder".to_owned(),
            Item::Absent => "nothing".to_owned(),
        };
        // What is at a path, in the words of an expectation.
        let is = |found: Option<Option<Hash>>, want: &Item| match (found, want) {
            (None, Item::Absent) | (Some(None), Item::Folder) => true,
            (Some(Some(h)), Item::File(c)) => h == Hash::of(&content_bytes(c)),
            _ => false,
        };
        let shown = |found: Option<Option<Hash>>| match found {
            None => "nothing".to_owned(),
            Some(None) => "a folder".to_owned(),
            Some(Some(h)) => format!("a file holding {h}"),
        };
        let h = self.hearth.borrow();
        match e {
            Expect::Hearth(path, want) => {
                let found = h.person_tree().get(path).map(|v| v.map(|x| x.0));
                (!is(found, want)).then(|| {
                    format!(
                        "Hearth was expected to have {} at {path:?} and has {}",
                        says(want),
                        shown(found)
                    )
                })
            }
            Expect::Trash(c, want) => {
                let there = h.trash_hashes().contains(&Hash::of(&content_bytes(c)));
                (there != *want).then(|| {
                    format!(
                        "Hearth's trash was expected {} {c}",
                        if *want { "to hold" } else { "not to hold" }
                    )
                })
            }
            Expect::Device(d, path, want) => {
                let disk = &self.devices[self.device_index(d)].disk;
                let p = lp(path);
                let found = match disk.content(&p) {
                    Some(bytes) => Some(Some(Hash::of(&bytes))),
                    None if disk.is_folder(&p) => Some(None),
                    None => None,
                };
                (!is(found, want)).then(|| {
                    format!(
                        "{d} was expected to have {} at {path:?} and has {}",
                        says(want),
                        shown(found)
                    )
                })
            }
            Expect::ComputerTrash(d, c, want) => {
                let dev = &self.devices[self.device_index(d)];
                let there = dev
                    .disk
                    .trash_hashes()
                    .contains(&Hash::of(&content_bytes(c)));
                (there != *want).then(|| {
                    format!(
                        "{d}'s computer trash was expected {} {c}; it holds {:?}",
                        if *want { "to hold" } else { "not to hold" },
                        dev.disk
                            .trash()
                            .iter()
                            .map(|t| (t.original.display(), t.hash))
                            .collect::<Vec<_>>()
                    )
                })
            }
            Expect::Recovered(d, c, want) => {
                let dev = &self.devices[self.device_index(d)];
                let hash = Hash::of(&content_bytes(c));
                let there = dev
                    .disk
                    .files()
                    .iter()
                    .any(|f| judge::in_recovered(&f.path) && f.hash == hash);
                (there != *want).then(|| {
                    format!(
                        "{d}'s recovered folder was expected {} {c}",
                        if *want { "to hold" } else { "not to hold" }
                    )
                })
            }
            Expect::EngineFolderClean(d) => {
                let dev = &self.devices[self.device_index(d)];
                let marker = LocalPath::from_strs(&[ENGINE_DIR, "root"]);
                let extra: Vec<String> = dev
                    .disk
                    .files()
                    .iter()
                    .filter(|f| {
                        f.path
                            .0
                            .first()
                            .is_some_and(|n| n.0 == ENGINE_DIR.as_bytes())
                            && f.path != marker
                    })
                    .map(|f| f.path.display())
                    .collect();
                (!extra.is_empty()).then(|| {
                    format!("{d}'s .hearthsync/ was expected to hold the marker alone; it holds {extra:?}")
                })
            }
            Expect::Listed(d, path, kind) => {
                let dev = &self.devices[self.device_index(d)];
                let listed: Vec<String> = dev
                    .obs
                    .iter()
                    .flat_map(|o| &o.problems)
                    .map(|p| format!("{:?} {:?}", p.path, p.kind))
                    .collect();
                let there = dev.obs.iter().flat_map(|o| &o.problems).any(|p| {
                    format!("{:?}", p.kind) == *kind
                        && (p.path == *path
                            || p.node
                                .and_then(|n| dev.obs.as_ref()?.node(n))
                                .is_some_and(|n| {
                                    n.local_path.as_ref().map(LocalPath::display).as_ref()
                                        == Some(path)
                                        || n.remote_path.as_ref().map(|r| r.join("/")).as_ref()
                                            == Some(path)
                                }))
                });
                (!there).then(|| {
                    format!("{d} was expected to list {path:?} as {kind}; it lists {listed:?}")
                })
            }
            Expect::ListsNothing(d) => {
                let dev = &self.devices[self.device_index(d)];
                let listed: Vec<String> = dev
                    .obs
                    .iter()
                    .flat_map(|o| &o.problems)
                    .map(|p| format!("{:?} {:?}", p.path, p.kind))
                    .collect();
                (!listed.is_empty())
                    .then(|| format!("{d} was expected to list nothing; it lists {listed:?}"))
            }
            Expect::HearthIdsUnique(want) => {
                let reused = self.hearth.borrow().ids_reused;
                ((reused == 0) != *want).then(|| {
                    format!("Hearth gave {reused} entry ids a second time; expected unique: {want}")
                })
            }
            Expect::EpochsRenewed => {
                let h = self.hearth.borrow();
                let kept: Vec<String> = h
                    .epochs_before_restore
                    .iter()
                    .filter(|(k, e)| h.state.storages.get(*k).is_some_and(|s| &s.epoch == *e))
                    .map(|(k, _)| k.clone())
                    .collect();
                let none = h.epochs_before_restore.is_empty();
                drop(h);
                if none {
                    Some("no restore happened, so no epoch was renewed".to_owned())
                } else {
                    (!kept.is_empty()).then(|| {
                        format!("these storages kept their epoch across the restore: {kept:?}")
                    })
                }
            }
            Expect::Paused(d, why) => {
                let dev = &self.devices[self.device_index(d)];
                let now = dev.paused.as_ref().map(pause_word);
                (now != Some(why.as_str()))
                    .then(|| format!("{d} was expected to be paused ({why}); it is {now:?}"))
            }
            Expect::Sent(d, name, want) | Expect::SentInRound(d, name, want) => {
                let dev = &self.devices[self.device_index(d)];
                let count =
                    |m: &BTreeMap<&'static str, u64>| m.get(name.as_str()).copied().unwrap_or(0);
                let in_round = matches!(e, Expect::SentInRound(..));
                let n = if in_round {
                    count(&dev.sent) - count(&dev.sent_at_round_start)
                } else {
                    count(&dev.sent)
                };
                ((n > 0) != *want).then(|| {
                    format!(
                        "{d} was expected {} {name}{}; it sent {n}",
                        if *want {
                            "to have sent"
                        } else {
                            "never to send"
                        },
                        if in_round { " in the last round" } else { "" }
                    )
                })
            }
            Expect::HearthHolds(c) => {
                let hash = Hash::of(&content_bytes(c));
                let there = h
                    .person_tree()
                    .values()
                    .any(|v| v.is_some_and(|x| x.0 == hash));
                (!there).then(|| format!("no current file on Hearth holds {c}"))
            }
            Expect::HearthKept(c) => {
                let hash = Hash::of(&content_bytes(c));
                (!h.kept_hashes().contains(&hash))
                    .then(|| format!("nothing Hearth's writes kept holds {c}"))
            }
            Expect::DeviceHolds(d, c) => {
                let dev = &self.devices[self.device_index(d)];
                let hash = Hash::of(&content_bytes(c));
                (!real_contents(&dev.disk).contains(&hash))
                    .then(|| format!("no file at a real name on {d} holds {c}"))
            }
        }
    }

    /// A person saves this content somewhere: it is saved bytes from now
    /// on, and no longer something they threw away for good.
    fn person_saves(&mut self, content: &str) {
        let h = Hash::of(&content_bytes(content));
        self.outside_changed.remove(&h);
        self.saved.insert(h);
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
            Act::Retype { path, content } => h.web_retype(path, content_bytes(content)),
            Act::Restore { path } => h.web_restore(path),
            // Not things a person does in the web app.
            Act::Symlink { .. } | Act::Touch { .. } => false,
        };
        // What a person removes for good is their doing, nobody's write.
        let _ = h.take_gone_for_good();
        drop(h);
        if let Act::Create { content, .. }
        | Act::Edit { content, .. }
        | Act::Retype { content, .. } = act
        {
            self.person_saves(content);
        }
        if done {
            self.wake_all();
        }
        done
    }

    /// A person's act on a device, told to its engine by the watcher at
    /// once; whether it was carried out.
    fn device_act(&mut self, name: &str, act: &Act) -> bool {
        let d = self.device_index(name);
        match self.person_on_device(d, act) {
            Some(touched) => {
                self.tell_watcher(d, touched);
                true
            }
            None => false,
        }
    }

    /// Carries out a person's act on device `d`'s disk and keeps the
    /// world's account of what was saved and removed; the paths it
    /// touched when it was carried out, none when it could not be. The
    /// engine is told nothing here (`tell_watcher`).
    #[allow(clippy::too_many_lines)] // one arm per act of the scenario format
    fn person_on_device(&mut self, d: usize, act: &Act) -> Option<Vec<LocalPath>> {
        let shift = self.mtime_shift();
        let now_ns = self.time.now_ns();
        let removed_mounts = self.mount_folders_taken_away(d, act);
        // A mount's folder the person moves is held as that mount's from
        // before the move (`Witness::mount_folders`), also where no
        // settled point saw it at its place.
        if let Act::Rename { from, .. } = act {
            for (mount, item) in self.mount_folders_at_or_below(d, from, false) {
                self.devices[d].witness.mount_folder_held(&mount, item);
            }
        }
        let dev = &mut self.devices[d];
        let before: BTreeSet<Hash> = real_contents(&dev.disk);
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
            // The trash is Hearth's: restored in the web app only (the
            // reader refuses it on a device).
            Act::Restore { .. } => false,
        };
        // The disk notes what a person's save replaced for an engine step
        // in progress; between steps the comparison below says it.
        let _ = dev.disk.take_replaced();
        let after = real_contents(&dev.disk);
        dev.witness
            .person_removed(before.difference(&after).copied());
        for h in after.difference(&before) {
            dev.witness.person_saved(*h);
        }
        // What the person's act brought to a real name is theirs, saved
        // and whole: also a file the engine wrote whole in its own places
        // that the person moved into the tree (the lead's ruling on quick
        // 23547: `.hearthsync` renamed to `d8/d10` put the engine's marker
        // at `d8/d10/root`, and I4 called it never whole). What the
        // engine itself puts at a real name gains nothing here.
        self.saved.extend(after.difference(&before).copied());
        if let Act::Create { content, .. }
        | Act::Edit { content, .. }
        | Act::Retype { content, .. } = act
        {
            self.person_saves(content);
        }
        if ok {
            for m in &removed_mounts {
                self.devices[d].witness.mount_folder_removed(m);
            }
            let dev = &mut self.devices[d];
            dev.witness.folders_now(&dev.disk);
            self.note_person_move(d, act);
        }
        ok.then_some(touched)
    }

    /// The present mounts whose folder on device `d` this act, a delete
    /// or a change of kind, takes away (the folder itself or one above
    /// it), read before the act: the folder at the mount's place must be
    /// the one the device knows as the mount's (`Witness::
    /// is_mount_folder`), not a folder of the person's own standing there
    /// (the lead's rulings on E49 and of 2026-12-02). A rename or move is
    /// not a removal: the folder stays the device's end of a pair.
    fn mount_folders_taken_away(&self, d: usize, act: &Act) -> Vec<String> {
        let (Act::Delete { path: gone } | Act::Retype { path: gone, .. }) = act else {
            return Vec::new();
        };
        // Of a mount present as the device last knew it: what it was
        // told, not Hearth's history (the lead on quick 20837).
        self.mount_folders_at_or_below(d, gone, true)
            .into_iter()
            .map(|(mount, _)| mount)
            .collect()
    }

    /// The present mounts (ids) whose place is `path` or below it and
    /// whose folder stands there on device `d` as the mount's own
    /// (`Witness::is_mount_folder`), each with that folder's disk item.
    /// Present on Hearth now, or, with `as_told`, by the last answer to
    /// `mounts` the device received (`Witness::told_present`).
    fn mount_folders_at_or_below(
        &self,
        d: usize,
        path: &str,
        as_told: bool,
    ) -> Vec<(String, u128)> {
        let dev = &self.devices[d];
        let path: String = path.nfc().collect();
        self.hearth
            .borrow()
            .state
            .mounts
            .iter()
            .filter(|m| {
                let present = if as_told {
                    dev.witness.told_present(&m.id)
                } else {
                    m.present
                };
                present && !m.path.is_empty()
            })
            .filter_map(|m| {
                // As told, the folder is where the device holds it: Hearth
                // may have moved the mount since, and the device's folder
                // still stands at the old place (races/local-move-mount-*).
                let place = as_told
                    .then(|| judge::mount_folder_place(&dev.witness, &dev.disk, &m.id))
                    .flatten()
                    .unwrap_or_else(|| lp(&m.path));
                if !judge::within(&place.display(), &path) {
                    return None;
                }
                let item = dev.disk.item_id(&place)?;
                // A removal counts only of the folder the device held as
                // this mount's by its own record: at a settled point
                // (`Witness::mount_folders`), or in the engine's database
                // now (a recorded step: the observation's row of the
                // folder). A
                // folder the engine made and never recorded (its process
                // died first) is not that: what the person then puts
                // there is theirs at an arriving mount's place (the lead
                // on races/crash-mount-made, 2026-12-04).
                let held = if as_told {
                    dev.witness.mount_folder_of(&m.id) == Some(item)
                        || dev.obs.as_ref().is_some_and(|o| {
                            o.nodes.iter().any(|n| {
                                n.mount.0 == m.id
                                    && n.local_path.as_ref() == Some(&place)
                                    && n.local.as_ref().is_some_and(|l| l.file_id.id == item)
                            })
                        })
                } else {
                    dev.witness.is_mount_folder(item)
                };
                (dev.disk.is_folder(&place) && held).then(|| (m.id.clone(), item))
            })
            .collect()
    }

    /// Keeps the account `undone_moves` judges: a person's move or rename
    /// on device `d` by the item's file id, and drops what a person's
    /// delete or retype took away.
    fn note_person_move(&mut self, d: usize, act: &Act) {
        let dev = &mut self.devices[d];
        if let Act::Rename { from: gone, .. }
        | Act::Delete { path: gone }
        | Act::Retype { path: gone, .. } = act
        {
            dev.witness.person_took_away(gone);
            // What the device listed below it as not synced stays on
            // Hearth (plan 3.17, R21 part 3), whatever the listing does
            // after this moment.
            if let Some(o) = dev.obs.as_ref() {
                dev.witness.unsynced_below_taken(gone, &o.problems);
            }
        }
        if let Act::Create { path: put, .. }
        | Act::Mkdir { path: put }
        | Act::Retype { path: put, .. }
        | Act::Copy { to: put, .. }
        | Act::Rename { to: put, .. } = act
        {
            dev.witness.person_put(put);
        }
        // A rename into a name this device ignores is, for sync, a delete
        // (plan 3.17, R21): the item has not moved on as far as Hearth goes,
        // so its entry may go, and its old place counts as a delete's.
        if let Act::Rename { from, to } = act {
            let (ignore, _) = hearth_sync_core::ignore::IgnoreRules::new(&dev.cfg.ignore);
            // The new name, or a folder above it, is ignored (folders above
            // it are folders; the item itself is what the rename left).
            let parts: Vec<&str> = to.split('/').collect();
            let last_is_folder = dev.disk.is_folder(&lp(to));
            let into_ignored = (1..=parts.len())
                .any(|n| ignore.is_ignored(&parts[..n], n < parts.len() || last_is_folder));
            if !into_ignored {
                dev.witness.person_moved_from(from);
            }
            dev.witness.person_moved(from, to);
        }
        // The folders the person made or moved into place, by the disk's
        // item: what the world's rule on a mount's place takes for the
        // person's own (`judge::mount_places_kept`).
        if let Act::Rename { to: put, .. } = act
            && dev.disk.is_folder(&lp(put))
            && let Some(id) = dev.disk.item_id(&lp(put))
        {
            dev.witness.person_made_folder(id);
        }
        // A folder newly made is a new item, whatever number the volume
        // gave it (`Witness::person_new_folder`).
        if let Act::Mkdir { path: put } | Act::Retype { path: put, .. } = act
            && dev.disk.is_folder(&lp(put))
            && let Some(id) = dev.disk.item_id(&lp(put))
        {
            dev.witness.person_new_folder(id);
        }
        match act {
            Act::Rename { from, to } => {
                let (from, to) = (lp(from), lp(to));
                if let Some((id, birth)) = dev.disk.item_identity(&to) {
                    dev.person_moves.insert(id, (from, to, birth));
                }
            }
            Act::Delete { path } | Act::Retype { path, .. } => {
                let gone = lp(path);
                dev.person_moves
                    .retain(|_, (_, to, _)| !to.0.starts_with(&gone.0));
            }
            _ => {}
        }
    }

    /// Whether a carried-out act may move items of devices other than the
    /// actor's on Hearth: then no undone move is judged on them until the
    /// next settled point.
    fn excuse_moves(&mut self, op: &Op) {
        let actor = match op {
            // A device's move, delete or retype may move what the other
            // devices hold; its other acts, and the web's creates, edits
            // and new folders, move nothing anywhere.
            Op::Person {
                side: Side::Device(name),
                act: Act::Rename { .. } | Act::Delete { .. } | Act::Retype { .. },
            } => Some(name.clone()),
            Op::Person {
                side: Side::Device(_),
                ..
            }
            | Op::Person {
                side: Side::Web,
                act: Act::Create { .. } | Act::Edit { .. } | Act::Mkdir { .. },
            } => return,
            _ => None,
        };
        for dev in &mut self.devices {
            if actor.as_ref() != Some(&dev.spec.name) {
                dev.moves_excused = true;
            }
        }
    }

    /// Keeps the account `undone_web_moves` judges: a web move or rename
    /// recorded by the entry it moved (the latest stands), a web delete or
    /// retype at or above where an entry went drops it, and a device's
    /// move, delete or retype excuses every web move until the next
    /// settled point (that person may have moved the same items).
    fn note_web_move(&mut self, side: &Side, act: &Act) {
        match (side, act) {
            (Side::Web, Act::Rename { from, to }) => {
                let at = self.hearth.borrow().at_path(to);
                if let Some(id) = at {
                    self.web_moves.insert(id, (from.clone(), to.clone()));
                }
            }
            (Side::Web, Act::Delete { path } | Act::Retype { path, .. }) => {
                let inside = format!("{path}/");
                self.web_moves
                    .retain(|_, (_, to)| to != path && !to.starts_with(&inside));
            }
            (Side::Device(_), Act::Rename { .. } | Act::Delete { .. } | Act::Retype { .. }) => {
                self.web_moves_excused = true;
            }
            _ => {}
        }
    }

    /// The world's rule that a person's move in the web app is not undone
    /// (review 2026-12-01 P7, N33's own case: a web move into a share that
    /// both devices put back): at a settled point an entry the person
    /// moved or renamed in the web app since the last one is not back at
    /// its old place on Hearth, by its entry, unless somebody else may
    /// have moved it (`web_moves_excused`). Judged as I8: the devices
    /// converged on a tree the people did not make.
    fn undone_web_moves(&mut self) -> Vec<Found> {
        let moves = std::mem::take(&mut self.web_moves);
        if std::mem::take(&mut self.web_moves_excused) {
            return Vec::new();
        }
        let h = self.hearth.borrow();
        let mut out = Vec::new();
        for (id, (from, to)) in moves {
            let now = h.path_of(id);
            let back = now.as_deref().map(|p| p.nfc().collect::<String>())
                == Some(from.nfc().collect::<String>());
            if back && from.nfc().ne(to.nfc()) {
                out.push(Found {
                    guarantee: "I8",
                    path: Some(from.clone()),
                    detail: format!(
                        "the person moved {from:?} to {to:?} in the web app, and at the settled point Hearth has it back at its old place: a person's move undone"
                    ),
                });
            }
        }
        out
    }

    /// The world's rule that a person's move is not undone (the end-to-end
    /// kill stage's fault, `races/rename-before-finish-answer-lost`): at a
    /// settled point an item the person moved or renamed on this device
    /// since the last one is not back at its old place, by its file id,
    /// unless somebody else may have moved it (`moves_excused`), or the
    /// move went into or out of a mount that lacks a right: the engine
    /// rolls such a move back, sent or not (R18; Nextcloud's
    /// testMoveSyncedFileIntoReadOnlyFolderRestoresContent). A move
    /// whose two places are one name on this volume (a change of case on
    /// a case-insensitive one) cannot be told from its undoing and is not
    /// judged. Judged as I8: the device converged on a tree the people
    /// did not make.
    fn undone_moves(&mut self, d: usize) -> Vec<Found> {
        let dev = &mut self.devices[d];
        let moves = std::mem::take(&mut dev.person_moves);
        if std::mem::take(&mut dev.moves_excused) {
            return Vec::new();
        }
        let kind = dev.disk.kind();
        let same_name = |a: &LocalPath, b: &LocalPath| {
            a.0.len() == b.0.len()
                && a.0
                    .iter()
                    .zip(&b.0)
                    .all(|(x, y)| kind.key(&x.0) == kind.key(&y.0))
        };
        let h = self.hearth.borrow();
        let lacks_a_right = |p: &LocalPath| {
            h.perms_at(&p.display())
                .is_some_and(|r| r & judge::FULL_RIGHTS != judge::FULL_RIGHTS)
        };
        let mut out = Vec::new();
        for (id, (from, to, birth)) in moves {
            if same_name(&from, &to) || lacks_a_right(&from) || lacks_a_right(&to) {
                continue;
            }
            // The same item, by number and birth: a freed number handed to
            // a new file at the old place is another item.
            let item = Some((id, birth));
            if dev.disk.item_identity(&from) == item && dev.disk.item_identity(&to) != item {
                out.push(found(
                    "I8",
                    format!(
                        "the person moved {:?} to {:?}, and at the settled point it is back at its old place: a person's move undone",
                        from.display(),
                        to.display()
                    ),
                ));
            }
        }
        out
    }

    /// What the watcher of device `d` says of a person's change to these
    /// paths: the folders they are in changed, or nothing when the
    /// scenario armed `watcher-miss` (then the periodic scan finds it).
    fn tell_watcher(&mut self, d: usize, touched: Vec<LocalPath>) {
        let now_ns = self.time.now_ns();
        let rescan_ns = i64::try_from(self.devices[d].cfg.rescan_interval_s)
            .unwrap_or(i64::MAX)
            .saturating_mul(1_000_000_000);
        let dev = &mut self.devices[d];
        {
            dev.quiet = false;
            dev.waited = false;
            // A person changed something on this device: it is no longer
            // a settled engine told only that the network changed, and
            // R25's "a new wait and nothing else" ends here (quick seed
            // 115: a network change at a settled point, then a person's
            // change, whose delete was taken for a settled engine's).
            dev.quiet_watch = 0;
            if dev.watcher_miss {
                dev.watcher_miss = false;
                *dev.fired.entry("watcher-miss").or_default() += 1;
                dev.missed_until = Some(now_ns.saturating_add(rescan_ns));
            } else if let Some(e) = dev.engine.as_mut() {
                // A host drops what its watcher says of the engine's own
                // folder (docs/core-design.md, "What a host must do").
                let own = |p: &LocalPath| p.0.first().is_some_and(|n| n.0 == b".hearthsync");
                for p in touched.into_iter().filter(|p| !own(p)) {
                    e.notify(Event::FolderChanged(
                        p.parent().unwrap_or_else(LocalPath::root),
                    ));
                }
            }
        }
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

    /// A restored or rebuilt Hearth: every device resyncs without history,
    /// and what it had in flight is dropped (R22, R53 point 6).
    fn history_lost_by(&mut self, a: &Admin) {
        if matches!(
            a,
            Admin::Restore
                | Admin::RestoreByHand
                | Admin::RestoreUnseen
                | Admin::NewInstance
                | Admin::NewInstanceEmpty
        ) {
            for dev in &mut self.devices {
                dev.witness.hearth_history_lost();
            }
        }
    }

    /// Before an operator's act, which may take a mount from its place (a
    /// share leaves, a mount is moved): each device's folder standing at
    /// a present mount's place as the mount's own is held as that mount's
    /// (`Witness::mount_folders`), also where no settled point saw it
    /// there (the archived quick seed 20883: the share left before the
    /// first settled point).
    fn note_mount_folders(&mut self) {
        let places: Vec<String> = {
            let h = self.hearth.borrow();
            let present = h.state.mounts.iter().filter(|m| m.present);
            present.map(|m| m.path.clone()).collect()
        };
        for d in 0..self.devices.len() {
            for place in places.iter().filter(|p| !p.is_empty()) {
                // The mount at exactly this place: nothing below it.
                for (mount, item) in self.mount_folders_at_or_below(d, place, false) {
                    if self
                        .hearth
                        .borrow()
                        .state
                        .mounts
                        .iter()
                        .any(|m| m.id == mount && m.path == *place)
                    {
                        self.devices[d].witness.mount_folder_held(&mount, item);
                    }
                }
            }
        }
    }

    /// The operator's act; whether it changed anything.
    #[allow(clippy::too_many_lines)] // one arm per operator's act of the scenario format
    fn admin(&mut self, a: &Admin) -> bool {
        self.note_mount_folders();
        let mut h = self.hearth.borrow_mut();
        let applied = match a {
            Admin::ShareArrive(p) => h.set_share_present(p, true),
            Admin::ShareLeave(p) => h.set_share_present(p, false),
            Admin::Restore => h.restore(),
            Admin::RestoreByHand => h.restore_by_hand(),
            Admin::RestoreUnseen => h.restore_unseen(),
            Admin::Restart => {
                h.restart();
                true
            }
            Admin::LegacyName(p) => h.legacy_name(p),
            Admin::CursorExpire => {
                h.expire_cursors();
                true
            }
            Admin::EmptyTrash => {
                h.empty_trash();
                true
            }
            Admin::Refuse(p, code) => match code {
                RefuseCode::Locked => {
                    h.refuse_path(p, Refusal::Locked);
                    true
                }
                RefuseCode::Quota => {
                    h.refuse_path(p, Refusal::Quota);
                    true
                }
                RefuseCode::Virus => {
                    h.refuse_path(p, Refusal::Infected);
                    true
                }
                RefuseCode::ScanUnavailable => {
                    h.refuse_path(p, Refusal::ScanUnavailable);
                    true
                }
                // Rights are per mount (sync-api.md 5.2): a revoked right
                // is the share's `perms` lowered, with the tag.
                RefuseCode::Forbidden => h.revoke_rights(p),
            },
            Admin::Unrefuse(p) => {
                let lifted = h.unrefuse_path(p);
                h.restore_rights(p) || lifted
            }
            Admin::NewInstance => {
                h.new_instance();
                true
            }
            Admin::NewInstanceEmpty => {
                h.new_empty_instance();
                true
            }
            Admin::Quota(n) => {
                h.quota = Some(*n);
                true
            }
            Admin::BackendChange(p, c) => h.backend_change(p, content_bytes(c)),
            Admin::BackendEdit(p, c) => h.backend_edit(p, content_bytes(c)),
            Admin::BackendDelete(p) => h.backend_delete(p),
            Admin::BackendRetype(p, c) => h.backend_retype(p, content_bytes(c)),
            Admin::BackendRename(a, b) => h.backend_rename(a, b),
            // Applied: Hearth looked, whatever it found.
            Admin::Scan => {
                h.scan_outside();
                true
            }
            Admin::StorageDown(p) => h.set_storage_down(p, true),
            Admin::StorageUp(p) => h.set_storage_down(p, false),
            Admin::ShareTopRename(p, name) => h.owner_moves_top(p, name),
            Admin::HashAll => {
                h.web_hash_all();
                true
            }
            Admin::ShareMove(from, to) => h.move_share(from, to),
            Admin::SharePerms(p, perms) => h.set_share_perms(p, *perms),
            Admin::E2eeRequired(on) => {
                h.set_e2ee_required(*on);
                true
            }
            Admin::E2eeDefault => {
                h.set_e2ee_policy(hearth_sync_core::remote::E2eePolicy::Default);
                true
            }
            Admin::MountMove(m, to) => h.mount_move(m, to),
            Admin::Maintenance(on) => {
                h.service = if *on {
                    Service::Maintenance
                } else {
                    Service::Up
                };
                true
            }
            Admin::Wait(seconds) => {
                let ns = i64::try_from(*seconds)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(1_000_000_000);
                self.time.advance(ns);
                true
            }
        };
        drop(h);
        self.after_admin(a, applied);
        applied
    }

    /// What follows an operator's act, whatever it was: what it removed
    /// for good is the operator's doing, what a backend act replaced on a
    /// mount with versions is R52's accepted risk, a restart's guard may
    /// find a restore by hand (6.8), a backend's new content is saved
    /// content, and a restore loses every device's history.
    fn after_admin(&mut self, a: &Admin, applied: bool) {
        let (outside, found) = {
            let mut h = self.hearth.borrow_mut();
            let _ = h.take_gone_for_good();
            (h.take_outside_changed(), h.take_restore_found())
        };
        if let Some(at) = found {
            self.record(SimEvent::RestoreFound {
                device: None,
                after: Rc::new(at),
            });
        }
        self.outside_changed.extend(outside);
        if let Admin::BackendChange(_, c) | Admin::BackendEdit(_, c) | Admin::BackendRetype(_, c) =
            a
        {
            self.saved.insert(Hash::of(&content_bytes(c)));
        }
        if applied {
            self.history_lost_by(a);
        }
        self.wake_all();
    }

    /// Arms or lifts a fault on a device. `text` is the scenario's line,
    /// kept for the report of a numbered fault that never happens.
    #[allow(clippy::too_many_lines)] // one arm per fault word of the scenario format
    fn fault(&mut self, name: &str, f: &Fault, text: &str) {
        let d = self.device_index(name);
        if let Some(word) = f.once() {
            self.devices[d].armed.push((word, text.to_owned()));
        }
        let dev = &mut self.devices[d];
        let was_quiet = dev.quiet;
        dev.quiet = false;
        dev.waited = false;
        let calls = dev.disk.calls();
        let disk_at = |n: u32| calls + u64::from(n.max(1));
        match f {
            Fault::Offline => dev.link.faults.offline = true,
            Fault::Online => {
                if std::mem::take(&mut dev.link.faults.offline)
                    && let Some(e) = dev.engine.as_mut()
                {
                    e.notify(Event::NetworkChanged);
                }
            }
            Fault::Drop(n) => dev.link.arm(NetFault::Drop, u64::from(*n)),
            Fault::Stall(n) => dev.link.arm(NetFault::Stall, u64::from(*n)),
            Fault::LoseAnswer(n) => dev.link.arm(NetFault::Lose, u64::from(*n)),
            Fault::Throttle(n) => dev.link.arm(NetFault::Throttle, u64::from(*n)),
            Fault::ServerError(n) => dev.link.arm(NetFault::Error, u64::from(*n)),
            Fault::Unavailable(n) => dev.link.arm(NetFault::Unavailable, u64::from(*n)),
            Fault::Draining(n) => dev.link.arm(NetFault::Draining, u64::from(*n)),
            Fault::Duplicate(n) => dev.link.arm(NetFault::Duplicate, u64::from(*n)),
            Fault::KillAtRequest(n) => dev.link.arm(NetFault::Kill, u64::from(*n)),
            Fault::PowerCutAtRequest(n) => dev.link.arm(NetFault::Cut, u64::from(*n)),
            Fault::Corrupt(n) => {
                dev.link.arm_corrupt_read(u64::from(*n));
                dev.witness.altered();
            }
            Fault::CorruptUpload(n) => {
                dev.link.arm_corrupt_upload(u64::from(*n));
                dev.witness.altered();
            }
            Fault::Crash(n) => {
                dev.disk.faults.kill_at.insert(disk_at(*n), Death::Kill);
            }
            Fault::CrashDbLost(n) => {
                dev.disk.faults.kill_at.insert(disk_at(*n), Death::Kill);
                dev.lose_database_at_death = true;
            }
            Fault::PowerCut(n) => {
                dev.disk.faults.kill_at.insert(disk_at(*n), Death::PowerCut);
            }
            Fault::StoreCut(n) => {
                if let Some(e) = dev.engine.as_mut() {
                    e.store_mut().fail_writes_after(Some(*n as usize));
                    dev.store_cut = Some(*n);
                }
            }
            Fault::DbCut(n) => {
                if let Some(e) = dev.engine.as_mut() {
                    e.store_mut().cut_after_commit(Some(*n));
                }
            }
            Fault::DiskFull(n) => {
                let at = dev.disk.writes() + u64::from((*n).max(1));
                dev.disk.faults.full_at.insert(at);
            }
            Fault::Deny(p) => {
                dev.witness.denied_again(p);
                let keys = path_keys(&dev.disk, p);
                dev.witness
                    .blocked(p, files_below(&dev.disk, p), judge::Blocked::Denied);
                dev.disk.deny(keys);
                dev.denied_paths.push(p.clone());
            }
            // The permission given back: a change the disk reports, as at
            // a settle (`lift_device_conditions`). The witness keeps the
            // path blocked until the settled point, which only excuses more.
            Fault::DenyEnd(p) => {
                let keys = path_keys(&dev.disk, p);
                dev.disk.faults.denied.remove(&keys);
                dev.denied_paths.retain(|x| x != p);
                dev.witness.denial_ended(p, dev.clock.on_time_ns());
                dev.permission_back(self.time.now_ns());
                if let Some(e) = dev.engine.as_mut() {
                    e.notify(Event::FolderChanged(
                        lp(p).parent().unwrap_or_else(LocalPath::root),
                    ));
                }
            }
            Fault::ReadOnly(p) => {
                dev.witness.denied_again(p);
                let keys = path_keys(&dev.disk, p);
                // The engine's refusal of a write there is the disk's
                // denial (`Denied`), so the listing's judge reads it as one.
                dev.witness
                    .blocked(p, files_below(&dev.disk, p), judge::Blocked::Denied);
                dev.disk.make_read_only(keys);
                dev.denied_paths.push(p.clone());
            }
            Fault::InUse(p) => {
                let keys = path_keys(&dev.disk, p);
                dev.witness
                    .blocked(p, files_below(&dev.disk, p), judge::Blocked::InUse);
                dev.disk.hold_open(keys);
                if !dev.in_use_paths.contains(p) {
                    dev.in_use_paths.push(p.clone());
                }
            }
            Fault::InUseEnd(p) => {
                let keys = path_keys(&dev.disk, p);
                dev.disk.close(&keys);
                dev.in_use_paths.retain(|x| x != p);
                // The scenario's close is as silent as the settle's: the
                // next settle waits for the engine's slow retry too.
                dev.files_closed(self.time.now_ns());
            }
            Fault::Bitrot(n) => {
                let at = dev.disk.reads() + u64::from((*n).max(1));
                dev.disk.faults.bitrot_at.insert(at);
                dev.witness.altered();
            }
            Fault::EditAfterRename(n, c) => {
                let bytes = content_bytes(c);
                self.saved.insert(Hash::of(&bytes));
                let dev = &mut self.devices[d];
                dev.disk.faults.edit_after_rename = Some(((*n).max(1), bytes));
            }
            Fault::ChangeDuringRead(p, c) => {
                let bytes = content_bytes(c);
                self.saved.insert(Hash::of(&bytes));
                let dev = &mut self.devices[d];
                dev.disk.faults.change_during_read = Some((path_keys(&dev.disk, p), bytes));
            }
            Fault::Skew(s) => dev.clock.skew(*s),
            // A clean shutdown between engine steps: the system flushes the
            // disk, the process stops, the machine is off for `secs` of the
            // world's time and boots again (a new boot id, the monotonic
            // clock from zero), and the engine starts on its database.
            Fault::Reboot(secs) => {
                dev.disk.shut_down();
                dev.quiet_watch = 0;
                // The process ended, cleanly, and a new life starts: its
                // hello and its read of the feed are a start-up's, never a
                // settled engine's requests (R25 ends at a death). The
                // recorder is told so, as of any death (quick seeds 20118,
                // 20244, generated 7065, 7157 on 2f0eff8: a reboot after a
                // settled point, whose restart the model took for a
                // settled engine's requests).
                let name = dev.spec.name.clone();
                self.record(SimEvent::Died { device: name });
                let dev = &mut self.devices[d];
                let consistent = dev.start_again();
                dev.clock
                    .reboot(i64::from(*secs).saturating_mul(1_000_000_000));
                let name = dev.spec.name.clone();
                self.log(format!("  {name}: rebooted, off for {secs} s"));
                match consistent {
                    Ok(v) => self.find_engine(&name, v),
                    Err(e) => self.find(
                        Judge::Engine,
                        Some(&name),
                        found("I11", format!("store unreadable: {e}")),
                    ),
                }
                self.observe(d);
            }
            Fault::ReuseNumber => dev.disk.faults.reuse_number = true,
            Fault::RootVanishAt(n) => {
                // The cut is this disk's power cut whenever it comes.
                dev.witness.disk_cut();
                let seed = dev.random.draw();
                dev.disk.faults.vanish_at.insert(disk_at(*n), seed);
            }
            Fault::RootVanish => {
                dev.witness.disk_cut();
                let line = dev.disk.root_vanish(&mut dev.random);
                self.log(format!("  {line}"));
            }
            Fault::RootReplaced => {
                dev.witness.disk_cut();
                let line = dev.disk.root_replace(&mut dev.random);
                self.log(format!("  {line}"));
            }
            Fault::VolumeChanged => dev.disk.volume_change(),
            Fault::RootBack => {
                let away = dev.disk.root_state() != RootState::Present;
                // A root going inside a step that has not come yet ends
                // unused here, as the word says in both readers
                // (docs/model.md, `root-vanish-at`).
                dev.disk.faults.vanish_at.clear();
                dev.disk.root_back();
                if away {
                    dev.root_returned();
                }
            }
            Fault::WatcherOverflow => {
                if let Some(e) = dev.engine.as_mut() {
                    e.notify(Event::WatcherOverflow);
                }
            }
            Fault::WatcherMiss => dev.watcher_miss = true,
            Fault::NetworkChange => {
                // R25: a settled engine told only that the network
                // changed starts a new wait and does nothing else. Its
                // next steps are judged for that.
                if was_quiet {
                    dev.quiet_watch = QUIET_STEPS;
                    dev.quiet_acks = 0;
                }
                if let Some(e) = dev.engine.as_mut() {
                    e.notify(Event::NetworkChanged);
                }
            }
            Fault::SignedOut => dev.link.faults.refused = Some(Standing::SignedOut),
            Fault::Revoked => dev.link.faults.refused = Some(Standing::Revoked),
            Fault::ClientRefused => dev.link.faults.refused = Some(Standing::ClientRefused),
            Fault::AccountDisabled => dev.link.faults.refused = Some(Standing::AccountDisabled),
            Fault::ApiUnsupported => dev.link.faults.refused = Some(Standing::ApiUnsupported),
            Fault::Served => dev.link.faults.refused = None,
            Fault::RestoreUnderWrite => dev.link.faults.restore_under_write = true,
            Fault::DbDeleted => self.lose_database(d),
            // No trash for the root's volume, or for a place, from now on
            // (R52; `settle` does not bring it back).
            Fault::NoTrash => self.devices[d].disk.no_trash_on_volume(),
            Fault::NoTrashBelow(path) => self.devices[d].disk.no_trash_below(&lp(path)),
            Fault::Race(kind, n, order) => {
                let content = race_content(self.races_armed);
                self.races_armed += 1;
                self.devices[d].race = Some((*kind, (*n).max(1), content, *order));
            }
            Fault::AfterCrash(n, kind, old, new) => {
                let content = race_content(self.races_armed);
                self.races_armed += 1;
                self.devices[d].after_crash =
                    Some(((*n).max(1), *kind, old.clone(), new.clone(), content));
            }
            Fault::PlaceAtCopy(folder, path) => {
                let content = race_content(self.races_armed);
                self.races_armed += 1;
                self.devices[d].place_at_copy = Some((*folder, path.clone(), content));
            }
            Fault::Place(folder, path, n) => {
                let content = race_content(self.races_armed);
                self.races_armed += 1;
                self.devices[d].place = Some((*folder, path.clone(), content, (*n).max(1)));
            }
        }
    }

    /// The scenario's `confirm`: the person says "go on" to the device's
    /// present pause and to every pause it comes to up to the end of the
    /// next settle. A scenario writes `confirm` on the line after the act
    /// that will make the engine pause, before the engine has had a step
    /// to notice; and one act can make it pause more than once (one plan
    /// per mount and side: R1).
    fn confirm(&mut self, name: &str) {
        let d = self.device_index(name);
        self.devices[d].confirm_pending = true;
        self.devices[d].answered = 0;
        self.devices[d].answered_kinds.clear();
        if self.devices[d].paused.is_some() {
            self.answer_pause(d);
        } else {
            self.log("  kept for the next pause".to_owned());
        }
    }

    /// The person says yes to syncing the mount at `path` on device
    /// `name` (sync-api.md 4, `prompt: ask`; `Engine::select_mount`).
    /// Whether Hearth has such a mount and the engine knows it.
    fn allow_mount(&mut self, name: &str, path: &str) -> bool {
        let id = {
            let h = self.hearth.borrow();
            h.state
                .mounts
                .iter()
                .find(|m| m.present && m.path == path)
                .map(|m| MountId(m.id.clone()))
        };
        let d = self.device_index(name);
        let Some(id) = id else { return false };
        let Some(e) = self.devices[d].engine.as_mut() else {
            return false;
        };
        let known = e
            .observe()
            .is_ok_and(|o| o.mounts.iter().any(|m| m.id == id));
        let allowed = known && e.select_mount(&id, true).is_ok();
        if allowed {
            // By the mount's identity: a mount the operator moves stays
            // allowed at its new path (rulings/r56-a-moved-outside-mount-
            // keeps-the-computers-trash).
            self.devices[d].witness.allowed_mounts.insert(id.0.clone());
        }
        allowed
    }

    /// The world's judgement of the pause device `d` is in: its findings,
    /// and the crossings a confirmation restarts (`judge::pause_is_due`).
    fn pause_judged(&self, d: usize, p: &PauseReason) -> (Vec<judge::Found>, Vec<judge::Approved>) {
        let dev = &self.devices[d];
        judge::pause_is_due(
            &dev.witness,
            p,
            &dev.cfg,
            dev.obs.as_ref(),
            &dev.disk,
            &self.hearth.borrow(),
        )
    }

    /// The person says "go on" to the pause device `d` is in.
    fn answer_pause(&mut self, d: usize) {
        self.devices[d].answered += 1;
        if let Some(p) = &self.devices[d].paused {
            let word = pause_word(p);
            self.devices[d].answered_kinds.insert(word);
        }
        let agreed = match self.devices[d].paused.clone() {
            Some(p) => self.pause_judged(d, &p).1,
            None => Vec::new(),
        };
        let dev = &mut self.devices[d];
        let Some(e) = dev.engine.as_mut() else { return };
        let mut failed = None;
        match dev.paused.take() {
            Some(PauseReason::MassChange(v)) => {
                e.approve_mass_change(v.token);
                // Only the crossings the world's own count agrees with
                // start again (`judge::pause_is_due`).
                dev.witness.mass_confirmed(&agreed);
            }
            Some(PauseReason::InstanceChanged { .. }) => {
                failed = e.confirm_new_instance().err();
            }
            // R5: the folder found in the root's place becomes the root.
            // R5, and also a root that is there but that the engine does
            // not know (a database lost while another folder stood in its
            // place, the root then back: quick 24253 on 94c12d6): the
            // person's "go on" makes it the root. Only after a lost
            // database: a present root's pause otherwise is one that came
            // back, and the go-on resumes it (quick 0-199 on 1a7a40b).
            Some(PauseReason::RootUnavailable)
                if dev.disk.root_state() == RootState::Replaced
                    || (dev.disk.root_state() == RootState::Present && dev.database_lost) =>
            {
                if dev.disk.root_state() == RootState::Replaced {
                    dev.disk.root_accept();
                }
                dev.witness.root_accepted();
                let mut env = Env {
                    fs: &mut dev.disk,
                    remote: &mut dev.link,
                    clock: &*dev.clock,
                    random: &mut dev.random,
                    scheduler: &mut dev.sched,
                };
                failed = e.confirm_replaced_root(&mut env).err();
            }
            Some(_) => e.resume(),
            None => {}
        }
        dev.quiet = false;
        dev.waited = false;
        let name = dev.spec.name.clone();
        self.log(format!("  {name}: pause answered"));
        // Every answer is one confirmation of a pause to a judge (the
        // model's `Event::Confirm`): a "go on" kept for a later pause, or
        // one that answers several plans, confirms at each answer, and one
        // that never meets a pause confirms nothing.
        self.record(SimEvent::Confirm {
            device: name.clone(),
        });
        if let Some(err) = failed {
            self.find(
                Judge::Run,
                Some(&name),
                found("run", format!("confirm failed: {err}")),
            );
        }
        self.observe(d);
    }

    // ----- settling ---------------------------------------------------------

    /// What a settle lifts on every device: the disk's denials and files
    /// held open, Hearth's refusals of the device, the lack of network;
    /// and it ends unused a root going inside a step and a program's write
    /// after a move to a temporary name that have not come yet, as both
    /// readers' words say (docs/model.md).
    fn lift_device_conditions(&mut self) {
        let mut closed = Vec::new();
        let mut undenied = Vec::new();
        for dev in &mut self.devices {
            dev.disk.faults.vanish_at.clear();
            dev.disk.faults.edit_after_rename = None;
            // Each denial lifted is the model's `deny-end` (a `read-only`
            // path is no denial: the model has no word for it).
            for p in &dev.denied_paths {
                if dev.disk.faults.denied.contains(&path_keys(&dev.disk, p)) {
                    undenied.push((dev.spec.name.clone(), p.clone()));
                }
            }
            dev.disk.faults.denied.clear();
            dev.disk.faults.read_only.clear();
            dev.disk.faults.in_use.clear();
            let was_open = std::mem::take(&mut dev.in_use_paths);
            if !was_open.is_empty() {
                dev.files_closed(self.time.now_ns());
            }
            for p in was_open {
                closed.push((dev.spec.name.clone(), p));
            }
            // Permissions given back are a change the disk reports (the
            // item's attributes changed); a file another program closes
            // is not, and waits for the engine's own slow retry.
            let lifted = std::mem::take(&mut dev.denied_paths);
            if !lifted.is_empty() {
                dev.permission_back(self.time.now_ns());
            }
            let at = dev.clock.on_time_ns();
            for p in &lifted {
                dev.witness.denial_ended(p, at);
            }
            if let Some(e) = dev.engine.as_mut() {
                for p in lifted {
                    e.notify(Event::FolderChanged(
                        lp(&p).parent().unwrap_or_else(LocalPath::root),
                    ));
                }
            }
            dev.link.faults.refused = None;
            // The network returns: the one case in which settling tells an
            // engine that the network changed. An engine whose network
            // never left is told nothing (R25: no event the trace does
            // not record; finding 17b of the review).
            if std::mem::take(&mut dev.link.faults.offline)
                && let Some(e) = dev.engine.as_mut()
            {
                e.notify(Event::NetworkChanged);
            }
            dev.quiet = false;
            dev.waited = false;
        }
        // Every file another program held open is closed: an event of the
        // trace, as the scenario's own `in-use-end` is.
        for (device, path) in closed {
            self.record(SimEvent::Fault {
                device,
                fault: Fault::InUseEnd(path),
            });
        }
        for (device, path) in undenied {
            self.record(SimEvent::Fault {
                device,
                fault: Fault::DenyEnd(path),
            });
        }
    }

    /// Standing conditions are lifted, everything settles; then
    /// convergence and quiet are judged. Numbered faults stay armed: one
    /// that has not happened yet happens while settling, or is reported.
    fn settle(&mut self) {
        self.report.settles += 1;
        let found = {
            let mut h = self.hearth.borrow_mut();
            h.service = Service::Up;
            h.all_storages_up();
            // A database put back by hand is found by the server's guard
            // within its minute (sync-api.md 6.8, G1): settling waits
            // that out, as it waits out a retry timer. Until then a
            // device may rightly hold what the old lineage told it.
            if let Some(due) = h.guard_due_us() {
                self.time.advance_to(due.saturating_mul(1000));
            }
            // What changed on an outside storage's far side reaches
            // Hearth by its scan (sync-api.md 4, `prompt`): a settled
            // point is one after Hearth has looked.
            h.scan_outside()
        };
        if found > 0 {
            self.log(format!(
                "  Hearth's scan of its outside storages found {found} changes"
            ));
        }
        self.note_hearth_contents();
        self.lift_device_conditions();
        let start = self.tick;
        self.settle_tally.clear();
        for dev in &mut self.devices {
            dev.repeated = (String::new(), 0);
        }
        loop {
            if self.stop() {
                return;
            }
            self.host_fixes();
            // A quiet device whose own timer the world's clock has passed
            // runs again (`Device::wake_at`).
            for dev in &mut self.devices {
                if dev.quiet && dev.wake_at.is_some_and(|t| t <= dev.clock.now_ns()) {
                    dev.quiet = false;
                    dev.waited = false;
                    dev.wake_at = None;
                }
            }
            let busy = self.devices.iter().any(|d| d.paused.is_none() && !d.quiet);
            if !busy {
                break;
            }
            if let Some(looping) = self.proven_loop() {
                self.record(SimEvent::Stuck {
                    reason: looping.detail.clone(),
                });
                self.find(Judge::World, None, looping);
                return;
            }
            if self.tick - start > self.cfg.settle_bound {
                let busy: Vec<String> = self
                    .devices
                    .iter()
                    .filter(|d| d.paused.is_none() && !d.quiet)
                    .map(|d| d.spec.name.clone())
                    .collect();
                let bound = self.cfg.settle_bound;
                // What the busy devices sent most while settling: a loop
                // shows as one request thousands of times.
                let mut most: Vec<(u64, String)> = self
                    .settle_tally
                    .iter()
                    .filter(|((device, _), _)| busy.contains(device))
                    .map(|((device, what), n)| (*n, format!("{device} {what}")))
                    .collect();
                most.sort_by(|a, b| b.cmp(a));
                let most: Vec<String> = most
                    .into_iter()
                    .take(4)
                    .map(|(n, what)| format!("{n} x {what}"))
                    .collect();
                self.log_busy_journals(&busy);
                self.record(SimEvent::Stuck {
                    reason: format!("not settled within {bound} steps"),
                });
                self.find(
                    Judge::World,
                    None,
                    Found {
                        guarantee: "I7",
                        // Not a loop of one request (that is proven
                        // sooner): a hang, by the devices still busy.
                        path: Some(format!("hang: {busy:?}")),
                        detail: format!(
                            "not settled within {bound} steps: {busy:?} still busy; most of it: {most:?}"
                        ),
                    },
                );
                return;
            }
            self.run_steps(1);
        }
        self.log(format!("settled after {} steps", self.tick - start));
        self.judge_settled();
        // The settled point is recorded before the quiet steps that follow
        // it (docs/model-needs.md: "After `Settled`, the runner lets every
        // engine run until it waits, and records those steps too"): a
        // death in them is after the settled point, and ends that
        // device's quiet for the model as for the world (quick seed 148).
        self.record(SimEvent::Settled);
        if !self.stop() {
            self.judge_quiet();
        }
        for dev in &mut self.devices {
            dev.confirm_pending = false;
            dev.database_lost = false;
            dev.answered = 0;
            dev.answered_kinds.clear();
            dev.missed_until = None;
        }
        let mut h = self.hearth.borrow_mut();
        h.settled();
        h.take_backup();
    }

    /// A loop needs no 20,000 steps to be one: the same request for the
    /// same path, answered the same way a thousand times in a row with no
    /// other request between, will not end.
    fn proven_loop(&self) -> Option<Found> {
        let d = self
            .devices
            .iter()
            .find(|d| d.repeated.1 >= LOOP_PROOF && !d.repeated.0.starts_with("wait "))?;
        let (what, n) = &d.repeated;
        // The outcome carries the loop's request, path and answer (review
        // N7): one loop is not another, nor a hang.
        Some(Found {
            guarantee: "I7",
            path: Some(format!("loop: {what}")),
            detail: format!(
                "a sync loop: {} sent {what} {n} times in a row while settling",
                d.spec.name
            ),
        })
    }

    /// What each busy engine still holds at a hang, for whoever classes
    /// it: its journal (kind, durable point, tries, not before) and its
    /// listings, from its last observation.
    fn log_busy_journals(&mut self, busy: &[String]) {
        for name in busy {
            let lines: Vec<String> = self
                .devices
                .iter()
                .filter(|d| &d.spec.name == name)
                .filter_map(|d| d.obs.as_ref())
                .flat_map(|o| {
                    o.ops
                        .iter()
                        .map(|op| {
                            let path = o
                                .node(op.node)
                                .and_then(|n| n.local_path.as_ref())
                                .map(LocalPath::display);
                            format!(
                                "  {name} journal: {:?} {path:?} at {} try {} not before {:?}",
                                op.kind, op.state, op.attempt, op.next_try
                            )
                        })
                        .chain(o.problems.iter().map(|p| {
                            format!("  {name} lists {:?} {:?}: {}", p.kind, p.path, p.reason)
                        }))
                        .collect::<Vec<_>>()
                })
                .collect();
            for l in lines {
                self.log(l);
            }
        }
    }

    /// What a host fixes without asking the person, whenever it arises
    /// while settling: the disk is plugged in again, space is freed.
    fn host_fixes(&mut self) {
        let mut back = Vec::new();
        for dev in &mut self.devices {
            if dev.disk.root_state() != RootState::Present {
                dev.disk.root_back();
                dev.root_returned();
                back.push(dev.spec.name.clone());
            }
            if dev.disk.faults.full {
                dev.disk.faults.full = false;
                dev.quiet = false;
                // Space freed may end a root pause (a lost database whose
                // new life could not write its marker on the full disk:
                // quick 24129, 24171 on f647cb8).
                dev.root_came_back = true;
            }
            // A root pause: the host goes on once after it fixed something
            // (the root back, space freed), never at every turn: a root
            // pause that stands with nothing fixed (a marker moved away:
            // quick 23547 on f647cb8; a replaced root a lost database
            // cannot vouch for) is the person's to answer, and resuming it
            // at every turn spun the engine for good (quick 23645, 24253
            // on 94c12d6: 20,000 steps of "paused: root").
            if dev.root_came_back
                && matches!(dev.paused, Some(PauseReason::RootUnavailable))
                && let Some(e) = dev.engine.as_mut()
            {
                dev.root_came_back = false;
                e.resume();
                dev.paused = None;
                dev.quiet = false;
                dev.waited = false;
            }
        }
        // The root's return is an event of the trace, as the scenario's
        // own `root-back` is: the model gives a replaced root's contents
        // back only there (MQ7; quick 165 on bcdeee8, where a settle
        // brought the root back unrecorded).
        for device in back {
            self.record(SimEvent::Fault {
                device,
                fault: Fault::RootBack,
            });
        }
    }

    /// A settled point: the engine's own functions (I8 to I11) and the
    /// world's judge (I2's bound, I8, I9, I10).
    fn judge_settled(&mut self) {
        for d in 0..self.devices.len() {
            let name = self.devices[d].spec.name.clone();
            if let Some(p) = &self.devices[d].paused {
                // 3.11 and R1: the pause is the right behaviour, and only
                // a person ends it. A scenario that provokes a pause must
                // confirm it; this one does not, so nothing is compared.
                let word = pause_word(p);
                self.find(
                    Judge::Run,
                    Some(&name),
                    found(
                        "scenario",
                        format!(
                            "paused at the settled point ({word}) and the scenario confirms nothing"
                        ),
                    ),
                );
                continue;
            }
            let Some(mut obs) = self.devices[d].obs.clone() else {
                continue;
            };
            self.sabotage_settled(d, &mut obs);
            for p in &obs.problems {
                self.log(format!(
                    "  {name} lists {:?} {:?}: {}",
                    p.kind, p.path, p.reason
                ));
            }
            // A database that cannot say its conflict copies is a finding
            // of its own, never judged as "none" (review N21).
            let copies = match self.devices[d].engine.as_ref().map(Engine::conflict_copies) {
                Some(Ok(c)) => c,
                Some(Err(e)) => {
                    self.find(
                        Judge::Run,
                        Some(&name),
                        found("run", format!("conflict copies could not be read: {e}")),
                    );
                    Vec::new()
                }
                None => Vec::new(),
            };
            self.find_engine(&name, guarantees::i8_converged(&obs));
            self.find_engine(&name, guarantees::i9_conflict_copies(&obs, &copies));
            self.find_engine(&name, guarantees::i10_problems_listed(&obs));
            if let Some(store) = self.devices[d].engine.as_ref().map(Engine::store) {
                match guarantees::i11_store_consistent(store) {
                    Ok(v) => self.find_engine(&name, v),
                    Err(e) => self.find(Judge::Engine, Some(&name), found("I11", e.to_string())),
                }
            }
            let h = self.hearth.borrow();
            let dev = &mut self.devices[d];
            let facts = judge::SettledFacts {
                device: &dev.spec.name,
                disk: &dev.disk,
                obs: &obs,
                cfg: &dev.cfg,
                hearth: &h,
                person_names: &self.person_names,
            };
            let all = judge::settled(&mut dev.witness, &facts);
            drop(h);
            self.find_all(Judge::World, Some(&name), all);
            let undone = self.undone_moves(d);
            self.find_all(Judge::World, Some(&name), undone);
        }
        // Hearth is one for every device: the web's moves are judged once.
        let undone = self.undone_web_moves();
        self.find_all(Judge::World, None, undone);
    }

    /// The sabotages of a settled point (tests/judges.rs): a listing
    /// nothing gives, two copies of one losing version on Hearth, a
    /// person's move put back on the device and on Hearth.
    fn sabotage_settled(&mut self, d: usize, obs: &mut Observation) {
        match self.cfg.sabotage.clone() {
            Some(Sabotage::UndoMove(from, to)) => {
                let undone = self.devices[d]
                    .disk
                    .person_rename(&lp(&to), &lp(&from))
                    .is_ok()
                    && self.hearth.borrow_mut().web_rename(&to, &from);
                if undone {
                    self.cfg.sabotage = None;
                    self.log(format!("  sabotage: {to:?} moved back to {from:?}"));
                }
            }
            Some(Sabotage::FalseListing(path)) => {
                obs.problems.push(hearth_sync_core::observe::ProblemView {
                    node: None,
                    path,
                    kind: hearth_sync_core::tree::ProblemKind::NotSelected,
                    reason: "sabotage".to_owned(),
                    count: 1,
                });
            }
            Some(Sabotage::CopyTwiceAfter(t, path)) if self.tick > t => {
                let mut h = self.hearth.borrow_mut();
                let Some(bytes) = h.content_at(&path) else {
                    return;
                };
                let (stem, ext) = path
                    .rsplit_once('.')
                    .map_or((path.as_str(), String::new()), |(a, b)| {
                        (a, format!(".{b}"))
                    });
                for when in ["2026-11-27 10.00.00", "2026-11-27 10.00.01"] {
                    h.web_write(
                        &format!("{stem} (conflict Lap, {when}){ext}"),
                        bytes.clone(),
                        true,
                    );
                }
                drop(h);
                self.cfg.sabotage = None;
                self.log(format!(
                    "  sabotage: two conflict copies of {path:?} on Hearth"
                ));
            }
            _ => {}
        }
    }

    /// I7's second half: once settled, an engine makes no request but the
    /// wait and changes nothing on its disk, in four more steps.
    fn judge_quiet(&mut self) {
        for d in 0..self.devices.len() {
            if self.devices[d].paused.is_some() {
                continue;
            }
            // The quiet steps are ordinary steps (review N5): faults
            // that fall in them happen and are counted, a crash in them
            // is a crash, and they are judged like every step, for I1 to
            // I6 as well as for quiet (`quiet_watch`).
            let dev = &mut self.devices[d];
            dev.quiet = false;
            dev.waited = false;
            dev.quiet_watch = QUIET_STEPS;
            dev.quiet_acks = 0;
            let deaths = self.report.crashes;
            for _ in 0..QUIET_STEPS {
                if self.stop() || self.devices[d].paused.is_some() {
                    break;
                }
                self.step(d);
            }
            let died = self.report.crashes != deaths;
            let dev = &mut self.devices[d];
            dev.quiet_watch = 0;
            // A process that died in these steps restarts at its next
            // step (hello, the feed): it is not quiet, so a network change
            // after this point is not judged as R25's (`crash`).
            dev.quiet = !died;
        }
    }

    /// The end of the run: every numbered fault is counted, and one that
    /// never happened is found where the run requires its faults.
    fn finish(&mut self) {
        let mut unmet = Vec::new();
        for dev in &self.devices {
            let mut left = dev.fired.clone();
            for (word, text) in &dev.armed {
                self.report.faults_armed += 1;
                match left.get_mut(word) {
                    Some(n) if *n > 0 => {
                        *n -= 1;
                        self.report.faults_fired += 1;
                    }
                    _ => unmet.push(text.clone()),
                }
            }
        }
        if self.cfg.require_faults && !self.stop() {
            for text in unmet {
                self.find(
                    Judge::Run,
                    None,
                    found("scenario", format!("`{text}` never happened")),
                );
            }
        }
    }
}

/// The contents at real names on a disk.
fn real_contents(disk: &SimDisk) -> BTreeSet<Hash> {
    disk.files()
        .iter()
        .filter(|f| !judge::engine_path(&f.path))
        .map(|f| f.hash)
        .collect()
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
                moment: d.moment.as_ref(),
                obs: d.obs.as_ref(),
                online: !d.link.faults.offline,
                on_time_us: d.clock.on_time_ns() / 1000,
                written_under_temporary: &d.written_under_temporary,
            })
            .collect(),
    }
}

/// The ids of the files at or below a path of a disk.
fn files_below(disk: &SimDisk, p: &str) -> Vec<u128> {
    let top = lp(p);
    disk.files()
        .iter()
        .filter(|f| f.path.0.starts_with(&top.0))
        .map(|f| f.file_id.id)
        .collect()
}

fn path_keys(disk: &SimDisk, p: &str) -> Vec<Vec<u8>> {
    p.split('/')
        .map(|c| disk.kind().key(c.as_bytes()))
        .collect()
}

/// One word for a pause, for logs.
#[must_use]
pub fn pause_word(p: &PauseReason) -> &'static str {
    match p {
        PauseReason::RootUnavailable => "root",
        PauseReason::InstanceChanged { .. } => "instance",
        PauseReason::MassChange(_) => "mass_change",
        PauseReason::SignedOut(_) => "signed_out",
        PauseReason::ClientRefused(_) => "client_refused",
        PauseReason::Forbidden(_) => "forbidden",
        PauseReason::ApiVersion => "api_version",
        PauseReason::TempFolderUnreadable(_) => "temp_folder",
        PauseReason::VolumeChanged(_) => "volume_changed",
    }
}

/// Whether the phase is paused (for recorders).
#[must_use]
pub fn paused_word(obs: &Observation) -> Option<&'static str> {
    match &obs.phase {
        Phase::Paused(p) => Some(pause_word(p)),
        _ => None,
    }
}
