//! The speed budgets of docs/sync.md 7.9 that steps 1 can measure: the
//! store and the planner on a tree of a million entries, and the engine's
//! step over a first sync. Ignored by
//! default (they take a while and a few hundred megabytes of disk); run
//! with
//!
//!     cargo test --release -p hearth-sync-store --test budgets -- --ignored --nocapture
//!
//! and record the figures in docs/performance.md. `BUDGET_NODES` changes
//! the size (default 1,000,000). `engine_first_sync` runs the engine's own
//! steps over a first sync instead: `ENGINE_FILES` (default 5,000),
//! `ENGINE_DB=memory` for a database in memory, `ENGINE_OPS` for the
//! operations in flight. Through `ci/cargo.sh`, which passes these on.

// Clippy's pedantic group is on for this crate (AGENTS.md; review finding
// 15). It moves into the workspace's lint table once every crate is clean.
#![warn(clippy::pedantic)]

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use hearth_sync_core::config::Config;
use hearth_sync_core::ids::{Etag, FileId, Hash, Kind, MountId, NodeId, Perms, RemoteId};
use hearth_sync_core::ignore::IgnoreRules;
use hearth_sync_core::names::{LocalName, NameKey, VolumeRules};
use hearth_sync_core::plan::{Decision, Planner};
use hearth_sync_core::store::{Store, Write};
use hearth_sync_core::tree::{Crypt, LocalRow, MountKind, MountRow, RemoteRow, SyncedRow};
use hearth_sync_store::SqliteStore;

fn nodes_wanted() -> u64 {
    std::env::var("BUDGET_NODES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000_000)
}

/// Resident memory now and at its peak, in MB (Linux; zero elsewhere).
fn memory_mb() -> (u64, u64) {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        s.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            / 1024
    };
    (field("VmRSS:"), field("VmHWM:"))
}

fn mount() -> MountRow {
    MountRow {
        id: MountId("home".into()),
        kind: MountKind::Home,
        storage: "home:1".into(),
        epoch: "e".into(),
        root_remote: RemoteId("r1".into()),
        root_node: NodeId(1),
        local_path: vec![],
        perms: Perms(31),
        owner: "Maintainer".into(),
        owner_name: "Maintainer".into(),
        trash: true,
        versions: true,
        prompt_ask: false,
        selected: true,
        cursor: Some(hearth_sync_core::ids::Cursor("c".into())),
        listing: None,
        caught_up: true,
        caught_up_round: 1,
    }
}

/// The three pictures of one node: folder `d` (1000 files each) or file.
fn rows(n: u64, folders: u64, synced: bool) -> Vec<Write> {
    let id = NodeId(n);
    let (parent, kind, name) = if n == 1 {
        (None, Kind::Folder, String::new())
    } else if n <= folders + 1 {
        (Some(1), Kind::Folder, format!("folder {n:06}"))
    } else {
        (
            Some(2 + (n % folders)),
            Kind::File,
            format!("file {n:08}.txt"),
        )
    };
    let hash = (kind == Kind::File).then(|| Hash::of(&n.to_le_bytes()));
    let mut w = vec![
        Write::PutNode(id, MountId("home".into())),
        Write::PutRemote(RemoteRow {
            node: id,
            id: RemoteId(format!("r{n}")),
            mount: MountId("home".into()),
            parent: parent.map(|p| RemoteId(format!("r{p}"))),
            name: name.clone(),
            kind,
            size: 1000,
            mtime_us: 1,
            etag: (kind == Kind::File).then(|| Etag(format!("e{n}"))),
            hash,
            exec: false,
            seq: n,
            crypt: Crypt::None,
            departed: None,
            listed: 0,
            source: hearth_sync_core::tree::RowSource::Feed,
        }),
    ];
    if synced {
        let fid = FileId {
            volume: 1,
            id: u128::from(n),
        };
        w.push(Write::PutLocal(LocalRow {
            node: id,
            parent: parent.map(NodeId),
            name: LocalName(name.clone().into_bytes()),
            key: NameKey(name.clone()),
            kind,
            file_id: fid,
            size: if kind == Kind::File { 1000 } else { 0 },
            mtime_ns: 1,
            ctime_ns: 1,
            exec: false,
            hash,
            birth_ns: Some(1),
        }));
        w.push(Write::PutSynced(SyncedRow {
            node: id,
            parent: parent.map(NodeId),
            name,
            kind,
            size: if kind == Kind::File { 1000 } else { 0 },
            hash,
            remote_etag: (kind == Kind::File).then(|| Etag(format!("e{n}"))),
            local_file_id: fid,
            local_mtime_ns: 1,
            exec: false,
            trashed: None,
            removed_alone: false,
            outside_versions: false,
        }));
    }
    w
}

