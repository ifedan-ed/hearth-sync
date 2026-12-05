//! The SQLite store against the core's store contract: the same suite the
//! in-memory store passes, random batches compared with it, injected
//! failures at every write point, a file that survives reopening, the
//! migrations, and a whole engine run on SQLite.

// Clippy's pedantic group is on for this crate (AGENTS.md; review finding
// 15). It moves into the workspace's lint table once every crate is clean.
#![warn(clippy::pedantic)]

use hearth_sync_core::engine::Engine;
use hearth_sync_core::ids::{MountId, NodeId};
use hearth_sync_core::names::VolumeRules;
use hearth_sync_core::store::conformance;
use hearth_sync_core::store::{MetaKey, Store, StoreError, Write, check_consistency};
use hearth_sync_core::testkit::{Settled, World, run_to_idle};
use hearth_sync_core::tree::{MassCountRow, OpKind, Side};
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
        assert_eq!(s.schema_version().expect("ok"), 20);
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
/// proves nothing, R37), and there is no pending folder listing and no
/// mass-change count (version 3).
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
    assert_eq!(s.schema_version().expect("ok"), 20);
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
    assert_eq!(
        s.mass_counts().expect("ok"),
        [] as [hearth_sync_core::tree::MassCountRow; 0]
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
    assert_eq!(s.schema_version().expect("ok"), 20);
}

/// A database of schema version 3 (a mass-change count with no items, as
/// version 3 kept it) is brought to version 4 with its count kept and no
/// item recorded: the items it counted may be counted once more, which can
/// only make the guard ask sooner (E31).
#[test]
fn a_version_3_database_migrates_with_its_mass_count_kept() {
    let dir = Scratch::new("migrate-3-4");
    let path = dir.0.join("state.db");
    let home = MountId("home".into());
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![Write::PutMassCount(MassCountRow {
            mount: home.clone(),
            side: Side::Local,
            count: 12,
            examples: vec!["a.txt".into()],
            quiet: None,
        })])
        .expect("applies");
    }
    {
        // What version 3 was: the items' table not yet made, and the
        // holding area's table still there (version 5 replaced it).
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; ALTER TABLE mass_count DROP COLUMN quiet_wall; DROP TABLE mass_counted; DROP TABLE recovered; DROP TABLE removal_approval; DROP TABLE swap_member;
             CREATE TABLE held(id INTEGER PRIMARY KEY, original BLOB NOT NULL,
                 held BLOB NOT NULL, hash BLOB, size INTEGER NOT NULL,
                 reason INTEGER NOT NULL, basis INTEGER NOT NULL,
                 mount TEXT NOT NULL, at_ns INTEGER NOT NULL);
             PRAGMA user_version = 3;",
        )
        .expect("a version 3 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    let counts = s.mass_counts().expect("ok");
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0].count, 12);
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).expect("ok"),
        [] as [hearth_sync_core::ids::NodeId; 0]
    );
    s.apply(vec![Write::PutMassCounted(
        home.clone(),
        Side::Local,
        NodeId(5),
        OpKind::DeleteLocal,
        "p".into(),
    )])
    .expect("the new table is there");
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(5))
            .expect("ok")
            .is_some()
    );
}

