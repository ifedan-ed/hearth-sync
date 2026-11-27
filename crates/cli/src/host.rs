//! The host: the loop that owns one engine and steps it against the real
//! disk and the real Hearth (docs/observation.md 1).
//!
//! One thread owns the engine, the store, the file system and the HTTP
//! client, and is the only one that touches them. Three helpers only
//! bring it news through one channel: the watcher (folders that changed),
//! the signal thread (stop) and the control socket (commands). Each puts
//! its news in the channel first and then ends the open wait, so news is
//! never slept through.
//!
//! Invariants:
//!
//! - The engine is stepped by this thread alone, one step at a time, and
//!   a stop or a command is acted on only between two steps: a step is
//!   never cut in the middle by this program (a kill from outside is the
//!   engine's own crash recovery to handle).
//! - The loop decides nothing about sync. It passes on what happened,
//!   steps the engine, and waits where the engine says there is nothing
//!   to do.
//! - While the person has paused it, the engine is not stepped at all.
//! - An idle turn of the loop lasts at least `IDLE_FLOOR` unless news
//!   arrived, so nothing a server or a timer does can make this loop spin.

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hearth_sync_core::Config;
use hearth_sync_core::engine::{Engine, Event, PauseReason, StepOutcome, WaitOutcome};
use hearth_sync_core::env::{Clock, Env, FirstReady, Random};
use hearth_sync_core::ids::{Kind, MountId, NodeId};
use hearth_sync_core::names::{LocalPath, VolumeRules};
use hearth_sync_core::observe::{Observation, Phase, Side};
use hearth_sync_core::store::Store;
use hearth_sync_fs::linux::watch::Timing;
use hearth_sync_fs::linux::{LinuxFs, WatchEvent, Watcher, probe};
use hearth_sync_remote::{FileTokenStore, HttpRemote, Origin, WaitGate, user_agent};
use hearth_sync_store::SqliteStore;

use crate::control::{self, Asked, Reply, Request};
use crate::error::{CliError, CliResult, context};
use crate::home::{Home, Settings, VolumeSettings, check_apart};
use crate::status::{FolderLine, MassChangeLine, MountLine, ProblemLine, State, StatusReport};

/// The shortest an idle turn of the loop lasts when no news arrived.
const IDLE_FLOOR: Duration = Duration::from_secs(1);

/// How often a stop that may end by itself (the root's disk plugged in
/// again, space freed) is tried again.
const STOPPED_RETRY: Duration = Duration::from_secs(60);

/// The program's version, for the `User-Agent` and the device list.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The `User-Agent` of this client (sync-api.md 1.2).
pub(crate) fn agent_name() -> String {
    user_agent(VERSION, "cli")
}

/// News for the loop.
enum News {
    /// The watcher's hint.
    Watch(WatchEvent),
    /// SIGTERM or SIGINT.
    Stop,
    /// A command from the control socket.
    Asked(Asked),
}

/// The system's clock and time zone.
struct SystemClock;

