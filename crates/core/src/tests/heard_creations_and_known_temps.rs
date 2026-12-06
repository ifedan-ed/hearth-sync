//! Two faults the simulator found after a restore (seeds 23187 and
//! 23157), each with the reference model right.
//!
//! - Seed 23187, the E84 class: a creation planned for a file with no row
//!   is sent although the feed has since brought Hearth's file of the same
//!   name and content. The plan's 3.5 creation row adopts the two as one
//!   node with no transfer; the device had heard, so nothing may be sent.
//! - Seed 23157: a download whose swap waits (the file in use) holds its
//!   verified bytes under its temporary name. The root goes and comes
//!   back, and the start that follows took that temp, of an operation the
//!   journal still names, for an orphan and moved it into `recovered/`.
//!   The ruling: `recovered/` is only for temps of operations nobody knows
//!   after a lost database (R17, R24 (e)); a known download's temp is
//!   resumed if the download still stands and removed if it does not.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::names::LocalPath;
use crate::tree::{OpKind, ProblemKind};

/// The requests of the kit's Hearth that send a file's bytes or make one.
const SENDS: [&str; 3] = ["create_file", "upload_start", "copy"];

/// The files made on the device in the 23187 scenes, and their bytes.
const MADE: [(&str, &[u8]); 4] = [
    ("n0.txt", b"made zero"),
    ("n1.txt", b"made one"),
    ("n2.txt", b"made two"),
    ("n3.txt", b"made three"),
];

/// Seed 23187's shape. The device holds files Hearth lacks, with no row:
/// made on the device (`restored` false), or synced before Hearth was
/// restored from a backup without them (`restored` true: a new epoch, so
/// the rows go, R22). Their creations are planned; after `k` steps
/// another device makes the same files with the same bytes on Hearth.
/// Once the device has read the feed after that, no creation of them may
/// be sent: each pair is adopted as one node (3.5).
fn heard_before_sent(seed: u64, k: usize, restored: bool) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    if restored {
        for (name, body) in MADE {
            w.remote.client_write(&["a", name], body);
        }
        settle(&mut w, &mut e);
        w.remote.new_epoch("after-the-restore");
        for (name, _) in MADE {
            w.remote.backend_delete(&["a", name]);
        }
        e.notify(Event::RemoteHint);
    } else {
        for (name, body) in MADE {
            w.fs.write(&["a", name], body);
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    }
    for _ in 0..k {
        let _ = step_or_wake(&mut w, &mut e);
    }
    let from = w.remote.log.len();
    for (name, body) in MADE {
        if w.remote.read_path(&["a", name]).is_none() {
            w.remote.client_write(&["a", name], body);
        }
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let after = &w.remote.log[from..];
    if let Some(heard) = after.iter().position(|r| r == "changes") {
        let sent: Vec<&String> = after[heard..]
            .iter()
            .filter(|r| SENDS.contains(&r.as_str()))
            .collect();
        assert!(
            sent.is_empty(),
            "k={k} restored={restored}: sent after the feed brought Hearth's equal files: \
             {sent:?}\n{after:?}"
        );
    }
    assert!(
        !w.fs.user_files().keys().any(|p| p.contains(" (conflict ")),
        "k={k} restored={restored}: a conflict copy {:?}",
        w.fs.user_files()
    );
    assert_converged(&w, &e);
}

/// Files made on the device, the same files made on Hearth by another
/// device before this one sent them.
#[test]
fn seed_23187_a_creation_heard_on_hearth_before_it_is_sent_is_adopted() {
    for k in 0..40 {
        heard_before_sent(23_187, k, false);
    }
}

/// The seed itself: Hearth restored without the device's files, which are
/// made again on Hearth by another device while their creations wait.
#[test]
fn seed_23187_after_a_restore_an_equal_file_heard_is_adopted_not_sent() {
    for k in 0..40 {
        heard_before_sent(23_188, k, true);
    }
}

/// Seed 23157's shape. Hearth has a new file whose name another program
/// holds on the device: its download waits with its verified bytes under
/// its temporary name (3.10's "in use"). Hearth then deletes the file
/// (`deleted`) or not, the device's root goes and comes back after `k`
/// steps, and the host resumes. The download's temp is the engine's own,
/// of an operation the journal names: removed if the download no longer
/// stands, resumed if it does, never moved into `recovered/` (R17 and
/// R24 (e) are for the temps of unknown operations only).
fn known_temp_across_a_root_return(seed: u64, k: usize, deleted: bool) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    let from = w.remote.log.len();
    w.fs.in_use.push(LocalPath::from_strs(&["d", "n.txt"]));
    w.remote.client_write(&["d", "n.txt"], b"made on Hearth");
    e.notify(Event::RemoteHint);
    let waits = |e: &Engine<MemStore>| {
        let obs = e.observe().expect("observable");
        obs.ops
            .iter()
            .any(|o| o.kind == OpKind::Download)
            && obs.problems.iter().any(|p| p.kind == ProblemKind::InUse)
    };
    for _ in 0..BOUND {
        if waits(&e) {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(
        waits(&e),
        "the download waits with its bytes: {:?}",
        e.observe().expect("observable")
    );
    if deleted {
        w.remote.client_delete(&["d", "n.txt"]);
    }
    e.notify(Event::RemoteHint);
    for _ in 0..k {
        let _ = step_or_wake(&mut w, &mut e);
    }
    w.fs.set_root_present(false);
    let mut paused = false;
    for _ in 0..BOUND {
        if let StepOutcome::Paused(p) = step_or_wake(&mut w, &mut e) {
            assert_eq!(p, PauseReason::RootUnavailable);
            paused = true;
            break;
        }
    }
    assert!(paused, "k={k}: the engine pauses for the root");
    w.fs.set_root_present(true);
    w.fs.in_use.clear();
    e.resume();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    let obs = e.observe().expect("observable");
    assert!(
        obs.recovered.is_empty(),
        "k={k} deleted={deleted}: a known download's temp was moved to recovered/: {:?}\n{:?}",
        obs.recovered,
        w.remote.log
    );
    assert!(
        !w.fs
            .files()
            .iter()
            .any(|f| f.path.display().starts_with(".hearthsync/recovered/")),
        "k={k} deleted={deleted}: something in recovered/ on disk"
    );
    assert!(
        obs.problems.is_empty(),
        "k={k} deleted={deleted}: {:?}",
        obs.problems
    );
    if deleted {
        assert_eq!(w.fs.read_file(&["d", "n.txt"]), None, "k={k}");
    } else {
        assert_eq!(
            w.fs.read_file(&["d", "n.txt"]).as_deref(),
            Some(&b"made on Hearth"[..]),
            "k={k}: the download resumed"
        );
        assert_eq!(
            w.remote.log[from..].iter().filter(|r| *r == "read").count(),
            1,
            "k={k}: downloaded once, resumed from its temp: {:?}",
            &w.remote.log[from..]
        );
    }
    assert_converged(&w, &e);
}

/// The seed: Hearth deleted the file whose download waited; after the
/// root's return its temp is removed, not recovered.
#[test]
fn seed_23157_a_known_downloads_temp_is_removed_when_the_download_no_longer_stands() {
    for k in 0..12 {
        known_temp_across_a_root_return(23_157, k, true);
    }
}

/// The sibling: the download still stands; after the root's return it
/// resumes from its temp, which is never recovered.
#[test]
fn seed_23157_a_known_downloads_temp_is_resumed_when_the_download_still_stands() {
    for k in 0..12 {
        known_temp_across_a_root_return(23_158, k, false);
    }
}
