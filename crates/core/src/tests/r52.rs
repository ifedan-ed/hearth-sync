//! R52 (docs/sync.md 3.7 "Taking a file away", 3.17 R52; Maintainer,
//! 2026-11-27: "Let it all be on Hearth. Versioning is enough"): devices
//! keep no copies of what sync removes or replaces. What the engine takes
//! away is only ever the synced content, examined under a temporary name
//! first, for a replace and a delete alike (I2). The computer's trash is
//! never used: outside storage follows Hearth like any folder
//! (docs/decisions.md, 2026-12-06). Each test is named after the plan's
//! test it stands for where there is one.

use super::*;
use crate::fs::FsError;
use crate::tree::ProblemKind;

/// The engine's own files under the sync root but its marker: the
/// temporary places and `recovered/` (what must be empty when nothing is
/// kept).
fn engine_files(w: &World) -> Vec<String> {
    w.fs.files()
        .into_iter()
        .map(|f| f.path.display())
        .filter(|p| p.starts_with(".hearthsync/") && p != ".hearthsync/root")
        .collect()
}

/// The computer's trash, as (original path, bytes).
fn trashed(w: &World) -> Vec<(String, Vec<u8>)> {
    w.fs.trash
        .iter()
        .map(|t| (t.original.display(), t.bytes.clone()))
        .collect()
}

/// A world with an outside storage `Ext` (a mount of kind `external`):
/// no versions, no trash, holding `files` (paths below `Ext`).
fn outside(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("ext:1", "external", "ext:1", "Ext", "Maintainer");
    w.remote.mount_mut("ext:1").trash = false;
    w.remote.mount_mut("ext:1").versions = false;
    for (p, b) in files {
        let mut at = vec!["Ext"];
        at.extend_from_slice(p);
        w.remote.client_write(&at, b);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// replace-synced: a synced file edited on the web. The device takes the
/// new content and keeps nothing of the old: it is a version on Hearth.
#[test]
fn r52_replace_synced_keeps_no_copy_on_the_device() {
    let (mut w, mut e) = synced(5201, VolumeRules::LINUX, &[(&["a.txt"], b"old")]);
    w.remote.client_write(&["a.txt"], b"new");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"new"[..]));
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert!(w.fs.trash.is_empty(), "Hearth keeps the old content");
    assert!(w.remote.keeps(&crate::ids::Hash::of(b"old")), "a version");
    assert_nothing_lost(&w, &[b"old", b"new"]);
}

/// A delete on the web on the home mount: the synced file leaves the
/// device; its content is in Hearth's trash, and nowhere on the device.
#[test]
fn r52_a_delete_on_the_web_keeps_no_copy_on_the_device() {
    let (mut w, mut e) = synced(5202, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.remote.client_delete(&["a.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert!(w.fs.trash.is_empty(), "Hearth's trash has it");
    assert_nothing_lost(&w, &[b"a"]);
}

/// unseen-edit-then-trash: an edit that lands on the file after the
/// engine looked at it and as it renames it to its temporary name (a
/// program holding it open) is found by the examination: nothing is
/// taken away, the file goes back to its name, and row B sends the edit
/// up again as a new file (I2).
#[test]
fn r52_an_edit_that_lands_during_a_delete_goes_back_and_up() {
    let (mut w, mut e) = synced(5203, VolumeRules::LINUX, &[(&["a.txt"], b"synced")]);
    w.remote.client_delete(&["a.txt"]);
    w.fs.edit_after_call = Some(("rename_noreplace", b"edited meanwhile".to_vec()));
    settle(&mut w, &mut e);
    assert!(w.fs.edit_after_call.is_none(), "the edit landed");
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["a.txt"]).as_deref(),
        Some(&b"edited meanwhile"[..])
    );
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"edited meanwhile"[..])
    );
    assert_empty(&w.fs.trash);
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert_nothing_lost(&w, &[b"synced", b"edited meanwhile"]);
}

