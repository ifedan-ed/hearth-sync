//! E96, the other two placings out of the engine's temporary name: a
//! replaced file kept as a conflict copy, and a file a removal puts back,
//! when the folder they go into is no longer where the tree has it.
//!
//! Each holds bytes of the person's under the engine's temporary name
//! (the window of R24). Whatever happens to the folder meanwhile, the
//! engine must rest, and those bytes must end in the person's own tree,
//! in the nearest folder above that still stands, and reach Hearth from
//! there: a replaced version as a conflict copy that is recorded (I9), a
//! save of a file Hearth deleted as the person's file. Only when even
//! that folder refuses them are they kept in `.hearthsync/recovered/`,
//! under the file's own name, listed with the path it had.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// The person's save.
const EDIT: &[u8] = b"the person's edit";

/// What the person did to the folder while the file was under the
/// temporary name.
#[derive(Clone, Copy, Debug)]
enum Gone {
    /// Moved it to another name.
    Moved,
    /// Removed it, with what was in it.
    Removed,
}

/// `d/f.txt` synced, and `change` made on Hearth. A program that holds
/// the file open saves into it (`EDIT`) right after the engine's call
/// `taken_by` took it to the temporary name, so only the content read
/// there tells it from the synced file. Runs until the `nth`
/// `rename_noreplace` after the change (the placing out of the temporary
/// name) fails once, then the person does `gone` to the folder `d`, and
/// the watcher tells of it. The engine has not yet gone on.
fn to_the_window(
    seed: u64,
    change: fn(&mut World),
    taken_by: &'static str,
    nth: usize,
    gone: Gone,
    root_refuses: bool,
) -> (World, Engine<MemStore>) {
    let scene = |seed| {
        let (mut w, e) = synced(
            seed,
            VolumeRules::LINUX,
            &[(&["d", "f.txt"], b"synced content"), (&["keep.txt"], b"k")],
        );
        w.fs.edit_after_call = Some((taken_by, EDIT.to_vec()));
        change(&mut w);
        (w, e)
    };
    // Uncut, to find the call.
    let at = {
        let (mut w, mut e) = scene(seed);
        let before = w.fs.calls.len();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let renames: Vec<usize> = (before..w.fs.calls.len())
            .filter(|i| w.fs.calls[*i] == "rename_noreplace")
            .collect();
        *renames
            .get(nth)
            .unwrap_or_else(|| panic!("no such rename: {:?}", &w.fs.calls[before..]))
    };
    let (mut w, mut e) = scene(seed);
    w.fs.fail_at = Some((at, crate::fs::FsError::Io("cut".into())));
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        if w.fs.fail_at.is_none() {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    assert!(w.fs.fail_at.is_none(), "the cut was met");
    assert!(w.fs.edit_after_call.is_none(), "the save landed");
    match gone {
        Gone::Moved => w.fs.rename(&["d"], &["elsewhere"]),
        Gone::Removed => {
            for f in w.fs.user_files().keys() {
                if let Some(name) = f.strip_prefix("d/") {
                    w.fs.remove(&["d", name]);
                }
            }
            w.fs.remove(&["d"]);
        }
    }
    if root_refuses {
        // The folder above will take no new entry either.
        w.fs.read_only.push(LocalPath::root());
    }
    e.notify(Event::FolderChanged(LocalPath::root()));
    (w, e)
}

/// The scene of `to_the_window`, and the engine going on to rest.
fn window_cut(
    seed: u64,
    change: fn(&mut World),
    taken_by: &'static str,
    nth: usize,
    gone: Gone,
    root_refuses: bool,
) -> (World, Engine<MemStore>, usize) {
    let (mut w, mut e) = to_the_window(seed, change, taken_by, nth, gone, root_refuses);
    let from = w.remote.log.len();
    let r = crate::testkit::run_to_idle(&mut e, &mut w, 5_000).expect("no store failure");
    assert!(
        matches!(r, crate::testkit::Settled::Idle { .. }),
        "{gone:?}: {r:?}\nasked {:?}\non the disk {:?}\n{:#?}",
        &w.remote.log[from..],
        w.fs.files()
            .iter()
            .map(|f| f.path.clone())
            .collect::<Vec<_>>(),
        e.observe().expect("observable").problems
    );
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    (w, e, from)
}

/// The person's edit is in their own tree on the device and on Hearth,
/// whole, and nothing is left under the engine's temporary name or in
/// `recovered/`.
fn the_edit_is_in_the_tree_and_on_hearth(w: &World) -> bool {
    let below = |f: &crate::guarantees::DiskFile, place: &str| {
        f.path.0.first().and_then(|n| n.as_str()) == Some(".hearthsync")
            && f.path.0.get(1).and_then(|n| n.as_str()) == Some(place)
    };
    w.fs.user_files().values().any(|b| b == EDIT)
        && w.remote.files().values().any(|b| b == EDIT)
        && !w
            .fs
            .files()
            .iter()
            .any(|f| below(f, "tmp") || below(f, "recovered"))
}

/// A removal's put-back: Hearth deleted the file; the removal takes it
/// to the temporary name, a save lands in it there, the check finds it
/// is not the synced content, and it is to be put back; that rename is
/// cut, and the folder goes.
#[test]
fn e96_a_file_a_removal_puts_back_survives_its_folder_going() {
    for gone in [Gone::Moved, Gone::Removed] {
        let (w, e, _) = window_cut(
            96_001,
            |w| w.remote.client_delete(&["d", "f.txt"]),
            "rename_noreplace",
            1,
            gone,
            false,
        );
        assert!(
            the_edit_is_in_the_tree_and_on_hearth(&w),
            "{gone:?}: {:?}\n{:#?}",
            w.fs.files()
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>(),
            e.observe().expect("observable").problems
        );
        assert_nothing_lost(&w, &[EDIT]);
    }
}

/// A conflict copy's placing: Hearth replaced the file; the download is
/// exchanged with it, a save lands in the replaced file under the
/// temporary name, and it is to be placed beside as a conflict copy;
/// that rename is cut, and the folder goes.
#[test]
fn e96_a_conflict_copy_to_be_placed_survives_its_folder_going() {
    for gone in [Gone::Moved, Gone::Removed] {
        let (w, e, _) = window_cut(
            96_002,
            |w| {
                w.remote
                    .client_write(&["d", "f.txt"], b"Hearth's new content");
            },
            "exchange",
            0,
            gone,
            false,
        );
        assert!(
            the_edit_is_in_the_tree_and_on_hearth(&w),
            "{gone:?}: {:?}\n{:#?}",
            w.fs.files()
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>(),
            e.observe().expect("observable").problems
        );
        assert_nothing_lost(&w, &[EDIT]);
    }
}

/// The replaced version, placed in the folder above, is a conflict copy
/// the store records (I9), under a conflict copy's name.
#[test]
fn e96_the_replaced_version_placed_above_is_a_recorded_conflict_copy() {
    use crate::store::Store;
    let (w, e, _) = window_cut(
        96_003,
        |w| {
            w.remote
                .client_write(&["d", "f.txt"], b"Hearth's new content");
        },
        "exchange",
        0,
        Gone::Moved,
        false,
    );
    let conflicts = e.store().conflicts().expect("readable");
    assert_eq!(conflicts.len(), 1, "{conflicts:?}");
    assert!(
        conflicts[0].name.starts_with("f (conflict "),
        "{conflicts:?}"
    );
    let on_disk = w.fs.user_files();
    assert!(
        on_disk
            .iter()
            .any(|(k, v)| k.starts_with("f (conflict ") && v == EDIT),
        "at the top of home, the nearest folder that stands: {:?}",
        on_disk.keys().collect::<Vec<_>>()
    );
}

/// The last resort (the review's finding 1): the folder above refuses a
/// new entry too, so the file is kept in `.hearthsync/recovered/`. It is
/// kept under its own name, after the number that keeps two of one name
/// apart, and its listing says which file it was.
#[test]
fn e96_a_file_kept_in_recovered_keeps_its_name_and_is_listed_with_its_path() {
    let (mut w, mut e, _) = window_cut(
        96_004,
        |w| w.remote.client_delete(&["d", "f.txt"]),
        "rename_noreplace",
        1,
        Gone::Removed,
        true,
    );
    let kept: Vec<String> =
        w.fs.files()
            .iter()
            .filter(|f| f.path.0.get(1).and_then(|n| n.as_str()) == Some("recovered"))
            .map(|f| f.path.display())
            .collect();
    assert_eq!(
        kept.len(),
        1,
        "{kept:?}; on the disk {:?}",
        w.fs.files()
            .iter()
            .map(|f| f.path.display())
            .collect::<Vec<_>>()
    );
    assert!(kept[0].ends_with("-f.txt"), "under its own name: {kept:?}");
    let listed = e.observe().expect("observable").problems;
    assert!(
        listed
            .iter()
            .any(|p| p.kind == crate::tree::ProblemKind::Recovered && p.reason.contains("d/f.txt")),
        "listed with the path it had: {listed:#?}"
    );
    assert_nothing_lost(&w, &[EDIT]);
    w.fs.read_only.clear();
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
}

/// Lets the engine come to rest after a fault, the folder above taking
/// entries again: the step that failed is tried again when its wait is
/// over, and the watcher tells once more of everything.
fn come_to_rest(w: &mut World, e: &mut Engine<MemStore>, what: &str) {
    w.fs.read_only.clear();
    // A cut of the read of the root's marker stops sync for the root;
    // the person starts it again.
    let rest = |w: &mut World, e: &mut Engine<MemStore>| {
        for _ in 0..8 {
            match crate::testkit::run_to_idle(e, w, BOUND).expect("no store failure") {
                crate::testkit::Settled::Idle { .. } => return,
                crate::testkit::Settled::Paused(crate::engine::PauseReason::RootUnavailable) => {
                    e.resume();
                }
                other => {
                    use crate::store::Store;
                    let mut tail: Vec<&str> = w.fs.calls.iter().rev().take(30).copied().collect();
                    tail.reverse();
                    panic!(
                        "{what}: did not settle: {other:?}\nops {:?}\ncalls {tail:?}\non the disk {:?}\n{:#?}",
                        e.store().ops().expect("readable"),
                        w.fs.files()
                            .iter()
                            .map(|f| f.path.display())
                            .collect::<Vec<_>>(),
                        e.observe().expect("observable").problems
                    )
                }
            }
        }
        panic!("{what}: stopped for the root again and again");
    };
    for _ in 0..3 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        rest(w, e);
        w.clock.advance(3_600_000_000_000);
        rest(w, e);
    }
}

