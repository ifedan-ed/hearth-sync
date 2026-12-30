//! A folder made again under the number of the folder it replaced (the
//! simulator's seeds 20943, 20837 and 20471 on core-fix 50b5342, I3).
//!
//! A volume gives a freed file number to the next new item (ext4). The
//! person deletes the folder of a mount and makes a folder of the same
//! name: the new folder has the old one's number and a new birth time. The
//! scanner knew a folder at its own place by the number alone (3.4 rule 1,
//! and the look before a folder is read as itself), took the new folder
//! for the mount's, and so deleted on Hearth what the mount held and sent
//! what the person put in the new folder into the mount. A folder's
//! identity is its number and its birth time (`Engine::folder_known_here`).
//! By the lead's ruling of 2026-12-02 (docs/decisions.md, 2026-12-03) the
//! mount is then listed `mount_root_missing`, the person's folder
//! `mount_place_taken`, and nothing is sent into or removed from the mount.
//!
//! The scenes run on the test kit's volume that reuses numbers
//! (`FakeFs::reuse_freed_ids`), and each asserts that the number was in fact
//! given again, so a scene never passes for a volume that did not reuse.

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

/// How the test volume numbers a folder made after a delete.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Volume {
    /// A freed number is given again, with birth times (ext4).
    Reuses,
    /// No number is given twice.
    NeverReuses,
    /// A freed number is given again and the volume keeps no birth times.
    ReusesNoBirth,
}

/// A device that synced the mount `Team` of `kind` (two files of other
/// people's in it), on a volume of the given kind.
fn synced_mount(seed: u64, kind: &str, perms: u32, volume: Volume) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    if volume != Volume::NeverReuses {
        w.fs.reuse_freed_ids();
    }
    w.fs.birth_times = volume != Volume::ReusesNoBirth;
    w.remote.add_mount("team:1", kind, "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").perms = perms;
    w.remote.client_write(&["Team", "f3.txt"], b"c3");
    w.remote.client_write(&["Team", "f8.txt"], b"c128");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "f8.txt"]));
    (w, e)
}

