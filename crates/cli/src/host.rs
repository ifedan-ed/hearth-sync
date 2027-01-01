//! The host: the loop that owns one engine and steps it against the real
//! disk and the real Hearth (docs/core-design.md, "What a host must do").
//!
//! One thread owns the engine, the store, the file system and the HTTP
//! client, and is the only one that touches them. Three helpers only
//! bring it news through one channel: the watcher (folders that changed),
//! the signal thread (stop) and the control socket (commands). Each puts
//! its news in the channel first and then ends the open wait, so news is
//! never slept through.
//!
//! Everything outside the loop is reached through a small interface (the
//! disk, Hearth, the clock, the source of news, the maker of the store
//! and of the watcher), so the loop itself is driven in tests with the
//! core's test kit and no thread, socket or real time.
//!
//! Invariants:
//!
//! - The engine is stepped by this thread alone, one step at a time, and
//!   a stop or a command is acted on only between two steps: a step is
//!   never cut in the middle by this program's own doing. (A second stop
//!   signal ends the process at once, as a kill from outside does; that
//!   is the engine's crash recovery to handle.)
//! - The loop decides nothing about sync. It passes on what happened,
//!   steps the engine, and waits where the engine says there is nothing
//!   to do.
//! - While the person has paused it, the engine is not stepped at all.
//! - An idle turn of the loop lasts at least `IDLE_FLOOR` unless news
//!   arrived, whatever a server answers and whatever timer the engine
//!   names: a timer nearer than the floor is met at the floor.
//! - `status` says "up to date" only when the host knows of nothing to
//!   the contrary: no news was handed to the engine since its last step,
//!   that step found nothing to do, the journal is empty, every chosen
//!   mount is settled, the last wait was answered by Hearth, and the
//!   folder is being watched.
//! - A setting is saved before the loop acts on it (a pause, a resume, a
//!   choice of folders): a save that fails changes nothing.
//! - The host never believes in a watcher that is gone: when one stops,
//!   and whenever the engine is resumed after its root was unavailable, a
//!   new one is started and the engine is told to scan everything.
//! - Nothing is written into the synced folder by the host before the
//!   folder is known to be the root that was set up: the volume's probe
//!   (which writes a scratch folder of the engine's) runs only when the
//!   marker there is the database's, on a first start (the folder
//!   `connect` was given), or when the person confirms the folder there
//!   (`confirm-root`). Every engine is made with the facts of a probe of
//!   that moment (docs/core-design.md, "The volume probe"); while the
//!   folder at the root's path is not known to be the root there is no
//!   engine, and the host looks again every minute.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hearth_sync_core::Config;
use hearth_sync_core::engine::{Engine, EngineError, Event, PauseReason, StepOutcome, WaitOutcome};
use hearth_sync_core::env::{Clock, Env, FirstReady, Random};
use hearth_sync_core::fs::Fs;
use hearth_sync_core::ids::{ConflictId, Kind, MountId, NodeId};
use hearth_sync_core::observe::{Observation, Phase, Side};
use hearth_sync_core::remote::Remote;
use hearth_sync_core::store::{MetaKey, Store, StoreError, StoreResult};
use hearth_sync_core::tree::{ConflictRow, OpKind};
use hearth_sync_core::view::local_node_at;
use hearth_sync_core::volume::{Volume, VolumeFacts, changed_message};
use hearth_sync_fs::probe::probe;

use crate::system::{SystemFs, Timing, WatchEvent, Watcher};
use hearth_sync_remote::{FileTokenStore, HttpRemote, Origin, WaitGate, user_agent};
use hearth_sync_store::SqliteStore;

use crate::activity::{Activity, Paths};
use crate::control::{self, Asked, LimitChange, Reply, Request};
use crate::error::{CliError, CliResult, context};
use crate::home::{Home, Settings, check_apart};
use crate::received::Received;
use crate::status::{
    Direction, FolderLine, MassChangeLine, MountLine, OriginalLine, ProblemLine, State,
    StatusReport, StopKind, TRANSFERS_SHOWN, TransferLine,
};

/// The shortest an idle turn of the loop lasts when no news arrived.
const IDLE_FLOOR: Duration = Duration::from_secs(1);

/// How often a stop that may end by itself (the root's disk plugged in
/// again, space freed) is tried again, and how often a watcher that could
/// not be started is.
const STOPPED_RETRY: Duration = Duration::from_secs(60);

/// A failure of the state database is answered with one fresh start. A
/// second failure within this time of the first ends `run`: the database
/// is then failing, not hiccuping, and starting afresh again and again
/// would only spin.
const FRESH_START_APART: Duration = Duration::from_secs(60);

/// The program's version, for the `User-Agent` and the device list.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The `User-Agent` of this client (sync-api.md 1.2).
pub(crate) fn agent_name() -> String {
    user_agent(VERSION, "cli")
}

/// News for the loop.
pub(crate) enum News {
    /// The watcher's hint.
    Watch(WatchEvent),
    /// SIGTERM or SIGINT.
    Stop,
    /// A command from the control socket.
    Asked(Asked),
}

/// What a wait for news came to.
pub(crate) enum Waited {
    /// News arrived.
    News(News),
    /// The time ran out.
    TimedOut,
    /// No news can ever arrive: everything that could send it is gone.
    Closed,
}

/// Where the loop's news comes from, and its only way to sleep: every
/// sleep is a wait for news, so news that arrives is never slept through.
pub(crate) trait Inbox {
    /// News that is there now.
    fn take(&mut self) -> Option<News>;
    /// Waits for news, for `at_most` if given.
    fn wait(&mut self, at_most: Option<Duration>) -> Waited;
    /// Time since some fixed moment, by a clock that never goes back (the
    /// floor of an idle turn is measured with it, not with the wall
    /// clock, which a person or the network may set).
    fn monotonic(&self) -> Duration;
}

/// The loop's news from the channel the three helpers send into.
struct ChannelInbox {
    news: Receiver<News>,
    started: Instant,
}

impl Inbox for ChannelInbox {
    fn take(&mut self) -> Option<News> {
        self.news.try_recv().ok()
    }

    fn wait(&mut self, at_most: Option<Duration>) -> Waited {
        match at_most {
            Some(d) => match self.news.recv_timeout(d) {
                Ok(news) => Waited::News(news),
                Err(RecvTimeoutError::Timeout) => Waited::TimedOut,
                Err(RecvTimeoutError::Disconnected) => Waited::Closed,
            },
            None => self.news.recv().map_or(Waited::Closed, Waited::News),
        }
    }

    fn monotonic(&self) -> Duration {
        self.started.elapsed()
    }
}

/// The disk as the host uses it: the core's `Fs`, and the two things only
/// the host asks of it. (`Any` lets the tests reach their fake behind the
/// interface; nothing else uses it.)
pub(crate) trait HostDisk: Fs + Any {
    /// Has the next call take whatever folder stands at the root's path
    /// (`look_again` of each system's `Fs`). Called only together with
    /// `Engine::resume()` after a `RootUnavailable` stop.
    fn look_again(&mut self);
    /// Probes the root's volume (docs/sync.md 3.8). This writes a scratch
    /// folder of the engine's into the root and removes it, so it is
    /// called only for a folder known to be the root (`Host::start_engine`).
    fn probe(&mut self) -> Result<VolumeFacts, String>;
}

impl HostDisk for SystemFs {
    fn look_again(&mut self) {
        SystemFs::look_again(self);
    }

    fn probe(&mut self) -> Result<VolumeFacts, String> {
        probe(self.root()).map_err(|e| e.to_string())
    }
}

/// Hearth as the host uses it: the core's `Remote`, and one thing for
/// showing.
pub(crate) trait HostRemote: Remote + Any {
    /// Whether the latest request got no answer, or one that says
    /// "later". Shown only while the engine is still starting: once it
    /// runs, the outcome of its wait says the same more exactly.
    fn failing(&self) -> bool;
    /// Sets the bandwidth limits, bytes a second (`HttpRemote::set_limits`).
    fn set_limits(&mut self, upload: Option<u64>, download: Option<u64>);
}

impl HostRemote for HttpRemote<FileTokenStore> {
    fn failing(&self) -> bool {
        HttpRemote::failing(self)
    }

    fn set_limits(&mut self, upload: Option<u64>, download: Option<u64>) {
        HttpRemote::set_limits(self, upload, download);
    }
}

/// A running watcher: kept to keep it running, dropped to stop it.
pub(crate) trait Watching {}

impl Watching for Watcher {}

/// Starts a watcher whose hints go into the loop's news.
pub(crate) type StartWatcher = Box<dyn FnMut() -> CliResult<Box<dyn Watching>>>;

