//! What holds a delete back, and for how long (the second reading of the
//! watcher's branch, 2026-12-22): an item that went where no known folder
//! is read, or into a folder skipped on its way between two names, is not
//! deleted on Hearth (N1, N2); a folder that can never be read does not
//! stop every delete for good (H1); what is held says what it waits for
//! (H2); and the walk that confirms a delete does not stop the transfers.

use super::*;
use crate::engine::Event;
use crate::ids::NodeId;
use crate::names::{LocalName, LocalPath};
use crate::tree::ProblemKind;

/// The problems whose words say an item is held.
fn held(e: &Engine<MemStore>) -> Vec<(String, String)> {
    let problems = e.observe().expect("observable").problems;
    problems
        .into_iter()
        .filter(|p| p.reason.starts_with("not deleted on Hearth"))
        .map(|p| (p.path, p.reason))
        .collect()
}

fn deletes(w: &World, from: usize) -> Vec<String> {
    let log = w.remote.log[from..].iter();
    log.filter(|r| r.starts_with("delete")).cloned().collect()
}

/// The path of `name`, given as bytes, in the folder `dir`.
fn raw(dir: &[&str], name: &[u8]) -> LocalPath {
    LocalPath::from_strs(dir).join(&LocalName(name.to_vec()))
}

fn node_at(e: &Engine<MemStore>, path: &str) -> NodeId {
    let nodes = e.observe().expect("observable").nodes;
    let at = nodes
        .iter()
        .find(|n| n.local_path.as_ref().is_some_and(|p| p.display() == path));
    at.expect("a node there").node
}

/// N1: a file and a folder moved into a folder that is listed by its path
/// alone, a second spelling of a name here or a name that is not valid
/// UTF-8, and a file given such a name itself. None is deleted on Hearth;
/// each is listed. What the person did delete goes meanwhile. The folder
/// given a name that syncs, they are moved on Hearth.
#[test]
fn n1_what_goes_where_nothing_syncs_is_held_not_deleted_on_hearth() {
    for (seed, bytes, told) in [
        (61_101, false, true),
        (61_102, false, false),
        (61_103, true, true),
        (61_104, true, false),
    ] {
        let what = format!("bytes {bytes}, told {told}");
        let (mut w, mut e) = synced(
            seed,
            VolumeRules::LINUX,
            &[
                (&["W", "x.txt"], b"x"),
                (&["W", "d", "y.txt"], b"y"),
                (&["W", "z.txt"], b"z"),
                (&["W", "gone.txt"], b"gone"),
                (&["caf\u{e9}", "keep.txt"], b"keep"),
            ],
        );
        if told {
            e.notify(Event::OnlyAFullScanConfirms);
        }
        let ids = [
            w.remote.id_at(&["W", "x.txt"]),
            w.remote.id_at(&["W", "d", "y.txt"]),
        ];
        w.fs.mkdir_all(&["cafe\u{301}"]);
        w.fs.rename(&["W", "x.txt"], &["cafe\u{301}", "x.txt"]);
        w.fs.rename(&["W", "d"], &["cafe\u{301}", "d"]);
        if bytes {
            let was = LocalPath::from_strs(&["cafe\u{301}"]);
            w.fs.rename_path(&was, &raw(&[], b"caf\xe9"));
        }
        let z = LocalPath::from_strs(&["W", "z.txt"]);
        w.fs.rename_path(&z, &raw(&["W"], b"z\xff.txt"));
        w.fs.remove(&["W", "gone.txt"]);
        let from = w.remote.log.len();
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(deletes(&w, from).len(), 1, "{what}: {:?}", held(&e));
        assert!(w.remote.id_at(&["W", "gone.txt"]).is_none(), "{what}");
        assert_eq!(held(&e).len(), 3, "{what}: {:?}", held(&e));
        assert!(held(&e).iter().all(|(_, why)| why.contains("rename that")));
        if bytes {
            let fine = LocalPath::from_strs(&["fine"]);
            w.fs.rename_path(&raw(&[], b"caf\xe9"), &fine);
        } else {
            w.fs.rename(&["cafe\u{301}"], &["fine"]);
        }
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        let now = [
            w.remote.id_at(&["fine", "x.txt"]),
            w.remote.id_at(&["fine", "d", "y.txt"]),
        ];
        assert_eq!(now, ids, "{what}: the same entries, moved");
        assert_eq!(held(&e).len(), 1, "{what}: {:?}", held(&e));
        // The last one deleted by the person after all.
        w.fs.rename_path(&raw(&["W"], b"z\xff.txt"), &z);
        w.fs.remove(&["W", "z.txt"]);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert!(w.remote.id_at(&["W", "z.txt"]).is_none(), "{what}");
        assert_empty(&e.observe().expect("observable").problems);
        assert_converged(&w, &e);
    }
}

