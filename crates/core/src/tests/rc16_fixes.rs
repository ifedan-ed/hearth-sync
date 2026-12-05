//! Scenes for the tenth review's findings (docs/reviews/2026-12-05-core-fixes-10.md
//! on the review's branch) beyond the reviewer's own (`rc16_probes`):
//! each fails at e14e907 or on the mutant the review found surviving.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::ids::{MountId, NodeId};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpState};

/// Home's `d` with 8 files and the share `Team` with 12, absolute
/// threshold 6, synced.
fn two_mounts(seed: u64) -> (World, Engine<MemStore>, crate::config::Config) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..8 {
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

/// The uploads in the journal.
fn uploads(e: &Engine<MemStore>) -> Vec<crate::tree::OpRow> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .filter(|o| o.kind == OpKind::Upload)
        .collect()
}

/// How many of `d`'s files Hearth holds with the device's edit, in the
/// share (after the move).
fn edits_in_the_share(w: &World) -> usize {
    (0..7)
        .filter(|i| {
            w.remote
                .read_path(&["Team", "d", &format!("h{i:03}.txt")])
                .is_some_and(|c| c.starts_with(b"dev"))
        })
        .count()
}

/// Seven of `d`'s eight files edited on the device: home's count asks,
/// the person approves; every upload is refused 503 once and waits, not
/// begun; Hearth moves `d` into the share and the engine hears it while
/// they wait. Returns the nodes of the edited files.
fn approved_then_moved(w: &mut World, e: &mut Engine<MemStore>) -> Vec<NodeId> {
    for i in 0..7 {
        w.fs.write(
            &["d", &format!("h{i:03}.txt")],
            format!("dev h {i}").as_bytes(),
        );
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let v = super::e54_e61::run_to_question(w, e).expect("seven of eight ask");
    for _ in 0..7 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "replace_content".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.approve_mass_change(v.token);
    let mut waiting = false;
    for _ in 0..400 {
        e.step(&mut w.env()).expect("ok");
        let ups = uploads(e);
        if ups.len() == 7
            && ups
                .iter()
                .all(|o| o.state == OpState::Planned && o.attempt > 0)
        {
            waiting = true;
            break;
        }
    }
    assert!(waiting, "the approved uploads wait: {:?}", uploads(e));
    let nodes: Vec<NodeId> = uploads(e).iter().map(|o| o.node).collect();
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    let mut heard = false;
    for _ in 0..200 {
        heard = nodes.iter().all(|n| {
            e.store()
                .node(*n)
                .expect("ok")
                .is_some_and(|r| r.mount == MountId("team:1".into()))
        });
        if heard {
            break;
        }
        assert_eq!(
            uploads(e).len(),
            7,
            "an upload ran before the move was heard"
        );
        e.step(&mut w.env()).expect("ok");
    }
    assert!(heard, "the move was heard");
    nodes
}

/// F1's twin, the approvals' half of point 5: seven approved uploads of
/// home's files wait when Hearth moves their folder into the share. The
/// approvals are no longer as shown; with no stop, the uploads go back to
/// the plan and the share's count asks (seven of twenty). A stop at every
/// write of that step: the next start still asks before any of them is
/// carried out. Ending the approvals in one commit and turning back in
/// the next left, after a stop between, uploads in the journal with no
/// approval and no mark, carried out with no question.
#[test]
fn rc16_f1_a_stop_between_ending_approvals_and_the_turn_back() {
    let (mut w, mut e, _) = two_mounts(16_101);
    approved_then_moved(&mut w, &mut e);
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    assert!(v.is_some(), "with no stop, the share asks");
    assert_eq!(edits_in_the_share(&w), 0, "before any upload");
    let mut slipped = Vec::new();
    let mut swept = false;
    for cut in 0..400 {
        let (mut w, mut e, cfg) = two_mounts(16_101);
        approved_then_moved(&mut w, &mut e);
        e.store_mut().fail_writes_after(Some(cut));
        let mut crashed = false;
        for _ in 0..400 {
            if uploads(&e).is_empty() {
                break;
            }
            match e.step(&mut w.env()) {
                Err(_) => {
                    crashed = true;
                    break;
                }
                Ok(StepOutcome::Paused(_)) => break,
                Ok(StepOutcome::Idle { wake_at: Some(t) }) => {
                    use crate::env::Clock;
                    if t > w.clock.now_ns() {
                        w.clock.set(t);
                    }
                }
                Ok(_) => {}
            }
        }
        if !crashed {
            swept = true;
            break;
        }
        let mut store = e.into_store();
        store.fail_writes_after(None);
        let mut e = Engine::new(store, cfg).expect("ok");
        let asked = super::e54_e61::run_to_question(&mut w, &mut e).is_some();
        let before = edits_in_the_share(&w);
        if !asked || before > 0 {
            slipped.push((cut, asked, before));
        }
    }
    assert!(swept, "the sweep reached a run with no stop");
    assert!(
        slipped.is_empty(),
        "after a stop at these writes (cut, asked, carried out before the question): {slipped:?}"
    );
}

/// The node of a file by its path on the device.
fn node_at(e: &Engine<MemStore>, path: &str) -> NodeId {
    e.observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().map(LocalPath::display).as_deref() == Some(path))
        .unwrap_or_else(|| panic!("no node at {path}"))
        .node
}

