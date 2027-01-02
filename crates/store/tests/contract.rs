//! The SQLite store against the core's store contract: the same suite the
//! in-memory store passes, random batches compared with it, injected
//! failures at every write point, a file that survives reopening, the
//! migrations, and a whole engine run on SQLite.

// Clippy's pedantic group is on for this crate (AGENTS.md; review finding
// 15). It moves into the workspace's lint table once every crate is clean.
#![warn(clippy::pedantic)]

use std::fmt::Write as _;

use hearth_sync_core::engine::Engine;
use hearth_sync_core::ids::{MountId, NodeId};
use hearth_sync_core::names::VolumeRules;
use hearth_sync_core::store::conformance;
use hearth_sync_core::store::{MetaKey, Store, StoreError, Write, check_consistency};
use hearth_sync_core::testkit::{Settled, World, run_to_idle};
use hearth_sync_core::tree::OpKind;
use hearth_sync_store::SqliteStore;

fn mem() -> SqliteStore {
    SqliteStore::open_in_memory().expect("opens")
}

#[test]
fn round_trips_every_row() {
    conformance::round_trips_every_row(&mem);
}

#[test]
fn journal_reads_agree_with_the_whole_journal() {
    conformance::journal_reads_agree_with_the_whole_journal(&mem, 0..200);
}

#[test]
fn constraints_refuse_whole_batches() {
    conformance::constraints_refuse_whole_batches(&mem);
}

#[test]
fn removing_a_node_cascades() {
    conformance::removing_a_node_cascades(&mem);
}

#[test]
fn injected_failures_at_every_write_point_change_nothing() {
    conformance::injected_failures_at_every_write_point(&mem);
}

#[test]
fn agrees_with_the_in_memory_store_on_random_batches() {
    // 200 seeds of 40 batches each locally; more in CI.
    let seeds: u64 = std::env::var("STORE_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    conformance::agrees_with_the_reference_on_random_batches(&mem, 0..seeds);
}

/// A scratch folder for database files, removed afterwards.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        // Under the target folder (`CARGO_TARGET_TMPDIR`), never the system's
        // temporary folder, which is memory on the build server (note 40).
        let p = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("hearth-sync-store-{name}-{}", std::process::id()));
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

#[test]
fn a_file_database_survives_reopening() {
    let dir = Scratch::new("reopen");
    let path = dir.0.join("state.db");
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        assert_eq!(s.schema_version().expect("ok"), 21);
        s.apply(vec![Write::PutMeta(MetaKey::InstanceId, "x".into())])
            .expect("applies");
    }
    let s = SqliteStore::open(&path).expect("reopens");
    assert_eq!(
        s.meta(MetaKey::InstanceId).expect("ok").as_deref(),
        Some("x")
    );
}

#[test]
fn a_database_from_a_newer_engine_is_refused() {
    let dir = Scratch::new("newer");
    let path = dir.0.join("state.db");
    drop(SqliteStore::open(&path).expect("opens"));
    {
        let c = rusqlite_set_version(&path, 99);
        assert!(c);
    }
    match SqliteStore::open(&path) {
        Err(StoreError::Corrupt(m)) => assert!(m.contains("newer")),
        Err(e) => panic!("{e:?}"),
        Ok(_) => panic!("a newer schema must be refused"),
    }
}