impl Clock for SystemClock {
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

/// The volume's rules as the settings keep them.
pub(crate) fn volume_settings(rules: &VolumeRules) -> VolumeSettings {
    VolumeSettings {
        case_insensitive: rules.case_insensitive,
        windows_names: rules.windows_names,
        max_name_bytes: rules.max_name_bytes,
    }
}

/// Probes the root's volume (docs/sync.md 3.8).
pub(crate) fn probe_root(root: &Path) -> CliResult<VolumeRules> {
    probe(root)
        .map(|p| p.rules)
        .map_err(|e| CliError::new(format!("{} cannot be a synced folder: {e}", root.display())))
}

/// A line of the client's log (standard error, for the terminal or the
/// service manager's journal).
fn log(text: &str) {
    eprintln!(
        "{} {text}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );
}

/// The words for a stop, with what the person can do.
fn stop_words(reason: &PauseReason) -> String {
    match reason {
        PauseReason::RootUnavailable => "the synced folder is missing or is not the folder that \
            was set up (a disk not plugged in, a folder replaced). Nothing was changed. If the \
            folder there now is the one to sync: hearth-sync confirm-root"
            .into(),
        PauseReason::InstanceChanged { was, now } => format!(
            "the server now answers as another Hearth ({now}, was {was}). Nothing was changed. \
             If that is your Hearth: hearth-sync confirm-instance"
        ),
        PauseReason::MassChange(_) => {
            "a large number of files would be removed or overwritten; see below".into()
        }
        PauseReason::SignedOut(m) => format!(
            "this device is no longer connected ({m}). Nothing was changed on disk. Connect \
             again: hearth-sync disconnect, then hearth-sync connect"
        ),
        PauseReason::ClientRefused(m) => format!("Hearth refuses this version: {m}"),
        PauseReason::ApiVersion => {
            "this Hearth speaks no version of the sync API this client speaks; update one of them"
                .into()
        }
        PauseReason::DiskFull => {
            "the disk is too full for the next download; it is tried again every minute".into()
        }
    }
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
    /// A folder inside a mount.
    Folder(NodeId),
}

/// The running client.
struct Host {
    home: Home,
    settings: Settings,
    engine: Engine<SqliteStore>,
    fs: LinuxFs,
    remote: HttpRemote<FileTokenStore>,
    news: Receiver<News>,
    /// News taken from the channel while sleeping, not yet acted on.
    backlog: VecDeque<News>,
    /// The last stop that was logged, so it is said once.
    logged_stop: Option<PauseReason>,
    /// Whether the last step found nothing to do.
    idle: bool,
}

/// Runs the client in the foreground until it is stopped.
pub(crate) fn run(home: &Home) -> CliResult<()> {
    let _lock = home.lock()?;
    let settings = home.load()?;
    check_apart(home.dir(), &settings.root)?;
    let rules = probe_root(&settings.root)?;
    if volume_settings(&rules) != settings.volume {
        return Err(CliError::new(format!(
            "{} is on another kind of volume than when it was set up (it treats names \
             differently). Nothing was changed. If the folder was moved on purpose, disconnect \
             and connect again.",
            settings.root.display()
        )));
    }
    let origin = Origin::parse(&settings.server).map_err(context("the server's address"))?;
    let remote = HttpRemote::new(
        origin,
        &agent_name(),
        FileTokenStore::new(&home.token_path()),
    )
    .map_err(context("the device's token"))?;
    let gate = remote.wait_gate();
    let store = SqliteStore::open(&home.state_path()).map_err(context("the state database"))?;
    let engine = Engine::new(store, Config::recommended(&settings.device_name, rules))
        .map_err(context("the engine's settings"))?;
    let fs = LinuxFs::new(&settings.root).map_err(context("the synced folder"))?;

    let (tx, news) = channel::<News>();
    let _watcher = start_watcher(&settings.root, &tx, &gate)?;
    start_signals(&tx, &gate)?;
    {
        let (tx, gate) = (tx.clone(), gate.clone());
        control::serve(&home.socket_path(), move |asked| {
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
    let mut host = Host {
        home: home.clone(),
        settings,
        engine,
        fs,
        remote,
        news,
        backlog: VecDeque::new(),
        logged_stop: None,
        idle: false,
    };
    let result = host.run();
    let _ = std::fs::remove_file(home.socket_path());
    log("stopped");
    result
}

/// Starts the watcher; its hints go to the loop.
fn start_watcher(root: &Path, tx: &Sender<News>, gate: &WaitGate) -> CliResult<Watcher> {
    let (tx, gate) = (tx.clone(), gate.clone());
    Watcher::start(
        root,
        Timing::PLAN,
        Box::new(move |event| {
            if tx.send(News::Watch(event)).is_ok() {
                gate.interrupt();
            }
        }),
    )
    .map_err(context("cannot watch the synced folder"))
}

/// Turns SIGTERM and SIGINT into a stop between two steps.
fn start_signals(tx: &Sender<News>, gate: &WaitGate) -> CliResult<()> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT])
        .map_err(context("cannot listen for the stop signal"))?;
    let (tx, gate) = (tx.clone(), gate.clone());
    std::thread::Builder::new()
        .name("hearth-sync-signals".into())
        .spawn(move || {
            if signals.forever().next().is_some() && tx.send(News::Stop).is_ok() {
                gate.interrupt();
            }
        })
        .map(drop)
        .map_err(context("cannot start the signal thread"))
}

impl Host {
    /// The loop. Ends when the client is told to stop.
    fn run(&mut self) -> CliResult<()> {
        loop {
            // Everything that arrived, before the next step.
            while let Some(news) = self.next_news() {
                if self.take(news) {
                    return Ok(());
                }
            }
            if self.settings.paused {
                // Not stepped at all; only news is waited for.
                match self.news.recv() {
                    Ok(news) => self.backlog.push_back(news),
                    Err(_) => return Ok(()),
                }
                continue;
            }
            let outcome = self.step()?;
            self.idle = matches!(outcome, StepOutcome::Idle { .. });
            match outcome {
                StepOutcome::Worked => {
                    self.logged_stop = None;
                    if !self.settings.exclude_pending.is_empty() {
                        self.apply_pending_excludes()?;
                    }
                }
                StepOutcome::Idle { wake_at } => {
                    self.logged_stop = None;
                    self.idle_turn(wake_at)?;
                }
                StepOutcome::Paused(reason) => {
                    if self.logged_stop.as_ref() != Some(&reason) {
                        log(&format!("stopped: {}", stop_words(&reason)));
                        self.logged_stop = Some(reason.clone());
                    }
                    let timed_out = self.wait_for_news(STOPPED_RETRY);
                    if timed_out
                        && matches!(reason, PauseReason::RootUnavailable | PauseReason::DiskFull)
                    {
                        self.engine.resume();
                    }
                }
            }
        }
    }

    /// The next news not yet acted on, if any is there now.
    fn next_news(&mut self) -> Option<News> {
        self.backlog
            .pop_front()
            .or_else(|| self.news.try_recv().ok())
    }

    /// Sleeps until news arrives or the time is over. True if the time
    /// ran out. News is kept for the loop's next turn.
    fn wait_for_news(&mut self, at_most: Duration) -> bool {
        if !self.backlog.is_empty() {
            return false;
        }
        match self.news.recv_timeout(at_most) {
            Ok(news) => {
                self.backlog.push_back(news);
                false
            }
            Err(RecvTimeoutError::Timeout) => true,
            // The senders live as long as the process.
            Err(RecvTimeoutError::Disconnected) => false,
        }
    }

    /// Acts on one piece of news. True when the client is to stop.
    fn take(&mut self, news: News) -> bool {
        match news {
            News::Stop => return true,
            News::Watch(WatchEvent::Folder(path)) => {
                self.engine.notify(Event::FolderChanged(path));
            }
            News::Watch(WatchEvent::Overflow) => self.engine.notify(Event::WatcherOverflow),
            News::Watch(WatchEvent::Limit) => {
                log("the system's limit of watched folders is reached \
                 (fs.inotify.max_user_watches); changes in the folders beyond it are found \
                 by the periodic scan only");
            }
            News::Asked((request, reply)) => {
                let stop = request == Request::Stop;
                let answer = self.answer(&request).unwrap_or_else(|e| Reply::Refused {
                    text: e.to_string(),
                });
                // The asker may have gone away; that changes nothing.
                let _ = reply.send(answer);
                return stop;
            }
        }
        false
    }

    /// One step of the engine.
    fn step(&mut self) -> CliResult<StepOutcome> {
        let mut env = Env {
            fs: &mut self.fs,
            remote: &mut self.remote,
            clock: &SystemClock,
            random: &mut SystemRandom,
            scheduler: &mut FirstReady,
        };
        self.engine
            .step(&mut env)
            .map_err(context("the engine stopped on its state database"))
    }

    /// Nothing to do: wait for Hearth, a timer or news, whichever is
    /// first (docs/core-design.md, "What a host must do").
    fn idle_turn(&mut self, wake_at: Option<i64>) -> CliResult<()> {
        let started = Instant::now();
        let until = |t: i64| {
            let ns = t.saturating_sub(SystemClock.now_ns()).max(0);
            Duration::from_nanos(ns.unsigned_abs())
        };
        let until_timer = wake_at.map(until);
        // A timer within the floor: sleep to it rather than open a wait
        // that would be ended at once.
        if let Some(d) = until_timer
            && d < IDLE_FLOOR
        {
            self.wait_for_news(d);
            return Ok(());
        }
        let wait_s = self.engine.config().wait_s;
        let wait_s = until_timer.map_or(wait_s, |d| {
            wait_s.min(u32::try_from(d.as_secs()).unwrap_or(u32::MAX))
        });
        let mut env = Env {
            fs: &mut self.fs,
            remote: &mut self.remote,
            clock: &SystemClock,
            random: &mut SystemRandom,
            scheduler: &mut FirstReady,
        };
        let outcome = self
            .engine
            .wait_remote(&mut env, wait_s.max(1))
            .map_err(context("the engine stopped on its state database"))?;
        // No request can be made before this time: sleep to it, or to the
        // engine's own timer, or until news.
        let sleep_to = match outcome {
            WaitOutcome::Answered { .. } | WaitOutcome::Paused(_) => None,
            WaitOutcome::NotAsked => Some(until_timer),
            WaitOutcome::BackingOff { until_ns: t }
            | WaitOutcome::Unreachable { retry_at_ns: t } => {
                Some(Some(until_timer.map_or(until(t), |d| d.min(until(t)))))
            }
        };
        match sleep_to {
            Some(Some(d)) => {
                self.wait_for_news(d.max(IDLE_FLOOR.saturating_sub(started.elapsed())));
            }
            // No time at all to wait for: only news can change anything.
            Some(None) => {
                self.wait_for_news(STOPPED_RETRY);
            }
            // The floor: an answer that came at once must not turn this
            // loop into a spin.
            None => {
                let spent = started.elapsed();
                if spent < IDLE_FLOOR {
                    self.wait_for_news(IDLE_FLOOR.saturating_sub(spent));
                }
            }
        }
        Ok(())
    }

    // ----- commands -----

    /// The reply to one request.
    fn answer(&mut self, request: &Request) -> CliResult<Reply> {
        let done = |text: &str| Ok(Reply::Done { text: text.into() });
        match request {
            Request::Status => Ok(Reply::Status(Box::new(self.report()?))),
            Request::Folders => Ok(Reply::Folders {
                folders: self.folders()?,
            }),
            Request::Pause => {
                self.settings.paused = true;
                self.home.save(&self.settings)?;
                log("paused");
                done("paused")
            }
            Request::Resume => {
                self.settings.paused = false;
                self.home.save(&self.settings)?;
                // Also "try again" after a stop whose cause was fixed.
                self.engine.resume();
                log("resumed");
                done("syncing")
            }
            Request::Exclude { path } => self.exclude(path),
            Request::Include { path } => self.include(path),
            Request::ApproveMassChange => {
                let observed = self.observe()?;
                match observed.mass_change {
                    Some(m) => {
                        self.engine.approve_mass_change(m.token);
                        log("the waiting changes were approved");
                        done("going on")
                    }
                    None => done("nothing is waiting for approval"),
                }
            }
            Request::ConfirmInstance => {
                self.engine
                    .confirm_new_instance()
                    .map_err(context("the state database"))?;
                log("the new Hearth instance was confirmed");
                done("everything is compared again by content; nothing is deleted")
            }
            Request::ConfirmRoot => {
                let mut env = Env {
                    fs: &mut self.fs,
                    remote: &mut self.remote,
                    clock: &SystemClock,
                    random: &mut SystemRandom,
                    scheduler: &mut FirstReady,
                };
                self.engine
                    .confirm_replaced_root(&mut env)
                    .map_err(context("the state database"))?;
                log("the folder at the root was confirmed as the one to sync");
                done("the folder is synced as a new one: compared by content, nothing deleted")
            }
            Request::Stop => done("stopping"),
        }
    }

    /// The engine's observation.
    fn observe(&self) -> CliResult<Observation> {
        self.engine.observe().map_err(context("the state database"))
    }

    /// The status report.
    fn report(&self) -> CliResult<StatusReport> {
        let o = self.observe()?;
        let (state, stopped) = if self.settings.paused {
            (State::PausedByYou, None)
        } else {
            match &o.phase {
                Phase::Paused(reason) => (State::Stopped, Some(stop_words(reason))),
                Phase::Starting | Phase::Running if self.remote.unreachable() => {
                    (State::Offline, None)
                }
                Phase::Starting => (State::Starting, None),
                Phase::Running => {
                    let settled = o.mounts.iter().all(|m| m.settled || !m.selected);
                    if self.idle && o.ops.is_empty() && settled {
                        (State::UpToDate, None)
                    } else {
                        (State::Syncing, None)
                    }
                }
            }
        };
        let count = |kind: Kind| {
            o.nodes
                .iter()
                .filter(|n| n.synced.as_ref().is_some_and(|s| s.kind == kind))
                .count() as u64
        };
        let conflicts = self
            .engine
            .conflict_copies()
            .map_err(context("the state database"))?
            .into_iter()
            .map(|c| {
                o.node(c.copy)
                    .and_then(|n| n.local_path.as_ref())
                    .map_or(c.name, LocalPath::display)
            })
            .collect();
        Ok(StatusReport {
            state,
            stopped,
            server: self.settings.server.clone(),
            root: self.settings.root.display().to_string(),
            device: self.settings.device_name.clone(),
            files: count(Kind::File),
            // The mounts' own roots are not folders the person made.
            folders: count(Kind::Folder).saturating_sub(o.mounts.len() as u64),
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
            held: o.held.len() as u64,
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
                    total: i.total,
                    examples: i.examples.clone(),
                })
                .collect(),
            exclude_pending: self.settings.exclude_pending.clone(),
        })
    }

