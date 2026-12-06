//! R52 (docs/sync.md 3.7 "Taking a file away", 3.17 R52; Maintainer,
//! 2026-11-27: "Let it all be on Hearth. Versioning is enough"): devices
//! keep no copies of what sync removes or replaces. What the engine takes
//! away is only ever the synced content, examined under a temporary name
//! first, for a replace and a delete alike (I2). Where Hearth keeps nothing
//! of what leaves, it goes to the computer's trash; where the computer has
//! none, it stays, listed `no_trash`, with the person's Remove. Each test is
//! named after the plan's test it stands for where there is one.

use super::*;
use crate::fs::FsError;
use crate::ids::NodeId;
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

/// The node of a path on disk.
fn node_at(e: &Engine<MemStore>, path: &str) -> NodeId {
    e.observe()
        .expect("observable")
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().is_some_and(|p| p.display() == path))
        .map(|n| n.node)
        .expect("a node at the path")
}

/// The kinds listed for a node.
fn listed(e: &Engine<MemStore>, path: &str) -> Vec<ProblemKind> {
    let n = node_at(e, path);
    e.observe()
        .expect("observable")
        .problems
        .iter()
        .filter(|p| p.node == Some(n))
        .map(|p| p.kind)
        .collect()
}

/// A world with an outside storage `Ext` (a mount of kind `external`, the
/// one kind of place where the computer's trash keeps what leaves, R56):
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

/// outside-delete, outside-replace: on a mount without trash and
/// versions, each old content goes to the computer's trash under its own
/// name and original place; the new content is at the name.
#[test]
fn r52_outside_delete_and_replace_go_to_the_computers_trash() {
    let (mut w, mut e) = outside(
        5205,
        &[(&["d", "f1.txt"], b"one"), (&["d", "f2.txt"], b"two")],
    );
    w.remote.client_delete(&["Ext", "d", "f1.txt"]);
    w.remote.client_write(&["Ext", "d", "f2.txt"], b"two, new");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let mut t = trashed(&w);
    t.sort();
    assert_eq!(
        t,
        vec![
            ("Ext/d/f1.txt".to_string(), b"one".to_vec()),
            ("Ext/d/f2.txt".to_string(), b"two".to_vec()),
        ]
    );
    assert!(!w.fs.exists(&["Ext", "d", "f1.txt"]));
    assert_eq!(
        w.fs.read_file(&["Ext", "d", "f2.txt"]).as_deref(),
        Some(&b"two, new"[..])
    );
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert_nothing_lost(&w, &[b"one", b"two", b"two, new"]);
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

/// no-trash: an outside mount on a volume with no trash. A delete
/// arrives: the file is where it was, listed `no_trash`, and the other
/// files sync; the person's Remove then removes it and the listing goes.
#[test]
fn r52_no_trash_leaves_a_deleted_file_listed_until_the_persons_remove() {
    let (mut w, mut e) = outside(5207, &[(&["a.txt"], b"a"), (&["b.txt"], b"b")]);
    w.fs.no_trash = Some("this volume has no trash".into());
    w.remote.client_delete(&["Ext", "a.txt"]);
    w.remote.client_write(&["Ext", "c.txt"], b"c");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Ext", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Ext", "c.txt"]).as_deref(),
        Some(&b"c"[..])
    );
    assert_eq!(listed(&e, "Ext/a.txt"), vec![ProblemKind::NoTrash]);
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    // Nothing more is tried while nothing changes.
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Ext", "a.txt"]));
    assert_eq!(w.remote.busy_requests_since(before), Vec::<String>::new());
    // The person's Remove.
    let n = node_at(&e, "Ext/a.txt");
    e.remove_without_trash(n).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["Ext", "a.txt"]));
    assert_empty(&w.fs.trash);
    assert_empty(&e.observe().expect("ok").problems);
}

