//! The simulator's faults E62 to E69 (sim-fix runs 11), each fixed at its
//! root, with its regressions here; and the lead's rulings of 2026-12-02 on
//! a mount's folder the person moves, renames or deletes on the device, and
//! on a top folder under the encryption policy at a path Hearth refuses.
//!
//! E62 (the simulator's quick seeds 129, 31 and 159, I3): a folder of the
//! person's own at a mount's place, which the device never knew as that
//! mount's folder, is listed `mount_place_taken`, and nothing in it goes up
//! into the share; also when a creation of it was journalled before the
//! mount was known, and Hearth refuses it with 409 `exists` naming the
//! mount's root (that root is the mount's, not a home entry: `mount_of_answer`).
//!
//! E68 (quick seed 20445, I6 and I1): nothing is made on the disk while the
//! root is not the one set up, so nothing made in a replaced root is
//! recorded as synced and later read as the person's delete.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// What the engine lists, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

// ----- E62: a folder of the person's own at a mount's place -----

/// The device is offline and never sees the team folder `Team`; its person
/// makes a folder `Team` with a file in it. Online, Hearth has the mount at
/// that place. By the ruling on E49 (and Q1) a folder of the person's own
/// holding something, at the place of a mount the device never knew there,
/// is listed `mount_place_taken` and left untouched: nothing in it goes up
/// into the mount. `first` starts from no database at all; otherwise the
/// device synced home once before going offline, and its plan of the
/// folder's creation is journalled before the mount appears.
fn e62_scene(seed: u64, first: bool) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    if !first {
        w.remote.client_write(&["h.txt"], b"home");
        settle(&mut w, &mut e);
    }
    w.remote
        .faults
        .extend(std::iter::repeat_n(crate::testkit::Fault::LostBefore, 400));
    w.remote
        .add_mount("team:1", "team", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.fs.write(&["Team", "f10.txt"], b"c8");
    e.notify(Event::FolderChanged(LocalPath::root()));
    for _ in 0..200 {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    w.remote.faults.clear();
    let before = w.remote.log.len();
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert!(
        matches!(r, Settled::Idle { .. }),
        "{r:?} {:?} {:?}",
        &w.remote.log[w.remote.log.len() - 12..],
        e.observe().expect("ok").problems
    );
    assert!(
        w.remote.read_path(&["Team", "f10.txt"]).is_none(),
        "nothing of the person's folder goes into the mount: {:?}",
        &w.remote.log[before..]
    );
    // Hearth's 409 to a creation planned before the mount was known names
    // the mount's root; it is that mount's, and the creation is not sent
    // again (it looped: make_folder, mounts, tree, changes, make_folder).
    let made = w.remote.log[before..]
        .iter()
        .filter(|r| r.as_str() == "make_folder")
        .count();
    assert!(made <= 1, "{:?}", &w.remote.log[before..]);
    assert_eq!(
        w.fs.read_file(&["Team", "f10.txt"]).as_deref(),
        Some(&b"c8"[..])
    );
    // The mount's own file is not brought into the person's folder either.
    assert!(!w.fs.exists(&["Team", "theirs.txt"]));
    let l = listed(&e);
    assert!(
        l.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{l:?}"
    );
}

#[test]
fn e62_a_folder_of_the_persons_own_at_a_mounts_place_is_not_sent_into_it() {
    e62_scene(6201, false);
}

#[test]
fn e62_the_same_on_a_first_sync_with_no_database() {
    e62_scene(6202, true);
}

// ----- E68: nothing made in a replaced root becomes a delete -----

/// E68 (the simulator's quick seed 20445, I6 and I1): the device's root is
/// replaced, unnoticed, by an empty folder without the marker; meanwhile
/// another device makes a folder and a file on Hearth. Nothing is made in
/// the replaced root: the folder made on disk checks the root first, as a
/// download does, and the engine pauses. When the real root is back, both
/// come down there, and nothing is deleted on Hearth.
#[test]
fn e68_a_folder_made_on_hearth_while_the_root_was_replaced_is_not_deleted() {
    let (mut w, mut e) = setup(6801, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"a");
    settle(&mut w, &mut e);
    let real = std::mem::replace(&mut w.fs, crate::testkit::FakeFs::new(VolumeRules::LINUX));
    w.remote.client_mkdir(&["f2.txt"]);
    w.remote.client_write(&["d", "n.txt"], b"n");
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert!(matches!(r, Settled::Paused(_)), "{r:?}");
    assert!(
        !w.fs.exists(&["f2.txt"]) && !w.fs.exists(&["d"]),
        "nothing is made in the replaced root"
    );
    w.fs = real;
    e.resume();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(
        w.remote.id_at(&["f2.txt"]).is_some(),
        "Hearth keeps the folder"
    );
    assert!(w.fs.exists(&["f2.txt"]));
    assert_eq!(w.fs.read_file(&["d", "n.txt"]).as_deref(), Some(&b"n"[..]));
}

// ----- E67: an edit and a rename here, a rename on the web -----

/// E67 (the simulator's quick seed 20475): offline, the person edits
/// `d1/f3.txt` and renames it `d1/f6.txt`; the web renames it `d1/f7.txt`.
/// The table's cell both / move is C, then upload: Hearth's place wins, the
/// file moves here to `d1/f7.txt`, and the edit goes up as the entry's next
/// version. Nothing is made new and nothing is deleted on Hearth.
#[test]
fn e67_an_edit_and_rename_here_against_a_rename_on_the_web_goes_up_at_hearths_place() {
    let (mut w, mut e) = setup(6701, VolumeRules::LINUX);
    w.remote.client_write(&["d1", "f3.txt"], b"c2");
    settle(&mut w, &mut e);
    let id = w.remote.id_at(&["d1", "f3.txt"]).expect("on Hearth");
    w.fs.write(&["d1", "f3.txt"], b"c8");
    w.fs.rename(&["d1", "f3.txt"], &["d1", "f6.txt"]);
    w.remote.client_move(&["d1", "f3.txt"], &["d1", "f7.txt"]);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.id_at(&["d1", "f7.txt"]),
        Some(id),
        "{:?}",
        &w.remote.log[before..]
    );
    assert_eq!(
        w.remote.read_path(&["d1", "f7.txt"]).as_deref(),
        Some(&b"c8"[..])
    );
    assert!(w.remote.read_path(&["d1", "f6.txt"]).is_none());
    assert_eq!(
        w.fs.read_file(&["d1", "f7.txt"]).as_deref(),
        Some(&b"c8"[..])
    );
}

