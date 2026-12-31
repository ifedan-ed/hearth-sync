//! E102: a write in the journal for an item in a share's folder, and the
//! person then replaces the share's folder with a folder of their own.
//!
//! A folder of the person's own at a mount's place is theirs: listed
//! `mount_place_taken`, nothing of it sent into the share (E70, the
//! rulings on E49 and E62). The read of the folder above knows that. A
//! step that runs before any such read did not: its looks said the file
//! was the pictured one at its path, and the journalled move, or the
//! upload, went out. A file in the person's own folder was sent into the
//! share (I3).

use super::*;
use crate::engine::Event;
use crate::store::Store;
use crate::tree::{OpKind, ProblemKind};

/// A synced home file, a share `Team` with a file and an empty folder.
pub(super) fn scene(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    w.remote.client_write(&["h.txt"], b"a file of home");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Steps until an operation of `kind` is in the journal, not yet sent.
pub(super) fn until_journalled(w: &mut World, e: &mut Engine<MemStore>, kind: OpKind) {
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == kind)
    {
        steps += 1;
        assert!(steps < BOUND, "never planned: {kind:?}");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// The person removes the share's folder and makes their own at its
/// place, with `file` (taken out first) put into it.
fn the_shares_folder_replaced_keeping(w: &mut World, file: &str) {
    w.fs.rename(&["Team", file], &[file]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.rename(&[file], &["Team", file]);
}

/// Runs to rest. A failed read of the root's marker stops sync for the
/// root; the person starts it again.
pub(super) fn rest(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..8 {
        match crate::testkit::run_to_idle(e, w, BOUND).expect("no store failure") {
            crate::testkit::Settled::Idle { .. } => return,
            crate::testkit::Settled::Paused(crate::engine::PauseReason::RootUnavailable) => {
                e.resume();
            }
            other => panic!("did not settle: {other:?}"),
        }
    }
    panic!("stopped for the root again and again");
}

/// The engine goes on with no word from the watcher, then with it.
pub(super) fn go_on(w: &mut World, e: &mut Engine<MemStore>) {
    rest(w, e);
    w.clock.advance(3_600_000_000_000);
    rest(w, e);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    rest(w, e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    rest(w, e);
}

#[test]
fn e102_a_journalled_move_into_a_share_is_not_sent_from_the_persons_own_folder_at_its_place() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = scene(102_001, rules);
        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
        e.notify(Event::WatcherOverflow);
        until_journalled(&mut w, &mut e, OpKind::MoveRemote);
        let from = w.remote.log.len();
        the_shares_folder_replaced_keeping(&mut w, "h.txt");
        go_on(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            !asked.iter().any(|r| r.starts_with("move")
                || r.starts_with("delete")
                || r.starts_with("create")),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            w.remote.read_path(&["h.txt"]).as_deref(),
            Some(&b"a file of home"[..]),
            "{rules:?}: Hearth keeps the file in home"
        );
        assert!(
            w.remote.read_path(&["Team", "h.txt"]).is_none(),
            "{rules:?}: nothing of the person's folder is in the share"
        );
        assert_eq!(
            w.fs.read_file(&["Team", "h.txt"]).as_deref(),
            Some(&b"a file of home"[..]),
            "{rules:?}: the device keeps the file where the person put it"
        );
        let listed: Vec<_> = e
            .observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect();
        assert!(
            listed.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
            "{rules:?}: {listed:?}"
        );
        assert_nothing_lost(&w, &[b"a file of home", b"the share's file"]);
    }
}

#[test]
fn e102_a_journalled_upload_into_a_share_is_not_sent_from_the_persons_own_folder_at_its_place() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = scene(102_002, rules);
        w.fs.write(&["Team", "new.txt"], b"made in the share");
        e.notify(Event::WatcherOverflow);
        until_journalled(&mut w, &mut e, OpKind::UploadNew);
        let from = w.remote.log.len();
        the_shares_folder_replaced_keeping(&mut w, "new.txt");
        go_on(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            w.remote.read_path(&["Team", "new.txt"]).is_none(),
            "{rules:?}: nothing of the person's folder is in the share: {asked:?}"
        );
        assert!(
            !asked
                .iter()
                .any(|r| r.starts_with("move") || r.starts_with("delete")),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            w.fs.read_file(&["Team", "new.txt"]).as_deref(),
            Some(&b"made in the share"[..]),
            "{rules:?}: the device keeps the file"
        );
        assert_nothing_lost(&w, &[b"made in the share", b"the share's file"]);
    }
}

