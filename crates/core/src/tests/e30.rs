//! E30 (the simulator's seeds 166 and 149; contract changelog (l)): a
//! device plans a write on its base, Hearth is restored from a backup, and
//! the write reaches the restored server before the device has read the
//! feed's 410 `epoch`. The restored entry carries the base's etag, so the
//! write's condition held and the restored content was overwritten.
//!
//! With `epoch-writes` in hello, every write carries the epochs of the
//! mounts it was planned on (8.1); Hearth answers a write in a past it no
//! longer has 412 `epoch` and changes nothing; the engine then drops the
//! operation and resyncs those mounts without their base (6.8), so the
//! device's edit becomes a conflict copy beside Hearth's content, a delete
//! is not sent (the file comes back), a move leaves the item at both
//! places (R48). Once the header was sent it is sent for good: the store
//! keeps it across a restart, and Hearth would answer 428 without it.
//!
//! The core tests each land a restore between the plan and the write: the
//! operation is journalled, then the fake Hearth takes a new epoch, then
//! the engine runs on. On the engine before E30 each write was sent with
//! no epoch, passed its condition, and replaced or removed what the
//! restored Hearth held.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::remote::Epochs;
use crate::store::{MetaKey, Store};
use crate::testkit::Fault;
use crate::tree::OpKind;

/// Steps until an operation of `kind` is in the journal, and checks that
/// no write was sent meanwhile: the restore that follows lands between the
/// plan and the write.
fn step_until_planned(w: &mut World, e: &mut Engine<MemStore>, kind: OpKind) {
    let writes = w.remote.write_epochs.len();
    let mut steps = 0;
    loop {
        if e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == kind)
        {
            break;
        }
        steps += 1;
        assert!(steps < BOUND, "no {kind:?} was planned");
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert_eq!(
        w.remote.write_epochs.len(),
        writes,
        "no write before the restore: {:?}",
        &w.remote.write_epochs[writes..]
    );
}

/// The folder the person changed something in, told to the engine.
fn changed_root(e: &mut Engine<MemStore>) {
    e.notify(Event::FolderChanged(LocalPath::root()));
}

/// Hearth's files whose names mark them as conflict copies.
fn remote_copies(w: &World) -> BTreeMap<String, Vec<u8>> {
    w.remote
        .files()
        .into_iter()
        .filter(|(k, _)| k.contains(" (conflict "))
        .collect()
}

/// Seed 166: offline, the device edits `n1` (c1 to c4); Hearth is restored;
/// back online the replace is sent on the base's etag, which the restored
/// Hearth holds again. It is refused 412 `epoch`; the mount is resynced
/// without its base: Hearth's `n1` keeps c1 and the device's c4 goes up as
/// a conflict copy. Before E30 the replace went through and c1 left
/// Hearth's current files.
#[test]
fn e30_a_replace_planned_before_a_restore_keeps_both_contents() {
    let (mut w, mut e) = synced(3001, VolumeRules::LINUX, &[(&["n1"], b"c1")]);
    w.fs.write(&["n1"], b"c4");
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::Upload);
    w.remote.new_epoch("e2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 1),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(w.remote.read_path(&["n1"]).as_deref(), Some(&b"c1"[..]));
    let copies = remote_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies.values().all(|v| v == b"c4"), "{copies:?}");
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c1", b"c4"]);
}

/// Seed 149: Hearth is restored first; the person edits `f5.txt` (c3 to
/// c8) before the device has taken up the restored Hearth. The edit is
/// planned on the old base and refused 412 `epoch`; Hearth's c3 keeps the
/// name and c8 goes up as a conflict copy (R22 part 2, R48).
#[test]
fn e30_an_edit_after_a_restore_does_not_replace_what_hearth_has() {
    let (mut w, mut e) = synced(
        3002,
        VolumeRules::LINUX,
        &[
            (&["f5.txt"], b"c3"),
            (&["d1", "f7.txt"], b"c5"),
            (&["d1", "f8.txt"], b"c6"),
        ],
    );
    w.remote.new_epoch("e2");
    w.fs.write(&["f5.txt"], b"c8");
    changed_root(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 1),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(w.remote.read_path(&["f5.txt"]).as_deref(), Some(&b"c3"[..]));
    let copies = remote_copies(&w);
    assert!(
        copies.len() == 1 && copies.values().all(|v| v == b"c8"),
        "{copies:?}"
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"c3", b"c5", b"c6", b"c8"]);
}