/// The count of a mount on Hearth's side, if any.
fn remote_count(e: &Engine<MemStore>, mount: &str) -> Option<crate::tree::MassCountRow> {
    e.store()
        .mass_counts()
        .expect("ok")
        .into_iter()
        .find(|r| r.mount == MountId(mount.into()) && r.side == crate::tree::Side::Remote)
}

/// The tenth review's F5 (g3): an item the mount it is in now counts too
/// stays in the old count. `d/h000.txt` is edited and uploaded in home
/// (home's count holds it); Hearth moves `d` into the share; the person
/// edits the file again, and the share counts that upload. At its step
/// the old mark in home's count is of a change carried out there, which
/// stays that count's: home's count keeps it.
#[test]
fn rc16_f5_a_change_carried_out_in_the_old_mount_stays_in_its_count() {
    let (mut w, mut e, _) = two_mounts(16_111);
    let node = node_at(&e, "d/h000.txt");
    w.fs.write(&["d", "h000.txt"], b"dev 1");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    let home = MountId("home".into());
    let marked = |e: &Engine<MemStore>| {
        e.store()
            .mass_counted(&home, crate::tree::Side::Remote, node)
            .expect("ok")
            .is_some()
    };
    assert!(marked(&e), "home's count holds the first upload");
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "d", "h000.txt"], b"dev 2");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "d"])));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "d", "h000.txt"]).as_deref(),
        Some(&b"dev 2"[..])
    );
    assert!(
        marked(&e),
        "home's count lost a change carried out in it: {:?}",
        e.store().mass_counts()
    );
}