/// A database written by schema version 1 is brought to the current
/// version with its rows kept: a mount's owner is empty until the mounts
/// are read again, no base is marked as trashed on Hearth (the side that
/// proves nothing, R37), and there is no pending folder listing; the old
/// mass-change guard's tables (versions 3 to 19) are made and dropped on
/// the way (version 20).
#[test]
fn a_version_1_database_migrates_to_the_current_version() {
    let dir = Scratch::new("migrate-1-2");
    let path = dir.0.join("state.db");
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(&format!(
            "{} PRAGMA user_version = 1;
             INSERT INTO mount VALUES ('home', 0, 'home:1', 'e1', '100', 1, x'', 31, 1, 1, 0, 1,
                                       'c1', NULL, NULL, NULL, NULL, 1, 4);
             INSERT INTO node VALUES (1, 'home');
             INSERT INTO node VALUES (2, 'home');
             INSERT INTO synced VALUES (2, 1, 'a.txt', 0, 3, NULL, 't1', 7, x'00000000000000000000000000000009', 5, 0);
             INSERT INTO held VALUES (3, x'612e747874', x'2e68656172746873796e630068656c6400312d612e747874', NULL, 3, 1, 0, 'home', 9);
             INSERT INTO meta VALUES ('next_held', '4');
             INSERT INTO meta VALUES ('last_purge', '8');",
            hearth_sync_store::schema_v1_for_tests()
        ))
        .expect("a version 1 database");
    }
    let s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    let mounts = s.mounts().expect("ok");
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].owner, "");
    assert_eq!(mounts[0].owner_name, "");
    assert_eq!(mounts[0].caught_up_round, 4);
    let base = s
        .node(hearth_sync_core::ids::NodeId(2))
        .expect("ok")
        .and_then(|r| r.synced)
        .expect("the base is kept");
    assert_eq!(base.name, "a.txt");
    assert_eq!(base.trashed, None);
    assert_eq!(
        s.synced_trashed().expect("ok"),
        [] as [hearth_sync_core::ids::NodeId; 0]
    );
    assert_eq!(
        s.folder_lists().expect("ok"),
        [] as [hearth_sync_core::tree::FolderListRow; 0]
    );
    assert!(
        !has_table(&path, "mass_count"),
        "the old guard's table is gone"
    );
    // Version 5 (R52): the holding area's row is a recovered file's, at
    // the place it had and with its original path; no basis, no reason
    // survives (findings 4, 12: a basis from version 1's mount flag is
    // gone with the table). Its id counter carries over; the trimming
    // time goes.
    let rec = s.recovered().expect("ok");
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0].id.0, 3);
    assert_eq!(rec[0].original.display(), "a.txt");
    assert_eq!(rec[0].place.display(), ".hearthsync/held/1-a.txt");
    assert_eq!(rec[0].size, 3);
    assert_eq!(
        s.meta(MetaKey::NextRecovered).expect("ok").as_deref(),
        Some("4")
    );
    // A second opening changes nothing.
    drop(s);
    let s = SqliteStore::open(&path).expect("reopens");
    assert_eq!(s.schema_version().expect("ok"), 21);
}

/// A database of schema version 6 (no `SwapRemote` yet: the step aside
/// was a plain move) is brought to version 7 with its operations kept and
/// the members' table empty and usable (R53).
#[test]
fn a_version_6_database_migrates_with_no_swap_members() {
    use hearth_sync_core::ids::OpId;
    use hearth_sync_core::tree::{OpRow, OpState, SwapAt, SwapMemberRow, SwapStep};
    let dir = Scratch::new("migrate-6-7");
    let path = dir.0.join("state.db");
    let op = OpRow {
        id: OpId(3),
        kind: OpKind::MoveRemote,
        node: NodeId(7),
        state: OpState::Planned,
        attempt: 0,
        next_try_ns: None,
        condition: None,
        target_parent: None,
        target_name: Some("x".into()),
        expect_hash: None,
        created_ns: 1,
        sent_mtime_us: None,
    };
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutNode(NodeId(7), MountId("home".into())),
            Write::PutOp(op.clone()),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        add_v19_tables(&c);
        c.execute_batch(
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; ALTER TABLE mass_count DROP COLUMN quiet_wall; DROP TABLE swap_member; PRAGMA user_version = 6;",
        )
            .expect("a version 6 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    assert_eq!(s.ops().expect("ok"), vec![op]);
    assert_eq!(
        s.swap_members(OpId(3)).expect("ok"),
        [] as [hearth_sync_core::tree::SwapMemberRow; 0]
    );
    let m = SwapMemberRow {
        op: OpId(3),
        ord: 0,
        node: NodeId(7),
        step: SwapStep::Move,
        from_parent: None,
        from_name: Some("y".into()),
        to_parent: None,
        to_name: "x".into(),
        condition: None,
        at: SwapAt::From,
        verify: false,
    };
    s.apply(vec![Write::PutSwapMember(m.clone())])
        .expect("the new table is there");
    assert_eq!(s.swap_members(OpId(3)).expect("ok"), vec![m]);
}

/// The tables and the column schema 19 had and schema 20 dropped (the
/// old mass-change guard's counts and items, the person's Remove of an
/// item listed `no_trash`, an operation's count), made again in a
/// database of the current schema exactly as version 19 had them, so a
/// test can turn it into a database of any earlier version by the same
/// steps backwards as before.
fn add_v19_tables(c: &rusqlite::Connection) {
    c.execute_batch(
        "CREATE TABLE mass_count(
             mount TEXT NOT NULL,
             side INTEGER NOT NULL,
             count INTEGER NOT NULL,
             examples BLOB NOT NULL,
             quiet_boot TEXT,
             quiet_mono INTEGER,
             quiet_ns INTEGER,
             quiet_wall INTEGER,
             PRIMARY KEY(mount, side)
         ) WITHOUT ROWID;
         CREATE TABLE mass_counted(
             mount TEXT NOT NULL,
             side INTEGER NOT NULL,
             node INTEGER NOT NULL,
             approved INTEGER NOT NULL DEFAULT 0,
             kind INTEGER,
             shown INTEGER,
             place TEXT,
             PRIMARY KEY(mount, side, node)
         ) WITHOUT ROWID;
         CREATE INDEX mass_counted_approved ON mass_counted(node) WHERE approved = 1;
         CREATE INDEX mass_counted_place ON mass_counted(mount, side, place) WHERE approved = 0;
         CREATE TABLE removal_approval(
             node INTEGER PRIMARY KEY REFERENCES node(id),
             hash BLOB NOT NULL
         ) WITHOUT ROWID;
         ALTER TABLE op ADD COLUMN counted_in TEXT;",
    )
    .expect("the tables of version 19");
}

