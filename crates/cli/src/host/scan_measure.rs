//! What the walk of a large tree costs on a real disk with the real state
//! database, and what held items cost while other work goes on. Run by
//! hand and by the workflow that asks for it; it prints `FIGURE` lines and
//! asserts only that the work was done, since a time measured on a shared
//! machine proves nothing in a test.
//!
//! `SCAN_FILES` sets how many files the tree has (100,000 unless set), ten
//! to a folder.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use hearth_sync_core::engine::StepOutcome;
use hearth_sync_core::names::LocalPath;
use hearth_sync_core::testkit::{FakeRemote, SeededRandom};

use super::*;

/// What steps up to the next long rest took.
struct Ran {
    took: Duration,
    steps: u32,
    longest: Duration,
}

struct Bench {
    engine: Engine<SqliteStore>,
    disk: SystemFs,
    hearth: FakeRemote,
    clock: SystemClock,
    random: SeededRandom,
    order: SeededRandom,
}

impl Bench {
    /// Steps until the engine rests for longer than a few seconds; the
    /// short rests (a quiet period) are slept, and not counted.
    fn run(&mut self) -> Ran {
        let mut ran = Ran {
            took: Duration::ZERO,
            steps: 0,
            longest: Duration::ZERO,
        };
        loop {
            let began = Instant::now();
            let out = self
                .engine
                .step(&mut Env {
                    fs: &mut self.disk,
                    remote: &mut self.hearth,
                    clock: &self.clock,
                    random: &mut self.random,
                    scheduler: &mut self.order,
                })
                .expect("no failure of the database");
            let took = began.elapsed();
            ran.took += took;
            ran.steps += 1;
            ran.longest = ran.longest.max(took);
            match out {
                StepOutcome::Worked => {}
                StepOutcome::Paused(why) => panic!("paused: {why:?}"),
                StepOutcome::Idle { wake_at } => {
                    let wait = wake_at.map_or(i64::MAX, |t| t - self.clock.now_ns());
                    if wait > 5_000_000_000 {
                        return ran;
                    }
                    std::thread::sleep(Duration::from_nanos(wait.max(0).unsigned_abs()));
                }
            }
        }
    }
}

fn figure(what: &str, ran: &Ran) {
    let each = ran.took / ran.steps.max(1);
    eprintln!(
        "FIGURE {what}: {:?} in {} steps ({each:?} a step, the longest {:?})",
        ran.took, ran.steps, ran.longest
    );
}

fn folder(root: &Path, i: usize) -> std::path::PathBuf {
    root.join(format!("part{}/folder{i}", i / 100))
}

/// 500 new files in a new folder, hinted as a watcher would.
fn upload(b: &mut Bench, root: &Path, name: &str, what: &str) {
    fs::create_dir(root.join(name)).unwrap();
    for k in 0..500 {
        fs::write(root.join(format!("{name}/n{k}.txt")), format!("{name} {k}")).unwrap();
    }
    for hint in [LocalPath::root(), LocalPath::from_strs(&[name])] {
        b.engine.notify(Event::FolderChanged(hint));
    }
    figure(what, &b.run());
}

#[test]
#[ignore = "a measurement, run by hand"]
fn what_a_walk_and_held_deletes_cost_on_a_large_tree() {
    let files: usize = std::env::var("SCAN_FILES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(100_000);
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("root");
    for i in 0..files / 10 {
        let dir = folder(&root, i);
        fs::create_dir_all(&dir).unwrap();
        for k in 0..10 {
            fs::write(dir.join(format!("f{k}.txt")), format!("{i} {k}")).unwrap();
        }
    }
    let mut config = Config::recommended("Bench", probe_root(&root).unwrap());
    config.missing_confirm_s = 1;
    config.confirm_scan_gap_s = 0;
    let store = SqliteStore::open(&scratch.path().join("state.db")).unwrap();
    let mut b = Bench {
        engine: Engine::new(store, config).unwrap(),
        disk: SystemFs::new(&root).unwrap(),
        hearth: FakeRemote::new(),
        clock: SystemClock::new(),
        random: SeededRandom(1),
        order: SeededRandom(2),
    };
    b.engine.notify(Event::OnlyAFullScanConfirms);
    figure(&format!("the first sync of {files} files"), &b.run());
    assert_eq!(b.hearth.files().len(), files);

    b.engine.notify(Event::WatcherOverflow);
    figure("a walk of everything, nothing changed", &b.run());

    fs::remove_file(folder(&root, 0).join("f0.txt")).unwrap();
    b.engine.notify(Event::WatcherOverflow);
    figure("one delete, with the walk that confirms it", &b.run());
    assert_eq!(b.hearth.files().len(), files - 1);

    upload(&mut b, &root, "before", "500 uploads with nothing held");
    let there = files - 1 + 500;
    assert_eq!(b.hearth.files().len(), there);

    // Held: a folder nobody may read, and a tenth of the files gone.
    let closed = root.join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&closed).is_ok() {
        eprintln!("FIGURE held deletes: not measured, this account may read everything");
        return;
    }
    let mut gone = 0;
    for i in 0..files / 100 {
        for entry in fs::read_dir(folder(&root, i)).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
            gone += 1;
        }
    }
    b.engine.notify(Event::WatcherOverflow);
    let what = format!("the walk that ends in {gone} files held");
    figure(&what, &b.run());
    assert_eq!(b.hearth.files().len(), there, "nothing deleted");
    let what = format!("500 uploads with {gone} files held");
    upload(&mut b, &root, "after", &what);
    assert_eq!(b.hearth.files().len(), there + 500);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
}
