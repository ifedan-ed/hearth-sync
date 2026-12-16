//! R53 (docs/sync.md 3.17, Q8): names swapped or rotated on the device are
//! carried through on Hearth as one journalled operation, through one
//! transient name: one member steps aside, the others take the places the
//! one before them left, the first goes last to its place. Every move is
//! by id with its condition; the transient name is never a synced place;
//! a refusal in the middle sends the operation back; a stop anywhere is
//! finished or undone. Each test is named after the plan's.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::observe::Observation;
use crate::remote::{Details, Lock};
use crate::testkit::Fault;
use crate::tree::ProblemKind;

fn obs(e: &Engine<MemStore>) -> Observation {
    e.observe().expect("observable")
}

/// How many requests of this name were sent since `from`.
fn count(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// Whether a name has R53's transient form.
fn transient(name: &str) -> bool {
    name.contains(" (swap ")
}

/// No base and no name on the disk holds a transient name (R53 point 3:
/// it is never recorded as a synced place).
fn assert_no_transient_base(e: &Engine<MemStore>) {
    for n in obs(e).nodes {
        if let Some(s) = &n.synced {
            assert!(!transient(&s.name), "a transient base: {n:?}");
        }
    }
}

/// Steps until `name` was sent `k` times since `from`, checking after every
/// step that no base holds the transient name.
fn step_until_sent(w: &mut World, e: &mut Engine<MemStore>, from: usize, name: &str, k: usize) {
    let mut steps = 0;
    while count(w, from, name) < k {
        steps += 1;
        assert!(steps < BOUND, "{name} was not sent {k} times");
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
        assert_no_transient_base(e);
    }
}

/// The ids of Hearth's entries at these paths.
fn ids<const N: usize>(w: &World, paths: [&[&str]; N]) -> [crate::ids::RemoteId; N] {
    paths.map(|p| w.remote.id_at(p).expect("on Hearth"))
}

/// Two folders swapped on the device: `x` takes `y`'s name, `y` `x`'s.
fn swap_xy(w: &mut World) {
    w.fs.rename(&["x"], &["t"]);
    w.fs.rename(&["y"], &["x"]);
    w.fs.rename(&["t"], &["y"]);
}

fn two_folders(seed: u64) -> (World, Engine<MemStore>) {
    synced(
        seed,
        VolumeRules::LINUX,
        &[(&["x", "in-x"], b"x"), (&["y", "in-y"], b"y")],
    )
}

/// swap-two-folders: the device swaps the two names and makes `y/new`.
/// Settled, Hearth's `x` holds `in-y`, its `y` holds `in-x` and `new`, the
/// entries kept their ids, three moves and one upload were sent and no
/// delete, nothing is listed, and no base ever held the transient name.
/// On 07600c4 the step aside recorded the transient place as the base.
#[test]
fn r53_swap_two_folders() {
    let (mut w, mut e) = two_folders(5301);
    let [x, y] = ids(&w, [&["x"], &["y"]]);
    swap_xy(&mut w);
    w.fs.write(&["y", "new"], b"made after the swap");
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 3);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["y"]), Some(x));
    assert_eq!(w.remote.id_at(&["x"]), Some(y));
    assert_eq!(
        w.remote.read_path(&["x", "in-y"]).as_deref(),
        Some(&b"y"[..])
    );
    assert_eq!(
        w.remote.read_path(&["y", "in-x"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_eq!(count(&w, before, "move"), 3);
    assert_eq!(count(&w, before, "create_file"), 1);
    assert_eq!(
        count(&w, before, "delete_file") + count(&w, before, "delete_folder"),
        0
    );
    assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
    assert!(w.remote.files().keys().all(|k| !transient(k)));
    assert_no_transient_base(&e);
}

/// swap-killed: the same with the device stopped after each request in
/// turn (and the request's answer lost at the stop, as when the power goes
/// with the request on the wire): after the restart the run settles the
/// same way, and no name on Hearth keeps the transient form.
#[test]
fn r53_swap_killed() {
    // How many requests the swap takes without a stop.
    let (mut w, mut e) = two_folders(5302);
    swap_xy(&mut w);
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let total = w.remote.log.len() - from;
    assert!(total >= 3, "{total}");
    for k in 1..=total {
        for lost in [false, true] {
            let (mut w, mut e) = two_folders(5302);
            let [x, y] = ids(&w, [&["x"], &["y"]]);
            swap_xy(&mut w);
            e.notify(Event::WatcherOverflow);
            let from = w.remote.log.len();
            let mut steps = 0;
            while w.remote.log.len() - from < k {
                steps += 1;
                assert!(steps < BOUND);
                if lost && w.remote.log.len() - from == k - 1 {
                    w.remote.faults.push_back(Fault::LostAfter);
                }
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            w.remote.faults.clear();
            let store = e.into_store();
            let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            assert_eq!(w.remote.id_at(&["y"]), Some(x.clone()), "stop after {k}");
            assert_eq!(w.remote.id_at(&["x"]), Some(y.clone()), "stop after {k}");
            assert!(
                obs(&e).problems.is_empty(),
                "stop after {k}: {:?}",
                obs(&e).problems
            );
            assert!(w.remote.files().keys().all(|n| !transient(n)));
            assert_no_transient_base(&e);
        }
    }
}

/// A lock refusal of the next move.
fn lock_next_move(w: &mut World) {
    let details = Details {
        lock: Some(Lock {
            by: "someone".into(),
            kind: "edit".into(),
            until_us: None,
        }),
        ..Details::default()
    };
    w.remote.faults.push_back(Fault::RefuseWith(
        "move".into(),
        423,
        "locked".into(),
        Box::new(details),
    ));
}

/// swap-locked: a lock refuses the second move: the next request moves
/// the first member back from the transient name, both are listed
/// `refused:locked`, Hearth's names are as before; and the swap is
/// carried through when the lock is gone (the slow timer tries again).
#[test]
fn r53_swap_locked() {
    let (mut w, mut e) = two_folders(5303);
    let [x, y] = ids(&w, [&["x"], &["y"]]);
    swap_xy(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 1);
    lock_next_move(&mut w);
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "the lock was met");
    // Aside, refused, back.
    assert_eq!(count(&w, before, "move"), 3);
    assert_eq!(w.remote.id_at(&["x"]), Some(x.clone()));
    assert_eq!(w.remote.id_at(&["y"]), Some(y.clone()));
    let kinds: Vec<ProblemKind> = obs(&e).problems.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, vec![ProblemKind::Locked, ProblemKind::Locked]);
    assert_no_transient_base(&e);
    // The lock is gone; the slow timer comes.
    let wake = World::config(VolumeRules::LINUX).problem_retry_s;
    w.clock
        .advance(i64::try_from(wake).expect("small") * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["y"]), Some(x));
    assert_eq!(w.remote.id_at(&["x"]), Some(y));
    assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
}