/// Whether the database at `path` has a table of this name.
fn has_table(path: &std::path::Path, name: &str) -> bool {
    let c = rusqlite::Connection::open(path).expect("opens");
    c.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .expect("reads")
        > 0
}

/// Whether the operation table has the column `counted_in` (versions 19
/// and before).
fn has_counted_in(path: &std::path::Path) -> bool {
    let c = rusqlite::Connection::open(path).expect("opens");
    c.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('op') WHERE name = 'counted_in'",
        [],
        |r| r.get::<_, i64>(0),
    )
    .expect("reads")
        > 0
}

/// Every version that had the old guard's rows (3 to 19), each made from
/// a database of today by the steps backwards that version's own test
/// used, with a count, an item, a person's Remove and an operation's
/// count in it as far as that version had them: each migrates to the
/// current schema with every other row kept and the guard's tables and
/// column gone (version 20). A second opening changes nothing.
#[test]
// One table of versions and the one loop over it, kept together.
#[allow(clippy::too_many_lines)]
fn every_version_with_the_old_guards_rows_migrates_with_them_gone() {
    use hearth_sync_core::ids::OpId;
    use hearth_sync_core::tree::{OpRow, OpState};
    // (version, the steps from version 19 back to it, the rows it holds)
    let versions: [(i64, &str, &str); 9] = [
        (
            3,
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; \
             ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; \
             ALTER TABLE mass_count DROP COLUMN quiet_wall; ALTER TABLE mass_count ADD COLUMN total INTEGER; \
             DROP TABLE mass_counted; DROP TABLE recovered; DROP TABLE removal_approval; DROP TABLE swap_member; \
             ALTER TABLE op DROP COLUMN counted_in; \
             CREATE TABLE held(id INTEGER PRIMARY KEY, original BLOB NOT NULL, held BLOB NOT NULL, hash BLOB, \
                 size INTEGER NOT NULL, reason INTEGER NOT NULL, basis INTEGER NOT NULL, mount TEXT NOT NULL, \
                 at_ns INTEGER NOT NULL);",
            "INSERT INTO mass_count(mount, side, count, total, examples) VALUES ('home', 0, 12, NULL, x'');",
        ),
        (
            5,
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; \
             ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; \
             ALTER TABLE mass_count DROP COLUMN quiet_wall; ALTER TABLE mass_count ADD COLUMN total INTEGER; \
             DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
             DROP INDEX mass_counted_approved; ALTER TABLE mass_counted DROP COLUMN approved; \
             ALTER TABLE mass_counted DROP COLUMN kind; ALTER TABLE mass_counted DROP COLUMN shown; \
             DROP TABLE swap_member; DROP TABLE removal_approval; ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO mass_counted(mount, side, node) VALUES ('home', 0, 7);",
        ),
        (
            7,
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; \
             ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; \
             ALTER TABLE mass_count DROP COLUMN quiet_wall; ALTER TABLE mass_count ADD COLUMN total INTEGER; \
             DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
             DROP INDEX mass_counted_approved; ALTER TABLE mass_counted DROP COLUMN approved; \
             ALTER TABLE mass_counted DROP COLUMN kind; ALTER TABLE mass_counted DROP COLUMN shown; \
             ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO removal_approval(node, hash) VALUES (7, x'01');",
        ),
        (
            13,
            "DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
              DROP INDEX mass_counted_approved; ALTER TABLE mass_counted DROP COLUMN approved; \
              ALTER TABLE mass_counted DROP COLUMN kind; ALTER TABLE mass_counted DROP COLUMN shown; \
              ALTER TABLE mass_count ADD COLUMN total INTEGER; ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO mass_counted(mount, side, node) VALUES ('home', 1, 7);",
        ),
        (
            14,
            "DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
              ALTER TABLE mass_counted DROP COLUMN shown; ALTER TABLE mass_count ADD COLUMN total INTEGER; \
              ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO mass_counted(mount, side, node, approved, kind) VALUES ('home', 0, 7, 1, 3);",
        ),
        (
            15,
            "DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
              ALTER TABLE mass_count ADD COLUMN total INTEGER; ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO mass_count(mount, side, count, examples, total) VALUES ('home', 0, 51, x'', 1000);",
        ),
        (
            17,
            "DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
              ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO mass_counted(mount, side, node, kind) VALUES ('home', 0, 7, 3);",
        ),
        (
            18,
            "ALTER TABLE op DROP COLUMN counted_in;",
            "INSERT INTO mass_counted(mount, side, node, kind, place) VALUES ('home', 0, 7, 3, 'd/a.txt');",
        ),
        (
            19,
            "",
            "INSERT INTO mass_count(mount, side, count, examples, quiet_boot, quiet_mono, quiet_ns, quiet_wall) \
              VALUES ('home', 1, 30, x'', 'boot-1', 5, 6, 7); \
          INSERT INTO removal_approval(node, hash) VALUES (7, x'02'); \
          UPDATE op SET counted_in = 'home';",
        ),
    ];
    let op = OpRow {
        id: OpId(3),
        kind: OpKind::DeleteRemote,
        node: NodeId(7),
        state: OpState::Planned,
        attempt: 0,
        next_try_ns: None,
        condition: None,
        target_parent: None,
        target_name: None,
        expect_hash: None,
        created_ns: 1,
        sent_mtime_us: None,
    };
    for (version, back, rows) in versions {
        let dir = Scratch::new(&format!("migrate-guard-{version}"));
        let path = dir.0.join("state.db");
        let kept = {
            let mut s = SqliteStore::open(&path).expect("opens");
            s.apply(vec![
                Write::PutNode(NodeId(7), MountId("home".into())),
                Write::PutOp(op.clone()),
            ])
            .expect("applies");
            conformance::dump(&s)
        };
        {
            let c = rusqlite::Connection::open(&path).expect("opens");
            add_v19_tables(&c);
            c.execute_batch(&format!("{back} {rows} PRAGMA user_version = {version};"))
                .unwrap_or_else(|e| panic!("a version {version} database: {e}"));
        }
        for opening in ["migrates", "reopens"] {
            let s =
                SqliteStore::open(&path).unwrap_or_else(|e| panic!("{version} {opening}: {e:?}"));
            assert_eq!(s.schema_version().expect("ok"), 21, "{version} {opening}");
            assert_eq!(
                conformance::dump(&s),
                kept,
                "{version} {opening}: every other row kept"
            );
            for table in ["mass_count", "mass_counted", "removal_approval"] {
                assert!(
                    !has_table(&path, table),
                    "{version} {opening}: {table} is gone"
                );
            }
            assert!(
                !has_counted_in(&path),
                "{version} {opening}: op.counted_in is gone"
            );
        }
    }
}

