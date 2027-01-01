//! Tests of the host's loop, driven with the core's test kit: a fake
//! disk, a fake Hearth, a clock that moves only when the loop sleeps, and
//! a scripted source of news. The state database is the real one, in a
//! scratch folder, so the fresh start after a failure opens what a real
//! start would. No thread, no socket, no real time.
//!
//! The first group is finding 13 of the review of 2026-11-27 (the loop
//! had no test at all); the tests named after another finding or note
//! are that finding's regression test.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use hearth_sync_core::fs::FsError;
use hearth_sync_core::testkit::{
    FakeClock, FakeFs, FakeRemote, Fault as RemoteFault, SeededRandom,
};

use hearth_sync_core::names::{LocalPath, VolumeRules};
use hearth_sync_core::volume::VolumeFacts;

use super::*;
use crate::received::Received;
use crate::status::{ActivityKind, OriginalLine};

thread_local! {
    /// What the fake Hearth says of its latest request (`HostRemote`).
    static FAILING: Cell<bool> = const { Cell::new(false) };
    /// How often the fake disk was told to look at the root again.
    static LOOKS: Cell<u32> = const { Cell::new(0) };
    /// How often the fake disk's volume was probed.
    static PROBES: Cell<u32> = const { Cell::new(0) };
    /// The bandwidth limits last handed to the fake Hearth.
    static LIMITS: Cell<(Option<u64>, Option<u64>)> = const { Cell::new((None, None)) };
    /// What the probe finds when set: other facts than the fake disk's
    /// own (a folder moved to another kind of volume).
    static PROBED_FACTS: RefCell<Option<VolumeFacts>> = const { RefCell::new(None) };
}

impl HostDisk for FakeFs {
    fn look_again(&mut self) {
        LOOKS.set(LOOKS.get() + 1);
    }

    fn probe(&mut self) -> Result<VolumeFacts, String> {
        PROBES.set(PROBES.get() + 1);
        Ok(PROBED_FACTS
            .with_borrow(Clone::clone)
            .unwrap_or_else(|| self.facts()))
    }
}

impl HostRemote for FakeRemote {
    fn failing(&self) -> bool {
        FAILING.get()
    }

    fn set_limits(&mut self, upload: Option<u64>, download: Option<u64>) {
        LIMITS.set((upload, download));
    }
}

/// The test kit's clock, shared between the host and the test.
struct SharedClock(Rc<FakeClock>);

impl Clock for SharedClock {
    fn now_ns(&self) -> i64 {
        self.0.now_ns()
    }

    fn utc_offset_s(&self, at_ns: i64) -> i32 {
        self.0.utc_offset_s(at_ns)
    }

    fn monotonic_ns(&self) -> u64 {
        self.0.monotonic_ns()
    }

    fn boot_id(&self) -> String {
        self.0.boot_id()
    }
}

/// The scripted source of news. A wait with a time moves both clocks by
/// that time unless news is there; nothing else moves them.
#[derive(Default)]
struct ScriptState {
    queue: RefCell<VecDeque<News>>,
    /// News that arrives while the next step runs: it is not there when
    /// the loop looks before the step, and is there afterwards.
    during_step: RefCell<Option<News>>,
    /// Every wait asked for, in order.
    waits: RefCell<Vec<Option<Duration>>>,
    mono: Cell<Duration>,
}

struct Script {
    state: Rc<ScriptState>,
    clock: Rc<FakeClock>,
}

impl Inbox for Script {
    fn take(&mut self) -> Option<News> {
        let news = self.state.queue.borrow_mut().pop_front();
        if news.is_none()
            && let Some(late) = self.state.during_step.borrow_mut().take()
        {
            self.state.queue.borrow_mut().push_back(late);
        }
        news
    }

    fn wait(&mut self, at_most: Option<Duration>) -> Waited {
        self.state.waits.borrow_mut().push(at_most);
        if let Some(news) = self.state.queue.borrow_mut().pop_front() {
            return Waited::News(news);
        }
        match at_most {
            Some(d) => {
                self.state.mono.set(self.state.mono.get() + d);
                self.clock
                    .advance(i64::try_from(d.as_nanos()).unwrap_or(i64::MAX));
                Waited::TimedOut
            }
            None => Waited::Closed,
        }
    }

    fn monotonic(&self) -> Duration {
        self.state.mono.get()
    }
}

/// A watcher that does nothing but exist.
struct FakeWatcher;

impl Watching for FakeWatcher {}

/// What a test can turn while the host runs.
#[derive(Default)]
struct Knobs {
    /// How often a watcher was started.
    watcher_starts: Cell<u32>,
    /// Whether starting a watcher fails.
    watcher_fails: Cell<bool>,
    /// How often the state database was opened.
    opens: Cell<u32>,
    /// Whether the database fails its first write after the next opening.
    fail_after_open: Cell<bool>,
    /// Whether opening the database fails.
    fail_open: Cell<bool>,
}

/// A host on fakes, and the handles to them.
struct Rig {
    host: Host<SqliteStore>,
    script: Rc<ScriptState>,
    clock: Rc<FakeClock>,
    knobs: Rc<Knobs>,
    home: Home,
    dir: tempfile::TempDir,
}

fn settings(root: &Path) -> Settings {
    Settings {
        server: "https://hearth.example".into(),
        root: root.to_path_buf(),
        device_name: "Laptop".into(),
        username: "Maintainer".into(),
        exclude_pending: Vec::new(),
        paused: false,
        upload_kib: None,
        download_kib: None,
        transfers: None,
    }
}

/// The parts of a host in a scratch home, on the disk and Hearth given.
fn parts(
    dir: &Path,
    fs: FakeFs,
    remote: FakeRemote,
    change: impl FnOnce(&mut Settings),
) -> (
    Parts<SqliteStore>,
    Rc<ScriptState>,
    Rc<FakeClock>,
    Rc<Knobs>,
    Home,
) {
    let home = Home::locate(Some(&dir.join("home"))).unwrap();
    home.create().unwrap();
    let mut settings = settings(&dir.join("root"));
    change(&mut settings);
    home.save(&settings).unwrap();
    let clock = Rc::new(FakeClock::at(1_795_615_402_000_000_000));
    let script = Rc::new(ScriptState::default());
    let knobs = Rc::new(Knobs::default());
    let (state_home, k) = (home.clone(), Rc::clone(&knobs));
    let w = Rc::clone(&knobs);
    let parts = Parts {
        home: home.clone(),
        settings,
        open_store: Box::new(move || {
            k.opens.set(k.opens.get() + 1);
            if k.fail_open.get() {
                return Err(CliError::new("the state database: unable to open"));
            }
            state_home.prepare_state()?;
            let mut store = SqliteStore::open(&state_home.state_path())
                .map_err(context("the state database"))?;
            if k.fail_after_open.take() {
                store.fail_writes_after(Some(0));
            }
            Ok(store)
        }),
        disk: Box::new(fs),
        remote: Box::new(remote),
        clock: Box::new(SharedClock(Rc::clone(&clock))),
        random: Box::new(SeededRandom(7)),
        inbox: Box::new(Script {
            state: Rc::clone(&script),
            clock: Rc::clone(&clock),
        }),
        start_watcher: Box::new(move || {
            w.watcher_starts.set(w.watcher_starts.get() + 1);
            if w.watcher_fails.get() {
                Err(CliError::new("no watches left"))
            } else {
                Ok(Box::new(FakeWatcher) as Box<dyn Watching>)
            }
        }),
    };
    (parts, script, clock, knobs, home)
}

impl Rig {
    fn new() -> Rig {
        Rig::with(FakeFs::new(VolumeRules::LINUX), FakeRemote::new(), |_| {})
    }

    fn with(fs: FakeFs, remote: FakeRemote, change: impl FnOnce(&mut Settings)) -> Rig {
        FAILING.set(false);
        LIMITS.set((None, None));
        LOOKS.set(0);
        PROBES.set(0);
        PROBED_FACTS.set(None);
        let dir = tempfile::tempdir().unwrap();
        let (parts, script, clock, knobs, home) = parts(dir.path(), fs, remote, change);
        Rig {
            host: Host::new(parts).unwrap(),
            script,
            clock,
            knobs,
            home,
            dir,
        }
    }

    fn fs(&mut self) -> &mut FakeFs {
        let any: &mut dyn Any = &mut *self.host.disk;
        any.downcast_mut().unwrap()
    }

    fn remote(&mut self) -> &mut FakeRemote {
        let any: &mut dyn Any = &mut *self.host.remote;
        any.downcast_mut().unwrap()
    }