/// The person deletes the mount's folder and makes a folder of its name.
/// Returns whether the new folder has the old one's number.
fn delete_and_make_again(w: &mut World) -> bool {
    let old = w.fs.file_id_at(&["Team"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.file_id_at(&["Team"]) == old
}

/// Nothing of the mount left Hearth, nothing was sent since `before`, and
/// both listings of the ruling are there.
fn assert_the_mount_is_untouched(w: &World, e: &Engine<MemStore>, before: usize) {
    // Every request of the fake Hearth that changes its files.
    const WRITES: [&str; 8] = [
        "create_file",
        "replace_content",
        "make_folder",
        "move",
        "copy",
        "delete_file",
        "delete_folder",
        "upload_start",
    ];
    let sent = &w.remote.log[before..];
    assert!(
        !sent.iter().any(|r| WRITES.contains(&r.as_str())),
        "{sent:?}"
    );
    assert_eq!(
        w.remote.read_path(&["Team", "f3.txt"]).as_deref(),
        Some(&b"c3"[..]),
        "{sent:?}"
    );
    assert_eq!(
        w.remote.read_path(&["Team", "f8.txt"]).as_deref(),
        Some(&b"c128"[..]),
        "{sent:?}"
    );
    let l = listed(e);
    assert!(
        l.contains(&(ProblemKind::MountRootMissing, "Team".into())),
        "{l:?}"
    );
    assert!(
        l.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{l:?}"
    );
}

/// Scene A (seed 20943): a team folder with a trash and every right. The
/// folder made again is empty; taken for the mount's, the files of other
/// people in it read as deleted and were deleted on Hearth. `hint_inside`
/// also tells the folder itself, as a watcher does for the folder made
/// (the scanner's other look at a folder's number).
fn scene_a(seed: u64, volume: Volume, hint_inside: bool) {
    let (mut w, mut e) = synced_mount(seed, "team", 31, volume);
    let reused = delete_and_make_again(&mut w);
    assert_eq!(reused, volume != Volume::NeverReuses);
    e.notify(Event::FolderChanged(LocalPath::root()));
    if hint_inside {
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    }
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    assert!(!w.fs.exists(&["Team", "f8.txt"]), "nothing comes down");
}

#[test]
fn seed_20943_a_team_folder_made_again_under_its_freed_number_deletes_nothing_on_hearth() {
    scene_a(20_943, Volume::Reuses, false);
}

#[test]
fn seed_20943_the_same_when_the_new_folder_itself_is_told() {
    scene_a(20_944, Volume::Reuses, true);
}

/// Only the folder made again is told, never the folder above it: the
/// scanner's look before it reads a folder as itself must see that the
/// folder at the place is not the known one, and leave it to the read of
/// the folder above. Read as the mount's folder, the mount's files in it
/// read as missing and were deleted on Hearth after the quiet period.
#[test]
fn seed_20943_the_same_when_only_the_new_folder_is_told() {
    {
        let (seed, volume) = (20_959, Volume::Reuses);
        let (mut w, mut e) = synced_mount(seed, "team", 31, volume);
        assert!(delete_and_make_again(&mut w), "the number was reused");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        let before = w.remote.log.len();
        settle(&mut w, &mut e);
        assert_the_mount_is_untouched(&w, &e, before);
    }
}

/// Scene B (seeds 20837 and 20471): a share without the right to delete.
/// What the person puts into the folder made again was created in the
/// share.
fn scene_b(seed: u64, volume: Volume) {
    let (mut w, mut e) = synced_mount(seed, "share", 5, volume);
    let reused = delete_and_make_again(&mut w);
    assert_eq!(reused, volume != Volume::NeverReuses);
    w.fs.write(&["Team", "mine.txt"], b"c7");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
    assert_eq!(
        w.fs.read_file(&["Team", "mine.txt"]).as_deref(),
        Some(&b"c7"[..])
    );
}

#[test]
fn seed_20837_what_is_put_into_a_shares_folder_made_again_is_not_sent_into_the_share() {
    scene_b(20_837, Volume::Reuses);
}

/// The neighbour: a volume that never gives a number twice reaches the
/// same end (E70's rule 2 guard), so the two volumes do not differ.
#[test]
fn a_mounts_folder_made_again_on_a_volume_that_does_not_reuse_numbers_is_the_same() {
    scene_a(20_945, Volume::NeverReuses, true);
    scene_b(20_946, Volume::NeverReuses);
}

/// The neighbour: a file made at the mount's place takes the folder's freed
/// number. It is the person's, and nothing is sent.
#[test]
fn a_file_made_at_a_mounts_place_under_the_folders_freed_number_is_the_persons() {
    let (mut w, mut e) = synced_mount(20_947, "team", 31, Volume::Reuses);
    let old = w.fs.file_id_at(&["Team"]);
    w.fs.remove(&["Team"]);
    w.fs.write(&["Team"], b"mine");
    assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    assert_eq!(w.fs.read_file(&["Team"]).as_deref(), Some(&b"mine"[..]));
}

/// The neighbour: the folder is deleted and made again while the engine is
/// not running. The start's scan compares with the identity read from the
/// store, and the hold lasts through a second start.
#[test]
fn a_mounts_folder_made_again_while_the_engine_was_stopped_is_told_from_the_stored_identity() {
    let (mut w, e) = synced_mount(20_948, "team", 31, Volume::Reuses);
    let store = e.into_store();
    assert!(delete_and_make_again(&mut w), "the number was reused");
    w.fs.write(&["Team", "mine.txt"], b"c7");
    let before = w.remote.log.len();
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
}

/// The neighbour in home: a folder with children deleted and made again
/// with a new child, under the folder's freed number. In home the name
/// keeps the folder's node (3.4 rule 2), so what goes to Hearth is exactly
/// the person's change, as on a volume that does not reuse numbers: the
/// old children are deleted, the new one is created, the folder stays, and
/// nothing else is touched.
fn home_scene(seed: u64, volume: Volume) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    if volume != Volume::NeverReuses {
        w.fs.reuse_freed_ids();
    }
    w.fs.birth_times = volume != Volume::ReusesNoBirth;
    w.remote.client_write(&["d", "a.txt"], b"a");
    w.remote.client_write(&["d", "sub", "b.txt"], b"b");
    w.remote.client_write(&["other.txt"], b"other");
    settle(&mut w, &mut e);
    let old = w.fs.file_id_at(&["d"]);
    w.fs.remove(&["d"]);
    w.fs.mkdir_all(&["d"]);
    assert_eq!(
        w.fs.file_id_at(&["d"]) == old,
        volume != Volume::NeverReuses
    );
    w.fs.write(&["d", "new.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert!(w.remote.read_path(&["d", "a.txt"]).is_none());
    assert!(w.remote.read_path(&["d", "sub", "b.txt"]).is_none());
    assert!(w.remote.read_path(&["d", "sub"]).is_none());
    assert_eq!(
        w.remote.read_path(&["d", "new.txt"]).as_deref(),
        Some(&b"new"[..])
    );
    assert_eq!(
        w.remote.read_path(&["other.txt"]).as_deref(),
        Some(&b"other"[..])
    );
    assert!(!w.fs.exists(&["d", "a.txt"]), "nothing comes back down");
    assert!(!w.fs.exists(&["d", "sub"]));
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

#[test]
fn a_home_folder_with_children_made_again_under_its_freed_number_is_a_delete_and_a_create() {
    home_scene(20_949, Volume::Reuses);
}

#[test]
fn a_home_folder_with_children_made_again_is_the_same_on_every_volume() {
    home_scene(20_950, Volume::NeverReuses);
    home_scene(20_951, Volume::ReusesNoBirth);
}

/// A volume without birth times (the one rule of docs/core-design.md, "A
/// folder's identity"): a synced mount's folder under its known number is
/// the known one unless it holds something and nothing in it is known,
/// by number and content or by name. Made again with only new items, it
/// is the person's.
#[test]
fn without_birth_times_a_mounts_folder_made_again_with_new_items_is_the_persons() {
    scene_b(20_954, Volume::ReusesNoBirth);
}

/// A share of one file, `Team/n1`, synced on a volume without birth
/// times; versions off, as in the simulator's scene.
fn a_share_of_one_file_without_birth_times(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.birth_times = false;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").versions = false;
    w.remote.mount_mut("team:1").perms = 7;
    w.remote.client_write(&["Team", "n1"], b"c2");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The simulator's regression e61 on a volume without birth times: the
/// person edits the share's only file, by a save that replaces it or in
/// place, and the web deletes it. The share's folder is the known one
/// (the file is inside under its name): row B sends the edit up as new,
/// and nothing is listed. Before, the folder read as made again after
/// any edit of its only known file, and the share stopped for good,
/// listed `mount_root_missing` and `mount_place_taken`.
#[test]
fn without_birth_times_an_edit_of_a_shares_only_file_is_not_the_folder_made_again() {
    for (seed, replace, deleted) in [
        (61_001, true, true),
        (61_002, false, true),
        (61_003, true, false),
        (61_004, false, false),
    ] {
        let (mut w, mut e) = a_share_of_one_file_without_birth_times(seed);
        if replace {
            w.fs.save_by_rename(&["Team", "n1"], b"c7");
        } else {
            w.fs.write(&["Team", "n1"], b"c7");
        }
        if deleted {
            w.remote.client_delete(&["Team", "n1"]);
        }
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_eq!(
            w.remote.read_path(&["Team", "n1"]).as_deref(),
            Some(&b"c7"[..]),
            "replace {replace}, deleted {deleted}"
        );
        assert_converged(&w, &e);
    }
}

/// The same rule's other ordinary changes, without birth times: some
/// files renamed (one known file is still inside), and the folder
/// emptied by the person (their deletions, sent as such). Neither is
/// the folder made again.
#[test]
fn without_birth_times_renames_and_an_emptied_mounts_folder_are_the_persons_changes() {
    let (mut w, mut e) = synced_mount(61_005, "team", 31, Volume::ReusesNoBirth);
    w.fs.rename(&["Team", "f3.txt"], &["Team", "g3.txt"]);
    w.fs.save_by_rename(&["Team", "f8.txt"], b"c129");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "g3.txt"]).as_deref(),
        Some(&b"c3"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Team", "f8.txt"]).as_deref(),
        Some(&b"c129"[..])
    );
    w.fs.remove(&["Team", "g3.txt"]);
    w.fs.remove(&["Team", "f8.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_empty(&w.remote.files());
    assert_converged(&w, &e);
}

/// The rule's first limit (docs/core-design.md, "A folder's identity"),
/// pinned as it behaves: on a volume without birth times that hands the
/// number out again, a mount's folder deleted and made again EMPTY
/// between two looks cannot be told from the folder emptied, and reads
/// as emptied: the mount's files are the person's deletions and leave
/// Hearth (into its trash, the mount having one).
#[test]
fn accepted_limit_without_birth_times_a_mounts_folder_made_again_empty_reads_as_emptied() {
    let (mut w, mut e) = synced_mount(61_006, "team", 31, Volume::ReusesNoBirth);
    assert!(delete_and_make_again(&mut w), "the number was reused");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_empty(&w.remote.files());
    assert_nothing_lost(&w, &[b"c3", b"c128"]);
}

/// The same limit behind R1's question: where the files that would
/// leave cross the mass-change bound, the engine asks before the first
/// removal and nothing has left Hearth.
#[test]
fn without_birth_times_a_large_mounts_folder_made_again_empty_asks_first() {
    let (mut w, mut e) = synced_mount(61_007, "team", 31, Volume::ReusesNoBirth);
    for i in 0..110 {
        w.remote
            .client_write(&["Team", format!("m{i:03}.txt").as_str()], b"m");
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(delete_and_make_again(&mut w), "the number was reused");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let asked = super::e54_e61::run_to_question(&mut w, &mut e);
    assert!(asked.is_some(), "R1 asks before the first removal");
    assert_eq!(w.remote.files().len(), 112, "nothing has left Hearth");
}

/// The rule's second limit, pinned as it behaves: made again with a file
/// under a name the mount had, the folder reads as the known one: that
/// file goes up as an edit of the mount's file (the person's content
/// replaces it on Hearth), and the mount's other file reads as deleted.
/// A file under a new name beside it would go into the mount as new
/// (docs/core-design.md, "A folder's identity", limit 2).
#[test]
fn accepted_limit_without_birth_times_a_mounts_folder_made_again_with_an_old_name_reads_as_edited()
{
    let (mut w, mut e) = synced_mount(61_008, "team", 31, Volume::ReusesNoBirth);
    assert!(delete_and_make_again(&mut w), "the number was reused");
    w.fs.write(&["Team", "f3.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "f3.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
    assert!(w.remote.read_path(&["Team", "f8.txt"]).is_none());
    assert_nothing_lost(&w, &[b"c128", b"mine"]);
}

/// No rule is needed where the folder was seen missing between: the
/// device reads the removal first (the mount is listed
/// `mount_root_missing`, E70), and the folder the person then makes
/// under the old number is theirs. Nothing of the mount leaves Hearth
/// and nothing is sent.
#[test]
fn without_birth_times_a_mounts_folder_seen_missing_then_made_again_is_the_persons() {
    let (mut w, mut e) = synced_mount(61_009, "team", 31, Volume::ReusesNoBirth);
    let old = w.fs.file_id_at(&["Team"]);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let before = w.remote.log.len();
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "mine.txt"], b"c7");
    assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
}

/// The other half of that rule: while a known child is inside, the folder
/// is the mount's, and the person's ordinary changes in it sync (one file
/// deleted, one made), with or without birth times.
#[test]
fn a_mounts_folder_that_was_not_made_again_syncs_the_persons_changes_in_it() {
    for (seed, volume) in [(20_955, Volume::Reuses), (20_956, Volume::ReusesNoBirth)] {
        let (mut w, mut e) = synced_mount(seed, "team", 31, volume);
        w.fs.remove(&["Team", "f3.txt"]);
        w.fs.write(&["Team", "mine.txt"], b"c7");
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert!(w.remote.read_path(&["Team", "f3.txt"]).is_none());
        assert_eq!(
            w.remote.read_path(&["Team", "mine.txt"]).as_deref(),
            Some(&b"c7"[..])
        );
        assert!(w.remote.read_path(&["Team", "f8.txt"]).is_some());
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
    }
}

/// Without birth times a folder child is a known child by its kind and
/// number: a mount's folder that holds only a folder is the mount's while
/// that folder is inside, and what the person adds goes into the mount.
#[test]
fn without_birth_times_a_mounts_folder_known_by_a_folder_inside_it_stays_the_mounts() {
    let (mut w, mut e) = setup(20_961, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = false;
    w.remote
        .add_mount("team:1", "team", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "sub", "x.txt"], b"x");
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "mine.txt"], b"c7");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "mine.txt"]).as_deref(),
        Some(&b"c7"[..])
    );
    assert_converged(&w, &e);
}

/// Without birth times, a mount's folder the disk will not list is taken
/// as the known one: nothing inside it is read, so nothing of it reads as
/// deleted or new, and the mount is not listed as removed for a refusal.
/// The read that succeeds decides.
#[test]
fn without_birth_times_a_mounts_folder_that_cannot_be_listed_is_not_taken_as_made_again() {
    let (mut w, mut e) = synced_mount(20_962, "team", 31, Volume::ReusesNoBirth);
    w.fs.denied.push(LocalPath::from_strs(&["Team"]));
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    let l = listed(&e);
    assert!(
        !l.iter().any(|(k, _)| matches!(
            k,
            ProblemKind::MountRootMissing | ProblemKind::MountPlaceTaken
        )),
        "{l:?}"
    );
    assert!(w.remote.read_path(&["Team", "f8.txt"]).is_some());
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert!(
        !w.remote.log[before..]
            .iter()
            .any(|r| r.starts_with("delete")),
        "{:?}",
        &w.remote.log[before..]
    );
    assert_converged(&w, &e);
}

/// The stated limit of the rule without birth times: a mount's folder that
/// was synced empty and made again under its number cannot be told from
/// the folder left alone, and is the mount's. Nothing of the mount can read
/// as deleted (it held nothing); with birth times the same scene is the
/// person's folder.
#[test]
fn without_birth_times_an_empty_mounts_folder_made_again_is_the_mounts_and_with_them_is_not() {
    for (seed, volume) in [(20_957, Volume::ReusesNoBirth), (20_958, Volume::Reuses)] {
        let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
        w.fs.reuse_freed_ids();
        w.fs.birth_times = volume == Volume::Reuses;
        w.remote
            .add_mount("team:1", "team", "team:1", "Team", "ada");
        settle(&mut w, &mut e);
        assert!(w.fs.exists(&["Team"]));
        assert!(delete_and_make_again(&mut w), "the number was reused");
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        let l = listed(&e);
        if volume == Volume::Reuses {
            assert!(
                l.contains(&(ProblemKind::MountRootMissing, "Team".into())),
                "{l:?}"
            );
        } else {
            assert_empty(&l);
        }
    }
}

// ----- Seed 20645: a share that left, its folder deleted, arrives again -----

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

/// The share leaves Hearth's list for this person, or comes back to it.
fn set_listed(w: &mut World, e: &mut Engine<MemStore>, listed: bool) {
    w.remote.mount_mut("team:1").listed = listed;
    e.notify(Event::RemoteHint);
}

/// The arrived share is on the disk with its file, synced, nothing listed.
fn assert_the_share_is_made_again(w: &World, e: &Engine<MemStore>) {
    assert_empty(&listed(e));
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert!(w.remote.read_path(&["Team", "theirs.txt"]).is_some());
    assert_converged(w, e);
}

/// Seed 20645 (I8, I10): the share leaves; the person deletes its folder,
/// which is then a folder of their own (R6); the share arrives again. The
/// person removed no present mount's folder, so the share is made on the
/// disk. Before, the scans' note of the folder gone outlived the mount's
/// absence, and the arrived share was listed `mount_root_missing` and never
/// made.
#[test]
fn seed_20645_a_share_that_arrives_again_after_its_left_folder_was_deleted_is_made() {
    let (mut w, mut e) = synced_share(20_645);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    set_listed(&mut w, &mut e, true);
    settle(&mut w, &mut e);
    assert_the_share_is_made_again(&w, &e);
}

/// The same when no read saw the folder gone before the share came back:
/// the deletion and the arrival reach the engine together.
#[test]
fn seed_20645_the_same_when_the_deletion_is_read_only_after_the_share_is_back() {
    let (mut w, mut e) = synced_share(20_646);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.remove(&["Team"]);
    set_listed(&mut w, &mut e, true);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_the_share_is_made_again(&w, &e);
}

/// The neighbour: the folder is deleted while the share is present (listed
/// `mount_root_missing`), then the share leaves and arrives again. The hold
/// ends with the mount (E55: nothing of a mount that left stays listed, and
/// the hold no longer applies to it), and the mount that comes back is a
/// root without history (R6, R5), so it is made on the disk like any
/// arriving share.
#[test]
fn a_share_whose_folder_was_deleted_while_present_is_made_after_it_left_and_arrived_again() {
    let (mut w, mut e) = synced_share(20_647);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(listed(&e).contains(&(ProblemKind::MountRootMissing, "Team".into())));
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    set_listed(&mut w, &mut e, true);
    settle(&mut w, &mut e);
    assert_the_share_is_made_again(&w, &e);
}

/// The neighbour: a left share's folder still on the disk when the share
/// comes back is set aside with what the person put in it, and the share
/// is made from Hearth (E144).
#[test]
fn a_left_shares_folder_still_on_the_disk_is_set_aside_when_the_share_returns() {
    let (mut w, mut e) = synced_share(20_648);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    set_listed(&mut w, &mut e, true);
    settle(&mut w, &mut e);
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
    let l = listed(&e);
    assert!(
        matches!(l.as_slice(), [(ProblemKind::Recovered, _)]),
        "{l:?}"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"mine", b"theirs"]);
}