/// Version 19 to 20: the codes of the computer's trash leave the stored
/// numbers. An operation on its way into the computer's trash (state 7)
/// becomes `Swapped`, so its step examines the synced content again and
/// removes it; the two states after it (`Restoring`, `Interrupted`) move
/// down by one. A listing `no_trash` (kind 20) is dropped and every node
/// planned again once; the kinds after it move down by one. Nothing else
/// changes.
#[test]
fn a_version_19_database_migrates_with_the_trash_codes_gone() {
    use hearth_sync_core::ids::OpId;
    use hearth_sync_core::tree::{OpState, ProblemKind, Subject};
    let dir = Scratch::new("migrate-19-20");
    let path = dir.0.join("state.db");
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        let mut b = Vec::new();
        for n in 1..=5 {
            b.push(Write::PutNode(NodeId(n), MountId("home".into())));
        }
        s.apply(b).expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        add_v19_tables(&c);
        // Operations in the old states 7 (to the computer's trash), 8
        // (restoring) and 9 (interrupted); listings of the old kinds 19
        // (no space), 20 (no trash) and 21 (another volume), each by node.
        // (Writing into a String cannot fail.)
        let mut sql = String::new();
        for (id, state) in [(1, 7), (2, 8), (3, 9), (4, 4)] {
            let _ = write!(
                sql,
                "INSERT INTO op(id, kind, node, state, attempt, created_ns) VALUES ({id}, 4, {id}, {state}, 0, 1);"
            );
        }
        for (node, kind) in [(1_u64, 19), (2, 20), (3, 21)] {
            let subject = node.to_be_bytes().iter().fold(String::new(), |mut hex, b| {
                let _ = write!(hex, "{b:02x}");
                hex
            });
            let _ = write!(
                sql,
                "INSERT INTO problem VALUES (0, x'{subject}', {kind}, 'r', 1, 1, 1);"
            );
        }
        c.execute_batch(&format!(
            "{sql} DELETE FROM dirty; PRAGMA user_version = 19;"
        ))
        .expect("a version 19 database");
    }
    let s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    let states: Vec<_> = s
        .ops()
        .expect("ok")
        .iter()
        .map(|o| (o.id, o.state))
        .collect();
    assert_eq!(
        states,
        vec![
            (OpId(1), OpState::Swapped),
            (OpId(2), OpState::Restoring),
            (OpId(3), OpState::Interrupted),
            (OpId(4), OpState::Swapped),
        ]
    );
    let kinds: Vec<_> = s
        .problems()
        .expect("ok")
        .iter()
        .map(|p| (p.subject.clone(), p.kind))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (Subject::Node(NodeId(1)), ProblemKind::NoSpace),
            (Subject::Node(NodeId(3)), ProblemKind::OtherVolume),
        ]
    );
    assert_eq!(
        s.dirty(None, 10).expect("ok"),
        (1..=5).map(NodeId).collect::<Vec<_>>(),
        "every node planned again once, for the listing that was dropped"
    );
}