/// Builds the store; returns the time it took.
fn build(store: &mut SqliteStore, total: u64, synced: bool) -> f64 {
    let folders = (total / 1000).max(1);
    let t = Instant::now();
    store.apply(vec![Write::PutMount(mount())]).expect("mount");
    let mut batch = Vec::new();
    for n in 1..=total {
        batch.extend(rows(n, folders, synced));
        if n % 5000 == 0 {
            store.apply(std::mem::take(&mut batch)).expect("batch");
        }
    }
    store.apply(batch).expect("batch");
    t.elapsed().as_secs_f64()
}

fn planner_pass(
    store: &SqliteStore,
    nodes: &[NodeId],
    unconfirmed: &BTreeSet<NodeId>,
) -> (f64, BTreeMap<String, u64>) {
    let cfg = Config::recommended(
        "Bench",
        hearth_sync_core::testkit::kit_volume(VolumeRules::LINUX),
    );
    let mounts: BTreeMap<MountId, MountRow> = [(MountId("home".into()), mount())].into();
    let none = BTreeSet::new();
    let listed = BTreeMap::new();
    let (ignore, _) = IgnoreRules::new(&cfg.ignore);
    let next = Cell::new(10_000_000_000);
    let no_ignored = BTreeMap::new();
    let planner = Planner::new(
        store,
        &cfg,
        &mounts,
        &none,
        &none,
        unconfirmed,
        &ignore,
        &no_ignored,
        BTreeSet::new(),
        &none,
        250,
        &listed,
        &none,
        NodeId(1),
        &next,
        BTreeMap::new(),
        0,
    );
    let t = Instant::now();
    let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
    for n in nodes {
        let d = planner.plan(*n).expect("plans");
        let k = match d {
            Decision::Op(op) => format!("{:?}", op.kind),
            other => format!("{:?}", std::mem::discriminant(&other)),
        };
        *kinds.entry(k).or_default() += 1;
    }
    (t.elapsed().as_secs_f64(), kinds)
}