/// The same edit landing during a replace's swap: the old file, now
/// under the temporary name, is not the synced content and becomes a
/// conflict copy (I2), as before R52.
#[test]
fn r52_an_edit_that_lands_during_a_replace_is_kept_as_a_conflict_copy() {
    let (mut w, mut e) = synced(5204, VolumeRules::LINUX, &[(&["a.txt"], b"synced")]);
    w.remote.client_write(&["a.txt"], b"from the web");
    w.fs.edit_after_call = Some(("exchange", b"edited meanwhile".to_vec()));
    settle(&mut w, &mut e);
    assert!(w.fs.edit_after_call.is_none(), "the edit landed");
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["a.txt"]).as_deref(),
        Some(&b"from the web"[..])
    );
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(
        copies.values().next().map(Vec::as_slice),
        Some(&b"edited meanwhile"[..])
    );
    assert_empty(&w.fs.trash);
    assert_nothing_lost(&w, &[b"synced", b"from the web", b"edited meanwhile"]);
}

/// behind-the-back-remove: a file removed on Hearth's disk behind its
/// back (a `deleted` marker) on the home mount: the device takes Hearth's
/// state, its copy removed, nothing in the computer's trash (R55).
#[test]
fn r52_a_removal_behind_hearths_back_takes_hearths_state() {
    let (mut w, mut e) = synced(5206, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.remote.backend_delete(&["a.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert_eq!(trashed(&w), Vec::new());
}

/// The scene of a removal or a replace with the engine stopped after every
/// call it makes to the disk in turn, with a power cut of the disk at the
/// stop: whatever the point, the run settles with nothing lost, nothing
/// left in the engine's places and the device equal to Hearth, and no copy
/// in the computer's trash (R55 on every mount). `trash`: the home mount,
/// which keeps versions and a trash, so the old content is still on
/// Hearth; otherwise the outside storage `Ext`, which keeps neither, and
/// follows Hearth like any folder (docs/decisions.md, 2026-12-06).
fn crash_at_every_call(trash: bool, replace: bool) {
    let files: &[(&[&str], &[u8])] = &[(&["a.txt"], b"old")];
    let at: &[&str] = if trash { &["a.txt"] } else { &["Ext", "a.txt"] };
    let fresh = || {
        let (mut w, e) = if trash {
            synced(5211, VolumeRules::LINUX, files)
        } else {
            outside(5211, files)
        };
        if replace {
            w.remote.client_write(at, b"new");
        } else {
            w.remote.client_delete(at);
        }
        (w, e)
    };
    // How many disk calls the change takes without a stop.
    let (mut w, mut e) = fresh();
    let from = w.fs.calls.len();
    settle(&mut w, &mut e);
    let total = w.fs.calls.len() - from;
    assert!(total > 10, "the change crosses its durable points: {total}");
    for k in 0..total {
        let (mut w, mut e) = fresh();
        let at = w.fs.calls.len() + k;
        w.fs.fail_at = Some((at, FsError::Io("the device stopped here".into())));
        let mut steps = 0;
        while w.fs.fail_at.is_some() {
            steps += 1;
            assert!(steps < BOUND, "the stop at call {k} was never met");
            if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        // The stop: the engine's memory is gone, and the disk's unflushed
        // changes with it.
        let store = e.into_store();
        w.fs.power_cut();
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert!(
            engine_files(&w).is_empty(),
            "stop at call {k}: {:?}",
            engine_files(&w)
        );
        assert_eq!(trashed(&w), Vec::new(), "stop at call {k}");
        if trash {
            assert_nothing_lost(&w, &[b"old"]);
        }
        assert!(
            e.observe().expect("ok").problems.is_empty(),
            "stop at call {k}"
        );
    }
}

#[test]
fn r52_a_stop_at_any_call_of_a_delete_loses_nothing() {
    crash_at_every_call(true, false);
}

/// The same on outside storage without a trash (rewritten from
/// `r52_a_stop_at_any_call_of_a_delete_to_the_computers_trash_loses_nothing`):
/// the removal is carried through at every stop, with no copy kept.
#[test]
fn a_stop_at_any_call_of_a_delete_on_outside_storage_ends_converged() {
    crash_at_every_call(false, false);
}

/// The same for a replace on outside storage without versions (rewritten
/// from `r52_a_stop_at_any_call_of_a_replace_to_the_computers_trash_loses_nothing`).
#[test]
fn a_stop_at_any_call_of_a_replace_on_outside_storage_ends_converged() {
    crash_at_every_call(false, true);
}

/// Finding 2 of the review of 2026-11-29: a replace on a mount with
/// versions, stopped at every disk call with a power cut. The exchange can
/// be undone by the cut until both folders are flushed; it is recorded
/// `Swapped` only after that, and the check of what the temporary name
/// holds tells the download from the replaced file by its file id.
#[test]
fn r52_a_stop_at_any_call_of_a_replace_loses_nothing() {
    crash_at_every_call(true, true);
}

/// held-migrated (engine): a root with an old `.hearthsync/held/` from a
/// test build starts; its contents are in `recovered/`, each listed once,
/// and nothing is removed.
#[test]
fn r52_held_migrated() {
    let (mut w, e) = synced(5212, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&[".hearthsync", "held", "2026-11-20", "3-b.txt"], b"held b");
    w.fs.write(&[".hearthsync", "held", "2026-11-21", "4-c.txt"], b"held c");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(
        !w.fs.exists(&[".hearthsync", "held"]),
        "{:?}",
        engine_files(&w)
    );
    let obs = e.observe().expect("ok");
    let mut kept: Vec<Vec<u8>> = obs
        .recovered
        .iter()
        .map(|r| {
            assert!(r.path.display().starts_with(".hearthsync/recovered/"));
            let parts: Vec<String> = r
                .path
                .0
                .iter()
                .map(crate::names::LocalName::display)
                .collect();
            let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
            w.fs.read_file(&refs).expect("there")
        })
        .collect();
    kept.sort();
    assert_eq!(kept, vec![b"held b".to_vec(), b"held c".to_vec()]);
    let listed = obs
        .problems
        .iter()
        .filter(|p| p.kind == ProblemKind::Recovered)
        .count();
    assert_eq!(listed, 2);
    // A second start lists them no more than once.
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert_eq!(obs.recovered.len(), 2);
    assert_eq!(
        obs.problems
            .iter()
            .filter(|p| p.kind == ProblemKind::Recovered)
            .count(),
        2
    );
    assert_nothing_lost(&w, &[b"held b", b"held c"]);
}

/// A file in `recovered/` the person took away: at the next start its row
/// and listing go. One with no row after a lost database is recorded and
/// listed again. The engine never removes one.
#[test]
fn r52_recovered_follows_what_the_person_does_with_it() {
    let (mut w, e) = synced(5213, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&[".hearthsync", "tmp", "op900"], b"orphan one");
    w.fs.write(&[".hearthsync", "tmp", "op901"], b"orphan two");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert_eq!(obs.recovered.len(), 2);
    let gone = obs.recovered[0].path.clone();
    let parts: Vec<String> = gone
        .0
        .iter()
        .map(crate::names::LocalName::display)
        .collect();
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    w.fs.remove(&refs);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert_eq!(obs.recovered.len(), 1);
    assert_eq!(
        obs.problems
            .iter()
            .filter(|p| p.kind == ProblemKind::Recovered)
            .count(),
        1
    );
    // The database lost: the file still there is recorded and listed again.
    drop(e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    assert_eq!(obs.recovered.len(), 1);
    assert_eq!(
        obs.problems
            .iter()
            .filter(|p| p.kind == ProblemKind::Recovered)
            .count(),
        1
    );
}

/// E34 (the simulator, r21b): the web renames a synced file into a name
/// the device ignores. Its entry leaves the node for one of its own (R21
/// part 2), and the device's copy is taken away; Hearth's current file
/// holds that very content, so the copy is unlinked, not sent to the
/// computer's trash (3.7: the trash only where Hearth keeps nothing).
#[test]
fn e34_a_file_renamed_into_an_ignored_name_is_not_trashed() {
    let (mut w, mut e) = synced(5216, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.remote.client_move(&["a.txt"], &[".DS_Store"]);
    e.notify(crate::engine::Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert!(w.fs.trash.is_empty(), "{:?}", trashed(&w));
    assert_eq!(
        w.remote.read_path(&[".DS_Store"]).as_deref(),
        Some(&b"a"[..])
    );
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert_nothing_lost(&w, &[b"a"]);
}