    fn engine(&mut self) -> &mut Engine<SqliteStore> {
        self.host.engine.as_mut().unwrap()
    }

    fn turn(&mut self) -> bool {
        self.host.turn().unwrap()
    }

    fn report(&mut self) -> StatusReport {
        match self.host.answer(&Request::Status) {
            Ok(Reply::Status(report)) => *report,
            _ => panic!("no status"),
        }
    }

    fn state(&mut self) -> State {
        self.report().state
    }

    fn ask(&mut self, request: &Request) -> Reply {
        match self.host.answer(request) {
            Ok(reply) => reply,
            Err(Fault::Refused(e) | Fault::Fatal(e)) => Reply::Refused {
                text: e.to_string(),
            },
            Err(Fault::Store(e)) => panic!("the store failed: {e}"),
        }
    }

    fn folders(&mut self) -> Vec<(String, String)> {
        match self.ask(&Request::Folders) {
            Reply::Folders { folders } => folders.into_iter().map(|f| (f.path, f.state)).collect(),
            other => panic!("{other:?}"),
        }
    }

    /// Turns the loop until `status` says "up to date".
    fn settle(&mut self) {
        for _ in 0..3000 {
            assert!(!self.turn(), "the loop stopped");
            if self.state() == State::UpToDate {
                return;
            }
        }
        panic!("not settled: {}", self.report().render());
    }

    /// The loop's sleeps since the last call.
    fn waits(&mut self) -> Vec<Option<Duration>> {
        std::mem::take(&mut *self.script.waits.borrow_mut())
    }

    fn push(&mut self, news: News) {
        self.script.queue.borrow_mut().push_back(news);
    }

    /// A turn in which news arrives while the loop sleeps: a stop that the
    /// loop would try again at the end of its sleep stays as it is.
    fn turn_with_news_in_its_sleep(&mut self) {
        *self.script.during_step.borrow_mut() = Some(News::Watch(WatchEvent::Limit));
        assert!(!self.turn());
    }

    /// Turns the loop until the engine has stopped and stays stopped.
    fn until_stopped(&mut self) -> PauseReason {
        for _ in 0..300 {
            self.turn_with_news_in_its_sleep();
            if let Some(reason) = self.host.stopped.clone() {
                assert_eq!(self.state(), State::Stopped);
                return reason;
            }
        }
        panic!("not stopped: {}", self.report().render());
    }

    fn hint_root(&mut self) {
        self.hint(&[]);
    }

    /// News that the folder at `path` changed.
    fn hint(&mut self, path: &[&str]) {
        self.push(News::Watch(WatchEvent::Folder(LocalPath::from_strs(path))));
    }
}

const SECOND: Duration = Duration::from_secs(1);

fn text(reply: Reply) -> String {
    match reply {
        Reply::Done { text } | Reply::Refused { text } => text,
        other => panic!("{other:?}"),
    }
}

// ----- the loop -----

#[test]
fn files_go_both_ways_and_the_loop_settles() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["Docs", "mine.txt"], b"from the device");
    let mut remote = FakeRemote::new();
    remote.client_write(&["Photos", "theirs.jpg"], b"from Hearth");
    let mut rig = Rig::with(fs, remote, |_| {});
    assert_eq!(rig.state(), State::Starting);
    rig.settle();
    assert_eq!(
        rig.remote().files().get("Docs/mine.txt").map(Vec::as_slice),
        Some(&b"from the device"[..])
    );
    assert_eq!(
        rig.fs().read_file(&["Photos", "theirs.jpg"]).as_deref(),
        Some(&b"from Hearth"[..])
    );
    let report = rig.report();
    assert_eq!((report.files, report.folders), (2, 2));
    assert!(report.watching);
    assert_eq!(rig.knobs.watcher_starts.get(), 1);
}

#[test]
fn an_idle_turn_lasts_at_least_the_floor() {
    let mut rig = Rig::new();
    rig.settle();
    rig.waits();
    let asked_before = rig.remote().log.len();
    // Hearth answers the wait at once, every time: the loop still takes a
    // second for each turn, and makes one request in it.
    for _ in 0..5 {
        rig.turn();
    }
    assert_eq!(rig.waits(), vec![Some(SECOND); 5]);
    let asked: Vec<String> = rig.remote().log[asked_before..].to_vec();
    assert_eq!(asked, vec!["wait"; 5]);
}

/// Note 37 of the review of 2026-11-27: a timer nearer than the floor
/// gave a shorter turn, and only the core's care kept the loop from
/// spinning. The floor is now the loop's own.
#[test]
fn note_37_a_timer_nearer_than_the_floor_is_met_at_the_floor() {
    let mut rig = Rig::new();
    rig.settle();
    rig.waits();
    let asked_before = rig.remote().log.len();
    for near in [0, -5_000_000_000, 400_000_000] {
        let wake_at = rig.clock.now_ns() + near;
        rig.host.idle_turn(Some(wake_at)).unwrap();
    }
    assert_eq!(rig.waits(), vec![Some(SECOND); 3]);
    // No wait was opened only to be ended at once.
    assert_eq!(rig.remote().log.len(), asked_before);
}

#[test]
fn the_sleep_after_a_wait_is_to_the_earlier_of_two_times() {
    let until = |t: i64| Duration::from_secs(u64::try_from(t).unwrap());
    let secs = Duration::from_secs;
    let none = Duration::ZERO;
    let backing_off = WaitOutcome::BackingOff { until_ns: 30 };
    let unreachable = WaitOutcome::Unreachable { retry_at_ns: 30 };
    // The engine's timer and Hearth's retry time: whichever is first.
    assert_eq!(
        idle_sleep(&backing_off, Some(secs(100)), until, none),
        Some(secs(30))
    );
    assert_eq!(
        idle_sleep(&backing_off, Some(secs(20)), until, none),
        Some(secs(20))
    );
    assert_eq!(idle_sleep(&unreachable, None, until, none), Some(secs(30)));
    assert_eq!(
        idle_sleep(&unreachable, Some(secs(7)), until, none),
        Some(secs(7))
    );
    // Nothing sent and no timer: only news can change anything.
    assert_eq!(
        idle_sleep(&WaitOutcome::NotAsked, None, until, SECOND),
        None
    );
    assert_eq!(
        idle_sleep(&WaitOutcome::NotAsked, Some(secs(9)), until, SECOND),
        Some(secs(9))
    );
    // An answer: what is left of the floor, and never less.
    let answered = WaitOutcome::Answered { news: false };
    assert_eq!(
        idle_sleep(&answered, Some(secs(9)), until, none),
        Some(none)
    );
    assert_eq!(
        idle_sleep(&answered, None, until, Duration::from_millis(400)),
        Some(Duration::from_millis(400))
    );
    let soon = WaitOutcome::Unreachable { retry_at_ns: 0 };
    assert_eq!(
        idle_sleep(&soon, Some(secs(9)), until, SECOND),
        Some(SECOND)
    );
}

#[test]
fn a_wait_that_fails_is_slept_off_until_hearth_may_be_asked_again() {
    let mut rig = Rig::new();
    rig.settle();
    rig.waits();
    rig.remote().faults.push_back(RemoteFault::LostBefore);
    rig.turn();
    // The engine's retry time (a second or more, far below its six-hour
    // scan timer), not the floor and not the timer.
    let waits = rig.waits();
    assert_eq!(waits.len(), 1);
    let slept = waits[0].unwrap();
    assert!(
        slept >= SECOND && slept < Duration::from_secs(600),
        "{slept:?}"
    );
    assert_eq!(rig.state(), State::Offline);
    // And then it is asked again, and answers.
    rig.settle();
}

#[test]
fn news_that_arrives_during_a_step_is_acted_on_before_any_sleep() {
    let mut rig = Rig::new();
    rig.settle();
    rig.waits();
    rig.fs().write(&["new.txt"], b"just written");
    *rig.script.during_step.borrow_mut() = Some(News::Watch(WatchEvent::Folder(LocalPath::root())));
    let before = rig.script.mono.get();
    rig.turn();
    // The turn's sleep was a look at the news: it ended at once, with the
    // news kept for the next turn.
    assert_eq!(rig.waits(), vec![Some(SECOND)]);
    assert_eq!(rig.script.mono.get(), before);
    assert_eq!(rig.host.backlog.len(), 1);
    assert!(!rig.remote().files().contains_key("new.txt"));
    // The next turn hands it over and steps; no time passes until the
    // file is on Hearth.
    for _ in 0..50 {
        rig.turn();
        if rig.remote().files().contains_key("new.txt") {
            break;
        }
    }
    assert!(rig.remote().files().contains_key("new.txt"));
    assert_eq!(rig.script.mono.get(), before);
}