/// The reuse half of the rule for files: the person deletes `a.txt` and
/// makes `b.txt`, which the volume gives `a.txt`'s inode number with a new
/// birth time. The new birth time decides: taken for `a.txt` moved, `a.txt`'s
/// entry (its versions and shares) would pass to a file the person never
/// shared. It is a delete and a new file.
#[test]
fn e67_a_file_on_a_reused_inode_with_a_new_birth_time_is_a_delete_and_a_creation() {
    let (mut w, mut e) = setup(6702, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"c1");
    settle(&mut w, &mut e);
    let a = w.remote.id_at(&["a.txt"]).expect("a");
    let inode = w.fs.file_id_at(&["a.txt"]).expect("on disk");
    w.fs.remove(&["a.txt"]);
    w.fs.write_reusing_id(&["b.txt"], inode, b"c2");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let b = w.remote.id_at(&["b.txt"]).expect("b made on Hearth");
    assert_ne!(b, a, "a new file, not a.txt's entry");
    assert!(w.remote.id_at(&["a.txt"]).is_none());
}

// ----- E69: R52 sends these to the computer's trash, no exception -----

/// A synced home mount with the given trash and versions flags, holding
/// `a.txt` and its copy `copy.txt` (the same content: a current file on
/// Hearth that holds what a removal of `a.txt` takes).
fn with_a_copy(seed: u64, trash: bool, versions: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.home_mut().trash = trash;
    w.remote.home_mut().versions = versions;
    w.remote.client_write(&["a.txt"], b"c4");
    w.remote.client_write(&["copy.txt"], b"c4");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The computer's trash, as (original path, bytes).
fn in_computers_trash(w: &World) -> Vec<(String, Vec<u8>)> {
    w.fs.trash
        .iter()
        .map(|t| (t.original.display(), t.bytes.clone()))
        .collect()
}

/// E69 (the simulator's quick seed 20634, R52): a removal Hearth reports
/// `deleted` (a rename on an outside storage's far side; here a removal
/// behind Hearth's back) goes to the computer's trash, though a current
/// file on Hearth holds the same content: only a `trashed` removal on a
/// mount without versions may count such a file (E61).
#[test]
fn e69_a_deleted_removal_goes_to_the_computers_trash_though_a_copy_holds_it() {
    let (mut w, mut e) = with_a_copy(6901, false, false);
    w.remote.backend_delete(&["a.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert_eq!(
        in_computers_trash(&w),
        vec![("a.txt".to_string(), b"c4".to_vec())]
    );
}

/// The same for a delete on a mount without a trash.
#[test]
fn e69_a_delete_on_a_mount_without_trash_goes_to_the_computers_trash_though_a_copy_holds_it() {
    let (mut w, mut e) = with_a_copy(6902, false, true);
    w.remote.client_delete(&["a.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert_eq!(
        in_computers_trash(&w),
        vec![("a.txt".to_string(), b"c4".to_vec())]
    );
}

/// The same for a replace on a mount without versions.
#[test]
fn e69_a_replace_on_a_mount_without_versions_goes_to_the_computers_trash_though_a_copy_holds_it() {
    let (mut w, mut e) = with_a_copy(6903, true, false);
    w.remote.client_write(&["a.txt"], b"c9");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"c9"[..]));
    assert_eq!(
        in_computers_trash(&w),
        vec![("a.txt".to_string(), b"c4".to_vec())]
    );
}

/// E61's own case keeps the exception: a `trashed` removal on a mount with a
/// trash and no versions, whose content a current file holds, is removed.
#[test]
fn e69_a_trashed_removal_whose_content_a_copy_holds_is_still_removed() {
    let (mut w, mut e) = with_a_copy(6904, true, false);
    w.remote.client_delete(&["a.txt"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["a.txt"]));
    assert_empty(&in_computers_trash(&w));
}

// ----- E64: a listing follows its item's place -----

/// E64 (the simulator's quick seed 20483, I10): on a FAT device (Windows rules) the web's
/// `d2/report.pdf` is listed `name_clash` beside `d2/Report.pdf`, and the
/// folder `d9/COM1` is listed `name_not_holdable`. The web moves
/// `report.pdf` to `d9/COM1/f14.txt`. Nothing shares its name there; it is
/// inside the listed folder, which covers it, and it is no longer listed a
/// name clash.
#[test]
fn e64_a_name_clash_listing_ends_when_the_web_moves_the_item_away() {
    let (mut w, mut e) = setup(6401, VolumeRules::WINDOWS);
    w.remote.client_write(&["d2", "Report.pdf"], b"c8");
    w.remote.client_write(&["d2", "report.pdf"], b"c9");
    w.remote.client_mkdir(&["d9", "COM1"]);
    settle(&mut w, &mut e);
    let l = listed(&e);
    assert!(l.iter().any(|(k, _)| *k == ProblemKind::NameClash), "{l:?}");
    w.remote
        .client_move(&["d2", "report.pdf"], &["d9", "COM1", "f14.txt"]);
    settle(&mut w, &mut e);
    let l = listed(&e);
    assert!(
        !l.iter().any(|(k, _)| *k == ProblemKind::NameClash),
        "{l:?}"
    );
    assert!(
        l.iter()
            .any(|(k, p)| *k == ProblemKind::NameNotHoldable && p == "d9/COM1"),
        "{l:?}"
    );
    assert!(w.fs.exists(&["d2", "Report.pdf"]) || w.fs.exists(&["d2", "report.pdf"]));
}

// ----- E70: a folder made where the person deleted a mount's folder -----

/// E70 (the simulator's quick seeds 20645 and 20633, I3): the device synced
/// a share's folder `Team`; the person deletes it, makes a new folder `Team`
/// and puts a file in it. By file identity the new folder is not the one the
/// device knew: it is the person's own, listed `mount_place_taken`, and
/// nothing in it goes up into the share; the share's folder is missing
/// (`MountRootMissing`), and its deletion is never sent.
fn e70_scene(seed: u64, perms: u32) {
    let (mut w, mut e) = setup(seed, VolumeRules::WINDOWS);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").perms = perms;
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "theirs.txt"]));
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "f9.txt"], b"c14");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        w.remote.read_path(&["Team", "f9.txt"]).is_none(),
        "{:?}",
        &w.remote.log[before..]
    );
    assert_eq!(
        w.remote.read_path(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..]),
        "the deletion is never sent"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "f9.txt"]).as_deref(),
        Some(&b"c14"[..])
    );
    let l = listed(&e);
    assert!(
        l.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{l:?}"
    );
    assert!(
        l.iter().any(|(k, _)| *k == ProblemKind::MountRootMissing),
        "{l:?}"
    );
}

