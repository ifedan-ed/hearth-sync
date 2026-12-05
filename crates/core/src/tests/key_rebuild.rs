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
