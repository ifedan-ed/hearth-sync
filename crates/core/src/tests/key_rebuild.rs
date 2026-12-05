//! The rebuild of the stored name keys at a start whose rule differs from
//! the stored one (`Engine::name_keys_for_these_rules`; the ninth review
//! of the core fixes, F5, F6, F7 n7): two rows that meet one new key, two
//! rows whose keys are exchanged, a rebuild of many chunks cut by power
//! cuts, and a raise of the Unicode version alone.

use super::*;
use crate::ids::{FileId, Kind, NodeId};
use crate::names::{LocalName, NameKey, name_key};
use crate::store::{MetaKey, Store, Write};
use crate::tree::{LocalRow, ProblemKind};

/// The world and the store of a device that synced `d/<name>` for each
/// of `files`, as an engine on `rules` left it.
fn synced_store(seed: u64, rules: VolumeRules, files: &[(&str, &[u8])]) -> (World, MemStore) {
    let (mut w, mut e) = setup(seed, rules);
    for (name, body) in files {
        w.remote.client_write(&["d", name], body);
    }
    settle(&mut w, &mut e);
    (w, e.into_store())
}

/// The local row named `name`, as the store holds it.
fn row_named(store: &MemStore, name: &str) -> LocalRow {
    store
        .all_nodes()
        .expect("ok")
        .into_iter()
        .filter_map(|n| store.node(n).expect("ok").and_then(|r| r.local))
        .find(|l| l.name.as_str() == Some(name))
        .unwrap_or_else(|| panic!("no row {name}"))
}

/// Every local row's key is the one this volume's rules build, and the
/// store keeps its promises.
fn assert_keys_built(store: &MemStore, rules: &VolumeRules) {
    for n in store.all_nodes().expect("ok") {
        if let Some(l) = store.node(n).expect("ok").and_then(|r| r.local) {
            assert_eq!(Some(&l.key), name_key(&l.name, rules).as_ref(), "{n}");
        }
    }
    let bad = check_consistency(store).expect("readable");
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!(
        store.meta(MetaKey::NameKeys).expect("ok"),
        Some(rules.key_rule())
    );
}

/// F5: two rows of one folder that the new rule keys as one (here a row
/// `ss.txt` and a row `ß.txt` keyed apart by an older rule, as a newly
/// cased letter at a raise of the Unicode version, or a row that outlived
/// its file, would leave them). At 89f5935 the rebuild's one batch failed
/// on the store's unique key at every start (`Constraint`), for good. Now
/// the start goes on: one row is kept (by bytes: `ss.txt`), the other lets
/// go of its local picture and base, and the engine settles with nothing
/// lost and nothing deleted on Hearth.
#[test]
fn the_rebuild_meeting_one_key_twice_does_not_stop_every_start() {
    let (mut w, mut store) = synced_store(
        91_640,
        VolumeRules::MACOS,
        &[("ss.txt", b"one"), ("x.txt", b"two")],
    );
    let mut row = row_named(&store, "x.txt");
    row.name = LocalName("\u{df}.txt".as_bytes().to_vec());
    row.key = NameKey("\u{df}.txt".into());
    store
        .apply(vec![
            Write::PutLocal(row),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("an older rule's keys are two");
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    for _ in 0..3 {
        e.step(&mut w.env()).expect("the start goes on");
    }
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"one", b"two"]);
    assert_eq!(
        w.fs.read_file(&["d", "ss.txt"]).as_deref(),
        Some(&b"one"[..])
    );
    assert_eq!(
        w.fs.read_file(&["d", "x.txt"]).as_deref(),
        Some(&b"two"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "x.txt"]).as_deref(),
        Some(&b"two"[..])
    );
    for kind in ["delete", "move", "replace_content"] {
        assert_eq!(
            w.remote.log[from..].iter().filter(|r| *r == kind).count(),
            0,
            "{kind}: {:?}",
            &w.remote.log[from..]
        );
    }
    assert_keys_built(e.store(), &VolumeRules::MACOS);
    assert_converged(&w, &e);
}