#[test]
fn a_stop_ends_the_loop_between_two_steps() {
    let mut rig = Rig::new();
    rig.settle();
    rig.push(News::Stop);
    assert!(rig.turn());
    // As a command: answered, then the loop ends.
    let (tx, rx) = channel();
    rig.push(News::Asked((Request::Stop, tx)));
    assert!(rig.turn());
    assert_eq!(text(rx.recv().unwrap()), "stopping");
    // Any other command is answered and the loop goes on.
    let (tx, rx) = channel();
    rig.push(News::Asked((Request::Status, tx)));
    assert!(!rig.turn());
    assert!(matches!(rx.recv().unwrap(), Reply::Status(_)));
}

#[test]
fn a_paused_client_is_not_stepped_and_the_pause_is_kept() {
    let mut rig = Rig::new();
    rig.settle();
    assert_eq!(text(rig.ask(&Request::Pause)), "paused");
    assert!(rig.home.load().unwrap().paused);
    assert_eq!(rig.state(), State::PausedByYou);
    rig.waits();
    let asked = rig.remote().log.len();
    // A change while paused: handed to the engine, not acted on. The
    // loop's only sleep is a wait for news, without a time.
    rig.fs().write(&["while-paused.txt"], b"x");
    rig.hint_root();
    rig.turn_with_news_in_its_sleep();
    assert_eq!(rig.waits(), vec![None]);
    assert_eq!(rig.remote().log.len(), asked);
    assert!(!rig.remote().files().contains_key("while-paused.txt"));
    // Nobody left to send news: the loop ends rather than sleep for ever.
    assert!(rig.turn());
    assert_eq!(rig.waits(), vec![None]);
    assert_eq!(text(rig.ask(&Request::Resume)), "syncing");
    assert!(!rig.home.load().unwrap().paused);
    // Finding 9: resumed, and not stepped yet, is not "up to date".
    assert_eq!(rig.state(), State::Syncing);
    rig.settle();
    assert!(rig.remote().files().contains_key("while-paused.txt"));
}

/// Note 33 of the review of 2026-11-27: `pause` and `resume` changed the
/// loop before the settings were safe, so a save that failed was answered
/// "refused" and acted on all the same.
#[test]
fn note_33_a_pause_that_cannot_be_saved_changes_nothing() {
    let mut rig = Rig::new();
    rig.settle();
    // Where the new settings would be written, something that cannot be
    // replaced.
    let in_the_way = rig.home.dir().join("settings.json.new");
    std::fs::create_dir(&in_the_way).unwrap();
    assert!(matches!(rig.ask(&Request::Pause), Reply::Refused { .. }));
    assert!(!rig.host.settings.paused);
    assert_eq!(rig.state(), State::UpToDate);
    let asked = rig.remote().log.len();
    rig.turn();
    assert!(rig.remote().log.len() > asked, "the loop goes on stepping");
    std::fs::remove_dir(&in_the_way).unwrap();
    rig.ask(&Request::Pause);
    std::fs::create_dir(&in_the_way).unwrap();
    assert!(matches!(rig.ask(&Request::Resume), Reply::Refused { .. }));
    assert!(rig.host.settings.paused);
    assert_eq!(rig.state(), State::PausedByYou);
    // A choice of folders is saved before it is kept, too.
    let reply = rig.ask(&Request::Exclude {
        path: "Nowhere".into(),
    });
    assert!(matches!(reply, Reply::Refused { .. }));
    assert_eq!(rig.host.settings.exclude_pending, Vec::<String>::new());
}

// ----- what is synced -----

#[test]
fn a_pending_leave_out_is_resolved_before_the_plan_that_would_fetch_it() {
    let mut remote = FakeRemote::new();
    remote.client_write(&["Big", "film.bin"], b"large");
    remote.client_write(&["Big", "more", "film-2.bin"], b"large too");
    remote.client_write(&["Docs", "a.txt"], b"wanted");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |s| {
        s.exclude_pending = vec!["Big".into()];
    });
    rig.settle();
    assert_eq!(
        rig.fs().read_file(&["Docs", "a.txt"]).as_deref(),
        Some(&b"wanted"[..])
    );
    assert!(!rig.fs().exists(&["Big"]));
    // Resolved, and saved as resolved.
    assert_eq!(rig.host.settings.exclude_pending, Vec::<String>::new());
    assert_eq!(
        rig.home.load().unwrap().exclude_pending,
        Vec::<String>::new()
    );
    assert_eq!(
        rig.folders(),
        vec![
            ("Big".to_owned(), "not synced".to_owned()),
            ("Docs".to_owned(), "synced".to_owned()),
        ]
    );
    // Nothing of it was asked for: no content was read from Hearth but
    // the one wanted file's.
    assert_eq!(rig.remote().log.iter().filter(|r| *r == "read").count(), 1);
    // Chosen again, it comes.
    assert_eq!(
        text(rig.ask(&Request::Include { path: "Big".into() })),
        "Big is synced"
    );
    rig.settle();
    assert_eq!(
        rig.fs()
            .read_file(&["Big", "more", "film-2.bin"])
            .as_deref(),
        Some(&b"large too"[..])
    );
}

/// Finding 11 of the review of 2026-11-27: a path to leave out was
/// matched against Hearth's side only, so a folder that was only on the
/// device was uploaded first and then taken off the device.
#[test]
fn finding_11_a_folder_only_on_the_device_is_left_out_where_it_is() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["Private", "diary.txt"], b"not for Hearth");
    fs.write(&["Private", "deep", "more.txt"], b"nor this");
    fs.write(&["Docs", "a.txt"], b"for Hearth");
    // Left out from the start (`connect --exclude Private`).
    let mut rig = Rig::with(fs, FakeRemote::new(), |s| {
        s.exclude_pending = vec!["Private".into()];
    });
    rig.settle();
    let on_hearth: Vec<String> = rig.remote().files().into_keys().collect();
    assert_eq!(on_hearth, ["Docs/a.txt"]);
    assert_eq!(
        rig.fs().read_file(&["Private", "diary.txt"]).as_deref(),
        Some(&b"not for Hearth"[..])
    );
    assert!(rig.fs().exists(&["Private", "deep", "more.txt"]));
    assert_eq!(rig.host.settings.exclude_pending, Vec::<String>::new());
    assert!(
        rig.folders()
            .contains(&("Private".to_owned(), "not synced".to_owned()))
    );
    let report = rig.report();
    assert_eq!(report.recovered, 0);
    assert_eq!(report.state, State::UpToDate);

    // Left out while running, a folder the engine has seen on disk and
    // not sent yet: unselected at once, by the command's own answer.
    rig.fs().write(&["Scratch", "notes.txt"], b"local only");
    rig.hint_root();
    // The turn that reads the root's listing, and no further.
    for _ in 0..20 {
        rig.turn();
        if rig
            .host
            .on_device(&["Scratch".to_owned()])
            .ok()
            .flatten()
            .is_some()
        {
            break;
        }
    }
    let said = text(rig.ask(&Request::Exclude {
        path: "Scratch".into(),
    }));
    assert!(said.contains("stays where it is"), "{said}");
    assert_eq!(rig.host.settings.exclude_pending, Vec::<String>::new());
    rig.settle();

    // Left out before it exists anywhere: pending, then resolved when the
    // folder is first seen on disk, before anything of it is sent.
    let said = text(rig.ask(&Request::Exclude {
        path: "/Later/".into(),
    }));
    assert!(
        said.contains("neither on Hearth's listing nor on this device"),
        "{said}"
    );
    assert_eq!(rig.home.load().unwrap().exclude_pending, ["Later"]);
    assert_eq!(rig.report().exclude_pending, ["Later"]);
    rig.fs().write(&["Later", "draft.txt"], b"local only");
    rig.hint_root();
    rig.settle();
    assert_eq!(rig.host.settings.exclude_pending, Vec::<String>::new());

    let on_hearth: Vec<String> = rig.remote().files().into_keys().collect();
    assert_eq!(on_hearth, ["Docs/a.txt"]);
    for kept in [
        &["Private", "diary.txt"][..],
        &["Scratch", "notes.txt"],
        &["Later", "draft.txt"],
    ] {
        assert!(rig.fs().exists(kept), "{kept:?}");
    }
    assert_eq!(rig.report().recovered, 0);
    let not_synced: Vec<String> = rig
        .folders()
        .into_iter()
        .filter(|(_, state)| state == "not synced")
        .map(|(path, _)| path)
        .collect();
    assert_eq!(not_synced, ["Later", "Private", "Scratch"]);

    // Chosen again, it is sent.
    rig.ask(&Request::Include {
        path: "Scratch".into(),
    });
    rig.settle();
    assert!(rig.remote().files().contains_key("Scratch/notes.txt"));
    assert!(!rig.remote().files().contains_key("Private/diary.txt"));
    // What names nothing is not a folder to include; the root is not one
    // to leave out.
    assert!(matches!(
        rig.ask(&Request::Include {
            path: "Nothing".into()
        }),
        Reply::Refused { .. }
    ));
    assert!(matches!(
        rig.ask(&Request::Exclude { path: "/".into() }),
        Reply::Refused { .. }
    ));
}