/// A database of schema version 5 has no record of the person's Remove
/// (it was kept in memory): it is brought to version 6 with its rows kept
/// and none recorded, and the new table takes one (the lead's ruling of
/// 2026-11-28: the decision outlives a restart).
#[test]
fn a_version_5_database_migrates_with_no_removal_approved() {
    let dir = Scratch::new("migrate-5-6");
    let path = dir.0.join("state.db");
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![Write::PutNode(NodeId(7), MountId("home".into()))])
            .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; ALTER TABLE mass_count DROP COLUMN quiet_wall; DROP TABLE swap_member; DROP TABLE removal_approval; PRAGMA user_version = 5;",
        )
        .expect("a version 5 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert!(s.node(NodeId(7)).expect("ok").is_some());
    assert_eq!(s.removal_approval(NodeId(7)).expect("ok"), None);
    let h = hearth_sync_core::ids::Hash::of(b"a");
    s.apply(vec![Write::PutRemovalApproval(NodeId(7), h)])
        .expect("the new table is there");
    assert_eq!(s.removal_approval(NodeId(7)).expect("ok"), Some(h));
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
        counted_in: None,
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
        c.execute_batch(
            "ALTER TABLE local DROP COLUMN birth_ns; ALTER TABLE mass_count DROP COLUMN quiet_boot; ALTER TABLE mass_count DROP COLUMN quiet_mono; ALTER TABLE mass_count DROP COLUMN quiet_ns; ALTER TABLE mass_count DROP COLUMN quiet_wall; DROP TABLE swap_member; PRAGMA user_version = 6;",
        )
            .expect("a version 6 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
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

/// A database of schema version 7 keeps its mass-change counts with no
/// quiet reading: such a count never ends by quiet time until its next
/// counted change reads it (R1: in doubt, the count goes on). A reading
/// written after the migration comes back as it went in.
#[test]
fn a_version_7_database_migrates_with_its_counts_unread() {
    let dir = Scratch::new("migrate-7-8");
    let path = dir.0.join("state.db");
    let home = MountId("home".into());
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![Write::PutMassCount(MassCountRow {
            mount: home.clone(),
            side: Side::Remote,
            count: 30,
            examples: vec!["b.txt".into()],
            quiet: None,
        })])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "ALTER TABLE local DROP COLUMN birth_ns; \
             ALTER TABLE mass_count DROP COLUMN quiet_boot; ALTER TABLE mass_count DROP COLUMN quiet_mono; \
             ALTER TABLE mass_count DROP COLUMN quiet_ns; ALTER TABLE mass_count DROP COLUMN quiet_wall; \
             PRAGMA user_version = 7;",
        )
        .expect("a version 7 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    let counts = s.mass_counts().expect("ok");
    assert_eq!(counts.len(), 1);
    assert_eq!((counts[0].count, counts[0].quiet.clone()), (30, None));
    let reading = hearth_sync_core::tree::QuietStamp {
        boot_id: "boot-1".into(),
        monotonic_ns: 5_000_000_000,
        quiet_ns: 3_600_000_000_000,
        wall_ns: 1_795_000_000_000_000_000,
    };
    s.apply(vec![Write::PutMassCount(MassCountRow {
        quiet: Some(reading.clone()),
        ..counts[0].clone()
    })])
    .expect("applies");
    assert_eq!(s.mass_counts().expect("ok")[0].quiet, Some(reading));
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
    assert_eq!(s.schema_version().expect("ok"), 20);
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
    assert_eq!(s.schema_version().expect("ok"), 20);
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
    assert_eq!(s.schema_version().expect("ok"), 20);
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
    assert_eq!(s.schema_version().expect("ok"), 20);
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

/// Schema 14 (E59): a database of version 13 keeps its mass-change items,
/// each read as counted since the count's last approval (the reading it
/// had before); an approval written after the migration carries them, and
/// an operation done on a node takes that node's carried items away, only
/// those.
#[test]
fn a_version_13_database_migrates_with_its_mass_items_counted() {
    let dir = Scratch::new("migrate-13-14");
    let path = dir.0.join("state.db");
    let home = MountId("home".into());
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutMassCounted(
                home.clone(),
                Side::Local,
                NodeId(4),
                OpKind::DeleteLocal,
                "p".into(),
            ),
            Write::PutMassCounted(
                home.clone(),
                Side::Local,
                NodeId(2),
                OpKind::DeleteLocal,
                "p".into(),
            ),
            Write::PutMassCounted(
                home.clone(),
                Side::Remote,
                NodeId(4),
                OpKind::DeleteLocal,
                "p".into(),
            ),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
             DROP INDEX mass_counted_approved; ALTER TABLE mass_counted DROP COLUMN approved; \
             ALTER TABLE mass_counted DROP COLUMN kind; PRAGMA user_version = 13;",
        )
        .expect("a version 13 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).expect("ok"),
        vec![NodeId(2), NodeId(4)]
    );
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(4)).expect("ok"),
        Some(hearth_sync_core::tree::MassItem {
            kind: None,
            approved: false,
            shown: None,
            place: None
        }),
        "an earlier row recorded no kind"
    );
    s.apply(vec![
        Write::ApproveMassItem(home.clone(), Side::Local, NodeId(2), OpKind::DeleteLocal, 1),
        Write::ApproveMassItem(home.clone(), Side::Local, NodeId(4), OpKind::DeleteLocal, 2),
    ])
    .expect("applies");
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).expect("ok"),
        Vec::<NodeId>::new()
    );
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(4))
            .expect("ok")
            .is_some()
    );
    s.apply(vec![Write::DelApprovedMassCounted(NodeId(4))])
        .expect("applies");
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(4))
            .expect("ok")
            .is_none()
    );
    assert!(
        s.mass_counted(&home, Side::Local, NodeId(2))
            .expect("ok")
            .is_some()
    );
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Remote).expect("ok"),
        vec![NodeId(4)],
        "an item no approval carries stays"
    );
}