/// F5's other shape: two rows whose old keys are each other's new ones
/// (a store left with `a.txt` keyed `B.TXT` and `b.txt` keyed `A.TXT`).
/// Written one after the other, the first new key is the second row's old
/// one and the store refuses it; parked first, both take their keys.
#[test]
fn a_rebuild_that_exchanges_two_keys_parks_them_first() {
    let (mut w, mut store) = synced_store(
        91_650,
        VolumeRules::WINDOWS,
        &[("a.txt", b"a"), ("b.txt", b"b")],
    );
    let (mut a, mut b) = (row_named(&store, "a.txt"), row_named(&store, "b.txt"));
    a.key = NameKey("parked".into());
    store.apply(vec![Write::PutLocal(a.clone())]).expect("ok");
    b.key = NameKey("A.TXT".into());
    a.key = NameKey("B.TXT".into());
    store
        .apply(vec![
            Write::PutLocal(b),
            Write::PutLocal(a),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("ok");
    let mut e = Engine::new(store, World::config(VolumeRules::WINDOWS)).expect("ok");
    settle(&mut w, &mut e);
    assert_keys_built(e.store(), &VolumeRules::WINDOWS);
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
}

/// How many rows `a_rebuild_of_many_chunks_cut_anywhere_finishes` adds:
/// over two chunks of the rebuild's.
const MANY: u64 = 25_000;

/// F6: the rebuild commits in chunks, and a crash anywhere in it leaves a
/// store the next start finishes: a folder of `MANY` rows keyed by an
/// older rule (the bytes, as on ext4) on NTFS, the store's writes failing
/// after a number of them and the unsynced commits lost, at points before,
/// inside and between chunks. After the next start every key is built,
/// the store is consistent, the rule is stored. At 89f5935 the rebuild was
/// one batch of every row (over 300 MB at a million files).
#[test]
fn a_rebuild_of_many_chunks_cut_anywhere_finishes() {
    for cut_after in [0, 1, 9_999, 10_001, 15_000, 20_003, 24_999] {
        let (mut w, mut store) = synced_store(91_660, VolumeRules::WINDOWS, &[("f.txt", b"f")]);
        let d = row_named(&store, "d");
        let mount = store.node(d.node).expect("ok").expect("d").mount;
        let mut b = vec![Write::DelMeta(MetaKey::NameKeys)];
        for i in 0..MANY {
            let node = NodeId(1_000_000 + i);
            let name = format!("row {i}.txt");
            b.push(Write::PutNode(node, mount.clone()));
            b.push(Write::PutLocal(LocalRow {
                node,
                parent: Some(d.node),
                name: LocalName(name.clone().into_bytes()),
                key: NameKey(name),
                kind: Kind::File,
                file_id: FileId {
                    volume: 1,
                    id: u128::from(node.0),
                },
                size: 1,
                mtime_ns: 1,
                ctime_ns: 1,
                exec: false,
                hash: None,
                birth_ns: Some(1),
            }));
        }
        store.apply(b).expect("ok");
        store.fail_writes_after(Some(cut_after));
        let mut e = Engine::new(store, World::config(VolumeRules::WINDOWS)).expect("ok");
        let mut failed = false;
        for _ in 0..4 {
            if e.step(&mut w.env()).is_err() {
                failed = true;
                break;
            }
        }
        assert!(failed, "the cut after {cut_after} writes came");
        let mut store = e.into_store();
        store.fail_writes_after(None);
        store.lose_unsynced(0);
        w.fs.power_cut();
        let bad = check_consistency(&store).expect("readable");
        assert!(bad.is_empty(), "cut after {cut_after}: {bad:#?}");
        let mut e = Engine::new(store, World::config(VolumeRules::WINDOWS)).expect("ok");
        for _ in 0..3 {
            e.step(&mut w.env()).expect("the next start goes on");
        }
        assert_keys_built(e.store(), &VolumeRules::WINDOWS);
    }
}

/// F7 (n7): a store whose keys were built at an older Unicode version
/// (the rule it stores names 17.0.0) is built again at the first start on
/// this one, though nothing else of the rule changed: a row keyed as that
/// version left it (here a stale key) takes this version's key, and the
/// rule stored names this version.
#[test]
fn a_raise_of_the_unicode_version_builds_the_keys_again() {
    let (mut w, mut store) =
        synced_store(91_670, VolumeRules::MACOS, &[("Stra\u{df}e.txt", b"one")]);
    let mut row = row_named(&store, "Stra\u{df}e.txt");
    row.key = NameKey("stra\u{df}e.txt".into());
    store
        .apply(vec![
            Write::PutLocal(row),
            Write::PutMeta(
                MetaKey::NameKeys,
                VolumeRules::MACOS.key_rule_of_unicode((17, 0, 0)),
            ),
        ])
        .expect("ok");
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(
        row_named(e.store(), "Stra\u{df}e.txt").key,
        NameKey("strasse.txt".into())
    );
    assert_keys_built(e.store(), &VolumeRules::MACOS);
    assert!(
        !e.observe()
            .expect("ok")
            .problems
            .iter()
            .any(|p| p.kind == ProblemKind::NameClash)
    );
    assert_converged(&w, &e);
}

/// The tenth review's F2 in the shape NTFS meets at this very upgrade:
/// the new key joins `ǰ` (U+01F0) with `J` + U+030C, two names NTFS and
/// the old key kept apart. `d/J̌/a.txt` and `d/ǰ/sub/y.txt` were synced
/// under the old key (here `ǰ`'s row keyed apart by hand, and `y.txt`'s
/// key stale, so the rebuild keys the folder below again). The rebuild
/// lets go of `ǰ` and everything below it; walking on to `sub` in the
/// same chunk, it put `y.txt`'s row back under a folder with none, and
/// every start after stopped on the store's unique key. Now the start
/// goes on, the store stays consistent, and nothing is lost.
#[test]
fn a_rebuild_letting_go_of_a_folder_keys_nothing_below_it_on_ntfs() {
    let jcaron = "\u{1f0}";
    let j_and_caron = "J\u{30c}";
    let (mut w, mut e) = setup(91_680, VolumeRules::WINDOWS);
    w.remote.client_write(&["d", j_and_caron, "a.txt"], b"a");
    w.remote.client_write(&["d", "x", "sub", "y.txt"], b"y");
    settle(&mut w, &mut e);
    let mut store = e.into_store();
    // The disk and Hearth hold `ǰ` where `x` was: two names on both.
    w.fs.rename(&["d", "x"], &["d", jcaron]);
    w.remote.client_move(&["d", "x"], &["d", jcaron]);
    let mut x = row_named(&store, "x");
    x.name = LocalName(jcaron.as_bytes().to_vec());
    x.key = NameKey("old key of \u{1f0}".into());
    let mut y = row_named(&store, "y.txt");
    y.key = NameKey("stale".into());
    store
        .apply(vec![
            Write::PutLocal(x),
            Write::PutLocal(y),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("the old key's rows");
    let mut e = Engine::new(store, World::config(VolumeRules::WINDOWS)).expect("ok");
    e.step(&mut w.env()).expect("the start goes on");
    let bad = check_consistency(e.store()).expect("readable");
    assert!(bad.is_empty(), "{bad:#?}");
    run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::WINDOWS)).expect("ok");
    run_to_idle(&mut e, &mut w, BOUND).expect("the next start goes on");
    assert_keys_built(e.store(), &VolumeRules::WINDOWS);
    for side in [&w.fs.user_files(), &w.remote.files()] {
        assert_eq!(
            side.get(&format!("d/{jcaron}/sub/y.txt"))
                .map(Vec::as_slice),
            Some(&b"y"[..]),
            "{side:?}"
        );
        assert_eq!(
            side.get(&format!("d/{j_and_caron}/a.txt"))
                .map(Vec::as_slice),
            Some(&b"a"[..]),
            "{side:?}"
        );
    }
}

/// The tenth review's F6 (g12): of two rows that meet one new key, the
/// one with an operation in the journal is kept, whatever the bytes say.
/// `x.txt` (its row named `ß.txt` by an older rule, as in F5's scene) is
/// edited and its upload refused once, so it waits in the journal when
/// the engine stops; at the next start the rebuild meets `ss.txt` and
/// `ß.txt`, and keeps `ß.txt`'s row, whose operation would otherwise act
/// on a node with no local picture.
#[test]
fn a_rebuild_keeps_the_row_an_operation_waits_on() {
    let (mut w, mut e) = setup(91_690, VolumeRules::MACOS);
    w.remote.client_write(&["d", "ss.txt"], b"one");
    w.remote.client_write(&["d", "x.txt"], b"two");
    settle(&mut w, &mut e);
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "replace_content".into(),
            503,
            "unavailable".into(),
        ));
    w.fs.write(&["d", "x.txt"], b"two edited");
    e.notify(crate::engine::Event::FolderChanged(
        crate::names::LocalPath::from_strs(&["d"]),
    ));
    let mut waiting = None;
    for _ in 0..200 {
        e.step(&mut w.env()).expect("ok");
        waiting = e
            .store()
            .ops()
            .expect("ok")
            .into_iter()
            .find(|o| o.kind == crate::tree::OpKind::Upload && o.attempt > 0);
        if waiting.is_some() {
            break;
        }
    }
    let op = waiting.expect("the upload waits");
    let mut store = e.into_store();
    let mut row = row_named(&store, "x.txt");
    row.name = LocalName("\u{df}.txt".as_bytes().to_vec());
    row.key = NameKey("\u{df}.txt".into());
    store
        .apply(vec![
            Write::PutLocal(row),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("an older rule's keys are two");
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    e.step(&mut w.env()).expect("the start goes on");
    assert!(
        e.store()
            .node(op.node)
            .expect("ok")
            .is_some_and(|r| r.local.is_some()),
        "the row the upload waits on was let go"
    );
    let held: Vec<String> = e
        .store()
        .all_nodes()
        .expect("ok")
        .into_iter()
        .filter_map(|n| e.store().node(n).expect("ok").and_then(|r| r.local))
        .filter_map(|l| l.name.as_str().map(str::to_owned))
        .collect();
    assert!(
        !held.iter().any(|n| n == "ss.txt"),
        "the other row is the one let go: {held:?}"
    );
}

/// The tenth review's F6 (g13), decisions.md's claim on the rebuild: the
/// row let go of loses its base with its local picture. `x.txt`'s row,
/// named `ß.txt` by an older rule, meets `ss.txt` and is let go; its file
/// is not on the disk (a row that outlived its file). Had it kept its
/// base, the scan would have read the missing file as the person's delete
/// and removed Hearth's `x.txt`; let go of whole, Hearth's file is
/// Hearth's new item and comes down.
#[test]
fn a_row_let_go_by_the_rebuild_never_reads_as_a_delete() {
    let (mut w, mut store) = synced_store(
        91_700,
        VolumeRules::MACOS,
        &[("ss.txt", b"one"), ("x.txt", b"two")],
    );
    w.fs.remove(&["d", "x.txt"]);
    let mut row = row_named(&store, "x.txt");
    row.name = LocalName("\u{df}.txt".as_bytes().to_vec());
    row.key = NameKey("\u{df}.txt".into());
    store
        .apply(vec![
            Write::PutLocal(row),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("ok");
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.log[from..]
            .iter()
            .filter(|r| r.starts_with("delete"))
            .count(),
        0,
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["d", "x.txt"]).as_deref(),
        Some(&b"two"[..])
    );
    assert_eq!(
        w.fs.read_file(&["d", "x.txt"]).as_deref(),
        Some(&b"two"[..])
    );
}

/// The tenth review's F6 (g14): a crash inside the rebuild leaves no rule
/// stored, so no start, whatever its rules, takes the half-built keys for
/// built ones and skips the rebuild. A store whose keys an older Unicode
/// version built, with over two chunks of rows; the rebuild is cut after
/// its first chunk. The rule stored before is gone from the store from
/// the first chunk on: an engine of that older version starting next
/// finds no rule, builds every key by its own rule, and stores it.
#[test]
fn a_rebuild_cut_after_its_first_chunk_leaves_no_rule_stored() {
    let (mut w, mut store) = synced_store(91_710, VolumeRules::WINDOWS, &[("f.txt", b"f")]);
    let d = row_named(&store, "d");
    let mount = store.node(d.node).expect("ok").expect("d").mount;
    let older = VolumeRules::WINDOWS.key_rule_of_unicode((17, 0, 0));
    let mut b = vec![Write::PutMeta(MetaKey::NameKeys, older.clone())];
    for i in 0..MANY {
        let node = NodeId(1_000_000 + i);
        let name = format!("row {i}.txt");
        b.push(Write::PutNode(node, mount.clone()));
        b.push(Write::PutLocal(LocalRow {
            node,
            parent: Some(d.node),
            name: LocalName(name.clone().into_bytes()),
            key: NameKey(name),
            kind: Kind::File,
            file_id: FileId {
                volume: 1,
                id: u128::from(node.0),
            },
            size: 1,
            mtime_ns: 1,
            ctime_ns: 1,
            exec: false,
            hash: None,
            birth_ns: Some(1),
        }));
    }
    store.apply(b).expect("ok");
    store.fail_writes_after(Some(10_001));
    let mut e = Engine::new(store, World::config(VolumeRules::WINDOWS)).expect("ok");
    let mut failed = false;
    for _ in 0..4 {
        if e.step(&mut w.env()).is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed, "the cut came");
    let mut store = e.into_store();
    store.fail_writes_after(None);
    let rebuilt = (0..MANY)
        .filter(|i| {
            store
                .node(NodeId(1_000_000 + i))
                .expect("ok")
                .and_then(|r| r.local)
                .is_some_and(|l| l.key.0.starts_with("ROW"))
        })
        .count();
    assert!(rebuilt > 0, "a chunk was committed before the cut");
    assert_eq!(
        store.meta(MetaKey::NameKeys).expect("ok"),
        None,
        "half-built keys under the rule {older} stored before"
    );
}
