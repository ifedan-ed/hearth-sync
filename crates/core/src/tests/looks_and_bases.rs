//! The two rules of docs/decisions.md, 2026-12-06, "a look the types
//! require; two ways to make a base; a stat before a delete on Hearth".

use super::*;
use crate::engine::Event;
use crate::store::Store;

/// The sources of the engine and the planner make a base only through
/// `SyncedRow::of_disk` and `SyncedRow::of_hearth`: no literal of the row
/// (which could carry a hash nobody read) stands in them. The disk's two
/// moving calls are held to `engine/exec/looks.rs` by clippy.toml; this
/// is the same hold for the base, which no lint can say.
#[test]
fn the_engine_and_the_planner_build_no_base_by_hand() {
    let sources = [
        ("engine/exec.rs", include_str!("../engine/exec.rs")),
        (
            "engine/exec/swap.rs",
            include_str!("../engine/exec/swap.rs"),
        ),
        (
            "engine/exec/looks.rs",
            include_str!("../engine/exec/looks.rs"),
        ),
        ("engine/mod.rs", include_str!("../engine/mod.rs")),
        ("engine/memory.rs", include_str!("../engine/memory.rs")),
        (
            "engine/plan_pass.rs",
            include_str!("../engine/plan_pass.rs"),
        ),
        (
            "engine/remote_sync.rs",
            include_str!("../engine/remote_sync.rs"),
        ),
        ("engine/scan.rs", include_str!("../engine/scan.rs")),
        ("engine/startup.rs", include_str!("../engine/startup.rs")),
        ("engine/durable.rs", include_str!("../engine/durable.rs")),
        ("engine/choose.rs", include_str!("../engine/choose.rs")),
        ("engine/overlay.rs", include_str!("../engine/overlay.rs")),
        ("plan/mod.rs", include_str!("../plan/mod.rs")),
        ("plan/table.rs", include_str!("../plan/table.rs")),
    ];
    let literal = ["SyncedRow", " {"].concat();
    for (name, text) in sources {
        let at: Vec<usize> = text
            .lines()
            .enumerate()
            .filter(|(_, l)| {
                l.contains(&literal)
                    && !l.contains("-> SyncedRow")
                    && !l.trim_start().starts_with("//")
            })
            .map(|(i, _)| i + 1)
            .collect();
        assert_empty(&at.iter().map(|l| format!("{name}:{l}")).collect::<Vec<_>>());
    }
}

/// A file the person removed and put back before the delete went to
/// Hearth, with no news of it reaching the engine: the stat just before
/// the request finds the name taken, nothing is removed on Hearth, and
/// the folder's read shows the file is there.
#[test]
fn a_file_put_back_just_before_its_delete_on_hearth_is_not_deleted_there() {
    let (mut w, mut e) = synced(
        7101,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.remove(&["d", "a.txt"]);
    e.notify(Event::WatcherOverflow);
    // Up to the delete's operation in the journal, not yet sent.
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::DeleteRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the delete was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    // The person puts the file back; the watcher says nothing.
    w.fs.write(&["d", "a.txt"], b"a");
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r.starts_with("delete")),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_converged(&w, &e);
}