/// Three files rotated on the device: `a` takes `b`'s name, `b` `c`'s,
/// `c` `a`'s.
fn rotate_abc(w: &mut World) {
    w.fs.rename(&["a.txt"], &["t"]);
    w.fs.rename(&["c.txt"], &["a.txt"]);
    w.fs.rename(&["b.txt"], &["c.txt"]);
    w.fs.rename(&["t"], &["b.txt"]);
}

fn three_files(seed: u64) -> (World, Engine<MemStore>) {
    synced(
        seed,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"A"), (&["b.txt"], b"B"), (&["c.txt"], b"C")],
    )
}

/// rotate-three: three files rotated: four moves, each file's entry
/// keeps its id and its content, no transfer.
// Short names as the tests use them throughout: `w` the world, `e` the
// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
#[test]
fn r53_rotate_three() {
    let (mut w, mut e) = three_files(5304);
    let [a, b, c] = ids(&w, [&["a.txt"], &["b.txt"], &["c.txt"]]);
    rotate_abc(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 4);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(count(&w, before, "move"), 4);
    assert_eq!(w.remote.id_at(&["b.txt"]), Some(a));
    assert_eq!(w.remote.id_at(&["c.txt"]), Some(b));
    assert_eq!(w.remote.id_at(&["a.txt"]), Some(c));
    assert_eq!(w.remote.read_path(&["b.txt"]).as_deref(), Some(&b"A"[..]));
    assert_eq!(
        count(&w, before, "create_file") + count(&w, before, "read"),
        0
    );
    assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
    assert_no_transient_base(&e);
}

/// rotate-three-locked: the third move is refused 423: two moves back,
/// every name on Hearth as before, all three listed.
#[test]
fn r53_rotate_three_locked() {
    let (mut w, mut e) = three_files(5305);
    let before_ids = ids(&w, [&["a.txt"], &["b.txt"], &["c.txt"]]);
    rotate_abc(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 2);
    lock_next_move(&mut w);
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "the lock was met");
    // Two answered, one refused, two back.
    assert_eq!(count(&w, before, "move"), 5);
    assert_eq!(ids(&w, [&["a.txt"], &["b.txt"], &["c.txt"]]), before_ids);
    let kinds: Vec<ProblemKind> = obs(&e).problems.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, vec![ProblemKind::Locked; 3]);
    assert_no_transient_base(&e);
    assert!(w.remote.files().keys().all(|n| !transient(n)));
}

