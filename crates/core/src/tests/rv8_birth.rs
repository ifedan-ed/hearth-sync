//! An item whose birth time moves EARLIER under its number is the same
//! item (`same_birth`): APFS sets a birth time back to the modification
//! time when that is set to before it (`touch -t`, `rsync -t`, archive
//! tools). Only a later birth time under the same number means "made
//! again" (the scenes of seeds 20943 and 20837, unchanged, in
//! `tests/mount_folder_remade.rs`).

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// The birth time the engine's picture of the item at a path carries.
fn pictured_birth(e: &Engine<MemStore>, path: &str) -> Option<i64> {
    let obs = e.observe().expect("observable");
    let n = obs
        .nodes
        .iter()
        .find(|n| n.local_path.as_ref().is_some_and(|p| p.display() == path))
        .expect("a node at the path");
    e.store()
        .node(n.node)
        .expect("readable")
        .and_then(|r| r.local)
        .and_then(|l| l.birth_ns)
}

/// A device with the share `Team` (two files of other people's) synced.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["Team", "plan.txt"], b"plan");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// A share's folder touched to a time before its birth: the share goes
/// on syncing with nothing listed, the picture carries the earlier
/// birth time, and a second move back is taken the same way. Read as
/// another folder, the share stopped, listed `mount_root_missing`.
#[test]
fn a_shares_folder_whose_birth_time_moves_back_is_still_the_shares() {
    let (mut w, mut e) = share(49_100);
    let born = pictured_birth(&e, "Team").expect("a birth time");
    for (round, back) in [(1, 5_000_000_000i64), (2, 60_000_000_000)] {
        w.fs.touch_before_birth(&["Team"], back);
        look(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "round {round}: {:?}", listed(&e));
        let now = pictured_birth(&e, "Team").expect("a birth time");
        assert!(
            now < born,
            "round {round}: the picture carries the earlier time"
        );
        let name = format!("mine {round}.txt");
        w.fs.write(&["Team", name.as_str()], b"mine");
        look(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["Team", name.as_str()]).as_deref(),
            Some(&b"mine"[..]),
            "round {round}: the share goes on syncing"
        );
        assert!(listed(&e).is_empty(), "round {round}: {:?}", listed(&e));
        assert_converged(&w, &e);
    }
}

/// The same just before the engine's own move of the folder (Hearth
/// moved the share): the look before the rename takes the folder for
/// the share's, and the move is followed.
#[test]
fn a_shares_folder_whose_birth_time_moved_back_is_moved_with_the_share() {
    let (mut w, mut e) = share(49_101);
    w.remote.mount_mut("team:1").path = "Crew".into();
    w.fs.touch_before_birth(&["Team"], 5_000_000_000);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    look(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_eq!(
        w.fs.read_file(&["Crew", "plan.txt"]).as_deref(),
        Some(&b"plan"[..])
    );
    assert!(!w.fs.exists(&["Team"]));
    assert_converged(&w, &e);
}

/// A file touched to a time before its birth and renamed between two
/// looks is the same file, renamed: Hearth's entry is moved, not
/// deleted and made anew. The same for a folder with what it holds.
#[test]
fn an_item_whose_birth_time_moves_back_as_it_is_renamed_is_a_rename() {
    let (mut w, mut e) = synced(
        49_102,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["d", "in.txt"], b"in")],
    );
    let file = w.remote.id_at(&["a.txt"]).expect("on Hearth");
    let folder = w.remote.id_at(&["d"]).expect("on Hearth");
    let inner = w.remote.id_at(&["d", "in.txt"]).expect("on Hearth");
    w.fs.touch_before_birth(&["a.txt"], 5_000_000_000);
    w.fs.rename(&["a.txt"], &["b.txt"]);
    w.fs.touch_before_birth(&["d"], 5_000_000_000);
    w.fs.rename(&["d"], &["e"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    look(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_eq!(
        w.remote.id_at(&["b.txt"]),
        Some(file),
        "the file's entry moved"
    );
    assert_eq!(
        w.remote.id_at(&["e"]),
        Some(folder),
        "the folder's entry moved"
    );
    assert_eq!(w.remote.id_at(&["e", "in.txt"]), Some(inner));
    assert_converged(&w, &e);
}

/// The look of a move finished after a stop: Hearth's case-only rename
/// goes through a temporary name; the second rename is refused once,
/// and before the next try the file under the temporary name is touched
/// to a time before its birth. It is still the file: the rename is
/// finished and its content synced.
#[test]
fn a_file_whose_birth_time_moves_back_inside_a_two_step_rename_is_still_the_file() {
    for restart in [false, true] {
        let second = {
            let (mut w, mut e) = synced(49_103, VolumeRules::MACOS, &[(&["readme"], b"r")]);
            w.remote.client_move(&["readme"], &["README"]);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            (0..w.fs.calls.len())
                .rfind(|i| w.fs.calls[*i] == "rename_noreplace")
                .expect("a rename was made")
        };
        let (mut w, mut e) = synced(49_103, VolumeRules::MACOS, &[(&["readme"], b"r")]);
        let entry = w.remote.id_at(&["readme"]).expect("on Hearth");
        w.remote.client_move(&["readme"], &["README"]);
        e.notify(Event::RemoteHint);
        w.fs.fail_at = Some((second, crate::fs::FsError::Io("refused once".into())));
        for _ in 0..BOUND {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(w.fs.fail_at.is_none(), "the fault was met");
        let held: Vec<String> =
            w.fs.files()
                .into_iter()
                .filter_map(|f| crate::view::path_strs(&f.path).map(|p| p.join("/")))
                .filter(|p| p.ends_with(crate::names::TEMP_SUFFIX))
                .collect();
        assert_eq!(held.len(), 1, "the file is under the temporary name");
        w.fs.touch_before_birth(&[held[0].as_str()], 5_000_000_000);
        let mut e = if restart {
            Engine::new(e.into_store(), World::config(VolumeRules::MACOS)).expect("valid settings")
        } else {
            e
        };
        // The step's own next try, before any read of the folder.
        for _ in 0..BOUND {
            if w.fs.exists(&["README"]) {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert!(
            w.fs.exists(&["README"]),
            "restart {restart}: the rename was finished"
        );
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "restart {restart}: {:?}", listed(&e));
        assert_eq!(w.remote.id_at(&["README"]), Some(entry.clone()));
        assert_converged(&w, &e);
    }
}