/// The review of E89, finding 1: the look judges the name it asked for,
/// not another name of the same file. A synced `d/a.txt` renamed to the
/// ignored `d/a.tmp` (a delete for Hearth, R21 (a)) and linked back as
/// `d/a.txt` before the delete is sent stands at its name again: nothing
/// is deleted on Hearth. Listing the folder and taking the first name with
/// the file's id met `a.tmp`, judged it ignored, and let the delete go.
#[test]
fn e89r_a_file_linked_back_at_its_name_beside_an_ignored_name_is_not_deleted_on_hearth() {
    let (mut w, mut e) = synced(
        7103,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.rename(&["d", "a.txt"], &["d", "a.tmp"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::DeleteRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the delete was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.fs.hard_link(&["d", "a.tmp"], &["d", "a.txt"]);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r.starts_with("delete")),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
}

/// The same on a volume that folds case (APFS), where the look lists the
/// folder: the entry judged is the one whose key is the asked name's, not
/// the first holding the file's id (`a.tmp` comes before `a.txt` in the
/// listing, so the search by id met the ignored name).
#[test]
fn e89r_on_a_folding_volume_the_name_at_the_key_is_judged_not_another_link() {
    let (mut w, mut e) = synced(
        7104,
        VolumeRules::MACOS,
        &[(&["d", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.rename(&["d", "a.txt"], &["d", "a.tmp"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::DeleteRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the delete was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.fs.hard_link(&["d", "a.tmp"], &["d", "a.txt"]);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r.starts_with("delete")),
        "{:?}",
        &w.remote.log[from..]
    );
}

/// The same for a folder deleted in one request.
#[test]
fn a_folder_put_back_just_before_its_delete_on_hearth_is_not_deleted_there() {
    let (mut w, mut e) = synced(
        7102,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["keep.txt"], b"k")],
    );
    w.fs.remove(&["d", "a.txt"]);
    w.fs.remove(&["d"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::DeleteRemoteFolder)
    {
        steps += 1;
        assert!(steps < BOUND, "the folder's delete was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.fs.write(&["d", "a.txt"], b"a");
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        !w.remote.log[from..].iter().any(|r| r.starts_with("delete")),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert_converged(&w, &e);
}

/// A removal the person means goes to Hearth as before: the stat finds
/// the name free.
#[test]
fn a_file_removed_on_the_device_is_still_deleted_on_hearth() {
    let (mut w, mut e) = synced(
        7103,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.fs.remove(&["d", "a.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.read_path(&["d", "a.txt"]).is_none());
    assert_converged(&w, &e);
}

/// What stands at the name a removed file left but is nothing a read
/// would picture there (here a folder, where the item was a file, under a
/// name the rules ignore) does not hold the delete back: it goes to
/// Hearth, and the engine comes to rest (the review of this branch,
/// blocking: the look turned the delete back at every step, for ever).
#[test]
fn something_no_read_pictures_at_the_name_does_not_hold_the_delete() {
    let mut w = World::new(7104, VolumeRules::LINUX);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.ignore = vec!["build/".into()];
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    w.remote
        .client_write(&["d", "build"], b"a file named build");
    w.remote.client_write(&["d", "keep.txt"], b"k");
    settle(&mut w, &mut e);
    w.fs.remove(&["d", "build"]);
    w.fs.write(&["d", "build", "out.o"], b"ignored");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.read_path(&["d", "build"]).is_none());
    assert_eq!(
        w.remote.read_path(&["d", "keep.txt"]).as_deref(),
        Some(&b"k"[..])
    );
}

/// The simulator's seed 23466, the folder's half: a new folder the person
/// moves after its making on Hearth was planned, with no news of the move
/// reaching the engine before the step. The look before the request
/// finds it gone from its place: nothing is made where the device no
/// longer has it (seen moved into a folder held out of sync, that folder
/// stayed on Hearth for good); it is made once, where it is.
#[test]
fn a_new_folder_moved_before_its_making_is_made_where_it_is() {
    let (mut w, mut e) = synced(7105, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.fs.mkdir_all(&["n3"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::MkdirRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the making was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    // The person moves it; the watcher says nothing until the step has
    // run, and then that it lost events (a scan of everything).
    w.fs.rename(&["n3"], &["d", "n3"]);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert_eq!(
        asked.iter().filter(|r| r.as_str() == "make_folder").count(),
        1,
        "{asked:?}"
    );
    assert!(!asked.iter().any(|r| r.starts_with("move")), "{asked:?}");
    assert!(w.remote.id_at(&["d", "n3"]).is_some());
    assert!(w.remote.id_at(&["n3"]).is_none());
    assert_converged(&w, &e);
}

/// The kill stage of the end-to-end runs (2026-12-08, the stages run on
/// the bench machine): a new folder made on Hearth, a file's creation in it sent
/// and its answer lost to a kill, and the person meanwhile moves the
/// folder into folders just made. The next life must carry the folder's
/// move to Hearth: the folder is the same item at its new place, never
/// left on Hearth at the place it left (it was, and came back to the
/// devices as an empty folder nobody had).
#[test]
fn a_new_folder_moved_into_new_folders_across_a_kill_is_moved_on_hearth() {
    let (mut w, mut e) = synced(7106, VolumeRules::LINUX, &[(&["k", "a.txt"], b"a")]);
    w.fs.mkdir_all(&["k", "f"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "k",
    ])));
    let mut steps = 0;
    while w.remote.id_at(&["k", "f"]).is_none() {
        steps += 1;
        assert!(steps < BOUND, "the folder was never made");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    w.fs.write(&["k", "f", "in.dat"], b"inside");
    w.remote
        .faults
        .push_back(crate::testkit::Fault::LoseAnswerTo("create_file".into()));
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "k", "f",
    ])));
    let mut steps = 0;
    while !w.remote.log.iter().any(|r| r == "create_file") {
        steps += 1;
        assert!(steps < BOUND, "the file's creation was never sent");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    // The person moves the folder into folders just made; then the
    // process is killed (the store keeps every batch).
    w.fs.mkdir_all(&["k", "n1", "n2"]);
    w.fs.rename(&["k", "f"], &["k", "n1", "n2", "g"]);
    let store = e.into_store();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(
        w.remote.id_at(&["k", "f"]).is_none(),
        "left at the place it left"
    );
    assert!(!w.fs.exists(&["k", "f"]), "came back to the device");
    assert_eq!(
        w.remote
            .read_path(&["k", "n1", "n2", "g", "in.dat"])
            .as_deref(),
        Some(&b"inside"[..])
    );
    assert_converged(&w, &e);
}

/// The kill stage of the end-to-end runs (2026-12-08, twice): a folder's
/// rename journalled, the person then removes the folder with everything
/// in it, and the process is killed before the move is sent. The next
/// life looks before it sends the move: the folder is gone, so nothing
/// is moved on Hearth and the folder's removal goes there. Moved first,
/// the folder was a change made on Hearth after the removal, and came
/// back to every device empty.
#[test]
fn a_folder_removed_after_its_rename_was_journalled_is_not_moved_on_hearth() {
    let (mut w, mut e) = synced(
        7107,
        VolumeRules::LINUX,
        &[(&["k", "f", "a.txt"], b"a"), (&["k", "keep.txt"], b"k")],
    );
    w.fs.rename(&["k", "f"], &["k", "g"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "k",
    ])));
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::MoveRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the move was never planned");
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    // Removed with everything in it, no news of it; then a kill.
    w.fs.remove(&["k", "g"]);
    let store = e.into_store();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    let asked = &w.remote.log[from..];
    assert!(!asked.iter().any(|r| r == "move"), "{asked:?}");
    assert!(w.remote.id_at(&["k", "f"]).is_none(), "{asked:?}");
    assert!(w.remote.id_at(&["k", "g"]).is_none(), "{asked:?}");
    assert!(!w.fs.exists(&["k", "g"]) && !w.fs.exists(&["k", "f"]));
    assert_converged(&w, &e);
}
