//! The twelfth review (docs/reviews/2026-12-05-core-fixes-12.md): schema
//! 19 met by a database with counted operations in its journal, and a
//! migration that cannot finish.

#![warn(clippy::pedantic)]

use hearth_sync_core::engine::{Engine, Event};
use hearth_sync_core::names::{LocalPath, VolumeRules};
use hearth_sync_core::store::{Store, check_consistency};
use hearth_sync_core::testkit::{Fault, Settled, World, run_to_idle};
use hearth_sync_core::tree::OpKind;
use hearth_sync_store::SqliteStore;

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let p = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("hearth-sync-rc18-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("scratch folder");
        Scratch(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn to_v18(path: &std::path::Path) {
    let c = rusqlite::Connection::open(path).expect("opens");
    c.execute_batch("ALTER TABLE op DROP COLUMN counted_in; PRAGMA user_version = 18;")
        .expect("a version 18 database");
}

fn version(path: &std::path::Path) -> (i64, i64) {
    let c = rusqlite::Connection::open(path).expect("opens");
    let v: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("reads");
    let has: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('op') WHERE name = 'counted_in'",
            [],
            |r| r.get(0),
        )
        .expect("reads");
    (v, has)
}

/// Five removals in a share wait in the journal (refused 503), counted
/// (three replaced files of home were carried out before); the engine
/// stops; the database is put
/// back to version 18 (no `counted_in`). The next engine migrates it and
/// carries the five out: Hearth ends as the device, nothing listed, the
/// store consistent, the counts empty once quiet.
#[test]
// One scene in one place, as the review wrote it; `w`, `e` and their kin
// as the tests use them throughout.
#[allow(clippy::many_single_char_names)]
fn rc18_a_version_18_journal_with_counted_operations_runs_on() {
    let dir = Scratch::new("v18-journal");
    let path = dir.0.join("state.db");
    let mut w = World::new(18_101, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..12 {
        w.remote
            .client_write(&["Team", &format!("t{i:03}.txt")], b"t");
        w.remote.client_write(&["h", &format!("h{i:03}.txt")], b"h");
    }
    {
        let s = SqliteStore::open(&path).expect("opens");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 20_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
        for _ in 0..100 {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "delete_file".into(),
                503,
                "unavailable".into(),
            ));
        }
        for i in 0..5 {
            w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
        }
        for i in 0..3 {
            w.fs.write(&["h", &format!("h{i:03}.txt")], b"edited");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["h"])));
        let mut waiting = false;
        for _ in 0..5_000 {
            let ops = e.store().ops().expect("ok");
            if ops
                .iter()
                .filter(|o| o.kind == OpKind::DeleteRemote && o.attempt > 0)
                .count()
                == 5
            {
                waiting = true;
                break;
            }
            let out = e.step(&mut w.env()).expect("ok");
            if let hearth_sync_core::engine::StepOutcome::Idle { wake_at: Some(t) } = out {
                use hearth_sync_core::env::Clock;
                w.clock.set(t.max(w.clock.now_ns()));
            }
        }
        let ops = e.store().ops().expect("ok");
        println!(
            "RC18 M journal at the stop: {:?}",
            ops.iter()
                .map(|o| (o.kind, o.state, o.attempt, o.counted_in.clone()))
                .collect::<Vec<_>>()
        );
        assert!(waiting, "five removals wait");
        // (The engine no longer counts an operation in a mount: R1's guard
        // is gone, and `counted_in` is always empty. The column and its
        // migration are what this scene still holds.)
    }
    to_v18(&path);
    assert_eq!(version(&path), (18, 0));
    w.remote.faults.clear();
    let s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(version(&path), (19, 1));
    let ops = s.ops().expect("ok");
    println!(
        "RC18 M journal after the migration: {:?}",
        ops.iter()
            .map(|o| (o.kind, o.state, o.counted_in.clone()))
            .collect::<Vec<_>>()
    );
    assert!(!ops.is_empty() && ops.iter().all(|o| o.counted_in.is_none()));
    let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e, &mut w, 20_000).expect("ok");
    let obs = e.observe().expect("ok");
    println!(
        "RC18 M after the run: {r:?} problems {:?} counts {:?}",
        obs.problems
            .iter()
            .map(|p| (p.kind, p.path.clone()))
            .collect::<Vec<_>>(),
        e.store().mass_counts()
    );
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_eq!(obs.problems, Vec::new());
    assert_eq!(e.store().ops().expect("ok"), Vec::new());
    let c = check_consistency(e.store()).expect("ok");
    assert!(c.is_empty(), "{c:?}");
}

/// The migration to 19 cannot take the database (another connection holds
/// its write lock): the opening fails and leaves it at 18 with no column;
/// the next opening migrates it; a second opening changes nothing. And a
/// database at 18 that already has the column (a step half written, were
/// it not one transaction) migrates too.
#[test]
fn rc18_a_migration_to_19_that_cannot_finish_leaves_18() {
    let dir = Scratch::new("v18-locked");
    let path = dir.0.join("state.db");
    {
        let mut w = World::new(18_102, VolumeRules::LINUX);
        w.remote.client_write(&["a.txt"], b"a");
        let s = SqliteStore::open(&path).expect("opens");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    }
    to_v18(&path);
    let lock = rusqlite::Connection::open(&path).expect("opens");
    lock.execute_batch("BEGIN IMMEDIATE;").expect("locks");
    let r = SqliteStore::open(&path);
    println!("RC18 M2 locked opening: {:?}", r.as_ref().err());
    assert!(r.is_err(), "migrated past a held write lock");
    lock.execute_batch("ROLLBACK;").expect("unlocks");
    drop(lock);
    assert_eq!(version(&path), (18, 0), "a failed step left a trace");
    drop(SqliteStore::open(&path).expect("migrates"));
    assert_eq!(version(&path), (19, 1));
    drop(SqliteStore::open(&path).expect("reopens"));
    assert_eq!(version(&path), (19, 1));
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("PRAGMA user_version = 18;")
            .expect("18 with the column");
    }
    drop(SqliteStore::open(&path).expect("migrates with the column there"));
    assert_eq!(version(&path), (19, 1));
}
