//! An item that left its folder for one of which no hint comes, or a late
//! one, or which the disk refuses to list: the folder it left is told, the
//! one it entered never. After the quiet period it read as deleted by the
//! person: Hearth's entry was deleted, on every device, and the next full
//! scan sent the item up again as a new entry, without its versions and
//! shares.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// `W/x.txt` and the folder `W/d` moved into `U`, and only `W` told: both
/// are moved on Hearth, nothing is deleted there.
#[test]
fn what_moves_into_an_unwatched_folder_is_moved_on_hearth_not_deleted() {
    let (mut w, mut e) = synced(
        61_001,
        VolumeRules::LINUX,
        &[
            (&["W", "x.txt"], b"x"),
            (&["W", "d", "y.txt"], b"y"),
            (&["U", "keep.txt"], b"keep"),
        ],
    );
    let ids = [
        w.remote.id_at(&["W", "x.txt"]),
        w.remote.id_at(&["W", "d", "y.txt"]),
    ];
    assert!(ids.iter().all(Option::is_some));
    e.notify(Event::OnlyAFullScanConfirms);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(&["W", "x.txt"], &["U", "x.txt"]);
    w.fs.rename(&["W", "d"], &["U", "d"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
    settle(&mut w, &mut e);
    let deletes: Vec<&String> = w.remote.log[from..]
        .iter()
        .filter(|r| r.starts_with("delete"))
        .collect();
    assert_empty(&deletes);
    let now = [
        w.remote.id_at(&["U", "x.txt"]),
        w.remote.id_at(&["U", "d", "y.txt"]),
    ];
    assert_eq!(now, ids, "the same entries, moved");
    assert_converged(&w, &e);
}

/// What the person does delete still goes on such a device.
#[test]
fn a_delete_on_a_device_with_unwatched_folders_still_goes() {
    let (mut w, mut e) = synced(
        61_002,
        VolumeRules::LINUX,
        &[(&["W", "x.txt"], b"x"), (&["U", "keep.txt"], b"keep")],
    );
    e.notify(Event::OnlyAFullScanConfirms);
    w.fs.remove(&["W", "x.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["W", "x.txt"]).is_none());
    assert_converged(&w, &e);
}

/// Review 2026-12-22, F1: the folder the item entered is one the disk
/// refuses to list, which is the first reason a folder is told as
/// `Unwatched`. A full scan that could not read it has not read every
/// folder, so it confirms nothing gone; with the event or without it.
#[test]
fn review_f1_what_moves_into_an_unreadable_folder_is_not_deleted_on_hearth() {
    for told in [true, false] {
        let (mut w, mut e) = synced(
            61_003,
            VolumeRules::LINUX,
            &[(&["W", "x.txt"], b"x"), (&["U", "keep.txt"], b"keep")],
        );
        if told {
            e.notify(Event::OnlyAFullScanConfirms);
            settle(&mut w, &mut e);
        }
        let id = w.remote.id_at(&["W", "x.txt"]);
        assert!(id.is_some());
        let from = w.remote.log.len();
        w.fs.rename(&["W", "x.txt"], &["U", "x.txt"]);
        w.fs.unlistable.push(LocalPath::from_strs(&["U"]));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["U"])));
        settle(&mut w, &mut e);
        let deletes: Vec<&String> = w.remote.log[from..]
            .iter()
            .filter(|r| r.starts_with("delete"))
            .collect();
        assert!(deletes.is_empty(), "told {told}: {deletes:?}");
        // Readable again: found there, and moved on Hearth.
        w.fs.unlistable.clear();
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(w.remote.id_at(&["U", "x.txt"]), id, "told {told}: moved");
    }
}

/// The item held for a folder that cannot be read is listed with the
/// reason, once; the rest of the device syncs meanwhile, a delete that is
/// one waits too; and with the folder readable again the listing ends and
/// each item goes the way it went. Across a stop as well.
#[test]
fn an_item_held_for_an_unreadable_folder_is_listed_until_the_folder_is_read() {
    for restart in [false, true] {
        let (mut w, mut e) = synced(
            61_005,
            VolumeRules::LINUX,
            &[
                (&["W", "x.txt"], b"x"),
                (&["W", "gone.txt"], b"gone"),
                (&["U", "keep.txt"], b"keep"),
            ],
        );
        e.notify(Event::OnlyAFullScanConfirms);
        let id = w.remote.id_at(&["W", "x.txt"]);
        w.fs.rename(&["W", "x.txt"], &["U", "x.txt"]);
        w.fs.remove(&["W", "gone.txt"]);
        w.fs.unlistable.push(LocalPath::from_strs(&["U"]));
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        w.fs.write(&["W", "other.txt"], b"other");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
        settle(&mut w, &mut e);
        assert!(w.remote.read_path(&["W", "other.txt"]).is_some());
        assert!(w.remote.id_at(&["W", "gone.txt"]).is_some());
        let held: Vec<String> = e
            .observe()
            .expect("observable")
            .problems
            .into_iter()
            .filter(|p| p.reason.contains("not deleted on Hearth"))
            .map(|p| p.path)
            .collect();
        assert_eq!(held.len(), 2, "restart {restart}: {held:?}");
        if restart {
            e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid");
            e.notify(Event::OnlyAFullScanConfirms);
        }
        w.fs.unlistable.clear();
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(w.remote.id_at(&["U", "x.txt"]), id, "restart {restart}");
        assert!(w.remote.id_at(&["W", "gone.txt"]).is_none());
        assert_empty(&e.observe().expect("observable").problems);
        assert_converged(&w, &e);
    }
}

/// Deletes that follow each other do not have the tree walked for each:
/// between two scans made to confirm them lies `confirm_scan_gap_s`.
#[test]
fn steady_deletes_keep_a_gap_between_the_scans_that_confirm_them() {
    use crate::env::Clock;
    let names: Vec<String> = (0..8).map(|i| format!("f{i}.txt")).collect();
    let (mut w, mut e) = synced(61_006, VolumeRules::LINUX, &[(&["keep.txt"], b"k")]);
    for n in &names {
        w.remote.client_write(&[n.as_str()], n.as_bytes());
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    e.notify(Event::OnlyAFullScanConfirms);
    let gap = i64::try_from(e.config().confirm_scan_gap_s).expect("small") * 1_000_000_000;
    let mut ends = Vec::new();
    for n in &names {
        w.fs.remove(&[n.as_str()]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        let mut steps = 0;
        while w.remote.id_at(&[n.as_str()]).is_some() {
            let _ = step_or_wake(&mut w, &mut e);
            steps += 1;
            assert!(steps < BOUND, "{n} was never deleted on Hearth");
        }
        ends.push(w.clock.now_ns());
    }
    for two in ends.windows(2) {
        assert!(two[1] - two[0] >= gap / 2, "{ends:?}");
    }
    let took = ends[ends.len() - 1] - ends[0];
    assert!(took >= gap * 6, "seven scans in {took} ns");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// Review 2026-12-22, F5: `x` moved away and another known item renamed to
/// its name, both folders told. The read of the folder it left lets go of
/// `x` at once, past the quiet rule and past `OnlyAFullScanConfirms`.
#[test]
fn review_f5_an_item_whose_name_another_took_is_moved_on_hearth_not_deleted() {
    for to in ["A", "Z"] {
        for told in [true, false] {
            let (mut w, mut e) = synced(
                61_004,
                VolumeRules::LINUX,
                &[
                    (&["M", "x.txt"], b"x"),
                    (&["M", "y.txt"], b"yy"),
                    (&[to, "keep.txt"], b"keep"),
                ],
            );
            if told {
                e.notify(Event::OnlyAFullScanConfirms);
                settle(&mut w, &mut e);
            }
            let id = w.remote.id_at(&["M", "x.txt"]);
            let from = w.remote.log.len();
            w.fs.rename(&["M", "x.txt"], &[to, "x.txt"]);
            w.fs.rename(&["M", "y.txt"], &["M", "x.txt"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&[to])));
            settle(&mut w, &mut e);
            let deletes: Vec<&String> = w.remote.log[from..]
                .iter()
                .filter(|r| r.starts_with("delete"))
                .collect();
            assert!(deletes.is_empty(), "to {to}, told {told}: {deletes:?}");
            assert_eq!(w.remote.id_at(&[to, "x.txt"]), id, "to {to}, told {told}");
        }
    }
}

/// The same where an item of the other kind took the name: a file moved
/// away and a folder made at its name, a folder moved away and a file.
#[test]
fn an_item_whose_name_the_other_kind_took_is_moved_on_hearth_not_deleted() {
    for to in ["A", "Z"] {
        for was_folder in [false, true] {
            let inside: &[&str] = if was_folder {
                &["M", "x", "in.txt"]
            } else {
                &["M", "x"]
            };
            let moved: &[&str] = if was_folder {
                &[to, "x", "in.txt"]
            } else {
                &[to, "x"]
            };
            let (mut w, mut e) = synced(
                61_007,
                VolumeRules::LINUX,
                &[
                    (inside, b"x"),
                    (&["M", "keep.txt"], b"k"),
                    (&[to, "keep.txt"], b"keep"),
                ],
            );
            let id = w.remote.id_at(inside);
            assert!(id.is_some());
            w.fs.rename(&["M", "x"], &[to, "x"]);
            if was_folder {
                w.fs.write(&["M", "x"], b"a file now");
            } else {
                w.fs.write(&["M", "x", "new.txt"], b"a folder now");
            }
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&[to])));
            settle(&mut w, &mut e);
            let what = format!("to {to}, folder {was_folder}");
            assert_eq!(w.remote.id_at(moved), id, "{what}");
            assert_empty(&conflict_copies(&w));
            assert_empty(&e.observe().expect("observable").problems);
            assert_converged(&w, &e);
        }
    }
}

