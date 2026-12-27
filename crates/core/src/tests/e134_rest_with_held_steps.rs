//! E134, the soak of 2026-12-27 (round 2 of 2+2+4 hours): two removals from
//! the disk stood in the journal, their files held as missing. The engine
//! never took itself for at rest, so nothing that waited was decided again
//! (`Engine::decided_otherwise_at_rest`), and folders the person had deleted
//! elsewhere stayed on Hearth, listed nowhere.

use super::*;
use crate::engine::Event;
use crate::names::{LocalName, LocalPath};
use crate::store::Store;
use crate::tree::OpKind;

/// A name that does not sync: it is not UTF-8.
fn odd() -> LocalPath {
    LocalPath::root().join(&LocalName(b"odd\xff".to_vec()))
}

/// A removal from the disk whose file the person has moved below a name that
/// does not sync: it stands in the journal for as long as that is so, and
/// holds nothing else back.
fn a_step_held(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[
            (&["gone", "h.txt"], b"h"),
            (&["gone", "stays.txt"], b"stays"),
            (&["else", "e.txt"], b"e"),
            (&["top", "x", "y", "f.txt"], b"f"),
            (&["top", "x", "y", "m.txt"], b"m"),
            (&["top", "x", "y", "z", "g.txt"], b"g"),
            (&["top", "stays.txt"], b"top"),
        ],
    );
    w.remote.client_delete(&["gone", "h.txt"]);
    e.notify(Event::RemoteHint);
    let journalled = |e: &Engine<MemStore>| {
        let ops = e.store().ops().expect("readable");
        ops.iter().any(|o| o.kind == OpKind::DeleteLocal)
    };
    let mut steps = 0;
    while !journalled(&e) {
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the removal was never planned");
    }
    w.fs.rename_path(&LocalPath::from_strs(&["gone", "h.txt"]), &odd());
    e.notify(Event::OnlyAFullScanConfirms);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(journalled(&e), "the removal waits for its file");
    (w, e)
}

/// The person moves a file out of a folder and deletes the folder.
#[test]
fn e134_a_deleted_folder_goes_while_a_step_is_held() {
    for told in [false, true] {
        for cut in 0..40 {
            let what = format!("told {told}, deleted after {cut} steps");
            let (mut w, mut e) = a_step_held(13_400);
            let changed = |e: &mut Engine<MemStore>| {
                for at in [&["top", "x", "y"][..], &["top", "x"], &["top"], &["else"]] {
                    e.notify(Event::FolderChanged(LocalPath::from_strs(at)));
                }
                if told {
                    e.notify(Event::WatcherOverflow);
                }
            };
            w.fs.rename(&["top", "x", "y", "m.txt"], &["else", "m.txt"]);
            changed(&mut e);
            for _ in 0..cut {
                let _ = step_or_wake(&mut w, &mut e);
            }
            w.fs.remove(&["top", "x"]);
            changed(&mut e);
            settle(&mut w, &mut e);
            assert!(w.remote.id_at(&["top", "x"]).is_none(), "{what}: on Hearth");
            assert!(w.remote.id_at(&["else", "m.txt"]).is_some(), "{what}");
            w.fs.rename_path(&odd(), &LocalPath::from_strs(&["fine.txt"]));
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            let problems = e.observe().expect("observable").problems;
            assert!(problems.is_empty(), "{what}: {problems:?}");
            assert_converged(&w, &e);
        }
    }
}
