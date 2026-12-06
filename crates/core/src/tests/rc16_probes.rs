//! The tenth review of the core fixes (docs/reviews/2026-12-05-core-fixes-10.md):
//! its scenes as written there. Each prints what it found; the review's
//! logs hold the runs.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::names::{LocalName, LocalPath, NameKey};
use crate::store::{MetaKey, Store, Write};
use crate::testkit::Fault;

/// The key rebuild (`name_keys_for_these_rules`): `d/ss` and `d/x` synced,
/// with `d/x/sub/y.txt`; the store then holds `x`'s row as `ß` (a row an
/// older rule kept apart from `ss`) and `y.txt` under a stale key, and no
/// rule. The new rule (APFS's full folding) meets `ss` and `ß`: `ß` lets
/// go of its picture and everything below it. `sub`, a folder still read
/// from the store in the same chunk (the let-go writes not yet
/// committed), has its child re-keyed after the let-go: the chunk puts
/// `y.txt`'s local row back under a folder with none.
#[test]
fn rc16_a_rebuild_letting_go_of_a_folder_rekeys_nothing_below_it() {
    let (mut w, mut e) = setup(16_010, VolumeRules::MACOS);
    w.remote.client_write(&["d", "ss", "a.txt"], b"a");
    w.remote.client_write(&["d", "x", "sub", "y.txt"], b"y");
    settle(&mut w, &mut e);
    let mut store = e.into_store();
    let row = |store: &MemStore, name: &str| {
        store
            .all_nodes()
            .expect("ok")
            .into_iter()
            .filter_map(|n| store.node(n).expect("ok").and_then(|r| r.local))
            .find(|l| l.name.as_str() == Some(name))
            .expect("row")
    };
    let mut x = row(&store, "x");
    x.name = LocalName("\u{df}".as_bytes().to_vec());
    x.key = NameKey("\u{df}".into());
    let mut y = row(&store, "y.txt");
    y.key = NameKey("stale".into());
    println!(
        "RC16 S2 nodes: d={:?} x={:?} sub={:?} y={:?}",
        row(&store, "d").node,
        x.node,
        row(&store, "sub").node,
        y.node
    );
    store
        .apply(vec![
            Write::PutLocal(x),
            Write::PutLocal(y),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("an older rule's keys");
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    let first = e.step(&mut w.env());
    println!("RC16 S2 first step: {first:?}");
    let bad = check_consistency(e.store()).expect("readable");
    println!("RC16 S2 consistency after the rebuild: {bad:?}");
    assert!(first.is_ok(), "the start goes on");
    assert!(bad.is_empty(), "{bad:#?}");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["d", "x", "sub", "y.txt"]).as_deref(),
        Some(&b"y"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "x", "sub", "y.txt"]).as_deref(),
        Some(&b"y"[..])
    );
}

/// Steps for `minutes` of the clock, waking at each timer; the number of
/// requests named `name` sent.
fn requests_in(w: &mut World, e: &mut Engine<MemStore>, name: &str, minutes: i64) -> usize {
    let from = w.remote.log.len();
    let end = w.clock.now_ns() + minutes * 60_000_000_000;
    for _ in 0..20_000 {
        if w.clock.now_ns() >= end {
            break;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Idle { wake_at } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                let t = wake_at
                    .unwrap_or(end)
                    .min(end)
                    .max(w.clock.now_ns() + 1_000_000_000);
                w.clock.set(t);
            }
            StepOutcome::Paused(PauseReason::MassChange(_)) => break,
            _ => {}
        }
    }
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// E84's settle of a creation tried before (`op_upload`: an `UploadNew`
/// planned with `attempt > 0` is settled from the feed whatever the file
/// is now): Hearth answers 503 to every write for an hour. The settle
/// finds nothing made and plans the file again, as a new operation whose
/// count of tries starts at nought: the backoff never grows. An edit of a
/// file Hearth has (`Upload`) against the same refusals, for comparison.
#[test]
fn rc16_e84_a_creation_refused_503_keeps_its_backoff() {
    let mut sent = Vec::new();
    for (name, request) in [("new.txt", "create_file"), ("old.txt", "replace_content")] {
        let (mut w, mut e) = setup(16_020, VolumeRules::LINUX);
        w.remote.client_write(&["d", "old.txt"], b"old");
        settle(&mut w, &mut e);
        for _ in 0..2000 {
            w.remote.faults.push_back(Fault::RefuseRequest(
                request.into(),
                503,
                "unavailable".into(),
            ));
        }
        w.fs.write(&["d", name], b"device");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let n = requests_in(&mut w, &mut e, request, 60);
        println!("RC16 S3 {request}: {n} sent in an hour of 503s");
        sent.push(n);
    }
    assert!(
        sent[0] <= sent[1] * 2,
        "a creation is tried {} times in an hour of 503s, an edit {}",
        sent[0],
        sent[1]
    );
}

/// What follows the rebuild of `rc16_a_rebuild_letting_go_of_a_folder_rekeys_nothing_below_it`
/// when the engine goes on: printed, then judged by what the person sees
/// (both files on both sides, nothing deleted) and by the store's promises
/// at rest.
#[test]
fn rc16_a_rebuild_letting_go_of_a_folder_what_follows() {
    let (mut w, mut e) = setup(16_010, VolumeRules::MACOS);
    w.remote.client_write(&["d", "ss", "a.txt"], b"a");
    w.remote.client_write(&["d", "x", "sub", "y.txt"], b"y");
    settle(&mut w, &mut e);
    let mut store = e.into_store();
    let row = |store: &MemStore, name: &str| {
        store
            .all_nodes()
            .expect("ok")
            .into_iter()
            .filter_map(|n| store.node(n).expect("ok").and_then(|r| r.local))
            .find(|l| l.name.as_str() == Some(name))
            .expect("row")
    };
    let mut x = row(&store, "x");
    x.name = LocalName("\u{df}".as_bytes().to_vec());
    x.key = NameKey("\u{df}".into());
    let mut y = row(&store, "y.txt");
    y.key = NameKey("stale".into());
    store
        .apply(vec![
            Write::PutLocal(x),
            Write::PutLocal(y),
            Write::DelMeta(MetaKey::NameKeys),
        ])
        .expect("an older rule's keys");
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::MACOS)).expect("ok");
    let out = run_to_idle(&mut e, &mut w, BOUND);
    let bad = check_consistency(e.store()).expect("readable");
    println!("RC16 S2b run: {out:?}");
    println!("RC16 S2b consistency at the end: {bad:?}");
    println!("RC16 S2b requests: {:?}", &w.remote.log[from..]);
    println!(
        "RC16 S2b device files: {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>()
    );
    println!(
        "RC16 S2b Hearth files: {:?}",
        w.remote.files().keys().collect::<Vec<_>>()
    );
    println!("RC16 S2b problems: {:?}", e.observe().map(|o| o.problems));
    // A stop and a start: whether the next start goes on.
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::MACOS)).expect("ok");
    let again = run_to_idle(&mut e, &mut w, BOUND);
    println!("RC16 S2b after a restart: {again:?}");
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!(
        w.fs.read_file(&["d", "x", "sub", "y.txt"]).as_deref(),
        Some(&b"y"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "x", "sub", "y.txt"]).as_deref(),
        Some(&b"y"[..])
    );
}