// ----- Seed 20823: a listing inside a mount whose folder the person removed -----

/// A device that synced the read-only share `Club`, whose person edited a
/// file in it: Hearth's version is back at the name and the edit is kept
/// as a conflict copy beside it, listed as not uploaded (read-only).
/// With `moved`, Hearth then moves the share to `Club d6` and the device
/// follows, the listing with it. Returns the share's place.
fn read_only_share_with_a_listed_conflict_copy(
    seed: u64,
    moved: bool,
) -> (World, Engine<MemStore>, &'static str) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.mount_mut("club:1").perms = 1;
    w.remote.client_write(&["Club", "f3.txt"], b"c2");
    settle(&mut w, &mut e);
    w.fs.write(&["Club", "f3.txt"], b"c4");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Club"])));
    settle(&mut w, &mut e);
    let mut place = "Club";
    if moved {
        w.remote.mount_mut("club:1").path = "Club d6".into();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        place = "Club d6";
    }
    let l = listed(&e);
    assert!(
        l.len() == 1
            && l[0].0 == ProblemKind::ReadOnly
            && l[0].1.starts_with(&format!("{place}/f3 (conflict")),
        "{l:?}"
    );
    (w, e, place)
}

/// Seed 20823 (I10): the person deletes the whole folder of the share,
/// the listed conflict copy with it. The mount is listed
/// `mount_root_missing`, and the copy's listing ends with the copy: before,
/// it stayed for ever, for a file no longer on the disk. I1 owes nothing
/// here: the copy held the person's unsent edit, and the person deleted it
/// themselves. Nothing of the share is removed on Hearth.
fn seed_20823_scene(seed: u64, moved: bool) {
    let (mut w, mut e, place) = read_only_share_with_a_listed_conflict_copy(seed, moved);
    w.fs.remove(&[place]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountRootMissing, place.to_owned())]
    );
    assert_eq!(
        w.remote.read_path(&[place, "f3.txt"]).as_deref(),
        Some(&b"c2"[..])
    );
    // It stays so through a start.
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountRootMissing, place.to_owned())]
    );
}

