//! E142: Hearth changes only the case of a name, on a volume that holds both
//! spellings as one name: the rename goes through a temporary name. Whichever
//! call the disk refuses on the way, and however often, nothing is deleted
//! or put aside, and the new spelling arrives.

use super::*;
use crate::engine::{Event, PauseReason};
use crate::fs::FsError;
use crate::tree::ProblemKind;

/// Both sides are read twice, an hour apart. A refusal that hit the look at
/// the sync folder itself has paused the engine: the host resumes it.
fn hours_later(w: &mut World, e: &mut Engine<MemStore>, hours: usize) {
    for _ in 0..hours {
        w.clock.advance(3_601_000_000_000);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        for _ in 0..20 {
            match run_to_idle(e, w, BOUND).expect("no store failure") {
                Settled::Idle { .. } => break,
                Settled::Paused(PauseReason::RootUnavailable) => e.resume(),
                other => panic!("did not settle: {other:?}"),
            }
        }
    }
}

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
        hours_later(&mut w, &mut e, 2);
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

/// Ends on both sides alike, nothing listed, deleted on Hearth or left
/// under a name of the engine's own; `kept` are contents that must be there.
fn comes_to_a_good_end(w: &mut World, e: &mut Engine<MemStore>, kept: &[&[u8]], what: &str) {
    w.fs.refuse_calls.clear();
    hours_later(w, e, 3);
    let problems = e.observe().expect("observable").problems;
    assert!(problems.is_empty(), "{what}: {problems:#?}");
    let here = w.fs.user_files();
    for content in kept {
        let held = here.values().any(|c| c == content);
        assert!(held, "{what}: {:?}", here.keys());
    }
    assert_eq!(here.len(), kept.len(), "{what}: {:?}", here.keys());
    let deleted = w.remote.log.iter().any(|r| r.starts_with("delete"));
    assert!(!deleted, "{what}: deleted on Hearth");
    assert_converged(w, e);
}

/// `a.txt` renamed to `A.txt` by Hearth, stopped where the item stands under
/// the operation's temporary name and the rename from there was refused.
fn stopped_between_two_names(rules: VolumeRules) -> (World, Engine<MemStore>) {
    for at in 0..400 {
        let (mut w, mut e) = synced(1421, rules, &[(&["a.txt"], b"a")]);
        w.remote.client_move(&["a.txt"], &["A.txt"]);
        e.notify(Event::RemoteHint);
        w.fs.fail_at = Some((w.fs.calls.len() + at, FsError::PermissionDenied));
        for _ in 0..200 {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        if w.fs.user_files().is_empty() {
            return (w, e);
        }
    }
    panic!("the item never stood between its two names");
}

/// The second rename is refused, and at the next tries every look is: not
/// known where the item is, the operation still stays.
#[test]
fn a_folder_closed_between_two_tries_loses_nothing() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        for tries in [1, 5, 40] {
            let what = format!("{rules:?}, {tries} tries");
            let (mut w, mut e) = stopped_between_two_names(rules);
            let told = e.observe().expect("observable").problems;
            assert_eq!(told.len(), 1, "{what}: {told:#?}");
            w.fs.refuse_calls = vec![("stat", FsError::PermissionDenied)];
            for _ in 0..tries {
                let _ = step_or_wake(&mut w, &mut e);
            }
            comes_to_a_good_end(&mut w, &mut e, &[b"a"], &what);
        }
    }
}

/// The person puts a file of their own at the name meanwhile: both stay.
#[test]
fn a_file_put_at_the_name_meanwhile_ends_the_wait() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let what = format!("{rules:?}");
        let (mut w, mut e) = stopped_between_two_names(rules);
        w.fs.write(&["A.txt"], b"the person's");
        comes_to_a_good_end(&mut w, &mut e, &[b"a", b"the person's"], &what);
    }
}