/// At rest, the person's save is whole: in their own tree and on Hearth,
/// or kept once in `recovered/` and recorded; never left under the
/// temporary name, never gone.
fn assert_the_save_is_whole(w: &World, e: &Engine<MemStore>, what: &str) {
    use crate::store::Store;
    let files = w.fs.files();
    let below = |f: &crate::guarantees::DiskFile, place: &str| {
        f.path.0.first().and_then(|n| n.as_str()) == Some(".hearthsync")
            && f.path.0.get(1).and_then(|n| n.as_str()) == Some(place)
    };
    let paths: Vec<String> = files.iter().map(|f| f.path.display()).collect();
    assert!(
        !files.iter().any(|f| below(f, "tmp")),
        "{what}: left under the temporary name: {paths:?}"
    );
    let in_tree = w.fs.user_files().values().any(|b| b == EDIT);
    let kept = files.iter().filter(|f| below(f, "recovered")).count();
    if in_tree {
        assert!(
            w.remote.files().values().any(|b| b == EDIT),
            "{what}: in the tree and not on Hearth: {paths:?}"
        );
        assert_eq!(kept, 0, "{what}: kept twice: {paths:?}");
    } else {
        assert_eq!(kept, 1, "{what}: the save is gone: {paths:?}");
        assert_eq!(
            e.store().recovered().expect("readable").len(),
            1,
            "{what}: kept and not recorded"
        );
    }
    assert_nothing_lost(w, &[EDIT]);
}