#[test]
fn e70_a_folder_made_where_the_person_deleted_a_shares_folder_is_theirs() {
    e70_scene(7001, 31);
}

#[test]
fn e70_the_same_in_a_read_only_share() {
    e70_scene(7002, 1);
}

// ----- The lead's ruling of 2026-12-02: a mount's folder deleted here -----

/// A device that synced the share `Team` (one file of the share's in it).
fn synced_share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "theirs.txt"]));
    (w, e)
}

/// Point 1: the deletion is never sent; the mount is listed
/// `MountRootMissing`, and its folder is not made again, neither for a new
/// file of the share's nor after a restart.
#[test]
fn ruling_a_deleted_mounts_folder_is_not_made_again_and_its_deletion_never_sent() {
    let (mut w, mut e) = synced_share(7101);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.remote.client_write(&["Team", "new.txt"], b"new");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["Team"]), "not made again");
    assert!(
        w.remote.read_path(&["Team", "theirs.txt"]).is_some(),
        "never deleted"
    );
    assert!(listed(&e).contains(&(ProblemKind::MountRootMissing, "Team".into())));
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["Team"]), "not made again after a restart");
    assert!(w.remote.read_path(&["Team", "theirs.txt"]).is_some());
    assert!(w.remote.read_path(&["Team", "new.txt"]).is_some());
    assert!(listed(&e).contains(&(ProblemKind::MountRootMissing, "Team".into())));
}