/// Hearth deletes an item while the device holds it as missing: the words
/// say so, and once the device can place the item again it takes the
/// delete, as any change of Hearth's (R55). Nothing is sent up again.
#[test]
fn n1_hearths_delete_of_a_held_item_is_taken_once_it_is_found() {
    let (mut w, mut e) = synced(
        61_105,
        VolumeRules::LINUX,
        &[(&["W", "x.txt"], b"x"), (&["W", "keep.txt"], b"keep")],
    );
    e.notify(Event::OnlyAFullScanConfirms);
    w.fs.rename_path(
        &LocalPath::from_strs(&["W", "x.txt"]),
        &raw(&["W"], b"x\xff.txt"),
    );
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(held(&e).len(), 1);
    w.remote.client_delete(&["W", "x.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&held(&e));
    let problems = e.observe().expect("observable").problems;
    let says = |p: &&crate::observe::ProblemView| p.reason.starts_with("deleted on Hearth");
    assert_eq!(problems.iter().filter(says).count(), 1, "{problems:?}");
    w.fs.rename_path(
        &raw(&["W"], b"x\xff.txt"),
        &LocalPath::from_strs(&["W", "back.txt"]),
    );
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["W", "back.txt"]));
    assert_eq!(w.remote.files().len(), 1, "nothing sent up again");
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// The name of a folder at the root that stands under one of the engine's
/// moving names, if one does.
fn parked_folder(w: &World) -> Option<String> {
    let files = w.fs.files();
    let mut tops = files
        .iter()
        .filter(|f| f.path.0.len() > 1)
        .map(|f| f.path.0[0].display());
    tops.find(|n| crate::names::is_moving_name(n))
}

/// N2: two folders trade names on Hearth, and the device follows by way
/// of a moving name. While one of them stands under it the person moves a
/// file into it, and a full scan begun after that skips it. The scan did
/// not see the file: it is looked for in the folder it skipped.
#[test]
fn n2_a_folder_skipped_under_a_moving_name_is_looked_through() {
    for told in [true, false] {
        let (mut w, mut e) = synced(
            61_111,
            VolumeRules::LINUX,
            &[
                (&["A", "a.txt"], b"a"),
                (&["B", "b.txt"], b"b"),
                (&["W", "x.txt"], b"x"),
            ],
        );
        if told {
            e.notify(Event::OnlyAFullScanConfirms);
            settle(&mut w, &mut e);
        }
        let id = w.remote.id_at(&["W", "x.txt"]);
        w.remote.client_move(&["A"], &["C"]);
        w.remote.client_move(&["B"], &["A"]);
        w.remote.client_move(&["C"], &["B"]);
        let from = w.remote.log.len();
        e.notify(Event::RemoteHint);
        let mut parked = None;
        for _ in 0..BOUND {
            let _ = step_or_wake(&mut w, &mut e);
            parked = parked_folder(&w);
            if parked.is_some() {
                break;
            }
        }
        let Some(parked) = parked else {
            panic!("neither was parked: {:?}", w.fs.user_files().keys());
        };
        assert!(w.fs.exists(&[parked.as_str()]));
        w.fs.rename(&["W", "x.txt"], &[parked.as_str(), "x.txt"]);
        // The folder it left is read, and then everything.
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
        let lists = |w: &World| w.fs.calls.iter().filter(|c| **c == "list_dir").count();
        let read = lists(&w);
        while lists(&w) == read {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(w.fs.exists(&[parked.as_str()]), "still on its way");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_empty(&deletes(&w, from));
        let now = [
            w.remote.id_at(&["A", "x.txt"]),
            w.remote.id_at(&["B", "x.txt"]),
        ];
        assert!(now.contains(&id), "told {told}: {now:?}, was {id:?}");
        assert_empty(&e.observe().expect("observable").problems);
        assert_converged(&w, &e);
    }
}

/// While one of the two stands under a moving name, the person deletes the
/// folder whose name it is to take. The parked folder waits for that one to
/// be confirmed gone, and that needs a scan, which cannot read the parked
/// folder: it looks through it instead, so neither waits for the other.
#[test]
fn a_parked_folder_does_not_wait_for_an_item_that_waits_for_it() {
    for told in [true, false] {
        let (mut w, mut e) = synced(
            61_112,
            VolumeRules::LINUX,
            &[
                (&["A", "a.txt"], b"a"),
                (&["B", "b.txt"], b"b"),
                (&["W", "keep.txt"], b"keep"),
            ],
        );
        if told {
            e.notify(Event::OnlyAFullScanConfirms);
            settle(&mut w, &mut e);
        }
        w.remote.client_move(&["A"], &["C"]);
        w.remote.client_move(&["B"], &["A"]);
        w.remote.client_move(&["C"], &["B"]);
        e.notify(Event::RemoteHint);
        let mut steps = 0;
        while parked_folder(&w).is_none() {
            let _ = step_or_wake(&mut w, &mut e);
            steps += 1;
            assert!(steps < BOUND, "neither was parked");
        }
        let left = ["A", "B"].into_iter().find(|f| w.fs.exists(&[f]));
        let left = left.expect("the other is still at its name");
        w.fs.remove(&[left]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_eq!(parked_folder(&w), None, "told {told}: it has its place");
        assert_empty(&e.observe().expect("observable").problems);
        assert_converged(&w, &e);
    }
}

/// H1: `lost+found` at the root is nothing of the person's: it is not
/// listed, not sent, and holds no delete back.
#[test]
fn h1_lost_and_found_at_the_root_holds_nothing_back() {
    let (mut w, mut e) = synced(
        61_121,
        VolumeRules::LINUX,
        &[(&["W", "gone.txt"], b"gone"), (&["W", "keep.txt"], b"keep")],
    );
    e.notify(Event::OnlyAFullScanConfirms);
    w.fs.mkdir_all(&["lost+found"]);
    w.fs.unlistable.push(LocalPath::from_strs(&["lost+found"]));
    w.fs.remove(&["W", "gone.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["W", "gone.txt"]).is_none());
    assert!(w.remote.id_at(&["lost+found"]).is_none());
    assert_empty(&e.observe().expect("observable").problems);
}

/// H1: a folder that cannot be read holds every delete until the person
/// leaves it out of sync; then the deletes go, that folder's listing
/// ends, and it stays. Taken into sync again, it holds them again.
#[test]
fn h1_a_folder_left_out_of_sync_ends_what_it_held_back() {
    let (mut w, mut e) = synced(
        61_122,
        VolumeRules::LINUX,
        &[
            (&["W", "one.txt"], b"one"),
            (&["W", "two.txt"], b"two"),
            (&["W", "keep.txt"], b"keep"),
        ],
    );
    e.notify(Event::OnlyAFullScanConfirms);
    w.fs.write(&["box", "own.txt"], b"another account's");
    w.fs.unlistable.push(LocalPath::from_strs(&["box"]));
    w.fs.remove(&["W", "one.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["W", "one.txt"]).is_some());
    assert_eq!(held(&e).len(), 1);
    e.unselect(node_at(&e, "box")).expect("left out");
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["W", "one.txt"]).is_none());
    assert_empty(&held(&e));
    let problems = e.observe().expect("observable").problems;
    let unreadable = |p: &&crate::observe::ProblemView| p.reason.contains("folder cannot be read");
    assert_eq!(problems.iter().filter(unreadable).count(), 0);
    assert!(w.fs.exists(&["box", "own.txt"]), "it stays");
    e.reselect(node_at(&e, "box")).expect("synced again");
    settle(&mut w, &mut e);
    w.fs.remove(&["W", "two.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["W", "two.txt"]).is_some());
    assert_eq!(held(&e).len(), 1);
}

/// H2: the words of a held item name the folder that is in the way now,
/// not the one that was; and where another item took its name, they do not
/// say that the name is empty. That other item, which waits for the name
/// on Hearth, is listed with a reason of its own.
#[test]
fn h2_what_is_held_says_what_it_waits_for_now() {
    let (mut w, mut e) = synced(
        61_131,
        VolumeRules::LINUX,
        &[
            (&["M", "x.txt"], b"x"),
            (&["M", "y.txt"], b"yy"),
            (&["U", "keep.txt"], b"u"),
            (&["V", "keep.txt"], b"v"),
        ],
    );
    e.notify(Event::OnlyAFullScanConfirms);
    let id = w.remote.id_at(&["M", "x.txt"]);
    w.fs.unlistable.push(LocalPath::from_strs(&["U"]));
    w.fs.rename(&["M", "x.txt"], &["V", "x.txt"]);
    w.fs.rename(&["M", "y.txt"], &["M", "x.txt"]);
    // V is not told, and cannot be read either from the next scan on.
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["U"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
    settle(&mut w, &mut e);
    let now = held(&e);
    assert_eq!(now.len(), 1, "{now:?}");
    assert!(now[0].1.contains("another item has its name"), "{now:?}");
    assert!(now[0].1.contains("\"U\""), "{now:?}");
    let problems = e.observe().expect("observable").problems;
    let waits: Vec<_> = problems
        .iter()
        .filter(|p| p.kind == ProblemKind::NameClash)
        .collect();
    assert_eq!(waits.len(), 1, "{problems:?}");
    assert!(waits[0].reason.contains("waits for its name"));
    w.fs.unlistable = vec![LocalPath::from_strs(&["V"])];
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let now = held(&e);
    assert_eq!(now.len(), 1, "{now:?}");
    assert!(now[0].1.contains("\"V\""), "{now:?}");
    w.fs.unlistable.clear();
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["V", "x.txt"]), id);
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// Files on their way to Hearth go on while the walk that confirms a
/// delete is under way: some arrive before it has read a quarter of the
/// folders.
#[test]
fn transfers_go_on_while_a_delete_is_confirmed() {
    let (mut w, mut e) = synced(61_141, VolumeRules::LINUX, &[(&["gone.txt"], b"gone")]);
    let folders: Vec<String> = (0..200).map(|i| format!("d{i}")).collect();
    for f in &folders {
        w.fs.write(&["tree", f.as_str(), "f.txt"], f.as_bytes());
    }
    e.notify(Event::OnlyAFullScanConfirms);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let before = w.remote.files().len();
    w.fs.remove(&["gone.txt"]);
    for i in 0..60 {
        let name = format!("new{i}.txt");
        w.fs.write(&["W", name.as_str()], name.as_bytes());
    }
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
    while e.observe().expect("observable").ops.len() < 40 {
        let _ = step_or_wake(&mut w, &mut e);
    }
    w.clock.advance(70_000_000_000);
    let lists = |w: &World| w.fs.calls.iter().filter(|c| **c == "list_dir").count();
    let from = lists(&w);
    while w.remote.files().len() < before + 10 {
        let _ = step_or_wake(&mut w, &mut e);
        assert!(lists(&w) - from < 50, "nothing arrived during the walk");
    }
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["gone.txt"]).is_none());
    assert_converged(&w, &e);
}

/// A computer that sleeps in the middle of the walk that confirms a delete
/// has walked no longer for it: the next delete waits its minute, not four
/// times the night.
#[test]
fn a_sleep_during_the_walk_does_not_hold_the_next_delete_back() {
    use crate::env::Clock;
    let (mut w, mut e) = synced(
        61_142,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    let folders: Vec<String> = (0..40).map(|i| format!("d{i}")).collect();
    for f in &folders {
        w.fs.write(&["tree", f.as_str(), "f.txt"], f.as_bytes());
    }
    e.notify(Event::OnlyAFullScanConfirms);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.remove(&["a.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let lists = |w: &World| w.fs.calls.iter().filter(|c| **c == "list_dir").count();
    let from = lists(&w);
    while lists(&w) - from < 10 {
        let _ = step_or_wake(&mut w, &mut e);
    }
    w.clock.advance(8 * 3600 * 1_000_000_000);
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["a.txt"]).is_none());
    w.fs.remove(&["b.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let began = w.clock.now_ns();
    let mut steps = 0;
    while w.remote.id_at(&["b.txt"]).is_some() {
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "never deleted on Hearth");
    }
    let took = w.clock.now_ns() - began;
    assert!(took < 600 * 1_000_000_000, "{} s", took / 1_000_000_000);
}

/// Third review, G1: an item held where nothing syncs, taken out of there
/// by the person as its listing asks, into a folder whose hint is still to
/// come. Any read meanwhile ends the rest, the item is not found where it
/// was held, and the scan that missed it is an old one, from before it was
/// there: it proves nothing now. A new one has to decide.
#[test]
fn review_g1_an_item_that_leaves_the_place_it_was_held_at_is_looked_for_again() {
    for told in [true, false] {
        let (mut w, mut e) = synced(
            61_151,
            VolumeRules::LINUX,
            &[
                (&["W", "x.txt"], b"x"),
                (&["to", "keep.txt"], b"keep"),
                (&["other", "keep.txt"], b"other"),
            ],
        );
        if told {
            e.notify(Event::OnlyAFullScanConfirms);
        }
        let id = w.remote.id_at(&["W", "x.txt"]);
        let bad = raw(&[], b"caf\xe9");
        w.fs.mkdir_all(&["plain"]);
        w.fs.rename(&["W", "x.txt"], &["plain", "x.txt"]);
        w.fs.rename_path(&LocalPath::from_strs(&["plain"]), &bad);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(held(&e).len(), 1, "told {told}: {:?}", held(&e));
        let from = w.remote.log.len();
        w.fs.rename_path(
            &bad.join(&LocalName(b"x.txt".to_vec())),
            &LocalPath::from_strs(&["to", "x.txt"]),
        );
        // Another folder is told first; the one it entered a little later.
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["other"])));
        for _ in 0..200 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert_empty(&deletes(&w, from));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["to"])));
        settle(&mut w, &mut e);
        assert_empty(&deletes(&w, from));
        assert_eq!(w.remote.id_at(&["to", "x.txt"]), id, "told {told}: moved");
    }
}

/// Third review, G2: an operation that runs during the confirming walk
/// moves a folder, following Hearth, from a folder not yet read into one
/// read already. The walk then reads it nowhere, and an item the person had
/// moved into it, told by nobody, is taken for gone. Tried with the move
/// waiting in the journal among downloads, both ways, at many orders.
#[test]
fn review_g2_a_folder_the_engine_moves_during_the_walk_is_read_by_it() {
    let mut bad = Vec::new();
    for (was, goes) in [("A", "Z"), ("Z", "A")] {
        for seed in 0..40 {
            let (mut w, mut e) = synced(
                61_200 + seed,
                VolumeRules::LINUX,
                &[
                    (&["A", "keep.txt"], b"a"),
                    (&["K", "k.txt"], b"k"),
                    (&["L", "l.txt"], b"l"),
                    (&[was, "D", "d.txt"], b"d"),
                    (&["W", "x.txt"], b"x"),
                    (&["Z", "keep.txt"], b"z"),
                ],
            );
            e.notify(Event::OnlyAFullScanConfirms);
            let id = w.remote.id_at(&["W", "x.txt"]);
            w.fs.rename(&["W", "x.txt"], &[was, "D", "x.txt"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
            for i in 0..40 {
                let name = format!("new{i}.txt");
                w.remote
                    .client_write(&["K", name.as_str()], name.as_bytes());
            }
            w.remote.client_move(&[was, "D"], &[goes, "D"]);
            e.notify(Event::RemoteHint);
            // Planned, and the walk due before the journal is worked off.
            let mut steps = 0;
            while e.observe().expect("observable").ops.is_empty() && steps < 500 {
                let _ = e.step(&mut w.env()).expect("no store failure");
                steps += 1;
            }
            w.clock.advance(70_000_000_000);
            settle(&mut w, &mut e);
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            if w.remote.id_at(&[goes, "D", "x.txt"]) != id {
                bad.push((goes, seed));
            }
        }
    }
    assert!(bad.is_empty(), "deleted on Hearth, made anew: {bad:?}");
}

/// The same before the item was ever held: the scan that missed it has
/// ended, the item stands where nothing syncs, and the person takes it out
/// again within the quiet period, unheard. The scan's word is no proof: it
/// was where the scan does not look.
#[test]
fn review_g1_what_a_scan_could_not_see_is_not_gone_by_it() {
    let (mut w, mut e) = synced(
        61_161,
        VolumeRules::LINUX,
        &[
            (&["W", "x.txt"], b"x"),
            (&["to", "keep.txt"], b"keep"),
            (&["other", "keep.txt"], b"other"),
        ],
    );
    e.notify(Event::OnlyAFullScanConfirms);
    settle(&mut w, &mut e);
    let id = w.remote.id_at(&["W", "x.txt"]);
    let bad = raw(&["W"], b"x\xff.txt");
    w.fs.rename_path(&LocalPath::from_strs(&["W", "x.txt"]), &bad);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
    let rest = |w: &mut World, e: &mut Engine<MemStore>| {
        for _ in 0..500 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
    };
    // Missed, the quiet period over, and the scan made: its own quiet
    // period runs.
    rest(&mut w, &mut e);
    w.clock.advance(11_000_000_000);
    rest(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename_path(&bad, &LocalPath::from_strs(&["to", "x.txt"]));
    w.clock.advance(11_000_000_000);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["other"])));
    rest(&mut w, &mut e);
    assert_empty(&deletes(&w, from));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["to"])));
    settle(&mut w, &mut e);
    assert_empty(&deletes(&w, from));
    assert_eq!(w.remote.id_at(&["to", "x.txt"]), id, "moved");
}

