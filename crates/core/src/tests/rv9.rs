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
/// there at the next measuring, so the listing ends. Since the lead's
/// ruling of 2026-12-15 (docs/decisions.md; E95) the folder keeps the
/// name and goes up under it, and Hearth's changed file steps aside on
/// Hearth under a conflict copy's name and comes down there; until then
/// the folder stepped aside and Hearth's file kept the name (E10), and
/// this test held that. Before: the file stayed listed `no_space` with room on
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
            files.get("D/f.txt/in.txt").map(Vec::as_slice),
            Some(&b"mine here"[..]),
            "stop {stop}: the person's folder has the name, with its file: {files:?}"
        );
        assert_eq!(files.len(), 3, "stop {stop}: {files:?}");
        assert!(
            files.iter().any(|(k, v)| k.starts_with("D/f (conflict ")
                && k.ends_with(".txt")
                && v == b"c3 of Hearth"),
            "stop {stop}: Hearth's file is a conflict copy, its content whole: {files:?}"
        );
    }
}

/// The other side: while the disk is really full the download stays
/// listed `no_space`, the room measured once a period; when room returns
/// the listing ends and the same end is reached. Since the ruling of
/// 2026-12-15 (E95) Hearth's file has by then stepped aside on Hearth (a
/// rename needs no room on the disk), so it is its conflict copy's name
/// that waits for space, and the folder, at its name on both sides, is
/// listed for nothing; until then the folder stayed listed `name_clash`
/// against the file, and this test held that.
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
        let l = listed(&e);
        assert!(
            matches!(
                l.as_slice(),
                [(ProblemKind::NoSpace, path)]
                    if path.starts_with("D/f (conflict ") && path.ends_with(".txt")
            ),
            "stop {stop}: {l:?}"
        );
        let files = w.remote.files();
        assert!(
            files
                .iter()
                .any(|(k, v)| k.starts_with("D/f (conflict ") && v == b"c3 of Hearth"),
            "stop {stop}: Hearth's file, whole, under the conflict copy's name: {files:?}"
        );
        w.fs.capacity = 1 << 40;
        w.clock.advance(61_000_000_000);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(w.remote.files().len(), 3, "stop {stop}");
    }
}

/// The other side of the start's measure: with nothing listed for
/// space, the timer a start makes due stops at its first look, and the
/// disk is not asked for its room (`check_space`). Mutant SP3 (the look
/// for listed items removed) asked it at every start.
#[test]
fn rv9_a_start_with_nothing_listed_for_space_does_not_measure_the_disk() {
    let (mut w, e) = synced(49_706, VolumeRules::LINUX, &[(&["D", "f.txt"], b"c1")]);
    let mut e = restart(e);
    let from = w.fs.calls.len();
    settle(&mut w, &mut e);
    assert!(
        !w.fs.calls[from..].contains(&"free_space"),
        "{:?}",
        &w.fs.calls[from..]
    );
    assert_converged(&w, &e);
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

/// Note N3, as the lead ruled it: a file saved six times while Hearth
/// cannot be reached is an ordinary edit waiting for the network, six
/// times over. It is never listed `still_changing` ("still being
/// written" is true only of a file that changed under the engine's own
/// attempt on it), and the last content goes up when Hearth is back.
/// Before, it was listed from the fifth save until it synced.
#[test]
fn rv9_n3_a_file_saved_six_times_while_hearth_cannot_be_reached_is_not_listed() {
    let (mut w, mut e) = synced(49_720, VolumeRules::LINUX, &[(&["f.txt"], b"synced")]);
    for i in 0..6 {
        // Every request of this round is lost.
        for _ in 0..40 {
            w.remote.faults.push_back(crate::testkit::Fault::LostBefore);
        }
        w.fs.write(&["f.txt"], format!("version {i} of it").as_bytes());
        e.notify(Event::FolderChanged(LocalPath::root()));
        for _ in 0..30 {
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_empty(&listed(&e));
    }
    w.remote.faults.clear();
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["f.txt"]).as_deref(),
        Some(&b"version 5 of it"[..])
    );
    assert_converged(&w, &e);
}

/// The other side of N3's rule, twice. A step the engine's own look
/// turned back is the file changing under the engine, and counts: a
/// file saved again each time between the plan of its upload and the
/// upload's step is listed `still_changing` while nothing of it goes
/// up. And being held up by Hearth once does not excuse a file for
/// good: the same file, after saves made while Hearth could not be
/// reached, is listed when a program then rewrites it without end.
#[test]
fn rv9_n3_a_file_that_changes_under_each_attempt_is_still_listed() {
    for held_up_first in [false, true] {
        let (mut w, mut e) = synced(49_730, VolumeRules::LINUX, &[(&["f.txt"], b"synced")]);
        if held_up_first {
            for _ in 0..40 {
                w.remote.faults.push_back(crate::testkit::Fault::LostBefore);
            }
            w.fs.write(&["f.txt"], b"saved while Hearth was away");
            e.notify(Event::FolderChanged(LocalPath::root()));
            for _ in 0..30 {
                let _ = step_or_wake(&mut w, &mut e);
            }
            w.remote.faults.clear();
            assert_empty(&listed(&e));
        }
        let from = w.remote.log.len();
        for i in 0..12 {
            w.fs.write(&["f.txt"], format!("version {i} of the file").as_bytes());
            e.notify(Event::FolderChanged(LocalPath::root()));
            // Read, read through, planned ...
            for _ in 0..BOUND {
                if !e.observe().expect("observable").ops.is_empty() {
                    break;
                }
                let _ = step_or_wake(&mut w, &mut e);
            }
            // ... and saved again just before the upload's step, which
            // finds another content than the one read and turns back.
            w.fs.write(&["f.txt"], format!("version {i}, saved again").as_bytes());
            let _ = step_or_wake(&mut w, &mut e);
        }
        let l = listed(&e);
        assert!(
            l.iter().any(|(k, _)| *k == ProblemKind::StillChanging),
            "held up first {held_up_first}: {l:?}"
        );
        assert_eq!(
            w.remote.read_path(&["f.txt"]).as_deref(),
            Some(&b"synced"[..]),
            "held up first {held_up_first}: nothing of it went up: {:?}",
            &w.remote.log[from..]
        );
        // The program stops: the last content goes up, the listing ends.
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_eq!(
            w.remote.read_path(&["f.txt"]).as_deref(),
            Some(&b"version 11, saved again"[..])
        );
    }
}