/// Point 2 for a file, and its hold across a restart: a file the person
/// puts at the place of the deleted mount folder is theirs, listed
/// `mount_place_taken`, and nothing is sent.
#[test]
fn ruling_a_file_at_a_deleted_mounts_place_is_the_persons_also_after_a_restart() {
    let (mut w, mut e) = synced_share(7102);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.write(&["Team"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    let l = listed(&e);
    assert!(
        l.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{l:?}"
    );
    assert!(
        !w.remote.log[before..]
            .iter()
            .any(|r| r.starts_with("create") || r.starts_with("delete")),
        "{:?}",
        &w.remote.log[before..]
    );
    assert!(w.remote.read_path(&["Team", "theirs.txt"]).is_some());
    assert_eq!(w.fs.read_file(&["Team"]).as_deref(), Some(&b"mine"[..]));
}

/// Point 3: Hearth then moves the mount away. The person's folder at the old
/// place goes up into home; the mount at its new place stays
/// `MountRootMissing`, not made, and nothing of it is deleted.
#[test]
fn ruling_a_mount_moved_by_hearth_after_its_folder_was_deleted_stays_missing() {
    let (mut w, mut e) = synced_share(7103);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "p.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(listed(&e).contains(&(ProblemKind::MountPlaceTaken, "Team".into())));
    w.remote.mount_mut("team:1").path = "Team (2)".into();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "p.txt"]).as_deref(),
        Some(&b"mine"[..]),
        "{:?} {:?}",
        listed(&e),
        &w.remote.log[w.remote.log.len().saturating_sub(15)..]
    );
    assert!(
        w.remote.read_path(&["Team (2)", "theirs.txt"]).is_some(),
        "never deleted"
    );
    assert!(w.remote.read_path(&["Team (2)", "p.txt"]).is_none());
    assert!(!w.fs.exists(&["Team (2)"]), "not made");
    let l = listed(&e);
    assert!(
        l.contains(&(ProblemKind::MountRootMissing, "Team (2)".into())),
        "{l:?}"
    );
    assert!(
        !l.iter().any(|(k, _)| *k == ProblemKind::MountPlaceTaken),
        "{l:?}"
    );
}

