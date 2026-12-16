//! Contract (p) (Hearth 4a7f1208): under an organisation's "required"
//! encryption policy Hearth refuses a plain folder made directly in the
//! person's home root with 403 `e2ee_required`. The engine keeps the local
//! folder, lists it with Hearth's reason (I10), sends nothing again until
//! something changes, and holds nothing else back.
//!
//! The test kit's Hearth refuses so while `FakeRemote::e2ee_required` is
//! set.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

/// How many requests of a name Hearth received.
fn sent(w: &World, name: &str) -> usize {
    w.remote.log.iter().filter(|l| *l == name).count()
}

/// A plain top folder refused for the policy is listed with Hearth's
/// reason and not sent again; a folder inside another folder, a top file
/// and a file in a synced folder go up; the local folder is kept as it is.
/// Once the policy is lifted and the feed says so, the folder is made.
#[test]
fn p_a_top_folder_refused_e2ee_required_is_listed_and_blocks_nothing() {
    let (mut w, mut e) = synced(1601, VolumeRules::LINUX, &[(&["a", "old.txt"], b"old")]);
    w.remote.e2ee_required = true;
    w.fs.mkdir_all(&["Plain"]);
    w.fs.write(&["Plain", "secret.txt"], b"secret");
    w.fs.mkdir_all(&["Plain", "deep"]);
    w.fs.write(&["Plain", "deep", "inner.txt"], b"deep inside");
    w.fs.mkdir_all(&["a", "sub"]);
    w.fs.write(&["a", "sub", "inner.txt"], b"inner");
    w.fs.write(&["top.txt"], b"top");
    w.fs.write(&["a", "new.txt"], b"new");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let problems = e.observe().expect("observable").problems;
    let listed: Vec<_> = problems.iter().map(|p| (p.kind, p.path.clone())).collect();
    // Listed once, as the folder: what it holds is held by that listing
    // (the lead's ruling, as R6 and 3.14), never listed item by item.
    assert_eq!(
        listed,
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())],
        "{problems:#?}"
    );
    // Hearth's own words, as the person reads them (not a code).
    assert_eq!(
        problems[0].reason,
        "Your organisation requires new folders here to be end-to-end encrypted"
    );
    for (path, body) in [
        (&["top.txt"][..], &b"top"[..]),
        (&["a", "new.txt"][..], &b"new"[..]),
        (&["a", "sub", "inner.txt"][..], &b"inner"[..]),
    ] {
        assert_eq!(w.remote.read_path(path).as_deref(), Some(body), "{path:?}");
    }
    assert!(w.remote.id_at(&["Plain"]).is_none());
    assert_eq!(
        w.fs.read_file(&["Plain", "secret.txt"]).as_deref(),
        Some(&b"secret"[..]),
        "the local folder is kept"
    );
    let made = sent(&w, "make_folder");
    // Nothing is sent again while nothing changes.
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, "make_folder"), made, "{:?}", w.remote.log);
    // The policy lifted, and the home mount's feed says so (contract (q)):
    // the folder is sent once more and made, with what it holds.
    w.remote.set_e2ee_policy("off", true);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// The writes a run sent, by name: what R-E2EE-MOVE's scenes count.
fn writes_since(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|r| {
            matches!(
                r.as_str(),
                "move"
                    | "delete_file"
                    | "delete_folder"
                    | "create_file"
                    | "upload_start"
                    | "read"
                    | "make_folder"
                    | "replace_content"
                    | "copy"
            )
        })
        .cloned()
        .collect()
}

/// A world where `a/f.txt` is synced and the person, under the policy,
/// has made the top folder `Plain` (refused, listed) and moved the file
/// into it. Returns the file's entry and the request count at the move.
fn moved_into_a_refused_folder(
    seed: u64,
) -> (World, Engine<MemStore>, crate::ids::RemoteId, usize) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    let id = w.remote.id_at(&["a", "f.txt"]).expect("synced");
    w.remote.e2ee_required = true;
    w.fs.mkdir_all(&["Plain"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(&["a", "f.txt"], &["Plain", "f.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "a",
    ])));
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "Plain",
    ])));
    settle(&mut w, &mut e);
    (w, e, id, from)
}