/// A delete planned before a restore is refused 412 `epoch` and never sent
/// again: after the resync without history the file is only on Hearth and
/// comes back to the device (R13, R48: a delete made before the loss and
/// not sent is never sent). Before E30 the delete removed it from Hearth's
/// current files.
#[test]
fn e30_a_delete_planned_before_a_restore_is_not_sent() {
    let (mut w, mut e) = synced(
        3003,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["k.txt"], b"k")],
    );
    w.fs.remove(&["a.txt"]);
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::DeleteRemote);
    w.remote.new_epoch("e2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 1),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(w.remote.read_path(&["a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_converged(&w, &e);
}

/// A folder's delete planned before a restore: the same, for the folder
/// and everything in it.
#[test]
fn e30_a_folder_delete_planned_before_a_restore_is_not_sent() {
    let (mut w, mut e) = synced(
        3004,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["k.txt"], b"k")],
    );
    w.fs.remove(&["d", "a.txt"]);
    w.fs.remove(&["d"]);
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::DeleteRemoteFolder);
    w.remote.new_epoch("e2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 1),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_eq!(w.fs.read_file(&["d", "a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_converged(&w, &e);
}

/// A rename planned before a restore: refused 412 `epoch`; after the
/// resync the item is at both places (R48: a move made before the loss and
/// not sent leaves the item at both places), and nothing is removed.
#[test]
fn e30_a_rename_planned_before_a_restore_leaves_the_item_at_both_places() {
    let (mut w, mut e) = synced(3005, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.rename(&["a.txt"], &["b.txt"]);
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::MoveRemote);
    w.remote.new_epoch("e2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 1),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(w.remote.read_path(&["a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_eq!(w.remote.read_path(&["b.txt"]).as_deref(), Some(&b"a"[..]));
    assert_converged(&w, &e);
}

/// An upload in a session, with the restore landing between its start and
/// its finish: the session's epochs are judged at the finish (10.5), which
/// is refused 412 `epoch`; the session is aborted before the node is
/// planned again (R26), and the edit goes up as a conflict copy in a new
/// session. Before E30 the finish replaced Hearth's content.
#[test]
fn e30_a_session_started_before_a_restore_is_aborted_not_finished() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 8;
    cfg.chunk_size = 4;
    let mut w = World::new(3006, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    w.remote.client_write(&["big.bin"], b"the first content");
    settle(&mut w, &mut e);
    w.fs.write(&["big.bin"], b"the device's later content");
    changed_root(&mut e);
    let from = w.remote.log.len();
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == "upload_start") {
        steps += 1;
        assert!(steps < BOUND, "the session starts");
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.remote.new_epoch("e2");
    settle(&mut w, &mut e);
    assert!(
        w.remote
            .write_epochs
            .iter()
            .any(|(n, _)| n == "upload_finish 412"),
        "{:?}",
        w.remote.write_epochs
    );
    assert!(
        w.remote.open_uploads().is_empty(),
        "the session was aborted"
    );
    assert_eq!(
        w.remote.read_path(&["big.bin"]).as_deref(),
        Some(&b"the first content"[..])
    );
    let copies = remote_copies(&w);
    assert!(
        copies.len() == 1 && copies.values().all(|v| v == b"the device's later content"),
        "{copies:?}"
    );
    assert_converged(&w, &e);
}

/// Names swapped on the device (R53), carried through on Hearth as one
/// operation, with the restore landing between its plan and its first
/// move: the move is refused 412 `epoch`, and the operation goes with the
/// resync of its mount, not into its way back (nothing is undone, no
/// transient name is left on Hearth). After the resync Hearth's contents
/// keep their names and the device's, which differ, go up as conflict
/// copies (6.8's price for a rename made before the loss), and nothing is
/// lost.
#[test]
fn e30_a_swap_planned_before_a_restore_goes_with_the_resync() {
    let (mut w, mut e) = synced(
        3007,
        VolumeRules::LINUX,
        &[(&["x.txt"], b"x"), (&["y.txt"], b"y")],
    );
    w.fs.rename(&["x.txt"], &["t.txt"]);
    w.fs.rename(&["y.txt"], &["x.txt"]);
    w.fs.rename(&["t.txt"], &["y.txt"]);
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::SwapRemote);
    w.remote.new_epoch("e2");
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 1),
        "{:?}",
        w.remote.write_epochs
    );
    let names: Vec<String> = w.remote.files().into_keys().collect();
    assert!(
        !names.iter().any(|n| n.contains(" (swap ")),
        "no transient name left: {names:?}"
    );
    assert_eq!(w.remote.read_path(&["x.txt"]).as_deref(), Some(&b"x"[..]));
    assert_eq!(w.remote.read_path(&["y.txt"]).as_deref(), Some(&b"y"[..]));
    let mut copies: Vec<Vec<u8>> = remote_copies(&w).into_values().collect();
    copies.sort();
    assert_eq!(copies, vec![b"x".to_vec(), b"y".to_vec()]);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"x", b"y"]);
}