/// The same at the old spelling: theirs is another file on Hearth, and this
/// device can hold only one of the two names. Ours is listed for the clash,
/// under the name it has (E135), and takes its own when theirs is gone.
#[test]
fn a_file_put_at_the_old_spelling_meanwhile_is_a_clash_and_no_loss() {
    for rules in [VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let what = format!("{rules:?}");
        let (mut w, mut e) = stopped_between_two_names(rules);
        w.fs.write(&["a.txt"], b"the person's");
        hours_later(&mut w, &mut e, 3);
        let told = e.observe().expect("observable").problems;
        assert_eq!(told.len(), 1, "{what}: {told:#?}");
        assert_eq!(told[0].kind, ProblemKind::NameClash, "{what}: {told:#?}");
        let ours = w.fs.read_file(&[told[0].path.as_str()]);
        assert_eq!(ours.as_deref(), Some(&b"a"[..]), "{what}: {told:#?}");
        let there = w.remote.files();
        assert_eq!(there.len(), 2, "{what}: {:?}", there.keys());
        w.fs.remove(&["a.txt"]);
        hours_later(&mut w, &mut e, 2);
        assert_empty(&e.observe().expect("observable").problems);
        let here = w.fs.user_files();
        let ours = here.get("A.txt").map(Vec::as_slice);
        assert_eq!(ours, Some(&b"a"[..]), "{what}: {:?}", here.keys());
        assert_converged(&w, &e);
    }
}

/// Hearth swaps two names, so one of the two is parked under a name of the
/// engine's own; any one call on the way is refused.
#[test]
fn a_refusal_while_an_item_is_parked_loses_nothing() {
    for err in [FsError::PermissionDenied, FsError::InUse] {
        for at in 0..400 {
            let what = format!("{err:?}, call {at}");
            let files: [(&[&str], &[u8]); 2] = [(&["docs", "in"], b"in"), (&["a.txt"], b"a")];
            let (mut w, mut e) = synced(1422, VolumeRules::LINUX, &files);
            w.remote.client_move(&["docs"], &["between"]);
            w.remote.client_move(&["a.txt"], &["docs"]);
            w.remote.client_move(&["between"], &["a.txt"]);
            e.notify(Event::RemoteHint);
            w.fs.fail_at = Some((w.fs.calls.len() + at, err.clone()));
            for _ in 0..200 {
                let _ = step_or_wake(&mut w, &mut e);
            }
            let hit = w.fs.fail_at.take().is_none();
            comes_to_a_good_end(&mut w, &mut e, &[b"a", b"in"], &what);
            if !hit {
                break;
            }
        }
    }
}

/// Two refusals on the way of a swap, the second at any of the calls that
/// follow the first (a refused flush, then a refused look at the target).
#[test]
fn two_refusals_while_an_item_is_parked_lose_nothing() {
    for at in 0..400 {
        let mut hit = false;
        for then in 0..16 {
            let what = format!("call {at}, then {then}");
            let files: [(&[&str], &[u8]); 2] = [(&["docs", "in"], b"in"), (&["a.txt"], b"a")];
            let (mut w, mut e) = synced(1423, VolumeRules::LINUX, &files);
            w.remote.client_move(&["docs"], &["between"]);
            w.remote.client_move(&["a.txt"], &["docs"]);
            w.remote.client_move(&["between"], &["a.txt"]);
            e.notify(Event::RemoteHint);
            w.fs.fail_at = Some((w.fs.calls.len() + at, FsError::PermissionDenied));
            let mut second = false;
            for _ in 0..200 {
                let _ = step_or_wake(&mut w, &mut e);
                if w.fs.fail_at.is_none() && !second {
                    second = true;
                    w.fs.fail_at = Some((w.fs.calls.len() + then, FsError::PermissionDenied));
                }
            }
            w.fs.fail_at = None;
            hit |= second;
            comes_to_a_good_end(&mut w, &mut e, &[b"a", b"in"], &what);
        }
        if !hit {
            break;
        }
    }
}
