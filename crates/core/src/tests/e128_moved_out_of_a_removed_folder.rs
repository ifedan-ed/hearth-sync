//! E128 (the simulator's seed 225207): one side moves a folder out of
//! another, and the other side removes that other folder before it has
//! followed the move. The moved folder stays (3.5, R8), with everything in
//! it. Its base was forgotten with the removed folder's record, but not the
//! bases of the folders in it: those read as removed by the person, and
//! were removed on Hearth.
//!
//! These scenes say what must hold and passed before the fix too: their
//! timing does not reach the fault. The one that failed is the simulator's
//! `e128-what-is-in-a-folder-moved-out-of-a-removed-one-stays`.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

const DEEP: [&str; 6] = ["top", "a", "m", "p", "q", "r"];

fn news(e: &mut Engine<MemStore>) {
    for n in 0..DEEP.len() {
        e.notify(Event::FolderChanged(LocalPath::from_strs(&DEEP[..n])));
    }
}

/// `top/a/m/p/q/r` and a file beside it, synced.
fn world(seed: u64, with_a_file: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.client_mkdir(&DEEP);
    w.remote.client_write(&["k.txt"], b"k");
    if with_a_file {
        w.remote
            .client_write(&["top", "a", "m", "p", "q", "f.txt"], b"f");
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// What is wrong once all has settled: `top/n/q/r` stands on both sides,
/// and `top/a` on neither.
fn wrong(w: &mut World, e: &mut Engine<MemStore>, with_a_file: bool) -> Option<String> {
    news(e);
    e.notify(Event::RemoteHint);
    settle(w, e);
    assert_converged(w, e);
    let moved = ["top", "n", "q", "r"];
    let file = ["top", "n", "q", "f.txt"];
    if w.remote.id_at(&moved).is_none() || !w.fs.exists(&moved) {
        return Some("a folder in the moved one is gone".into());
    }
    if with_a_file && !w.fs.exists(&file) {
        return Some("the file in the moved folder is gone".into());
    }
    if w.remote.id_at(&["top", "a"]).is_some() || w.fs.exists(&["top", "a"]) {
        return Some("the removed folder is back".into());
    }
    None
}

fn none_wrong(run: impl Fn(usize, bool) -> Option<String>) {
    let mut failed = Vec::new();
    for with_a_file in [false, true] {
        for steps in 0..24 {
            if let Some(why) = run(steps, with_a_file) {
                failed.push(format!("{steps} steps, file {with_a_file}: {why}"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn e128_moved_on_hearth_out_of_a_folder_the_person_removes() {
    none_wrong(|steps, with_a_file| {
        let (mut w, mut e) = world(12_800, with_a_file);
        w.remote.client_move(&["top", "a", "m", "p"], &["top", "n"]);
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            // Once the device has followed the move, there is nothing left
            // to show.
            if w.fs.exists(&["top", "n"]) {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.remove(&["top", "a"]);
        wrong(&mut w, &mut e, with_a_file)
    });
}

/// The same while the device has files to fetch: its own move of the folder
/// stands in the journal behind them when the person removes the old one.
#[test]
fn e128_moved_on_hearth_while_files_come_down() {
    let mut failed = Vec::new();
    for steps in 0..140 {
        let (mut w, mut e) = world(12_802, false);
        for n in 0..60 {
            let name = format!("m{n}.txt");
            w.remote.client_write(&["many", &name], name.as_bytes());
        }
        w.remote.client_move(&["top", "a", "m", "p"], &["top", "n"]);
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            if w.fs.exists(&["top", "n"]) {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.fs.remove(&["top", "a"]);
        if let Some(why) = wrong(&mut w, &mut e, false) {
            failed.push(format!("{steps} steps: {why}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The other direction.
#[test]
fn e128_moved_by_the_person_out_of_a_folder_removed_on_hearth() {
    none_wrong(|steps, with_a_file| {
        let (mut w, mut e) = world(12_801, with_a_file);
        w.fs.rename(&["top", "a", "m", "p"], &["top", "n"]);
        news(&mut e);
        for _ in 0..steps {
            if w.remote.id_at(&["top", "n"]).is_some() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        w.remote.client_delete(&["top", "a"]);
        wrong(&mut w, &mut e, with_a_file)
    });
}