#[test]
fn seed_20823_a_listing_inside_a_shares_folder_ends_when_the_person_removes_the_folder() {
    seed_20823_scene(20_823, false);
}

#[test]
fn seed_20823_the_same_after_hearth_moved_the_share() {
    seed_20823_scene(20_824, true);
}

/// The neighbour: the folder is deleted and made again (under its freed
/// number). The copy's listing ends as well; the mount's and the new
/// folder's listings are the only ones.
#[test]
fn a_listing_inside_a_shares_folder_ends_when_the_folder_is_made_again() {
    let (mut w, mut e, _) = read_only_share_with_a_listed_conflict_copy(20_825, false);
    let old = w.fs.file_id_at(&["Club"]);
    w.fs.remove(&["Club"]);
    w.fs.mkdir_all(&["Club"]);
    assert_eq!(w.fs.file_id_at(&["Club"]), old, "the number was reused");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let mut l = listed(&e);
    l.sort();
    let mut want = vec![
        (ProblemKind::MountRootMissing, "Club".to_owned()),
        (ProblemKind::MountPlaceTaken, "Club".to_owned()),
    ];
    want.sort();
    assert_eq!(l, want);
}

/// What must not change: while the folder is on the disk, the conflict
/// copy stays listed, pass after pass.
#[test]
fn a_listing_inside_a_shares_folder_stays_while_the_folder_is_there() {
    let (mut w, mut e, _) = read_only_share_with_a_listed_conflict_copy(20_826, false);
    w.remote.client_write(&["Club", "more.txt"], b"more");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let l = listed(&e);
    assert!(l.len() == 1 && l[0].0 == ProblemKind::ReadOnly, "{l:?}");
}