/// swap-last-refused: the move from the transient name is refused: the
/// other goes back, then the first.
#[test]
fn r53_swap_last_refused() {
    let (mut w, mut e) = two_folders(5306);
    let before_ids = ids(&w, [&["x"], &["y"]]);
    swap_xy(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 2);
    lock_next_move(&mut w);
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "the lock was met");
    assert_eq!(count(&w, before, "move"), 5);
    assert_eq!(ids(&w, [&["x"], &["y"]]), before_ids);
    assert_no_transient_base(&e);
    assert!(w.remote.files().keys().all(|n| !transient(n)));
}

/// swap-renamed-on-web: the web renames the item under the transient name
/// before the last move: no further move of the operation is sent, the
/// web's name stands on Hearth and on the device, and nothing is lost.
#[test]
fn r53_swap_renamed_on_web() {
    let (mut w, mut e) = two_folders(5307);
    let x = w.remote.id_at(&["x"]).expect("on Hearth");
    swap_xy(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 2);
    // The item under the transient name is renamed on the web.
    let aside = w
        .remote
        .files()
        .keys()
        .find(|k| transient(k))
        .and_then(|k| k.split('/').next().map(str::to_owned))
        .expect("the first member is aside");
    w.remote.client_move(&[aside.as_str()], &["web name"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // The feed showed the rename before the last move: nothing more of the
    // operation was sent, and the other member stays where the person put
    // it.
    assert_eq!(count(&w, before, "move"), 2);
    assert_eq!(w.remote.id_at(&["web name"]), Some(x));
    assert_eq!(
        w.fs.read_file(&["web name", "in-x"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_eq!(w.fs.read_file(&["x", "in-y"]).as_deref(), Some(&b"y"[..]));
    assert_nothing_lost(&w, &[b"x", b"y"]);
    assert_no_transient_base(&e);
}

/// The way back refused (R53 point 6): the second move is refused, and so
/// is the move back from the transient name (a lock set in the window),
/// and the other member's own move after that. The item stays on Hearth
/// under the transient name, listed `swap_interrupted`, never recorded as
/// synced there; once the lock is gone and the other member has left its
/// name, it moves to its place on the device by itself.
#[test]
fn r53_swap_interrupted_until_its_place_is_free() {
    let (mut w, mut e) = two_folders(5308);
    let x = w.remote.id_at(&["x"]).expect("on Hearth");
    swap_xy(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 1);
    lock_next_move(&mut w);
    lock_next_move(&mut w);
    lock_next_move(&mut w);
    // Aside, the second refused, the way back refused, the other's own
    // move refused.
    step_until_sent(&mut w, &mut e, before, "move", 4);
    let mut steps = 0;
    let listed = |e: &Engine<MemStore>| {
        let mut k: Vec<ProblemKind> = obs(e).problems.iter().map(|p| p.kind).collect();
        k.sort_by_key(|k| k.code());
        k
    };
    while listed(&e) != vec![ProblemKind::Locked, ProblemKind::SwapInterrupted] {
        steps += 1;
        assert!(
            steps < 100,
            "{:?} {:?}",
            obs(&e).problems,
            &w.remote.log[before..]
        );
        e.step(&mut w.env()).expect("ok");
        assert_no_transient_base(&e);
    }
    assert!(w.remote.faults.is_empty(), "the refusals were met");
    assert!(w.remote.files().keys().any(|k| transient(k)));
    assert_no_transient_base(&e);
    // Time passes; the slow timer moves the other member to `x`, and the
    // item then finds its place on the device (`y`).
    for _ in 0..20 {
        w.clock.advance(600 * 1_000_000_000);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
    }
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["y"]), Some(x));
    assert!(w.remote.files().keys().all(|n| !transient(n)));
    assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
}

/// Review 2026-11-29 finding 12 (R53 points 6 and 7, R15): two files
/// swapped on the device; the second move, the way back and the other's
/// own move are refused for a lock, so the first is interrupted under the
/// transient name. The web then edits it there, which gives it a new etag:
/// the interrupted step's move is refused 412. The entry is still under
/// the transient name, so it is still the operation's: the member takes
/// its present condition and stays listed, and once its place is free it
/// moves there with the web's content. Before, the 412 ended the operation
/// and the planner followed Hearth, renaming the person's file on the
/// device to the transient name, settled there unlisted.
#[test]
fn r53_an_interrupted_member_edited_on_the_web_stays_the_operations() {
    let (mut w, mut e) = synced(
        5312,
        VolumeRules::LINUX,
        &[(&["x.txt"], b"x"), (&["y.txt"], b"y")],
    );
    w.fs.rename(&["x.txt"], &["t.txt"]);
    w.fs.rename(&["y.txt"], &["x.txt"]);
    w.fs.rename(&["t.txt"], &["y.txt"]);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 1);
    lock_next_move(&mut w);
    lock_next_move(&mut w);
    lock_next_move(&mut w);
    step_until_sent(&mut w, &mut e, before, "move", 4);
    let interrupted = |e: &Engine<MemStore>| {
        obs(e)
            .problems
            .iter()
            .any(|p| p.kind == ProblemKind::SwapInterrupted)
    };
    let mut steps = 0;
    while !interrupted(&e) {
        steps += 1;
        assert!(steps < 100, "{:?}", obs(&e).problems);
        e.step(&mut w.env()).expect("ok");
    }
    let aside = w
        .remote
        .files()
        .into_keys()
        .find(|k| transient(k))
        .expect("under the transient name");
    w.remote
        .client_write(&[aside.as_str()], b"x, edited on the web");
    for _ in 0..20 {
        w.clock.advance(600 * 1_000_000_000);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_no_transient_base(&e);
        if w.remote.files().keys().any(|k| transient(k)) {
            assert!(interrupted(&e), "a transient name on Hearth, unlisted");
        }
    }
    assert_converged(&w, &e);
    assert!(w.remote.files().keys().all(|n| !transient(n)));
    assert_eq!(
        w.remote.read_path(&["y.txt"]).as_deref(),
        Some(&b"x, edited on the web"[..])
    );
    assert_eq!(w.remote.read_path(&["x.txt"]).as_deref(), Some(&b"y"[..]));
    assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
}

/// Review 2026-11-29 finding 13 (contract 6.6 rule 9): a circle's answer
/// is held to the rules of a single move. Two files are swapped; after the
/// first goes aside, the server's past changes under it (its id now names
/// a folder). The answer to its last move names a folder where a file is
/// held: it cannot be true, so it is not applied, the operation is
/// dropped, and the mount is resynced. Before, the answer was applied as
/// the member's picture.
#[test]
fn r53_a_circles_answer_of_another_kind_is_not_applied() {
    let (mut w, mut e) = synced(
        5313,
        VolumeRules::LINUX,
        &[(&["x.txt"], b"x"), (&["y.txt"], b"y")],
    );
    w.fs.rename(&["x.txt"], &["t.txt"]);
    w.fs.rename(&["y.txt"], &["x.txt"]);
    w.fs.rename(&["t.txt"], &["y.txt"]);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 1);
    let aside = w
        .remote
        .files()
        .into_keys()
        .find(|k| transient(k))
        .expect("under the transient name");
    let id = w.remote.id_at(&[aside.as_str()]).expect("on Hearth");
    w.remote.dishonest_retype(&[aside.as_str()]);
    step_until_sent(&mut w, &mut e, before, "move", 3);
    let applied = obs(&e).nodes.into_iter().any(|n| {
        n.remote
            .as_ref()
            .is_some_and(|r| r.id == id && r.kind == crate::ids::Kind::Folder)
    });
    assert!(!applied, "an answer that cannot be true was applied");
    assert!(obs(&e).ops.is_empty(), "{:?}", obs(&e).ops);
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"x", b"y"]);
}