#[test]
fn a_synced_folder_left_out_leaves_the_device_and_stays_on_hearth() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["Docs", "a.txt"], b"synced");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    let said = text(rig.ask(&Request::Exclude {
        path: "Docs".into(),
    }));
    assert!(said.contains("stays on Hearth"), "{said}");
    rig.settle();
    assert!(!rig.fs().exists(&["Docs", "a.txt"]));
    assert!(rig.remote().files().contains_key("Docs/a.txt"));
    assert_eq!(rig.report().recovered, 0, "devices keep no copies (R52)");
}

// ----- status (finding 9) -----

/// Finding 9 of the review of 2026-11-27: `status` said "up to date" with
/// a hint handed to the engine and not yet read, and with Hearth
/// refusing every wait.
#[test]
fn finding_9_up_to_date_is_said_only_when_nothing_is_known_to_the_contrary() {
    let mut rig = Rig::new();
    rig.settle();
    assert_eq!(rig.state(), State::UpToDate);

    // News handed to the engine since its last step.
    let (tx, rx) = channel();
    rig.hint_root();
    rig.push(News::Asked((Request::Status, tx)));
    // The hint and the question are taken in one go, before any step.
    while let Some(news) = rig.host.next_news() {
        rig.host.take(news).unwrap();
    }
    match rx.recv().unwrap() {
        Reply::Status(report) => assert_eq!(report.state, State::Syncing),
        other => panic!("{other:?}"),
    }
    rig.settle();
    rig.push(News::Watch(WatchEvent::Overflow));
    let news = rig.host.next_news().unwrap();
    rig.host.take(news).unwrap();
    assert_eq!(rig.state(), State::Syncing);
    rig.settle();

    // Hearth answers the wait, but refuses: no news can arrive.
    rig.remote().faults.push_back(RemoteFault::RefuseRequest(
        "wait".into(),
        503,
        "unavailable".into(),
    ));
    rig.turn();
    assert_eq!(rig.state(), State::Offline);
    assert_eq!(
        rig.report().render().lines().next(),
        Some("Hearth cannot be reached or refuses; trying again")
    );
    // While it backs off (nothing is sent), the same.
    rig.remote().faults.push_back(RemoteFault::LostBefore);
    rig.settle();
    rig.remote().faults.push_back(RemoteFault::LostBefore);
    rig.turn();
    assert_eq!(rig.state(), State::Offline);
    rig.settle();

    // An approval, a confirmation: the engine has not been stepped since.
    rig.host.news_since_step = false;
    rig.ask(&Request::ConfirmInstance);
    assert_eq!(rig.state(), State::Syncing);
    rig.settle();

    // Not watched: changes in the folder would not be known.
    rig.knobs.watcher_fails.set(true);
    rig.push(News::Watch(WatchEvent::Stopped));
    rig.turn();
    rig.turn();
    let report = rig.report();
    assert_eq!(report.state, State::Syncing);
    assert!(!report.watching);
    rig.knobs.watcher_fails.set(false);
    rig.settle();
    assert!(rig.report().watching);
}

#[test]
fn a_client_that_cannot_reach_hearth_at_its_start_says_so() {
    let mut rig = Rig::new();
    assert_eq!(rig.state(), State::Starting);
    FAILING.set(true);
    assert_eq!(rig.state(), State::Offline);
    FAILING.set(false);
    rig.settle();
    // Once it runs, the wait's outcome is what counts.
    FAILING.set(true);
    assert_eq!(rig.state(), State::UpToDate);
}

// ----- the root, the watcher, the volume -----

/// Finding 5 of the review of 2026-11-27, the host's half: the host never
/// started a new watcher, not when one stopped and not when the engine
/// was resumed after its root was unavailable. And finding 1's: the disk
/// is told to look again only together with the engine's resume.
#[test]
fn finding_5_a_new_watcher_is_started_when_one_stops_and_when_the_root_is_back() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["a.txt"], b"x");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    assert_eq!(rig.knobs.watcher_starts.get(), 1);
    assert_eq!(LOOKS.get(), 0);

    // The watcher says it has stopped: a new one, and a full scan.
    rig.push(News::Watch(WatchEvent::Stopped));
    rig.host.news_since_step = false;
    let news = rig.host.next_news().unwrap();
    rig.host.take(news).unwrap();
    assert_eq!(rig.knobs.watcher_starts.get(), 2);
    assert!(
        rig.host.news_since_step,
        "the engine was told to scan everything"
    );
    rig.settle();

    // The root goes away (its watcher with it).
    rig.fs().set_root_present(false);
    rig.knobs.watcher_fails.set(true);
    rig.push(News::Watch(WatchEvent::Stopped));
    assert_eq!(rig.until_stopped(), PauseReason::RootUnavailable);
    let words = rig.report().stopped.unwrap();
    assert!(words.contains("looked for again every minute"), "{words}");
    // The message offers `confirm-root` only as a deliberate choice.
    assert!(
        words.contains("Only if you mean to sync the folder that is there now"),
        "{words}"
    );
    assert_eq!(LOOKS.get(), 0, "not before the engine stopped for it");

    // Every minute: look again. With no folder at the root's path there
    // is no engine to start (its probe would write into a folder not
    // known to be the root), and no watcher for a folder that is not
    // there; the host says it waits for the root.
    let starts = rig.knobs.watcher_starts.get();
    rig.waits();
    rig.turn();
    assert_eq!(rig.waits(), vec![Some(Duration::from_secs(60))]);
    assert_eq!(LOOKS.get(), 1);
    assert_eq!(rig.knobs.watcher_starts.get(), starts);
    assert!(rig.host.engine.is_none());
    assert_eq!(rig.until_stopped(), PauseReason::RootUnavailable);
    assert_eq!(
        rig.remote().files().len(),
        1,
        "nothing was deleted on Hearth"
    );

    // The root is back: the next try finds it, and a watcher starts.
    let looks = LOOKS.get();
    rig.fs().set_root_present(true);
    rig.knobs.watcher_fails.set(false);
    rig.settle();
    assert_eq!(LOOKS.get(), looks + 1);
    assert!(rig.report().watching);
    assert_eq!(rig.remote().files().len(), 1);
    assert!(rig.fs().exists(&["a.txt"]));

    // `resume` by the person does the same at once.
    rig.fs().set_root_present(false);
    rig.push(News::Watch(WatchEvent::Overflow));
    assert_eq!(rig.until_stopped(), PauseReason::RootUnavailable);
    rig.fs().set_root_present(true);
    let (looks, starts) = (LOOKS.get(), rig.knobs.watcher_starts.get());
    assert_eq!(text(rig.ask(&Request::Resume)), "syncing");
    assert_eq!(LOOKS.get(), looks + 1);
    assert_eq!(rig.knobs.watcher_starts.get(), starts + 1);
    rig.settle();
}

/// A file moved into a folder the watcher said it cannot watch: only the
/// folder it left is told. It is moved on Hearth, not deleted there, and
/// so it is with the next engine too, which starts knowing nothing.
#[test]
fn a_move_into_an_unwatched_folder_is_no_delete_on_hearth() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["W", "one.txt"], b"one");
    fs.write(&["W", "two.txt"], b"two");
    fs.write(&["U", "keep.txt"], b"keep");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    let unwatched = LocalPath::from_strs(&["U"]);
    rig.push(News::Watch(WatchEvent::Unwatched(unwatched)));
    rig.settle();
    for name in ["one.txt", "two.txt"] {
        let id = rig.remote().id_at(&["W", name]);
        assert!(id.is_some(), "{name} is on Hearth");
        rig.fs().rename(&["W", name], &["U", name]);
        let left = LocalPath::from_strs(&["W"]);
        rig.push(News::Watch(WatchEvent::Folder(left)));
        // Past the quiet period, and well before the next periodic scan.
        let until = rig.script.mono.get() + Duration::from_secs(120);
        while rig.script.mono.get() < until {
            assert!(!rig.turn(), "the loop stopped");
        }
        assert_eq!(rig.remote().id_at(&["U", name]), id, "{name}: moved");
        assert!(rig.host.start_engine(false).is_ok_and(|started| started));
        rig.settle();
    }
}

