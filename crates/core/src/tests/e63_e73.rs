//! The simulator's faults E63 to E73 (sim-fix runs 11), each fixed at its
//! root, with its regressions here.
//!
//! E65 (quick seed 20511, I8): a download whose bytes arrived altered once
//! waits out the transfer backoff; when the device's clock is then set
//! back three years, that wait must not last three years. Every retry time
//! of the engine is kept on its own timeline, which moves with the
//! machine's elapsed time (`engine::timeline`), so no clock set back or
//! forward stretches a backoff.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;

/// The longest backoff (docs/sync.md 3.10: five minutes), and a second
/// over: a host that sleeps to a timer within it, as the simulator does.
const HORIZON_NS: i64 = 301 * 1_000_000_000;

/// Steps as a host does that sleeps to a near timer and stays quiet
/// otherwise; true when it settled, false when it went quiet with a
/// timer beyond the horizon (the engine waits for longer than any
/// backoff) or did not settle in `BOUND` steps.
fn run_like_a_host(w: &mut World, e: &mut Engine<MemStore>) -> Option<i64> {
    for _ in 0..BOUND {
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            StepOutcome::Paused(p) => panic!("paused: {p:?}"),
            StepOutcome::Idle { wake_at } => {
                let _ = e.wait_remote(&mut w.env(), 0).expect("ok");
                if let StepOutcome::Worked = e.step(&mut w.env()).expect("ok") {
                    continue;
                }
                match wake_at {
                    Some(t) if t - w.clock.now_ns() <= HORIZON_NS => {
                        w.clock.set(t.max(w.clock.now_ns()));
                    }
                    other => return other.map(|t| t - w.clock.now_ns()),
                }
            }
        }
    }
    panic!("did not go quiet in {BOUND} steps");
}

// ----- E65: a download altered once, then the clock set back -----

/// Hearth's newer content of a synced file arrives altered once (the
/// transfer backoff holds its next download); the clock is then set back
/// three years before the retry. The retry comes after the backoff, not
/// three years later, and the file converges; also with the clock set
/// forward three years instead, where nothing is lost by an early retry.
#[test]
fn e65_a_download_altered_once_is_tried_again_after_the_clock_goes_back() {
    let years3 = 94_608_000 * 1_000_000_000i64;
    for (seed, jump) in [(6501u64, -years3), (6502, years3)] {
        let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["f2.txt"], b"c1")]);
        w.remote
            .client_write(&["f2.txt"], b"c4 from another device");
        w.remote.corrupt_reads = 1;
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        let before = w.remote.log.len();
        let mut steps = 0;
        while w.remote.corrupt_reads > 0 {
            let _ = e.step(&mut w.env()).expect("ok");
            let _ = e.wait_remote(&mut w.env(), 0).expect("ok");
            steps += 1;
            assert!(steps < BOUND, "the download was read");
        }
        assert!(w.remote.log[before..].iter().any(|r| r == "read"));
        // The altered download is given up and planned again, held by the
        // transfer backoff: the engine goes idle before the clock moves.
        while let StepOutcome::Worked = e.step(&mut w.env()).expect("ok") {}
        w.clock.jump_wall(w.clock.now_ns() + jump);
        let quiet_for = run_like_a_host(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["f2.txt"]).as_deref(),
            Some(&b"c4 from another device"[..]),
            "jump {jump}: read again after the backoff (next timer {quiet_for:?} ns ahead)"
        );
        assert_converged(&w, &e);
    }
}

// ----- E66: a read-only share back with a restore, under an edit -----