/// Every write carries the epoch of the mount it was planned on, and
/// nothing else: a small upload, a replace, a copy, a session's start and
/// finish, a folder made, a move, a file's and a folder's delete. A chunk,
/// a status and an abort carry none (they change no mount), so they are
/// not among the writes judged.
#[test]
fn e30_every_write_carries_the_mounts_epoch() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 8;
    cfg.chunk_size = 4;
    cfg.copy_check_min = 1;
    let mut w = World::new(3008, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    settle(&mut w, &mut e);
    w.fs.write(&["small"], b"s");
    w.fs.write(&["big.bin"], b"more than eight bytes");
    w.fs.mkdir_all(&["d"]);
    w.fs.write(&["d", "in.txt"], b"i");
    w.fs.write(&["dup1"], b"dupe");
    changed_root(&mut e);
    settle(&mut w, &mut e);
    w.fs.write(&["dup2"], b"dupe");
    w.fs.write(&["small"], b"t");
    w.fs.rename(&["d", "in.txt"], &["moved.txt"]);
    changed_root(&mut e);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    w.fs.remove(&["moved.txt"]);
    w.fs.remove(&["d"]);
    changed_root(&mut e);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let names: BTreeSet<&str> = w
        .remote
        .write_epochs
        .iter()
        .map(|(n, _)| n.as_str())
        .collect();
    for kind in [
        "create_file",
        "replace_content",
        "copy",
        "upload_start",
        "upload_finish",
        "make_folder",
        "move",
        "delete_file",
        "delete_folder",
    ] {
        assert!(names.contains(kind), "{kind} was sent: {names:?}");
    }
    let e1 = Epochs::of(["e1".to_owned()]);
    for (n, epochs) in &w.remote.write_epochs {
        assert_eq!(epochs, &e1, "{n}");
    }
    assert!(w.remote.device_sent_epochs());
}