/// The system's clock and time zone, the boot clock and this boot's id.
struct SystemClock {
    /// This boot's id (`system::boot_id`), read once at the start (the
    /// engine asks several times a step); empty where it cannot be read,
    /// which the engine takes as "cannot tell" (`Clock::boot_id`).
    boot_id: String,
}

impl SystemClock {
    /// The clock, with this boot's id read now.
    fn new() -> SystemClock {
        SystemClock {
            boot_id: crate::system::boot_id(),
        }
    }
}

impl Clock for SystemClock {
    fn monotonic_ns(&self) -> u64 {
        // Never set by anyone, never goes back, and counts time asleep
        // (`Clock::monotonic_ns`; `system::since_boot_ns`).
        crate::system::since_boot_ns()
    }

    fn boot_id(&self) -> String {
        self.boot_id.clone()
    }

    fn now_ns(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
    }

    fn utc_offset_s(&self, at_ns: i64) -> i32 {
        use chrono::{Local, Offset, TimeZone};
        Local
            .timestamp_nanos(at_ns)
            .offset()
            .fix()
            .local_minus_utc()
    }
}

/// The system's random source.
struct SystemRandom;

impl Random for SystemRandom {
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        // The system's source does not fail on the kernels this client
        // needs (5.6 or later); if it ever did, the clock's low bits
        // still keep two markers or two jitters apart.
        if getrandom::fill(&mut b).is_err() {
            b = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0u64, |d| d.as_secs() ^ (u64::from(d.subsec_nanos()) << 32))
                .to_ne_bytes();
        }
        u64::from_ne_bytes(b)
    }
}

/// Probes a folder's volume at set-up (docs/sync.md 3.8), and refuses a
/// volume the engine cannot sync on, naming the fact.
pub(crate) fn probe_root(root: &std::path::Path) -> CliResult<Volume> {
    let facts = probe(root)
        .map_err(|e| CliError::new(format!("{} cannot be a synced folder: {e}", root.display())))?;
    volume_of(root, facts)
}

/// The engine's volume from a probe's facts, or the words for one the
/// engine's rules cannot describe.
fn volume_of(root: &std::path::Path, facts: VolumeFacts) -> CliResult<Volume> {
    Volume::from_facts(facts).map_err(|e| {
        CliError::new(format!(
            "{} is on a volume this client cannot sync on ({e})",
            root.display()
        ))
    })
}