/// Review 2026-12-22, F2: no watcher at all (the system's limit is used
/// up when it starts), so nobody tells of any folder. A file moved, in
/// the middle of a full scan, from a folder not yet read into one read
/// already is missing from the first and told by nobody in the second:
/// the quiet rule must not take it for a delete. Every count of steps
/// into the scan is tried, and both directions.
#[test]
fn review_f2_a_move_during_a_scan_with_no_watcher_is_no_delete_on_hearth() {
    let mut bad = Vec::new();
    for (from, to) in [("P", "Q"), ("Q", "P")] {
        for steps in 0..12 {
            let mut fs = FakeFs::new(VolumeRules::LINUX);
            fs.write(&["P", "keep.txt"], b"p");
            fs.write(&["Q", "keep.txt"], b"q");
            fs.write(&[from, "x.txt"], b"x");
            let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
            rig.settle();
            let id = rig.remote().id_at(&[from, "x.txt"]);
            assert!(id.is_some());
            rig.knobs.watcher_fails.set(true);
            // The watcher stops, none can be started: a full scan begins.
            rig.push(News::Watch(WatchEvent::Stopped));
            for _ in 0..steps {
                assert!(!rig.turn(), "the loop stopped");
            }
            rig.fs().rename(&[from, "x.txt"], &[to, "x.txt"]);
            let until = rig.script.mono.get() + Duration::from_secs(200);
            while rig.script.mono.get() < until {
                assert!(!rig.turn(), "the loop stopped");
            }
            if rig.remote().id_at(&[to, "x.txt"]) != id {
                bad.push((from, steps));
            }
        }
    }
    assert!(bad.is_empty(), "deleted on Hearth and made anew: {bad:?}");
}

#[test]
fn a_watcher_that_cannot_be_started_is_tried_again_every_minute() {
    let dir = tempfile::tempdir().unwrap();
    let (parts, script, _clock, knobs, _home) = parts(
        dir.path(),
        FakeFs::new(VolumeRules::LINUX),
        FakeRemote::new(),
        |_| {},
    );
    knobs.watcher_fails.set(true);
    let mut host = Host::new(parts).unwrap();
    assert_eq!(knobs.watcher_starts.get(), 1);
    assert!(host.watcher.is_none());
    // The loop runs all the same, and comes back to it after a minute of
    // its own clock, whatever else it sleeps for.
    while script.mono.get() < Duration::from_secs(59) {
        assert!(!host.turn().unwrap());
    }
    assert_eq!(knobs.watcher_starts.get(), 1);
    while script.mono.get() < Duration::from_secs(61) {
        host.turn().unwrap();
    }
    host.turn().unwrap();
    assert_eq!(knobs.watcher_starts.get(), 2);
    // Paused by the person, its sleep without a time still ends for it.
    host.answer(&Request::Pause).ok().unwrap();
    script.waits.borrow_mut().clear();
    host.turn().unwrap();
    let slept = script.waits.borrow()[0].unwrap();
    assert!(slept <= Duration::from_secs(60), "{slept:?}");
    knobs.watcher_fails.set(false);
    host.turn().unwrap();
    assert!(host.watcher.is_some());
    assert_eq!(knobs.watcher_starts.get(), 3);
}

/// Note 24 of the review of 2026-11-27: `run` probed the volume, which
/// writes, before anyone had checked that the folder at the root's path
/// was the root.
#[test]
fn note_24_the_volume_is_probed_only_in_a_folder_known_to_be_the_root() {
    // A first start: the folder `connect` was given is probed.
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["a.txt"], b"x");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    assert_eq!(PROBES.get(), 1);
    rig.settle();
    let remote = rig.remote().clone();
    let dir = rig.dir;
    drop(rig.host);

    // A later start with another folder at the root's path (an empty
    // one: the disk is not mounted): not probed, and the engine stops.
    PROBES.set(0);
    let (p, script, _clock, _knobs, _home) = parts(
        dir.path(),
        FakeFs::new(VolumeRules::LINUX),
        remote.clone(),
        |_| {},
    );
    let mut host = Host::new(p).unwrap();
    assert_eq!(PROBES.get(), 0);
    // (News in the turn's sleep: the stop is not tried again yet.)
    *script.during_step.borrow_mut() = Some(News::Watch(WatchEvent::Limit));
    host.turn().unwrap();
    assert_eq!(host.stopped, Some(PauseReason::RootUnavailable));
    assert_eq!(PROBES.get(), 0);
    // The person says the folder there is the one to sync: the engine
    // writes its marker, and then the volume is probed.
    match host.answer(&Request::ConfirmRoot) {
        Ok(Reply::Done { .. }) => {}
        Ok(other) => panic!("{other:?}"),
        Err(e) => panic!("{}", host.fault_words(e)),
    }
    assert_eq!(PROBES.get(), 1);
    drop(host);
}

/// A root the system refuses to open stops the client as a missing one
/// does, and is told as refused, not as missing.
#[cfg(unix)]
#[test]
fn a_root_the_system_refuses_is_not_called_missing() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let words = || words_at(&root, &PauseReason::RootUnavailable);
    assert!(words().contains("is missing"), "{}", words());
    std::fs::create_dir(&root).unwrap();
    assert!(words().contains("is missing"), "{}", words());
    let rights = |mode| std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode));
    rights(0o000).unwrap();
    let said = words();
    rights(0o700).unwrap();
    assert!(said.contains("does not let this client open"), "{said}");
    assert!(!said.contains("missing"), "{said}");
}

/// A root whose volume answers the probe otherwise than when it was set
/// up (docs/sync.md 3.8): the engine stops and says what changed; the host
/// starts a new engine with a new probe every minute, so a folder moved
/// back goes on by itself.
#[test]
fn a_root_on_another_kind_of_volume_stops_until_it_is_back() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["a.txt"], b"x");
    let mut other = fs.facts();
    other.time_grain_ns = hearth_sync_core::volume::Fact::Measured(1_000_000_000);
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    PROBED_FACTS.set(Some(other));
    // A new engine (as after a stop for the root) with the other facts.
    rig.host.restart_engine().unwrap();
    assert!(matches!(rig.until_stopped(), PauseReason::VolumeChanged(_)));
    let report = rig.report();
    // The kind an app offers Confirm Folder for, beside the words.
    assert_eq!(report.stop_kind, Some(StopKind::VolumeChanged));
    let words = report.stopped.unwrap();
    assert!(words.contains("another kind of volume"), "{words}");
    assert!(words.contains("time_grain_ns"), "{words}");
    // Still the other volume a minute later: still stopped.
    let probes = PROBES.get();
    rig.waits();
    rig.turn();
    assert_eq!(PROBES.get(), probes + 1);
    assert!(matches!(rig.until_stopped(), PauseReason::VolumeChanged(_)));
    // Back on its own volume: the next minute's engine syncs again.
    PROBED_FACTS.set(None);
    rig.waits();
    rig.turn();
    rig.settle();
    assert_eq!(rig.state(), State::UpToDate);
    assert_eq!(rig.remote().files().len(), 1);
}

#[test]
fn there_is_nothing_to_confirm_when_the_root_is_the_one_set_up() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["a.txt"], b"x");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    let said = text(rig.ask(&Request::ConfirmRoot));
    assert!(said.contains("nothing to confirm"), "{said}");
    assert_eq!(PROBES.get(), 1);
    assert_eq!(rig.knobs.watcher_starts.get(), 1);
    // With the root gone, there is no folder to confirm.
    rig.fs().set_root_present(false);
    rig.push(News::Watch(WatchEvent::Overflow));
    rig.until_stopped();
    assert!(matches!(
        rig.ask(&Request::ConfirmRoot),
        Reply::Refused { .. }
    ));
    assert_eq!(rig.remote().files().len(), 1);
}

// ----- the state database (finding 10) -----