/// The second reading of E100, note 8 (its probe B): no cut and no
/// folder put in the share's place. The move into `Team` is in the
/// journal; the person carries the file on into a folder held out of
/// sync (their own folder at another share's place) and removes the
/// share's folder. The journalled move went out all the same: the file
/// landed in the share on Hearth while the device had it only in the
/// held folder.
#[test]
fn e102_a_journalled_move_is_not_sent_after_the_file_was_carried_on_and_the_shares_folder_removed()
{
    let (mut w, mut e) = scene(102_003, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "bob");
    w.remote
        .client_write(&["Club", "club.txt"], b"the club's file");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    // `Club`'s folder replaced by a folder of the person's own: held.
    w.fs.remove(&["Club", "club.txt"]);
    w.fs.remove(&["Club"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Club"]);
    w.fs.write(&["Club", "mine.txt"], b"the person's own");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    until_journalled(&mut w, &mut e, OpKind::MoveRemote);
    let from = w.remote.log.len();
    w.fs.rename(&["Team", "h.txt"], &["Club", "h.txt"]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    // The watcher tells of all of it before the move's next try.
    e.notify(Event::WatcherOverflow);
    go_on(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert!(
        !asked
            .iter()
            .any(|r| r.starts_with("move") || r.starts_with("delete") || r.starts_with("create")),
        "{asked:?}"
    );
    assert!(
        w.remote.read_path(&["Team", "h.txt"]).is_none(),
        "the file is not in the share"
    );
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "Hearth keeps the file in home"
    );
    assert_eq!(
        w.fs.read_file(&["Club", "h.txt"]).as_deref(),
        Some(&b"a file of home"[..]),
        "the device keeps the file where the person put it"
    );
}

/// The review of E102: the look at the share's folder fails once (the
/// disk does not answer), with the folder replaced and no word from the
/// watcher. A look that failed says nothing about whose folder it is,
/// and nothing may be sent on it: the move, and the upload, were sent.
/// Each of the first calls of the disk after the replacement fails in
/// its own run, so the guard's own look is among them whatever comes
/// before it.
#[test]
fn e102_a_failed_look_at_the_shares_folder_sends_nothing() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for upload in [false, true] {
            for birth_times in [true, false] {
                for nth in 0..8 {
                    let (mut w, mut e) = scene(102_004, rules);
                    w.fs.birth_times = birth_times;
                    let file = if upload {
                        w.fs.write(&["Team", "new.txt"], b"made in the share");
                        e.notify(Event::WatcherOverflow);
                        until_journalled(&mut w, &mut e, OpKind::UploadNew);
                        "new.txt"
                    } else {
                        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
                        e.notify(Event::WatcherOverflow);
                        until_journalled(&mut w, &mut e, OpKind::MoveRemote);
                        "h.txt"
                    };
                    let from = w.remote.log.len();
                    the_shares_folder_replaced_keeping(&mut w, file);
                    w.fs.fail_at =
                        Some((w.fs.calls.len() + nth, crate::fs::FsError::Io("cut".into())));
                    go_on(&mut w, &mut e);
                    w.fs.fail_at = None;
                    go_on(&mut w, &mut e);
                    let asked = &w.remote.log[from..];
                    let what = format!(
                        "{rules:?}, an upload {upload}, birth times {birth_times}, the disk's call {nth} failing"
                    );
                    assert!(
                        w.remote.read_path(&["Team", file]).is_none(),
                        "{what}: nothing of the person's folder is in the share: {asked:?}"
                    );
                    assert!(
                        !asked
                            .iter()
                            .any(|r| r.starts_with("move") || r.starts_with("delete")),
                        "{what}: {asked:?}"
                    );
                    assert!(
                        w.fs.exists(&["Team", file]),
                        "{what}: the device keeps the file"
                    );
                }
            }
        }
    }
}

/// What goes to Hearth of an upload in pieces, whole or by blocks, or of
/// any other write.
pub(super) fn sent_since(w: &World, from: usize) -> Vec<String> {
    const SENDS: [&str; 12] = [
        "upload_start",
        "upload_chunk",
        "upload_finish",
        "blocks_start",
        "blocks_chunk",
        "blocks_finish",
        "create_file",
        "replace_content",
        "make_folder",
        "copy",
        "move",
        "delete_file",
    ];
    w.remote.log[from..]
        .iter()
        .filter(|r| SENDS.contains(&r.as_str()))
        .cloned()
        .collect()
}

const IN_PIECES: &[u8] = b"sent in pieces of four bytes";

/// `scene` with an engine that sends every file in pieces, by blocks when
/// `blocks`, and a new file of the person's in the share.
fn in_pieces(blocks: bool) -> (World, Engine<MemStore>) {
    let (mut w, e) = scene(102_005, VolumeRules::LINUX);
    if blocks {
        w.remote.limits.blocks = Some(crate::remote::BlocksLimits {
            min_file: 8,
            chunks_max: 100,
            sources_max: 8,
        });
    }
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 4;
    cfg.chunk_size = 4;
    let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "new.txt"], IN_PIECES);
    e.notify(Event::WatcherOverflow);
    (w, e)
}