/// The fifteenth review's note on the slow-retry hold (read only): a held
/// `SwapRemote` is dropped whole, but the hold clears only its own node,
/// so a circle with a locked member could leave its other members
/// planned and unlisted. As `r53_swap_locked`, then, before the slow
/// period, the person's folder is read again, which plans both members
/// again: both stay listed `locked`, the run settles, and nothing is sent
/// until the slow timer's retry.
#[test]
fn rc21_a_held_circle_keeps_every_member_listed() {
    let (mut w, mut e) = two_folders(5313);
    swap_xy(&mut w);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    step_until_sent(&mut w, &mut e, before, "move", 1);
    lock_next_move(&mut w);
    settle(&mut w, &mut e);
    let kinds = |e: &Engine<MemStore>| -> Vec<ProblemKind> {
        obs(e).problems.iter().map(|p| p.kind).collect()
    };
    assert_eq!(kinds(&e), vec![ProblemKind::Locked, ProblemKind::Locked]);
    let sent = count(&w, before, "move");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(
        kinds(&e),
        vec![ProblemKind::Locked, ProblemKind::Locked],
        "{:?}",
        obs(&e).problems
    );
    assert_eq!(
        count(&w, before, "move"),
        sent,
        "nothing sent before the slow retry"
    );
    let o = obs(&e);
    assert!(o.ops.is_empty(), "{:?}", o.ops);
}