/// Sixth reading, S1: the engine's move of a folder stands in the journal,
/// due, and the person moves away the folder it goes on in. The move is held
/// for that missing folder (`not_held`), and the scan that is to decide about
/// the missing folder does not begin while a move is due: each waits for the
/// other until the periodic scan. Every moment of the person's act is tried;
/// nothing may be left undecided when the engine rests.
#[test]
fn review_s1_a_move_held_for_a_missing_folder_does_not_hold_back_the_scan() {
    let mut bad = Vec::new();
    for steps in 0..60 {
        let (mut w, mut e) = synced(
            61_171,
            VolumeRules::LINUX,
            &[
                (&["T", "A", "a.txt"], b"a"),
                (&["T", "B", "b.txt"], b"b"),
                (&["V", "keep.txt"], b"v"),
                (&["W", "gone.txt"], b"gone"),
                (&["W", "keep.txt"], b"keep"),
            ],
        );
        e.notify(Event::OnlyAFullScanConfirms);
        settle(&mut w, &mut e);
        w.remote.client_move(&["T", "A"], &["T", "C"]);
        w.remote.client_move(&["T", "B"], &["T", "A"]);
        w.remote.client_move(&["T", "C"], &["T", "B"]);
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        // Only the folders they left are told.
        w.fs.rename(&["T"], &["V", "T"]);
        w.fs.remove(&["W", "gone.txt"]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
        settle(&mut w, &mut e);
        let moved = w.remote.id_at(&["V", "T"]).is_some();
        let deleted = w.remote.id_at(&["W", "gone.txt"]).is_none();
        if !(moved && deleted) {
            bad.push((steps, moved, deleted));
        }
    }
    assert!(
        bad.is_empty(),
        "left waiting (steps, moved, deleted): {bad:?}"
    );
}