/// Finding 10 of the review of 2026-11-27: a failure of the state
/// database ended `run` where the host contract asks for one fresh start.
#[test]
fn finding_10_a_failure_of_the_state_database_is_answered_with_one_fresh_start() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["a.txt"], b"before");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    assert_eq!(rig.knobs.opens.get(), 1);

    // The database fails at its next write: the engine is dropped, the
    // store opened again, a new engine built, and syncing goes on from
    // the last committed state.
    rig.fs()
        .write(&["b.txt"], b"written as the database failed");
    rig.engine().store_mut().fail_writes_after(Some(0));
    rig.hint_root();
    rig.settle();
    assert_eq!(rig.knobs.opens.get(), 2);
    assert!(rig.remote().files().contains_key("b.txt"));
    assert_eq!(rig.remote().files().len(), 2);
    assert_eq!(rig.report().files, 2);

    // An hour later, another single failure: another fresh start.
    while rig.script.mono.get() < Duration::from_secs(3600) {
        rig.turn();
    }
    rig.fs().write(&["c.txt"], b"x");
    rig.engine().store_mut().fail_writes_after(Some(0));
    rig.hint_root();
    rig.settle();
    assert_eq!(rig.knobs.opens.get(), 3);
    assert!(rig.remote().files().contains_key("c.txt"));

    // A second failure right after a fresh start ends `run`, with words
    // for the person.
    while rig.script.mono.get() < Duration::from_secs(7200) {
        rig.turn();
    }
    rig.fs().write(&["d.txt"], b"x");
    rig.knobs.fail_after_open.set(true);
    rig.engine().store_mut().fail_writes_after(Some(0));
    rig.hint_root();
    let mut ended = None;
    for _ in 0..200 {
        match rig.host.turn() {
            Ok(false) => {}
            Ok(true) => panic!("stopped without a word"),
            Err(e) => {
                ended = Some(e.to_string());
                break;
            }
        }
    }
    let words = ended.expect("the loop went on with a failing database");
    assert!(words.contains("keeps failing"), "{words}");
    assert!(words.contains("only a cache"), "{words}");
    assert_eq!(rig.knobs.opens.get(), 4);
}

#[test]
fn a_database_that_cannot_be_opened_again_ends_the_run() {
    let mut rig = Rig::new();
    rig.settle();
    rig.fs().write(&["a.txt"], b"x");
    rig.knobs.fail_open.set(true);
    rig.engine().store_mut().fail_writes_after(Some(0));
    rig.hint_root();
    let mut ended = None;
    for _ in 0..50 {
        if let Err(e) = rig.host.turn() {
            ended = Some(e.to_string());
            break;
        }
    }
    let words = ended.unwrap();
    assert!(
        words.contains("keeps failing") && words.contains("unable to open"),
        "{words}"
    );
}

#[test]
fn a_command_that_meets_a_failing_database_is_refused_and_the_loop_starts_afresh() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["Docs", "a.txt"], b"x");
    let mut rig = Rig::with(fs, FakeRemote::new(), |_| {});
    rig.settle();
    rig.engine().store_mut().fail_writes_after(Some(0));
    let (tx, rx) = channel();
    rig.push(News::Asked((
        Request::Exclude {
            path: "Docs".into(),
        },
        tx,
    )));
    assert!(!rig.turn());
    let said = text(rx.recv().unwrap());
    assert!(said.contains("starts afresh"), "{said}");
    assert_eq!(rig.knobs.opens.get(), 2);
    // Asked again, it is done.
    rig.settle();
    let said = text(rig.ask(&Request::Exclude {
        path: "Docs".into(),
    }));
    assert!(said.contains("no longer synced"), "{said}");
}

// ----- stops -----

#[test]
fn a_full_disk_lists_the_download_and_stops_nothing() {
    // A download that does not fit is listed and waits for space; the
    // client is never stopped for it, and once room is made it comes
    // with no act of the person's (I10; core's F4).
    let mut remote = FakeRemote::new();
    remote.client_write(&["big.bin"], &[7u8; 4096]);
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    // No room beyond what the files already hold.
    fs.capacity = 0;
    let mut rig = Rig::with(fs, remote, |_| {});
    let mut listed = false;
    for _ in 0..300 {
        rig.turn_with_news_in_its_sleep();
        assert!(rig.host.stopped.is_none(), "stopped for a full disk");
        if rig.report().problems.iter().any(|p| p.path == "big.bin") {
            listed = true;
            break;
        }
    }
    assert!(listed, "not listed: {}", rig.report().render());
    rig.fs().capacity = 1 << 40;
    let mut came = false;
    for _ in 0..300 {
        // Plain turns: the loop sleeps to the engine's next measure of
        // free space, as a real host does.
        assert!(!rig.turn());
        if rig.fs().exists(&["big.bin"]) {
            came = true;
            break;
        }
    }
    assert!(came, "never downloaded: {}", rig.report().render());
    assert_eq!(LOOKS.get(), 0);
}

#[test]
fn a_disk_error_during_a_step_is_the_engines_to_handle() {
    let mut rig = Rig::new();
    rig.settle();
    rig.fs().write(&["a.txt"], b"x");
    rig.fs().fail_next = Some(FsError::Io("a hiccup".into()));
    rig.hint_root();
    rig.settle();
    assert!(rig.remote().files().contains_key("a.txt"));
    // No fresh start for a failure of the disk: that is for the database.
    // (A hiccup at the engine's look at its root is a stop for the root,
    // ended by a new engine on the same database a minute later.)
    assert!(rig.host.fresh_started_at.is_none());
}

// ----- the stop signals (finding 7) -----

/// Finding 7 of the review of 2026-11-27: the signal thread read one
/// signal and ended, so a second Ctrl-C did nothing while a step hung.
#[test]
fn finding_7_a_second_stop_signal_ends_the_process_at_once() {
    let said = RefCell::new(Vec::new());
    let run = |signals: Vec<i32>| {
        said.borrow_mut().clear();
        on_signals(
            signals.into_iter(),
            || said.borrow_mut().push("stop between two steps".to_owned()),
            |signal| said.borrow_mut().push(format!("end now ({signal})")),
        );
        said.borrow().clone()
    };
    assert_eq!(run(vec![]), Vec::<String>::new());
    assert_eq!(run(vec![15]), ["stop between two steps"]);
    assert_eq!(run(vec![2, 2]), ["stop between two steps", "end now (2)"]);
    assert_eq!(
        run(vec![15, 2, 2]),
        ["stop between two steps", "end now (2)"]
    );
}

#[test]
fn a_path_is_read_as_names() {
    assert_eq!(path_names("a/b"), ["a", "b"]);
    assert_eq!(path_names("/a//b/"), ["a", "b"]);
    assert_eq!(path_names("/"), Vec::<String>::new());
}

/// Note 34 of the review of 2026-11-27: a choice that never resolves is
/// looked up after every step that worked, and nobody had measured what
/// that costs. This prints the figure docs/client.md quotes (run with
/// `--ignored --nocapture`); it asserts only that the look-up finds what
/// it should, since a time measured on a shared machine proves nothing
/// in a test.
#[test]
#[ignore = "a measurement, run by hand"]
fn note_34_what_a_pending_choice_costs_at_each_step() {
    const SIBLINGS: usize = 5000;
    let mut remote = FakeRemote::new();
    for i in 0..SIBLINGS {
        remote.client_mkdir(&["Many", &format!("folder-{i}")]);
    }
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |s| {
        // The folder itself is left out, so that nothing of it is
        // fetched; the second path names nothing and stays pending.
        s.exclude_pending = vec!["Many".into(), "Many/not-there".into()];
    });
    rig.settle();
    assert_eq!(rig.host.settings.exclude_pending, ["Many/not-there"]);
    let names = path_names("Many/not-there");
    let found = path_names(&format!("Many/folder-{}", SIBLINGS - 1));
    assert!(rig.host.on_hearth(&found).ok().flatten().is_some());
    let rounds = 20;
    let started = Instant::now();
    for _ in 0..rounds {
        assert!(rig.host.on_hearth(&names).ok().flatten().is_none());
    }
    let hearth = started.elapsed() / rounds;
    let started = Instant::now();
    for _ in 0..rounds {
        assert!(rig.host.on_device(&names).ok().flatten().is_none());
    }
    let device = started.elapsed() / rounds;
    eprintln!(
        "FIGURE a pending path beside {SIBLINGS} folders: Hearth's side {hearth:?} a look \
         ({:?} a folder), the device's side {device:?} a look",
        hearth / u32::try_from(SIBLINGS).unwrap()
    );
}

/// Phase 2's bandwidth limits: set by the person, saved before they act,
/// handed to the HTTP client in bytes a second at once and at every
/// start, and `off` takes one away.
#[test]
fn the_bandwidth_limits_are_saved_and_handed_on() {
    let mut rig = Rig::new();
    assert_eq!(LIMITS.get(), (None, None), "none at the start");
    let said = text(rig.ask(&Request::Limits {
        upload: LimitChange::To(512),
        download: LimitChange::To(2048),
    }));
    assert_eq!(said, "upload: 512 KiB/s; download: 2048 KiB/s");
    assert_eq!(LIMITS.get(), (Some(512 * 1024), Some(2048 * 1024)));
    let saved = rig.home.load().unwrap();
    assert_eq!(
        (saved.upload_kib, saved.download_kib),
        (Some(512), Some(2048))
    );
    // One taken away, the other left as it is.
    let said = text(rig.ask(&Request::Limits {
        upload: LimitChange::Off,
        download: LimitChange::Keep,
    }));
    assert_eq!(said, "upload: no limit; download: 2048 KiB/s");
    assert_eq!(LIMITS.get(), (None, Some(2048 * 1024)));
}