/// What sync leaves alone says nothing about the folder: emptied by the
/// person with only an ignored file left in it (`.DS_Store`), a mount's
/// folder without a birth time is still the folder emptied, not one
/// made again, and the share is not stopped.
#[test]
fn without_birth_times_an_emptied_mounts_folder_holding_an_ignored_file_is_not_made_again() {
    let (mut w, mut e) = synced_mount(61_010, "team", 31, Volume::ReusesNoBirth);
    w.fs.write(&["Team", ".DS_Store"], b"finder");
    w.fs.remove(&["Team", "f3.txt"]);
    w.fs.remove(&["Team", "f8.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_empty(&w.remote.files());
    assert!(w.fs.exists(&["Team", ".DS_Store"]));
}

/// The simulator's seed 20802 (one of a family of twelve): an external
/// mount the person allowed after the start, on a volume without birth
/// times; the person deletes its only file. Nobody touched the folder:
/// it is the mount's, emptied, the deletion is sent and nothing is
/// listed. Before, the folder read as made again and the mount stopped.
#[test]
fn without_birth_times_the_only_file_of_an_allowed_external_mount_deleted_is_a_deletion() {
    for (seed, share) in [(20_802, false), (20_803, true)] {
        let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
        w.fs.birth_times = false;
        if share {
            w.remote.add_mount("ext:1", "share", "ext:1", "Ext", "ada");
        } else {
            let i = w
                .remote
                .add_mount("ext:1", "external", "ext:1", "Ext", "ada");
            w.remote.mounts[i].prompt = "ask".into();
            w.remote.mounts[i].trash = false;
            w.remote.mounts[i].versions = false;
        }
        w.remote.client_write(&["Ext", "n1.txt"], b"c1");
        settle(&mut w, &mut e);
        if !share {
            e.select_mount(&crate::ids::MountId("ext:1".into()), true)
                .expect("ok");
            settle(&mut w, &mut e);
        }
        assert_converged(&w, &e);
        w.fs.remove(&["Ext", "n1.txt"]);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_empty(&w.remote.files());
        assert!(w.fs.exists(&["Ext"]), "share {share}");
        assert_converged(&w, &e);
    }
}

/// What the volume cannot answer, pinned as it behaves: without birth
/// times, every file of a mount's folder deleted and other files put
/// there between two looks leaves the same disk as the folder made
/// again with new items, and reads as that: the mount is listed
/// `mount_root_missing`, the folder `mount_place_taken`, nothing is sent
/// and nothing is deleted on Hearth.
#[test]
fn without_birth_times_every_file_replaced_by_new_names_reads_as_made_again() {
    let (mut w, mut e) = a_share_of_one_file_without_birth_times(61_011);
    let files = w.remote.files();
    w.fs.remove(&["Team", "n1"]);
    w.fs.write(&["Team", "n2"], b"c9");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let mut kinds: Vec<_> = listed(&e).into_iter().map(|(k, _)| k).collect();
    kinds.sort();
    assert_eq!(
        kinds,
        [ProblemKind::MountRootMissing, ProblemKind::MountPlaceTaken]
    );
    assert_eq!(w.remote.files(), files, "nothing changed on Hearth");
    assert!(w.remote.read_path(&["Team", "n2"]).is_none());
    assert_eq!(
        w.remote.read_path(&["Team", "n1"]).as_deref(),
        Some(&b"c2"[..])
    );
}

/// The simulator's seed 20837 whole (the lead's ruling of 2026-12-04):
/// the share leaves and returns while the device is offline, and in
/// between the person deletes its folder and makes one there with a
/// file. The device was never told the share was away: by what it knows
/// a present mount's folder was removed and a folder made there, so the
/// ruling of 2026-12-02, point 2, holds: the mount is listed
/// `mount_root_missing`, the person's folder `mount_place_taken`, and
/// nothing is sent into the share or deleted from it.
#[test]
fn seed_20837_a_share_away_and_back_unseen_is_a_present_mounts_folder_made_again() {
    let (mut w, mut e) = synced_mount(20_838, "share", 5, Volume::Reuses);
    let at = w
        .remote
        .mounts
        .iter()
        .position(|m| m.path == "Team")
        .expect("the share");
    let away = w.remote.mounts.remove(at);
    delete_and_make_again(&mut w);
    w.fs.write(&["Team", "mine.txt"], b"c7");
    w.remote.mounts.push(away);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_the_mount_is_untouched(&w, &e, before);
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
}

// ----- A left share's folder removed, and a folder made at its place -----

/// What a share that returned must leave alone: the person's folder with
/// its file, listed `mount_place_taken`; nothing of it in the share,
/// nothing of the share in it.
fn assert_the_returned_share_waits_whole(w: &World, e: &Engine<MemStore>) {
    assert_eq!(
        listed(e),
        vec![(ProblemKind::MountPlaceTaken, "Team".to_owned())]
    );
    assert!(w.remote.read_path(&["Team", "f8.txt"]).is_none());
    assert_eq!(
        w.remote.read_path(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "f8.txt"]).as_deref(),
        Some(&b"c7"[..])
    );
    assert!(!w.fs.exists(&["Team", "theirs.txt"]));
}

/// The simulator's scene on 6a9b89f (I3; the ruling on E49): a share
/// leaves, and the device is told; the person deletes the folder it left
/// and makes a folder there with a file; the share arrives again. The
/// folder made after the leftover was removed is not the leftover: it
/// is the person's own with content at an arriving mount's place, listed
/// `mount_place_taken`, and the share waits whole. Before, it was taken
/// as the share's folder: the person's file went up into the share and
/// the share's file came down into it. Whether the device looked at the
/// disk between the removal and the new folder or not, and on a volume
/// that hands the number out again or not.
#[test]
fn a_folder_made_where_a_left_shares_folder_was_removed_is_the_persons_when_it_returns() {
    for (seed, reuse, looks) in [
        (20_650, false, 0),
        (20_651, true, 0),
        (20_652, false, 1),
        (20_653, true, 1),
    ] {
        let (mut w, mut e) = synced_share(seed);
        if reuse {
            w.fs.reuse_freed_ids();
        }
        set_listed(&mut w, &mut e, false);
        settle(&mut w, &mut e);
        w.fs.remove(&["Team"]);
        if looks == 1 {
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
        }
        w.fs.mkdir_all(&["Team"]);
        w.fs.write(&["Team", "f8.txt"], b"c7");
        set_listed(&mut w, &mut e, true);
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_the_returned_share_waits_whole(&w, &e);
    }
}

/// The same when the device reads the new folder while the share is
/// still away, with nothing seen between: it is not the folder the share
/// left (another folder under the name, by its identity), so it is the
/// person's.
#[test]
fn a_folder_replacing_a_left_shares_folder_unseen_is_the_persons_when_it_returns() {
    for (seed, reuse) in [(20_654, false), (20_655, true)] {
        let (mut w, mut e) = synced_share(seed);
        if reuse {
            w.fs.reuse_freed_ids();
        }
        set_listed(&mut w, &mut e, false);
        settle(&mut w, &mut e);
        w.fs.remove(&["Team"]);
        w.fs.mkdir_all(&["Team"]);
        w.fs.write(&["Team", "f8.txt"], b"c7");
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        for _ in 0..3 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        set_listed(&mut w, &mut e, true);
        settle(&mut w, &mut e);
        assert_the_returned_share_waits_whole(&w, &e);
    }
}

/// Made again empty, the folder at the returning share's place is E49's
/// empty folder: taken as the share's (removed by the removal that fails
/// on a folder holding anything, and the share made), nothing listed.
#[test]
fn an_empty_folder_made_where_a_left_shares_folder_was_removed_becomes_the_shares() {
    for (seed, looks) in [(20_656, 0), (20_657, 1)] {
        let (mut w, mut e) = synced_share(seed);
        set_listed(&mut w, &mut e, false);
        settle(&mut w, &mut e);
        w.fs.remove(&["Team"]);
        if looks == 1 {
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
        }
        w.fs.mkdir_all(&["Team"]);
        set_listed(&mut w, &mut e, true);
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_the_share_is_made_again(&w, &e);
    }
}

/// Why a left share whose folder is gone is forgotten for good, not
/// noted: the person replaces the folder it left by a file, which the
/// device reads, and later by a folder with a file, read while the share
/// is still away. The second folder is no more the left share's than the
/// file was: it is an ordinary folder of home, nothing is listed, and it
/// goes up into home. With only a note, the left share's root, by then
/// without a picture, took the folder found at its place: it was shut
/// out, listed `no_longer_shared`, and its file went up into the share
/// when the share returned.
#[test]
fn a_left_shares_place_taken_by_a_file_and_then_a_folder_is_an_ordinary_folder_of_home() {
    let (mut w, mut e) = synced_share(20_658);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.remove(&["Team"]);
    w.fs.write(&["Team"], b"a file");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "f8.txt"], b"c7");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    let mounts = e.observe().expect("observable").mounts;
    assert!(mounts.iter().all(|m| m.id.0 != "team:1"), "{mounts:?}");
    assert_eq!(
        w.remote.read_path(&["Team", "f8.txt"]).as_deref(),
        Some(&b"c7"[..]),
        "in home: the share is away"
    );
}

