//! A journaled step finished after a stop looks at the item before it
//! writes a picture (the simulator's races crash-replace-file-edit and
//! -remake, 2026-12-05): a download whose content is in place when the
//! process is killed, and a file the person saves into or makes again
//! before the next start.

use super::*;
use crate::engine::Event;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

use crate::tree::ProblemKind;

/// What the person does to the file before the engine runs again.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// Saves into it (the same file, other content and size).
    Edit,
    /// Saves into it, content of the size Hearth's has.
    EditSameSize,
    /// Removes it and makes a file of its name.
    Remake,
}

/// The device with `D/f.txt` synced (and `new` false) or without it,
/// and Hearth's new content for it on the way.
fn world(seed: u64, new: bool) -> (World, Engine<MemStore>) {
    let files: &[(&[&str], &[u8])] = if new {
        &[(&["D", "keep.txt"], b"keep")]
    } else {
        &[(&["D", "keep.txt"], b"keep"), (&["D", "f.txt"], b"c1")]
    };
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, files);
    w.remote.client_write(&["D", "f.txt"], b"c3 of Hearth");
    e.notify(Event::RemoteHint);
    (w, e)
}

/// The process is killed at every call the download makes of the disk,
/// in turn (the call does not take effect). Before the engine starts
/// again the person acts on `D/f.txt`. Whatever the cut: both
/// contents are kept, the person's is never recorded as Hearth's, and
/// the two sides end the same with nothing listed. Before, at the cuts
/// with Hearth's content in place and its record not written, the
/// person's content was recorded as synced with Hearth's hash, and
/// nothing was sent.
fn every_cut(new: bool, act: Act) {
    let calls = {
        let (mut w, mut e) = world(48_700, new);
        let from = w.fs.calls.len();
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        from..w.fs.calls.len()
    };
    let mut in_place = 0;
    for cut in calls {
        let (mut w, mut e) = world(48_700, new);
        w.fs.fail_at = Some((cut, crate::fs::FsError::Io("cut".into())));
        for _ in 0..BOUND {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(w.fs.fail_at.is_none(), "cut {cut}: the cut was met");
        if w.fs.read_file(&["D", "f.txt"]).as_deref() == Some(&b"c3 of Hearth"[..]) {
            in_place += 1;
        }
        let mine: &[u8] = match act {
            Act::Edit | Act::Remake => b"c90000, the person's own",
            Act::EditSameSize => b"c9 of mine..",
        };
        match act {
            Act::Edit | Act::EditSameSize => w.fs.write(&["D", "f.txt"], mine),
            Act::Remake => {
                w.fs.remove(&["D", "f.txt"]);
                w.fs.write(&["D", "f.txt"], mine);
            }
        }
        let mut e =
            Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings");
        let tag = format!("new {new}, {act:?}, cut {cut}");
        println!("{tag}: call {}", w.fs.calls[cut]);
        // No watcher: the engine's own work first, then its retries.
        settle(&mut w, &mut e);
        w.clock.advance(3_600_000_000_000);
        settle(&mut w, &mut e);
        let obs = e.observe().expect("observable");
        let v = guarantees::i5_hashes_verified(&obs, &w.fs.files());
        assert!(v.is_empty(), "{tag}: I5: {v:#?}");
        // Then the device looks at both sides.
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_nothing_lost(&w, &[mine, b"c3 of Hearth"]);
        assert!(listed(&e).is_empty(), "{tag}: {:?}", listed(&e));
        assert!(
            w.remote.files().values().any(|v| v == mine),
            "{tag}: the person's content went up: {:?}",
            w.remote.files()
        );
        assert_converged(&w, &e);
    }
    assert!(in_place > 0, "a cut with Hearth's content in place was met");
}

#[test]
fn rv8_replay_a_replacing_download_cut_anywhere_and_the_file_saved_into() {
    every_cut(false, Act::Edit);
    every_cut(false, Act::EditSameSize);
}

#[test]
fn rv8_replay_a_replacing_download_cut_anywhere_and_the_file_made_again() {
    every_cut(false, Act::Remake);
}

#[test]
fn rv8_replay_a_new_files_download_cut_anywhere_and_the_file_saved_into_or_made_again() {
    for act in [Act::Edit, Act::EditSameSize, Act::Remake] {
        every_cut(true, act);
    }
}

/// A removal to the computer's trash, cut anywhere (the simulator's
/// races crash-to-computer-trash): the outside storage `Team` (kind
/// `external`, since R56 the one place the computer's trash keeps what
/// leaves) keeps neither a trash nor versions, so a file Hearth deleted
/// goes to the computer's trash. The process is killed at each call of the disk in turn;
/// before the start the person puts a file of their own at the name.
/// It goes up, whatever the cut. Before, at the cuts after the file
/// went to the trash and before that was recorded, the person's new
/// file stayed on the device with no picture: never sent, not listed.
#[test]
fn rv8_replay_a_removal_to_the_computers_trash_cut_anywhere_and_a_file_made_at_the_name() {
    let world = || {
        let (mut w, mut e) = setup(48_720, VolumeRules::LINUX);
        w.remote
            .add_mount("team:1", "external", "team:1", "Team", "ada");
        w.remote.mount_mut("team:1").trash = false;
        w.remote.mount_mut("team:1").versions = false;
        w.remote.client_write(&["Team", "f.txt"], b"c1");
        w.remote.client_write(&["Team", "keep.txt"], b"keep");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.remote.client_delete(&["Team", "f.txt"]);
        e.notify(Event::RemoteHint);
        (w, e)
    };
    let calls = {
        let (mut w, mut e) = world();
        let from = w.fs.calls.len();
        settle(&mut w, &mut e);
        assert!(!w.fs.exists(&["Team", "f.txt"]));
        from..w.fs.calls.len()
    };
    let mut gone = 0;
    for cut in calls {
        let (mut w, mut e) = world();
        w.fs.fail_at = Some((cut, crate::fs::FsError::Io("cut".into())));
        for _ in 0..BOUND {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(w.fs.fail_at.is_none(), "cut {cut}: the cut was met");
        if !w.fs.exists(&["Team", "f.txt"]) {
            gone += 1;
        }
        let mine: &[u8] = b"c90000, the person's own";
        w.fs.remove(&["Team", "f.txt"]);
        w.fs.write(&["Team", "f.txt"], mine);
        let mut e =
            Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings");
        let tag = format!("cut {cut}");
        println!("{tag}: call {}", w.fs.calls[cut]);
        settle(&mut w, &mut e);
        w.clock.advance(3_600_000_000_000);
        settle(&mut w, &mut e);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "{tag}: {:?}", listed(&e));
        assert_eq!(
            w.remote.read_path(&["Team", "f.txt"]).as_deref(),
            Some(mine),
            "{tag}: the person's file went up"
        );
        assert_converged(&w, &e);
    }
    assert!(gone > 0, "a cut with the file off its name was met");
}