/// Review of 2026-12-10, N3: the host holds the number to 1 to 16 as
/// the command does; 0 from the control socket is refused and nothing is
/// saved.
#[test]
fn transfers_outside_one_to_sixteen_are_refused_by_the_host() {
    let mut rig = Rig::new();
    for n in [0, 17] {
        match rig.ask(&Request::Transfers { at_once: Some(n) }) {
            Reply::Refused { text } => assert!(text.contains("from 1 to 16"), "{text}"),
            other => panic!("{n} was taken: {other:?}"),
        }
    }
    assert_eq!(rig.home.load().unwrap().transfers, None);
}

/// The one setting of the parallel transfers: asked for, the engine's
/// recommended number; set by the person, saved before it acts, and in
/// force for an engine from its start (the engine running keeps the
/// number it started with).
#[test]
fn the_transfers_at_once_are_saved_and_used_from_the_next_start() {
    let mut rig = Rig::new();
    let recommended = hearth_sync_core::config::RECOMMENDED_PARALLEL_TRANSFERS;
    assert_eq!(
        text(rig.ask(&Request::Transfers { at_once: None })),
        format!("transfers at once: {recommended}")
    );
    assert_eq!(rig.home.load().unwrap().transfers, None);
    let said = text(rig.ask(&Request::Transfers { at_once: Some(8) }));
    assert_eq!(rig.home.load().unwrap().transfers, Some(8));
    // With an engine running the new number waits for the next start;
    // with none it is simply the number.
    assert!(
        said == format!("transfers at once: {recommended} now, 8 from the next start")
            || said == "transfers at once: 8",
        "{said}"
    );
}

// ----- what a desktop app draws -----

/// The recent activity: each finished operation once, newest first, with
/// its item's path and the time the host saw it done.
#[test]
fn the_activity_lists_what_was_finished_newest_first() {
    let mut fs = FakeFs::new(VolumeRules::LINUX);
    fs.write(&["Docs", "mine.txt"], b"from the device");
    let mut remote = FakeRemote::new();
    remote.client_write(&["Photos", "theirs.jpg"], b"from Hearth");
    let mut rig = Rig::with(fs, remote, |_| {});
    let started_s = rig.clock.now_ns() / 1_000_000_000;
    rig.settle();
    let report = rig.report();
    assert_eq!(report.stop_kind, None);
    let lines: Vec<(String, ActivityKind)> = report
        .activity
        .iter()
        .map(|a| (a.path.clone(), a.kind))
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines.contains(&("Docs/mine.txt".into(), ActivityKind::Uploaded)));
    assert!(lines.contains(&("Photos/theirs.jpg".into(), ActivityKind::Downloaded)));
    assert!(report.activity.iter().all(|a| a.at >= started_s));
    // A removal on Hearth comes down and lands on top, with the path the
    // file had.
    rig.remote().client_delete(&["Photos", "theirs.jpg"]);
    rig.settle();
    let top = &rig.report().activity[0];
    assert_eq!(
        (top.path.as_str(), top.kind),
        ("Photos/theirs.jpg", ActivityKind::Removed)
    );
    assert_eq!(rig.report().activity.len(), 3);
    // Asking again adds nothing: a report only reads.
    assert_eq!(rig.report().activity.len(), 3);
}

/// At most `ACTIVITY_KEPT` lines are kept, the oldest dropped.
#[test]
fn the_activity_keeps_the_latest_fifty() {
    let mut remote = FakeRemote::new();
    for i in 0..60 {
        remote.client_write(
            &["Many", &format!("f{i:02}.txt")],
            format!("{i}").as_bytes(),
        );
    }
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    let activity = rig.report().activity;
    assert_eq!(activity.len(), crate::status::ACTIVITY_KEPT);
    assert!(
        activity
            .iter()
            .all(|a| a.kind == ActivityKind::Downloaded && a.path.starts_with("Many/f"))
    );
}

/// A download in ranges is listed with the bytes it wrote so far, and is
/// gone from the list once done.
#[test]
fn a_download_under_way_is_listed_with_its_progress() {
    let big = vec![7u8; 20 << 20];
    let mut remote = FakeRemote::new();
    remote.client_write(&["big.bin"], &big);
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    let mut seen = Vec::new();
    for _ in 0..3000 {
        assert!(!rig.turn());
        let report = rig.report();
        if let Some(t) = report.transfers.first() {
            seen.push((t.path.clone(), t.direction, t.done, t.size));
        }
        if report.state == State::UpToDate {
            break;
        }
    }
    assert!(!seen.is_empty(), "the transfer was never listed");
    assert!(
        seen.iter()
            .all(|(path, direction, done, size)| path == "big.bin"
                && *direction == Direction::Down
                && *size == big.len() as u64
                && done <= size)
    );
    // Progress never goes back while one transfer runs.
    assert!(seen.windows(2).all(|w| w[0].2 <= w[1].2), "{seen:?}");
    assert_eq!(rig.report().transfers, Vec::new());
}

/// The limits in force are in the report, as a settings screen shows them.
#[test]
fn the_report_carries_the_limits_in_force() {
    let mut rig = Rig::new();
    rig.ask(&Request::Limits {
        upload: LimitChange::To(512),
        download: LimitChange::Keep,
    });
    let report = rig.report();
    assert_eq!((report.upload_kib, report.download_kib), (Some(512), None));
}

/// A device with `name` edited on both sides at once, settled: the copy's
/// name and the rig.
fn edited_on_both_sides(name: &str) -> (Rig, String) {
    let mut remote = FakeRemote::new();
    remote.client_write(&["Docs", name], b"first");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    rig.fs().write(&["Docs", name], b"from the device");
    rig.remote().client_write(&["Docs", name], b"from Hearth");
    rig.hint(&["Docs"]);
    for _ in 0..300 {
        if !rig.report().conflicts.is_empty() {
            break;
        }
        assert!(!rig.turn(), "the loop stopped");
    }
    rig.settle();
    let report = rig.report();
    assert_eq!(report.conflicts.len(), 1, "{}", report.render());
    (rig, report.conflicts[0].clone())
}

/// The copies this client made carry their original by node: also where
/// the copy's name holds only part of it, beside a file whose name is that
/// part.
#[test]
fn a_copy_made_here_names_its_original() {
    let long = format!("{}.txt", "x".repeat(240));
    for name in [
        "notes.txt",
        "N\u{f6}t\u{e9}s \u{65e5}\u{672c}.txt",
        long.as_str(),
    ] {
        let (mut rig, copy) = edited_on_both_sides(name);
        assert_eq!(
            rig.report().originals,
            vec![OriginalLine {
                copy,
                original: format!("Docs/{name}"),
            }]
        );
    }
    let (mut rig, copy) = edited_on_both_sides(&long);
    let (cut, _) = copy
        .trim_start_matches("Docs/")
        .split_once(" (conflict ")
        .unwrap();
    assert!(cut.len() < 240, "the name was not cut: {copy}");
    assert_eq!(rig.report().originals[0].original, format!("Docs/{long}"));
}

/// An original renamed since is found where it is; one that is gone is
/// not named. A copy renamed or removed has been settled, and leaves the
/// list though this client made it.
#[test]
fn a_copy_made_here_leaves_the_list_once_settled() {
    let (mut rig, copy) = edited_on_both_sides("notes.txt");
    rig.fs()
        .rename(&["Docs", "notes.txt"], &["Docs", "plan.txt"]);
    rig.hint(&["Docs"]);
    rig.settle();
    assert_eq!(rig.report().originals[0].original, "Docs/plan.txt");
    rig.remote().client_delete(&["Docs", "plan.txt"]);
    for _ in 0..300 {
        if rig.fs().read_file(&["Docs", "plan.txt"]).is_none() {
            break;
        }
        assert!(!rig.turn(), "the loop stopped");
    }
    rig.settle();
    assert_eq!(rig.report().originals, Vec::new());
    assert_eq!(rig.report().conflicts, vec![copy.clone()]);
    let name = copy.trim_start_matches("Docs/").to_owned();
    rig.fs()
        .rename(&["Docs", name.as_str()], &["Docs", "notes.txt"]);
    rig.hint(&["Docs"]);
    rig.settle();
    assert_eq!(rig.report().conflicts, Vec::<String>::new());
}