#[test]
#[ignore = "a benchmark: run explicitly in release mode"]
fn store_and_planner_at_a_million_entries() {
    let total = nodes_wanted();
    // Under the target folder (`CARGO_TARGET_TMPDIR`), never the system's
    // temporary folder, which is memory on the build server (note 40).
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("hearth-sync-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    let path = dir.join("state.db");

    // A synced tree: the steady state of a big root.
    let mut store = SqliteStore::open(&path).expect("opens");
    let build_s = build(&mut store, total, true);
    // A printed figure in MB: f64's 52 bits hold sizes far past any disk.
    #[allow(clippy::cast_precision_loss)]
    let size_mb = std::fs::metadata(&path).map_or(0, |m| m.len()) as f64 / 1e6
        + std::fs::metadata(dir.join("state.db-wal")).map_or(0, |m| m.len()) as f64 / 1e6;
    println!("nodes: {total}");
    println!("build of the synced tree: {build_s:.1} s");
    println!("database size (file and WAL): {size_mb:.0} MB (budget 300 MB)");

    // 100 changed: their local content differs from the base.
    let folders = (total / 1000).max(1);
    let changed: Vec<NodeId> = (0..100)
        .map(|i| NodeId(folders + 2 + i * (total / 100).max(1) % (total - folders - 1)))
        .collect();
    let mut b = Vec::new();
    for n in &changed {
        let mut l = store
            .node(*n)
            .expect("ok")
            .expect("exists")
            .local
            .expect("local");
        l.hash = Some(Hash::of(b"changed"));
        b.push(Write::PutLocal(l));
        b.push(Write::MarkDirty(*n));
    }
    store.apply(b).expect("changes");
    let (rss, _) = memory_mb();
    let (t100, kinds) = planner_pass(&store, &changed, &BTreeSet::new());
    println!(
        "planner, {total} nodes, 100 changed: {:.1} ms (budget 50 ms) {kinds:?}",
        t100 * 1000.0
    );
    println!("memory resident at idle after build: {rss} MB (budget 150 MB)");

    // Missing, not yet confirmed: 100 other files held as missing. The
    // planner then walks each planned node's folders up to the root
    // against that set, and the confirmation asks the (volume, file id)
    // index once per missing item, with each holder's row.
    let unconfirmed: BTreeSet<NodeId> = changed.iter().map(|n| NodeId(n.0 + 1)).collect();
    let (tmiss, _) = planner_pass(&store, &changed, &unconfirmed);
    println!(
        "planner, {total} nodes, 100 changed, 100 missing not yet confirmed: {:.1} ms",
        tmiss * 1000.0
    );
    let t = Instant::now();
    let mut holders = 0;
    for n in &unconfirmed {
        let l = store
            .node(*n)
            .expect("ok")
            .expect("exists")
            .local
            .expect("local");
        for c in store.nodes_by_file_id(l.file_id).expect("ok") {
            holders += usize::from(store.node(c).expect("ok").is_some());
        }
    }
    println!(
        "confirmation's index check, 100 missing items: {:.2} ms ({holders} holders)",
        t.elapsed().as_secs_f64() * 1000.0
    );
    drop(store);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(dir.join("state.db-wal"));
    let _ = std::fs::remove_file(dir.join("state.db-shm"));

    // A first sync: Hearth's listing is in, nothing is on disk yet.
    let mut store = SqliteStore::open(&path).expect("opens");
    build(&mut store, total, false);
    // The root itself is on disk (the scan made it).
    let root = store.node(NodeId(1)).expect("ok").expect("root");
    let mut rl = rows(1, folders, true);
    rl.retain(|w| matches!(w, Write::PutLocal(_) | Write::PutSynced(_)));
    store.apply(rl).expect("root");
    drop(root);
    let all: Vec<NodeId> = (1..=total).map(NodeId).collect();
    let (tfirst, kinds) = planner_pass(&store, &all, &BTreeSet::new());
    let (_, peak) = memory_mb();
    println!("planner, first sync of {total} nodes: {tfirst:.1} s (budget 60 s) {kinds:?}");
    println!("memory peak over the whole run: {peak} MB (budget 400 MB during a full scan)");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first sync through the engine itself, one `step` at a time, not
/// the planner alone: Hearth holds `ENGINE_FILES` files (default 5,000)
/// in folders of 100, the disk nothing, and the engine runs to idle on the
/// SQLite store (on disk, or with `ENGINE_DB=memory` in memory). The test kit's disk and Hearth are in memory and simple,
/// and their own cost grows with the tree (the fake disk sums its files to
/// answer free space), so the figure is for comparing the engine with
/// itself, before and after a change, not a budget's.
/// How many steps `engine_first_sync` runs between two progress lines.
const PROGRESS_STEPS: usize = 200_000;

#[test]
#[ignore = "a benchmark: run explicitly in release mode"]
fn engine_first_sync() {
    use hearth_sync_core::engine::Engine;
    use hearth_sync_core::testkit::{Settled, World, run_to_idle};
    let files: u64 = std::env::var("ENGINE_FILES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5_000);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("hearth-sync-engine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    let mut w = World::new(1, VolumeRules::LINUX);
    let tree: Vec<(Vec<String>, Vec<u8>)> = (0..files)
        .map(|i| {
            let name = format!("f{i}");
            (
                vec![format!("d{}", i / 100), name.clone()],
                name.into_bytes(),
            )
        })
        .collect();
    w.remote.client_write_new_files(&tree);
    // `ENGINE_DB=memory` runs on a database in memory, which takes the
    // disk's flushes out of the figure: the difference is what durable
    // commits cost.
    let in_memory = std::env::var("ENGINE_DB").is_ok_and(|v| v == "memory");
    let store = if in_memory {
        SqliteStore::open_in_memory()
    } else {
        SqliteStore::open(&dir.join("state.db"))
    }
    .expect("opens");
    // `ENGINE_OPS` caps the operations in flight (the setting's default
    // otherwise): how the figure grows with the journal's size.
    let mut cfg = World::config(VolumeRules::LINUX);
    if let Some(n) = std::env::var("ENGINE_OPS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        cfg.max_ops_in_flight = n;
    }
    let mut e = Engine::new(store, cfg).expect("valid settings");
    let t = Instant::now();
    // Run in rounds, printing how far each got, so that a run stopped by
    // its time limit still says where it was and how fast it went (the
    // first million-file run, stopped at 3.9 hours, said nothing).
    let mut steps = 0;
    loop {
        match run_to_idle(&mut e, &mut w, PROGRESS_STEPS).expect("no store failure") {
            Settled::Idle { steps: s } => {
                steps += s;
                break;
            }
            Settled::Unbounded => {
                steps += PROGRESS_STEPS;
                println!(
                    "  after {steps} steps, {:.1} s: {} files on the disk",
                    t.elapsed().as_secs_f64(),
                    w.fs.user_files().len()
                );
            }
            other @ Settled::Paused(_) => panic!("did not settle: {other:?}"),
        }
    }
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(
        w.fs.user_files().len(),
        usize::try_from(files).expect("small"),
        "every file came down"
    );
    // Printed figures: f64's 52 bits hold these counts exactly.
    #[allow(clippy::cast_precision_loss)]
    let (per_file, per_step) = (secs * 1e3 / files as f64, secs * 1e6 / steps as f64);
    println!(
        "engine, first sync of {files} files: {secs:.1} s, {steps} steps, \
         {per_file:.2} ms per file, {per_step:.0} us per step, {} flushes",
        e.flushes()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The rebuild of the stored name keys at the first start on a new rule
/// (`Engine::name_keys_for_these_rules`; the ninth review's F6), on the
/// SQLite store on disk: a device on NTFS set up by a first sync of one
/// file, then `BUDGET_NODES` local rows (default 1,000,000) in folders of
/// 1,000, each keyed by its bytes (an older rule: on NTFS every key with a
/// letter changes) and no rule stored. One start's first step does the
/// rebuild; its time and the process's resident memory, at rest before
/// and at its peak during the step (the peak reset just before it,
/// Linux), are printed. Record the figures in docs/performance.md.
#[test]
#[ignore = "a benchmark: run explicitly in release mode"]
fn key_rebuild_at_a_million_files() {
    use hearth_sync_core::engine::Engine;
    use hearth_sync_core::store::MetaKey;
    use hearth_sync_core::testkit::{Settled, World, run_to_idle};
    let total = nodes_wanted();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("hearth-sync-rekey-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    let rules = VolumeRules::WINDOWS;
    let mut w = World::new(1, rules);
    w.remote.client_write(&["d", "f.txt"], b"f");
    let store = SqliteStore::open(&dir.join("state.db")).expect("opens");
    let mut e = Engine::new(store, World::config(rules)).expect("valid settings");
    assert!(matches!(
        run_to_idle(&mut e, &mut w, 10_000).expect("no store failure"),
        Settled::Idle { .. }
    ));
    let mut store = e.into_store();
    let (root, mount) = store
        .all_nodes()
        .expect("ok")
        .into_iter()
        .find_map(|n| {
            let rec = store.node(n).expect("ok")?;
            (rec.local.as_ref()?.parent.is_none()).then_some((n, rec.mount))
        })
        .expect("the sync root's row");
    let row = |node: NodeId, parent: NodeId, name: String, kind: Kind| {
        Write::PutLocal(LocalRow {
            node,
            parent: Some(parent),
            name: LocalName(name.clone().into_bytes()),
            key: NameKey(name),
            kind,
            file_id: FileId {
                volume: 1,
                id: u128::from(node.0),
            },
            size: 1000,
            mtime_ns: 1,
            ctime_ns: 1,
            exec: false,
            hash: None,
            birth_ns: Some(1),
        })
    };
    let t = Instant::now();
    let first = 100_000_000;
    let mut batch = vec![Write::DelMeta(MetaKey::NameKeys)];
    let mut folder = NodeId(first);
    for i in 0..total {
        let node = NodeId(first + i);
        batch.push(Write::PutNode(node, mount.clone()));
        if i % 1000 == 0 {
            folder = node;
            batch.push(row(node, root, format!("folder {i:08}"), Kind::Folder));
        } else {
            batch.push(row(node, folder, format!("file {i:08}.txt"), Kind::File));
        }
        if batch.len() >= 10_000 {
            store.apply(std::mem::take(&mut batch)).expect("rows");
        }
    }
    store.apply(batch).expect("rows");
    println!(
        "rows written: {total} in {:.1} s",
        t.elapsed().as_secs_f64()
    );
    let mut e = Engine::new(store, World::config(rules)).expect("valid settings");
    let (rest, _) = memory_mb();
    // The peak from here on (Linux: 5 resets the high-water mark).
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let t = Instant::now();
    e.step(&mut w.env()).expect("the start's first step");
    let secs = t.elapsed().as_secs_f64();
    let (after, peak) = memory_mb();
    assert_eq!(
        e.store().meta(MetaKey::NameKeys).expect("ok"),
        Some(rules.key_rule()),
        "the first step did the rebuild"
    );
    let sample = e
        .store()
        .node(NodeId(first + 1))
        .expect("ok")
        .and_then(|r| r.local)
        .expect("a row");
    assert_eq!(sample.key.0, "FILE 00000001.TXT");
    println!(
        "key rebuild of {total} rows: {secs:.1} s; resident {rest} MB before, \
         peak {peak} MB during, {after} MB after (budgets: 400 MB peak, 150 MB idle)"
    );
    drop(e);
    let _ = std::fs::remove_dir_all(&dir);
}