/// An item that is gone, and whose name another took, is deleted on Hearth
/// once that is confirmed, and the other then has the name there, with no
/// conflict copy. Across a stop between the read and the confirmation too.
#[test]
fn a_deleted_item_whose_name_another_took_goes_and_leaves_the_name() {
    for stop in [false, true] {
        let (mut w, mut e) = synced(
            61_008,
            VolumeRules::LINUX,
            &[(&["M", "x.txt"], b"x"), (&["M", "y.txt"], b"yy")],
        );
        let (x, y) = (
            w.remote.id_at(&["M", "x.txt"]).expect("on Hearth"),
            w.remote.id_at(&["M", "y.txt"]),
        );
        w.fs.remove(&["M", "x.txt"]);
        w.fs.rename(&["M", "y.txt"], &["M", "x.txt"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
        for _ in 0..4 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        if stop {
            e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid");
        }
        settle(&mut w, &mut e);
        assert_ne!(w.remote.id_at(&["M", "x.txt"]), Some(x), "stop {stop}");
        assert_eq!(w.remote.id_at(&["M", "x.txt"]), y, "stop {stop}");
        assert_empty(&conflict_copies(&w));
        assert_converged(&w, &e);
    }
}

/// A folder listed because the disk would not list it, moved away, and a
/// file made at its name: its listing goes from that path at once, the
/// folder above and it do not queue each other without end, and it is
/// found where it went.
#[test]
fn an_unreadable_folder_whose_name_a_file_took_neither_spins_nor_stays_listed() {
    for to in ["A", "Z"] {
        let (mut w, mut e) = synced(
            61_009,
            VolumeRules::LINUX,
            &[
                (&["M", "x", "in.txt"], b"x"),
                (&["M", "keep.txt"], b"k"),
                (&[to, "keep.txt"], b"keep"),
            ],
        );
        let id = w.remote.id_at(&["M", "x", "in.txt"]);
        w.fs.unlistable.push(LocalPath::from_strs(&["M", "x"]));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["M", "x"])));
        settle(&mut w, &mut e);
        assert_eq!(e.observe().expect("observable").problems.len(), 1);
        w.fs.rename(&["M", "x"], &[to, "x"]);
        w.fs.write(&["M", "x"], b"a file now");
        w.fs.unlistable.clear();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
        // Only the folder it left is told so far.
        for _ in 0..200 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert_empty(&e.observe().expect("observable").problems);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&[to])));
        let r = crate::testkit::run_to_idle(&mut e, &mut w, 3_000).expect("no store failure");
        assert!(matches!(r, Settled::Idle { .. }), "to {to}: {r:?}");
        assert_eq!(w.remote.id_at(&[to, "x", "in.txt"]), id, "to {to}");
        assert_empty(&e.observe().expect("observable").problems);
        assert_converged(&w, &e);
    }
}

