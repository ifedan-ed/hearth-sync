//! E90 (the simulator's seed 93806): the engine's own rename of a folder,
//! cut off from its record, is finished from the journal.
//!
//! Hearth moves a folder; the engine renames it on the disk, and a stop
//! or a failed call falls between the rename and the batch that records
//! it. The operation's row is still in the journal and names both places.
//! Before, the next read of the disk was left to tell what had happened,
//! by the folder's identity alone: on a volume without birth times an
//! empty folder is never read as moved (E36), so the old name read as the
//! person's delete and the folder at the target as a new one, and the
//! folder Hearth had just moved was deleted on Hearth by this device,
//! which no person had asked.
//!
//! What every scene here asserts: no delete is sent, Hearth holds the
//! folder where it moved it, the device holds it there too, and nothing
//! is listed. The scenes differ in the volume (with and without birth
//! times), in what the folder holds (nothing, a file), in where the move
//! goes (inside home, into a share) and in what follows the cut (a start,
//! or the same engine going on with the watcher's news of its own
//! rename).

use super::*;
use crate::engine::Event;

/// A device with the share `team` and, in home, the folder `n1` (holding
/// `f.txt` when `full`), all synced.
fn scene(seed: u64, birth_times: bool, full: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = birth_times;
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    w.remote.client_mkdir(&["team", "n4"]);
    w.remote.client_mkdir(&["home-dir"]);
    w.remote.client_mkdir(&["n1"]);
    if full {
        w.remote.client_write(&["n1", "f.txt"], b"kept");
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Hearth moves `n1` to `to`, and the engine follows until it rests or
/// the armed fault is met.
fn hearth_moves(w: &mut World, e: &mut Engine<MemStore>, to: &[&str]) {
    w.remote.client_move(&["n1"], to);
    e.notify(Event::RemoteHint);
    let armed = w.fs.fail_at.is_some();
    for _ in 0..BOUND {
        if armed && w.fs.fail_at.is_none() {
            return;
        }
        if armed {
            let _ = e.step(&mut w.env()).expect("no store failure");
        } else {
            settle(w, e);
            return;
        }
    }
    panic!("the cut was never met: {:?}", w.fs.calls);
}

/// The scene, cut right after the engine's rename of `n1` to `to`: the
/// call after the rename (the first of its record's) fails, so the step
/// ends with the folder at its new name and the store picturing it at the
/// old one. The index of the rename among the disk's calls is read from a
/// run of the same scene that is not cut. With the world and the engine,
/// the number of requests sent so far.
fn cut_after_the_rename(
    seed: u64,
    birth_times: bool,
    full: bool,
    to: &[&str],
) -> (World, Engine<MemStore>, usize) {
    let rename = {
        let (mut w, mut e) = scene(seed, birth_times, full);
        let before = w.fs.calls.len();
        hearth_moves(&mut w, &mut e, to);
        assert!(w.fs.exists(to), "uncut, the move is followed");
        (before..w.fs.calls.len())
            .rfind(|i| w.fs.calls[*i] == "rename_noreplace")
            .expect("a rename was made")
    };
    let (mut w, mut e) = scene(seed, birth_times, full);
    w.fs.fail_at = Some((rename + 1, crate::fs::FsError::Io("cut".into())));
    hearth_moves(&mut w, &mut e, to);
    assert!(w.fs.exists(to), "the rename was made");
    assert!(!w.fs.exists(&["n1"]), "the old name is empty");
    let sent = w.remote.log.len();
    (w, e, sent)
}

/// The end every scene must reach.
fn assert_moved_not_deleted(w: &World, e: &Engine<MemStore>, from: usize, to: &[&str], what: &str) {
    let sent = &w.remote.log[from..];
    assert!(
        !sent.iter().any(|r| r.starts_with("delete")),
        "{what}: a delete was sent to Hearth: {sent:?}"
    );
    assert!(
        !sent.iter().any(|r| r.starts_with("make_folder")),
        "{what}: the folder was made again on Hearth: {sent:?}"
    );
    assert!(
        w.remote.id_at(to).is_some(),
        "{what}: Hearth holds the folder where it was moved"
    );
    assert!(w.fs.exists(to), "{what}: the device holds it there");
    assert!(
        e.observe().expect("observable").problems.is_empty(),
        "{what}: nothing is listed: {:#?}",
        e.observe().expect("observable").problems
    );
    assert_converged(w, e);
}

/// The scenes: every volume, content and destination, with a start after
/// the cut and without one.
#[test]
fn e90_a_folder_the_engine_moved_is_not_deleted_on_hearth_after_a_cut_before_the_record() {
    let mut seed = 93_806;
    for birth_times in [false, true] {
        for full in [false, true] {
            for to in [&["team", "n4", "n7"][..], &["home-dir", "n7"][..]] {
                for restart in [true, false] {
                    seed += 1;
                    let what = format!(
                        "birth times {birth_times}, full {full}, to {to:?}, restart {restart}"
                    );
                    let (mut w, e, from) = cut_after_the_rename(seed, birth_times, full, to);
                    let mut e = if restart {
                        Engine::new(e.into_store(), World::config(VolumeRules::LINUX))
                            .expect("valid settings")
                    } else {
                        // The watcher's news of the engine's own rename:
                        // both folders are read before the step is tried
                        // again.
                        let mut e = e;
                        e.notify(Event::WatcherOverflow);
                        e
                    };
                    settle(&mut w, &mut e);
                    // The failed step's own next try, and a last look.
                    w.clock.advance(3_600_000_000_000);
                    settle(&mut w, &mut e);
                    e.notify(Event::WatcherOverflow);
                    e.notify(Event::RemoteHint);
                    settle(&mut w, &mut e);
                    assert_moved_not_deleted(&w, &e, from, to, &what);
                    if full {
                        let mut at: Vec<&str> = to.to_vec();
                        at.push("f.txt");
                        assert_eq!(
                            w.fs.read_file(&at).as_deref(),
                            Some(&b"kept"[..]),
                            "{what}: the file came with its folder"
                        );
                    }
                }
            }
        }
    }
}