/// A line of the client's log (standard error, for the terminal or the
/// service manager's journal).
fn log(text: &str) {
    eprintln!(
        "{} {text}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );
}

/// Whether the system refuses this client the folder at the root's path
/// (its rights, or a Mac's Privacy & Security settings).
fn refused(root: &std::path::Path) -> bool {
    std::fs::read_dir(root).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

/// The words for a stop of the client whose folder is at `root`. A folder
/// the system refuses stops the client as a missing one does, and is not
/// called missing.
fn words_at(root: &std::path::Path, reason: &PauseReason) -> String {
    if *reason == PauseReason::RootUnavailable && refused(root) {
        let where_to = if cfg!(target_os = "macos") {
            " (System Settings, Privacy & Security, Files and Folders; or the folder's own rights)"
        } else {
            ""
        };
        return format!(
            "the system does not let this client open the synced folder {}. Nothing was \
             changed. Allow it{where_to}: it is tried again every minute",
            root.display()
        );
    }
    stop_words(reason)
}

/// The words for a stop, with what the person can do.
fn stop_words(reason: &PauseReason) -> String {
    match reason {
        PauseReason::RootUnavailable => "the synced folder is missing or is not the folder that \
            was set up (a disk not plugged in, a folder moved, replaced or made again). Nothing \
            was changed, and nothing is until that folder is back; it is looked for again every \
            minute. Only if you mean to sync the folder that is there now in its place, as a new \
            one compared with Hearth by content: hearth-sync confirm-root"
            .into(),
        PauseReason::InstanceChanged { was, now } => format!(
            "the server now answers as another Hearth ({now}, was {was}). Nothing was changed. \
             If that is your Hearth: hearth-sync confirm-instance"
        ),
        PauseReason::MassChange(_) => "a large number of files would be removed; see below".into(),
        PauseReason::SignedOut(m) => format!(
            "this device is no longer connected ({m}). Nothing was changed on disk. Connect \
             again: hearth-sync disconnect, then hearth-sync connect"
        ),
        PauseReason::ClientRefused(m) => format!("Hearth refuses this version: {m}"),
        PauseReason::ApiVersion => {
            "this Hearth speaks no version of the sync API this client speaks; update one of them"
                .into()
        }
        PauseReason::Forbidden(m) => format!(
            "Hearth does not let this account sync ({m}). Nothing was changed. Connect this \
             device with an account of your own: hearth-sync disconnect, then hearth-sync connect"
        ),
        PauseReason::TempFolderUnreadable(m) => format!(
            "the engine's own folder .hearthsync/tmp in the synced folder cannot be read ({m}). \
             Nothing is synced until it can: what it holds may be a file of yours. Fix its \
             rights, then: hearth-sync resume"
        ),
        PauseReason::VolumeChanged(changes) => format!(
            "the synced folder is on another kind of volume than when it was set up: {}. \
             Nothing was changed. If the folder is moved back, syncing goes on by itself (it \
             is looked at again every minute). Only if you mean to sync it where it is now, as \
             a new folder compared with Hearth by content: hearth-sync confirm-root",
            changed_message(changes)
        ),
    }
}

/// The name of a stop's kind (status's `stop_kind`).
fn stop_kind(reason: &PauseReason) -> StopKind {
    match reason {
        PauseReason::RootUnavailable => StopKind::RootUnavailable,
        PauseReason::InstanceChanged { .. } => StopKind::InstanceChanged,
        PauseReason::MassChange(_) => StopKind::MassChange,
        PauseReason::SignedOut(_) => StopKind::SignedOut,
        PauseReason::ClientRefused(_) => StopKind::ClientRefused,
        PauseReason::ApiVersion => StopKind::ApiVersion,
        PauseReason::Forbidden(_) => StopKind::Forbidden,
        PauseReason::TempFolderUnreadable(_) => StopKind::TempFolderUnreadable,
        PauseReason::VolumeChanged(_) => StopKind::VolumeChanged,
    }
}

/// Where the original of a conflict copy this client made is on this
/// device; none when that is not certain. An item set aside under a
/// copy's name itself has only its own node in the record, and a folder is
/// not the other version of a file.
fn original_path(store: &dyn Store, c: &ConflictRow) -> StoreResult<Option<String>> {
    let is_file = |node| -> StoreResult<bool> {
        let local = store.node(node)?.and_then(|r| r.local);
        Ok(local.is_some_and(|l| l.kind == Kind::File))
    };
    if c.node == c.copy || !is_file(c.node)? || !is_file(c.copy)? {
        return Ok(None);
    }
    Ok(hearth_sync_core::view::local_path(store, c.node)?.map(|p| p.display()))
}

/// A path from the root as the person types it, as names.
fn path_names(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What a folder's path names in the engine's trees.
enum Chosen {
    /// A mount's own folder.
    Mount(MountId),
    /// A folder inside a mount that Hearth lists.
    Folder(NodeId),
    /// A folder that is only on this device.
    OnlyHere(NodeId),
}

/// How a sleep of the loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slept {
    /// News arrived (it is in the backlog) or was there already.
    News,
    /// The time ran out.
    TimedOut,
    /// No news can ever arrive.
    Closed,
}

/// What the last wait for Hearth came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitSeen {
    /// No wait since the engine last worked.
    None,
    /// Hearth answered (or the host ended the wait early).
    Answered,
    /// Nothing was sent: the engine is not at the point of waiting.
    NotAsked,
    /// Nothing can be sent now, or what was sent got no answer.
    Failing,
}

/// Why a command was not carried out.
/// How many transfers may go at once, as the person sets it
/// (`hearth-sync transfers`): the command, the control socket and a
/// settings file edited by hand are held to the same bounds (review of
/// 2026-12-10, N3: 0 made every engine start fail its own check).
pub(crate) const TRANSFERS_AT_ONCE: std::ops::RangeInclusive<usize> = 1..=16;

/// The words for a number of transfers outside `TRANSFERS_AT_ONCE`.
pub(crate) fn transfers_out_of_range(n: usize) -> String {
    format!(
        "transfers at once: {n} is not a whole number from {} to {}",
        TRANSFERS_AT_ONCE.start(),
        TRANSFERS_AT_ONCE.end()
    )
}

enum Fault {
    /// Refused, with words for the person.
    Refused(CliError),
    /// The state database failed: the loop makes its fresh start.
    Store(StoreError),
    /// The client cannot go on: `run` ends with these words.
    Fatal(CliError),
}

impl From<CliError> for Fault {
    fn from(e: CliError) -> Self {
        Fault::Refused(e)
    }
}

impl From<StoreError> for Fault {
    fn from(e: StoreError) -> Self {
        Fault::Store(e)
    }
}

impl From<EngineError> for Fault {
    fn from(e: EngineError) -> Self {
        match e {
            EngineError::Store(e) => Fault::Store(e),
            EngineError::Config(_) => Fault::Refused(CliError::new(e.to_string())),
        }
    }
}

/// How many steps `confirm-root` gives a new engine to reach its start-up
/// guard: the guard is its first act, so a handful is plenty; a start
/// that is still not done after them is not one that stopped for its root.
const CONFIRM_STEPS: usize = 16;

/// Whether a stop is one a new engine with a new probe may end by itself:
/// the root's folder gone or replaced, or on another volume than when it
/// was set up. The facts are given to an engine once, at its making, so
/// only a new engine can see the folder as it is now.
fn needs_new_engine(reason: &PauseReason) -> bool {
    matches!(
        reason,
        PauseReason::RootUnavailable | PauseReason::VolumeChanged(_)
    )
}

/// Whether the engine stopped over its root, the stops `confirm-root`
/// answers.
fn stopped_for_root(o: &Observation) -> bool {
    matches!(&o.phase, Phase::Paused(r) if needs_new_engine(r))
}

/// How long to sleep after a wait, given what it came to: the time to the
/// engine's own timer (`timer`), the time to the moment Hearth may be
/// asked again, and what is left of the floor. None: only news can change
/// anything, so the caller sleeps its long retry time.
fn idle_sleep(
    outcome: &WaitOutcome,
    timer: Option<Duration>,
    until: impl Fn(i64) -> Duration,
    floor_left: Duration,
) -> Option<Duration> {
    let wanted = match outcome {
        // An answer that came at once must not turn the loop into a spin.
        WaitOutcome::Answered { .. } | WaitOutcome::Paused(_) => Some(Duration::ZERO),
        WaitOutcome::NotAsked => timer,
        WaitOutcome::BackingOff { until_ns: t } | WaitOutcome::Unreachable { retry_at_ns: t } => {
            Some(timer.map_or(until(*t), |d| d.min(until(*t))))
        }
    };
    wanted.map(|d| d.max(floor_left))
}

/// What the stop signals do: the first asks the loop to stop between two
/// steps, a second ends the process at once (a step that hangs on a dead
/// connection would otherwise hold the stop for as long as it hangs).
fn on_signals(
    mut signals: impl Iterator<Item = i32>,
    stop: impl FnOnce(),
    end_now: impl FnOnce(i32),
) {
    if signals.next().is_none() {
        return;
    }
    stop();
    if let Some(signal) = signals.next() {
        end_now(signal);
    }
}

/// Everything a host is made of.
pub(crate) struct Parts<S: Store> {
    pub(crate) home: Home,
    pub(crate) settings: Settings,
    /// Opens the state database: at the start, and again for the fresh
    /// start after a failure.
    pub(crate) open_store: Box<dyn FnMut() -> CliResult<S>>,
    pub(crate) disk: Box<dyn HostDisk>,
    pub(crate) remote: Box<dyn HostRemote>,
    pub(crate) clock: Box<dyn Clock>,
    pub(crate) random: Box<dyn Random>,
    pub(crate) inbox: Box<dyn Inbox>,
    pub(crate) start_watcher: StartWatcher,
}

/// The running client.
pub(crate) struct Host<S: Store> {
    home: Home,
    settings: Settings,
    /// The engine. None while the folder at the root's path is not known
    /// to be the root (the host looks again every minute, and the person
    /// may confirm the folder there), and inside `start_engine`.
    engine: Option<Engine<S>>,
    open_store: Box<dyn FnMut() -> CliResult<S>>,
    disk: Box<dyn HostDisk>,
    remote: Box<dyn HostRemote>,
    clock: Box<dyn Clock>,
    random: Box<dyn Random>,
    inbox: Box<dyn Inbox>,
    start_watcher: StartWatcher,
    /// The watcher, when one runs.
    watcher: Option<Box<dyn Watching>>,
    /// When to try again to start one (on the inbox's clock).
    watcher_retry_at: Option<Duration>,
    /// News taken from the inbox while sleeping, not yet acted on.
    backlog: VecDeque<News>,
    /// The stop the engine is in, as its last step answered; none once
    /// the host has resumed it, until a step says it stopped again.
    stopped: Option<PauseReason>,
    /// The stop last written to the log, so that one that lasts (and is
    /// tried again every minute) is said once.
    logged_stop: Option<PauseReason>,
    /// Whether the last step found nothing to do.
    idle: bool,
    /// Whether the engine was handed news it has not been stepped for.
    news_since_step: bool,
    last_wait: WaitSeen,
    /// `Config::parallel_transfers` of the engine last started: the
    /// number its transfers run with until the next start.
    engine_transfers: usize,
    /// When the last fresh start after a database failure was made (on
    /// the inbox's clock).
    fresh_started_at: Option<Duration>,
    /// The operations finished since this client started, for `status`
    /// (`crate::activity`).
    activity: Activity,
    /// The conflict copies other devices made that arrived here
    /// (`crate::received`).
    received: Received,
    /// The trace, when the run is traced: slow steps are written to it.
    trace: Option<crate::trace::Trace>,
}

/// A step of the engine that takes this long is written to the trace.
const SLOW_STEP: Duration = Duration::from_millis(100);

/// Runs the client in the foreground until it is stopped.
pub(crate) fn run(home: &Home) -> CliResult<()> {
    home.check_private()?;
    let _lock = home.lock()?;
    let settings = home.load()?;
    check_apart(home.dir(), &settings.root)?;
    let origin = Origin::parse(&settings.server).map_err(context("the server's address"))?;
    let remote = HttpRemote::new(
        origin,
        &agent_name(),
        FileTokenStore::new(&home.token_path()),
    )
    .map_err(context("the device's token"))?;
    let gate = remote.wait_gate();
    let disk = SystemFs::new(&settings.root).map_err(context("the synced folder"))?;
    // HEARTH_SYNC_TRACE: every change to the disk, every request to
    // Hearth and every hint of the watcher, written to that file
    // (crate::trace). Off when the variable is not set.
    let trace = crate::trace::Trace::from_env().map_err(context("the trace file"))?;
    let (disk, remote): (Box<dyn HostDisk>, Box<dyn HostRemote>) = match &trace {
        Some(t) => (
            Box::new(crate::trace::TracedDisk::new(disk, t.clone())),
            Box::new(crate::trace::TracedRemote::new(remote, t.clone())),
        ),
        None => (Box::new(disk), Box::new(remote)),
    };

    let (tx, news) = channel::<News>();
    start_signals(&tx, &gate)?;
    {
        let (tx, gate) = (tx.clone(), gate.clone());
        control::serve(&home.endpoint(), move |asked| {
            if tx.send(News::Asked(asked)).is_ok() {
                gate.interrupt();
            }
        })?;
    }
    log(&format!(
        "syncing {} with {} as {}",
        settings.root.display(),
        settings.server,
        settings.device_name
    ));
    let state = home.clone();
    let root = settings.root.clone();
    let traced = trace.clone();
    let result = Host::new(Parts {
        home: home.clone(),
        settings,
        open_store: Box::new(move || {
            state.prepare_state()?;
            SqliteStore::open(&state.state_path()).map_err(context("the state database"))
        }),
        disk,
        remote,
        clock: Box::new(SystemClock::new()),
        random: Box::new(SystemRandom),
        inbox: Box::new(ChannelInbox {
            news,
            started: Instant::now(),
        }),
        start_watcher: Box::new(move || {
            let (tx, gate, trace) = (tx.clone(), gate.clone(), trace.clone());
            Watcher::start(
                &root,
                Timing::PLAN,
                Box::new(move |event| {
                    if let Some(t) = &trace {
                        t.line("watch", &format!("{event:?}"));
                    }
                    if tx.send(News::Watch(event)).is_ok() {
                        gate.interrupt();
                    }
                }),
            )
            .map(|w| Box::new(w) as Box<dyn Watching>)
            .map_err(|e| CliError::new(e.to_string()))
        }),
    })
    .and_then(|mut host| {
        host.trace = traced;
        host.run()
    });
    // The socket's file goes with the client (a pipe goes by itself).
    #[cfg(unix)]
    {
        let crate::system::Endpoint::Socket(path) = home.endpoint();
        let _ = std::fs::remove_file(path);
    }
    log("stopped");
    result
}

/// Turns the stop events (SIGTERM and SIGINT; Windows' console events:
/// `system::on_stop`) into a stop between two steps, and a second one
/// into the end of the process.
fn start_signals(tx: &Sender<News>, gate: &WaitGate) -> CliResult<()> {
    let (events, signals) = channel::<i32>();
    crate::system::on_stop(move |signal| {
        let _ = events.send(signal);
    })
    .map_err(context("cannot listen for the stop signal"))?;
    let (tx, gate) = (tx.clone(), gate.clone());
    std::thread::Builder::new()
        .name("hearth-sync-stop".into())
        .spawn(move || {
            on_signals(
                signals.into_iter(),
                || {
                    if tx.send(News::Stop).is_ok() {
                        gate.interrupt();
                    }
                },
                |signal| {
                    log("told to stop a second time: ending at once");
                    // As a shell reports a process ended by this signal.
                    std::process::exit(128 + signal);
                },
            );
        })
        .map(drop)
        .map_err(context("cannot start the signal thread"))
}

/// The words for a command that needs the engine while there is none:
/// the folder at the root's path is not known to be the root.
fn no_engine() -> CliError {
    CliError::new(
        "nothing is synced now: the synced folder is missing or is not the folder that was \
         set up (see hearth-sync status)",
    )
}

impl<S: Store> Host<S> {
    /// A host from its parts: starts the engine where the folder is known
    /// to be the root (`start_engine`), and the watcher.
    pub(crate) fn new(parts: Parts<S>) -> CliResult<Host<S>> {
        let received = Received::load(parts.home.dir());
        let mut host = Host {
            home: parts.home,
            settings: parts.settings,
            engine: None,
            open_store: parts.open_store,
            disk: parts.disk,
            remote: parts.remote,
            clock: parts.clock,
            random: parts.random,
            inbox: parts.inbox,
            start_watcher: parts.start_watcher,
            watcher: None,
            watcher_retry_at: None,
            backlog: VecDeque::new(),
            stopped: None,
            logged_stop: None,
            idle: false,
            news_since_step: false,
            last_wait: WaitSeen::None,
            engine_transfers: hearth_sync_core::config::RECOMMENDED_PARALLEL_TRANSFERS,
            fresh_started_at: None,
            activity: Activity::default(),
            received,
            trace: None,
        };
        host.apply_limits();
        host.start_engine(false)
            .map_err(|e| CliError::new(host.fault_words(e)))?;
        host.restart_watcher();
        Ok(host)
    }

    /// The loop. Ends when the client is told to stop.
    pub(crate) fn run(&mut self) -> CliResult<()> {
        while !self.turn()? {}
        Ok(())
    }

    /// One turn of the loop: all news, then one step and what follows
    /// from its outcome. True when the client is to stop.
    pub(crate) fn turn(&mut self) -> CliResult<bool> {
        // Everything that arrived, before the next step.
        while let Some(news) = self.next_news() {
            if self.take(news)? {
                return Ok(true);
            }
        }
        if self.watcher.is_none()
            && self
                .watcher_retry_at
                .is_some_and(|t| self.inbox.monotonic() >= t)
        {
            self.restart_watcher();
        }
        if self.settings.paused {
            // Not stepped at all; only news is waited for.
            return Ok(self.sleep(None) == Slept::Closed);
        }
        if self.engine.is_none() {
            // Waiting for the root: looked for again every minute.
            match self.sleep(Some(STOPPED_RETRY)) {
                Slept::Closed => return Ok(true),
                Slept::News => {}
                Slept::TimedOut => self.restart_engine()?,
            }
            return Ok(false);
        }
        let outcome = match self.step() {
            Ok(outcome) => outcome,
            Err(EngineError::Store(e)) => {
                self.fresh_start(&e)?;
                return Ok(false);
            }
            Err(e) => return Err(CliError::new(e.to_string())),
        };
        self.idle = matches!(outcome, StepOutcome::Idle { .. });
        match outcome {
            StepOutcome::Worked => {
                self.stopped = None;
                self.logged_stop = None;
                self.look_at_activity()?;
                // What the last wait said is no longer the latest word.
                self.last_wait = WaitSeen::None;
                if !self.settings.exclude_pending.is_empty() {
                    match self.apply_pending_excludes() {
                        Ok(()) => {}
                        Err(Fault::Store(e)) => self.fresh_start(&e)?,
                        Err(Fault::Refused(e) | Fault::Fatal(e)) => return Err(e),
                    }
                }
            }
            StepOutcome::Idle { wake_at } => {
                self.stopped = None;
                self.logged_stop = None;
                if let Err(e) = self.idle_turn(wake_at) {
                    match e {
                        EngineError::Store(e) => self.fresh_start(&e)?,
                        EngineError::Config(_) => return Err(CliError::new(e.to_string())),
                    }
                }
            }
            StepOutcome::Paused(reason) => {
                if self.logged_stop.as_ref() != Some(&reason) {
                    log(&format!(
                        "stopped: {}",
                        words_at(&self.settings.root, &reason)
                    ));
                    self.logged_stop = Some(reason.clone());
                }
                self.stopped = Some(reason.clone());
                // A missing root, and a root on another volume, are looked
                // at again by the host: a new engine with a new probe
                // (docs/core-design.md, "The volume probe"). A full disk is
                // no stop at all: the engine lists the downloads that do
                // not fit (`NoSpace`) and goes on with everything else
                // (I10).
                if self.sleep(Some(STOPPED_RETRY)) == Slept::TimedOut && needs_new_engine(&reason) {
                    self.restart_engine()?;
                }
            }
        }
        Ok(false)
    }

    /// The engine.
    fn engine(&self) -> CliResult<&Engine<S>> {
        self.engine.as_ref().ok_or_else(no_engine)
    }

    /// The engine, to change it.
    fn engine_mut(&mut self) -> CliResult<&mut Engine<S>> {
        self.engine.as_mut().ok_or_else(no_engine)
    }

    /// Hands the engine an event and remembers that it has not been
    /// stepped since.
    fn notify(&mut self, event: Event) {
        if let Some(engine) = self.engine.as_mut() {
            engine.notify(event);
        }
        self.news_since_step = true;
    }

    /// The next news not yet acted on, if any is there now.
    fn next_news(&mut self) -> Option<News> {
        self.backlog.pop_front().or_else(|| self.inbox.take())
    }

    /// Sleeps until news arrives or the time is over (none: until news),
    /// and never past the moment a missing watcher is to be tried again
    /// (that, too, ends as `TimedOut`: the loop's next turn tries it).
    /// News is kept for the loop's next turn.
    fn sleep(&mut self, at_most: Option<Duration>) -> Slept {
        if !self.backlog.is_empty() {
            return Slept::News;
        }
        let retry = self
            .watcher_retry_at
            .filter(|_| self.watcher.is_none())
            .map(|t| t.saturating_sub(self.inbox.monotonic()));
        let at_most = match (at_most, retry) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match self.inbox.wait(at_most) {
            Waited::News(news) => {
                self.backlog.push_back(news);
                Slept::News
            }
            Waited::TimedOut => Slept::TimedOut,
            Waited::Closed => Slept::Closed,
        }
    }

    /// Starts a new watcher in place of the one there was, and has the
    /// engine scan everything: the host was not watching for a while.
    fn restart_watcher(&mut self) {
        // The old one first: its thread has ended or is told to here.
        self.watcher = None;
        match (self.start_watcher)() {
            Ok(watcher) => {
                if self.watcher_retry_at.take().is_some() {
                    log("the synced folder is watched again");
                }
                self.watcher = Some(watcher);
            }
            Err(e) => {
                if self.watcher_retry_at.is_none() {
                    log(&format!(
                        "the synced folder cannot be watched ({e}); until it can, changes in \
                         it are found by the periodic scan only. Tried again every minute"
                    ));
                }
                self.watcher_retry_at = Some(self.inbox.monotonic() + STOPPED_RETRY);
            }
        }
        self.notify(Event::WatcherOverflow);
    }

    /// Starts an engine for the folder at the root's path, if that folder
    /// is known to be the root, with the facts of a probe of its volume
    /// made now (docs/core-design.md, "The volume probe": every engine is
    /// made with the facts of its start). Known to be the root: the marker
    /// there is the database's; or the database has none yet (the first
    /// start, in the folder `connect` was given); or the person said so
    /// (`deliberate`: `confirm-root`). Otherwise nothing is written into
    /// the folder, there is no engine, and `turn` looks again every
    /// minute. True when an engine runs.
    ///
    /// Where the folder at the root's path may have changed since the disk
    /// last looked (a restart after a stop, the person's confirmation), the
    /// caller tells the disk to look anew first (`HostDisk::look_again`);
    /// the engine's start-up guard then compares marker, volume and facts
    /// with its database.
    fn start_engine(&mut self, deliberate: bool) -> Result<bool, Fault> {
        self.engine = None;
        let store = (self.open_store)().map_err(Fault::Fatal)?;
        let ours = deliberate
            || match store.meta(MetaKey::RootMarker)? {
                // The first start: the folder `connect` was given, if a
                // folder stands at its path.
                None => self.disk.read_marker().is_ok(),
                Some(marker) => self.disk.read_marker().ok().flatten() == Some(marker),
            };
        if !ours {
            self.stopped = Some(PauseReason::RootUnavailable);
            if self.logged_stop != self.stopped {
                log(&format!(
                    "stopped: {}",
                    words_at(&self.settings.root, &PauseReason::RootUnavailable)
                ));
                self.logged_stop.clone_from(&self.stopped);
            }
            return Ok(false);
        }
        let root = self.settings.root.clone();
        let facts = self.disk.probe().map_err(|e| {
            Fault::Fatal(CliError::new(format!(
                "{} cannot be a synced folder: {e}",
                root.display()
            )))
        })?;
        let volume = volume_of(&root, facts).map_err(Fault::Fatal)?;
        let mut config = Config::recommended(&self.settings.device_name, volume);
        // The one setting of the parallel transfers, when the person set
        // it (`transfers`).
        if let Some(n) = self.settings.transfers {
            if !TRANSFERS_AT_ONCE.contains(&n) {
                return Err(Fault::Fatal(CliError::new(format!(
                    "{} (the settings file; `hearth-sync transfers N` sets it)",
                    transfers_out_of_range(n)
                ))));
            }
            config.parallel_transfers = n;
        }
        self.engine_transfers = config.parallel_transfers;
        self.engine = Some(Engine::new(store, config)?);
        self.stopped = None;
        self.idle = false;
        self.last_wait = WaitSeen::None;
        // A new engine starts as every engine does: it checks the root,
        // recovers its journal and scans everything.
        self.news_since_step = true;
        // Whatever the watcher says or does not say, and whether one runs
        // at all: it can be late, or miss a folder unknown to itself, so
        // no delete goes to Hearth on its silence.
        self.notify(Event::OnlyAFullScanConfirms);
        Ok(true)
    }

    /// Starts a new engine in place of a stopped one or of none (the
    /// root's disk back, a folder moved back to its volume), and a new
    /// watcher: the host was not watching the folder that is there now.
    fn restart_engine(&mut self) -> CliResult<()> {
        self.disk.look_again();
        match self.start_engine(false) {
            Ok(true) => {
                log("the synced folder is there again; starting");
                self.restart_watcher();
                Ok(())
            }
            Ok(false) => Ok(()),
            Err(Fault::Store(e)) => self.fresh_start(&e),
            Err(e) => Err(CliError::new(self.fault_words(e))),
        }
    }

    /// Hands the settings' bandwidth limits to the HTTP client, in bytes a
    /// second: at the start and whenever the person sets them.
    fn apply_limits(&mut self) {
        let bytes = |kib: Option<u64>| kib.map(|k| k.saturating_mul(1024));
        self.remote.set_limits(
            bytes(self.settings.upload_kib),
            bytes(self.settings.download_kib),
        );
    }

    /// The words of a fault, for an error that ends `run`.
    fn fault_words(&self, fault: Fault) -> String {
        match fault {
            Fault::Refused(e) | Fault::Fatal(e) => e.to_string(),
            Fault::Store(e) => format!(
                "the state database in {} failed: {e}",
                self.home.dir().display()
            ),
        }
    }

    /// After a failure of the state database: the engine is dropped, the
    /// store opened again and a new engine built, as after a crash (the
    /// last committed state stands). A second failure soon after the
    /// first ends `run` with words for the person.
    fn fresh_start(&mut self, why: &StoreError) -> CliResult<()> {
        let now = self.inbox.monotonic();
        let again = self
            .fresh_started_at
            .is_some_and(|t| now.saturating_sub(t) < FRESH_START_APART);
        let home_dir = self.home.dir().display().to_string();
        let failing = |more: &str| {
            CliError::new(format!(
                "the state database in {home_dir} keeps failing ({more}). Syncing has stopped; nothing \
                 in the synced folder or on Hearth was changed by this. Check the disk that \
                 holds it (space, rights, errors). The database is only a cache: if it is \
                 damaged, `hearth-sync disconnect --forget` and connecting again builds a new \
                 one, comparing everything by content."
            ))
        };
        if again {
            return Err(failing(&why.to_string()));
        }
        log(&format!(
            "the state database failed ({why}); starting afresh from its last committed state"
        ));
        self.fresh_started_at = Some(now);
        self.logged_stop = None;
        // The failed engine and its store end before the store is opened
        // again (`start_engine` drops it first). The new engine starts as
        // every engine does: it checks the root, recovers its journal and
        // scans everything; what the old one had been told and not yet
        // read is covered by that scan.
        match self.start_engine(false) {
            Ok(_) => Ok(()),
            Err(Fault::Store(e)) => Err(failing(&e.to_string())),
            Err(e) => Err(failing(&self.fault_words(e))),
        }
    }

    /// Acts on one piece of news. True when the client is to stop.
    fn take(&mut self, news: News) -> CliResult<bool> {
        match news {
            News::Stop => return Ok(true),
            News::Watch(WatchEvent::Folder(path)) => self.notify(Event::FolderChanged(path)),
            News::Watch(WatchEvent::Overflow) => self.notify(Event::WatcherOverflow),
            News::Watch(WatchEvent::Limit) => {
                log("the system's limit of watched folders is reached \
                 (fs.inotify.max_user_watches); changes in the folders beyond it are found \
                 by the periodic scan only");
            }
            News::Watch(WatchEvent::Unwatched(path)) => {
                log(&format!(
                    "{} cannot be watched; changes in it and below it are found by the \
                     periodic scan only",
                    path.display()
                ));
            }
            News::Watch(WatchEvent::Stopped) => {
                log(
                    "the watcher stopped (the synced folder went away, or the system failed \
                     it); starting a new one",
                );
                self.restart_watcher();
            }
            News::Asked((request, reply)) => {
                let stop = request == Request::Stop;
                let (answer, then) = match self.answer(&request) {
                    Ok(answer) => (answer, Ok(())),
                    Err(Fault::Refused(e)) => (
                        Reply::Refused {
                            text: e.to_string(),
                        },
                        Ok(()),
                    ),
                    Err(Fault::Store(e)) => (
                        Reply::Refused {
                            text: format!(
                                "the state database failed ({e}); the client starts afresh \
                                 from its last committed state. Ask again"
                            ),
                        },
                        self.fresh_start(&e),
                    ),
                    Err(Fault::Fatal(e)) => (
                        Reply::Refused {
                            text: e.to_string(),
                        },
                        Err(e),
                    ),
                };
                // The asker may have gone away; that changes nothing.
                let _ = reply.send(answer);
                then?;
                return Ok(stop);
            }
        }
        Ok(false)
    }

    /// One step of the engine.
    fn step(&mut self) -> Result<StepOutcome, EngineError> {
        let Some(engine) = self.engine.as_mut() else {
            return Ok(StepOutcome::Idle { wake_at: None });
        };
        // What was handed over so far is what this step works from; news
        // that arrives while it runs is taken up by the next turn.
        self.news_since_step = false;
        let mut env = Env {
            fs: &mut *self.disk,
            remote: &mut *self.remote,
            clock: &*self.clock,
            random: &mut *self.random,
            scheduler: &mut FirstReady,
        };
        let (began, planned) = (Instant::now(), engine.nodes_planned());
        let outcome = engine.step(&mut env);
        if let Some(t) = &self.trace
            && began.elapsed() >= SLOW_STEP
        {
            t.line(
                "engine",
                &format!(
                    "step {} ms, {} nodes planned, {:?} operations waiting",
                    began.elapsed().as_millis(),
                    engine.nodes_planned() - planned,
                    engine.store().op_count().ok()
                ),
            );
        }
        outcome
    }

    /// How long until a moment of the engine's clock.
    fn until(&self, at_ns: i64) -> Duration {
        let ns = at_ns.saturating_sub(self.clock.now_ns()).max(0);
        Duration::from_nanos(ns.unsigned_abs())
    }

    /// Nothing to do: wait for Hearth, a timer or news, whichever is
    /// first (docs/core-design.md, "What a host must do"), and never for
    /// less than the floor unless news arrives.
    fn idle_turn(&mut self, wake_at: Option<i64>) -> Result<(), EngineError> {
        let started = self.inbox.monotonic();
        let timer = wake_at.map(|t| self.until(t));
        // A timer within the floor: sleep the floor rather than open a
        // wait that would be ended at once.
        if timer.is_some_and(|d| d < IDLE_FLOOR) {
            self.sleep(Some(IDLE_FLOOR));
            return Ok(());
        }
        let Some(engine) = self.engine.as_mut() else {
            return Ok(());
        };
        let wait_s = engine.config().wait_s;
        let wait_s = timer.map_or(wait_s, |d| {
            wait_s.min(u32::try_from(d.as_secs()).unwrap_or(u32::MAX))
        });
        let mut env = Env {
            fs: &mut *self.disk,
            remote: &mut *self.remote,
            clock: &*self.clock,
            random: &mut *self.random,
            scheduler: &mut FirstReady,
        };
        let outcome = engine.wait_remote(&mut env, wait_s.max(1))?;
        self.last_wait = match outcome {
            WaitOutcome::Answered { .. } => WaitSeen::Answered,
            WaitOutcome::NotAsked => WaitSeen::NotAsked,
            WaitOutcome::BackingOff { .. } | WaitOutcome::Unreachable { .. } => WaitSeen::Failing,
            // The stop itself is shown; the next step answers it.
            WaitOutcome::Paused(_) => WaitSeen::None,
        };
        // The timer is nearer by the time the wait took.
        let timer = wake_at.map(|t| self.until(t));
        let floor_left = IDLE_FLOOR.saturating_sub(self.inbox.monotonic().saturating_sub(started));
        let sleep = idle_sleep(&outcome, timer, |t| self.until(t), floor_left);
        // No time at all to wait for: only news can change anything.
        self.sleep(Some(sleep.unwrap_or(STOPPED_RETRY)));
        Ok(())
    }

    // ----- commands -----

    /// The reply to `transfers`: the number set (1 to 16, saved before it
    /// acts) and the number in force.
    fn answer_transfers(&mut self, at_once: Option<usize>) -> Result<Reply, Fault> {
        if let Some(n) = at_once.filter(|n| !TRANSFERS_AT_ONCE.contains(n)) {
            return Ok(Reply::Refused {
                text: transfers_out_of_range(n),
            });
        }
        if let Some(n) = at_once {
            self.save_settings(|s| s.transfers = Some(n))?;
            log(&format!("transfers at once set: {n}"));
        }
        let set = self
            .settings
            .transfers
            .unwrap_or(hearth_sync_core::config::RECOMMENDED_PARALLEL_TRANSFERS);
        // An engine keeps the number it started with.
        let text = if self.engine.is_some() && self.engine_transfers != set {
            format!(
                "transfers at once: {} now, {set} from the next start",
                self.engine_transfers
            )
        } else {
            format!("transfers at once: {set}")
        };
        Ok(Reply::Done { text })
    }

    /// The reply to one request.
    fn answer(&mut self, request: &Request) -> Result<Reply, Fault> {
        let done = |text: &str| Ok(Reply::Done { text: text.into() });
        match request {
            Request::Status => Ok(Reply::Status(Box::new(self.report()?))),
            Request::Folders => Ok(Reply::Folders {
                folders: self.folders()?,
            }),
            Request::Pause => {
                self.save_settings(|s| s.paused = true)?;
                log("paused");
                done("paused")
            }
            Request::Limits { upload, download } => {
                let set = |limit: &mut Option<u64>, change: LimitChange| match change {
                    LimitChange::Keep => {}
                    LimitChange::Off => *limit = None,
                    LimitChange::To(kib) => *limit = Some(kib),
                };
                self.save_settings(|s| {
                    set(&mut s.upload_kib, *upload);
                    set(&mut s.download_kib, *download);
                })?;
                self.apply_limits();
                let shown = |l: Option<u64>| {
                    l.map_or_else(|| "no limit".to_owned(), |k| format!("{k} KiB/s"))
                };
                let text = format!(
                    "upload: {}; download: {}",
                    shown(self.settings.upload_kib),
                    shown(self.settings.download_kib)
                );
                if *upload != LimitChange::Keep || *download != LimitChange::Keep {
                    log(&format!("limits set: {text}"));
                }
                done(&text)
            }
            Request::Transfers { at_once } => self.answer_transfers(*at_once),
            Request::Resume => {
                self.save_settings(|s| s.paused = false)?;
                // Also "try again" after a stop whose cause was fixed: a
                // new engine where the root or its volume was the cause.
                if self.engine.is_none() || self.stopped.as_ref().is_some_and(needs_new_engine) {
                    self.restart_engine().map_err(Fault::Fatal)?;
                } else {
                    self.engine_mut()?.resume();
                }
                self.news_since_step = true;
                log("resumed");
                done("syncing")
            }
            Request::Exclude { path } => self.exclude(path),
            Request::Include { path } => self.include(path),
            Request::ApproveMassChange { token } => match self.question_answered(*token)? {
                Some(asked) => {
                    self.engine_mut()?.approve_mass_change(asked);
                    self.news_since_step = true;
                    log("the waiting changes were approved");
                    done("going on")
                }
                None => done("nothing is waiting for approval"),
            },
            Request::KeepMassChange { token } => match self.question_answered(*token)? {
                Some(asked) => {
                    self.engine_mut()?.keep_mass_change(asked)?;
                    self.news_since_step = true;
                    log("the files of the waiting removal are kept");
                    done("the files are kept: they are put back where they were removed")
                }
                None => done("nothing is waiting for approval"),
            },
            Request::ConfirmInstance => {
                self.engine_mut()?.confirm_new_instance()?;
                self.news_since_step = true;
                log("the new Hearth instance was confirmed");
                done("everything is compared again by content; nothing is deleted")
            }
            Request::ConfirmRoot => self.confirm_root(),
            Request::Stop => done("stopping"),
        }
    }

    /// The question about a large removal that an answer with `token` is
    /// for: none when nothing waits. An answer to another question than the
    /// one that waits, or that does not say which, is refused: the person
    /// has not seen what it would let go.
    fn question_answered(&self, token: Option<u64>) -> Result<Option<u64>, Fault> {
        let waits = self.summary()?.mass_change.map(|m| m.token);
        if waits.is_some() && waits != token {
            return Err(Fault::Refused(CliError::new(if token.is_some() {
                "another removal waits now: look at it, then answer again"
            } else {
                "the answer does not say which removal it is for"
            })));
        }
        Ok(waits)
    }

    /// The person's word that the folder now at the root's path is the
    /// one to sync (`confirm-root`). The engine is the judge of whether
    /// there is anything to confirm and of whether it was done: it acts
    /// only when it stopped because the root is not the one set up, or
    /// is on another volume, and then writes a new marker into the folder
    /// there and keeps this start's facts. Where there is no engine (the
    /// folder was not known to be the root), one is started on the
    /// person's word, with a probe of that folder, and stepped to its
    /// start-up guard first.
    fn confirm_root(&mut self) -> Result<Reply, Fault> {
        let done = |text: &str| Ok(Reply::Done { text: text.into() });
        if self.engine.is_none() {
            self.disk.look_again();
        }
        if self.engine.is_none() && !self.start_engine(true)? {
            return Err(Fault::Refused(no_engine()));
        }
        // A new engine pauses at its guard within its first steps; a few
        // are taken until it has said whether the folder is the root.
        for _ in 0..CONFIRM_STEPS {
            if !matches!(self.summary()?.phase, Phase::Starting) {
                break;
            }
            if let StepOutcome::Paused(reason) = self.step()? {
                self.stopped = Some(reason);
                break;
            }
        }
        if !stopped_for_root(&self.summary()?) {
            return done(
                "the client has not stopped over the synced folder; there is nothing to confirm",
            );
        }
        let Some(engine) = self.engine.as_mut() else {
            return Err(Fault::Refused(no_engine()));
        };
        let mut env = Env {
            fs: &mut *self.disk,
            remote: &mut *self.remote,
            clock: &*self.clock,
            random: &mut *self.random,
            scheduler: &mut FirstReady,
        };
        engine.confirm_replaced_root(&mut env)?;
        if stopped_for_root(&self.summary()?) {
            return Err(Fault::Refused(CliError::new(
                "the folder could not be confirmed: nothing is at the synced folder's place, or \
                 it cannot be written",
            )));
        }
        // The person's word made the folder there the root.
        self.stopped = None;
        self.news_since_step = true;
        self.restart_watcher();
        log("the folder at the root was confirmed as the one to sync");
        done("the folder is synced as a new one: compared by content, nothing deleted")
    }

    /// Changes the settings: the changed copy is saved first, and only a
    /// save that worked changes what the loop acts on.
    fn save_settings(&mut self, change: impl FnOnce(&mut Settings)) -> CliResult<()> {
        let mut changed = self.settings.clone();
        change(&mut changed);
        if changed != self.settings {
            self.home.save(&changed)?;
            self.settings = changed;
        }
        Ok(())
    }

    /// The engine's observation, every node's pictures included (the
    /// folders to choose from).
    fn observe(&self) -> Result<Observation, Fault> {
        Ok(self.engine()?.observe()?)
    }

    /// The engine's observation without the nodes (`Engine::summary`):
    /// what the status and the other frequent questions need, at a cost
    /// that does not grow with the number of files.
    fn summary(&self) -> Result<Observation, Fault> {
        Ok(self.engine()?.summary()?)
    }

    /// What the client is doing, from one observation and the host's own
    /// knowledge (see the module's invariant on "up to date").
    fn state(&self, o: &Observation) -> (State, Option<(String, StopKind)>) {
        if self.settings.paused {
            return (State::PausedByYou, None);
        }
        match &o.phase {
            Phase::Paused(reason) => (
                State::Stopped,
                Some((words_at(&self.settings.root, reason), stop_kind(reason))),
            ),
            Phase::Starting if self.remote.failing() => (State::Offline, None),
            Phase::Starting => (State::Starting, None),
            Phase::Running if self.last_wait == WaitSeen::Failing => (State::Offline, None),
            Phase::Running => {
                let settled = o.mounts.iter().all(|m| m.settled || !m.selected);
                let quiet = !self.news_since_step
                    && self.idle
                    && o.ops.is_empty()
                    && settled
                    && self.last_wait == WaitSeen::Answered
                    && self.watcher.is_some();
                (
                    if quiet {
                        State::UpToDate
                    } else {
                        State::Syncing
                    },
                    None,
                )
            }
        }
    }

    /// The status report.
    fn report(&self) -> Result<StatusReport, Fault> {
        if self.engine.is_none() {
            return Ok(self.report_without_engine());
        }
        let o = self.summary()?;
        let (state, stopped) = self.state(&o);
        let (stopped, stop_kind) = stopped.unzip();
        let transfers = self.transfers(&o)?;
        let (files, folders) = self.engine()?.synced_counts()?;
        let engine = self.engine()?;
        let mut conflicts = Vec::new();
        let mut originals = Vec::new();
        let records = engine.conflict_copies()?;
        // A copy settled by a new name can be set aside again, and has a
        // record of each time, oldest first: the newest alone says what it
        // is a copy of now.
        let newest: BTreeMap<NodeId, ConflictId> = records.iter().map(|c| (c.copy, c.id)).collect();
        for c in records.iter().filter(|c| newest[&c.copy] == c.id) {
            let store = engine.store();
            // The record stays after the person has settled it.
            let Some(copy) = crate::received::copy_path(store, c.copy).map_err(Fault::Store)?
            else {
                continue;
            };
            if conflicts.contains(&copy) {
                continue;
            }
            if let Some(original) = original_path(store, c).map_err(Fault::Store)? {
                originals.push(OriginalLine {
                    copy: copy.clone(),
                    original,
                });
            }
            conflicts.push(copy);
        }
        // Beside the copies made here, those other devices made.
        for path in self.received.listed(engine.store()).map_err(Fault::Store)? {
            if !conflicts.contains(&path) {
                conflicts.push(path);
            }
        }
        Ok(StatusReport {
            state,
            stopped,
            stop_kind,
            watching: self.watcher.is_some(),
            server: self.settings.server.clone(),
            root: self.settings.root.display().to_string(),
            device: self.settings.device_name.clone(),
            user: self.settings.username.clone(),
            files,
            // The mounts' own roots are not folders the person made.
            folders: folders.saturating_sub(o.mounts.len() as u64),
            in_flight: o.ops.len() as u64,
            mounts: o
                .mounts
                .iter()
                .map(|m| MountLine {
                    id: m.id.to_string(),
                    path: m.local_path.join("/"),
                    selected: m.selected,
                    settled: m.settled,
                })
                .collect(),
            problems: o
                .problems
                .iter()
                .map(|p| ProblemLine {
                    path: p.path.clone(),
                    kind: format!("{:?}", p.kind),
                    reason: p.reason.clone(),
                })
                .collect(),
            conflicts,
            originals,
            recovered: o.recovered.len() as u64,
            ignored: o.ignored,
            mass_change: o
                .mass_change
                .iter()
                .flat_map(|m| &m.items)
                .map(|i| MassChangeLine {
                    mount: i.mount.to_string(),
                    side: match i.side {
                        Side::Local => "this device".into(),
                        Side::Remote => "Hearth".into(),
                    },
                    count: i.count,
                    examples: i.examples.clone(),
                })
                .collect(),
            mass_change_token: o.mass_change.as_ref().map(|m| m.token),
            mass_removed_before: o.mass_change.as_ref().map_or(0, |m| m.removed_before),
            exclude_pending: self.settings.exclude_pending.clone(),
            activity: self.activity.lines(),
            transfers,
            upload_kib: self.settings.upload_kib,
            download_kib: self.settings.download_kib,
        })
    }

    /// Reads the journal after a step that worked, for the recent
    /// activity (`crate::activity`). A database that fails here is the
    /// fresh start's case, as for a step.
    fn look_at_activity(&mut self) -> CliResult<()> {
        let now_s = self.clock.now_ns().div_euclid(1_000_000_000);
        let Some(engine) = self.engine.as_ref() else {
            return Ok(());
        };
        let store = engine.store();
        let looked = self.activity.look(store, now_s).and_then(|placed| {
            let mut changed = false;
            if self.received.needs_scan() {
                self.received.scan(store)?;
                changed = true;
            }
            for node in placed {
                changed |= self.received.note(store, node)?;
            }
            Ok(self.received.prune(store)? || changed)
        });
        match looked {
            Ok(true) => {
                if let Err(e) = self.received.save() {
                    log(&format!(
                        "the list of received conflict copies was not saved: {e}"
                    ));
                }
                Ok(())
            }
            Ok(false) => Ok(()),
            Err(e) => self.fresh_start(&e),
        }
    }

    /// The files whose content is under way, from the operations in
    /// flight of one observation and the progress each recorded: a
    /// download's bytes written in order, an upload's chunks sent. An
    /// operation that has not started its transfer is not listed.
    fn transfers(&self, o: &Observation) -> Result<Vec<TransferLine>, Fault> {
        let store = self.engine()?.store();
        let mut paths = Paths::new(store);
        let mut lines = Vec::new();
        for op in &o.ops {
            if lines.len() == TRANSFERS_SHOWN {
                break;
            }
            let direction = match op.kind {
                OpKind::Download => Direction::Down,
                OpKind::Upload | OpKind::UploadNew => Direction::Up,
                _ => continue,
            };
            let Some(t) = store.transfer(op.id).map_err(Fault::Store)? else {
                continue;
            };
            let done = match direction {
                Direction::Down => t.done,
                // Hearth's status is trusted over the count after a
                // restart; the count is what this client knows it sent.
                Direction::Up => t.done.saturating_mul(t.chunk_size),
            };
            let Some(path) = paths.of(op.node).map_err(Fault::Store)? else {
                continue;
            };
            lines.push(TransferLine {
                path,
                direction,
                done: done.min(t.total),
                size: t.total,
            });
        }
        Ok(lines)
    }

    /// The status while there is no engine: the folder at the root's path
    /// is not known to be the root. Nothing is known of the trees then,
    /// and nothing is claimed.
    fn report_without_engine(&self) -> StatusReport {
        let (state, stopped, stop_kind) = if self.settings.paused {
            (State::PausedByYou, None, None)
        } else {
            (
                State::Stopped,
                Some(words_at(
                    &self.settings.root,
                    &PauseReason::RootUnavailable,
                )),
                Some(StopKind::RootUnavailable),
            )
        };
        StatusReport {
            state,
            stopped,
            stop_kind,
            watching: self.watcher.is_some(),
            server: self.settings.server.clone(),
            root: self.settings.root.display().to_string(),
            device: self.settings.device_name.clone(),
            user: self.settings.username.clone(),
            files: 0,
            folders: 0,
            in_flight: 0,
            mounts: Vec::new(),
            problems: Vec::new(),
            conflicts: Vec::new(),
            originals: Vec::new(),
            recovered: 0,
            ignored: 0,
            mass_change: Vec::new(),
            mass_change_token: None,
            mass_removed_before: 0,
            exclude_pending: self.settings.exclude_pending.clone(),
            activity: self.activity.lines(),
            transfers: Vec::new(),
            upload_kib: self.settings.upload_kib,
            download_kib: self.settings.download_kib,
        }
    }

    /// The folders that can be chosen: the top folders of every mount,
    /// the mounts themselves, and whatever is not synced at any depth,
    /// on Hearth or only on this device.
    fn folders(&self) -> Result<Vec<FolderLine>, Fault> {
        let o = self.observe()?;
        let unselected: BTreeSet<NodeId> =
            self.engine()?.store().unselected()?.into_iter().collect();
        let mut lines = Vec::new();
        for m in o.mounts.iter().filter(|m| !m.local_path.is_empty()) {
            lines.push(FolderLine {
                path: m.local_path.join("/"),
                state: if m.selected { "synced" } else { "not synced" }.into(),
            });
        }
        let mount_roots: BTreeSet<NodeId> = o.mounts.iter().map(|m| m.root_node).collect();
        for n in &o.nodes {
            if mount_roots.contains(&n.node) {
                continue;
            }
            let chosen_out = unselected.contains(&n.node);
            let on_hearth = n
                .remote
                .as_ref()
                .filter(|r| r.kind == Kind::Folder)
                .and(n.remote_path.as_ref());
            let path = match on_hearth {
                Some(path) if path.len() == 1 || chosen_out => path.join("/"),
                Some(_) => continue,
                // Only on this device: listed when it was left out.
                None => match (&n.local, &n.local_path) {
                    (Some(l), Some(path)) if l.kind == Kind::Folder && chosen_out => path.display(),
                    _ => continue,
                },
            };
            lines.push(FolderLine {
                path,
                state: if chosen_out { "not synced" } else { "synced" }.into(),
            });
        }
        for p in &self.settings.exclude_pending {
            lines.push(FolderLine {
                path: p.clone(),
                state: "waiting".into(),
            });
        }
        lines.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(lines)
    }

    /// What a path names on Hearth's side of the trees, if it is listed
    /// there.
    ///
    /// Read from the store directly: this runs after every step that
    /// worked while a choice is pending, and must not cost a pass over
    /// every node. It costs one read for each folder Hearth lists beside
    /// the path's own folders (the store has no lookup of Hearth's
    /// children by name); docs/client.md has the figure.
    fn on_hearth(&self, names: &[String]) -> Result<Option<Chosen>, Fault> {
        let store = self.engine()?.store();
        let mounts = store.mounts()?;
        // The mount whose folder is the longest beginning of the path.
        let Some(mount) = mounts
            .iter()
            .filter(|m| names.starts_with(&m.local_path))
            .max_by_key(|m| m.local_path.len())
        else {
            return Ok(None);
        };
        let below = &names[mount.local_path.len()..];
        if below.is_empty() {
            // The home mount itself is the root: not a choice.
            return Ok((!mount.local_path.is_empty()).then(|| Chosen::Mount(mount.id.clone())));
        }
        let mut folder = mount.root_remote.clone();
        let mut node = None;
        for name in below {
            let mut found = None;
            for child in store.remote_children(&folder)? {
                if let Some(r) = store.node(child)?.and_then(|r| r.remote)
                    && r.kind == Kind::Folder
                    && &r.name == name
                {
                    found = Some((child, r.id));
                    break;
                }
            }
            let Some((child, id)) = found else {
                return Ok(None);
            };
            node = Some(child);
            folder = id;
        }
        Ok(node.map(Chosen::Folder))
    }

    /// What a path names on this device's side of the trees: a folder the
    /// engine has seen on disk. One indexed lookup for each name.
    fn on_device(&self, names: &[String]) -> Result<Option<Chosen>, Fault> {
        let store = self.engine()?.store();
        let Some(root) = store
            .meta(MetaKey::RootNode)?
            .and_then(|n| n.parse().ok())
            .map(NodeId)
        else {
            return Ok(None);
        };
        let Some(node) = local_node_at(store, root, names, self.engine()?.config().volume.rules())?
        else {
            return Ok(None);
        };
        let Some(record) = store.node(node)? else {
            return Ok(None);
        };
        let is_folder = record
            .local
            .as_ref()
            .is_some_and(|l| l.kind == Kind::Folder);
        let only_here = record.remote.is_none() && record.synced.is_none();
        Ok(match (is_folder, only_here) {
            (false, _) => None,
            (true, true) => Some(Chosen::OnlyHere(node)),
            (true, false) => Some(Chosen::Folder(node)),
        })
    }

    /// What a folder's path names: on Hearth's listing, else on this
    /// device.
    fn chosen(&self, names: &[String]) -> Result<Option<Chosen>, Fault> {
        match self.on_hearth(names)? {
            Some(found) => Ok(Some(found)),
            None => self.on_device(names),
        }
    }

    /// Tells the engine that a folder is not to be synced. True when the
    /// folder is only on this device (it then stays where it is).
    fn leave_out(&mut self, chosen: &Chosen) -> Result<bool, Fault> {
        let engine = self.engine_mut()?;
        let only_here = match chosen {
            Chosen::Mount(id) => {
                engine.select_mount(id, false)?;
                false
            }
            Chosen::Folder(node) => {
                engine.unselect(*node)?;
                false
            }
            Chosen::OnlyHere(node) => {
                engine.unselect(*node)?;
                true
            }
        };
        self.news_since_step = true;
        Ok(only_here)
    }

    /// Stops syncing a folder.
    fn exclude(&mut self, path: &str) -> Result<Reply, Fault> {
        let names = path_names(path);
        if names.is_empty() {
            return Err(CliError::new("the synced folder itself cannot be left out").into());
        }
        let shown = names.join("/");
        let Some(chosen) = self.chosen(&names)? else {
            self.save_settings(|s| {
                if !s.exclude_pending.contains(&shown) {
                    s.exclude_pending.push(shown.clone());
                }
            })?;
            return Ok(Reply::Done {
                text: format!(
                    "{shown} is neither on Hearth's listing nor on this device (yet); it will \
                     not be synced when it appears"
                ),
            });
        };
        let only_here = self.leave_out(&chosen)?;
        log(&format!("not synced any more: {shown}"));
        Ok(Reply::Done {
            text: if only_here {
                format!(
                    "{shown} is not synced: it stays where it is on this device and is not \
                     sent to Hearth"
                )
            } else {
                format!(
                    "{shown} is no longer synced: what was synced of it leaves this device and \
                     stays on Hearth; nothing is deleted on Hearth"
                )
            },
        })
    }

    /// Syncs a folder again.
    fn include(&mut self, path: &str) -> Result<Reply, Fault> {
        let names = path_names(path);
        let shown = names.join("/");
        let was_pending = self.settings.exclude_pending.contains(&shown);
        self.save_settings(|s| s.exclude_pending.retain(|p| p != &shown))?;
        match self.chosen(&names)? {
            Some(Chosen::Mount(id)) => self.engine_mut()?.select_mount(&id, true)?,
            Some(Chosen::Folder(node) | Chosen::OnlyHere(node)) => {
                self.engine_mut()?.reselect(node)?;
            }
            None if was_pending => {}
            None => {
                return Err(CliError::new(format!(
                    "{shown} is not a folder on Hearth or on this device"
                ))
                .into());
            }
        }
        self.news_since_step = true;
        log(&format!("synced again: {shown}"));
        Ok(Reply::Done {
            text: format!("{shown} is synced"),
        })
    }

    /// Tells the engine of folders chosen as not synced as soon as either
    /// side has them: a folder on Hearth's listing before the plan that
    /// would fetch it, a folder found on this device before the plan
    /// that would send it. The engine plans only after its listings and
    /// scans are complete, and this runs after every step that worked
    /// until then.
    fn apply_pending_excludes(&mut self) -> Result<(), Fault> {
        let mut left = Vec::new();
        for path in self.settings.exclude_pending.clone() {
            match self.chosen(&path_names(&path))? {
                Some(chosen) => {
                    self.leave_out(&chosen)?;
                    log(&format!("not synced: {path}"));
                }
                None => left.push(path),
            }
        }
        self.save_settings(|s| s.exclude_pending = left)?;
        Ok(())
    }
}

// Its held folder is one made unreadable by its mode.
#[cfg(all(test, unix))]
mod scan_measure;
#[cfg(test)]
mod tests;