/// The same across a restart between the removal the device read and
/// the share's return: what is known of the left share does not rest on
/// the scans' memory, and the folder the person then made is theirs.
#[test]
fn a_folder_made_where_a_left_shares_folder_was_removed_is_the_persons_after_a_restart() {
    let (mut w, mut e) = synced_share(20_659);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "f8.txt"], b"c7");
    w.remote.mount_mut("team:1").listed = true;
    settle(&mut w, &mut e);
    assert_the_returned_share_waits_whole(&w, &e);
}

/// The simulator's seeds 20794 and 20506: on a volume without birth
/// times the person retypes the share's only file (removes it and makes
/// a folder at its name), 20506 after an edit and under a name that is
/// not ASCII. Nobody touched the share's folder: the name is still
/// inside, so it is the known folder, the retype is sent (3.5: a delete
/// and a create) and nothing is listed. Before, a known name counted
/// only with its kind, the folder read as made again, and the share
/// stopped, listed `mount_root_missing` and `mount_place_taken`.
#[test]
fn without_birth_times_a_retype_of_a_shares_only_file_is_not_the_folder_made_again() {
    for (seed, name, edit_first) in [(20_794, "n1.txt", false), (20_506, "Σσς", true)] {
        let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
        w.fs.birth_times = false;
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote.client_write(&["Team", name], b"c1");
        settle(&mut w, &mut e);
        if edit_first {
            w.fs.write(&["Team", name], b"c2");
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
        }
        w.fs.remove(&["Team", name]);
        w.fs.mkdir_all(&["Team", name]);
        w.fs.write(&["Team", name, "in.txt"], b"c3");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_eq!(
            w.remote.read_path(&["Team", name, "in.txt"]).as_deref(),
            Some(&b"c3"[..]),
            "{name}"
        );
        assert_converged(&w, &e);
    }
}

