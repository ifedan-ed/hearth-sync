//! E141: Hearth moves or renames an item and the disk refuses it for its
//! access rules. It is listed `denied`, the engine rests (I7), the rest
//! syncs, and once the disk allows it the item goes where Hearth has it.

use super::*;
use crate::engine::Event;
use crate::fs::FsError;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    let problems = e.observe().expect("observable").problems;
    problems.into_iter().map(|p| (p.kind, p.path)).collect()
}

#[test]
fn a_move_the_disk_refuses_is_listed_and_the_engine_rests() {
    // What moves (a folder or a file), where to, and whether the folder
    // cannot be read either.
    let cases: [(&[&str], &[&str], bool); 5] = [
        (&["docs"], &["other", "docs"], false),
        (&["docs"], &["other", "docs"], true),
        (&["docs"], &["papers"], false),
        (&["docs"], &["papers"], true),
        (&["a.txt"], &["other", "a.txt"], false),
    ];
    for (from, to, unreadable) in cases {
        let what = format!("{from:?} to {to:?}, unreadable {unreadable}");
        let files: [(&[&str], &[u8]); 3] = [
            (&["docs", "in"], b"in"),
            (&["a.txt"], b"a"),
            (&["other", "c.txt"], b"c"),
        ];
        let (mut w, mut e) = synced(1410, VolumeRules::LINUX, &files);
        if unreadable {
            w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
        }
        w.fs.refuse_calls = vec![("rename_noreplace", FsError::PermissionDenied)];
        w.remote.client_move(from, to);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let told = listed(&e);
        assert_eq!(told.len(), 1, "{what}: {told:?}");
        assert_eq!(told[0].0, ProblemKind::Denied, "{what}: {told:?}");
        // The slow timer and a full scan try again, and it rests again.
        w.clock.advance(3_601_000_000_000);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(listed(&e).len(), 1, "{what}: {:?}", listed(&e));
        // The disk allows it.
        w.fs.refuse_calls.clear();
        w.fs.unlistable.clear();
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_empty(&e.observe().expect("observable").problems);
        assert_converged(&w, &e);
    }
}

/// Hearth gives a folder and a file each other's name, and the disk refuses
/// the folder's rename: nothing is lost or left under one of the engine's
/// own names for good, and both arrive once the disk allows it.
#[test]
fn a_swap_whose_moves_the_disk_refuses_rests_and_is_carried_through_later() {
    for name in ["a.txt", "z.txt"] {
        for unreadable in [false, true] {
            let what = format!("{name}, unreadable {unreadable}");
            let files: [(&[&str], &[u8]); 2] = [(&[name], b"file"), (&["docs", "in"], b"in")];
            let (mut w, mut e) = synced(1411, VolumeRules::LINUX, &files);
            if unreadable {
                w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
                e.notify(Event::WatcherOverflow);
                settle(&mut w, &mut e);
            }
            w.fs.refuse_calls = vec![("rename_noreplace", FsError::PermissionDenied)];
            w.remote.client_move(&["docs"], &["between"]);
            w.remote.client_move(&[name], &["docs"]);
            w.remote.client_move(&["between"], &[name]);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            assert!(!listed(&e).is_empty(), "{what}: told of nothing");
            w.fs.refuse_calls.clear();
            w.fs.unlistable.clear();
            w.clock.advance(3_601_000_000_000);
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            assert_empty(&e.observe().expect("observable").problems);
            let file = w.fs.read_file(&["docs"]);
            assert_eq!(file.as_deref(), Some(&b"file"[..]), "{what}");
            assert_converged(&w, &e);
        }
    }
}