/// Sets `user_version` through a second connection (as a newer engine
/// would have left it).
fn rusqlite_set_version(path: &std::path::Path, v: i64) -> bool {
    let c = rusqlite::Connection::open(path).expect("opens");
    c.execute_batch(&format!("PRAGMA user_version = {v}"))
        .is_ok()
}

#[test]
fn a_whole_engine_run_on_sqlite_converges() {
    let mut w = World::new(1, VolumeRules::LINUX);
    w.remote.client_write(&["a", "b.txt"], b"from hearth");
    w.fs.write(&["c", "d.txt"], b"from the disk");
    let mut e = Engine::new(mem(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_eq!(
        check_consistency(e.store()).expect("ok"),
        [] as [std::string::String; 0]
    );
}

/// Version 8 to 9 (E36): a local picture of version 8 has no birth time
/// and reads back with none; a picture written after the migration keeps
/// the one the disk gave.
#[test]
fn a_version_8_database_migrates_with_its_birth_times_unread() {
    use hearth_sync_core::ids::{FileId, Kind};
    use hearth_sync_core::names::{LocalName, NameKey};
    use hearth_sync_core::tree::LocalRow;
    let dir = Scratch::new("migrate-8-9");
    let path = dir.0.join("state.db");
    let row = |birth_ns| LocalRow {
        node: NodeId(1),
        parent: None,
        name: LocalName(Vec::new()),
        key: NameKey(String::new()),
        kind: Kind::Folder,
        file_id: FileId { volume: 1, id: 1 },
        size: 0,
        mtime_ns: 1,
        ctime_ns: 1,
        exec: false,
        hash: None,
        birth_ns,
    };
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutNode(NodeId(1), MountId("home".into())),
            Write::PutLocal(row(None)),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("ALTER TABLE local DROP COLUMN birth_ns; PRAGMA user_version = 8;")
            .expect("a version 8 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    let read = |s: &SqliteStore| s.node(NodeId(1)).expect("ok").and_then(|r| r.local);
    assert_eq!(read(&s), Some(row(None)));
    s.apply(vec![Write::PutLocal(row(Some(1_795_000_000_000_000_000)))])
        .expect("applies");
    assert_eq!(read(&s), Some(row(Some(1_795_000_000_000_000_000))));
}

/// Schema 11 (docs/performance.md, 2026-11-29): a database of version 10
/// gains the indexes of the reads every step makes and keeps its rows;
/// the departed entries are read through their new index.
#[test]
fn a_version_10_database_migrates_with_its_rows_and_new_indexes() {
    let dir = Scratch::new("migrate-10-11");
    let path = dir.0.join("state.db");
    let rows = {
        let s = SqliteStore::open(&path).expect("opens");
        let mut w = World::new(3, VolumeRules::LINUX);
        w.remote.client_write(&["d", "f"], b"x");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
        let s = e.into_store();
        assert_ne!(s.all_nodes().expect("ok"), Vec::new(), "the run made rows");
        conformance::dump(&s)
    };
    let index_names = |c: &rusqlite::Connection| -> Vec<(String, String)> {
        let mut st = c
            .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL ORDER BY name")
            .expect("reads");
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("reads")
            .map(|r| r.expect("a row"))
            .collect()
    };
    let before = {
        let c = rusqlite::Connection::open(&path).expect("opens");
        let current = index_names(&c);
        c.execute_batch(
            "DROP INDEX op_retry; DROP INDEX op_runnable; DROP INDEX op_state; DROP INDEX dirty_ready;
             DROP INDEX remote_departed;
             CREATE INDEX remote_departed ON remote(departed) WHERE departed IS NOT NULL;
             PRAGMA user_version = 10;",
        )
        .expect("a version 10 database");
        assert_ne!(index_names(&c), current, "the test made an older database");
        current
    };
    let s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    let c = rusqlite::Connection::open(&path).expect("opens");
    assert_eq!(index_names(&c), before, "the indexes of a new database");
    assert_eq!(conformance::dump(&s), rows, "every row kept");
}

/// Schema 12 (review 2026-11-29 finding 5): a database of version 11
/// keeps its remote pictures, each read as set by the feed (a marker at
/// its number applies to it, as before); a picture written after the
/// migration keeps the reading that set it.
#[test]
fn a_version_11_database_migrates_with_its_remote_pictures_from_the_feed() {
    use hearth_sync_core::tree::RowSource;
    let dir = Scratch::new("migrate-11-12");
    let path = dir.0.join("state.db");
    let rows = {
        let s = SqliteStore::open(&path).expect("opens");
        let mut w = World::new(3, VolumeRules::LINUX);
        w.remote.client_write(&["d", "f"], b"x");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
        let s = e.into_store();
        assert!(
            s.all_nodes()
                .expect("ok")
                .iter()
                .filter_map(|n| s.node(*n).expect("ok").and_then(|r| r.remote))
                .any(|r| r.source != RowSource::Feed),
            "the run set pictures from more than the feed"
        );
        conformance::dump(&s)
    };
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("ALTER TABLE remote DROP COLUMN source; PRAGMA user_version = 11;")
            .expect("a version 11 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    let pictures = |s: &SqliteStore| -> Vec<_> {
        s.all_nodes()
            .expect("ok")
            .iter()
            .filter_map(|n| s.node(*n).expect("ok").and_then(|r| r.remote))
            .collect()
    };
    let feed = |mut d: String| {
        for from in ["Listing", "Answer"] {
            d = d.replace(&format!("source: {from}"), "source: Feed");
        }
        d
    };
    assert_eq!(
        conformance::dump(&s),
        feed(rows),
        "every row kept, from the feed"
    );
    let mut one = pictures(&s).remove(0);
    one.source = RowSource::Listing;
    s.apply(vec![Write::PutRemote(one.clone())])
        .expect("applies");
    assert!(pictures(&s).contains(&one));
}

/// Schema 13 (review 2026-11-29 delta, F6): a database of version 12
/// keeps its bases, none marked removed by itself (the reading R8 had
/// before); a base written after the migration keeps its mark.
#[test]
fn a_version_12_database_migrates_with_its_bases_unmarked() {
    let dir = Scratch::new("migrate-12-13");
    let path = dir.0.join("state.db");
    let rows = {
        let s = SqliteStore::open(&path).expect("opens");
        let mut w = World::new(4, VolumeRules::LINUX);
        w.remote.client_write(&["d", "f"], b"x");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
        conformance::dump(&e.into_store())
    };
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("ALTER TABLE synced DROP COLUMN removed_alone; PRAGMA user_version = 12;")
            .expect("a version 12 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    assert_eq!(conformance::dump(&s), rows, "every row kept, unmarked");
    let mut base = s
        .all_nodes()
        .expect("ok")
        .iter()
        .find_map(|n| s.node(*n).expect("ok").and_then(|r| r.synced))
        .expect("a base");
    base.removed_alone = true;
    s.apply(vec![Write::PutSynced(base.clone())])
        .expect("applies");
    assert_eq!(
        s.node(base.node).expect("ok").and_then(|r| r.synced),
        Some(base)
    );
}

/// Schema 10 (review note 22): a database of version 9 keeps the upload
/// session tag its sessions were started under, taken from its root
/// marker as version 9 took it, so a session begun before the upgrade is
/// still aborted under its own id. One without a marker gets none (its
/// engine draws one at its next start).
#[test]
fn a_version_9_database_migrates_with_its_session_tag() {
    for (name, marker) in [
        ("migrate-9-10", Some("0123456789abcdef0123456789abcdef")),
        ("migrate-9-10-none", None),
    ] {
        let dir = Scratch::new(name);
        let path = dir.0.join("state.db");
        {
            let mut s = SqliteStore::open(&path).expect("opens");
            if let Some(m) = marker {
                s.apply(vec![Write::PutMeta(MetaKey::RootMarker, m.into())])
                    .expect("applies");
            }
        }
        {
            let c = rusqlite::Connection::open(&path).expect("opens");
            c.execute_batch("DELETE FROM meta WHERE key = 'session_tag'; PRAGMA user_version = 9;")
                .expect("a version 9 database");
        }
        let s = SqliteStore::open(&path).expect("migrates");
        assert_eq!(s.schema_version().expect("ok"), 21);
        assert_eq!(
            s.meta(MetaKey::SessionTag).expect("ok").as_deref(),
            marker.map(|_| "0123456789abcdef"),
            "{name}"
        );
        assert_eq!(s.meta(MetaKey::RootMarker).expect("ok").as_deref(), marker);
    }
}

/// Review note 37: a mount whose listing has no generation is not a row
/// this engine wrote (`put_mount` writes it with every listing): it is
/// read as corrupt, never as generation 0.
#[test]
fn a_listing_without_its_generation_is_a_corrupt_row() {
    let dir = Scratch::new("listing-generation");
    let path = dir.0.join("state.db");
    {
        let mut w = World::new(2, VolumeRules::LINUX);
        w.remote.client_write(&["a.txt"], b"a");
        let s = SqliteStore::open(&path).expect("opens");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("UPDATE mount SET listing_reason = 0, listing_generation = NULL;")
            .expect("a damaged row");
    }
    let s = SqliteStore::open(&path).expect("opens");
    assert!(
        matches!(s.mounts(), Err(StoreError::Corrupt(_))),
        "{:?}",
        s.mounts()
    );
}

/// Schema 17 (the volume probe, docs/sync.md 3.8): no table changes. A
/// database of version 15 (or 16) keeps every row and holds no volume
/// facts; its next engine start records the facts of that start, and the
/// start after compares them. An engine of schema 16 or older refuses a
/// database of 17 (`migrate`: "from a newer engine"), so no older engine
/// syncs a root whose stored facts it would neither check nor keep.
#[test]
fn a_version_15_database_migrates_and_its_next_start_records_the_volume_facts() {
    let dir = Scratch::new("migrate-15-17");
    let path = dir.0.join("state.db");
    let mut w = World::new(5, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"a");
    {
        let s = SqliteStore::open(&path).expect("opens");
        let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
        let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
        assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("DELETE FROM meta WHERE key = 'volume_facts'; PRAGMA user_version = 15;")
            .expect("a version 15 database");
    }
    let s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    assert_eq!(s.meta(MetaKey::VolumeFacts).expect("ok"), None);
    let mut e = Engine::new(s, World::config(VolumeRules::LINUX)).expect("ok");
    w.remote.client_write(&["b.txt"], b"b");
    let r = run_to_idle(&mut e, &mut w, 10_000).expect("ok");
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_eq!(
        e.store().meta(MetaKey::VolumeFacts).expect("ok"),
        Some(
            hearth_sync_core::testkit::kit_volume(VolumeRules::LINUX)
                .facts()
                .record()
        )
    );
    drop(e);
    assert!(rusqlite_set_version(&path, 22));
    assert!(
        matches!(SqliteStore::open(&path), Err(StoreError::Corrupt(_))),
        "a database of a newer schema is refused"
    );
}

/// Version 21 (phase 2): a version 20 database, without the transfer's
/// `blocks` column, migrates with its transfer kept as a whole-file one;
/// a block transfer written after is read back as one.
#[test]
fn a_version_20_transfer_migrates_as_a_whole_file_one() {
    use hearth_sync_core::ids::OpId;
    use hearth_sync_core::tree::{OpRow, OpState, TransferRow};
    let dir = Scratch::new("migrate-20-21");
    let path = dir.0.join("state.db");
    let op = |id: u64| OpRow {
        id: OpId(id),
        kind: OpKind::Upload,
        node: NodeId(1),
        state: OpState::Transferring,
        attempt: 0,
        next_try_ns: None,
        condition: None,
        target_parent: None,
        target_name: None,
        expect_hash: None,
        created_ns: 1,
        sent_mtime_us: None,
    };
    let transfer = |id: u64, blocks: bool| TransferRow {
        op: OpId(id),
        temp: None,
        upload_id: Some(format!("u1-{id}")),
        total: 9 << 20,
        chunk_size: 0,
        done: 0,
        expect_etag: None,
        new_file_id: None,
        aside: None,
        blocks,
    };
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutNode(NodeId(1), MountId("home".into())),
            Write::PutOp(op(1)),
            Write::PutTransfer(transfer(1, false)),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("ALTER TABLE transfer DROP COLUMN blocks; PRAGMA user_version = 20;")
            .expect("a version 20 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 21);
    assert_eq!(
        s.transfer(OpId(1)).expect("reads"),
        Some(transfer(1, false))
    );
    s.apply(vec![
        Write::PutOp(op(2)),
        Write::PutTransfer(transfer(2, true)),
    ])
    .expect("applies");
    assert_eq!(s.transfer(OpId(2)).expect("reads"), Some(transfer(2, true)));
}

/// The time an upload's file is sent with came without a new version: a
/// database of an older program gets the column, and that program goes on
/// writing its rows into ours, without the time.
#[test]
fn an_older_programs_operations_have_no_sent_time() {
    use hearth_sync_core::ids::OpId;
    use hearth_sync_core::tree::{OpRow, OpState};
    let dir = Scratch::new("sent-time");
    let path = dir.0.join("state.db");
    let op = |id: u64, sent_mtime_us: Option<i64>| OpRow {
        id: OpId(id),
        kind: OpKind::UploadNew,
        node: NodeId(1),
        state: OpState::Planned,
        attempt: 0,
        next_try_ns: None,
        condition: None,
        target_parent: None,
        target_name: None,
        expect_hash: None,
        created_ns: 1,
        sent_mtime_us,
    };
    let older = |sql: &str| {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(sql).expect("the older program");
    };
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutNode(NodeId(1), MountId("home".into())),
            Write::PutOp(op(1, Some(7))),
        ])
        .expect("applies");
    }
    older("ALTER TABLE op DROP COLUMN sent_mtime_us;");
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        assert_eq!(s.op(OpId(1)).expect("reads"), Some(op(1, None)));
        s.apply(vec![Write::PutOp(op(2, Some(8)))])
            .expect("applies");
    }
    older(
        "INSERT OR REPLACE INTO op(id, kind, node, state, attempt, next_try_ns, cond_kind, \
         cond_text, cond_hash, cond_seq, target_parent, target_name, expect_hash, created_ns) \
         SELECT id, kind, node, state, attempt, next_try_ns, cond_kind, cond_text, cond_hash, \
         cond_seq, target_parent, target_name, expect_hash, created_ns FROM op;",
    );
    let s = SqliteStore::open(&path).expect("opens");
    assert_eq!(s.op(OpId(2)).expect("reads"), Some(op(2, None)));
}