// ----- The lead's ruling of 2026-12-02: a mount's folder moved here -----

/// The requests that change something on Hearth, since `from`.
fn writes_since(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|r| {
            ![
                "hello", "mounts", "tree", "changes", "wait", "ack", "read", "entry",
            ]
            .contains(&r.as_str())
        })
        .cloned()
        .collect()
}

/// The person renames the share's folder `Team` to `Mine`: the move is never
/// sent, the folder stays at `Mine`, listed with Hearth's place, and what is
/// in it syncs by identity both ways. Renamed back, nothing is sent and the
/// listing ends.
#[test]
fn ruling_a_mounts_folder_renamed_here_stays_and_syncs_through_the_pair() {
    let (mut w, mut e) = synced_share(7201);
    w.fs.rename(&["Team"], &["Mine"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        writes_since(&w, from).is_empty(),
        "{:?}",
        &w.remote.log[from..]
    );
    assert!(w.fs.exists(&["Mine", "theirs.txt"]) && !w.fs.exists(&["Team"]));
    let l = listed(&e);
    assert_eq!(l, vec![(ProblemKind::Refused, "Mine".into())], "{l:?}");
    let why = e.observe().expect("ok").problems[0].reason.clone();
    assert!(
        why.contains("mount_root") && why.contains("other_name"),
        "{why}"
    );
    // Both ways, by identity.
    w.remote.client_write(&["Team", "new.txt"], b"from the web");
    w.fs.write(&["Mine", "mine.txt"], b"from here");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Mine"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Mine", "new.txt"]).as_deref(),
        Some(&b"from the web"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Team", "mine.txt"]).as_deref(),
        Some(&b"from here"[..])
    );
    assert!(w.remote.read_path(&["Mine", "mine.txt"]).is_none());
    // Back at Hearth's place: nothing sent, the listing ends.
    w.fs.rename(&["Mine"], &["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(
        writes_since(&w, from).is_empty(),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// Moved into another mount's folder (home's `d`), it is still its own
/// mount's: a file made in it goes to the share, not into `d`.
#[test]
fn ruling_a_mounts_folder_moved_into_another_folder_is_still_its_mounts() {
    let (mut w, mut e) = synced_share(7202);
    w.remote.client_mkdir(&["d"]);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team"], &["d", "Team"]);
    w.fs.write(&["d", "Team", "x.txt"], b"x");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "x.txt"]).as_deref(),
        Some(&b"x"[..])
    );
    assert!(w.remote.read_path(&["d", "Team", "x.txt"]).is_none());
    assert!(
        !w.remote.log[from..]
            .iter()
            .any(|r| r.starts_with("move") || r.starts_with("delete")),
        "{:?}",
        &w.remote.log[from..]
    );
    assert!(listed(&e).contains(&(ProblemKind::Refused, "d/Team".into())));
}