/// no-trash, a replace: the old content stays at its name, the new one is
/// not put in place, and it is listed; Remove lets the replace go on.
#[test]
fn r52_no_trash_leaves_a_replaced_file_in_place_until_the_persons_remove() {
    let (mut w, mut e) = outside(5208, &[(&["a.txt"], b"old")]);
    w.fs.no_trash = Some("this volume has no trash".into());
    w.remote.client_write(&["Ext", "a.txt"], b"new");
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Ext", "a.txt"]).as_deref(),
        Some(&b"old"[..])
    );
    assert_eq!(listed(&e, "Ext/a.txt"), vec![ProblemKind::NoTrash]);
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    // Nothing was sent up: the device's old content is not an edit.
    assert_eq!(
        w.remote.read_path(&["Ext", "a.txt"]).as_deref(),
        Some(&b"new"[..])
    );
    let n = node_at(&e, "Ext/a.txt");
    e.remove_without_trash(n).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Ext", "a.txt"]).as_deref(),
        Some(&b"new"[..])
    );
    assert_empty(&e.observe().expect("ok").problems);
}

/// The person's Remove is durable (the lead's ruling of 2026-11-28: a
/// person's explicit decision survives a restart). Chosen, and the engine
/// stopped before it acted: the next start removes the file and does not
/// list it again. Before, the choice was kept in memory, so the start
/// listed the item `no_trash` once more and the file stayed.
#[test]
fn r52_no_trash_remove_survives_a_restart() {
    let (mut w, mut e) = outside(5214, &[(&["a.txt"], b"a"), (&["b.txt"], b"b")]);
    w.fs.no_trash = Some("this volume has no trash".into());
    w.remote.client_delete(&["Ext", "a.txt"]);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e, "Ext/a.txt"), vec![ProblemKind::NoTrash]);
    let n = node_at(&e, "Ext/a.txt");
    e.remove_without_trash(n).expect("ok");
    // The stop, before any step: only the store goes on.
    let store = e.into_store();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["Ext", "a.txt"]));
    assert_empty(&w.fs.trash);
    assert_empty(&e.observe().expect("ok").problems);
}

/// The person's Remove is for the content that was listed. The file is
/// edited after the choice: the edit is sent up again (row B), and when
/// Hearth then deletes the new content, it is listed `no_trash` again and
/// stays, rather than being unlinked on the strength of a choice the
/// person made about other bytes.
#[test]
fn r52_no_trash_remove_does_not_cover_a_content_changed_since() {
    let (mut w, mut e) = outside(5215, &[(&["a.txt"], b"a")]);
    w.fs.no_trash = Some("this volume has no trash".into());
    w.remote.client_delete(&["Ext", "a.txt"]);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e, "Ext/a.txt"), vec![ProblemKind::NoTrash]);
    let n = node_at(&e, "Ext/a.txt");
    e.remove_without_trash(n).expect("ok");
    w.fs.write(&["Ext", "a.txt"], b"edited after the choice");
    e.notify(crate::engine::Event::FolderChanged(
        crate::names::LocalPath::from_strs(&["Ext"]),
    ));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["Ext", "a.txt"]).as_deref(),
        Some(&b"edited after the choice"[..])
    );
    w.remote.client_delete(&["Ext", "a.txt"]);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Ext", "a.txt"]).as_deref(),
        Some(&b"edited after the choice"[..])
    );
    assert_eq!(listed(&e, "Ext/a.txt"), vec![ProblemKind::NoTrash]);
    assert_nothing_lost(&w, &[b"edited after the choice"]);
}

/// Remove applies only to an item listed `no_trash`: on any other node
/// it does nothing.
#[test]
fn r52_remove_without_trash_ignores_an_item_not_so_listed() {
    let (mut w, mut e) = outside(5209, &[(&["a.txt"], b"a")]);
    let n = node_at(&e, "Ext/a.txt");
    e.remove_without_trash(n).expect("ok");
    w.remote.client_delete(&["Ext", "a.txt"]);
    settle(&mut w, &mut e);
    assert_eq!(trashed(&w), vec![("Ext/a.txt".to_string(), b"a".to_vec())]);
}