/// The known name is compared as the volume compares names: on a volume
/// that folds case and composition, the person saves the share's only
/// file by a new file whose name differs only in its composition (as a
/// program on such a volume may write it). It is the known name, and
/// the folder the known one.
#[test]
fn without_birth_times_a_known_name_is_compared_as_the_volume_compares() {
    let (mut w, mut e) = setup(20_507, VolumeRules::MACOS);
    w.fs.birth_times = false;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "\u{c9}t\u{e9}.txt"], b"c1");
    settle(&mut w, &mut e);
    w.fs.remove(&["Team", "\u{c9}t\u{e9}.txt"]);
    w.fs.write(&["Team", "E\u{301}te\u{301}.txt"], b"c2");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    let files = w.remote.files();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files.values().next().map(Vec::as_slice), Some(&b"c2"[..]));
}

/// The simulator's seed 20645, the hold's length (the ruling of
/// 2026-12-02, point 1: durable until the person asks to sync the share
/// again, the database is lost or a replaced root is confirmed): the
/// person removed a present share's folder and made one there. Later
/// Hearth moves ANOTHER mount, and the device reads the mounts again.
/// Both listings stand. Before, every mounts answer took away what was
/// listed of each mount's folder and nothing decided it again: the
/// share was no longer listed `mount_root_missing`.
#[test]
fn seed_20645_a_removed_mounts_folder_stays_listed_when_another_mount_moves() {
    let (mut w, mut e) = synced_share(20_660);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "c.txt"], b"club");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "mine.txt"], b"c7");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    let both = vec![
        (ProblemKind::MountRootMissing, "Team".to_owned()),
        (ProblemKind::MountPlaceTaken, "Team".to_owned()),
    ];
    let mut l = listed(&e);
    l.sort();
    assert_eq!(l, both);
    w.remote.mount_mut("club:1").path = "Club d14".into();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let mut l = listed(&e);
    l.sort();
    assert_eq!(l, both);
    assert!(w.fs.exists(&["Club d14", "c.txt"]));
    assert!(w.remote.read_path(&["Team", "mine.txt"]).is_none());
}