/// `in_pieces` after `steps` steps, and how many requests of the upload had
/// gone out.
fn in_pieces_after(blocks: bool, steps: usize) -> (World, Engine<MemStore>, usize) {
    let (mut w, mut e) = in_pieces(blocks);
    let from = w.remote.log.len();
    for _ in 0..steps {
        let _ = step_or_wake(&mut w, &mut e);
    }
    let sent = sent_since(&w, from).len();
    (w, e, sent)
}

/// The steps of the upload in pieces after which something of it was sent
/// and the file was not yet made.
fn steps_partly_sent(blocks: bool) -> Vec<usize> {
    let mut out = Vec::new();
    for steps in 0..500 {
        let (w, _, sent) = in_pieces_after(blocks, steps);
        if w.remote.id_at(&["Team", "new.txt"]).is_some() {
            assert!(!out.is_empty(), "the upload took several steps");
            return out;
        }
        if sent > 0 {
            out.push(steps);
        }
    }
    panic!("never sent");
}

/// An upload partly sent when the share's folder is replaced: its next
/// piece and its finish are not sent, also when a look of the disk fails
/// meanwhile, and its session is given up.
#[test]
fn e102_an_upload_partly_sent_is_not_finished_from_the_persons_own_folder() {
    for blocks in [false, true] {
        for steps in steps_partly_sent(blocks) {
            for failing in std::iter::once(None).chain((0..5).map(Some)) {
                let what = format!("blocks {blocks}, after {steps} steps, call {failing:?} fails");
                let (mut w, mut e, _) = in_pieces_after(blocks, steps);
                the_shares_folder_replaced_keeping(&mut w, "new.txt");
                let from = w.remote.log.len();
                if let Some(nth) = failing {
                    w.fs.fail_at =
                        Some((w.fs.calls.len() + nth, crate::fs::FsError::Io("cut".into())));
                }
                go_on(&mut w, &mut e);
                assert!(
                    sent_since(&w, from).is_empty(),
                    "{what}: {:?}",
                    sent_since(&w, from)
                );
                assert!(
                    w.remote.read_path(&["Team", "new.txt"]).is_none(),
                    "{what}: nothing of the person's folder is in the share"
                );
                assert!(w.remote.open_uploads().is_empty(), "{what}: a session left");
                assert_eq!(
                    w.fs.read_file(&["Team", "new.txt"]).as_deref(),
                    Some(IN_PIECES),
                    "{what}: the device keeps the file"
                );
            }
        }
    }
}