/// A fault of the computer's trash that passes (an I/O error) is tried
/// again; the file waits under its temporary name meanwhile, examined, and
/// then goes to the trash. Nothing is put back or listed for it.
#[test]
fn r52_a_trash_that_fails_once_is_tried_again() {
    let (mut w, mut e) = outside(5210, &[(&["a.txt"], b"a")]);
    w.fs.fail_call = Some(("move_to_system_trash", FsError::Io("busy".into())));
    w.remote.client_delete(&["Ext", "a.txt"]);
    settle(&mut w, &mut e);
    assert!(w.fs.fail_call.is_none(), "the fault was met");
    assert_converged(&w, &e);
    assert_eq!(trashed(&w), vec![("Ext/a.txt".to_string(), b"a".to_vec())]);
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
}

/// The scene of a removal or a replace with the engine stopped after every
/// call it makes to the disk in turn, with a power cut of the disk at the
/// stop: whatever the point, the run settles with nothing lost, nothing
/// left in the engine's places and the device equal to Hearth, the old
/// contents in the computer's trash once each (or in none, where Hearth
/// keeps them). `trash`: the home mount, which keeps versions and a trash;
/// otherwise the outside storage `Ext`, which keeps neither.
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
        let olds = w.fs.trash.iter().filter(|t| t.bytes == b"old").count();
        assert_eq!(
            olds,
            usize::from(!trash),
            "stop at call {k}: {:?}",
            trashed(&w)
        );
        assert_nothing_lost(&w, &[b"old"]);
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