    /// The folders that can be chosen: the top folders of every mount,
    /// the mounts themselves, and whatever is not synced at any depth.
    fn folders(&self) -> CliResult<Vec<FolderLine>> {
        let o = self.observe()?;
        let unselected: BTreeSet<NodeId> = self
            .engine
            .store()
            .unselected()
            .map_err(context("the state database"))?
            .into_iter()
            .collect();
        let mut lines = Vec::new();
        for m in o.mounts.iter().filter(|m| !m.local_path.is_empty()) {
            lines.push(FolderLine {
                path: m.local_path.join("/"),
                state: if m.selected { "synced" } else { "not synced" }.into(),
            });
        }
        let mount_roots: BTreeSet<NodeId> = o.mounts.iter().map(|m| m.root_node).collect();
        for n in &o.nodes {
            let Some(remote) = &n.remote else { continue };
            let Some(path) = &n.remote_path else { continue };
            if remote.kind != Kind::Folder || mount_roots.contains(&n.node) {
                continue;
            }
            let chosen_out = unselected.contains(&n.node);
            if path.len() == 1 || chosen_out {
                lines.push(FolderLine {
                    path: path.join("/"),
                    state: if chosen_out { "not synced" } else { "synced" }.into(),
                });
            }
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

    /// What a path names on Hearth's side of the trees, if it is listed.
    /// Read from the store directly: this runs after every step while a
    /// choice is pending, and must not cost a pass over every node.
    fn chosen(&self, names: &[String]) -> CliResult<Option<Chosen>> {
        let store = self.engine.store();
        let mounts = store.mounts().map_err(context("the state database"))?;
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
            for child in store
                .remote_children(&folder)
                .map_err(context("the state database"))?
            {
                let record = store.node(child).map_err(context("the state database"))?;
                if let Some(r) = record.and_then(|r| r.remote)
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

    /// Stops syncing a folder.
    fn exclude(&mut self, path: &str) -> CliResult<Reply> {
        let names = path_names(path);
        if names.is_empty() {
            return Err(CliError::new("the synced folder itself cannot be left out"));
        }
        let shown = names.join("/");
        match self.chosen(&names)? {
            Some(Chosen::Mount(id)) => {
                self.engine
                    .select_mount(&id, false)
                    .map_err(context("the state database"))?;
            }
            Some(Chosen::Folder(node)) => {
                self.engine
                    .unselect(node)
                    .map_err(context("the state database"))?;
            }
            None => {
                if !self.settings.exclude_pending.contains(&shown) {
                    self.settings.exclude_pending.push(shown.clone());
                    self.home.save(&self.settings)?;
                }
                return Ok(Reply::Done {
                    text: format!(
                        "{shown} is not on Hearth's listing (yet); it will not be synced when it appears"
                    ),
                });
            }
        }
        log(&format!("not synced any more: {shown}"));
        Ok(Reply::Done {
            text: format!(
                "{shown} is no longer synced; what was synced of it on this device is moved to \
                 the holding area, and nothing is deleted on Hearth"
            ),
        })
    }

    /// Syncs a folder again.
    fn include(&mut self, path: &str) -> CliResult<Reply> {
        let names = path_names(path);
        let shown = names.join("/");
        let was_pending = self.settings.exclude_pending.contains(&shown);
        if was_pending {
            self.settings.exclude_pending.retain(|p| p != &shown);
            self.home.save(&self.settings)?;
        }
        match self.chosen(&names)? {
            Some(Chosen::Mount(id)) => {
                self.engine
                    .select_mount(&id, true)
                    .map_err(context("the state database"))?;
            }
            Some(Chosen::Folder(node)) => {
                self.engine
                    .reselect(node)
                    .map_err(context("the state database"))?;
            }
            None if was_pending => {}
            None => {
                return Err(CliError::new(format!("{shown} is not a folder on Hearth")));
            }
        }
        log(&format!("synced again: {shown}"));
        Ok(Reply::Done {
            text: format!("{shown} is synced"),
        })
    }

    /// Tells the engine of folders chosen as not synced as soon as
    /// Hearth's listing has them: before the plan that would fetch them,
    /// since the engine plans only after the listing is complete and this
    /// runs after every step until then.
    fn apply_pending_excludes(&mut self) -> CliResult<()> {
        let mut left = Vec::new();
        for path in self.settings.exclude_pending.clone() {
            match self.chosen(&path_names(&path))? {
                Some(Chosen::Mount(id)) => {
                    self.engine
                        .select_mount(&id, false)
                        .map_err(context("the state database"))?;
                    log(&format!("not synced: {path}"));
                }
                Some(Chosen::Folder(node)) => {
                    self.engine
                        .unselect(node)
                        .map_err(context("the state database"))?;
                    log(&format!("not synced: {path}"));
                }
                None => left.push(path),
            }
        }
        if left != self.settings.exclude_pending {
            self.settings.exclude_pending = left;
            self.home.save(&self.settings)?;
        }
        Ok(())
    }
}
