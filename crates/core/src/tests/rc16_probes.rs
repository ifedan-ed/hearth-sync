//! The tenth review of the core fixes (docs/reviews/2026-12-05-core-fixes-10.md):
//! its scenes as written there. Each prints what it found; the review's
//! logs hold the runs.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::ids::{MountId, NodeId};
use crate::names::{LocalName, LocalPath, NameKey};
use crate::store::{MetaKey, Store, Write};
use crate::testkit::Fault;
use crate::tree::{OpKind, OpState};

/// The world of the R1 scenes: home's `d` with 2 files, the share `Team`
/// with 12, absolute threshold 6 (the R1 property's), synced. `d` is small
/// so that, moved into the share, it keeps the share's line under four
/// times the threshold (14 files: the threshold is the line).
fn r1_world(seed: u64) -> (World, Engine<MemStore>, crate::config::Config) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let mut store = MemStore::new();
    watch_durability(&mut w, &mut store);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..2 {
        w.remote
            .client_write(&["d", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..12 {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg.clone()).expect("valid settings");
    settle(&mut w, &mut e);
    (w, e, cfg)
}

/// The upload of `d/h000.txt`'s edit, if in the journal.
fn h000_upload(e: &Engine<MemStore>, node: NodeId) -> Option<crate::tree::OpRow> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .find(|o| o.node == node && o.kind == OpKind::Upload)
}

/// Brings the R1 world to the point of the scene `rc16_r1_*`: six edits of
/// the share's files uploaded (the share's count at its threshold, no
/// question), then `d/h000.txt` edited, its upload counted in home's
/// count and refused once 503 (journaled, not begun, waiting for its
/// retry), then Hearth moves `d` into the share and the engine hears it
/// while the upload waits. Returns the node of `h000.txt`.
fn to_the_heard_move(w: &mut World, e: &mut Engine<MemStore>) -> NodeId {
    for i in 0..6 {
        w.fs.write(
            &["Team", &format!("t{i:03}.txt")],
            format!("dev t {i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    assert!(
        super::e54_e61::run_to_question(w, e).is_none(),
        "six of the share's twelve: no question"
    );
    let node = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().map(LocalPath::display).as_deref() == Some("d/h000.txt"))
        .expect("h000")
        .node;
    w.remote.faults.push_back(Fault::RefuseRequest(
        "replace_content".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "h000.txt"], b"dev h 0");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut refused = false;
    for _ in 0..200 {
        e.step(&mut w.env()).expect("ok");
        if h000_upload(e, node).is_some_and(|o| o.state == OpState::Planned && o.attempt > 0) {
            refused = true;
            break;
        }
    }
    assert!(
        refused,
        "the upload was refused once and waits: {:?}",
        e.store().ops()
    );
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    let mut heard = false;
    for _ in 0..200 {
        heard = e
            .store()
            .node(node)
            .expect("ok")
            .is_some_and(|r| r.mount == MountId("team:1".into()));
        if heard {
            break;
        }
        // Steps only while the upload still waits for its retry.
        assert!(
            h000_upload(e, node).is_some(),
            "the upload ran before the move was heard"
        );
        e.step(&mut w.env()).expect("ok");
    }
    assert!(heard, "the move was heard");
    assert!(
        h000_upload(e, node).is_some_and(|o| o.state == OpState::Planned),
        "the upload still waits"
    );
    node
}

/// R1, the ruling on case e2 with a stop in the middle of point 5: the
/// upload of `d/h000.txt`, counted in home's count, waits while Hearth
/// moves `d` into the share. At its step its mark leaves home's count
/// (`overtaken_marks`, one commit) and the operation goes back to the plan
/// (`turn_back`, the next commit). With no stop, the share counts it
/// afresh: its seventh change, over the line, and the engine asks. A stop
/// (the store's writes failing from the n-th on, as a crash) at every
/// point of that step: the next start must still ask before the upload
/// is carried out. Uploads planned are kept across a start
/// (`start_recover`), so one whose mark left and which was not yet turned
/// back runs in no count.
#[test]
fn rc16_r1_a_stop_between_leaving_the_old_count_and_the_turn_back() {
    // Without a stop, and with a clean restart at the heard move.
    for restart in [false, true] {
        let (mut w, mut e, cfg) = r1_world(16_001);
        to_the_heard_move(&mut w, &mut e);
        if restart {
            e = Engine::new(e.into_store(), cfg.clone()).expect("ok");
        }
        println!(
            "RC16 S1 restart={restart} counts at the heard move {:?}",
            e.store().mass_counts()
        );
        let v = super::e54_e61::run_to_question(&mut w, &mut e);
        println!(
            "RC16 S1 restart={restart} question={v:?} uploaded={:?} counts {:?}",
            w.remote.read_path(&["Team", "d", "h000.txt"]),
            e.store().mass_counts()
        );
        assert!(
            v.is_some(),
            "restart={restart}: the share's seventh change asks"
        );
    }
    let mut slipped = Vec::new();
    for cut in 0..400 {
        let (mut w, mut e, cfg) = r1_world(16_001);
        let node = to_the_heard_move(&mut w, &mut e);
        e.store_mut().fail_writes_after(Some(cut));
        let mut crashed = false;
        for _ in 0..200 {
            if h000_upload(&e, node).is_none() {
                break;
            }
            match e.step(&mut w.env()) {
                Err(_) => {
                    crashed = true;
                    break;
                }
                Ok(StepOutcome::Idle { wake_at: Some(t) }) if t > w.clock.now_ns() => {
                    w.clock.set(t);
                }
                Ok(_) => {}
            }
        }
        if !crashed {
            println!("RC16 S1 cut={cut}: no stop before the upload left the journal; sweep ends");
            break;
        }
        let mut store = e.into_store();
        store.fail_writes_after(None);
        let marks: Vec<_> = [MountId("home".into()), MountId("team:1".into())]
            .iter()
            .filter_map(|m| {
                store
                    .mass_counted(m, crate::tree::Side::Remote, node)
                    .expect("ok")
                    .map(|_| m.clone())
            })
            .collect();
        let journaled = store.ops().expect("ok").iter().any(|o| o.node == node);
        let mut e = Engine::new(store, cfg.clone()).expect("ok");
        let v = super::e54_e61::run_to_question(&mut w, &mut e);
        let uploaded =
            w.remote.read_path(&["Team", "d", "h000.txt"]).as_deref() == Some(&b"dev h 0"[..]);
        println!(
            "RC16 S1 cut={cut}: marks of h000 at the stop {marks:?}, journaled {journaled}, question {}, uploaded {uploaded}",
            v.is_some()
        );
        if v.is_none() && uploaded {
            slipped.push(cut);
        }
    }
    assert!(
        slipped.is_empty(),
        "the upload ran in no count, with no question, after a stop at writes {slipped:?}"
    );
}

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