#[test]
fn r52_a_stop_at_any_call_of_a_delete_to_the_computers_trash_loses_nothing() {
    crash_at_every_call(false, false);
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

#[test]
fn r52_a_stop_at_any_call_of_a_replace_to_the_computers_trash_loses_nothing() {
    crash_at_every_call(false, true);
}

/// Review 2026-11-29 finding 15 (mutants 8 and 21): the trash step is
/// journalled (`OpState::Trashing`, which the observation shows) before
/// the call to the computer's trash, so a stop inside that call, after the
/// system finished it, is found finished at the next start: the file is in
/// the trash, nothing is under the temporary name, and the operation ends
/// there. The start reads the disk no more than the start of a settled
/// engine does (no second read of the file's folder), and its first idle
/// step already finds the device converged (no wait for a missing item to
/// be confirmed gone). Without the journalled state the operation is still
/// `Swapped`, finds its temporary name empty, has the folder read again
/// and the item waits as missing.
fn a_stop_inside_the_trash_call(replace: bool) {
    let files: &[(&[&str], &[u8])] = &[(&["a.txt"], b"old")];
    let fresh = || {
        let (mut w, e) = outside(5215, files);
        if replace {
            w.remote.client_write(&["Ext", "a.txt"], b"new");
        } else {
            w.remote.client_delete(&["Ext", "a.txt"]);
        }
        (w, e)
    };
    // Steps until the first idle answer, the clock left where it is.
    let to_first_idle = |w: &mut World, e: &mut Engine<MemStore>| {
        for _ in 0..BOUND {
            if e.step(&mut w.env()).expect("ok") != crate::engine::StepOutcome::Worked {
                return;
            }
        }
        panic!("never idle");
    };
    let reads = |w: &World, from: usize| {
        w.fs.calls[from..]
            .iter()
            .filter(|c| **c == "list_dir")
            .count()
    };
    // What a start of the settled engine reads.
    let (mut w, mut e) = fresh();
    settle(&mut w, &mut e);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let from = w.fs.calls.len();
    to_first_idle(&mut w, &mut e);
    let settled_reads = reads(&w, from);
    // The stop: inside the trash call, once the system has done it.
    let (mut w, mut e) = fresh();
    w.fs.trash_answer_lost = Some(FsError::Io("the device stopped here".into()));
    for _ in 0..BOUND {
        if w.fs.trash_answer_lost.is_none() {
            break;
        }
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    assert!(
        w.fs.trash_answer_lost.is_none(),
        "the trash was never called"
    );
    assert_eq!(trashed(&w).len(), 1, "the trash call was made");
    // The journal says what the step was doing when it stopped.
    let states: Vec<String> = e
        .observe()
        .expect("ok")
        .ops
        .into_iter()
        .map(|o| o.state)
        .collect();
    assert_eq!(states, vec!["Trashing".to_owned()]);
    let store = e.into_store();
    w.fs.power_cut();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    let from = w.fs.calls.len();
    to_first_idle(&mut w, &mut e);
    assert_eq!(reads(&w, from), settled_reads, "{:?}", &w.fs.calls[from..]);
    assert_converged(&w, &e);
    let left = e.observe().expect("ok").ops;
    assert!(left.is_empty(), "{left:?}");
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert_nothing_lost(&w, &[b"old"]);
}

#[test]
fn finding_15_a_stop_inside_a_deletes_trash_call_is_finished_at_the_start() {
    a_stop_inside_the_trash_call(false);
}

#[test]
fn finding_15_a_stop_inside_a_replaces_trash_call_is_finished_at_the_start() {
    a_stop_inside_the_trash_call(true);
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

/// A synced world of `n` files `f0.txt`... with these settings.
pub(super) fn many(seed: u64, n: usize, cfg: crate::config::Config) -> (World, Engine<MemStore>) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    for i in 0..n {
        w.remote
            .client_write(&[format!("f{i}.txt").as_str()], format!("{i}").as_bytes());
    }
    settle(&mut w, &mut e);
    (w, e)
}

/// The web deletes 60 of a mount's 100 files, and the device pauses
/// before its first removal, removes nothing until the person confirms,
/// then all 60.
fn mass_delete_from_web(max_ops: usize) {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = max_ops;
    let (mut w, mut e) = many(5214, 100, cfg);
    for i in 0..60 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(crate::engine::PauseReason::MassChange(v)) = r else {
        panic!("R1: no pause: {r:?}");
    };
    assert_eq!(
        w.fs.user_files().len(),
        100,
        "R1: removed before the question (budget {max_ops})"
    );
    assert_eq!(v.items.len(), 1, "{v:?}");
    assert_eq!(v.items[0].count, 60, "{v:?}");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 40);
}

/// mass-delete-from-web, in one planning pass.
#[test]
fn r52_mass_delete_from_web_pauses_before_the_first_removal() {
    mass_delete_from_web(1000);
}

/// The same with an operations budget smaller than the change: a pass of
/// ten removals under the thresholds used to be journalled and carried
/// out, so fifty files left the device before the question. The first
/// cut pass now counts the rest of the plan before it journals anything.
#[test]
fn r52_mass_delete_larger_than_a_pass_pauses_before_the_first_removal() {
    mass_delete_from_web(10);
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

/// E35 (the simulator, r52-no-trash): the person's Remove does not take
/// the listing away by itself. Until the removal, or the replace it lets
/// go on, is done, the old file is at its name and Hearth's new content
/// waits, so the item stays listed `no_trash`; the listing goes with the
/// step that ends the wait. Before, Remove cleared it at once, and between
/// the press and the download the device neither held Hearth's content nor
/// said why.
#[test]
fn e35_a_no_trash_listing_stays_until_the_removal_is_done() {
    let (mut w, mut e) = outside(5217, &[(&["b.txt"], b"old")]);
    w.fs.no_trash = Some("this volume has no trash".into());
    w.remote.client_write(&["Ext", "b.txt"], b"new");
    settle(&mut w, &mut e);
    assert_eq!(listed(&e, "Ext/b.txt"), vec![ProblemKind::NoTrash]);
    let n = node_at(&e, "Ext/b.txt");
    e.remove_without_trash(n).expect("ok");
    assert_eq!(listed(&e, "Ext/b.txt"), vec![ProblemKind::NoTrash]);
    let mut steps = 0;
    while w.fs.read_file(&["Ext", "b.txt"]).as_deref() != Some(&b"new"[..]) {
        steps += 1;
        assert!(steps < BOUND, "the replace never went on");
        assert_eq!(listed(&e, "Ext/b.txt"), vec![ProblemKind::NoTrash]);
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&e.observe().expect("ok").problems);
}

/// R1W (the simulator, seed 19): deletes made on the web reach the device
/// a few per feed read, and the engine settles between them. R1 counts
/// "between two confirmations", so the count runs on across settles (and
/// across a restart, from the store): of 60 of 100 files deleted in
/// batches of 5, the device removes 50 and pauses before the 51st. Before,
/// each settle ended the count, and all 60 went without a question.
#[test]
fn r1w_deletes_in_small_batches_pause_before_the_fifty_first() {
    let (mut w, mut e) = many(5218, 100, World::config(VolumeRules::LINUX));
    let mut paused = None;
    for batch in 0..12 {
        for i in batch * 5..batch * 5 + 5 {
            w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
        }
        if batch == 4 {
            // A restart in the middle: the count is in the store.
            e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
        }
        e.notify(crate::engine::Event::RemoteHint);
        match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
            Settled::Idle { .. } => {}
            Settled::Paused(crate::engine::PauseReason::MassChange(v)) => {
                paused = Some((batch, v));
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    let Some((batch, v)) = paused else {
        panic!("R1: no pause; {} files left", w.fs.user_files().len());
    };
    assert_eq!(batch, 10, "the batch that crosses fifty");
    assert_eq!(
        w.fs.user_files().len(),
        50,
        "paused before the 51st removal"
    );
    assert_eq!(v.items.len(), 1, "{v:?}");
    assert_eq!(v.items[0].count, 55, "{v:?}");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 45);
}

/// The scene of review 2026-11-29 finding 1: a replace on an outside mount
/// whose computer has no trash, so the swap is undone; that swap back is
/// refused once (the file in use), and before it is tried again the person
/// saves over the downloaded file, or removes it. The old file, examined
/// and the synced content, must not stay under the temporary name: it goes
/// back to its name (removed case, listed `no_trash` as a refused trash
/// is) or beside it as a conflict copy (saved-over case, not listed).
fn swap_back_meets_a_changed_target(removed: bool) -> (World, Engine<MemStore>) {
    let fresh = || {
        let (mut w, e) = outside(5230, &[(&["a.txt"], b"old")]);
        w.fs.no_trash = Some("this volume has no trash".into());
        w.remote.client_write(&["Ext", "a.txt"], b"new");
        (w, e)
    };
    // The disk calls of the replace without a fault: the second exchange
    // is the swap back.
    let (mut w, mut e) = fresh();
    let from = w.fs.calls.len();
    settle(&mut w, &mut e);
    let back = w.fs.calls[from..]
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == "exchange")
        .map(|(i, _)| i)
        .nth(1)
        .expect("the swap and the swap back");
    let (mut w, mut e) = fresh();
    let at = w.fs.calls.len() + back;
    w.fs.fail_at = Some((at, FsError::InUse));
    let mut steps = 0;
    while w.fs.fail_at.is_some() {
        steps += 1;
        assert!(steps < BOUND, "the refused swap back was never met");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    // The person's change to the name, by a new file (a save by rename).
    w.fs.remove(&["Ext", "a.txt"]);
    if !removed {
        w.fs.write(&["Ext", "a.txt"], b"mine");
    }
    e.notify(crate::engine::Event::FolderChanged(
        crate::names::LocalPath::from_strs(&["Ext"]),
    ));
    settle(&mut w, &mut e);
    assert!(engine_files(&w).is_empty(), "{:?}", engine_files(&w));
    assert_nothing_lost(&w, &[b"old"]);
    (w, e)
}

#[test]
fn finding_1_a_swap_back_that_meets_a_removed_target_puts_the_old_file_back() {
    let (w, e) = swap_back_meets_a_changed_target(true);
    assert_eq!(
        w.fs.read_file(&["Ext", "a.txt"]).as_deref(),
        Some(&b"old"[..])
    );
    assert_eq!(
        listed(&e, "Ext/a.txt"),
        vec![ProblemKind::NoTrash],
        "{:#?}",
        e.observe().expect("ok")
    );
}

#[test]
fn finding_1_a_swap_back_that_meets_a_saved_over_target_keeps_both() {
    let (w, e) = swap_back_meets_a_changed_target(false);
    assert_nothing_lost(&w, &[b"old", b"mine"]);
    assert!(
        !listed(&e, "Ext/a.txt").contains(&ProblemKind::NoTrash),
        "the person's new file is not the one the trash refused"
    );
}

/// Review 2026-11-29 finding 7: an operation in R52's trash step whose look
/// at its temporary name fails (here the disk refuses it once) stays in the
/// journal, and is tried again, while the examined file is still there; it
/// never leaves the file under the engine's name for the next start.
#[test]
fn finding_7_a_failed_look_in_the_trash_step_keeps_the_operation() {
    for replace in [false, true] {
        let (mut w, mut e) = outside(5231, &[(&["a.txt"], b"old")]);
        // The first trash is refused once in passing: the operation waits
        // in `Trashing` for its retry.
        w.fs.fail_call = Some(("move_to_system_trash", FsError::Io("busy".into())));
        if replace {
            w.remote.client_write(&["Ext", "a.txt"], b"new");
        } else {
            w.remote.client_delete(&["Ext", "a.txt"]);
        }
        let mut steps = 0;
        while w.fs.fail_call.is_some() {
            steps += 1;
            assert!(steps < BOUND, "the trash was never tried");
            if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        // Its next look at the temporary name is refused.
        w.fs.fail_call = Some(("stat", FsError::PermissionDenied));
        settle(&mut w, &mut e);
        assert!(w.fs.fail_call.is_none(), "the refused look was met");
        assert!(
            engine_files(&w).is_empty(),
            "replace {replace}: {:?}",
            engine_files(&w)
        );
        assert_eq!(
            trashed(&w),
            vec![("Ext/a.txt".to_string(), b"old".to_vec())],
            "replace {replace}"
        );
        assert_converged(&w, &e);
    }
}

/// Review 2026-11-29 finding 4: after a first burst of deletes on the web
/// (under the thresholds, so no question), an item that waits for ever (a
/// file in a folder whose name Hearth refuses) keeps the engine from ever
/// settling. A second burst larger than one pass must still be asked
/// about before its first removal, as the first burst of a period is.
#[test]
fn finding_4_a_later_mass_change_pauses_before_its_first_removal_while_an_item_waits() {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = 10;
    let (mut w, mut e) = many(5240, 400, cfg);
    w.fs.write(&[".part", "w.txt"], b"waits");
    e.notify(crate::engine::Event::WatcherOverflow);
    for i in 0..20 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    settle(&mut w, &mut e);
    let kept = w.fs.user_files().len();
    assert_eq!(
        kept, 381,
        "the first burst went: 380 files and the waiting one"
    );
    for i in 20..170 {
        w.remote.client_delete(&[format!("f{i}.txt").as_str()]);
    }
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(
        matches!(
            r,
            Settled::Paused(crate::engine::PauseReason::MassChange(_))
        ),
        "R1: no pause: {r:?}"
    );
    assert_eq!(
        w.fs.user_files().len(),
        kept,
        "R1: nothing of the second burst removed before the question"
    );
}