/// The share's folder out of the way, under a name sync leaves alone, and
/// the person's own at its place, until the upload's next step was turned
/// back.
fn away_for_a_step(w: &mut World, e: &mut Engine<MemStore>) {
    let op = e
        .store()
        .ops()
        .expect("readable")
        .into_iter()
        .find(|o| o.kind == OpKind::UploadNew)
        .expect("the upload is in the journal");
    w.fs.rename(&["Team"], &["Team.tmp"]);
    w.fs.mkdir_all(&["Team"]);
    let mut steps = 0;
    while e.store().op(op.id).expect("readable").as_ref() == Some(&op) {
        steps += 1;
        assert!(steps < 500, "never tried again");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.fs.remove(&["Team"]);
    w.fs.rename(&["Team.tmp"], &["Team"]);
}

/// The same with the share's folder back after one step: the upload is
/// tried again from its start, and the file is made once.
#[test]
fn e102_an_upload_partly_sent_is_tried_again_when_the_shares_folder_is_back() {
    for blocks in [false, true] {
        for steps in steps_partly_sent(blocks) {
            let what = format!("blocks {blocks}, after {steps} steps");
            let (mut w, mut e, _) = in_pieces_after(blocks, steps);
            away_for_a_step(&mut w, &mut e);
            let from = w.remote.log.len();
            go_on(&mut w, &mut e);
            assert_eq!(
                w.remote.read_path(&["Team", "new.txt"]).as_deref(),
                Some(IN_PIECES),
                "{what}"
            );
            let finishes = sent_since(&w, from)
                .iter()
                .filter(|r| r.ends_with("_finish"))
                .count();
            assert_eq!(finishes, 1, "{what}");
            assert!(w.remote.open_uploads().is_empty(), "{what}: a session left");
            assert_converged(&w, &e);
        }
    }
}

/// Steps until `request`, whose answer is lost, was made.
pub(super) fn until_lost(w: &mut World, e: &mut Engine<MemStore>, request: &str) {
    w.remote
        .faults
        .push_back(crate::testkit::Fault::LoseAnswerTo(request.into()));
    let from = w.remote.log.len();
    let mut steps = 0;
    while !w.remote.log[from..].iter().any(|r| r == request) {
        steps += 1;
        assert!(steps < BOUND, "{request} was never sent");
        let _ = step_or_wake(w, e);
    }
}

/// The finish made the file and its answer was lost. The file on Hearth is
/// the device's own whatever stands at the share's place then: it keeps its
/// id, no second one is made, and an edit made after goes up only when the
/// share's folder is back, with no conflict copy.
#[test]
fn e102_a_finish_with_its_answer_lost_is_settled_when_the_shares_folder_was_replaced() {
    for (blocks, request) in [(false, "upload_finish"), (true, "blocks_finish")] {
        for back in [false, true] {
            let what = format!("{request}, back {back}");
            let (mut w, mut e) = in_pieces(blocks);
            until_lost(&mut w, &mut e, request);
            let id = w.remote.id_at(&["Team", "new.txt"]).expect("made");
            let from = w.remote.log.len();
            if back {
                away_for_a_step(&mut w, &mut e);
            } else {
                the_shares_folder_replaced_keeping(&mut w, "new.txt");
            }
            assert!(sent_since(&w, from).is_empty(), "{what}");
            w.fs.write(&["Team", "new.txt"], b"edited after it was sent");
            go_on(&mut w, &mut e);
            assert_eq!(
                w.remote.id_at(&["Team", "new.txt"]),
                Some(id),
                "{what}: the same entry"
            );
            assert_eq!(
                w.fs.read_file(&["Team", "new.txt"]).as_deref(),
                Some(&b"edited after it was sent"[..]),
                "{what}: the edit is kept"
            );
            assert_empty(&conflict_copies(&w));
            if back {
                assert_converged(&w, &e);
            } else {
                assert!(
                    sent_since(&w, from).is_empty(),
                    "{what}: {:?}",
                    sent_since(&w, from)
                );
                assert_eq!(
                    w.remote.read_path(&["Team", "new.txt"]).as_deref(),
                    Some(IN_PIECES),
                    "{what}"
                );
            }
        }
    }
}

/// A move into the share that Hearth made with its answer lost, and the
/// share's folder replaced: no second move, nothing deleted, and the entry
/// is the one the file always had.
#[test]
fn e102_a_move_with_its_answer_lost_is_not_sent_again_from_the_persons_own_folder() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = scene(102_006, rules);
        let id = w.remote.id_at(&["h.txt"]).expect("synced");
        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
        e.notify(Event::WatcherOverflow);
        until_lost(&mut w, &mut e, "move");
        let from = w.remote.log.len();
        the_shares_folder_replaced_keeping(&mut w, "h.txt");
        go_on(&mut w, &mut e);
        assert!(
            sent_since(&w, from).is_empty(),
            "{rules:?}: {:?}",
            sent_since(&w, from)
        );
        assert_eq!(w.remote.id_at(&["Team", "h.txt"]), Some(id), "{rules:?}");
        assert_eq!(
            w.fs.read_file(&["Team", "h.txt"]).as_deref(),
            Some(&b"a file of home"[..]),
            "{rules:?}: the device keeps the file where the person put it"
        );
        assert_nothing_lost(&w, &[b"a file of home", b"the share's file"]);
    }
}
