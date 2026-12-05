//! Regressions from the review of 2026-12-05, third round
//! (docs/reviews/2026-12-05-core-fixes-3.md on the review's branch; the
//! reviewer's scenes, with the ends they must reach written out).

use super::*;
use crate::engine::Event;
use crate::env::Clock;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings")
}

/// `D/f.txt` synced; Hearth has a new content for it, and its download
/// is listed `no_space` because the space check does not answer, once.
fn a_download_listed_for_space(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["D", "keep.txt"], b"keep"), (&["D", "f.txt"], b"c1")],
    );
    w.fs.reuse_freed_ids();
    w.remote.client_write(&["D", "f.txt"], b"c3 of Hearth");
    e.notify(Event::RemoteHint);
    w.fs.fail_call = Some(("free_space", crate::fs::FsError::Io("no answer".into())));
    for _ in 0..BOUND {
        if w.fs.fail_call.is_none() {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    for _ in 0..3 {
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    assert_eq!(listed(&e), [(ProblemKind::NoSpace, "D/f.txt".to_owned())]);
    (w, e)
}

/// Must fix 1. A download listed `no_space`; the person removes the
/// file and makes a folder of its name with a file in it. The room is
/// there at the next measuring, so the listing ends; the folder then
/// steps aside under a conflict copy's name (Hearth changed the file,
/// so the name stays Hearth's: E10) and goes up, and Hearth's file
/// comes down. Before: the file stayed listed `no_space` with room on
/// the disk, the folder `name_clash` against "an item that cannot
/// sync", for good, with and without a stop (after a stop nothing
/// measured at all).
#[test]
fn rv9_a_download_listed_for_space_and_the_file_replaced_by_a_folder() {
    for stop in [false, true] {
        let (mut w, mut e) = a_download_listed_for_space(49_700);
        w.fs.remove(&["D", "f.txt"]);
        w.fs.mkdir_all(&["D", "f.txt"]);
        w.fs.write(&["D", "f.txt", "in.txt"], b"mine here");
        if stop {
            e = restart(e);
        } else {
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["D"])));
        }
        settle(&mut w, &mut e);
        // The space timer's period, no more.
        w.clock.advance(61_000_000_000);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        let files = w.remote.files();
        assert_eq!(
            files.get("D/f.txt").map(Vec::as_slice),
            Some(&b"c3 of Hearth"[..]),
            "stop {stop}: {files:?}"
        );
        assert_eq!(files.len(), 3, "stop {stop}: {files:?}");
        assert!(
            files.iter().any(|(k, v)| k.contains(" (conflict ")
                && k.ends_with("/in.txt")
                && v == b"mine here"),
            "stop {stop}: the person's folder is a conflict copy with its file: {files:?}"
        );
    }
}

/// The other side: while the disk is really full the download stays
/// listed `no_space`, the room measured once a period, and the
/// folder at its name stays listed against it; when room returns both
/// listings end and the same end is reached.
#[test]
fn rv9_a_download_listed_for_space_stays_listed_while_the_disk_is_full() {
    for stop in [false, true] {
        let (mut w, mut e) = a_download_listed_for_space(49_705);
        w.fs.capacity = 0;
        w.fs.remove(&["D", "f.txt"]);
        w.fs.mkdir_all(&["D", "f.txt"]);
        w.fs.write(&["D", "f.txt", "in.txt"], b"mine here");
        if stop {
            e = restart(e);
        } else {
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["D"])));
        }
        // The space timer comes due every period while an item waits
        // for space, so the engine is never idle for long: stepped
        // through several periods instead of settled.
        let before = w.clock.now_ns();
        let checks = w.fs.calls.len();
        for _ in 0..400 {
            let _ = step_or_wake(&mut w, &mut e);
        }
        let periods = usize::try_from((w.clock.now_ns() - before) / 60_000_000_000).expect("fits");
        assert!(periods >= 3, "stop {stop}: several periods passed");
        let measured = w.fs.calls[checks..]
            .iter()
            .filter(|c| **c == "free_space")
            .count();
        assert!(
            measured <= periods + 2,
            "stop {stop}: measured once a period: {measured} in {periods}"
        );
        let mut l = listed(&e);
        l.sort();
        assert_eq!(
            l,
            [
                (ProblemKind::NameClash, "D/f.txt".to_owned()),
                (ProblemKind::NoSpace, "D/f.txt".to_owned()),
            ],
            "stop {stop}"
        );
        assert_eq!(
            w.remote.read_path(&["D", "f.txt"]).as_deref(),
            Some(&b"c3 of Hearth"[..])
        );
        w.fs.capacity = 1 << 40;
        w.clock.advance(61_000_000_000);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(w.remote.files().len(), 3, "stop {stop}");
    }
}

/// A neighbour that passed before: the person saves into the file
/// instead. Their content is kept as a conflict copy, Hearth's comes
/// down, nothing is listed.
#[test]
fn rv9_a_download_listed_for_space_and_a_save_into_the_file() {
    for stop in [false, true] {
        let (mut w, mut e) = a_download_listed_for_space(49_710);
        w.fs.write(&["D", "f.txt"], b"mine here");
        if stop {
            e = restart(e);
        } else {
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["D"])));
        }
        settle(&mut w, &mut e);
        w.clock.advance(61_000_000_000);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(conflict_copies(&w).len(), 1, "stop {stop}");
        assert_nothing_lost(&w, &[b"mine here", b"c3 of Hearth"]);
    }
}