/// How many saves under the engine's attempts it takes before the file
/// is listed `still_changing`: each save lands after the read and before
/// the upload's step, which turns back.
fn saves_before_still_changing(w: &mut World, e: &mut Engine<MemStore>) -> usize {
    for i in 0..20 {
        w.fs.write(&["f.txt"], format!("version {i} of the file").as_bytes());
        e.notify(Event::FolderChanged(LocalPath::root()));
        for _ in 0..BOUND {
            if !e.observe().expect("observable").ops.is_empty() {
                break;
            }
            let _ = step_or_wake(w, e);
        }
        w.fs.write(&["f.txt"], format!("version {i}, saved again").as_bytes());
        let _ = step_or_wake(w, e);
        if listed(e)
            .iter()
            .any(|(k, _)| *k == ProblemKind::StillChanging)
        {
            return i;
        }
    }
    panic!("never listed");
}

/// The fourth review's N4: a step the outside did not take, whose next
/// try then went through, leaves nothing behind. The saves that follow
/// count as on a file that was never held up: it is listed after as
/// many saves under the engine's attempts. Before, the mark of the
/// held-up step stayed until the next read that found the file changed,
/// and that save was not counted.
#[test]
fn rv9_n4_a_held_up_step_that_went_through_leaves_the_count_as_it_was() {
    let (mut w, mut e) = synced(49_740, VolumeRules::LINUX, &[(&["f.txt"], b"synced")]);
    let plain = saves_before_still_changing(&mut w, &mut e);
    let (mut w, mut e) = synced(49_740, VolumeRules::LINUX, &[(&["f.txt"], b"synced")]);
    for _ in 0..40 {
        w.remote.faults.push_back(crate::testkit::Fault::LostBefore);
    }
    w.fs.write(&["f.txt"], b"saved while Hearth was away");
    e.notify(Event::FolderChanged(LocalPath::root()));
    for _ in 0..30 {
        let _ = step_or_wake(&mut w, &mut e);
    }
    w.remote.faults.clear();
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["f.txt"]).as_deref(),
        Some(&b"saved while Hearth was away"[..]),
        "the held-up upload went through"
    );
    assert_eq!(saves_before_still_changing(&mut w, &mut e), plain);
}

/// The fourth review's N5: the space timer measures the room as a
/// download's own look does, less the bytes the downloads under way
/// still have to write. Two new contents, of 40 and 20 bytes, with 45
/// free: one download runs (Hearth then stops answering its reads), the
/// other is listed `no_space` by its own look, which counts the 40
/// promised. Before, the timer saw 45 free, ended the listing, and the
/// download's look listed it again, every period: the disk measured
/// twice a period and the listing written anew each time. Now it stays
/// listed, measured once a period, until the room is there.
#[test]
fn rv9_n5_the_space_timer_counts_the_bytes_promised_to_downloads_under_way() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.range_size = 4;
    cfg.disk_reserve_bytes = 0;
    let mut w = World::new(49_750, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    w.remote.client_write(&["D", "a.bin"], b"a");
    w.remote.client_write(&["D", "b.txt"], b"b");
    settle(&mut w, &mut e);
    w.fs.capacity = w.fs.used_bytes() + 45;
    w.remote.client_write(&["D", "a.bin"], &[b'A'; 40]);
    w.remote.client_write(&["D", "b.txt"], &[b'B'; 20]);
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    for _ in 0..BOUND {
        if w.remote.log[from..].iter().any(|r| r == "read") {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    for _ in 0..80 {
        w.remote
            .faults
            .push_back(crate::testkit::Fault::RefuseRequest(
                "read".into(),
                503,
                "unavailable".into(),
            ));
    }
    let before = w.clock.now_ns();
    let checks = w.fs.calls.len();
    for _ in 0..400 {
        let _ = step_or_wake(&mut w, &mut e);
        if w.clock.now_ns() - before > 5 * 60_000_000_000 {
            break;
        }
    }
    let periods = usize::try_from((w.clock.now_ns() - before) / 60_000_000_000).expect("fits");
    assert!(periods >= 3, "several periods passed: {periods}");
    let measured = w.fs.calls[checks..]
        .iter()
        .filter(|c| **c == "free_space")
        .count();
    assert!(
        measured <= periods + 2,
        "measured once a period: {measured} in {periods}"
    );
    let l = listed(&e);
    assert!(
        l.iter().filter(|(k, _)| *k == ProblemKind::NoSpace).count() == 1,
        "{l:?}"
    );
    w.remote.faults.clear();
    w.fs.capacity += 100;
    w.clock.advance(61_000_000_000);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