/// Once sent, the header is never dropped: the flag is in the store before
/// the first such write leaves (here the engine stops right after that
/// request, its answer lost), and a new engine on the same store sends the
/// epochs although Hearth's hello no longer offers `epoch-writes`. Without
/// the durable flag Hearth would answer 428 (8.1).
#[test]
fn e30_the_header_is_never_dropped_once_sent() {
    let (mut w, mut e) = synced(3009, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    assert_eq!(e.store().meta(MetaKey::EpochWrites).expect("ok"), None);
    w.fs.write(&["a.txt"], b"a2");
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::Upload);
    w.remote.faults.push_back(Fault::LostAfter);
    let writes = w.remote.write_epochs.len();
    let mut steps = 0;
    while w.remote.write_epochs.len() == writes {
        steps += 1;
        assert!(steps < BOUND, "the write is sent");
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(e.store().meta(MetaKey::EpochWrites).expect("ok").is_some());
    let store = e.into_store();
    w.remote.epoch_writes = false;
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    w.fs.write(&["a.txt"], b"a3");
    changed_root(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (0, 0),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(w.remote.read_path(&["a.txt"]).as_deref(), Some(&b"a3"[..]));
    assert!(w.remote.write_epochs.iter().all(|(_, x)| !x.is_empty()));
    assert_converged(&w, &e);
}

/// Without the feature, and never having sent the header, the engine
/// writes as before: no epochs on any write, no flag in the store.
#[test]
fn e30_without_the_feature_no_epochs_are_sent() {
    let mut w = World::new(3010, VolumeRules::LINUX);
    w.remote.epoch_writes = false;
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    w.remote.client_write(&["a.txt"], b"a");
    settle(&mut w, &mut e);
    w.fs.write(&["a.txt"], b"a2");
    w.fs.write(&["b.txt"], b"b");
    changed_root(&mut e);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(
        !w.remote.write_epochs.is_empty(),
        "a write carried the epochs"
    );
    assert!(w.remote.write_epochs.iter().all(|(_, x)| x.is_empty()));
    assert!(!w.remote.device_sent_epochs());
    assert_eq!(e.store().meta(MetaKey::EpochWrites).expect("ok"), None);
}

/// Hearth holds the device to the header but the store no longer says so
/// (its database was lost) and hello does not offer the feature: the
/// write goes without epochs and is answered 428 with `details.condition`
/// `"epoch"`. The flag is recorded and the item planned again at once, so
/// its next try carries the epochs and succeeds. Before the field was
/// read, the engine listed it as a faulty request for good and sent the
/// same request on every try; then it listed it and never tried again.
#[test]
fn e30_a_428_for_missing_epochs_sends_the_item_again_with_them() {
    let (mut w, e) = synced(3011, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.remote.epoch_writes = false;
    w.remote.hold_device_to_epochs();
    assert_eq!(e.store().meta(MetaKey::EpochWrites).expect("ok"), None);
    // A new start reads the hello that no longer offers the feature.
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    w.fs.write(&["a.txt"], b"a2");
    changed_root(&mut e);
    // One refusal for the missing epochs; the flag is recorded and the
    // edit goes up again at once, with them, and nothing else is needed
    // (review 2026-11-29, finding 8: it waited for the next edit before).
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (1, 0),
        "{:?}",
        w.remote.write_epochs
    );
    assert!(e.store().meta(MetaKey::EpochWrites).expect("ok").is_some());
    assert_eq!(w.remote.read_path(&["a.txt"]).as_deref(), Some(&b"a2"[..]));
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
}

/// After a lost database the epochs sent are only ones this device applied
/// since: the start reads the mounts and lists every mount before it plans
/// (I12), so a mount row's epoch is the one its resync took. Here Hearth
/// was also restored (a new epoch) while the device was away, holds the
/// device to the header, and does not offer the feature: the first write
/// goes without epochs (428), and every later one carries the new epoch
/// alone, never the one the lost database had.
#[test]
fn e30_after_a_lost_database_only_epochs_applied_since_are_sent() {
    let (mut w, e) = synced(3012, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    drop(e);
    w.remote.hold_device_to_epochs();
    w.remote.epoch_writes = false;
    w.remote.new_epoch("e2");
    w.fs.write(&["b.txt"], b"b");
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    w.fs.write(&["b.txt"], b"b2");
    changed_root(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.epoch_refusals(),
        (1, 0),
        "{:?}",
        w.remote.write_epochs
    );
    let e2 = Epochs::of(["e2".to_owned()]);
    let sent: Vec<&Epochs> = w
        .remote
        .write_epochs
        .iter()
        .map(|(_, x)| x)
        .filter(|x| !x.is_empty())
        .collect();
    assert!(!sent.is_empty(), "something was sent");
    assert!(
        sent.iter().all(|x| **x == e2),
        "{:?}",
        w.remote.write_epochs
    );
    assert_eq!(w.remote.read_path(&["b.txt"]).as_deref(), Some(&b"b2"[..]));
    assert_converged(&w, &e);
}

/// Contract (m) (Hearth 8cf3ad8e): 412 `epoch` comes only for an epoch the
/// write named that is stale; a storage the write touches without naming
/// it gives the ordinary 412 `precondition` with the entry. The device
/// renames a file while the web moves its entry into a share (another
/// storage); the device's move is planned on the old picture and answered
/// 412 with the entry. The engine takes the entry in, reads the feed and
/// plans again (E23): the file ends where Hearth put it, with no resync
/// (nothing listed again) and no second copy anywhere.
#[test]
fn e30_a_move_whose_entry_went_to_another_storage_is_planned_again_not_resynced() {
    let (mut w, mut e) = setup(3001, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["a.txt"], b"the file");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["a.txt"], &["b.txt"]);
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::MoveRemote);
    w.remote.client_move(&["a.txt"], &["Team", "a.txt"]);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let refused = w
        .remote
        .write_epochs
        .iter()
        .filter(|(n, _)| n.ends_with(" 412"))
        .count();
    assert_eq!(refused, 0, "no 412 epoch: {:?}", w.remote.write_epochs);
    let asked = w.remote.busy_requests_since(from);
    assert!(asked.iter().any(|r| r == "move"), "{asked:?}");
    assert!(!asked.iter().any(|r| r == "tree"), "no resync: {asked:?}");
    let files = w.fs.user_files();
    assert_eq!(
        files.into_iter().collect::<Vec<_>>(),
        vec![("Team/a.txt".to_owned(), b"the file".to_vec())],
        "where Hearth put it, one copy"
    );
    assert_eq!(w.remote.files().len(), 1, "{:?}", w.remote.files());
}

/// Review note 39: a folder that crossed mounts of one storage, learnt
/// first from a refusal's entry, is listed, as the feed's upsert of it
/// would have it listed (6.6 rule 4: what is inside keeps numbers the new
/// mount's feed never sends). The device makes a folder `x` at home while
/// the web moves the folder `x` of a share on home's own storage there;
/// the creation is refused 409 `exists` with that folder, whose file then
/// comes to the device at its new place and is never taken for deleted.
#[test]
fn note_39_a_folder_learnt_from_a_refusal_across_mounts_is_listed() {
    let (mut w, mut e) = setup(3901, VolumeRules::LINUX);
    w.remote
        .add_mount("share:2", "share", "home:1", "Mine", "Maintainer");
    w.remote.client_write(&["Mine", "x", "y.txt"], b"inside");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.mkdir_all(&["x"]);
    changed_root(&mut e);
    step_until_planned(&mut w, &mut e, OpKind::MkdirRemote);
    w.remote.client_move(&["Mine", "x"], &["x"]);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        w.remote.log[from..].iter().any(|r| r == "make_folder"),
        "the creation was sent and refused"
    );
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["x", "y.txt"]).as_deref(),
        Some(&b"inside"[..])
    );
    assert_eq!(
        w.remote.read_path(&["x", "y.txt"]).as_deref(),
        Some(&b"inside"[..])
    );
    assert!(w.fs.trash.is_empty(), "nothing taken for deleted");
}

/// Review 2026-11-29 finding 11 (changelog (m), contract 8.1, 18.7): each
/// storage has its own epoch, and a write is refused 412 `epoch` when any
/// epoch it names is not that storage's present one. The device moves a
/// file from its home into a share on another storage, planned on both
/// mounts; the share's storage alone is restored before the move is sent.
/// The move names the share's past epoch and is refused, though it names
/// home's present one too, and the share is resynced; the file ends at one
/// place and nothing is lost. A fake with one epoch for every storage took
/// the move, since it named one present epoch.
#[test]
fn e30_a_move_into_a_share_restored_alone_is_refused_for_its_epoch() {
    let (mut w, mut e) = setup(3011, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["a.txt"], b"a");
    w.remote.client_write(&["Team", "t.txt"], b"t");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["a.txt"], &["Team", "a.txt"]);
    e.notify(Event::WatcherOverflow);
    step_until_planned(&mut w, &mut e, OpKind::MoveRemote);
    w.remote.new_storage_epoch("home:9", "r2");
    settle(&mut w, &mut e);
    let (_, refused) = w.remote.epoch_refusals();
    assert!(refused >= 1, "{:?}", w.remote.write_epochs);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"a", b"t"]);
}
