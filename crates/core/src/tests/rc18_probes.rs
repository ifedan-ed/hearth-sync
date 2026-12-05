//! The twelfth review of the core fixes (docs/reviews/2026-12-05-core-fixes-12.md):
//! its scenes as written there. Each prints what it found; the review's
//! logs hold the runs. They use no item of the round under review, so
//! that the same file runs at ee790c3 and at 6b0b52f.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::ids::{MountId, NodeId};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpRow, OpState, Side};

/// Home's `h` with eight files and `k` with twelve, the share `Team` with
/// `x/t000..t004` and twelve more of its own; absolute threshold 6;
/// synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..8 {
        w.remote
            .client_write(&["h", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..12 {
        w.remote
            .client_write(&["k", &format!("k{i:03}.txt")], format!("k {i}").as_bytes());
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    for i in 0..5 {
        w.remote.client_write(
            &["Team", "x", &format!("x{i:03}.txt")],
            format!("x {i}").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    (w, e)
}

fn ops_of(e: &Engine<MemStore>, kind: OpKind) -> Vec<OpRow> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .filter(|o| o.kind == kind)
        .collect()
}

/// Steps without waking timers until `f` holds; whether it did.
fn step_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    mut f: impl FnMut(&World, &Engine<MemStore>) -> bool,
) -> bool {
    for _ in 0..2_000 {
        if f(w, e) {
            return true;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            _ => return f(w, e),
        }
    }
    f(w, e)
}

fn node_at(e: &Engine<MemStore>, path: &str) -> NodeId {
    e.observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().map(LocalPath::display).as_deref() == Some(path))
        .unwrap_or_else(|| panic!("no node at {path}"))
        .node
}

fn marks(e: &Engine<MemStore>, mount: &str, side: Side) -> Vec<NodeId> {
    e.store()
        .mass_counted_nodes(&MountId(mount.into()), side)
        .expect("ok")
}

fn mount_of(e: &Engine<MemStore>, n: NodeId) -> Option<MountId> {
    e.store().node(n).expect("ok").map(|r| r.mount)
}

/// Steps (waking timers) until `n` removals of Hearth wait in the journal,
/// each tried once at least.
fn removals_wait(w: &mut World, e: &mut Engine<MemStore>, n: usize) {
    for _ in 0..5_000 {
        let d = ops_of(e, OpKind::DeleteRemote);
        if d.len() == n
            && d.iter()
                .all(|o| o.attempt > 0 && o.state == OpState::Planned)
        {
            return;
        }
        step_or_wake(w, e);
    }
    panic!("{n} removals do not wait: {:?}", e.store().ops());
}

// ----- (b) a departed mount and the counts its changes were planned in -----

/// F-A. Five of Team's `x` removed on the device: counted in Team's count
/// (5, under the threshold 6), refused 503, waiting. Hearth moves `x` out
/// of the share into home's `h`: heard, the five items are home's now,
/// their operations still in the journal (planned in Team). Team then
/// leaves. The person removes two of home's own files. The five removals
/// and the two go in home: seven, over the line, so the engine asks
/// before the seventh (R1, the lead's ruling: a change counts where it is
/// carried out).
#[test]
fn rc18_a_change_planned_in_a_departed_mount_carried_out_in_home() {
    let (mut w, mut e) = world(18_001);
    let nodes: Vec<NodeId> = (0..5)
        .map(|i| node_at(&e, &format!("Team/x/x{i:03}.txt")))
        .collect();
    for _ in 0..200 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    for i in 0..5 {
        w.fs.remove(&["Team", "x", &format!("x{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "x"])));
    removals_wait(&mut w, &mut e, 5);
    println!(
        "RC18 A waiting: team marks {:?} counts {:?}",
        marks(&e, "team:1", Side::Remote),
        e.store().mass_counts()
    );
    w.remote.client_move(&["Team", "x"], &["h", "x"]);
    e.notify(Event::RemoteHint);
    let home = MountId("home".into());
    let heard = step_until(&mut w, &mut e, |_, e| {
        nodes
            .iter()
            .all(|n| mount_of(e, *n).as_ref() == Some(&home))
    });
    println!(
        "RC18 A move heard={heard}: removals still journaled {}",
        ops_of(&e, OpKind::DeleteRemote).len()
    );
    assert!(heard, "the move out of Team heard");
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    step_until(&mut w, &mut e, |_, _| false);
    let journaled: Vec<NodeId> = ops_of(&e, OpKind::DeleteRemote)
        .iter()
        .map(|o| o.node)
        .collect();
    println!(
        "RC18 A Team left: removals journaled {journaled:?} team marks {:?} home marks {:?} counts {:?}",
        marks(&e, "team:1", Side::Remote),
        marks(&e, "home", Side::Remote),
        e.store().mass_counts()
    );
    w.remote.faults.clear();
    for i in 0..2 {
        w.fs.remove(&["h", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["h"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    let gone_x = (0..5)
        .filter(|i| {
            w.remote
                .read_path(&["h", "x", &format!("x{i:03}.txt")])
                .is_none()
        })
        .count();
    let gone_h = (0..2)
        .filter(|i| {
            w.remote
                .read_path(&["h", &format!("h{i:03}.txt")])
                .is_none()
        })
        .count();
    println!(
        "RC18 A end: question {:?} removed from home on Hearth: x {gone_x} + own {gone_h}; home marks {:?} counts {:?}",
        v.as_ref().map(|v| &v.items),
        marks(&e, "home", Side::Remote),
        e.store().mass_counts()
    );
    assert!(
        gone_x + gone_h <= 6,
        "{} removed from home with no question (line 6)",
        gone_x + gone_h
    );
}

/// F-B. Five of home's `h` removed on the device: counted in home's count
/// (5), refused 503, waiting. Hearth moves `h` into the share Team: heard,
/// the five items are Team's now. Team leaves: their operations leave the
/// journal with it (nothing is removed through a mount the device left),
/// so the five are not carried out anywhere. The person then removes two
/// of home's `k`: two removals, under the line; asking "7" counts five
/// files that were never removed (the eleventh review's F2, the count of
/// the mount the changes were planned in).
#[test]
fn rc18_a_change_planned_in_home_dropped_with_a_departed_mount() {
    let (mut w, mut e) = world(18_002);
    let nodes: Vec<NodeId> = (0..5)
        .map(|i| node_at(&e, &format!("h/h{i:03}.txt")))
        .collect();
    for _ in 0..200 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    for i in 0..5 {
        w.fs.remove(&["h", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["h"])));
    removals_wait(&mut w, &mut e, 5);
    w.remote.client_move(&["h"], &["Team", "h"]);
    e.notify(Event::RemoteHint);
    let team = MountId("team:1".into());
    let heard = step_until(&mut w, &mut e, |_, e| {
        nodes
            .iter()
            .all(|n| mount_of(e, *n).as_ref() == Some(&team))
    });
    assert!(heard, "the move into Team heard");
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    step_until(&mut w, &mut e, |_, _| false);
    let journaled = ops_of(&e, OpKind::DeleteRemote).len();
    let home_marks = marks(&e, "home", Side::Remote);
    println!(
        "RC18 B Team left: removals journaled {journaled} home marks {home_marks:?} counts {:?}",
        e.store().mass_counts()
    );
    w.remote.faults.clear();
    for i in 0..2 {
        w.fs.remove(&["k", &format!("k{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["k"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e);
    let on_hearth_h = (0..5)
        .filter(|i| {
            w.remote
                .read_path(&["Team", "h", &format!("h{i:03}.txt")])
                .is_some()
        })
        .count();
    println!(
        "RC18 B end: question {:?} Team/h files still on Hearth {on_hearth_h}",
        v.as_ref().map(|v| &v.items)
    );
    assert!(
        v.is_none(),
        "two removals asked about as seven: five counted that were never carried out"
    );
}

// ----- (c) a wait for any operation under load -----

/// F-E. Team's `t000..t002` removed on the device and carried out (Team's
/// count 3); then `t003..t005` removed, refused 503, waiting (count 6, the
/// threshold: no question). Team leaves: the three not carried out leave
/// the count (3), the three carried out stay (the seventh review's M3).
/// Team comes back: `t003..t005` come down again. The person removes
/// `t006..t009`: seven, asked. The question's examples must name only
/// files that were or are being removed, not `t003..t005`, which are on
/// both sides.
#[test]
fn rc18_examples_of_a_count_a_departed_mount_lowered() {
    let (mut w, mut e) = world(18_005);
    for i in 0..3 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    for _ in 0..5_000 {
        if (0..3).all(|i| {
            w.remote
                .read_path(&["Team", &format!("t{i:03}.txt")])
                .is_none()
        }) {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    settle(&mut w, &mut e);
    for _ in 0..200 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    for i in 3..6 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    removals_wait(&mut w, &mut e, 3);
    println!("RC18 E waiting: counts {:?}", e.store().mass_counts());
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    step_until(&mut w, &mut e, |_, _| false);
    println!("RC18 E left: counts {:?}", e.store().mass_counts());
    w.remote.faults.clear();
    w.remote.mount_mut("team:1").listed = true;
    e.notify(Event::RemoteHint);
    let back = super::e54_e61::run_to_question(&mut w, &mut e);
    println!(
        "RC18 E back: question {:?} device t003 {} counts {:?}",
        back.as_ref().map(|v| &v.items),
        w.fs.exists(&["Team", "t003.txt"]),
        e.store().mass_counts()
    );
    assert!(back.is_none(), "asked at the return");
    for i in 6..10 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e).expect("seven asked");
    println!("RC18 E question {:?}", v.items);
    let shown_present: Vec<String> = v
        .items
        .iter()
        .flat_map(|i| i.examples.clone())
        .filter(|p| {
            let parts: Vec<&str> = p.split('/').collect();
            w.fs.exists(&parts) && w.remote.read_path(&parts).is_some()
        })
        .collect();
    assert!(
        shown_present.is_empty(),
        "the question names files on both sides, not being removed: {shown_present:?}"
    );
}

// ----- N5's other half: a new file moved to another folder between tries -----

/// F-F. A new `d/a.txt`'s creation is refused 503 once; before the retry
/// the person moves it to `e/a.txt` (same name, another folder) and writes
/// a new `d/a.txt`. Planned again from where it is: two creations in all,
/// each file where the person has it, nothing listed.
#[test]
fn rc18_a_new_file_moved_to_another_folder_between_two_tries() {
    let (mut w, mut e) = synced(
        18_006,
        VolumeRules::LINUX,
        &[(&["d", "x.txt"], b"x"), (&["e", "y.txt"], b"y")],
    );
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
    w.fs.rename(&["d", "a.txt"], &["e", "a.txt"]);
    w.fs.write(&["d", "a.txt"], b"second");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    settle(&mut w, &mut e);
    let log: Vec<String> = w.remote.log[from..].to_vec();
    let created = log.iter().filter(|r| *r == "create_file").count();
    println!(
        "RC18 F requests after the move: {log:?}; hearth d/a {:?} e/a {:?}; device {:?}",
        w.remote.read_path(&["d", "a.txt"]),
        w.remote.read_path(&["e", "a.txt"]),
        w.fs.user_files()
    );
    assert_eq!(
        w.remote.read_path(&["e", "a.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"second"[..])
    );
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_empty(&e.observe().expect("ok").problems);
    assert_eq!(created, 2, "{log:?}");
}

// ----- (e) a refused creation at the top of home and of a share -----

/// F-G. A new file at the top of home and one at the top of the share
/// Team, each creation refused 503 once: the retry (planned again or
/// sent again) ends in one file each on Hearth, a bounded run, nothing
/// listed; at most two creations each.
#[test]
fn rc18_a_refused_creation_at_the_top_of_a_mount() {
    let (mut w, mut e) = world(18_007);
    for _ in 0..2 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "create_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    let from = w.remote.log.len();
    w.fs.write(&["top.txt"], b"top");
    w.fs.write(&["Team", "top.txt"], b"team top");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    let created = w.remote.log[from..]
        .iter()
        .filter(|r| *r == "create_file")
        .count();
    println!("RC18 G {r:?}: create_file {created}");
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    assert_eq!(w.fs.user_files(), w.remote.files());
    assert_empty(&e.observe().expect("ok").problems);
    assert!(created <= 4, "{created} creations for two files");
}

// ----- (e) the stale-plan guard of `op_move_local`, counted by operations -----

// ----- The engine author's scenes for the twelfth review's F7 -----

/// F7 (n5-parent): a new `d/a.txt`'s creation is refused 503 once; before
/// the retry the person moves it, as it is, to `e/a.txt`. Nothing was
/// made, and the file is not where its creation was planned: it is
/// planned again from where it is, and created there, once. Sent at the
/// folder it left (the name and content alone checked), it was created in
/// `d` and then moved on Hearth: a create and a move where one create
/// does.
#[test]
fn rc18_f7_a_new_file_moved_as_it_is_between_two_tries_is_created_where_it_is() {
    let (mut w, mut e) = synced(
        18_101,
        VolumeRules::LINUX,
        &[(&["d", "x.txt"], b"x"), (&["e", "y.txt"], b"y")],
    );
    w.remote.faults.push_back(Fault::RefuseRequest(
        "create_file".into(),
        503,
        "unavailable".into(),
    ));
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let tried = step_until(&mut w, &mut e, |_, e| {
        ops_of(e, OpKind::UploadNew).iter().any(|o| o.attempt > 0)
    });
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["e", "a.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["e"])));
    settle(&mut w, &mut e);
    let log: Vec<String> = w.remote.log[from..].to_vec();
    assert_eq!(
        (
            log.iter().filter(|r| *r == "create_file").count(),
            log.iter().filter(|r| *r == "move").count()
        ),
        (1, 0),
        "{log:?}"
    );
    assert_eq!(
        w.remote.read_path(&["e", "a.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_converged(&w, &e);
}

/// F7 (f2-approvals-kept, f2-never-ends): seven of Team's files removed
/// on the device; the engine asks, the person approves; two removals a
/// pass, refused 503, wait, five not yet journaled. Team leaves: the two
/// leave the journal with it, never carried out, and every approval of it
/// ends, the five that stood for changes not yet journaled too; its
/// count, left with no mark, ends.
#[test]
fn rc18_f7_a_departed_mount_takes_its_approvals_and_its_empty_count() {
    let (mut w, e) = world(18_102);
    // Two operations a pass: most approved removals are not yet journaled
    // when the mount leaves, so only their approvals stand for them.
    let mut cfg = e.config().clone();
    cfg.max_ops_in_flight = 2;
    let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
    for i in 0..7 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e).expect("seven of the share ask");
    for _ in 0..200 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.approve_mass_change(v.token);
    removals_wait(&mut w, &mut e, 2);
    let team = MountId("team:1".into());
    assert_eq!(
        e.store()
            .mass_approved_nodes(&team, Side::Remote)
            .expect("ok")
            .len(),
        7,
        "approved: two waiting in the journal, five not yet journaled"
    );
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    step_until(&mut w, &mut e, |_, _| false);
    assert!(
        ops_of(&e, OpKind::DeleteRemote).is_empty(),
        "the removals left with the mount"
    );
    assert_eq!(
        e.store()
            .mass_approved_nodes(&team, Side::Remote)
            .expect("ok"),
        Vec::<NodeId>::new(),
        "an approval of a departed mount outlived it"
    );
    assert!(
        !e.store()
            .mass_counts()
            .expect("ok")
            .iter()
            .any(|r| r.mount == team),
        "a count with no mark outlived its mount: {:?}",
        e.store().mass_counts()
    );
}

/// The thirteenth review's F4 (f1-staying-ignored): an approval carried by
/// an operation that stays when its mount leaves. Seven of Team's files
/// are removed on the device (five of them in `x`); the engine asks, the
/// person approves, the removals are refused 503 and wait. Hearth moves
/// `x` into home's `h` (heard: those five items are home's now, their
/// removals still waiting), then Team leaves. The five removals stay, and
/// so do their approvals, until their own step finds them no longer as
/// shown and turns them back, to be counted in home (five, under its
/// line, so they go). With two of home's own files removed, home's count
/// reaches seven and asks. Ended with the departed mount, the approvals
/// left nothing to turn back: the five ran in no count, and two removals
/// asked nothing.
#[test]
fn rc19_f4_an_approval_carried_by_a_staying_removal_outlives_its_mount() {
    let (mut w, mut e) = world(18_104);
    for i in 0..5 {
        w.fs.remove(&["Team", "x", &format!("x{i:03}.txt")]);
    }
    for i in 0..2 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "x"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e).expect("seven of the share ask");
    for _ in 0..200 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.approve_mass_change(v.token);
    removals_wait(&mut w, &mut e, 7);
    let x0 = ops_of(&e, OpKind::DeleteRemote)
        .into_iter()
        .map(|o| o.node)
        .find(|n| {
            e.store()
                .node(*n)
                .expect("ok")
                .and_then(|r| r.remote)
                .is_some_and(|r| r.name == "x000.txt")
        })
        .expect("x000's removal waits");
    w.remote.client_move(&["Team", "x"], &["h", "x"]);
    e.notify(Event::RemoteHint);
    let heard = step_until(&mut w, &mut e, |_, e| {
        mount_of(e, x0) == Some(MountId("home".into()))
    });
    assert!(heard, "the move was heard");
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    let team = MountId("team:1".into());
    let left = step_until(&mut w, &mut e, |_, e| {
        e.store()
            .mounts()
            .expect("ok")
            .iter()
            .any(|m| m.id == team && !m.selected)
    });
    assert!(left, "Team's departure was heard");
    w.remote.faults.clear();
    for i in 0..2 {
        w.fs.remove(&["h", &format!("h{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["h"])));
    let asked = super::e54_e61::run_to_question(&mut w, &mut e);
    assert!(
        asked.is_some(),
        "the five went in no count: home's counts {:?}",
        e.store().mass_counts()
    );
}

/// The thirteenth review's F4 (f6-count-all): a count's number is what it
/// counted; an approved item that leaves it was taken out of the number
/// by the answer already. Seven of Team's files removed, asked, approved;
/// their removals refused 503, waiting. Two more of Team's files are then
/// edited on the device and uploaded over Hearth's: Team's count of
/// Hearth's side holds them, 2. Team leaves: the seven waiting removals
/// leave with it, their approvals with them; the two carried out stay,
/// and the count still says 2.
#[test]
fn rc19_f4_approved_items_leaving_a_count_leave_its_number_as_it_is() {
    let (mut w, mut e) = world(18_105);
    for i in 0..7 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let v = super::e54_e61::run_to_question(&mut w, &mut e).expect("seven of the share ask");
    for _ in 0..500 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.approve_mass_change(v.token);
    removals_wait(&mut w, &mut e, 7);
    for i in 7..9 {
        w.fs.write(&["Team", &format!("t{i:03}.txt")], b"edited here");
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    for _ in 0..2_000 {
        if (7..9).all(|i| {
            w.remote
                .read_path(&["Team", &format!("t{i:03}.txt")])
                .as_deref()
                == Some(&b"edited here"[..])
        }) {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    let team = MountId("team:1".into());
    let count = |e: &Engine<MemStore>| {
        e.store()
            .mass_counts()
            .expect("ok")
            .into_iter()
            .find(|r| r.mount == team && r.side == Side::Remote)
            .map(|r| r.count)
    };
    assert_eq!(count(&e), Some(2), "{:?}", e.store().mass_counts());
    assert_eq!(
        ops_of(&e, OpKind::DeleteRemote).len(),
        7,
        "the seven still wait"
    );
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    let left = step_until(&mut w, &mut e, |_, e| {
        e.store()
            .mounts()
            .expect("ok")
            .iter()
            .any(|m| m.id == team && !m.selected)
    });
    assert!(left, "Team's departure was heard");
    assert_eq!(
        count(&e),
        Some(2),
        "the count's number after the approved items left: {:?}",
        e.store().mass_counts()
    );
}