/// What the engine lists, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(crate::tree::ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// The read-only share `Team` holds f4.txt, synced; the share leaves
/// (R6: its folder stays on the device as the person's); the person edits
/// Team/f4.txt; Hearth is restored from a backup, which brings the share
/// back. The two are different creations at one name: Hearth keeps the
/// name, its file is downloaded there, and the device's version steps
/// aside as a conflict copy, which a read-only share cannot take and so is
/// listed `read_only_create` where it is. Before, the device's file kept
/// the name, listed, and Hearth's was never downloaded nor listed.
#[test]
fn e66_after_a_restore_hearths_file_under_an_edit_in_a_read_only_share_is_downloaded() {
    let (mut w, mut e) = setup(6601, VolumeRules::MACOS);
    let team = w
        .remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.mounts[team].perms = 1;
    w.remote.client_write(&["Team", "f4.txt"], b"c3");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "f4.txt"]));
    w.remote.mount_mut("share:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "f4.txt"], b"c6 edited here");
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "Team", "f4.txt",
    ])));
    settle(&mut w, &mut e);
    w.remote.mount_mut("share:1").listed = true;
    w.remote.new_epoch("restored");
    w.fs.mkdir_all(&["d5"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "f4.txt"]).as_deref(),
        Some(&b"c3"[..]),
        "Hearth's file at its name: {:?} {:?}\n{:?}\n{:#?}\n{:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e),
        &w.remote.log[w.remote.log.len().saturating_sub(25)..],
        guarantees::i8_converged(&e.observe().expect("ok")),
        e.observe()
            .expect("ok")
            .nodes
            .iter()
            .filter(|n| n.mount.as_str() != "home")
            .map(|n| format!(
                "{:?} l={:?} r={:?} s={} x={} p={:?}",
                n.node,
                n.local_path,
                n.remote_path,
                n.synced.is_some(),
                n.excluded,
                n.problem
            ))
            .collect::<Vec<_>>()
    );
    assert_nothing_lost(&w, &[b"c3", b"c6 edited here"]);
    let kinds = listed(&e);
    assert!(
        kinds
            .iter()
            .all(|(k, p)| *k == crate::tree::ProblemKind::ReadOnly && p != "Team/f4.txt"),
        "only the device's copy is listed, where it is: {kinds:?}"
    );
    let obs = e.observe().expect("ok");
    let unconverged = guarantees::i8_converged(&obs);
    assert!(
        unconverged
            .iter()
            .all(|x| !format!("{x:?}").contains("remote true, base false")),
        "{unconverged:?}"
    );
}

// ----- E71: a folder moved, then deleted, before a restore -----

/// Synced folders d1 and d2; the person moves d1 into d2, the engine reads
/// the move, the person deletes d2/d1 before the move is sent; Hearth is
/// then restored
/// from a backup (the same tree, a new epoch). The device holds neither d1
/// nor d2/d1, so neither is on Hearth at the end (I8). Before, the engine
/// made d2/d1 on Hearth and never on the device.
#[test]
fn e71_a_folder_moved_then_deleted_before_a_restore_is_not_made_on_hearth() {
    use crate::names::LocalPath;
    let (mut w, mut e) = setup(7101, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d1"]);
    w.remote.client_mkdir(&["d2"]);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["d1"]) && w.fs.exists(&["d2"]));
    // The engine reads the move (the move to Hearth is planned, not yet
    // sent), then reads d2 with d1 gone from it (missing, not confirmed).
    w.fs.rename(&["d1"], &["d2", "d1"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d2"])));
    let mut steps = 0;
    while e.observe().expect("ok").ops.is_empty() {
        let _ = e.step(&mut w.env()).expect("ok");
        steps += 1;
        assert!(steps < BOUND, "the move is planned");
    }
    w.fs.remove(&["d2", "d1"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d2"])));
    w.remote.new_epoch("restored");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.id_at(&["d2", "d1"]),
        None,
        "{:?} {:?}",
        w.remote.log,
        listed(&e)
    );
    assert_converged(&w, &e);
}

// ----- E72: R44's join for a folder kept for an item that cannot sync -----

/// Synced n1.md/n2.txt; the person edits n2.txt, which the disk then
/// denies before the edit is sent (listed `denied`). Hearth deletes the
/// folder, so the device
/// keeps n1.md for it (`holds_listed`, n2.txt `denied`). Another device
/// then makes the folder n1.md again on Hearth, with n4.md in it. R44's
/// join (as widened) makes the kept folder that folder: n4.md comes down
/// into it, and n2.txt, whose edit wins over Hearth's delete (row B), is
/// the person's creation in it, listed `denied` until the disk lets it be
/// read, then sent. Before, the kept folder stayed beside Hearth's, listed,
/// and n4.md never came down. The device's base of n2.txt is never
/// rewritten (the model's I3: a base says what both sides held).
#[test]
fn e72_a_folder_kept_for_a_denied_item_is_joined_with_the_folder_hearth_makes_at_its_name() {
    use crate::names::LocalPath;
    use crate::tree::ProblemKind;
    let (mut w, mut e) = synced(7201, VolumeRules::LINUX, &[(&["n1.md", "n2.txt"], b"c1")]);
    w.fs.write(&["n1.md", "n2.txt"], b"c2 edited");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n1.md"])));
    // Read and hashed, then denied before the upload goes.
    let mut steps = 0;
    while e.observe().expect("ok").ops.is_empty() {
        let _ = e.step(&mut w.env()).expect("ok");
        steps += 1;
        assert!(steps < BOUND, "the upload is planned");
    }
    w.fs.denied.push(LocalPath::from_strs(&["n1.md", "n2.txt"]));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::Denied, "n1.md/n2.txt".to_owned())],
        "the upload's read is refused and listed"
    );
    w.remote.client_delete(&["n1.md"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let kinds: Vec<ProblemKind> = listed(&e).into_iter().map(|(k, _)| k).collect();
    assert!(
        kinds.contains(&ProblemKind::HoldsListed),
        "the folder is kept for the denied file: {:?}",
        listed(&e)
    );
    w.remote.client_mkdir(&["n1.md"]);
    w.remote.client_write(&["n1.md", "n4.md"], b"c4");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["n1.md", "n4.md"]).as_deref(),
        Some(&b"c4"[..]),
        "Hearth's folder's content comes into the kept folder: {:?}",
        listed(&e)
    );
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::Denied, "n1.md/n2.txt".to_owned())]
    );
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n1.md"])));
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["n1.md", "n2.txt"]).as_deref(),
        Some(&b"c2 edited"[..]),
        "the edit wins"
    );
}

