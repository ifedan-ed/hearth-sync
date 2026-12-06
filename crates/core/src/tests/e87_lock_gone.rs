//! E87 (the simulator's quick seed 22819 on 4c757c7; the engine's, world
//! and model agree; the seed passed on 284ffdc): the device's edit and
//! rename of a file Hearth holds locked are refused 423; the web then
//! deletes the locked file. Once the entry is gone on Hearth no lock
//! applies to it: the device must go on, here by the rules for an edit
//! meeting a delete (cell B: the edit is sent as a new file at the
//! device's place), and no `locked` listing may stay.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

#[test]
fn e87_a_locked_file_deleted_on_the_web_is_no_lock_for_the_device() {
    let (mut w, mut e) = setup(22_819, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d1"]);
    w.remote.client_write(&["d2", "f5.txt"], b"c3");
    w.remote.client_write(&["f6.txt"], b"c4");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.lock(&["d2", "f5.txt"]);
    w.fs.mkdir_all(&["d7"]);
    w.fs.write(&["d2", "f5.txt"], b"c6");
    w.fs.rename(&["d2", "f5.txt"], &["d1", "f8.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d1"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d2"])));
    // The refusals come first: the device sends its edit and move and is
    // told 423.
    for _ in 0..BOUND {
        if e.observe()
            .expect("ok")
            .problems
            .iter()
            .any(|p| p.kind == crate::tree::ProblemKind::Locked)
        {
            break;
        }
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(
        e.observe()
            .expect("ok")
            .problems
            .iter()
            .any(|p| p.kind == crate::tree::ProblemKind::Locked),
        "the lock was met"
    );
    w.remote.client_delete(&["d2", "f5.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["d1", "f8.txt"]).as_deref(),
        Some(&b"c6"[..])
    );
    assert_empty(&e.observe().expect("ok").problems);
    assert_nothing_lost(&w, &[b"c6"]);
}