/// An item moved twice, the second time while the scan that decides it is
/// walking: from a folder not yet read into one read already, so the scan
/// finds it nowhere. The watcher tells the second move after the scan has
/// ended. Every moment of the second move is tried, in both directions.
#[test]
fn an_item_moved_again_during_the_deciding_scan_is_not_deleted_on_hearth() {
    let folders = ["A", "B", "C", "D", "E", "F"];
    let mut bad = Vec::new();
    for (first, second) in [("A", "F"), ("F", "A")] {
        for steps in 0..60 {
            let mut files: Vec<Vec<&str>> = folders.iter().map(|f| vec![*f, "keep.txt"]).collect();
            files.push(vec!["W", "x.txt"]);
            let (mut w, mut e) = setup(61_010, VolumeRules::LINUX);
            for f in &files {
                w.remote.client_write(f, f.join("/").as_bytes());
            }
            settle(&mut w, &mut e);
            e.notify(Event::OnlyAFullScanConfirms);
            let id = w.remote.id_at(&["W", "x.txt"]);
            w.fs.rename(&["W", "x.txt"], &[first, "x.txt"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["W"])));
            for _ in 0..steps {
                let _ = step_or_wake(&mut w, &mut e);
            }
            w.fs.rename(&[first, "x.txt"], &[second, "x.txt"]);
            // The scan goes on to its end, and whatever follows from it,
            // before the watcher says a word.
            for _ in 0..60 {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            e.notify(Event::FolderChanged(LocalPath::from_strs(&[first])));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&[second])));
            settle(&mut w, &mut e);
            if w.remote.id_at(&[second, "x.txt"]) != id {
                bad.push((second, steps));
            }
        }
    }
    assert!(bad.is_empty(), "deleted on Hearth, made anew: {bad:?}");
}