/// E72's other half: the denied file is left as synced. Hearth's delete of
/// it stands, so the kept folder is no folder to join while it is there:
/// Hearth's new n1.md is the listed name clash, and nothing is uploaded.
/// Once the disk lets the file be read it goes from the device, the kept
/// folder with it, and Hearth's folder comes down with n4.md; the deleted
/// file is not sent back to Hearth (mutant N-E72b dropped its base and
/// sent it as new).
#[test]
fn e72_an_unchanged_denied_item_keeps_hearths_delete() {
    use crate::names::LocalPath;
    use crate::tree::ProblemKind;
    let (mut w, mut e) = synced(7203, VolumeRules::LINUX, &[(&["n1.md", "n2.txt"], b"c1")]);
    w.fs.denied.push(LocalPath::from_strs(&["n1.md", "n2.txt"]));
    w.remote.client_delete(&["n1.md"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_mkdir(&["n1.md"]);
    w.remote.client_write(&["n1.md", "n4.md"], b"c4");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(
        listed(&e).iter().any(|(k, _)| *k == ProblemKind::Denied),
        "{:?}",
        listed(&e)
    );
    assert!(
        w.remote.read_path(&["n1.md", "n2.txt"]).is_none(),
        "nothing sent back"
    );
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n1.md"])));
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
    assert!(
        w.remote.read_path(&["n1.md", "n2.txt"]).is_none(),
        "Hearth's delete stands"
    );
    assert_eq!(
        w.fs.read_file(&["n1.md", "n4.md"]).as_deref(),
        Some(&b"c4"[..])
    );
    assert_nothing_lost(&w, &[b"c1"]);
}

// ----- E73: deleted and made again at a name a swap on Hearth filled -----

/// Synced f8.txt and f9.txt; another device swaps them on Hearth (f8.txt
/// to swap-c7, f9.txt to f8.txt) and this device takes the swap in. Later
/// the person deletes f8.txt, the delete is confirmed after its quiet
/// period, and the person makes a new f8.txt, which the volume gives the
/// deleted file's number (inode) again, as ext4 does. The new file is not
/// the deleted one's copy moved where Hearth cannot follow (E58 looks for
/// that in another mount only): the delete goes, then the new file goes up
/// at the name. Before, the delete waited for the new file to be sent, and
/// the new file for the name the delete frees: Hearth's was listed `stuck`
/// and the device's `name_clash`, and nothing was sent. Also when Hearth's
/// change cursor has expired meanwhile.
#[test]
fn e73_a_file_deleted_and_made_again_under_its_old_number_is_sent() {
    use crate::names::LocalPath;
    for (seed, expire) in [(7301u64, false), (7302, true)] {
        let (mut w, mut e) = synced(
            seed,
            VolumeRules::LINUX,
            &[(&["f8.txt"], b"c5"), (&["f9.txt"], b"c6")],
        );
        w.remote.client_move(&["f8.txt"], &["swap-c7"]);
        w.remote.client_move(&["f9.txt"], &["f8.txt"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(w.fs.read_file(&["f8.txt"]).as_deref(), Some(&b"c6"[..]));
        assert_converged(&w, &e);
        if expire {
            w.remote.expire_markers();
        }
        let id = w.fs.file_id_at(&["f8.txt"]).expect("on disk");
        w.fs.remove(&["f8.txt"]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        // The read misses it; its quiet period ends and it is confirmed
        // gone, before anything is sent.
        let gone = |e: &Engine<MemStore>| {
            e.observe().expect("ok").nodes.iter().any(|n| {
                n.remote_path.as_ref().is_some_and(|p| p == &["f8.txt"]) && n.local.is_none()
            })
        };
        let mut steps = 0;
        while !gone(&e) {
            let _ = step_or_wake(&mut w, &mut e);
            steps += 1;
            assert!(steps < BOUND, "{seed}: confirmed gone");
        }
        w.fs.write_reusing_id(&["f8.txt"], id, b"c17");
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["f8.txt"]).as_deref(),
            Some(&b"c17"[..]),
            "{seed}: {:?}",
            listed(&e)
        );
        assert!(listed(&e).is_empty(), "{seed}: {:?}", listed(&e));
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"c6", b"c17"]);
    }
}

// ----- E63: an edit whose entry Hearth renamed to a name not holdable -----

/// Synced f4.txt and folder d2 on an NTFS device. The person edits f4.txt
/// and moves it to d2/f10.txt; meanwhile the web edits it and renames it to
/// d2/CON, a name this volume cannot hold. The person then renames d2 to
/// d11, and another device deletes d2 on Hearth. Hearth no longer has the
/// entry; the device's edit is on no other device: it goes up (row B, the
/// edit wins), nothing stays listed, and the web's version is in Hearth's
/// trash. Before, d11/f10.txt stayed listed `name_not_holdable` and was
/// never sent.
#[test]
fn e63_an_edit_whose_entry_hearth_renamed_unholdable_then_deleted_goes_up() {
    use crate::names::LocalPath;
    let (mut w, mut e) = synced(
        6301,
        VolumeRules::WINDOWS,
        &[(&["f4.txt"], b"c2"), (&["d2", "f3.txt"], b"c1")],
    );
    w.fs.write(&["f4.txt"], b"c13 edited here");
    w.fs.rename(&["f4.txt"], &["d2", "f10.txt"]);
    w.remote.client_write(&["f4.txt"], b"c14 from the web");
    w.remote.client_move(&["f4.txt"], &["d2", "CON"]);
    w.fs.rename(&["d2"], &["d11"]);
    w.remote.client_delete(&["d2"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let up = w
        .remote
        .files()
        .into_iter()
        .any(|(_, b)| b == b"c13 edited here");
    assert!(
        up,
        "the edit is on Hearth: {:?} {:?}",
        w.remote.files(),
        listed(&e)
    );
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c13 edited here", b"c14 from the web"]);
}

// ----- the surviving mutants of the last round -----

/// N-E56: confirming a replaced root forgets the scans' note of a mount's
/// folder gone from the disk (`absent_roots`), not only the pictures. Here
/// the note is there at the confirmation: the person deleted the share's
/// folder (listed `MountRootMissing`), then the whole root was replaced by
/// an empty folder, with no restart between (a restart forgets the note
/// anyway). The confirmed new root has no base of anything, so the share's
/// folder is made again with its files, as every mount's is (E56); kept,
/// the note held it missing for good.
#[test]
fn n_e56_a_mounts_folder_noted_gone_is_made_again_after_a_replaced_root() {
    use crate::engine::PauseReason;
    use crate::names::LocalPath;
    let (mut w, mut e) = setup(5602, VolumeRules::LINUX);
    w.remote
        .add_mount("share:2", "share", "home:8", "Club", "ada");
    w.remote.client_write(&["Club", "g.txt"], b"writable");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Club", "g.txt"]));
    w.fs.remove(&["Club"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e).into_iter().map(|(k, _)| k).collect::<Vec<_>>(),
        vec![crate::tree::ProblemKind::MountRootMissing]
    );
    w.fs = crate::testkit::FakeFs::new(VolumeRules::LINUX);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    e.confirm_replaced_root(&mut w.env()).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Club", "g.txt"]).as_deref(),
        Some(&b"writable"[..]),
        "{:?}",
        listed(&e)
    );
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
}

/// N-E62b: Hearth answers a creation with 409 `exists` naming the root of
/// a mount the device has not heard of yet: the share was placed at that
/// path on Hearth just before the device sent the folder it made there,
/// with no news between. That root has no parent, and no known mount to
/// be the root of: it is not taken in (taken in as a home entry, it would
/// have no place and be planned for ever, E62). The mounts answer then
/// brings the share; the person's folder is listed `mount_place_taken`,
/// nothing of it goes into the share, and the creation is not sent again.
#[test]
fn n_e62b_a_refusal_naming_the_root_of_a_mount_not_yet_known_is_not_taken_in() {
    use crate::names::LocalPath;
    let (mut w, mut e) = synced(6203, VolumeRules::LINUX, &[(&["h.txt"], b"home")]);
    w.remote
        .add_mount("team:1", "team", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.fs.write(&["Team", "f10.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let before = w.remote.log.len();
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert!(matches!(r, Settled::Idle { .. }), "{r:?}");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let sent = &w.remote.log[before..];
    assert!(
        sent.iter().filter(|r| r.as_str() == "make_folder").count() <= 1,
        "{sent:?}"
    );
    assert!(
        w.remote.read_path(&["Team", "f10.txt"]).is_none(),
        "{sent:?}"
    );
    // The person's folder and the mount's root are both listed there.
    let l = listed(&e);
    assert!(
        !l.is_empty()
            && l.iter()
                .all(|(k, p)| *k == crate::tree::ProblemKind::MountPlaceTaken && p == "Team"),
        "{l:?} {sent:?}"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "f10.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
}