/// R-E2EE-MOVE (the lead's ruling; simulator seed 173,
/// `re2ee-a-synced-file-moved-into-a-refused-top-folder`): a synced file
/// the person moves into a top folder Hearth refused `e2ee_required`
/// waits with the folder. It is not a delete: Hearth's old place is left
/// as it is (not deleted, not downloaded back, not listed by itself), the
/// folder's one listing covers it; once the policy is lifted the folder is
/// made and the file goes there by an ordinary move that keeps its entry.
#[test]
fn re2ee_a_synced_file_moved_into_a_refused_top_folder_waits_with_it() {
    let (mut w, mut e, id, from) = moved_into_a_refused_folder(1611);
    assert_empty(&writes_since(&w, from));
    assert_eq!(w.remote.id_at(&["a", "f.txt"]).as_ref(), Some(&id));
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Plain", "f.txt"]).as_deref(),
        Some(&b"f"[..])
    );
    assert!(!w.fs.exists(&["a", "f.txt"]), "not downloaded back");
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| (p.kind, p.path.clone()))
        .collect();
    assert_eq!(
        listed,
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
    // The policy lifted: the folder is made and the file moved into it,
    // the same entry, no upload.
    let from = w.remote.log.len();
    w.remote.set_e2ee_policy("off", true);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(writes_since(&w, from), vec!["make_folder", "move"]);
    assert_eq!(w.remote.id_at(&["Plain", "f.txt"]).as_ref(), Some(&id));
    assert!(w.remote.id_at(&["a", "f.txt"]).is_none());
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// R-E2EE-MOVE: the person's delete of the waiting folder is their delete
/// of what it holds, by the ordinary rows: the synced file is deleted on
/// Hearth, and the folder's listing goes with the folder.
#[test]
fn re2ee_the_waiting_folder_deleted_deletes_the_moved_file() {
    let (mut w, mut e, _, _) = moved_into_a_refused_folder(1612);
    let from = w.remote.log.len();
    w.fs.remove(&["Plain"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(writes_since(&w, from), vec!["delete_file"]);
    assert!(w.remote.id_at(&["a", "f.txt"]).is_none());
    assert_empty(&e.observe().expect("observable").problems);
    assert_converged(&w, &e);
}

/// R-E2EE-MOVE: the file moved back out of the waiting folder to where it
/// was: nothing is sent, and only the folder stays listed.
#[test]
fn re2ee_moved_back_out_sends_nothing() {
    let (mut w, mut e, id, _) = moved_into_a_refused_folder(1613);
    let from = w.remote.log.len();
    w.fs.rename(&["Plain", "f.txt"], &["a", "f.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "a",
    ])));
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "Plain",
    ])));
    settle(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(w.remote.id_at(&["a", "f.txt"]).as_ref(), Some(&id));
    let listed: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .iter()
        .map(|p| (p.kind, p.path.clone()))
        .collect();
    assert_eq!(
        listed,
        vec![(ProblemKind::E2eeRequired, "Plain".to_owned())]
    );
}

/// R-E2EE-MOVE (review 2026-11-30 delta, G10, the reviewer's scene): the
/// person edits the moved file while it waits inside the refused folder.
/// Nothing is sent, and Hearth's old place keeps the old content: an
/// edit of an item waiting for E2EE never goes up unencrypted to the
/// place it left. Once the policy is lifted, the file moves and its edit
/// goes up into the new folder.
#[test]
fn re2ee_an_edit_while_waiting_leaves_the_old_place() {
    let (mut w, mut e, id, _) = moved_into_a_refused_folder(1614);
    let from = w.remote.log.len();
    w.clock.advance(5_000_000_000);
    w.fs.write(&["Plain", "f.txt"], b"edited inside the refused folder");
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "Plain",
    ])));
    settle(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f"[..]),
        "the old place is untouched"
    );
    w.remote.set_e2ee_policy("off", true);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["Plain", "f.txt"]).as_ref(), Some(&id));
    assert_eq!(
        w.remote.read_path(&["Plain", "f.txt"]).as_deref(),
        Some(&b"edited inside the refused folder"[..])
    );
    assert!(w.remote.id_at(&["a", "f.txt"]).is_none());
    assert_converged(&w, &e);
}