/// The tenth review's F5 (g4): the count is the number of its marks
/// (docs/core-design.md, point 1). `d/h000.txt`'s upload, counted in
/// home's count, waits (refused once) when Hearth moves `d` into the
/// share; it leaves home's count, and home's number goes down with it.
#[test]
fn rc16_f5_a_count_left_by_an_item_counts_one_fewer() {
    let (mut w, mut e, _) = two_mounts(16_112);
    let node = node_at(&e, "d/h000.txt");
    w.remote.faults.push_back(Fault::RefuseRequest(
        "replace_content".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "h000.txt"], b"dev 1");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut waiting = false;
    for _ in 0..200 {
        e.step(&mut w.env()).expect("ok");
        waiting = uploads(&e)
            .iter()
            .any(|o| o.node == node && o.state == OpState::Planned && o.attempt > 0);
        if waiting {
            break;
        }
    }
    assert!(waiting, "the upload waits");
    assert_eq!(remote_count(&e, "home").map(|r| r.count), Some(1));
    w.remote.client_move(&["d"], &["Team", "d"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let home = MountId("home".into());
    let marks = e
        .store()
        .mass_counted_nodes(&home, crate::tree::Side::Remote)
        .expect("ok")
        .len();
    assert_eq!(marks, 0, "the item left home's count");
    // And a count left with no mark ends (the thirteenth review, N4).
    assert!(
        remote_count(&e, "home").is_none(),
        "home's count stands with no mark behind it: {:?}",
        e.store().mass_counts()
    );
}

/// The tenth review's F5 (g8): a change carried out stamps the quiet day
/// of the count that holds it, and no other. Home's count takes one
/// upload; twenty hours later the share's count takes one; five hours
/// after that (a day and an hour since home's last change) home's count
/// has run out. Stamped by any counted change of the side, it would never
/// run out while anything else syncs.
#[test]
fn rc16_f5_a_change_in_another_count_does_not_keep_a_count_running() {
    let (mut w, mut e, _) = two_mounts(16_113);
    let hour = 3_600_000_000_000;
    w.fs.write(&["d", "h000.txt"], b"dev 1");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert!(remote_count(&e, "home").is_some(), "home's count holds it");
    w.clock.advance(20 * hour);
    w.fs.write(&["Team", "t000.txt"], b"dev t");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(
        remote_count(&e, "team:1").is_some(),
        "the share's count holds it"
    );
    w.clock.advance(5 * hour);
    w.fs.write(&["Team", "t001.txt"], b"dev t 1");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(
        remote_count(&e, "home").is_none(),
        "home's count did not run out a day and an hour after its last change: {:?}",
        e.store().mass_counts()
    );
}

/// The tenth review's F7: E84's folder half. A new folder's creation
/// reaches Hearth, and a power cut takes the record of the answer (the
/// operation itself was durable before the request went). The folder is
/// still where it was made. At the next start the creation is settled
/// from the feed first and the folder Hearth made is adopted: no second
/// `make_folder` (which Hearth would refuse 409 `exists`).
#[test]
fn rc16_f7_a_folder_whose_answer_was_lost_is_adopted_where_it_stands() {
    let (mut w, mut e) = synced(16_114, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.mkdir_all(&["d", "new"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    for _ in 0..BOUND {
        if w.remote.id_at(&["d", "new"]).is_some() {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(w.remote.id_at(&["d", "new"]).is_some(), "Hearth made it");
    let mut store = e.into_store();
    store.lose_unsynced(0);
    assert!(
        store
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::MkdirRemote),
        "the creation is still in the journal"
    );
    let from = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let made = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "make_folder")
        .count();
    assert_eq!(made, 0, "made again: {:?}", &w.remote.log[from..]);
    assert!(w.remote.repeated.is_empty(), "{:?}", w.remote.repeated);
    assert_converged(&w, &e);
}

/// The eleventh review's F4 (m5): a new file's creation reaches Hearth
/// and its answer is lost while the engine runs on (no stop). Its next
/// try comes before the feed has brought the creation's echo (the feed's
/// reads are refused 503 three times): it waits for the feed, finds the
/// file Hearth made and adopts it. Sent again at
/// once, the create would be refused 409 `exists`.
#[test]
fn rc17_m5_a_creation_whose_answer_is_lost_waits_for_the_feed() {
    let (mut w, mut e) = synced(16_115, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("create_file".into()));
    // The feed is not read for a while after: the creation's retry comes
    // first.
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "changes".into(),
            503,
            "unavailable".into(),
        ));
    }
    w.fs.write(&["d", "new.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let sent = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    assert_eq!(sent, 1, "{:?}", &w.remote.log[from..]);
    assert!(w.remote.repeated.is_empty(), "{:?}", w.remote.repeated);
    assert!(w.remote.faults.is_empty(), "the answer was lost");
    assert_converged(&w, &e);
}

/// The eleventh review's N4: `d/h000.txt`'s upload, counted in home's
/// count, waits (refused once) when Hearth moves `d` into the share; at
/// its step it goes back to the plan and its mark leaves home's count. A
/// stop at every write of that step, then a start and a run to rest: the
/// file is counted once, in the share, and home's count holds no mark of
/// it. In two commits (going back, then the marks' end) a stop between
/// left the mark standing in home's count, a false number there.
#[test]
fn rc17_n4_a_stop_inside_the_turn_back_leaves_no_mark_in_the_count_left() {
    let setup_moved = |seed| {
        let (mut w, mut e, cfg) = two_mounts(seed);
        let node = node_at(&e, "d/h000.txt");
        w.remote.faults.push_back(Fault::RefuseRequest(
            "replace_content".into(),
            503,
            "unavailable".into(),
        ));
        w.fs.write(&["d", "h000.txt"], b"dev 1");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let mut waiting = false;
        for _ in 0..200 {
            e.step(&mut w.env()).expect("ok");
            waiting = uploads(&e)
                .iter()
                .any(|o| o.node == node && o.state == OpState::Planned && o.attempt > 0);
            if waiting {
                break;
            }
        }
        assert!(waiting, "the upload waits");
        w.remote.client_move(&["d"], &["Team", "d"]);
        e.notify(Event::RemoteHint);
        for _ in 0..200 {
            if e.store()
                .node(node)
                .expect("ok")
                .is_some_and(|r| r.mount == MountId("team:1".into()))
            {
                break;
            }
            assert!(
                !uploads(&e).is_empty(),
                "the upload ran before the move was heard"
            );
            e.step(&mut w.env()).expect("ok");
        }
        (w, e, cfg, node)
    };
    let home = MountId("home".into());
    let mut stale = Vec::new();
    let mut swept = false;
    for cut in 0..200 {
        let (mut w, mut e, cfg, node) = setup_moved(16_116);
        e.store_mut().fail_writes_after(Some(cut));
        let mut crashed = false;
        for _ in 0..400 {
            if uploads(&e).is_empty() {
                break;
            }
            match e.step(&mut w.env()) {
                Err(_) => {
                    crashed = true;
                    break;
                }
                Ok(StepOutcome::Idle { wake_at: Some(t) }) => {
                    use crate::env::Clock;
                    if t > w.clock.now_ns() {
                        w.clock.set(t);
                    }
                }
                Ok(_) => {}
            }
        }
        if !crashed {
            swept = true;
            break;
        }
        let mut store = e.into_store();
        store.fail_writes_after(None);
        let mut e = Engine::new(store, cfg).expect("ok");
        let _ = super::e54_e61::run_to_question(&mut w, &mut e);
        let marked = e
            .store()
            .mass_counted(&home, crate::tree::Side::Remote, node)
            .expect("ok")
            .is_some_and(|m| !m.approved);
        if marked {
            stale.push(cut);
        }
    }
    assert!(swept, "the sweep reached a run with no stop");
    assert!(
        stale.is_empty(),
        "home's count kept the mark of a change carried out in the share, after a stop at writes {stale:?}"
    );
}

/// The eleventh review's N5: a new file's creation is refused 503 once;
/// before the retry the person renames it to `b.txt` and writes a new
/// `a.txt`. Nothing was made, and the file is no longer where its
/// creation was planned: it is planned again from where it is, as a
/// folder is. Two creations in all after the rename, one per file; sent
/// at the name it left, the old operation made a third.
#[test]
fn rc17_n5_a_file_renamed_between_two_tries_is_planned_again() {
    let (mut w, mut e) = synced(16_117, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "create_file".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut tried = false;
    for _ in 0..200 {
        e.step(&mut w.env()).expect("ok");
        tried = e
            .store()
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::UploadNew && o.attempt > 0);
        if tried {
            break;
        }
    }
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["d", "b.txt"]);
    w.fs.write(&["d", "a.txt"], b"second");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    let created = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    assert_eq!(created, 2, "{:?}", &w.remote.log[from..]);
    assert_eq!(
        w.remote.read_path(&["d", "b.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"second"[..])
    );
    assert_converged(&w, &e);
}