/// One scene of the window: what Hearth did, the call of the disk that
/// takes the file to the temporary name, and which placing is cut.
type WindowScene = (fn(&mut World), &'static str, usize);

/// The two scenes of the window: what Hearth did, the call that takes
/// the file to the temporary name, and which placing is cut.
const SCENES: [WindowScene; 2] = [
    (
        |w| w.remote.client_delete(&["d", "f.txt"]),
        "rename_noreplace",
        1,
    ),
    (
        |w| {
            w.remote
                .client_write(&["d", "f.txt"], b"Hearth's new content");
        },
        "exchange",
        0,
    ),
];

/// Every call of the disk after the folder went fails once (the rename
/// into the folder above, its flush, the looks before them), and the
/// same engine, or a new one on the store, goes on: the save is whole
/// at rest every time.
#[test]
fn e96_the_window_with_its_folder_gone_cut_at_every_disk_call_keeps_the_save() {
    let mut runs = 0;
    for (scene, (change, taken_by, nth)) in SCENES.into_iter().enumerate() {
        for gone in [Gone::Moved, Gone::Removed] {
            for refuses in [false, true] {
                let (first, last) = {
                    let (mut w, mut e) =
                        to_the_window(96_020, change, taken_by, nth, gone, refuses);
                    let first = w.fs.calls.len();
                    settle(&mut w, &mut e);
                    (first, w.fs.calls.len())
                };
                assert!(last > first, "the scene asks the disk nothing");
                for at in first..last {
                    for restart in [false, true] {
                        let (mut w, mut e) =
                            to_the_window(96_020, change, taken_by, nth, gone, refuses);
                        w.fs.fail_at = Some((at, crate::fs::FsError::Io("cut".into())));
                        for _ in 0..BOUND {
                            if w.fs.fail_at.is_none() {
                                break;
                            }
                            let _ = step_or_wake(&mut w, &mut e);
                        }
                        if w.fs.fail_at.take().is_some() {
                            // An earlier cut changed the way; not met.
                            continue;
                        }
                        let mut e = if restart {
                            Engine::new(e.into_store(), World::config(VolumeRules::LINUX))
                                .expect("valid settings")
                        } else {
                            e
                        };
                        let what = format!(
                            "scene {scene}, {gone:?}, the folder above refusing {refuses}, \
                             the disk's call {at} cut, a new engine {restart}"
                        );
                        come_to_rest(&mut w, &mut e, &what);
                        runs += 1;
                        assert_the_save_is_whole(&w, &e, &what);
                    }
                }
            }
        }
    }
    assert!(runs > 100, "only {runs} runs");
}

/// The engine stopped at every write to its store after the folder went
/// (the review's note 5): once as a process killed, and as a power cut
/// once for every number of the store's pending batches that may survive
/// it. A new engine on the store must come to rest every time with the
/// person's save whole: in their own tree and on Hearth, or kept in
/// `recovered/` and listed; never left under the temporary name, never
/// gone.
#[test]
fn e96_the_window_with_its_folder_gone_stopped_at_every_write_keeps_the_save() {
    use crate::store::Store;
    let mut runs = 0;
    for (scene, (change, taken_by, nth)) in SCENES.into_iter().enumerate() {
        for gone in [Gone::Moved, Gone::Removed] {
            for refuses in [false, true] {
                'writes: for at in 0.. {
                    // None: a kill. Some(n): a power cut keeping n batches.
                    let mut keep: Option<usize> = None;
                    loop {
                        let (mut w, mut e) =
                            to_the_window(96_010, change, taken_by, nth, gone, refuses);
                        e.store_mut().fail_writes_after(Some(at));
                        if crate::testkit::run_to_idle(&mut e, &mut w, BOUND).is_ok() {
                            // It rested before that many writes.
                            assert!(at > 0, "the scene writes nothing");
                            break 'writes;
                        }
                        let mut store = e.into_store();
                        store.fail_writes_after(None);
                        let pending = store.unsynced_batches();
                        if let Some(n) = keep {
                            w.fs.power_cut();
                            store.lose_unsynced(n);
                        }
                        let mut e = Engine::new(store, World::config(VolumeRules::LINUX))
                            .expect("valid settings");
                        let what = format!(
                            "scene {scene}, {gone:?}, the folder above refusing {refuses}, \
                             write {at}, keeping {keep:?}"
                        );
                        come_to_rest(&mut w, &mut e, &what);
                        runs += 1;
                        assert_the_save_is_whole(&w, &e, &what);
                        keep = match keep {
                            None => Some(0),
                            Some(n) if n < pending => Some(n + 1),
                            Some(_) => break,
                        };
                    }
                }
            }
        }
    }
    assert!(runs > 100, "only {runs} runs");
}
