//! A process killed at a random moment while committing batches leaves a
//! database that opens, is consistent, and holds exactly a prefix of the
//! batches: every batch whole or absent (docs/sync.md 3.2, I11), whether
//! they were committed durable (`apply`) or not (`apply_unsynced`, with a
//! `sync` now and then).
//!
//! This kills the writing process (SIGKILL), which tests the store's own
//! transactions. Power loss, where the operating system's buffers are lost
//! too, is SQLite's own tested property under `synchronous=FULL` and is
//! replayed by the crash suite of layer 6 (docs/sync.md 7.6), not here.

// Clippy's pedantic group is on for this crate (AGENTS.md; review finding
// 15). It moves into the workspace's lint table once every crate is clean.
#![warn(clippy::pedantic)]

use std::process::Command;
use std::time::Duration;

use hearth_sync_core::ids::{FileId, Kind, MountId, NodeId, Perms, RemoteId};
use hearth_sync_core::names::{LocalName, NameKey};
use hearth_sync_core::store::{MetaKey, Store, Write, check_consistency};
use hearth_sync_core::tree::{LocalRow, MountKind, MountRow};
use hearth_sync_store::SqliteStore;

const ENV: &str = "HEARTH_SYNC_CRASH_DB";
/// Set to `unsynced`: the child commits with `apply_unsynced`, and makes
/// them durable with `sync` after every seventh batch, as the engine's
/// batches between two calls to the outside.
const MODE: &str = "HEARTH_SYNC_CRASH_MODE";

/// The mount every node of the test is of. A node is of a mount the
/// store has (`check_consistency`), and an engine writes a mount in the
/// batch that writes its first node; so does this test.
fn home() -> MountRow {
    MountRow {
        id: MountId("home".into()),
        kind: MountKind::Home,
        storage: "home:1".into(),
        epoch: "e1".into(),
        root_remote: RemoteId("r1".into()),
        root_node: NodeId(1),
        local_path: vec![],
        perms: Perms(31),
        owner: "owner".into(),
        owner_name: "Owner".into(),
        trash: true,
        versions: true,
        prompt_ask: false,
        selected: true,
        cursor: None,
        listing: None,
        caught_up: false,
        caught_up_round: 0,
    }
}

/// One batch: a node with its local row, and the progress counter, which
/// names the last whole batch. The first batch also writes the mount.
fn batch(i: u64) -> Vec<Write> {
    let n = NodeId(i);
    let mut b = if i == 1 {
        vec![Write::PutMount(home())]
    } else {
        Vec::new()
    };
    b.extend([
        Write::PutNode(n, MountId("home".into())),
        Write::PutLocal(LocalRow {
            node: n,
            parent: None,
            name: LocalName(format!("n{i}").into_bytes()),
            key: NameKey(format!("n{i}")),
            kind: Kind::File,
            file_id: FileId {
                volume: 1,
                id: u128::from(i),
            },
            size: i,
            mtime_ns: 0,
            ctime_ns: 0,
            exec: false,
            hash: None,
            birth_ns: None,
        }),
        Write::MarkDirty(n),
        Write::PutMeta(MetaKey::NextNode, i.to_string()),
    ]);
    b
}

/// The child: writes batches until it is killed. Run only by the parent.
#[test]
#[ignore = "run as a child process by the crash test"]
fn child_writer() {
    let Ok(path) = std::env::var(ENV) else {
        return;
    };
    let mut s = SqliteStore::open(std::path::Path::new(&path)).expect("opens");
    let start: u64 = s
        .meta(MetaKey::NextNode)
        .expect("ok")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let unsynced = std::env::var(MODE).is_ok_and(|m| m == "unsynced");
    let mut i = start + 1;
    loop {
        if unsynced {
            s.apply_unsynced(batch(i)).expect("applies");
            if i.is_multiple_of(7) {
                s.sync().expect("syncs");
            }
        } else {
            s.apply(batch(i)).expect("applies");
        }
        i += 1;
    }
}

#[test]
fn a_killed_writer_leaves_whole_batches_only() {
    // Under the target folder (`CARGO_TARGET_TMPDIR`), never the system's
    // temporary folder, which is memory on the build server (note 40).
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("hearth-sync-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    let db = dir.join("state.db");
    let exe = std::env::current_exe().expect("the test binary");
    // Delays chosen to land at different points of a commit; the same
    // list every run, so a failure replays.
    // Durable commits, then unsynced ones with a sync now and then: a
    // killed process keeps every commit it made either way (the system's
    // buffers outlive it), whole.
    let rounds = [3u64, 17, 41, 9, 73, 26, 55, 12];
    for (round, (ms, mode)) in rounds
        .iter()
        .map(|ms| (ms, "durable"))
        .chain(rounds.iter().map(|ms| (ms, "unsynced")))
        .enumerate()
    {
        let mut child = Command::new(&exe)
            .args(["--exact", "child_writer", "--ignored", "--nocapture"])
            .env(ENV, &db)
            .env(MODE, mode)
            .spawn()
            .expect("spawns");
        std::thread::sleep(Duration::from_millis(*ms + 20));
        child.kill().expect("kills");
        let _ = child.wait();
        let s = SqliteStore::open(&db).expect("opens after a kill");
        let last: u64 = s
            .meta(MetaKey::NextNode)
            .expect("ok")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let nodes = s.all_nodes().expect("ok");
        assert_eq!(
            nodes.len() as u64,
            last,
            "round {round}: every batch up to {last} whole, none beyond"
        );
        for n in &nodes {
            let r = s.node(*n).expect("ok").expect("exists");
            assert!(r.local.is_some(), "round {round}: half a batch for {n}");
        }
        assert_eq!(
            check_consistency(&s).expect("ok"),
            [] as [std::string::String; 0]
        );
        assert_eq!(s.dirty(None, usize::MAX).expect("ok").len() as u64, last);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