/// If the share leaves while its folder is moved, R6 applies to the folder
/// where it is.
#[test]
fn ruling_a_moved_mounts_folder_whose_share_leaves_is_listed_where_it_is() {
    let (mut w, mut e) = synced_share(7203);
    w.fs.rename(&["Team"], &["Mine"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.remote.mounts.retain(|m| m.id != "team:1");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Mine", "theirs.txt"]));
    assert_eq!(listed(&e), vec![(ProblemKind::MountGone, "Mine".into())]);
}

// ----- The lead's ruling: an encrypted top folder at a refused path -----

/// A top folder under the encryption policy whose name Hearth refuses (a
/// backslash, known to the engine as a path refusal) is listed exactly once,
/// by the refusal that decided its fate: the engine holds the creation back,
/// so the listing is the path refusal's, with no `e2ee_required` listing,
/// and nothing inside it is listed. (Where the creation is sent, the one
/// listing is the code Hearth answered:
/// `p_a_top_folder_refused_e2ee_required_is_listed_and_blocks_nothing`.)
#[test]
fn ruling_an_encrypted_top_folder_at_a_refused_path_is_listed_once_by_its_refusal() {
    let (mut w, mut e) = setup(7301, VolumeRules::LINUX);
    w.remote.e2ee_required = true;
    w.fs.mkdir_all(&["Top\\Secret", "deep"]);
    w.fs.write(&["Top\\Secret", "a.txt"], b"a");
    w.fs.write(&["Top\\Secret", "deep", "b.txt"], b"b");
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::NameRefused, "Top\\Secret".into())]
    );
    assert!(
        !w.remote.log[from..].iter().any(|r| r == "make_folder"),
        "held back: {:?}",
        &w.remote.log[from..]
    );
}

// ----- E74: a file edited again while its upload joins -----

/// E74 (the simulator's quick seed 20671): the person edits a synced file,
/// the device uploads it in chunks, and the finish is answered 202 (Hearth
/// is joining). The person edits it again; the device aborts the session,
/// and the abort is answered 503 while the join makes the first edit
/// visible, then 204 (10.6: the file stays). That file is the device's own
/// content: it becomes the base, and the newer edit goes up as its next
/// version. No conflict copy is made against the device's own content.
#[test]
fn e74_a_file_edited_again_while_its_upload_joins_ends_with_the_newest_edit() {
    use super::rulings_r20_r41::{sessions, step_to_finish};
    let (mut w, mut e) = sessions(7401);
    w.remote.client_write(&["big.bin"], b"the first content");
    settle(&mut w, &mut e);
    w.fs.write(&["big.bin"], b"an edit sent in chunks");
    e.notify(Event::WatcherOverflow);
    w.remote.slow_finishes = 1000;
    step_to_finish(&mut w, &mut e);
    w.fs.write(&["big.bin"], b"a newer edit, while Hearth joins");
    w.remote.slow_finishes = 0;
    w.remote.join_lands_on_abort = true;
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "upload_abort".into(),
            503,
            "unavailable".into(),
        ));
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["big.bin"]).as_deref(),
        Some(&b"a newer edit, while Hearth joins"[..]),
        "{:?}",
        w.remote.log
    );
    assert_eq!(
        w.remote.files().len(),
        1,
        "no conflict copy: {:?}",
        w.remote.files().keys()
    );
    assert_eq!(w.fs.user_files().len(), 1, "{:?}", w.fs.user_files().keys());
}

// ----- The lead's ruling on R1: a confirmation with no pause standing -----

/// A confirmation given when no mass-change pause stands is a no-op: it
/// ends no count window (only the person's answer to a standing pause, or
/// R1's quiet day, does). The web removes 30 of 65 files (under the
/// threshold, no question), a confirmation comes with nothing asked, then
/// 21 more go: 51 of 65 within one window, so the device asks before the
/// first of them.
#[test]
fn r1_a_confirmation_with_no_pause_standing_ends_no_count() {
    use super::e54_e61::{many_in_d, run_to_question};
    let (mut w, mut e, names) = many_in_d(7501, 65);
    for nm in &names[..30] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "30 of 65 ask nothing"
    );
    for token in [0, 1, u64::MAX] {
        e.approve_mass_change(token);
    }
    for nm in &names[30..51] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    let v = run_to_question(&mut w, &mut e).expect("R1: 51 of 65 ask");
    assert!(v.items.iter().any(|i| i.count == 51), "{v:?}");
    assert_eq!(
        w.fs.user_files().len(),
        35,
        "none of the 21 removed before the question"
    );
}
