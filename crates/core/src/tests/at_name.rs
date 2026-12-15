//! The looks before a write answer as a read of the folder would
//! (`engine/exec/at_name.rs`; docs/plans/engine-reliable.md, piece 3).
//!
//! E89 was one look that judged the name it asked the disk for, on a
//! volume that answers a `stat` of one spelling with the item it holds
//! under another. These scenes hold the other looks before a request to
//! Hearth to the same answer: an item renamed by case alone to a name the
//! device ignores, after the plan and before the step, is for sync gone,
//! and nothing is told Hearth of it under the name it left.

use super::*;
use crate::engine::Event;
use crate::store::Store;
use crate::tree::OpKind;

/// Steps the engine until an operation of `kind` is in the journal.
fn until_planned(w: &mut World, e: &mut Engine<MemStore>, kind: OpKind) {
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == kind)
    {
        steps += 1;
        assert!(steps < BOUND, "{kind:?} was never planned");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// A new folder `work.TMP`, its making on Hearth planned, is renamed by
/// case alone to `work.tmp`, which the device ignores (`*.tmp`), on a
/// volume that takes both spellings for one name. The look before the
/// request asked the disk for `work.TMP` and was answered with the folder
/// held as `work.tmp`: it was made on Hearth under the name it had left,
/// and deleted there again once the folder was read. Now the look answers
/// as the read does, and Hearth is told nothing.
#[test]
fn a_folder_renamed_by_case_to_an_ignored_name_before_its_making_is_not_made_on_hearth() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(8901, rules, &[(&["keep.txt"], b"k")]);
        w.fs.mkdir_all(&["work.TMP"]);
        e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
        until_planned(&mut w, &mut e, OpKind::MkdirRemote);
        w.fs.rename(&["work.TMP"], &["work.tmp"]);
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            !asked
                .iter()
                .any(|r| r == "make_folder" || r.starts_with("delete")),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            remote_names_of(&w),
            vec!["keep.txt".to_owned()],
            "{rules:?}"
        );
        assert!(w.fs.exists(&["work.tmp"]), "{rules:?}");
        assert_converged(&w, &e);
    }
}

/// A synced file renamed by the person (`a.TMP` to `b.TMP`: a move for
/// Hearth), and then, after the move was planned and before it is sent,
/// by case alone to the ignored `b.tmp`. The look before the move asked
/// the disk for `b.TMP` and was answered with the file held as `b.tmp`:
/// the move went to Hearth, and the delete after it. Now no move is sent:
/// for sync the file left the device (R21 (a)), and Hearth's is deleted
/// once, into its trash.
#[test]
fn a_file_renamed_by_case_to_an_ignored_name_before_its_move_is_not_moved_on_hearth() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let (mut w, mut e) = synced(
            8902,
            rules,
            &[(&["a.TMP"], b"notes"), (&["keep.txt"], b"k")],
        );
        w.fs.rename(&["a.TMP"], &["b.TMP"]);
        e.notify(Event::WatcherOverflow);
        until_planned(&mut w, &mut e, OpKind::MoveRemote);
        w.fs.rename(&["b.TMP"], &["b.tmp"]);
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        let asked = &w.remote.log[from..];
        assert!(
            !asked.iter().any(|r| r.starts_with("move")),
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            asked.iter().filter(|r| r.starts_with("delete")).count(),
            1,
            "{rules:?}: {asked:?}"
        );
        assert_eq!(
            remote_names_of(&w),
            vec!["keep.txt".to_owned()],
            "{rules:?}"
        );
        assert!(w.remote.keeps(&Hash::of(b"notes")), "in the trash");
        // The ignored file stays on the device, untouched, and nothing
        // is listed.
        assert_eq!(w.fs.read_file(&["b.tmp"]).as_deref(), Some(&b"notes"[..]));
        assert!(
            e.observe().expect("observable").problems.is_empty(),
            "{rules:?}: {:#?}",
            e.observe().expect("observable").problems
        );
    }
}

/// Where case is part of the name the `stat` answers for the asked name
/// alone, which is then the name held: the look lists no folder
/// (docs/performance.md).
#[test]
fn where_case_is_part_of_the_name_the_look_lists_no_folder() {
    let (mut w, mut e) = synced(8903, VolumeRules::LINUX, &[(&["keep.txt"], b"k")]);
    w.fs.mkdir_all(&["work.TMP"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    until_planned(&mut w, &mut e, OpKind::MkdirRemote);
    let calls = |w: &World, name: &str| w.fs.calls.iter().filter(|c| **c == name).count();
    let lists = calls(&w, "list_dir");
    // One step: the making's look and its request.
    let before = w.remote.log.len();
    let mut steps = 0;
    while !w.remote.log[before..].iter().any(|r| r == "make_folder") {
        steps += 1;
        assert!(steps < BOUND, "the folder was never made");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert_eq!(
        calls(&w, "list_dir"),
        lists,
        "no folder listed for the look"
    );
}

/// The names Hearth holds at the top of home.
fn remote_names_of(w: &World) -> Vec<String> {
    w.remote.files().keys().cloned().collect()
}