/// The rule's fifth limit, pinned as it behaves: a share that was
/// synced empty has no known child, so on a volume without birth times
/// that hands the number out again its folder, removed and made again
/// with a file, is on the disk the same as the first file put into an
/// empty share: the file goes into the share. With birth times the
/// folder is the person's and the share is left alone.
#[test]
fn accepted_limit_without_birth_times_an_empty_shares_folder_made_again_with_a_file_sends_it() {
    for birth in [false, true] {
        let (mut w, mut e) = setup(61_050, VolumeRules::LINUX);
        w.fs.reuse_freed_ids();
        w.fs.birth_times = birth;
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        settle(&mut w, &mut e);
        let old = w.fs.file_id_at(&["Team"]);
        w.fs.remove(&["Team"]);
        w.fs.mkdir_all(&["Team"]);
        assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
        w.fs.write(&["Team", "diary.txt"], b"diary");
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        let sent = w.remote.read_path(&["Team", "diary.txt"]).is_some();
        assert_eq!(sent, !birth, "birth times {birth}: {:?}", listed(&e));
        assert_eq!(
            w.fs.read_file(&["Team", "diary.txt"]).as_deref(),
            Some(&b"diary"[..])
        );
    }
}

/// What that limit buys: the first file a person puts into a share that
/// was synced empty goes up, with nothing listed (a folder with no known
/// child is the known one; the reviewer's scene for mutant S4).
#[test]
fn without_birth_times_the_first_file_put_into_an_empty_share_goes_up() {
    let (mut w, mut e) = setup(61_051, VolumeRules::LINUX);
    w.fs.birth_times = false;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "first.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "first.txt"]).as_deref(),
        Some(&b"first"[..])
    );
}

/// A share's only folder renamed, without birth times: the folder under
/// its new name is a known child by its number and what it holds, so
/// the share's folder is the known one and the rename goes up (the
/// reviewer's scene for mutant S16: every other scene's folder child
/// kept its name).
#[test]
fn without_birth_times_a_shares_only_folder_renamed_is_a_rename() {
    let (mut w, mut e) = setup(61_052, VolumeRules::LINUX);
    w.fs.birth_times = false;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "sub", "a.txt"], b"a");
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "sub"], &["Team", "renamed"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "renamed", "a.txt"]).as_deref(),
        Some(&b"a"[..])
    );
    assert!(w.remote.id_at(&["Team", "sub"]).is_none());
    assert_converged(&w, &e);
}

/// The folder rule knows a share that arrived after the device had
/// read its folders (the roots of the mounts are kept between reads,
/// and a batch that writes a mount ends what is kept): without birth
/// times, the folder of such a share, removed and made again with new
/// names, is the person's, and nothing of it goes into the share.
#[test]
fn without_birth_times_a_share_that_arrived_later_is_known_as_a_mounts_folder() {
    let (mut w, mut e) = setup(61_060, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = false;
    w.remote.client_write(&["d", "home.txt"], b"home");
    settle(&mut w, &mut e);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "theirs.txt"]));
    let old = w.fs.file_id_at(&["Team"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    assert_eq!(w.fs.file_id_at(&["Team"]), old, "the number was reused");
    w.fs.write(&["Team", "private.txt"], b"private");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..]),
        "{:?}",
        listed(&e)
    );
    assert!(w.remote.read_path(&["Team", "private.txt"]).is_none());
    assert!(
        listed(&e).contains(&(ProblemKind::MountRootMissing, "Team".to_owned())),
        "{:?}",
        listed(&e)
    );
}

/// A share leaves, and before the device reads the disk again the
/// person renames the folder it left and makes a folder of their own at
/// its place; then the share returns. The share's old folder is not at
/// its place, so that folder is forgotten as the share's: under its new
/// name it is an ordinary folder of home and goes up with what it
/// holds, the person's folder at the place is theirs, and the share
/// waits for the place. The nodes of the forgotten folder pass to home
/// for that (mutant S12: left in a mount that no longer exists, nothing
/// of them was sent).
#[test]
fn a_left_shares_folder_renamed_unseen_goes_up_into_home_with_what_it_holds() {
    let (mut w, mut e) = synced_share(61_070);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team"], &["Old team"]);
    w.fs.write(&["Old team", "note.txt"], b"note");
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "diary.txt"], b"diary");
    set_listed(&mut w, &mut e, true);
    for _ in 0..2 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
    }
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "Team".to_owned())]
    );
    assert_eq!(
        w.remote.read_path(&["Old team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Old team", "note.txt"]).as_deref(),
        Some(&b"note"[..])
    );
    assert!(!w.remote.files().values().any(|v| v == b"diary"));
    assert_eq!(
        w.remote.read_path(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..]),
        "the share is whole"
    );
}

/// A share leaves; the person takes a file out of the folder it left
/// and removes the folder, and the device then reads the disk. The
/// share is forgotten with its folder, and the file the person kept is
/// an ordinary file of home: it goes up. Its node passes to home with
/// the forgetting (mutant S12).
#[test]
fn a_file_taken_out_of_a_left_shares_folder_before_it_is_removed_goes_up_into_home() {
    let (mut w, mut e) = synced_share(61_071);
    set_listed(&mut w, &mut e, false);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "theirs.txt"], &["kept.txt"]);
    w.fs.remove(&["Team"]);
    for _ in 0..2 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
    }
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["kept.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_converged(&w, &e);
    let c = check_consistency(e.store()).expect("readable");
    assert!(c.is_empty(), "{c:#?}");
}