/// Schema 15 (the simulator's seed 20619, MQ12): a database of version 14
/// keeps its mass-change items; one an earlier approval carried reads
/// with no print, so the engine counts it afresh at its next plan; an
/// approval written after the migration carries its print.
#[test]
fn a_version_14_database_migrates_with_its_approved_items_unprinted() {
    let dir = Scratch::new("migrate-14-15");
    let path = dir.0.join("state.db");
    let home = MountId("home".into());
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutMassCounted(
                home.clone(),
                Side::Local,
                NodeId(4),
                OpKind::Download,
                "p".into(),
            ),
            Write::PutMassCounted(
                home.clone(),
                Side::Local,
                NodeId(2),
                OpKind::Download,
                "p".into(),
            ),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "UPDATE mass_counted SET approved = 1 WHERE node = 4; \
             ALTER TABLE mass_counted DROP COLUMN shown; PRAGMA user_version = 14;",
        )
        .expect("a version 14 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(4)).expect("ok"),
        Some(hearth_sync_core::tree::MassItem {
            kind: Some(OpKind::Download),
            approved: true,
            shown: None,
            place: Some("p".into())
        }),
        "an earlier approval has no print"
    );
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).expect("ok"),
        vec![NodeId(2)]
    );
    s.apply(vec![Write::ApproveMassItem(
        home.clone(),
        Side::Local,
        NodeId(2),
        OpKind::Download,
        9,
    )])
    .expect("applies");
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(2))
            .expect("ok")
            .and_then(|i| i.shown),
        Some(9)
    );
}

/// Schema 18 (the seventh review, F3): a database of version 17 keeps its
/// mass-change items, which have no place (they stay as they were
/// counted, never found by a place); an item written after the migration
/// keeps its place and is found by it.
#[test]
fn a_version_17_database_migrates_with_its_items_placeless() {
    let dir = Scratch::new("migrate-17-18");
    let path = dir.0.join("state.db");
    let home = MountId("home".into());
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![Write::PutMassCounted(
            home.clone(),
            Side::Local,
            NodeId(4),
            OpKind::DeleteLocal,
            "d/a.txt".into(),
        )])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "DROP INDEX mass_counted_place; ALTER TABLE mass_counted DROP COLUMN place; \
             PRAGMA user_version = 17;",
        )
        .expect("a version 17 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert_eq!(
        s.mass_counted(&home, Side::Local, NodeId(4))
            .expect("ok")
            .and_then(|i| i.place),
        None,
        "an earlier item has no place"
    );
    assert_eq!(
        s.mass_counted_at(&home, Side::Local, "d/a.txt")
            .expect("ok"),
        None
    );
    s.apply(vec![Write::PutMassCounted(
        home.clone(),
        Side::Local,
        NodeId(7),
        OpKind::DeleteLocal,
        "d/b.txt".into(),
    )])
    .expect("applies");
    assert_eq!(
        s.mass_counted_at(&home, Side::Local, "d/b.txt")
            .expect("ok"),
        Some(NodeId(7))
    );
}