/// Listed once, also when a name below would be refused (the
/// simulator's seed 21411): a file in the refused folder renamed to a
/// name longer than Hearth takes. Nothing below the folder is sent, so
/// nothing below it is judged or listed on its own; the name is listed
/// when the folder is on Hearth and the file would go up. Before, the
/// planner refused the name before it asked whether the folder was
/// there, and the device listed both. With and without a restart.
#[test]
fn p_a_name_hearth_would_refuse_below_a_refused_top_folder_is_not_listed_on_its_own() {
    for restart in [false, true] {
        let (mut w, mut e) = setup(1611, VolumeRules::LINUX);
        w.remote.e2ee_required = true;
        w.fs.mkdir_all(&["d6"]);
        w.fs.write(&["d6", "f7.txt"], b"c4");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        let long = "a".repeat(251);
        w.fs.rename(&["d6", "f7.txt"], &["d6", long.as_str()]);
        if restart {
            e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX))
                .expect("valid settings");
        }
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        let listed = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
            let problems = e.observe().expect("observable").problems;
            problems.into_iter().map(|p| (p.kind, p.path)).collect()
        };
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::E2eeRequired, "d6".to_owned())],
            "restart {restart}"
        );
        assert!(w.remote.files().is_empty(), "nothing below it was sent");
        // The policy lifted: the folder is made, and the name is refused
        // now that the file would be sent.
        w.remote.set_e2ee_policy("off", true);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::NameRefused, format!("d6/{long}"))],
            "restart {restart}"
        );
        assert!(w.remote.id_at(&["d6"]).is_some());
        assert_eq!(
            w.fs.read_file(&["d6", long.as_str()]).as_deref(),
            Some(&b"c4"[..])
        );
    }
}

/// The same below a folder listed for another reason: a folder whose
/// own name Hearth refuses, holding a file with such a name. One
/// listing, the folder's; the file is not judged while its folder is
/// not on Hearth.
#[test]
fn p_a_name_hearth_would_refuse_below_a_folder_listed_for_its_name_is_not_listed_on_its_own() {
    let (mut w, mut e) = setup(1612, VolumeRules::LINUX);
    let long = "a".repeat(251);
    w.fs.mkdir_all(&[long.as_str()]);
    w.fs.write(&[long.as_str(), long.as_str()], b"c4");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let problems = e.observe().expect("observable").problems;
    let listed: Vec<_> = problems.into_iter().map(|p| (p.kind, p.path)).collect();
    assert_eq!(listed, vec![(ProblemKind::NameRefused, long.clone())]);
    assert!(w.remote.files().is_empty());
}

/// E91 (the simulator's seeds 90363 and 92155). With the policy on, the
/// person makes the folder `d8` with a file, and the folder `d10`, at
/// the top of home; Hearth refuses both, and each is listed. Then they
/// move `d8` into `d10`, as `d10/d11`. The policy refuses folders at the
/// top of home: `d10` is still one, and is listed once, as the folder;
/// `d10/d11` waits inside it and is not listed on its own. Before, the
/// moved folder kept the listing it had at the top for good. The same
/// when the move is made before the device first rests, and with a
/// start after the move. When the policy lifts, everything goes up.
#[test]
fn e91_a_refused_top_folder_moved_into_another_is_no_longer_listed_on_its_own() {
    let listed = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
        let problems = e.observe().expect("observable").problems;
        problems.into_iter().map(|p| (p.kind, p.path)).collect()
    };
    for (rest_first, restart) in [(true, false), (true, true), (false, false), (false, true)] {
        let what = format!("rested before the move {rest_first}, restart {restart}");
        let (mut w, mut e) = setup(90_363, VolumeRules::LINUX);
        w.remote.e2ee_required = true;
        w.fs.mkdir_all(&["d8"]);
        w.fs.write(&["d8", "f9.txt"], b"c7");
        w.fs.mkdir_all(&["d10"]);
        e.notify(Event::WatcherOverflow);
        if rest_first {
            settle(&mut w, &mut e);
            assert_eq!(
                listed(&e),
                vec![
                    (ProblemKind::E2eeRequired, "d10".to_owned()),
                    (ProblemKind::E2eeRequired, "d8".to_owned()),
                ],
                "{what}"
            );
        }
        w.fs.rename(&["d8"], &["d10", "d11"]);
        if restart {
            e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX))
                .expect("valid settings");
        }
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::E2eeRequired, "d10".to_owned())],
            "{what}"
        );
        assert!(w.remote.files().is_empty(), "{what}: nothing was sent");
        assert_eq!(
            w.fs.read_file(&["d10", "d11", "f9.txt"]).as_deref(),
            Some(&b"c7"[..]),
            "{what}: the person's file is where they put it"
        );
        w.remote.set_e2ee_policy("off", true);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
    }
}