/// E103 (the simulator's seed 159033): the other member of an interrupted
/// circle is deleted by the person. An interrupted operation keeps its
/// first member alone (point 6), and the others are planned on their own;
/// but their rows stayed in the store under the operation, so when the
/// delete of one had been carried out on Hearth and its node was to be
/// removed, the store refused the batch ("removed while an operation acts
/// on it") and the engine stopped for good, syncing nothing more.
#[test]
fn e103_the_other_member_of_an_interrupted_swap_deleted_does_not_stop_the_engine() {
    for restart in [false, true] {
        let (mut w, mut e) = synced(
            5313,
            VolumeRules::LINUX,
            &[
                (&["x.txt"], b"x"),
                (&["y.txt"], b"y"),
                (&["keep.txt"], b"k"),
            ],
        );
        w.fs.rename(&["x.txt"], &["t.txt"]);
        w.fs.rename(&["y.txt"], &["x.txt"]);
        w.fs.rename(&["t.txt"], &["y.txt"]);
        e.notify(Event::WatcherOverflow);
        let before = w.remote.log.len();
        step_until_sent(&mut w, &mut e, before, "move", 1);
        lock_next_move(&mut w);
        lock_next_move(&mut w);
        lock_next_move(&mut w);
        step_until_sent(&mut w, &mut e, before, "move", 4);
        let interrupted = |e: &Engine<MemStore>| {
            obs(e)
                .problems
                .iter()
                .any(|p| p.kind == ProblemKind::SwapInterrupted)
        };
        let mut steps = 0;
        while !interrupted(&e) {
            steps += 1;
            assert!(steps < 100, "{:?}", obs(&e).problems);
            e.step(&mut w.env()).expect("ok");
        }
        // The interrupted operation has the one member it keeps.
        {
            use crate::store::Store;
            let ops = e.store().ops().expect("readable");
            let swap = ops
                .iter()
                .find(|o| o.kind == crate::tree::OpKind::SwapRemote)
                .expect("the interrupted operation");
            let members = e.store().swap_members(swap.id).expect("readable");
            assert_eq!(members.len(), 1, "{members:?}");
            assert_eq!(members[0].node, swap.node);
        }
        let mut e = if restart {
            // A store written before the fix: the interrupted operation
            // still has the other member's row. The start gives it the
            // one row it keeps.
            use crate::store::Store;
            let mut store = e.into_store();
            let swap = store
                .ops()
                .expect("readable")
                .into_iter()
                .find(|o| o.kind == crate::tree::OpKind::SwapRemote)
                .expect("the interrupted operation");
            let mut other = store.swap_members(swap.id).expect("readable")[0].clone();
            other.ord = 1;
            let root = store.mounts().expect("readable")[0].root_node;
            other.node = store
                .local_child_by_key(
                    root,
                    &crate::names::key_of_str("x.txt", &VolumeRules::LINUX),
                )
                .expect("readable")
                .expect("the other member");
            store
                .apply(vec![crate::store::Write::PutSwapMember(other)])
                .expect("written");
            Engine::new(store, World::config(VolumeRules::LINUX)).expect("valid settings")
        } else {
            e
        };
        // The person deletes the other member: the file now at `x.txt`
        // (the content `y`).
        w.fs.remove(&["x.txt"]);
        for _ in 0..20 {
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            let r = run_to_idle(&mut e, &mut w, BOUND);
            assert!(
                matches!(r, Ok(Settled::Idle { .. })),
                "a new engine {restart}: {r:?}"
            );
            w.clock.advance(600 * 1_000_000_000);
        }
        assert_converged(&w, &e);
        // The deleted file is gone from Hearth, the other stands at the
        // name the person gave it, and nothing is under a transient name.
        assert_eq!(w.remote.read_path(&["y.txt"]).as_deref(), Some(&b"x"[..]));
        assert!(w.remote.read_path(&["x.txt"]).is_none());
        assert!(w.remote.files().keys().all(|n| !transient(n)));
        assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
        assert_nothing_lost(&w, &[b"x"]);
    }
}