/// Schema 19 (the eleventh review, F3): a database of version 18 keeps
/// its operations, none with the count its change was planned in (judged
/// by the marks alone, as before); an operation written after the
/// migration keeps its count's mount.
#[test]
fn a_version_18_database_migrates_with_its_operations_counted_nowhere() {
    use hearth_sync_core::ids::OpId;
    use hearth_sync_core::tree::{OpRow, OpState};
    let dir = Scratch::new("migrate-18-19");
    let path = dir.0.join("state.db");
    let op = |id: u64, counted_in: Option<MountId>| OpRow {
        id: OpId(id),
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
        counted_in,
    };
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutNode(NodeId(7), MountId("home".into())),
            Write::PutOp(op(3, None)),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch("ALTER TABLE op DROP COLUMN counted_in; PRAGMA user_version = 18;")
            .expect("a version 18 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert_eq!(
        s.ops().expect("ok"),
        vec![op(3, None)],
        "kept, counted nowhere"
    );
    let counted = op(4, Some(MountId("team:1".into())));
    s.apply(vec![Write::PutOp(counted.clone())])
        .expect("applies");
    assert_eq!(s.op(OpId(4)).expect("ok"), Some(counted));
}

/// Schema 20 (E85): a database of version 19 keeps its bases, none marked
/// as having left a mount without versions (the reading every base had
/// before); a base written after the migration keeps its mark.
#[test]
fn a_version_19_database_migrates_with_its_bases_inside_versions() {
    let dir = Scratch::new("migrate-19-20");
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
        c.execute_batch(
            "ALTER TABLE synced DROP COLUMN outside_versions; PRAGMA user_version = 19;",
        )
        .expect("a version 19 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert_eq!(conformance::dump(&s), rows, "every row kept, unmarked");
    let mut base = s
        .all_nodes()
        .expect("ok")
        .iter()
        .find_map(|n| s.node(*n).expect("ok").and_then(|r| r.synced))
        .expect("a base");
    base.outside_versions = true;
    s.apply(vec![Write::PutSynced(base.clone())])
        .expect("applies");
    assert_eq!(
        s.node(base.node).expect("ok").and_then(|r| r.synced),
        Some(base)
    );
}

/// Schema 16 (the sixth review, F1): a database of version 15 keeps its
/// mass-change counts (number, examples, quiet reading) and their items;
/// the denominator an earlier version kept is dropped, so nothing reads a
/// line older than the tree.
#[test]
fn a_version_15_database_migrates_without_its_kept_denominators() {
    let dir = Scratch::new("migrate-15-16");
    let path = dir.0.join("state.db");
    let home = MountId("home".into());
    let row = MassCountRow {
        mount: home.clone(),
        side: Side::Local,
        count: 51,
        examples: vec!["a.txt".into()],
        quiet: None,
    };
    {
        let mut s = SqliteStore::open(&path).expect("opens");
        s.apply(vec![
            Write::PutMassCount(row.clone()),
            Write::PutMassCounted(
                home.clone(),
                Side::Local,
                NodeId(4),
                OpKind::DeleteLocal,
                "p".into(),
            ),
        ])
        .expect("applies");
    }
    {
        let c = rusqlite::Connection::open(&path).expect("opens");
        c.execute_batch(
            "ALTER TABLE mass_count ADD COLUMN total INTEGER; \
             UPDATE mass_count SET total = 1000; PRAGMA user_version = 15;",
        )
        .expect("a version 15 database");
    }
    let mut s = SqliteStore::open(&path).expect("migrates");
    assert_eq!(s.schema_version().expect("ok"), 20);
    assert_eq!(s.mass_counts().expect("ok"), vec![row.clone()]);
    assert_eq!(
        s.mass_counted_nodes(&home, Side::Local).expect("ok"),
        vec![NodeId(4)]
    );
    let c = rusqlite::Connection::open(&path).expect("opens");
    let has: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('mass_count') WHERE name = 'total'",
            [],
            |r| r.get(0),
        )
        .expect("ok");
    assert_eq!(has, 0, "the kept denominator is gone");
    s.apply(vec![Write::PutMassCount(MassCountRow { count: 52, ..row })])
        .expect("a count is written after the migration");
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
        assert_eq!(s.schema_version().expect("ok"), 20);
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
    assert_eq!(s.schema_version().expect("ok"), 20);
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
    assert!(rusqlite_set_version(&path, 21));
    assert!(
        matches!(SqliteStore::open(&path), Err(StoreError::Corrupt(_))),
        "a database of a newer schema is refused"
    );
}