/// E94 (the simulator's seed 90133). With the policy on, the person's
/// folder `p4` at the top of home, holding a file, is refused and listed
/// `e2ee_required`. Then a shared folder arrives on Hearth at the place
/// `p4`. What keeps the person's folder from syncing now is that it
/// stands at a mount's place: it is listed `mount_place_taken`, once, and
/// nothing of it is sent or touched. Before, it stayed listed for the
/// policy, a reason no longer true of it.
#[test]
fn e94_a_refused_top_folder_at_a_place_a_mount_takes_is_listed_for_the_mount() {
    let (mut w, mut e) = synced(1694, VolumeRules::LINUX, &[(&["keep.txt"], b"k")]);
    w.remote.e2ee_required = true;
    w.fs.mkdir_all(&["p4"]);
    w.fs.write(&["p4", "f17.txt"], b"the person's");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let listed = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
        e.observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect()
    };
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "p4".to_owned())]
    );
    w.remote.add_mount("team:1", "share", "team:1", "p4", "ada");
    let from = w.remote.log.len();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "p4".to_owned())],
        "{:?}",
        &w.remote.log[from..]
    );
    assert!(
        writes_since(&w, from).is_empty(),
        "{:?}",
        writes_since(&w, from)
    );
    assert_eq!(
        w.fs.read_file(&["p4", "f17.txt"]).as_deref(),
        Some(&b"the person's"[..])
    );
}

/// E97 (the simulator's seed 90935). With the policy on, the person makes
/// a folder at the top of home and in it two files whose names are one
/// name for sync on this volume (a final sigma and a sigma). The folder
/// is refused and listed, once; the second spelling in it is not listed
/// beside it, whether it was read before the folder was refused or
/// after. When the policy lifts, the folder goes up with the first
/// spelling, and the second is then listed for its name.
#[test]
fn e97_a_second_spelling_below_a_refused_top_folder_is_not_listed_on_its_own() {
    let listed = |e: &Engine<MemStore>| -> Vec<(ProblemKind, String)> {
        e.observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect()
    };
    let first = "\u{3a3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c2}";
    let second = "\u{3c3}\u{3bf}\u{3c6}\u{3af}\u{3b1}\u{3c3}";
    let (mut w, mut e) = synced(1697, VolumeRules::WINDOWS, &[(&["keep.txt"], b"k")]);
    w.remote.e2ee_required = true;
    w.fs.mkdir_all(&["d5"]);
    w.fs.write(&["d5", first], b"c68");
    w.fs.write(&["d5", second], b"c69");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "d5".to_owned())]
    );
    // A later read of the folder lists nothing more.
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::E2eeRequired, "d5".to_owned())]
    );
    // The policy lifts: the folder is made, and the clash is said.
    w.remote.set_e2ee_policy("off", true);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let now = listed(&e);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0].0, ProblemKind::NameClash, "{now:?}");
    assert!(w.remote.id_at(&["d5"]).is_some(), "the folder went up");
    assert_eq!(w.remote.files().len(), 2, "{:?}", w.remote.files());
    assert_eq!(w.fs.read_file(&["d5", first]).as_deref(), Some(&b"c68"[..]));
    assert_eq!(
        w.fs.read_file(&["d5", second]).as_deref(),
        Some(&b"c69"[..])
    );
}
