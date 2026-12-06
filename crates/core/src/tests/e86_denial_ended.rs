//! E86 (the simulator's M7, scene sim-a-folder-kept-for-a-listed-item-
//! beside-a-file-at-its-name, seed 20530): a `denied` listing is true only
//! until the device reads the path again, and at most one period of the
//! slow timer after the denial ends (the lead's ruling of 2026-12-05 on a
//! deny lifted at a settle; R46: a refusal is decided again when its
//! cause can have ended).
//!
//! The person edits n1.md/n2.txt; the disk then denies the folder n1.md,
//! so the upload's read of n2.txt is refused and the file is listed
//! `denied`. Another device makes n1.md a file on Hearth: the device keeps
//! its folder for the listed file (R44, `holds_listed`) and lists Hearth's
//! file at the name (`name_clash`, against the folder). The permission
//! comes back. Two faults kept the listings for good:
//!
//! - The refused upload's listing was taken for a write's
//!   (`wake_denied_writes`), whose slow look only plans the item again; the
//!   plan had nothing to send for a file in a folder held out of sync, so
//!   the file was never read again and `denied` stood over an unsent edit.
//!   Now an upload's refusal is a refused read (E22), read again on the
//!   slow timer.
//! - Read again, the file is listed no more, and the folder, no longer
//!   holding a listed item, waits for Hearth's file at its name; but its
//!   `holds_listed` stood while it waited, so Hearth's file, listed only
//!   against it, was never decided again (the simulator's order, Hearth's
//!   change read after the denial ended). Now a folder kept for a listed
//!   item that waits loses that listing, as a name clash does.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// What the engine lists, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Lets the slow timer's period pass (and not the full rescan's), and runs
/// to idle again.
fn after_one_slow_period(w: &mut World, e: &mut Engine<MemStore>) {
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(w, e);
}

/// Hearth's changes read while the disk still denies the folder.
#[test]
fn e86_a_denied_upload_is_read_again_within_a_slow_period_of_the_denial_ending() {
    denied_upload_scene(8601, true);
}

/// The simulator's order: the device reads Hearth's changes only after
/// the denial ended, so the folder is kept for a listing that is no
/// longer true by the next slow period.
#[test]
fn e86_hearths_change_read_after_the_denial_ended() {
    denied_upload_scene(8602, false);
}

/// The scene: the denied listing of the edited file is gone within one
/// slow period of the denial's end, because the file was read again; the
/// edit then reaches Hearth. `feed_while_denied`: whether the device
/// reads Hearth's changes before the denial ends.
fn denied_upload_scene(seed: u64, feed_while_denied: bool) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["n1.md", "n2.txt"], b"c1")]);
    w.fs.write(&["n1.md", "n2.txt"], b"c2");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n1.md"])));
    // Read and hashed; the upload is planned, then the disk denies the
    // folder before the upload reads the file.
    let mut steps = 0;
    while e.observe().expect("ok").ops.is_empty() {
        let _ = e.step(&mut w.env()).expect("ok");
        steps += 1;
        assert!(steps < BOUND, "the upload is planned");
    }
    w.remote.client_delete(&["n1.md"]);
    w.remote.client_write(&["n1.md"], b"c6");
    w.fs.denied.push(LocalPath::from_strs(&["n1.md"]));
    if feed_while_denied {
        e.notify(Event::RemoteHint);
    }
    settle(&mut w, &mut e);
    assert!(
        listed(&e).contains(&(ProblemKind::Denied, "n1.md/n2.txt".to_owned())),
        "the upload's read is refused and listed: {:?}",
        listed(&e)
    );

    // The permission is given back, as a settle gives it: a change the
    // disk reports in the folder above.
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    after_one_slow_period(&mut w, &mut e);
    assert!(
        !listed(&e)
            .iter()
            .any(|(k, p)| *k == ProblemKind::Denied && p == "n1.md/n2.txt"),
        "a slow period after the denial ended, the file was read again: {:?}",
        listed(&e)
    );
    // Read again, the edit is the person's creation in a folder Hearth
    // holds as a file: it is sent, and nothing of either side is lost.
    assert_nothing_lost(&w, &[b"c2", b"c6"]);
    assert_converged(&w, &e);
}