/// A copy set aside a second time is no longer the first conflict's: the
/// person gave it a plain name, another device took that name on Hearth
/// before the rename was there, and the engine set it aside again (R51),
/// where no original is known.
#[test]
fn a_copy_set_aside_again_does_not_name_the_first_original() {
    let (mut rig, copy) = edited_on_both_sides("a.txt");
    assert_eq!(rig.report().originals[0].original, "Docs/a.txt");
    let name = copy.trim_start_matches("Docs/").to_owned();
    rig.fs()
        .rename(&["Docs", name.as_str()], &["Docs", "b.txt"]);
    rig.remote()
        .client_write(&["Docs", "b.txt"], b"another device's");
    rig.hint(&["Docs"]);
    for _ in 0..300 {
        if !rig.report().conflicts.is_empty() {
            break;
        }
        assert!(!rig.turn(), "the loop stopped");
    }
    rig.settle();
    let report = rig.report();
    assert_eq!(report.conflicts.len(), 1, "{}", report.render());
    assert!(
        report.conflicts[0].starts_with("Docs/b (conflict "),
        "{}",
        report.render()
    );
    let records = rig.engine().conflict_copies().unwrap();
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[0].copy, records[1].copy);
    assert_eq!(report.originals, Vec::new());
}

/// An answer to a large removal is for the one that was shown: another
/// that waits by then is not let go, nor is one the answer does not name.
#[test]
fn an_answer_to_a_large_removal_is_for_the_one_shown() {
    let name = |i: usize| format!("f{i:03}.txt");
    let mut remote = FakeRemote::new();
    for i in 0..240 {
        remote.client_write(&["Docs", &name(i)], name(i).as_bytes());
    }
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    assert_eq!(rig.report().mass_change_token, None);
    let until = |rig: &mut Rig, done: &dyn Fn(&mut Rig) -> bool| {
        for _ in 0..3000 {
            if done(rig) {
                return;
            }
            assert!(!rig.turn(), "the loop stopped");
        }
        panic!("never: {}", rig.report().render());
    };
    let ask = |rig: &mut Rig, files: std::ops::Range<usize>| {
        for i in files {
            rig.fs().remove(&["Docs", &name(i)]);
        }
        rig.hint(&["Docs"]);
        until(rig, &|rig| rig.report().mass_change_token.is_some());
        assert_eq!(rig.state(), State::Stopped);
        rig.report().mass_change_token.unwrap()
    };
    let first = ask(&mut rig, 0..110);
    let kept = rig.ask(&Request::KeepMassChange { token: Some(first) });
    assert!(matches!(kept, Reply::Done { .. }), "{kept:?}");
    until(&mut rig, &|rig| rig.fs().user_files().len() == 240);
    rig.settle();

    let second = ask(&mut rig, 110..230);
    assert_ne!(first, second);
    for token in [Some(first), None] {
        for answer in [
            Request::ApproveMassChange { token },
            Request::KeepMassChange { token },
        ] {
            let reply = rig.ask(&answer);
            assert!(matches!(reply, Reply::Refused { .. }), "{reply:?}");
            assert_eq!(rig.report().mass_change_token, Some(second));
        }
    }
    assert_eq!(rig.remote().files().len(), 240);
    let let_go = rig.ask(&Request::ApproveMassChange {
        token: Some(second),
    });
    assert!(matches!(let_go, Reply::Done { .. }), "{let_go:?}");
    until(&mut rig, &|rig| rig.remote().files().len() == 120);
    rig.settle();
    // Nothing waits any more: said, and nothing done.
    assert_eq!(
        text(rig.ask(&Request::ApproveMassChange {
            token: Some(second)
        })),
        "nothing is waiting for approval"
    );
}

/// A conflict copy another device made arrives as a new file; it is
/// listed with the copies this client made, kept across a restart of the
/// host, and leaves the list when it leaves the device.
#[test]
fn a_conflict_copy_made_elsewhere_is_listed_here_until_it_is_gone() {
    let copy = "notes (conflict desktop, 2026-12-14 23.50.41).txt";
    let mut remote = FakeRemote::new();
    remote.client_write(&["notes.txt"], b"mine");
    remote.client_write(&[copy], b"theirs");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    assert_eq!(rig.report().conflicts, vec![copy.to_string()]);
    // Kept in the home: a new host on the same home lists it at once.
    let kept = Received::load(rig.home.dir());
    assert_eq!(
        kept.listed(rig.engine().store()).unwrap(),
        vec![copy.to_string()]
    );
    // Resolved on another device: removed there, then here.
    rig.remote().client_delete(&[copy]);
    // Hearth's change arrives through its wait: turns until it is here.
    for _ in 0..300 {
        if rig.fs().read_file(&[copy]).is_none() {
            break;
        }
        assert!(!rig.turn(), "the loop stopped");
    }
    rig.settle();
    assert_eq!(
        rig.fs().read_file(&[copy]),
        None,
        "{}",
        rig.report().render()
    );
    assert_eq!(rig.report().conflicts, Vec::<String>::new());
    assert_eq!(
        Received::load(rig.home.dir())
            .listed(rig.engine().store())
            .unwrap(),
        Vec::<String>::new()
    );
}

/// The review of 2026-12-15 (received conflict copies), finding 2 (a): a
/// copy renamed to resolve the conflict leaves the list.
#[test]
fn finding_2_a_received_copy_renamed_to_a_plain_name_leaves_the_list() {
    let copy = "notes (conflict desktop, 2026-12-14 23.50.41).txt";
    let mut remote = FakeRemote::new();
    remote.client_write(&[copy], b"theirs");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    assert_eq!(rig.report().conflicts, vec![copy.to_string()]);
    rig.fs().rename(&[copy], &["notes.txt"]);
    rig.hint_root();
    rig.settle();
    assert_eq!(
        rig.remote().files().get("notes.txt").map(Vec::as_slice),
        Some(&b"theirs"[..])
    );
    assert_eq!(rig.report().conflicts, Vec::<String>::new());
}

/// Finding 2 (b): a kept number that names an item with a plain name (a
/// database deleted by hand and made anew) lists nothing.
#[test]
fn finding_2_a_kept_number_naming_a_plain_file_lists_nothing() {
    let mut remote = FakeRemote::new();
    remote.client_write(&["plain.txt"], b"x");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    let mut nodes: Vec<u64> = rig
        .engine()
        .store()
        .all_nodes()
        .unwrap()
        .iter()
        .map(|n| n.0)
        .collect();
    nodes.sort_unstable();
    std::fs::write(
        rig.home.dir().join(crate::received::FILE),
        serde_json::to_vec(&nodes).unwrap(),
    )
    .unwrap();
    let kept = Received::load(rig.home.dir());
    assert_eq!(
        kept.listed(rig.engine().store()).unwrap(),
        Vec::<String>::new()
    );
}

/// Finding 3: a copy that arrives as a move (another device set a synced
/// file aside under a conflict copy's name) is listed.
#[test]
fn finding_3_a_copy_that_arrives_by_a_move_is_listed() {
    let copy = "plan (conflict desktop, 2026-12-14 23.50.41).txt";
    let mut remote = FakeRemote::new();
    remote.client_write(&["plan.txt"], b"older");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    assert_eq!(rig.report().conflicts, Vec::<String>::new());
    rig.remote().client_move(&["plan.txt"], &[copy]);
    for _ in 0..300 {
        if rig.fs().read_file(&[copy]).is_some() {
            break;
        }
        assert!(!rig.turn(), "the loop stopped");
    }
    rig.settle();
    assert_eq!(rig.report().conflicts, vec![copy.to_string()]);
}

/// Finding 4: copies already on the device when this version first runs
/// (no list kept yet) are found by the one read of the whole store.
#[test]
fn finding_4_copies_already_here_are_found_once() {
    let copy = "notes (conflict desktop, 2026-12-14 23.50.41).txt";
    let mut remote = FakeRemote::new();
    remote.client_write(&[copy], b"theirs");
    let mut rig = Rig::with(FakeFs::new(VolumeRules::LINUX), remote, |_| {});
    rig.settle();
    // As an older version would have left it: no list in the home.
    std::fs::remove_file(rig.home.dir().join(crate::received::FILE)).unwrap();
    let mut fresh = Received::load(rig.home.dir());
    assert!(fresh.needs_scan());
    fresh.scan(rig.engine().store()).unwrap();
    assert_eq!(
        fresh.listed(rig.engine().store()).unwrap(),
        vec![copy.to_string()]
    );
}
