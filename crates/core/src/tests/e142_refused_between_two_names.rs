//! E142: Hearth changes only the case of a name, on a volume that holds both
//! spellings as one name: the rename goes through a temporary name. Whichever
//! call the disk refuses on the way, and however often, nothing is deleted
//! or put aside, and the new spelling arrives.

use super::*;
use crate::engine::Event;
use crate::fs::FsError;

fn renamed_with_a_refusal(rules: VolumeRules, folder: bool, err: &FsError, times: usize) {
    let (from, to): (&[&str], &[&str]) = if folder {
        (&["docs"], &["DOCS"])
    } else {
        (&["a.txt"], &["A.txt"])
    };
    // Past the last call of the rename the refusal hits nothing: the end.
    for at in 0..400 {
        let what = format!("{rules:?}, folder {folder}, {err:?} {times} times, call {at}");
        let files: [(&[&str], &[u8]); 2] = [(&["docs", "in"], b"in"), (&["a.txt"], b"a")];
        let (mut w, mut e) = synced(1420, rules, &files);
        let sent = w.remote.log.len();
        w.remote.client_move(from, to);
        e.notify(Event::RemoteHint);
        w.fs.fail_at = Some((w.fs.calls.len() + at, err.clone()));
        let mut left = times - 1;
        for _ in 0..200 {
            let _ = step_or_wake(&mut w, &mut e);
            if w.fs.fail_at.is_none() && left > 0 {
                // The same refusal again, at the next rename.
                left -= 1;
                w.fs.fail_call = Some(("rename_noreplace", err.clone()));
            }
        }
        let hit = w.fs.fail_at.take().is_none();
        w.fs.fail_call = None;
        for _ in 0..2 {
            w.clock.advance(3_601_000_000_000);
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
        }
        let deleted = w.remote.log[sent..].iter().any(|r| r.starts_with("delete"));
        assert!(!deleted, "{what}: deleted on Hearth");
        let problems = e.observe().expect("observable").problems;
        assert!(problems.is_empty(), "{what}: {problems:#?}");
        let top = if folder { "DOCS/in" } else { "A.txt" };
        let here = w.fs.user_files();
        assert!(here.contains_key(top), "{what}: {:?}", here.keys());
        assert_eq!(here.len(), 2, "{what}: {:?}", here.keys());
        assert_converged(&w, &e);
        if !hit {
            return;
        }
    }
}

#[test]
fn a_refusal_for_access_rules_between_two_names_loses_nothing() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for folder in [false, true] {
            renamed_with_a_refusal(rules, folder, &FsError::PermissionDenied, 1);
            renamed_with_a_refusal(rules, folder, &FsError::PermissionDenied, 4);
        }
    }
}

#[test]
fn a_refusal_for_an_item_in_use_between_two_names_loses_nothing() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for folder in [false, true] {
            renamed_with_a_refusal(rules, folder, &FsError::InUse, 1);
            renamed_with_a_refusal(rules, folder, &FsError::InUse, 4);
        }
    }
}