/// A second name of the same file (a hard link) shows the file id of a
/// deleted one in the index for good: the delete goes all the same, after
/// one more scan.
#[test]
fn a_deleted_file_with_another_name_on_the_disk_still_goes() {
    let (mut w, mut e) = synced(61_011, VolumeRules::LINUX, &[(&["M", "x.txt"], b"x")]);
    e.notify(Event::OnlyAFullScanConfirms);
    w.fs.hard_link(&["M", "x.txt"], &["M", "link.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
    settle(&mut w, &mut e);
    w.fs.remove(&["M", "x.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["M"])));
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["M", "x.txt"]).is_none());
    assert!(w.remote.id_at(&["M", "link.txt"]).is_some());
    assert_converged(&w, &e);
}

/// Seed 215286: on a volume without birth times the person deletes the
/// only file of a share and puts another there while the delete is still
/// to be confirmed, which takes a scan and two quiet periods now. The
/// folder is the share's still: the new file goes up, the old one goes.
#[test]
fn a_share_emptied_and_filled_before_the_delete_is_confirmed_stays_the_shares() {
    for steps in 0..8 {
        let (mut w, mut e) = setup(61_012, VolumeRules::LINUX);
        w.fs.birth_times = false;
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "old.txt"], b"old");
        settle(&mut w, &mut e);
        e.notify(Event::OnlyAFullScanConfirms);
        w.fs.remove(&["Team", "old.txt"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        // The delete is read before the new file is made.
        for _ in 0..steps + 3 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.write(&["Team", "new.txt"], b"new");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_empty(&e.observe().expect("observable").problems);
        assert!(w.remote.id_at(&["Team", "new.txt"]).is_some());
        assert!(w.remote.id_at(&["Team", "old.txt"]).is_none());
        assert_converged(&w, &e);
    }
}
