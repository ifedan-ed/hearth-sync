//! The sync lead's two rulings on folders the device holds out of sync,
//! checked end to end against the test kit.
//!
//! Ruling A, the held-folder principle: a move into a folder held out of
//! sync waits with that folder, and the folder's one listing covers
//! everything waiting on it. A held folder is a top folder of home Hearth
//! refused `e2ee_required` (contract (p)), or the person's own folder at a
//! mount's place, listed `mount_place_taken` (E62, E70). The listing covers
//! the move (Hearth's old place left as it is, not downloaded again), a
//! delete of the moved item's old parent held back by the move, and
//! Hearth-only items below the old place. Exactly that one listing stands,
//! nothing is uploaded, and once the folder is made on Hearth or freed the
//! moves go first, then the held deletes, by the ordinary rows. Nothing is
//! ever uploaded into a mount from inside a `mount_place_taken` folder.
//! Every point is checked for both kinds of held folder.
//!
//! Ruling B, a removed share folder: a share whose folder the person
//! removed on the device (`MountRootMissing`, E55, E70) is not synced on
//! that device. A home item Hearth moves into it leaves the device by the
//! ordinary rows (as R21 part 2) and stays on Hearth in the share; an edit
//! the device made before it learnt of the move goes up as new in home;
//! nothing is ever downloaded into the removed share's folder.

use super::*;
use crate::engine::Event;
use crate::ids::RemoteId;
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::ProblemKind;

/// What the engine lists, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// The requests since `from` that change something on Hearth or bring a
/// file down (a `read` is a download).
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

/// Where the first request of one of `names` stands in `writes`.
fn first_of(writes: &[String], names: &[&str]) -> Option<usize> {
    writes.iter().position(|r| names.contains(&r.as_str()))
}

/// Tells the engine to look at both sides, then runs to idle.
fn look_at_both(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

// ----- Ruling A: the held-folder principle -----

/// The two kinds of folder held out of sync.
#[derive(Clone, Copy, Debug)]
enum Held {
    /// A plain top folder of home, refused `e2ee_required` under the
    /// person's encryption policy.
    E2eeRequired,
    /// The person's own folder at the place of a share the device never
    /// knew there, listed `mount_place_taken`.
    PlaceTaken,
}

impl Held {
    /// The held folder's name on the device.
    fn folder(self) -> &'static str {
        match self {
            Held::E2eeRequired => "Plain",
            Held::PlaceTaken => "Team",
        }
    }

    /// The kind of the folder's one listing.
    fn kind(self) -> ProblemKind {
        match self {
            Held::E2eeRequired => ProblemKind::E2eeRequired,
            Held::PlaceTaken => ProblemKind::MountPlaceTaken,
        }
    }

    /// Where the folder and what it holds end up on Hearth once freed:
    /// the refused folder at its own name; the person's folder at the name
    /// they moved it to (the share keeps its own place, `Team`).
    fn freed_place(self) -> &'static str {
        match self {
            Held::E2eeRequired => "Plain",
            Held::PlaceTaken => "Mine",
        }
    }

    /// Makes the held folder, holding a file of the person's
    /// (`mine.txt`), and settles: it is listed, alone, and nothing of it
    /// reaches Hearth.
    fn hold(self, w: &mut World, e: &mut Engine<MemStore>) {
        match self {
            Held::E2eeRequired => w.remote.e2ee_required = true,
            Held::PlaceTaken => {
                w.remote
                    .add_mount("team:1", "share", "team:1", "Team", "ada");
                w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
            }
        }
        w.fs.mkdir_all(&[self.folder()]);
        w.fs.write(&[self.folder(), "mine.txt"], b"mine");
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::RemoteHint);
        settle(w, e);
        assert_eq!(listed(e), vec![(self.kind(), self.folder().to_owned())]);
        self.assert_nothing_in_the_mount(w);
        assert!(w.remote.read_path(&[self.folder(), "mine.txt"]).is_none());
    }

    /// Frees the folder: the policy lifts, and home's feed says so; or the
    /// person moves their folder away from the share's place.
    fn free(self, w: &mut World, e: &mut Engine<MemStore>) {
        match self {
            Held::E2eeRequired => {
                w.remote.set_e2ee_policy("off", true);
                e.notify(Event::RemoteHint);
            }
            Held::PlaceTaken => {
                w.fs.rename(&["Team"], &["Mine"]);
                e.notify(Event::FolderChanged(LocalPath::root()));
            }
        }
        settle(w, e);
    }

    /// Nothing of the person's folder went into the share: the share holds
    /// only its own file (no-op for the encryption kind, which has no
    /// mount).
    fn assert_nothing_in_the_mount(self, w: &World) {
        if let Held::PlaceTaken = self {
            let in_share: Vec<String> = w
                .remote
                .files()
                .into_keys()
                .filter(|k| k.starts_with("Team/"))
                .collect();
            assert_eq!(
                in_share,
                vec!["Team/theirs.txt".to_owned()],
                "nothing is uploaded into a mount from a mount_place_taken folder: {:?}",
                w.remote.log
            );
        }
    }
}

/// Ruling A, exactly one listing: the person's folder at a share's place
/// is listed `mount_place_taken` once, as the folder, before and while a
/// move waits on it. The share's root (never on the disk) waits for that
/// folder unlisted, covered by its listing; before, each carried the
/// listing at the same path. Ruling A's points are checked through
/// `listed` too, with no deduplication, so a second listing is seen.
#[test]
fn held_a_a_mount_place_taken_folder_is_listed_once() {
    let held = Held::PlaceTaken;
    let (mut w, mut e, _) = scene(25_403, held, &[]);
    assert_eq!(listed(&e), vec![(held.kind(), "Team".to_owned())]);
    move_in(&mut w, &mut e, held);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(held.kind(), "Team".to_owned())]);
}

/// A home with `a/f.txt` synced (and whatever `more` adds), the held
/// folder of `held`'s kind made and listed. Returns `a/f.txt`'s entry.
fn scene(seed: u64, held: Held, more: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>, RemoteId) {
    let mut files: Vec<(&[&str], &[u8])> = vec![(&["a", "f.txt"], b"f")];
    files.extend_from_slice(more);
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &files);
    let id = w.remote.id_at(&["a", "f.txt"]).expect("synced");
    held.hold(&mut w, &mut e);
    (w, e, id)
}

/// The person moves `a/f.txt` into the held folder.
fn move_in(w: &mut World, e: &mut Engine<MemStore>, held: Held) {
    w.fs.rename(&["a", "f.txt"], &[held.folder(), "f.txt"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[held.folder()])));
}

/// The waiting state of ruling A, checked twice (after the change and
/// after another look at both sides): nothing sent or brought down since
/// `from`, Hearth's old place `a/f.txt` as it was under its own entry, not
/// downloaded again on the device, the file in the held folder, and exactly
/// the folder's one listing.
fn assert_waiting(w: &mut World, e: &mut Engine<MemStore>, held: Held, from: usize, id: &RemoteId) {
    for _ in 0..2 {
        assert_empty(&writes_since(w, from));
        assert_eq!(w.remote.id_at(&["a", "f.txt"]).as_ref(), Some(id));
        assert_eq!(
            w.remote.read_path(&["a", "f.txt"]).as_deref(),
            Some(&b"f"[..]),
            "Hearth's old place is left as it is"
        );
        assert!(!w.fs.exists(&["a", "f.txt"]), "not downloaded again");
        assert_eq!(
            w.fs.read_file(&[held.folder(), "f.txt"]).as_deref(),
            Some(&b"f"[..])
        );
        assert_eq!(
            listed(e),
            vec![(held.kind(), held.folder().to_owned())],
            "the folder's one listing covers what waits on it"
        );
        held.assert_nothing_in_the_mount(w);
        look_at_both(w, e);
    }
}

/// After the folder is freed: the moved file reached the folder's place
/// on Hearth by a move that kept its entry, nothing is listed, the run
/// converged and nothing was lost.
fn assert_freed(w: &World, e: &Engine<MemStore>, held: Held, id: &RemoteId, saved: &[&[u8]]) {
    assert_eq!(
        w.remote.id_at(&[held.freed_place(), "f.txt"]).as_ref(),
        Some(id),
        "moved, the same entry: {:?}",
        w.remote.log
    );
    assert!(w.remote.id_at(&["a", "f.txt"]).is_none());
    assert_eq!(
        w.remote
            .read_path(&[held.freed_place(), "mine.txt"])
            .as_deref(),
        Some(&b"mine"[..])
    );
    held.assert_nothing_in_the_mount(w);
    assert_empty(&listed(e));
    assert_converged(w, e);
    assert_nothing_lost(w, saved);
}

/// Ruling A, point (1), the move: a synced file moved into the held folder
/// waits with it; Hearth's old place is left as it is and not downloaded
/// again, the folder's listing is the only one, nothing is uploaded. Freed,
/// the file goes by an ordinary move that keeps its entry.
fn a_move_waits(seed: u64, held: Held) {
    let (mut w, mut e, id) = scene(seed, held, &[]);
    let from = w.remote.log.len();
    move_in(&mut w, &mut e, held);
    settle(&mut w, &mut e);
    assert_waiting(&mut w, &mut e, held, from, &id);
    let from = w.remote.log.len();
    held.free(&mut w, &mut e);
    let writes = writes_since(&w, from);
    assert_eq!(
        writes.iter().filter(|r| *r == "move").count(),
        1,
        "{writes:?}"
    );
    assert_eq!(
        first_of(&writes, &["delete_file", "delete_folder"]),
        None,
        "{writes:?}"
    );
    assert_freed(&w, &e, held, &id, &[b"f", b"mine"]);
}

/// Ruling A (1) for a top folder refused `e2ee_required`.
#[test]
fn held_a1_a_move_into_an_e2ee_refused_folder_waits_with_it() {
    a_move_waits(25_101, Held::E2eeRequired);
}

/// Ruling A (1) for the person's folder listed `mount_place_taken`.
#[test]
fn held_a1_a_move_into_a_mount_place_taken_folder_waits_with_it() {
    a_move_waits(25_102, Held::PlaceTaken);
}

/// Ruling A, point (2), a parent delete held back by the waiting move: the
/// person moves `a/f.txt` into the held folder and deletes `a`. On Hearth
/// `a` still holds the file, so its delete waits with the move: nothing is
/// deleted, `a` is not listed by itself, nothing is uploaded or brought
/// down. Freed, the move goes first, then the delete of `a`, and the run
/// converges.
fn a_parent_delete_waits(seed: u64, held: Held) {
    let (mut w, mut e, id) = scene(seed, held, &[]);
    let from = w.remote.log.len();
    move_in(&mut w, &mut e, held);
    w.fs.remove(&["a"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["a"]).is_some(), "the delete is held back");
    assert!(!w.fs.exists(&["a"]), "the person's delete stands here");
    assert_waiting(&mut w, &mut e, held, from, &id);
    let from = w.remote.log.len();
    held.free(&mut w, &mut e);
    let writes = writes_since(&w, from);
    let moved = first_of(&writes, &["move"]).expect("the move is sent");
    let deleted = first_of(&writes, &["delete_file", "delete_folder"]).expect("the delete is sent");
    assert!(moved < deleted, "the move goes first: {writes:?}");
    assert!(w.remote.id_at(&["a"]).is_none(), "{writes:?}");
    assert_freed(&w, &e, held, &id, &[b"f", b"mine"]);
}

/// Ruling A (2) for a top folder refused `e2ee_required`.
#[test]
fn held_a2_the_old_parents_delete_waits_behind_a_move_into_an_e2ee_refused_folder() {
    a_parent_delete_waits(25_201, Held::E2eeRequired);
}

/// Ruling A (2) for the person's folder listed `mount_place_taken`.
#[test]
fn held_a2_the_old_parents_delete_waits_behind_a_move_into_a_mount_place_taken_folder() {
    a_parent_delete_waits(25_202, Held::PlaceTaken);
}

/// Ruling A, point (3), Hearth-only items below the old place: as (2),
/// and another device has put `a/web.txt` on Hearth, which this device
/// never held. The folder's listing covers it too: nothing else is listed,
/// nothing is deleted or uploaded, Hearth keeps it. Freed, the move goes
/// first; the held delete of `a`, by the ordinary rows (R21), does not take
/// what the device never held, and the run converges with `a/web.txt` on
/// both sides.
fn a_hearth_only_item_waits(seed: u64, held: Held) {
    let (mut w, mut e, id) = scene(seed, held, &[]);
    let from = w.remote.log.len();
    w.remote.client_write(&["a", "web.txt"], b"web");
    move_in(&mut w, &mut e, held);
    w.fs.remove(&["a"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let waiting = |w: &World, e: &Engine<MemStore>| {
        let writes: Vec<String> = writes_since(w, from)
            .into_iter()
            .filter(|r| r != "read")
            .collect();
        assert_empty(&writes);
        assert_eq!(
            w.remote.read_path(&["a", "web.txt"]).as_deref(),
            Some(&b"web"[..])
        );
        assert_eq!(w.remote.id_at(&["a", "f.txt"]).as_ref(), Some(&id));
        assert!(!w.fs.exists(&["a", "f.txt"]), "not downloaded again");
        assert_eq!(
            listed(e),
            vec![(held.kind(), held.folder().to_owned())],
            "the folder's one listing covers the Hearth-only item"
        );
        held.assert_nothing_in_the_mount(w);
    };
    waiting(&w, &e);
    look_at_both(&mut w, &mut e);
    waiting(&w, &e);
    let from = w.remote.log.len();
    held.free(&mut w, &mut e);
    let writes = writes_since(&w, from);
    let moved = first_of(&writes, &["move"]).expect("the move is sent");
    if let Some(deleted) = first_of(&writes, &["delete_file", "delete_folder"]) {
        assert!(moved < deleted, "the move goes first: {writes:?}");
    }
    assert_eq!(
        w.remote.read_path(&["a", "web.txt"]).as_deref(),
        Some(&b"web"[..]),
        "what the device never held is not deleted"
    );
    assert_eq!(
        w.fs.read_file(&["a", "web.txt"]).as_deref(),
        Some(&b"web"[..])
    );
    assert_freed(&w, &e, held, &id, &[b"f", b"mine", b"web"]);
}

/// Ruling A (3) for a top folder refused `e2ee_required`.
#[test]
fn held_a3_a_hearth_only_item_below_the_old_place_waits_with_an_e2ee_refused_folder() {
    a_hearth_only_item_waits(25_301, Held::E2eeRequired);
}

/// Ruling A (3) for the person's folder listed `mount_place_taken`.
#[test]
fn held_a3_a_hearth_only_item_below_the_old_place_waits_with_a_mount_place_taken_folder() {
    a_hearth_only_item_waits(25_302, Held::PlaceTaken);
}

/// Ruling A, the folder created on Hearth: the refused folder `Plain` is
/// made on Hearth by another client (an encrypted folder made there, while
/// the policy still stands). The device's folder is that folder now: the
/// waiting move goes first, then the held delete of `a`, and the run
/// converges.
#[test]
fn held_a_the_refused_folder_made_on_hearth_releases_the_move_then_the_delete() {
    let held = Held::E2eeRequired;
    let (mut w, mut e, id) = scene(25_401, held, &[]);
    let from = w.remote.log.len();
    move_in(&mut w, &mut e, held);
    w.fs.remove(&["a"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_waiting(&mut w, &mut e, held, from, &id);
    let from = w.remote.log.len();
    w.remote.client_mkdir(&["Plain"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let writes = writes_since(&w, from);
    let moved = first_of(&writes, &["move"]).expect("the move is sent");
    let deleted = first_of(&writes, &["delete_file", "delete_folder"]).expect("the delete is sent");
    assert!(moved < deleted, "the move goes first: {writes:?}");
    assert!(!writes.iter().any(|r| r == "make_folder"), "{writes:?}");
    assert!(w.remote.id_at(&["a"]).is_none(), "{writes:?}");
    assert_freed(&w, &e, held, &id, &[b"f", b"mine"]);
}

/// Ruling A, nothing is ever uploaded into a mount from inside a
/// `mount_place_taken` folder: the person edits the moved file while it
/// waits there, and makes a new one beside it. Nothing goes into the
/// share. The edit is not held (the ruling on seed 14152): it goes onto
/// the file's entry at Hearth's old place, in home, by an upload and
/// nothing else; the new file, which has no entry, waits with the folder.
/// Once the person moves their folder away the file moves with its entry
/// to the folder's new place in home, and the new file goes up there.
#[test]
fn held_a_an_edit_inside_a_mount_place_taken_folder_never_goes_into_the_mount() {
    let held = Held::PlaceTaken;
    let (mut w, mut e, id) = scene(25_402, held, &[]);
    let from = w.remote.log.len();
    move_in(&mut w, &mut e, held);
    settle(&mut w, &mut e);
    w.clock.advance(5_000_000_000);
    w.fs.write(&["Team", "f.txt"], b"edited in the person's folder");
    w.fs.write(&["Team", "new.txt"], b"new in the person's folder");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    let writes = writes_since(&w, from);
    assert!(
        !writes.iter().any(|r| matches!(
            r.as_str(),
            "move" | "delete_file" | "delete_folder" | "create_file" | "make_folder" | "copy"
        )),
        "only the edit is sent: {writes:?}"
    );
    assert_eq!(w.remote.id_at(&["a", "f.txt"]).as_ref(), Some(&id));
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"edited in the person's folder"[..]),
        "the edit goes onto its entry at the old place: {writes:?}"
    );
    assert!(
        !w.remote
            .files()
            .values()
            .any(|v| v == b"new in the person's folder"),
        "the new file waits with the folder"
    );
    assert_eq!(listed(&e), vec![(held.kind(), "Team".to_owned())]);
    held.assert_nothing_in_the_mount(&w);
    held.free(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Mine", "f.txt"]).as_deref(),
        Some(&b"edited in the person's folder"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Mine", "new.txt"]).as_deref(),
        Some(&b"new in the person's folder"[..])
    );
    assert!(w.fs.exists(&["Team", "theirs.txt"]), "the share comes down");
    assert_freed(
        &w,
        &e,
        held,
        &id,
        &[
            b"f",
            b"mine",
            b"edited in the person's folder",
            b"new in the person's folder",
        ],
    );
}

// ----- Ruling B: a removed share folder -----

/// A device that synced home (`files`) and the share `Team` (one file of
/// the share's), whose person then removed the share's folder: it is
/// listed `MountRootMissing` and not synced on this device.
fn removed_share(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    for (p, b) in files {
        w.remote.client_write(p, b);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountRootMissing, "Team".to_owned())]
    );
    (w, e)
}

/// The device and Hearth agree outside the removed share, and the share's
/// folder is not on the device; the share stays listed, alone; the state
/// is consistent.
fn assert_converged_outside_the_share(w: &World, e: &Engine<MemStore>) {
    let remote: BTreeMap<String, Vec<u8>> = w
        .remote
        .files()
        .into_iter()
        .filter(|(k, _)| !k.starts_with("Team/"))
        .collect();
    assert_eq!(w.fs.user_files(), remote, "disk and Hearth differ");
    assert!(
        !w.fs.exists(&["Team"]),
        "nothing is downloaded into the removed share's folder"
    );
    assert_eq!(
        listed(e),
        vec![(ProblemKind::MountRootMissing, "Team".to_owned())]
    );
    let c = check_consistency(e.store()).expect("readable");
    assert!(c.is_empty(), "I11: {c:#?}");
}

/// Ruling B: Hearth moves a home file into the removed share. The device's
/// copy leaves by the ordinary rows (as R21 part 2: Hearth's current file
/// holds the content), the content stays on Hearth in the share, nothing is
/// downloaded into the share's folder, and so it stays after a restart.
#[test]
fn held_b_a_home_file_moved_into_a_removed_share_leaves_the_device() {
    let (mut w, mut e) = removed_share(25_501, &[(&["h.txt"], b"h")]);
    let from = w.remote.log.len();
    w.remote.client_move(&["h.txt"], &["Team", "h.txt"]);
    look_at_both(&mut w, &mut e);
    assert!(!w.fs.exists(&["h.txt"]), "{:?}", &w.remote.log[from..]);
    assert_eq!(
        w.remote.read_path(&["Team", "h.txt"]).as_deref(),
        Some(&b"h"[..])
    );
    assert_empty(&writes_since(&w, from));
    assert_converged_outside_the_share(&w, &e);
    assert_nothing_lost(&w, &[b"h", b"theirs"]);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let from = w.remote.log.len();
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_converged_outside_the_share(&w, &e);
}

/// Ruling B for a folder: Hearth moves home's `d` (a file and a subfolder
/// in it) into the removed share. The device's copies leave by the ordinary
/// rows, Hearth keeps them in the share, and nothing comes down.
#[test]
fn held_b_a_home_folder_moved_into_a_removed_share_leaves_the_device() {
    let (mut w, mut e) = removed_share(
        25_502,
        &[(&["d", "x.txt"], b"x"), (&["d", "sub", "y.txt"], b"y")],
    );
    let from = w.remote.log.len();
    w.remote.client_move(&["d"], &["Team", "d"]);
    look_at_both(&mut w, &mut e);
    assert!(!w.fs.exists(&["d"]), "{:?}", &w.remote.log[from..]);
    assert_eq!(
        w.remote
            .read_path(&["Team", "d", "sub", "y.txt"])
            .as_deref(),
        Some(&b"y"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Team", "d", "x.txt"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_empty(&writes_since(&w, from));
    assert_converged_outside_the_share(&w, &e);
    assert_nothing_lost(&w, &[b"x", b"y", b"theirs"]);
}

/// Ruling B, an edit made before the device learns of the move: the person
/// edits `h.txt` while Hearth moves it into the removed share. The edit goes
/// up as a new file in home (not into the share, not over the moved entry),
/// Hearth's share keeps the old content, and nothing comes down into the
/// share's folder.
#[test]
fn held_b_an_edit_made_before_the_move_is_known_goes_up_new_in_home() {
    let (mut w, mut e) = removed_share(25_503, &[(&["h.txt"], b"h")]);
    let moved = w.remote.id_at(&["h.txt"]).expect("synced");
    w.clock.advance(5_000_000_000);
    w.fs.write(&["h.txt"], b"edited here");
    w.remote.client_move(&["h.txt"], &["Team", "h.txt"]);
    let from = w.remote.log.len();
    look_at_both(&mut w, &mut e);
    let fresh = w.remote.id_at(&["h.txt"]).expect("the edit goes up");
    assert_ne!(fresh, moved, "a new file, not the moved entry");
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"edited here"[..]),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["Team", "h.txt"]).as_deref(),
        Some(&b"h"[..]),
        "the share keeps the old content"
    );
    assert_eq!(
        w.fs.read_file(&["h.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert!(
        !w.remote.log[from..].iter().any(|r| r == "read"),
        "nothing comes down: {:?}",
        &w.remote.log[from..]
    );
    assert_converged_outside_the_share(&w, &e);
    assert_nothing_lost(&w, &[b"h", b"edited here", b"theirs"]);
}

/// The lead's ruling on seed 46119, in a world contract (o) allows (a
/// mount never arrives at a name a home entry holds, but a case twin can,
/// and a case-insensitive volume holds one of the two: R42's clash): the
/// share `Team` waits as `name_clash` beside home's `team` and is not
/// synced on this device. The web moves a home file into it while the
/// device holds an edit of it not yet sent: the edit goes up as new in
/// home at its place on the device, Hearth's moved copy in the share is
/// left as it is, and nothing is lost. The review's scene (2026-12-04,
/// finding 3); it fails with `root_held_off` off.
#[test]
fn ruling_46119_an_unsent_edit_moved_into_a_share_held_off_by_a_case_twin_goes_up_in_home() {
    let (mut w, mut e) = synced(
        46_303,
        VolumeRules::MACOS,
        &[(&["h.txt"], b"synced"), (&["team"], b"a file of home")],
    );
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(
        listed(&e).iter().any(|(k, _)| *k == ProblemKind::NameClash),
        "the share waits as a name clash: {:?}",
        listed(&e)
    );
    w.fs.write(&["h.txt"], b"edited here");
    w.remote.client_move(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["h.txt"]).as_deref(),
        Some(&b"edited here"[..]),
        "the edit goes up as new in home: {:?}",
        listed(&e)
    );
    assert_eq!(
        w.remote.read_path(&["Team", "h.txt"]).as_deref(),
        Some(&b"synced"[..]),
        "Hearth's moved copy is left as it is"
    );
    assert_eq!(
        w.fs.read_file(&["h.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_nothing_lost(&w, &[b"synced", b"edited here"]);
}

/// Review 2026-12-04, finding 1: the person moves a file out of a share
/// into home, then removes the share's folder, before the engine has sent
/// anything. That move is the person's (E58's cross-mount move: the file
/// goes up at its new place), not Hearth's move into a removed share
/// (ruling B): the file stays in home on the device and reaches Hearth
/// there, and the share's copy is left as it is. Before, ruling B's split
/// took it for Hearth's move and removed it from home on the device.
#[test]
fn rv6_a_file_moved_out_of_a_share_whose_folder_is_then_removed_stays_in_home() {
    let (mut w, mut e) = setup(46_301, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["Team", "keep.txt"], b"keep");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["Team", "theirs.txt"], &["mine.txt"]);
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["mine.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.remote.read_path(&["mine.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..]),
        "the share's copy is left as it is while its folder is removed"
    );
    assert_nothing_lost(&w, &[b"theirs", b"keep"]);
}

/// The same, with the engine reading the move a few steps before the
/// share's folder is removed (the upload not yet run).
#[test]
fn rv6_a_move_out_of_a_share_read_before_its_folder_is_removed_stays_in_home() {
    let (mut w, mut e) = setup(46_302, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["Team", "keep.txt"], b"keep");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["Team", "theirs.txt"], &["mine.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    for _ in 0..3 {
        let _ = step_or_wake(&mut w, &mut e);
    }
    w.fs.remove(&["Team"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["mine.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.remote.read_path(&["mine.txt"]).as_deref(),
        Some(&b"theirs"[..]),
        "the file is on Hearth, in home"
    );
    assert_nothing_lost(&w, &[b"theirs", b"keep"]);
}
/// The lead's ruling on seed 14152 (the 46119 principle wins over the
/// held-folder principle): offline, the device edits `d2/n2` and moves
/// `d2` into its own new folder `n5`; Hearth then moves the share `Team`
/// onto `n5` (an admin's mount move). The mount waits on the person's
/// folder, which holds the place, and stays listed; but the unsent edit
/// inside it never waits on the device only: holds keep names and moves,
/// never unsent content. The edit goes onto the entry it was synced from,
/// `d2/n2`, where Hearth still holds its base; only the move of `d2`
/// stays held, and the share's entries are left as they are.
#[test]
fn ruling_14152_an_unsent_edit_in_a_folder_a_mount_arrives_on_goes_up_in_home() {
    let (mut w, mut e) = setup(14_152, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["d2", "n2"], b"n2 synced");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.write(&["d2", "n2"], b"n2 edited here");
    w.fs.mkdir_all(&["n5"]);
    w.fs.rename(&["d2"], &["n5", "d2"]);
    w.remote.mount_mut("team:1").path = "n5".into();
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let files = w.remote.files();
    assert_eq!(
        w.remote.read_path(&["d2", "n2"]).as_deref(),
        Some(&b"n2 edited here"[..]),
        "the edit goes onto the entry it was synced from: {files:?} {:?}",
        listed(&e)
    );
    assert!(
        !files.keys().any(|p| p.starts_with("Team")),
        "no home folder Team, no new name: {files:?}"
    );
    assert_eq!(
        w.remote.read_path(&["n5", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.fs.read_file(&["n5", "d2", "n2"]).as_deref(),
        Some(&b"n2 edited here"[..]),
        "the device's file stays where the person put it"
    );
    assert_nothing_lost(&w, &[b"theirs", b"n2 synced", b"n2 edited here"]);
}

/// The lead's ruling on seed 14152 (no exception for `mount_place_taken`;
/// a folder refused `e2ee_required` is contract (p)'s, where an edit
/// waits with the move, `p_e2ee_required::re2ee_an_edit_while_waiting_leaves_the_old_place`):
/// the person moves `a/f.txt` into the held folder and edits it there. The move waits with the folder, listed
/// once; the edit goes onto Hearth's `a/f.txt`, the entry it was synced
/// from, which stays at its place.
#[test]
fn ruling_14152_an_edit_inside_a_held_folder_goes_onto_its_entry() {
    let (seed, held) = (14_154, Held::PlaceTaken);
    let (mut w, mut e, id) = scene(seed, held, &[]);
    move_in(&mut w, &mut e, held);
    w.fs.write(&[held.folder(), "f.txt"], b"f edited here");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[held.folder()])));
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.id_at(&["a", "f.txt"]).as_ref(),
        Some(&id),
        "{held:?}"
    );
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..]),
        "{held:?}: the edit is not held: {:?}",
        listed(&e)
    );
    assert_eq!(
        listed(&e),
        vec![(held.kind(), held.folder().to_owned())],
        "{held:?}"
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"f", b"f edited here"]);
}

/// A home with `a/f.txt` and `b/c/g.txt` synced and the held folder of
/// `held`'s kind listed; the person then moves `b/c/g.txt` into the held
/// folder and edits it there. Returns `b/c/g.txt`'s entry.
fn an_edit_moved_into_the_hold(seed: u64, held: Held) -> (World, Engine<MemStore>, RemoteId) {
    let (mut w, e, _) = scene(seed, held, &[(&["b", "c", "g.txt"], b"g")]);
    let id = w.remote.id_at(&["b", "c", "g.txt"]).expect("synced");
    w.fs.rename(&["b", "c", "g.txt"], &[held.folder(), "g.txt"]);
    w.fs.write(&[held.folder(), "g.txt"], b"g edited here");
    (w, e, id)
}

/// Tells the engine of the move of `b/c/g.txt` into the held folder and
/// of Hearth's news, and settles twice (the second look changes nothing).
fn see_the_move_and_hearth(w: &mut World, e: &mut Engine<MemStore>, held: Held) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["b", "c"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[held.folder()])));
    e.notify(Event::RemoteHint);
    settle(w, e);
    look_at_both(w, e);
}

/// Ruling A, the entry changed: the person moved `b/c/g.txt` into the held
/// folder and edited it, and the web edited Hearth's `b/c/g.txt` too. The
/// two versions meet as anywhere (A): Hearth's comes down at the file's
/// place on the device, and the device's becomes the ordinary conflict
/// copy, which goes up beside the entry, in `b/c`, never waiting in the
/// held folder. Only the moves stay held; the folder's listing is the
/// only one.
#[test]
fn ruling_a_an_edit_inside_a_held_folder_of_an_entry_hearth_changed_is_a_conflict_copy_beside_it() {
    let (seed, held) = (14_156, Held::PlaceTaken);
    let (mut w, mut e, id) = an_edit_moved_into_the_hold(seed, held);
    w.remote.client_write(&["b", "c", "g.txt"], b"g by the web");
    see_the_move_and_hearth(&mut w, &mut e, held);
    assert_eq!(
        w.remote.id_at(&["b", "c", "g.txt"]).as_ref(),
        Some(&id),
        "{held:?}"
    );
    assert_eq!(
        w.remote.read_path(&["b", "c", "g.txt"]).as_deref(),
        Some(&b"g by the web"[..]),
        "{held:?}"
    );
    let copies: Vec<String> = w
        .remote
        .files()
        .into_iter()
        .filter(|(_, v)| v == b"g edited here")
        .map(|(k, _)| k)
        .collect();
    assert_eq!(copies.len(), 1, "{held:?}: {copies:?} {:?}", listed(&e));
    assert!(
        copies[0].starts_with("b/c/g (conflict "),
        "{held:?}: the copy stands beside the entry: {copies:?}"
    );
    assert_eq!(
        w.fs.read_file(&[held.folder(), "g.txt"]).as_deref(),
        Some(&b"g by the web"[..]),
        "{held:?}"
    );
    assert_eq!(
        listed(&e),
        vec![(held.kind(), held.folder().to_owned())],
        "{held:?}"
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"g", b"g edited here", b"g by the web"]);
}

/// Ruling A, the entry deleted: the web deleted Hearth's `b/c/g.txt`
/// while the person moved the file into the held folder and edited it.
/// The edit goes up as new at its last synced place, `b/c/g.txt`; only
/// the move stays held.
#[test]
fn ruling_a_an_edit_inside_a_held_folder_of_an_entry_hearth_deleted_goes_up_at_its_last_place() {
    let (seed, held) = (14_158, Held::PlaceTaken);
    let (mut w, mut e, id) = an_edit_moved_into_the_hold(seed, held);
    w.remote.client_delete(&["b", "c", "g.txt"]);
    see_the_move_and_hearth(&mut w, &mut e, held);
    assert_eq!(
        w.remote.read_path(&["b", "c", "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "{held:?}: {:?}",
        listed(&e)
    );
    assert_ne!(
        w.remote.id_at(&["b", "c", "g.txt"]).as_ref(),
        Some(&id),
        "{held:?}: a new entry"
    );
    assert_eq!(
        w.fs.read_file(&[held.folder(), "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "{held:?}"
    );
    assert_eq!(
        listed(&e),
        vec![(held.kind(), held.folder().to_owned())],
        "{held:?}"
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"g", b"g edited here"]);
}

/// Ruling B.2 behind a hold: the web deleted the folder `b/c`, the last
/// synced place of the file the person moved into the held folder and
/// edited. The folder is made new on Hearth under the same name for the
/// edit, which goes up in it; the device keeps its (empty) folder, and
/// only the move stays held.
#[test]
fn ruling_b2_the_last_synced_folder_of_a_held_edit_is_made_again_for_it() {
    let (seed, held) = (28_214, Held::PlaceTaken);
    let (mut w, mut e, _) = an_edit_moved_into_the_hold(seed, held);
    let folder = w.remote.id_at(&["b", "c"]).expect("synced");
    w.remote.client_delete(&["b", "c"]);
    see_the_move_and_hearth(&mut w, &mut e, held);
    assert_eq!(
        w.remote.read_path(&["b", "c", "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "{held:?}: {:?}",
        listed(&e)
    );
    assert_ne!(
        w.remote.id_at(&["b", "c"]).as_ref(),
        Some(&folder),
        "{held:?}: a new folder of the same name"
    );
    assert!(w.fs.exists(&["b", "c"]), "{held:?}");
    assert_eq!(
        w.fs.read_file(&[held.folder(), "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "{held:?}"
    );
    assert_eq!(
        listed(&e),
        vec![(held.kind(), held.folder().to_owned())],
        "{held:?}"
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"g", b"g edited here"]);
}

/// Ruling B.2 with no hold: the web deleted the folder `n2` while the
/// device held an unsent edit of `n2/n3`. The edit goes up as new at its
/// last synced path, in a folder `n2` made new in home (the ordinary rows
/// B and F), and the unchanged file beside it leaves the device.
#[test]
fn ruling_b2_an_unsent_edit_in_a_folder_hearth_deleted_goes_up_in_a_new_folder_of_its_name() {
    let (mut w, mut e) = synced(
        28_212,
        VolumeRules::LINUX,
        &[(&["n2", "n3"], b"n3 synced"), (&["n2", "keep"], b"kept")],
    );
    let folder = w.remote.id_at(&["n2"]).expect("synced");
    w.fs.write(&["n2", "n3"], b"n3 edited here");
    w.remote.client_delete(&["n2"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n2"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..])
    );
    assert_ne!(w.remote.id_at(&["n2"]).as_ref(), Some(&folder));
    assert!(w.remote.read_path(&["n2", "keep"]).is_none());
    assert!(!w.fs.exists(&["n2", "keep"]));
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"n3 synced", b"n3 edited here", b"kept"]);
}

/// The 28211 scene up to the web's move: home's `n2` holds `n3` and
/// `keep`, synced; the person's own folder `Club` holds the place where a
/// share then arrives, so the share waits for a place, listed
/// `mount_place_taken`; the device edits `n2/n3` and has not sent it.
fn a_share_waiting_for_a_place(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::LINUX,
        &[(&["n2", "n3"], b"n3 synced"), (&["n2", "keep"], b"kept")],
    );
    w.fs.mkdir_all(&["Club"]);
    w.fs.write(&["Club", "mine.txt"], b"mine");
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "theirs.txt"], b"theirs");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "Club".to_owned())]
    );
    w.fs.write(&["n2", "n3"], b"n3 edited here");
    (w, e)
}

/// What the share `Club` holds on Hearth, by path.
fn in_club(w: &World) -> BTreeMap<String, Vec<u8>> {
    w.remote
        .files()
        .into_iter()
        .filter(|(k, _)| k.starts_with("Club/"))
        .collect()
}

/// The lead's ruling on seed 28211 (B.1): the web moves home's folder
/// `n2` into the share `Club`, which on this device waits for a place (the
/// person's own folder holds it), while the device holds an unsent edit of
/// `n2/n3`. The share is not synced here, so the edit never follows its
/// entry into it: it goes up as new in home at its last synced path, in a
/// folder `n2` made new in home under the same name. Nothing is written
/// into the share, the folder's listing is the only one, and nothing is
/// lost.
#[test]
fn ruling_28211_an_unsent_edit_moved_into_a_share_waiting_for_a_place_goes_up_in_home() {
    let (mut w, mut e) = a_share_waiting_for_a_place(28_211);
    w.remote.client_move(&["n2"], &["Club", "n2"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n2"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..]),
        "the edit goes up as new in home: {:?}",
        listed(&e)
    );
    let club: Vec<(String, Vec<u8>)> = in_club(&w).into_iter().collect();
    assert_eq!(
        club,
        vec![
            ("Club/n2/keep".to_owned(), b"kept".to_vec()),
            ("Club/n2/n3".to_owned(), b"n3 synced".to_vec()),
            ("Club/theirs.txt".to_owned(), b"theirs".to_vec()),
        ],
        "nothing is written into the share"
    );
    assert_eq!(
        w.fs.read_file(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Club", "mine.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "Club".to_owned())]
    );
    assert_nothing_lost(&w, &[b"n3 synced", b"n3 edited here", b"kept", b"mine"]);
}

/// Ruling B.3, the right to create: the same scene with a home the device
/// may not add to. The row that would carry the edit (new in home) is the
/// ordinary refused write: the file stays untouched where it is and is
/// listed itself, read-only; nothing is sent, and nothing is written into
/// the share.
#[test]
fn ruling_b3_an_unsent_edit_that_may_not_go_up_new_in_home_is_listed_itself() {
    let (mut w, mut e) = a_share_waiting_for_a_place(28_215);
    w.remote.home_mut().perms = 31 & !4;
    w.remote.client_move(&["n2"], &["Club", "n2"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n2"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..]),
        "untouched where it is"
    );
    assert!(
        listed(&e).contains(&(ProblemKind::ReadOnly, "n2/n3".to_owned())),
        "listed itself: {:?}",
        listed(&e)
    );
    assert!(w.remote.read_path(&["n2", "n3"]).is_none());
    assert_eq!(
        in_club(&w).get("Club/n2/n3").map(Vec::as_slice),
        Some(&b"n3 synced"[..]),
        "nothing is written into the share"
    );
    assert_nothing_lost(&w, &[b"n3 synced", b"n3 edited here", b"kept", b"mine"]);
}

/// Ruling B.3, the right to update: the person moves `a/f.txt` into the
/// held folder and edits it, in a home whose files the device may not
/// change. That is 3.5's permission row, as anywhere: Hearth's version
/// comes back at the file's name and the edit is kept as a conflict copy
/// beside it; the edit never waits unlisted behind the folder's listing.
/// Hearth's entry is as it was, and the copy, a new file the home may
/// take, goes up beside the entry, so nothing of it is left to list.
#[test]
fn ruling_b3_an_edit_inside_a_held_folder_that_may_not_be_sent_is_kept_as_a_conflict_copy() {
    let (seed, held) = (28_217, Held::PlaceTaken);
    let (mut w, mut e, id) = scene(seed, held, &[]);
    w.remote.home_mut().perms = 31 & !2;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    move_in(&mut w, &mut e, held);
    w.fs.write(&[held.folder(), "f.txt"], b"f edited here");
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.id_at(&["a", "f.txt"]).as_ref(),
        Some(&id),
        "{held:?}"
    );
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f"[..]),
        "{held:?}"
    );
    assert_eq!(
        w.fs.read_file(&[held.folder(), "f.txt"]).as_deref(),
        Some(&b"f"[..]),
        "{held:?}: Hearth's version is restored at the name"
    );
    let copies: Vec<String> =
        w.fs.user_files()
            .into_iter()
            .filter(|(_, v)| v == b"f edited here")
            .map(|(k, _)| k)
            .collect();
    assert_eq!(copies.len(), 1, "{held:?}: {copies:?}");
    assert!(
        copies[0].starts_with(&format!("{}/f (conflict ", held.folder())),
        "{held:?}: the edit is kept beside it: {copies:?}"
    );
    let sent: Vec<String> = w
        .remote
        .files()
        .into_iter()
        .filter(|(_, v)| v == b"f edited here")
        .map(|(k, _)| k)
        .collect();
    assert_eq!(sent.len(), 1, "{held:?}: {sent:?} {:?}", listed(&e));
    assert!(
        !w.fs.exists(&["a", "f.txt"]),
        "{held:?}: nothing comes down at the old place"
    );
    assert!(
        sent[0].starts_with("a/f (conflict "),
        "{held:?}: the copy goes up beside the entry: {sent:?}"
    );
    assert!(
        listed(&e).contains(&(held.kind(), held.folder().to_owned())),
        "{held:?}: {:?}",
        listed(&e)
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"f", b"f edited here"]);
}

/// Ruling B.4: a file the person made inside the folder the web then
/// moved into the waiting share has no entry on Hearth. It goes up as new
/// in home at its path, in the folder `n2` made new in home; it does not
/// wait for the share, and nothing is written into the share.
#[test]
fn ruling_b4_a_file_made_in_a_folder_moved_into_a_share_waiting_for_a_place_goes_up_in_home() {
    let (mut w, mut e) = a_share_waiting_for_a_place(28_218);
    w.fs.write(&["n2", "made.txt"], b"made here");
    w.remote.client_move(&["n2"], &["Club", "n2"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n2"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["n2", "made.txt"]).as_deref(),
        Some(&b"made here"[..]),
        "{:?}",
        listed(&e)
    );
    assert_eq!(
        w.remote.read_path(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..])
    );
    let club: Vec<String> = in_club(&w).into_keys().collect();
    assert_eq!(
        club,
        vec!["Club/n2/keep", "Club/n2/n3", "Club/theirs.txt"],
        "nothing is written into the share"
    );
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "Club".to_owned())]
    );
    assert_nothing_lost(
        &w,
        &[
            b"n3 synced",
            b"n3 edited here",
            b"kept",
            b"mine",
            b"made here",
        ],
    );
}

/// Ruling B.5: the folder of the edit's last synced path must be made new
/// in home, and the web has put a file at that name meanwhile. The plan's
/// ordinary row for a new local folder against a file of its name on
/// Hearth applies, with no rule of its own (as
/// `cells::create_local_folder_against_remote_file_the_folder_keeps_the_name`):
/// the folder keeps the name, with the edit in it, Hearth's file becomes
/// the conflict copy, and nothing is written into the share.
#[test]
fn ruling_b5_a_file_at_the_name_of_the_folder_to_make_again_meets_the_ordinary_clash_rule() {
    let (mut w, mut e) = a_share_waiting_for_a_place(28_219);
    w.remote.client_move(&["n2"], &["Club", "n2"]);
    w.remote.client_write(&["n2"], b"the web's file");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["n2"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..]),
        "the folder keeps the name: {:?}",
        listed(&e)
    );
    let copies: Vec<(String, Vec<u8>)> = conflict_copies(&w).into_iter().collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(
        copies[0].0.starts_with("n2 (conflict ") && copies[0].1 == b"the web's file",
        "Hearth's file becomes the conflict copy: {copies:?}"
    );
    let club: Vec<String> = in_club(&w).into_keys().collect();
    assert_eq!(
        club,
        vec!["Club/n2/keep", "Club/n2/n3", "Club/theirs.txt"],
        "nothing is written into the share"
    );
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "Club".to_owned())]
    );
    assert_nothing_lost(
        &w,
        &[
            b"n3 synced",
            b"n3 edited here",
            b"kept",
            b"mine",
            b"the web's file",
        ],
    );
}

/// Ruling B.6: the file the person moved into the held folder and edited
/// is held by another program against reading. That is the ordinary
/// in-use row: the file is listed `in_use` itself, beside the folder's
/// listing, never an unlisted wait behind it; once it is free its edit
/// goes onto its entry and only the folder's listing is left.
#[test]
fn ruling_b6_a_file_in_use_inside_a_held_folder_is_listed_in_use_itself() {
    let (seed, held) = (28_221, Held::PlaceTaken);
    let (mut w, mut e, id) = scene(seed, held, &[]);
    w.fs.rename(&["a", "f.txt"], &[held.folder(), "f.txt"]);
    w.fs.write(&[held.folder(), "f.txt"], b"f edited here");
    w.fs.locked
        .push(LocalPath::from_strs(&[held.folder(), "f.txt"]));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[held.folder()])));
    settle(&mut w, &mut e);
    let mut l = listed(&e);
    l.sort_by_key(|x| x.1.clone());
    assert_eq!(
        l,
        vec![
            (held.kind(), held.folder().to_owned()),
            (ProblemKind::InUse, format!("{}/f.txt", held.folder())),
        ],
        "{held:?}"
    );
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f"[..]),
        "{held:?}"
    );
    w.fs.locked.clear();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[held.folder()])));
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.id_at(&["a", "f.txt"]).as_ref(),
        Some(&id),
        "{held:?}"
    );
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..]),
        "{held:?}: {:?}",
        listed(&e)
    );
    assert_eq!(
        listed(&e),
        vec![(held.kind(), held.folder().to_owned())],
        "{held:?}"
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"f", b"f edited here"]);
}

/// Ruling A below the held folder: the person moves `a/f.txt` into a new
/// folder inside their own folder `Team`, which stands at a share's place,
/// and edits it. Whether `Team` was listed before the move (`true`) or all
/// of it is found in one look, the listing coming after the file was first
/// planned (`false`: the file waits for the topmost folder not on Hearth,
/// so that folder's listing wakes it), the edit goes onto its entry at
/// `a/f.txt` and only the move waits, under the folder's one listing.
#[test]
fn ruling_a_an_edit_moved_below_a_held_folder_goes_onto_its_entry() {
    let held = Held::PlaceTaken;
    for (seed, listed_first) in [(14_159, true), (14_160, false)] {
        let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
        let id = w.remote.id_at(&["a", "f.txt"]).expect("synced");
        if listed_first {
            held.hold(&mut w, &mut e);
        } else {
            w.remote
                .add_mount("team:1", "share", "team:1", "Team", "ada");
            w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
            w.fs.mkdir_all(&["Team"]);
            w.fs.write(&["Team", "mine.txt"], b"mine");
        }
        w.fs.mkdir_all(&["Team", "sub"]);
        w.fs.rename(&["a", "f.txt"], &["Team", "sub", "f.txt"]);
        w.fs.write(&["Team", "sub", "f.txt"], b"f edited here");
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        look_at_both(&mut w, &mut e);
        assert_eq!(
            w.remote.id_at(&["a", "f.txt"]).as_ref(),
            Some(&id),
            "{listed_first}"
        );
        assert_eq!(
            w.remote.read_path(&["a", "f.txt"]).as_deref(),
            Some(&b"f edited here"[..]),
            "{listed_first}: {:?}",
            listed(&e)
        );
        assert_eq!(
            w.fs.read_file(&["Team", "sub", "f.txt"]).as_deref(),
            Some(&b"f edited here"[..]),
            "{listed_first}"
        );
        assert_eq!(
            listed(&e),
            vec![(held.kind(), "Team".to_owned())],
            "{listed_first}"
        );
        held.assert_nothing_in_the_mount(&w);
        assert_nothing_lost(&w, &[b"f", b"f edited here", b"mine", b"theirs"]);
    }
}

/// A share `Team` whose synced file `n2` the person replaces on the device
/// by a folder `n2` holding `in.txt`, the share giving the rights `perms`
/// (never DELETE). Settled after the change and after another look at
/// both sides; returns where the requests since the change begin.
fn a_folder_replaces_a_file_in_a_share(seed: u64, perms: u32) -> (World, Engine<MemStore>, usize) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "n2"], b"n2 file");
    settle(&mut w, &mut e);
    w.remote.mount_mut("team:1").perms = perms;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.remove(&["Team", "n2"]);
    w.fs.mkdir_all(&["Team", "n2"]);
    w.fs.write(&["Team", "n2", "in.txt"], b"inside");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    (w, e, from)
}

/// The lead's ruling on seed 21452: a retype is a delete of the base node
/// plus a create at the same name (plan 3.5), and the rows for each apply.
/// The share refuses the delete of Hearth's file, so the read-only delete
/// row brings the file down again under its name; the person's new folder
/// then meets the name-clash rule: it is renamed on the device to a
/// conflict copy's name and made on Hearth under that name with what is
/// in it (the share gives CREATE). Nothing the rights refuse is sent, and
/// Hearth's file is never moved.
#[test]
fn ruling_21452_a_folder_put_in_place_of_a_file_it_may_not_delete_steps_aside() {
    let (w, e, from) = a_folder_replaces_a_file_in_a_share(21_452, 1 | 4);
    assert_eq!(
        writes_since(&w, from),
        vec!["read", "make_folder", "create_file"]
    );
    let hearth: Vec<(String, Vec<u8>)> = w.remote.files().into_iter().collect();
    assert_eq!(hearth.len(), 2, "{hearth:?}");
    assert_eq!(hearth[0], ("Team/n2".to_owned(), b"n2 file".to_vec()));
    assert!(
        hearth[1].0.starts_with("Team/n2 (conflict ")
            && hearth[1].0.ends_with("/in.txt")
            && hearth[1].1 == b"inside",
        "{hearth:?}"
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"n2 file", b"inside"]);
}

/// The same where the share gives no CREATE either: nothing is sent or
/// brought down. The person's folder stays on the device untouched, at
/// its name, with what is in it, each listed read-only
/// (`read_only_create`); Hearth's file is untouched and waits for its
/// name, listed `name_clash`, while the folder holds it.
#[test]
fn ruling_21452_without_the_right_to_create_the_folder_stays_on_the_device_listed() {
    let (w, e, from) = a_folder_replaces_a_file_in_a_share(21_453, 1);
    assert_empty(&writes_since(&w, from));
    let hearth: Vec<(String, Vec<u8>)> = w.remote.files().into_iter().collect();
    assert_eq!(hearth, vec![("Team/n2".to_owned(), b"n2 file".to_vec())]);
    let disk: Vec<(String, Vec<u8>)> = w.fs.user_files().into_iter().collect();
    assert_eq!(
        disk,
        vec![("Team/n2/in.txt".to_owned(), b"inside".to_vec())]
    );
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::NameClash, "Team/n2".to_owned()),
            (ProblemKind::ReadOnly, "Team/n2".to_owned()),
            (ProblemKind::ReadOnly, "Team/n2/in.txt".to_owned()),
        ]
    );
    assert_nothing_lost(&w, &[b"n2 file", b"inside"]);
}

/// The independent re-review of f9904aa (review-core7, the reviewer's
/// scene): the person moves `b/c/g.txt` into the held folder and edits it;
/// the web deletes `b/c/g.txt` and writes a new file at that name (other
/// content, or the very same as before). Row B sends the edit up as new
/// at its last synced folder, where the name is now Hearth's other
/// file's: two creations of one name, so Hearth's keeps the name and the
/// device's file steps aside, once, under a conflict copy's name, and
/// goes up under that name. Before, the upload kept aiming at the base's
/// name: the file was renamed again every pass, without end, and the edit
/// never reached Hearth.
#[test]
fn rv7_q3_a_held_edit_whose_entry_was_deleted_and_replaced_by_a_new_file() {
    let held = Held::PlaceTaken;
    for (seed, theirs) in [(14_161, &b"g by the web"[..]), (14_162, &b"g"[..])] {
        let (mut w, mut e, id) = an_edit_moved_into_the_hold(seed, held);
        w.remote.client_delete(&["b", "c", "g.txt"]);
        w.remote.client_write(&["b", "c", "g.txt"], theirs);
        see_the_move_and_hearth(&mut w, &mut e, held);
        assert_ne!(w.remote.id_at(&["b", "c", "g.txt"]).as_ref(), Some(&id));
        assert_eq!(
            w.remote.read_path(&["b", "c", "g.txt"]).as_deref(),
            Some(theirs),
            "Hearth's new file keeps the name"
        );
        let sent: Vec<String> = w
            .remote
            .files()
            .into_iter()
            .filter(|(_, v)| v == b"g edited here")
            .map(|(k, _)| k)
            .collect();
        assert_eq!(sent.len(), 1, "{sent:?} {:?}", listed(&e));
        assert!(
            sent[0].starts_with("b/c/g (conflict ") && sent[0].matches("(conflict").count() == 1,
            "one conflict copy, at the last synced folder: {sent:?}"
        );
        let here: Vec<String> =
            w.fs.user_files()
                .into_iter()
                .filter(|(_, v)| v == b"g edited here")
                .map(|(k, _)| k)
                .collect();
        assert_eq!(
            here,
            vec![sent[0].replacen("b/c/", "Team/", 1)],
            "renamed once, inside the held folder"
        );
        assert_eq!(
            w.fs.read_file(&["b", "c", "g.txt"]).as_deref(),
            Some(theirs),
            "Hearth's new file comes down"
        );
        assert_eq!(listed(&e), vec![(held.kind(), "Team".to_owned())]);
        held.assert_nothing_in_the_mount(&w);
        assert_nothing_lost(&w, &[b"g", b"g edited here", theirs]);
    }
}

/// A device that synced the share `Team` (one file of the share's, the
/// share giving `perms`); the person then makes a folder `p2`, and Hearth
/// moves the share to the place `p2` (an admin's mount move). Returns
/// where the requests since then begin; nothing is told to the engine yet.
fn a_share_moved_onto_the_persons_folder(
    seed: u64,
    perms: u32,
) -> (World, Engine<MemStore>, usize) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.mount_mut("team:1").perms = perms;
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.fs.mkdir_all(&["p2"]);
    w.remote.mount_mut("team:1").path = "p2".into();
    (w, e, from)
}

/// The simulator's seeds 21031 and 21045 (the rulings on E49 and E62,
/// for a mount that moved to the place instead of arriving there): the
/// person's empty folder at the place is taken as the mount's. It is
/// removed, the mount's own folder moves to the place, and nothing is
/// sent or listed. Before, the folder was sent as a new folder of home,
/// refused twice (409 `exists`), and listed `refused`, the share's folder
/// `name_clash`.
#[test]
fn seed_21031_an_empty_folder_where_a_share_is_moved_to_becomes_the_shares_place() {
    let (mut w, mut e, from) = a_share_moved_onto_the_persons_folder(21_031, 1);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_empty(&listed(&e));
    assert_eq!(
        w.fs.read_file(&["p2", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert!(!w.fs.exists(&["Team"]));
    assert_converged(&w, &e);
}

/// The same with a file of the person's in the folder: it stays as it
/// is, listed `mount_place_taken`, alone; nothing is sent, and the share's
/// folder stays where it was until the person moves theirs away, when it
/// moves to its place and the person's folder goes up in home.
#[test]
fn seed_21031_a_folder_with_a_file_where_a_share_is_moved_to_is_listed_and_sends_nothing() {
    let (mut w, mut e, from) = a_share_moved_onto_the_persons_folder(21_032, 1);
    w.fs.write(&["p2", "mine.txt"], b"mine");
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::Refused, "Team".to_owned()),
            (ProblemKind::MountPlaceTaken, "p2".to_owned())
        ]
    );
    assert_eq!(
        w.fs.read_file(&["p2", "mine.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    w.fs.rename(&["p2"], &["Mine"]);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Mine", "mine.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
    assert_eq!(
        w.fs.read_file(&["p2", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_converged(&w, &e);
}

/// The same where a file arrives in the empty folder between the look and
/// the removal: the removal fails on a folder that is not empty, the file
/// survives, and the folder then counts as one with content.
#[test]
fn seed_21031_a_file_arriving_in_the_empty_folder_before_its_removal_survives() {
    let (mut w, mut e, from) = a_share_moved_onto_the_persons_folder(21_033, 1);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let under_way = |e: &Engine<MemStore>| {
        e.observe()
            .expect("observable")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::RemoveLocalFolder)
    };
    let mut steps = 0;
    while !under_way(&e) {
        step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the removal is never planned");
    }
    w.fs.write(&["p2", "late.txt"], b"late");
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(
        w.fs.read_file(&["p2", "late.txt"]).as_deref(),
        Some(&b"late"[..])
    );
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::Refused, "Team".to_owned()),
            (ProblemKind::MountPlaceTaken, "p2".to_owned())
        ]
    );
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
}

/// The same where the share's folder at its old place holds an unsent
/// edit when it is moved: the folder moves to the place with the edit,
/// which goes up into the share at its entry.
#[test]
fn seed_21031_the_shares_folder_moves_to_its_place_with_an_unsent_edit() {
    let (mut w, mut e, _) = a_share_moved_onto_the_persons_folder(21_034, 31);
    w.fs.write(&["Team", "theirs.txt"], b"edited here");
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.fs.read_file(&["p2", "theirs.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_eq!(
        w.remote.read_path(&["p2", "theirs.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert!(!w.fs.exists(&["Team"]));
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"theirs", b"edited here"]);
}

/// The lead's ruling of 2026-12-04: Hearth deleted the edited file's
/// folder and a mount then holds that folder's name. Row B makes the file
/// and its folder new items of the person's; the folder at the mount's
/// place stays on the device with what is in it, listed
/// `mount_place_taken`, and nothing is sent, least of all into the mount
/// (I3). The unedited rest of the folder leaves by the ordinary rows.
/// B.2 ("made new in home") does not reach a name a mount holds.
#[test]
fn ruling_a_mount_on_the_name_of_a_deleted_folder_with_an_edit_sends_nothing() {
    let (mut w, mut e) = setup(31_001, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["n5", "f"], b"f");
    w.remote.client_write(&["n5", "g"], b"g");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.fs.write(&["n5", "f"], b"f edited here");
    w.remote.client_delete(&["n5"]);
    w.remote.mount_mut("team:1").path = "n5".into();
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::Refused, "Team".to_owned()),
            (ProblemKind::MountPlaceTaken, "n5".to_owned())
        ]
    );
    assert_eq!(
        w.fs.read_file(&["n5", "f"]).as_deref(),
        Some(&b"f edited here"[..])
    );
    assert!(!w.fs.exists(&["n5", "g"]), "the unedited rest leaves");
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    let hearth: Vec<String> = w.remote.files().into_keys().collect();
    assert_eq!(hearth, vec!["n5/theirs.txt"]);
    assert_nothing_lost(&w, &[b"f", b"g", b"f edited here", b"theirs"]);
}

/// The same with a file of the person's at the place: it stays, listed
/// `mount_place_taken`, alone; nothing is sent, and the share's folder
/// stays where it was.
#[test]
fn seed_21031_a_file_of_the_persons_where_a_share_is_moved_to_is_listed() {
    let (mut w, mut e) = setup(21_035, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.fs.write(&["p2"], b"mine");
    w.remote.mount_mut("team:1").path = "p2".into();
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::Refused, "Team".to_owned()),
            (ProblemKind::MountPlaceTaken, "p2".to_owned())
        ]
    );
    assert_eq!(w.fs.read_file(&["p2"]).as_deref(), Some(&b"mine"[..]));
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
}

/// A device that synced `d6` and, in the read-only share `Club`, the
/// folder `Club/f4.txt` holding `g` (the simulator's seed 20841).
fn a_folder_in_a_read_only_share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_mkdir(&["d6"]);
    w.remote.client_write(&["Club", "f4.txt", "g"], b"g");
    w.remote.mount_mut("club:1").perms = 1;
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The web turns the folder into a file (a delete and a create, 3.5).
fn the_web_makes_the_folder_a_file(w: &mut World) {
    w.remote.client_delete(&["Club", "f4.txt"]);
    w.remote.client_write(&["Club", "f4.txt"], b"c22");
}

/// The simulator's seed 20841: in a read-only share the web makes the
/// folder `Club/f4.txt` a file while the person puts a file into that
/// folder and moves the folder out of the share. Hearth deleted the
/// folder, and it holds something of the person's: it stays where the
/// person put it and is made on Hearth there, in home, with the new file;
/// the unedited file Hearth deleted with the folder leaves (row D);
/// Hearth's new file comes down at its name. Nothing is listed. Before,
/// the move was undone into the share (R18) for an entry Hearth no longer
/// has: the folder waited for a name Hearth's file held, listed `Stuck`,
/// and the new file was listed `read_only_create` outside the share.
#[test]
fn seed_20841_a_folder_moved_out_of_a_read_only_share_that_hearth_made_a_file() {
    let (mut w, mut e) = a_folder_in_a_read_only_share(20_841);
    w.fs.write(&["Club", "f4.txt", "p3"], b"c18");
    the_web_makes_the_folder_a_file(&mut w);
    w.fs.mkdir_all(&["d6", "p5"]);
    w.fs.rename(&["Club", "f4.txt"], &["d6", "p5", "f15.txt"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote
            .read_path(&["d6", "p5", "f15.txt", "p3"])
            .as_deref(),
        Some(&b"c18"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Club", "f4.txt"]).as_deref(),
        Some(&b"c22"[..])
    );
    assert!(
        !w.fs.exists(&["d6", "p5", "f15.txt", "g"]),
        "row D: {:?} {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>()
    );
    assert_converged(&w, &e);
}

/// The same where the device first sees the web's file while the folder
/// still holds the name with the person's new file in it: the file is
/// listed `name_clash` (the share lets nothing step aside), and the
/// listing goes when the person moves the folder off the name. Before,
/// nothing woke the file, which stayed listed and never came down.
#[test]
fn seed_20841_the_clash_of_hearths_file_ends_when_the_folder_leaves_the_name() {
    let (mut w, mut e) = a_folder_in_a_read_only_share(20_842);
    w.fs.write(&["Club", "f4.txt", "p3"], b"c18");
    the_web_makes_the_folder_a_file(&mut w);
    look_at_both(&mut w, &mut e);
    assert!(
        listed(&e).contains(&(ProblemKind::NameClash, "Club/f4.txt".to_owned())),
        "{:?}",
        listed(&e)
    );
    w.fs.mkdir_all(&["d6", "p5"]);
    w.fs.rename(&["Club", "f4.txt"], &["d6", "p5", "f15.txt"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote
            .read_path(&["d6", "p5", "f15.txt", "p3"])
            .as_deref(),
        Some(&b"c18"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Club", "f4.txt"]).as_deref(),
        Some(&b"c22"[..])
    );
    assert_converged(&w, &e);
}

/// The same with nothing of the person's in the folder: Hearth's delete
/// is applied where the folder now stands (row D), not after a move back
/// into the share; Hearth's file comes down. Nothing is listed or sent.
#[test]
fn seed_20841_an_unchanged_folder_moved_out_leaves_with_hearths_delete() {
    let (mut w, mut e) = a_folder_in_a_read_only_share(20_843);
    let from = w.remote.log.len();
    the_web_makes_the_folder_a_file(&mut w);
    w.fs.mkdir_all(&["d6", "p5"]);
    w.fs.rename(&["Club", "f4.txt"], &["d6", "p5", "f15.txt"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert!(!w.fs.exists(&["d6", "p5", "f15.txt"]));
    // Taken away by the ordinary removal (3.7: examined first, removed
    // where Hearth's trash keeps the content, else the computer's trash).
    assert_nothing_lost(&w, &[b"g", b"c22"]);
    assert_eq!(
        w.fs.read_file(&["Club", "f4.txt"]).as_deref(),
        Some(&b"c22"[..])
    );
    assert_eq!(
        writes_since(&w, from),
        vec!["make_folder", "read"],
        "d6/p5 made, Hearth's file read"
    );
    assert_converged(&w, &e);
}

/// The same for a file: edited, moved out of the read-only share, and
/// deleted on Hearth. Row B: the edit goes up as a new file where the
/// person put it, in home. Nothing is listed, nothing goes back.
#[test]
fn seed_20841_an_edited_file_moved_out_of_a_read_only_share_that_hearth_deleted_goes_up_new() {
    let (mut w, mut e) = a_folder_in_a_read_only_share(20_844);
    w.fs.write(&["Club", "f4.txt", "g"], b"g edited here");
    w.remote.client_delete(&["Club", "f4.txt", "g"]);
    w.fs.rename(&["Club", "f4.txt", "g"], &["d6", "g"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["d6", "g"]).as_deref(),
        Some(&b"g edited here"[..])
    );
    assert!(!w.fs.exists(&["Club", "f4.txt", "g"]));
    assert_converged(&w, &e);
}

/// review-core7, finding 2 (the reviewer's scene): home's folder `Team`
/// is renamed `Old` on the web, a share arrives at `Team`, and the web
/// moves `h.txt`, which the device has edited, into the share. The
/// renamed folder is on its way off the name, so it does not hold the
/// share's place for good: the share syncs here, and the edit follows
/// its entry into it. One file; nothing through the trash.
#[test]
fn rv7_a_share_arriving_where_a_renamed_home_folder_stood_takes_the_edit_moved_into_it() {
    let (mut w, mut e) = synced(
        47_070,
        VolumeRules::LINUX,
        &[(&["Team", "old.txt"], b"old"), (&["h.txt"], b"h synced")],
    );
    w.fs.write(&["h.txt"], b"h edited here");
    w.remote.client_move(&["Team"], &["Old"]);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_move(&["h.txt"], &["Team", "h.txt"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "h.txt"]).as_deref(),
        Some(&b"h edited here"[..]),
        "the share syncs here: the edit follows its entry"
    );
    assert!(
        w.remote.read_path(&["h.txt"]).is_none(),
        "no second file in home"
    );
    assert_converged(&w, &e);
}

/// The same with the file unchanged on the device: it moves into the
/// share on the disk; nothing goes through the trash or is read again.
#[test]
fn rv7_a_share_arriving_where_a_renamed_home_folder_stood_takes_the_file_moved_into_it() {
    let (mut w, mut e) = synced(
        47_071,
        VolumeRules::LINUX,
        &[(&["Team", "old.txt"], b"old"), (&["h.txt"], b"h synced")],
    );
    w.remote.client_move(&["Team"], &["Old"]);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_move(&["h.txt"], &["Team", "h.txt"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "h.txt"]).as_deref(),
        Some(&b"h synced"[..])
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// A file of the share `Club` is moved into the held
/// folder (the person's, in home) and edited; the web edits the share's
/// entry too. Row A at the entry: Hearth's version comes down at the
/// file's place, and the device's content is the conflict copy beside
/// it, in the held folder.
fn a_conflict_copy_of_a_shares_file_in_a_held_folder(
    seed: u64,
    then: Option<u32>,
) -> (World, Engine<MemStore>, Held) {
    let held = Held::PlaceTaken;
    let (mut w, mut e, _) = scene(seed, held, &[]);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "g.txt"], b"g");
    look_at_both(&mut w, &mut e);
    w.fs.write(&["Club", "g.txt"], b"g edited here");
    w.fs.rename(&["Club", "g.txt"], &[held.folder(), "g.txt"]);
    w.remote
        .client_write(&["Club", "g.txt"], b"g edited on the web");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    // With `then`, the share's rights become those once the copy is on
    // the disk (a share that gives no right to create from the start
    // has the person's move out of it undone first, R18, and the copy
    // is made in the share's own folder).
    if let Some(perms) = then {
        for _ in 0..BOUND {
            if !conflict_copies(&w).is_empty() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert_eq!(conflict_copies(&w).len(), 1, "the copy is made");
        w.remote.mount_mut("club:1").perms = perms;
    }
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    (w, e, held)
}

/// review-core7, finding 4 (A8), as the lead ruled it: held content
/// never waits behind a hold, and a conflict copy belongs beside its
/// entry. The copy made in the held folder of a share's file is an item
/// of the share: it is sent beside the entry in the share, under the
/// share's rights, and stays in the held folder on the device (the
/// person's move, which waits with the folder, as the file's own does).
/// Nothing goes into the mount whose place the held folder stands at.
/// Before, the copy waited in the held folder, unsent, for the hold's
/// end.
#[test]
fn rv7_a8_a_held_conflict_copy_of_a_shares_file_goes_up_beside_its_entry_in_the_share() {
    let (w, e, held) = a_conflict_copy_of_a_shares_file_in_a_held_folder(47_080, None);
    let club = in_club(&w);
    assert_eq!(club.len(), 2, "{club:?}");
    assert_eq!(
        club.get("Club/g.txt").map(Vec::as_slice),
        Some(&b"g edited on the web"[..])
    );
    let (name, content) = club
        .iter()
        .find(|(k, _)| k.contains("(conflict"))
        .unwrap_or_else(|| panic!("the copy is not in the share: {club:?}"));
    assert!(name.starts_with("Club/g (conflict"), "{name}");
    assert_eq!(content.as_slice(), b"g edited here");
    assert_eq!(
        w.fs.read_file(&[held.folder(), "g.txt"]).as_deref(),
        Some(&b"g edited on the web"[..])
    );
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(
        copies.keys().all(|k| k.starts_with("Team/")),
        "the copy stays in the held folder on the device: {copies:?}"
    );
    assert_eq!(listed(&e), vec![(held.kind(), held.folder().to_owned())]);
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"g edited here", b"g edited on the web"]);
}

/// The same where the share gives no right to create: the copy stays
/// where it is, listed `read_only_create`, and nothing new is in the
/// share. It is never sent anywhere under home's rights (the guard of
/// mutant A8).
#[test]
fn rv7_a8_a_held_conflict_copy_of_a_file_of_a_share_without_create_stays_listed() {
    let (w, e, held) = a_conflict_copy_of_a_shares_file_in_a_held_folder(47_081, Some(27));
    let club = in_club(&w);
    assert_eq!(
        club.keys().collect::<Vec<_>>(),
        vec!["Club/g.txt"],
        "nothing new in the share"
    );
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies.keys().all(|k| k.starts_with("Team/")), "{copies:?}");
    let problems = e.observe().expect("observable").problems;
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(
        problems.iter().any(|p| p.kind == ProblemKind::ReadOnly
            && p.path.starts_with("Team/g (conflict")
            && p.reason.starts_with("read_only_create")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.kind == held.kind() && p.path == held.folder()),
        "{problems:?}"
    );
    held.assert_nothing_in_the_mount(&w);
    assert_nothing_lost(&w, &[b"g edited here", b"g edited on the web"]);
}

/// The lead's ruling of 2026-12-04 (R42 with R10; the simulator's seed
/// 21045): while the share's folder waits at its old place for the
/// person's folder to leave the share's new place, it is listed there
/// with Hearth's place (`other_name`), beside the listing of the person's
/// folder. Both go when the place is free.
#[test]
fn seed_21045_the_waiting_shares_folder_is_listed_with_hearths_place() {
    let (mut w, mut e, from) = a_share_moved_onto_the_persons_folder(21_045, 31);
    w.fs.write(&["p2", "f6.txt"], b"c6");
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    let problems = e.observe().expect("observable").problems;
    let team = problems
        .iter()
        .find(|p| p.path == "Team")
        .unwrap_or_else(|| panic!("the share's folder is not listed: {problems:?}"));
    assert_eq!(team.kind, ProblemKind::Refused);
    assert!(team.reason.contains("other_name:\"p2\""), "{}", team.reason);
    assert_eq!(problems.len(), 2, "{problems:?}");
    w.fs.rename(&["p2"], &["Mine"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// The lead's ruling on the simulator's seed 21031 (R10: "If Hearth later
/// has another item that wants the old name in that folder, that one is
/// the name clash and waits"): while the share's folder waits at `Team`,
/// another device makes a folder `Team` in home. It is listed
/// `name_clash` on this device, and it and what is below it are not
/// brought down; nothing of the share's folder steps aside and nothing
/// is merged into it. When the person frees the share's place, the
/// share's folder moves there and home's `Team` comes down. Before,
/// home's folder waited for ever with nothing listed.
#[test]
fn seed_21031_a_home_folder_at_the_waiting_shares_old_name_is_the_clash_and_waits() {
    let (mut w, mut e, from) = a_share_moved_onto_the_persons_folder(21_031, 1);
    w.fs.write(&["p2", "f18.txt"], b"c79");
    look_at_both(&mut w, &mut e);
    w.remote.client_write(&["Team", "home.txt"], b"home");
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    let mut l = listed(&e);
    l.sort();
    let mut want = vec![
        (ProblemKind::NameClash, "Team".to_owned()),
        (ProblemKind::Refused, "Team".to_owned()),
        (ProblemKind::MountPlaceTaken, "p2".to_owned()),
    ];
    want.sort();
    assert_eq!(l, want);
    assert!(!w.fs.exists(&["Team", "home.txt"]), "nothing merged in");
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    w.fs.rename(&["p2"], &["Mine"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.fs.read_file(&["Team", "home.txt"]).as_deref(),
        Some(&b"home"[..])
    );
    assert_eq!(
        w.fs.read_file(&["p2", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Mine", "f18.txt"]).as_deref(),
        Some(&b"c79"[..])
    );
    assert_converged(&w, &e);
}

/// review-core7, finding 4 (mutant G5): a mount's folder stands at its
/// place only in the folder Hearth has the mount in, not at the same
/// name elsewhere. The share `Team` is moved to `d/Team`, where the
/// person's own folder `Team` stands with a file: that folder is at a
/// mount's place, listed, and nothing of it is sent.
#[test]
fn rv7_g5_a_share_moved_to_its_own_name_in_another_folder() {
    let (mut w, mut e) = setup(47_085, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_mkdir(&["d"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.fs.write(&["d", "Team", "mine.txt"], b"mine");
    w.remote.mount_mut("team:1").path = "d/Team".into();
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&writes_since(&w, from));
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::Refused, "Team".to_owned()),
            (ProblemKind::MountPlaceTaken, "d/Team".to_owned())
        ]
    );
    assert_eq!(
        w.fs.read_file(&["d", "Team", "mine.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
}

/// review-core7, finding 4 (mutant A7b): the folder Hearth deleted is
/// not judged while the file the person moved out of it into a held
/// folder is not hashed yet. The edit, the move and the web's delete of
/// `b/c` are seen in one look: the folder waits for the file's content,
/// then is made again on Hearth for the edit (B.2), and stays on the
/// device.
#[test]
fn rv7_a7b_the_last_folder_of_a_held_edit_waits_for_its_content() {
    let held = Held::PlaceTaken;
    let (mut w, mut e, _) = scene(47_086, held, &[(&["b", "c", "g.txt"], b"g")]);
    w.fs.rename(&["b", "c", "g.txt"], &[held.folder(), "g.txt"]);
    w.fs.write(&[held.folder(), "g.txt"], b"g edited here");
    w.remote.client_delete(&["b", "c"]);
    see_the_move_and_hearth(&mut w, &mut e, held);
    assert_eq!(
        w.remote.read_path(&["b", "c", "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "{:?}",
        listed(&e)
    );
    assert!(w.fs.exists(&["b", "c"]));
    assert_eq!(listed(&e), vec![(held.kind(), held.folder().to_owned())]);
    held.assert_nothing_in_the_mount(&w);
}

/// review-core7, finding 4 (mutant P1): an item with an entry that the
/// person moved onto a mount's name holds the place for good; the mount
/// is not synced here, and ruling B.1 applies. The person renames their
/// synced folder `mine` to `Club`, where a share then arrives; the web
/// moves home's `n2` into the share while the device holds an unsent
/// edit of `n2/n3`: the edit goes up as new in home, and nothing is
/// written into the share.
#[test]
fn rv7_p1_a_synced_folder_moved_onto_a_shares_name_holds_the_place_for_good() {
    let (mut w, mut e) = synced(
        47_091,
        VolumeRules::LINUX,
        &[
            (&["n2", "n3"], b"n3 synced"),
            (&["mine", "mine.txt"], b"mine"),
        ],
    );
    w.fs.rename(&["mine"], &["Club"]);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "theirs.txt"], b"theirs");
    look_at_both(&mut w, &mut e);
    w.fs.write(&["n2", "n3"], b"n3 edited here");
    w.remote.client_move(&["n2"], &["Club", "n2"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["n2", "n3"]).as_deref(),
        Some(&b"n3 edited here"[..]),
        "{:?}",
        listed(&e)
    );
    assert_eq!(
        w.remote.read_path(&["Club", "n2", "n3"]).as_deref(),
        Some(&b"n3 synced"[..]),
        "nothing is written into the share"
    );
    assert_eq!(
        w.fs.read_file(&["Club", "mine.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
    // The person's folder is listed at the share's place, and the
    // share's own folder, which has no place on this device, beside it.
    assert_eq!(
        listed(&e),
        vec![
            (ProblemKind::MountPlaceTaken, "Club".to_owned()),
            (ProblemKind::NameClash, "Club".to_owned())
        ]
    );
}

/// A device that synced `a/f.txt`; the person makes `New/Sub`, edits the
/// file and moves it to `New/Sub/f.txt`; Hearth refuses the folder `New`
/// for a full quota (a listing the slow timer tries again).
fn an_edit_moved_below_a_folder_refused_for_quota(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, e) = synced(seed, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    w.fs.mkdir_all(&["New", "Sub"]);
    w.fs.write(&["a", "f.txt"], b"f edited here");
    w.fs.rename(&["a", "f.txt"], &["New", "Sub", "f.txt"]);
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "make_folder".into(),
            507,
            "quota".into(),
        ));
    (w, e)
}

/// review-core7, finding 4 (mutant A10): a folder listed for a reason
/// the slow timer tries again is not a hold. The edit moved into it
/// waits with its move for the folder, and nothing goes onto its entry
/// meanwhile; when Hearth takes the folder, the file moves and the edit
/// goes up at its new place.
#[test]
fn rv7_a10_a_folder_the_slow_timer_tries_again_is_not_a_hold() {
    let (mut w, mut e) = an_edit_moved_below_a_folder_refused_for_quota(47_092);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::Quota, "New".to_owned())]);
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f"[..]),
        "nothing goes onto the entry while the folder is only waiting"
    );
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["New", "Sub", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..])
    );
    assert!(w.remote.read_path(&["a", "f.txt"]).is_none());
    assert_converged(&w, &e);
}

/// review-core7, finding 4 (mutant A11): an edit whose entry Hearth
/// deleted, below folders not yet on Hearth, waits at the topmost of
/// them, so that folder's listing wakes it. The folder is first refused
/// for a full quota (not a hold: the edit waits), then for its name (a
/// hold): the edit is woken and goes up as new in its last synced
/// folder (ruling A). Waiting at the folder between, it slept on.
#[test]
fn rv7_a11_an_edit_below_new_folders_is_woken_when_the_topmost_becomes_a_hold() {
    let (mut w, mut e) = an_edit_moved_below_a_folder_refused_for_quota(47_093);
    w.remote.client_delete(&["a", "f.txt"]);
    look_at_both(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::Quota, "New".to_owned())]);
    assert!(w.remote.read_path(&["a", "f.txt"]).is_none());
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "make_folder".into(),
            400,
            "name_refused".into(),
        ));
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::NameRefused, "New".to_owned())]
    );
    assert_eq!(
        w.remote.read_path(&["a", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..]),
        "the edit goes up at its last synced folder"
    );
    assert_eq!(
        w.fs.read_file(&["New", "Sub", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..])
    );
}

/// review-core7, finding 4 (mutant A9): the content step before a held
/// move is taken only for a move the mount's rights allow. In a share
/// that gives UPDATE but neither CREATE nor DELETE, the person makes a
/// folder (listed `read_only_create`), edits `g.txt` and moves it in.
/// The move is refused by the rights as anywhere (R18): the file goes
/// back to its place, and the edit goes up onto its entry from there.
#[test]
fn rv7_a9_an_edit_moved_into_a_held_folder_by_a_move_the_rights_refuse() {
    let (mut w, mut e) = setup(47_094, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "g.txt"], b"g");
    w.remote.mount_mut("club:1").perms = 3;
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.mkdir_all(&["Club", "New"]);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::ReadOnly, "Club/New".to_owned())]
    );
    w.fs.write(&["Club", "g.txt"], b"g edited here");
    w.fs.rename(&["Club", "g.txt"], &["Club", "New", "g.txt"]);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Club", "g.txt"]).as_deref(),
        Some(&b"g edited here"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Club", "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "the move is undone: {:?} {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::ReadOnly, "Club/New".to_owned())]
    );
}

/// The simulator's seed 20556 (the lead's rule: a listing whose only
/// reason is another item's listing ends when that item's own reason
/// ends; no pair may hold each other up). The web edits `n1.pdf/n3.pdf`
/// while the person deletes the folder `n1.pdf` and makes a file of that
/// name, which a program holds at the first look. The folder Hearth kept
/// is listed `name_clash` against the file while the file cannot move.
/// When the file is free, E38's ruling takes its course: the folder
/// stays a folder on both sides with the file Hearth kept, the person's
/// file is the conflict copy beside it, and nothing is listed. Before,
/// the file was then listed `name_clash` against the listed folder, each
/// for the other for good, with `n1.pdf/n3.pdf` `Stuck` behind them.
#[test]
fn seed_20556_two_items_are_never_listed_each_for_the_others_listing() {
    for (seed, read_refused, saved_again) in [
        (20_556, true, false),
        (20_557, false, false),
        (20_558, true, true),
        (20_559, false, true),
    ] {
        let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["n1.pdf", "n3.pdf"], b"c1")]);
        w.remote.client_write(&["n1.pdf", "n3.pdf"], b"c0");
        w.fs.remove(&["n1.pdf"]);
        w.fs.write(&["n1.pdf"], b"c5");
        let held = crate::names::LocalPath::from_strs(&["n1.pdf"]);
        if read_refused {
            w.fs.locked.push(held);
        } else {
            w.fs.in_use.push(held);
        }
        look_at_both(&mut w, &mut e);
        assert!(
            !listed(&e).iter().any(|(k, _)| *k == ProblemKind::Stuck),
            "{:?}",
            listed(&e)
        );
        w.fs.locked.clear();
        w.fs.in_use.clear();
        // The simulator's own run: the file, free again, is also saved
        // once more, so it changes while the folder is listed against
        // it.
        let mine: &[u8] = if saved_again {
            w.fs.write(&["n1.pdf"], b"c6");
            b"c6"
        } else {
            b"c5"
        };
        let period = i64::try_from(e.config().problem_retry_s).expect("small");
        w.clock.advance(period * 1_000_000_000 + 1);
        // Nothing tells the engine to look again (as in the simulator's
        // run): the slow timer's own retry must end both listings.
        if saved_again {
            e.notify(Event::FolderChanged(LocalPath::root()));
        }
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_eq!(
            w.remote.read_path(&["n1.pdf", "n3.pdf"]).as_deref(),
            Some(&b"c0"[..]),
            "read refused {read_refused}"
        );
        let copies = conflict_copies(&w);
        assert_eq!(copies.len(), 1, "{copies:?}");
        assert_eq!(copies.values().next().map(Vec::as_slice), Some(mine));
        assert_converged(&w, &e);
    }
}

/// What stands at the end of the scenes below: the share's folder kept
/// at `Team`, listed with Hearth's place for it, and the person's folder
/// at that place listed `mount_place_taken`; nothing else.
fn assert_the_share_waits_at_its_old_place(e: &Engine<MemStore>, place: &str) {
    let problems = e.observe().expect("observable").problems;
    assert_eq!(problems.len(), 2, "{problems:?}");
    let team = problems
        .iter()
        .find(|p| p.path == "Team")
        .unwrap_or_else(|| panic!("the share's folder is not listed: {problems:?}"));
    assert_eq!(team.kind, ProblemKind::Refused);
    assert!(
        team.reason.contains(&format!("other_name:{place:?}")),
        "{}",
        team.reason
    );
    assert!(
        problems
            .iter()
            .any(|p| p.path == place && p.kind == ProblemKind::MountPlaceTaken),
        "{problems:?}"
    );
}

/// The lead's decision of 2026-12-04 (R42 with R10): a share already
/// synced here that Hearth moves to a place the person's folder holds is
/// no hold for its own content. Its folder kept at the old place still
/// syncs with the share: the simulator's seed 14152's own scene, a home
/// folder with an edited file moved into it, is one move into the share
/// with the edit, whether the device saw the move before Hearth moved
/// the share or not.
#[test]
fn a_synced_share_kept_at_its_old_place_takes_a_folder_moved_into_it_with_its_edit() {
    for (seed, seen_first) in [(14_152, false), (14_153, true)] {
        let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
        w.remote.mount_mut("team:1").perms = 31;
        w.remote.client_write(&["d2", "n2"], b"c1");
        settle(&mut w, &mut e);
        w.fs.write(&["d2", "n2"], b"c9");
        w.fs.rename(&["d2"], &["Team", "d11"]);
        if seen_first {
            e.notify(Event::WatcherOverflow);
            let _ = step_or_wake(&mut w, &mut e);
        }
        w.fs.write(&["n5", "mine"], b"m");
        w.remote.mount_mut("team:1").path = "n5".into();
        for _ in 0..4 {
            look_at_both(&mut w, &mut e);
        }
        assert_the_share_waits_at_its_old_place(&e, "n5");
        assert_eq!(
            w.remote.read_path(&["n5", "d11", "n2"]).as_deref(),
            Some(&b"c9"[..]),
            "seen first {seen_first}"
        );
        assert!(w.remote.read_path(&["d2", "n2"]).is_none());
        assert_nothing_lost(&w, &[b"c9", b"theirs", b"m"]);
    }
}

/// The same decision for the share's own files: an edit in the kept
/// folder, made before Hearth moved the share or after the folder is
/// listed, goes to its entry in the share; a change of the share's comes
/// down into the kept folder; and a home file edited and moved into it
/// is a move into the share with its edit.
#[test]
fn a_synced_share_kept_at_its_old_place_still_syncs_its_own_content() {
    for (seed, edit_first) in [(14_154, true), (14_155, false)] {
        let (mut w, mut e, _) = a_share_moved_onto_the_persons_folder(seed, 31);
        w.fs.write(&["p2", "mine"], b"m");
        if edit_first {
            w.fs.write(&["Team", "theirs.txt"], b"c9");
        } else {
            for _ in 0..3 {
                look_at_both(&mut w, &mut e);
            }
            assert_the_share_waits_at_its_old_place(&e, "p2");
            w.fs.write(&["Team", "theirs.txt"], b"c9");
        }
        for _ in 0..4 {
            look_at_both(&mut w, &mut e);
        }
        assert_eq!(
            w.remote.read_path(&["p2", "theirs.txt"]).as_deref(),
            Some(&b"c9"[..]),
            "edit first {edit_first}"
        );
        assert!(w.remote.read_path(&["Team", "theirs.txt"]).is_none());
        w.remote.client_write(&["p2", "web.txt"], b"web");
        w.fs.write(&["h.txt"], b"h1");
        for _ in 0..4 {
            look_at_both(&mut w, &mut e);
        }
        assert_eq!(
            w.fs.read_file(&["Team", "web.txt"]).as_deref(),
            Some(&b"web"[..])
        );
        let h = w.remote.id_at(&["h.txt"]).expect("synced in home");
        w.fs.write(&["h.txt"], b"h2");
        w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
        for _ in 0..4 {
            look_at_both(&mut w, &mut e);
        }
        assert_eq!(
            w.remote.id_at(&["p2", "h.txt"]),
            Some(h),
            "moved, not made new"
        );
        assert_eq!(
            w.remote.read_path(&["p2", "h.txt"]).as_deref(),
            Some(&b"h2"[..])
        );
        assert_the_share_waits_at_its_old_place(&e, "p2");
    }
}

/// The same decision where the share gives no right to write: the kept
/// folder is the share's, so the ordinary permission rows apply, not a
/// hold. A home file edited and moved into it is put back in home (R18)
/// and its edit goes up there; an edit of the share's file is kept as a
/// conflict copy, listed `read_only_create`, and the share's file is
/// brought back. Nothing is lost and nothing reaches the share.
#[test]
fn a_synced_read_only_share_kept_at_its_old_place_refuses_by_the_permission_rows() {
    let (mut w, mut e, _) = a_share_moved_onto_the_persons_folder(14_156, 1);
    w.fs.write(&["p2", "mine"], b"m");
    w.fs.write(&["h.txt"], b"h1");
    for _ in 0..3 {
        look_at_both(&mut w, &mut e);
    }
    let h = w.remote.id_at(&["h.txt"]).expect("synced in home");
    w.fs.write(&["h.txt"], b"h2");
    w.fs.rename(&["h.txt"], &["Team", "h.txt"]);
    w.fs.write(&["Team", "theirs.txt"], b"c9");
    for _ in 0..5 {
        look_at_both(&mut w, &mut e);
    }
    assert_eq!(w.remote.id_at(&["h.txt"]), Some(h));
    assert_eq!(w.remote.read_path(&["h.txt"]).as_deref(), Some(&b"h2"[..]));
    assert_eq!(w.fs.read_file(&["h.txt"]).as_deref(), Some(&b"h2"[..]));
    assert!(!w.fs.exists(&["Team", "h.txt"]));
    assert_eq!(
        w.remote.read_path(&["p2", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"theirs"[..])
    );
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(copies.values().next().map(Vec::as_slice), Some(&b"c9"[..]));
    let problems = e.observe().expect("observable").problems;
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(
        problems.iter().any(|p| p.kind == ProblemKind::ReadOnly
            && p.path.starts_with("Team/theirs (conflict")
            && p.reason.starts_with("read_only_create")),
        "{problems:?}"
    );
    assert_eq!(w.remote.files().len(), 2, "nothing reached the share");
}

/// The neighbour that must stay: the same file of the share moved into
/// a folder of home that is on Hearth. No hold: the file moves into home
/// by its entry, and the copy made beside it is an item of home's, sent
/// into that folder. Nothing new is in the share.
#[test]
fn rv7_a8_a_conflict_copy_in_a_folder_on_hearth_goes_up_there() {
    let (mut w, mut e) = synced(47_083, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "g.txt"], b"g");
    look_at_both(&mut w, &mut e);
    w.fs.write(&["Club", "g.txt"], b"g edited here");
    w.fs.rename(&["Club", "g.txt"], &["a", "g.txt"]);
    w.remote
        .client_write(&["Club", "g.txt"], b"g edited on the web");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    // The share's right to create ends once the copy is on the disk:
    // the copy is home's, and goes up under home's rights all the same.
    for _ in 0..BOUND {
        if !conflict_copies(&w).is_empty() {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    assert_eq!(conflict_copies(&w).len(), 1, "the copy is made");
    w.remote.mount_mut("club:1").perms = 27;
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_empty(&in_club(&w));
    let in_a: BTreeMap<String, Vec<u8>> = w
        .remote
        .files()
        .into_iter()
        .filter(|(k, _)| k.starts_with("a/g"))
        .collect();
    assert_eq!(in_a.len(), 2, "{in_a:?}");
    assert!(
        in_a.iter()
            .any(|(k, v)| k.starts_with("a/g (conflict") && v == b"g edited here"),
        "{in_a:?}"
    );
    assert_converged(&w, &e);
}

/// The simulator's seed 20556 as it ran (device on a volume without
/// birth times, and with them): the person edits `n1.pdf/n3.pdf`, and
/// its upload session is open when another device replaces the file on
/// Hearth and the person removes the folder `n1.pdf` and makes a file of
/// that name. The engine first reads the folder as leaving (its delete
/// is the person's), and the new file waits for it to go. Then Hearth's
/// edit of `n3.pdf` is read: the folder stays (3.5, F) and wants its
/// name on the device, which the file holds. E38's end: the folder is a
/// folder on both sides with Hearth's `n3.pdf`, the person's file is the
/// conflict copy beside it, and nothing is listed, least of all the
/// engine's own fault word. Before, the file was never woken: the two
/// waited for each other, were listed `Stuck` with `n3.pdf`, and then
/// `name_clash` each for the other.
#[test]
fn seed_20556_a_folder_that_stays_wakes_the_file_waiting_for_it_to_go() {
    for (seed, birth_times) in [(20_560, false), (20_561, true)] {
        let mut cfg = World::config(VolumeRules::LINUX);
        cfg.small_file_max = 8;
        cfg.chunk_size = 4;
        let mut w = World::new(seed, VolumeRules::LINUX);
        w.fs.birth_times = birth_times;
        w.fs.reuse_freed_ids();
        let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
        w.remote.client_mkdir(&["n1.pdf", "n2.pdf"]);
        w.remote
            .client_write(&["n1.pdf", "n3.pdf"], b"c1 the first content of it");
        settle(&mut w, &mut e);
        w.fs.write(
            &["n1.pdf", "n3.pdf"],
            b"c2 the device's later content, long",
        );
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["n1.pdf"])));
        let from = w.remote.log.len();
        let mut steps = 0;
        while !w.remote.log[from..].iter().any(|r| r == "upload_start") {
            steps += 1;
            assert!(steps < BOUND, "the session starts");
            if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        // Another device's edit lands while the session is open.
        w.remote
            .client_write(&["n1.pdf", "n3.pdf"], b"c0 from work");
        w.fs.remove(&["n1.pdf"]);
        w.fs.write(&["n1.pdf"], b"c5");
        e.notify(Event::FolderChanged(LocalPath::root()));
        // The engine works until it has given the session up, before
        // it hears of anything on Hearth.
        let mark = w.remote.log.len();
        let mut steps = 0;
        while !w.remote.log[mark..].iter().any(|r| r == "upload_abort") {
            steps += 1;
            assert!(steps < BOUND, "the session is given up");
            assert_eq!(
                step_or_wake(&mut w, &mut e),
                crate::engine::StepOutcome::Worked
            );
        }
        // A third device's file of that name, already a conflict copy.
        w.remote
            .client_write(&["n1 (conflict Desk, 2026-11-25 14.07.01).pdf"], b"c7");
        e.notify(Event::RemoteHint);
        // The file decides again as soon as the folder stays, and steps
        // aside itself (E38): nothing is put under one of the engine's
        // parking names, as the planner's break of a circle of waits
        // would, and nothing is ever listed `Stuck`. Without the
        // planner's wake of the file (mutant W1) the two waited for each
        // other until the engine's net for a fault of its reasoning
        // (`list_stuck`) listed both `Stuck` and so planned them again:
        // the same end, through a listing that says the engine erred.
        let parking = format!(".moving{}", crate::names::TEMP_SUFFIX);
        for _ in 0..BOUND {
            assert!(
                !w.fs.files().iter().any(|f| f
                    .path
                    .0
                    .iter()
                    .any(|n| n.display().ends_with(&parking))),
                "birth times {birth_times}: an item was parked"
            );
            assert!(
                !listed(&e).iter().any(|(k, _)| *k == ProblemKind::Stuck),
                "birth times {birth_times}: {:?}",
                listed(&e)
            );
            if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
            }
        }
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_eq!(
            w.remote.read_path(&["n1.pdf", "n3.pdf"]).as_deref(),
            Some(&b"c0 from work"[..]),
            "birth times {birth_times}"
        );
        assert_eq!(
            w.fs.read_file(&["n1.pdf", "n3.pdf"]).as_deref(),
            Some(&b"c0 from work"[..])
        );
        let mine: Vec<_> = conflict_copies(&w)
            .into_iter()
            .filter(|(_, v)| v == b"c5")
            .collect();
        assert_eq!(mine.len(), 1, "{:?}", conflict_copies(&w));
        assert!(
            w.remote.files().values().any(|v| v == b"c5"),
            "the person's file is on Hearth under the copy's name"
        );
        assert_converged(&w, &e);
    }
}

/// The engine stopped and started again on its store.
fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings")
}

/// The slow timer's period passes and the engine works until it rests.
fn after_the_slow_timer(w: &mut World, e: &mut Engine<MemStore>) {
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(w, e);
}

/// The pair of seed 20556 across a stop (review of 2026-12-04, second
/// round): the person's file at a removed folder's name is held by a
/// program, the folder Hearth kept is listed against it, and the engine
/// stops and starts while they are. Free again, the file steps aside as
/// a copy and the folder comes down, also after one more stop. Before,
/// the start forgot which of the two was listed for the other (the
/// engine keeps that in memory), each took the other's `name_clash` for
/// a reason of its own, and both stayed listed for good.
#[test]
fn rv8_q4_the_pair_across_a_restart() {
    for (seed, read_refused) in [(48_500, true), (48_501, false)] {
        let (mut w, e) = synced(seed, VolumeRules::LINUX, &[(&["n1.pdf", "n3.pdf"], b"c1")]);
        let mut e = e;
        w.remote.client_write(&["n1.pdf", "n3.pdf"], b"c0");
        w.fs.remove(&["n1.pdf"]);
        w.fs.write(&["n1.pdf"], b"c5");
        let held = LocalPath::from_strs(&["n1.pdf"]);
        if read_refused {
            w.fs.locked.push(held);
        } else {
            w.fs.in_use.push(held);
        }
        look_at_both(&mut w, &mut e);
        assert!(
            listed(&e).contains(&(ProblemKind::NameClash, "n1.pdf".to_owned())),
            "read_refused {read_refused}: the folder is listed against the file"
        );
        let mut e = restarted(e);
        settle(&mut w, &mut e);
        w.fs.locked.clear();
        w.fs.in_use.clear();
        after_the_slow_timer(&mut w, &mut e);
        let mut e = restarted(e);
        settle(&mut w, &mut e);
        after_the_slow_timer(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["n1.pdf", "n3.pdf"]).as_deref(),
            Some(&b"c0"[..]),
            "read_refused {read_refused}"
        );
        assert_eq!(conflict_copies(&w).len(), 1, "read_refused {read_refused}");
        assert_nothing_lost(&w, &[b"c5", b"c0"]);
    }
}

/// A ring of names (the same review): Hearth turns three names round
/// (a to b, b to c, c to a), or four, while a program holds one of the
/// files. Free again, every rename is made. Before, each item of the
/// ring was listed `name_clash` against the next, and each took the
/// next's listing for a reason of its own: the ring stayed listed for
/// good. With a stop and start before the file is free, too.
#[test]
fn rv8_q4_names_turned_round_while_one_file_is_held() {
    const NAMES: [&str; 4] = ["a.txt", "b.txt", "c.txt", "d.txt"];
    for n in [3usize, 4] {
        for restart in [false, true] {
            for (seed, read_refused, which) in [
                (48_520, true, 0usize),
                (48_521, false, 0),
                (48_522, false, n - 1),
                (48_523, true, 1),
            ] {
                let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
                for name in &NAMES[..n] {
                    w.remote.client_write(&[name], name.as_bytes());
                }
                settle(&mut w, &mut e);
                assert_converged(&w, &e);
                // Each name goes to the next, the last to the first.
                w.remote.client_move(&[NAMES[n - 1]], &["t.txt"]);
                for i in (0..n - 1).rev() {
                    w.remote.client_move(&[NAMES[i]], &[NAMES[i + 1]]);
                }
                w.remote.client_move(&["t.txt"], &[NAMES[0]]);
                let held = LocalPath::from_strs(&[NAMES[which]]);
                if read_refused {
                    w.fs.locked.push(held);
                } else {
                    w.fs.in_use.push(held);
                }
                look_at_both(&mut w, &mut e);
                let mut e = if restart { restarted(e) } else { e };
                settle(&mut w, &mut e);
                w.fs.locked.clear();
                w.fs.in_use.clear();
                after_the_slow_timer(&mut w, &mut e);
                let tag = format!(
                    "{n} names, restart {restart}, held {}, read_refused {read_refused}",
                    NAMES[which]
                );
                assert!(listed(&e).is_empty(), "{tag}: {:?}", listed(&e));
                for i in 0..n {
                    assert_eq!(
                        w.fs.read_file(&[NAMES[(i + 1) % n]]).as_deref(),
                        Some(NAMES[i].as_bytes()),
                        "{tag}"
                    );
                }
                assert_converged(&w, &e);
            }
        }
    }
}

/// `Stuck` is no reason of an item's own (finding 3 of the same
/// review): two files whose names Hearth exchanged are listed `Stuck`
/// (the rows written as the engine's fault word would leave them), and
/// the engine starts. Each waits for the other and the exchange is
/// made. Read as a reason, each was listed `name_clash` against the
/// other at the start, for good, and the fault word was gone from the
/// list.
#[test]
fn rv8_q4_two_items_listed_stuck_are_not_listed_name_clash_for_each_other() {
    let (mut w, mut e) = synced(
        48_540,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"A"), (&["b.txt"], b"B")],
    );
    w.remote.client_move(&["a.txt"], &["t.txt"]);
    w.remote.client_move(&["b.txt"], &["a.txt"]);
    w.remote.client_move(&["t.txt"], &["b.txt"]);
    for name in ["a.txt", "b.txt"] {
        w.fs.in_use.push(LocalPath::from_strs(&[name]));
    }
    look_at_both(&mut w, &mut e);
    let rows = e.store().problems().expect("readable");
    assert_eq!(rows.len(), 2, "both are listed: {rows:#?}");
    let stuck = rows
        .into_iter()
        .map(|mut p| {
            p.kind = ProblemKind::Stuck;
            crate::store::Write::PutProblem(p)
        })
        .collect();
    e.store_mut().apply(stuck).expect("written");
    w.fs.in_use.clear();
    let mut e = restarted(e);
    settle(&mut w, &mut e);
    after_the_slow_timer(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"B"[..]));
    assert_eq!(w.fs.read_file(&["b.txt"]).as_deref(), Some(&b"A"[..]));
    assert_converged(&w, &e);
}

/// A clash that stands is a reason, also after a start (the other side
/// of the rule above): on a volume that folds case Hearth moves
/// `a/f.txt` to `b/F.txt`, beside `b/f.txt` (one name here: listed, and
/// the file stays where it is on the device), and makes a new
/// `a/f.txt`, whose name the listed file still holds here. Both are
/// listed, before and after a stop: the new entry never waits,
/// unlisted, for a file that is not going anywhere (I10).
#[test]
fn rv8_q4_a_clash_that_stands_keeps_the_item_that_wants_its_name_listed_across_a_restart() {
    let (mut w, mut e) = synced(
        48_560,
        VolumeRules::WINDOWS,
        &[(&["a", "f.txt"], b"one"), (&["b", "f.txt"], b"two")],
    );
    w.remote.client_move(&["a", "f.txt"], &["b", "F.txt"]);
    w.remote.client_write(&["a", "f.txt"], b"new");
    look_at_both(&mut w, &mut e);
    let both = |e: &Engine<MemStore>, tag: &str| {
        let l = listed(e);
        assert_eq!(l.len(), 2, "{tag}: {l:?}");
        assert!(
            l.iter().all(|(k, _)| *k == ProblemKind::NameClash),
            "{tag}: {l:?}"
        );
    };
    both(&e, "before the stop");
    let mut e =
        Engine::new(e.into_store(), World::config(VolumeRules::WINDOWS)).expect("valid settings");
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    both(&e, "after the start");
    after_the_slow_timer(&mut w, &mut e);
    both(&e, "after the slow timer");
    assert_nothing_lost(&w, &[b"one", b"two", b"new"]);
}

/// The simulator's seed 21351: another device turns three names round
/// (and the web edits one of the files) while this device's disk
/// refuses access to one of them. The refused file stays listed
/// `denied` for as long as the disk refuses it: that is why it still
/// holds its old content. The two that wait for names are listed
/// against it. Given access again, the turn is made and the edit comes
/// down. Before the rule of finding 3 (the ring), the refused file's
/// own listing was replaced by a `name_clash` of the ring, and nothing
/// said why the file was not read.
#[test]
fn seed_21351_a_file_the_disk_refuses_stays_listed_denied_inside_a_ring_of_names() {
    let (mut w, mut e) = synced(
        48_800,
        VolumeRules::WINDOWS,
        &[
            (&["d", "f4.txt"], b"c1"),
            (&["d", "f5.txt"], b"c2"),
            (&["d", "f7.txt"], b"c4"),
        ],
    );
    w.remote.client_write(&["d", "f4.txt"], b"c7");
    w.remote.client_move(&["d", "f4.txt"], &["d", "swap"]);
    w.remote.client_move(&["d", "f5.txt"], &["d", "f4.txt"]);
    w.remote.client_move(&["d", "f7.txt"], &["d", "f5.txt"]);
    w.remote.client_move(&["d", "swap"], &["d", "f7.txt"]);
    w.fs.denied.push(LocalPath::from_strs(&["d", "f4.txt"]));
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    for round in 0..4 {
        look_at_both(&mut w, &mut e);
        w.clock.advance(period * 1_000_000_000 + 1);
        settle(&mut w, &mut e);
        let l = listed(&e);
        assert!(
            l.contains(&(ProblemKind::Denied, "d/f4.txt".to_owned())),
            "round {round}: {l:?}"
        );
        assert!(
            l.iter()
                .all(|(k, p)| p != "d/f4.txt" || *k == ProblemKind::Denied),
            "round {round}: {l:?}"
        );
    }
    w.fs.denied.clear();
    look_at_both(&mut w, &mut e);
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_eq!(
        w.fs.read_file(&["d", "f7.txt"]).as_deref(),
        Some(&b"c7"[..])
    );
    assert_eq!(
        w.fs.read_file(&["d", "f4.txt"]).as_deref(),
        Some(&b"c2"[..])
    );
    assert_eq!(
        w.fs.read_file(&["d", "f5.txt"]).as_deref(),
        Some(&b"c4"[..])
    );
    assert_converged(&w, &e);
}

/// E146: the same as the next with the file in a folder of the share, moved
/// whole. The folder is made again in the share for the edit in it (ruling
/// B.2), though it stands in home on the device now.
#[test]
fn e146_a_shares_folder_with_an_edit_moved_below_a_hold_is_made_again_in_the_share() {
    let (mut w, mut e) = setup(146_020, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "share", "club:1", "Club", "ada");
    w.remote.client_write(&["Club", "d", "g.txt"], b"g");
    w.remote.client_write(&["Club", "keep.txt"], b"keep");
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "bob");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    look_at_both(&mut w, &mut e);
    let hold = (ProblemKind::MountPlaceTaken, "Team".to_owned());
    assert_eq!(listed(&e), vec![hold.clone()]);
    w.fs.write(&["Club", "d", "g.txt"], b"g edited here");
    w.fs.rename(&["Club", "d"], &["Team", "d"]);
    w.remote.client_delete(&["Club", "d"]);
    for _ in 0..3 {
        look_at_both(&mut w, &mut e);
    }
    assert_eq!(
        w.fs.read_file(&["Team", "d", "g.txt"]).as_deref(),
        Some(&b"g edited here"[..]),
        "it stays where the person put it"
    );
    let club = in_club(&w);
    assert_eq!(
        club.get("Club/d/g.txt").map(Vec::as_slice),
        Some(&b"g edited here"[..]),
        "{club:?}"
    );
    assert_eq!(listed(&e), vec![hold]);
}

/// Finding 5 of the second review of 2026-12-04, as the lead ruled it:
/// the person edits a file of the share `Club` and moves it into a
/// folder of theirs that is held out of sync (it stands at an arriving
/// share's place); Hearth deletes the file's entry in `Club`. A hold
/// never keeps unsent content: by row B the edit goes up new in its
/// last synced folder, in the share and under the share's rights, with
/// the name it has now; on the device it stays where the person put it
/// (their move waits with the held folder). Where the share gives no
/// right to create it stays where it is, listed `read_only`. Before,
/// the node was passed to the mount around the held folder and waited
/// behind the hold, unsent and unlisted.
#[test]
fn rv8_q5_a_shares_edited_file_moved_below_a_hold_whose_entry_hearth_deleted() {
    // With `held_later` the folder is not held yet when the file is
    // moved into it (Hearth refuses to make it for a while), the node
    // passes to the mount around it (seed 20841's step), and only then
    // does the share arrive at the folder's place.
    for (seed, may_create, held_later) in [
        (48_600, true, false),
        (48_601, false, false),
        (48_602, true, true),
        (48_603, false, true),
    ] {
        let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
        w.remote
            .add_mount("club:1", "share", "club:1", "Club", "ada");
        w.remote.client_write(&["Club", "g.txt"], b"g");
        w.remote.client_write(&["Club", "keep.txt"], b"keep");
        settle(&mut w, &mut e);
        let hold = (ProblemKind::MountPlaceTaken, "Team".to_owned());
        let the_share_arrives = |w: &mut World| {
            w.remote
                .add_mount("team:1", "share", "team:1", "Team", "bob");
            w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
        };
        if !held_later {
            w.fs.mkdir_all(&["Team"]);
            w.fs.write(&["Team", "mine.txt"], b"mine");
            the_share_arrives(&mut w);
            look_at_both(&mut w, &mut e);
            assert_eq!(listed(&e), vec![hold.clone()]);
        }
        if !may_create {
            // Read only.
            w.remote.mount_mut("club:1").perms = 1;
            look_at_both(&mut w, &mut e);
        }
        if held_later {
            w.fs.mkdir_all(&["Team"]);
            w.fs.write(&["Team", "mine.txt"], b"mine");
            w.remote
                .faults
                .push_back(crate::testkit::Fault::RefuseRequest(
                    "make_folder".into(),
                    503,
                    "unavailable".into(),
                ));
        }
        w.fs.write(&["Club", "g.txt"], b"g edited here");
        w.fs.rename(&["Club", "g.txt"], &["Team", "g.txt"]);
        w.remote.client_delete(&["Club", "g.txt"]);
        if held_later {
            // One look: the folder is refused, the file passes to home
            // and waits for it. Then the share arrives.
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            for _ in 0..BOUND {
                if w.remote.faults.is_empty() {
                    break;
                }
                let _ = step_or_wake(&mut w, &mut e);
            }
            assert!(w.remote.faults.is_empty(), "the folder was refused");
            for _ in 0..40 {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            assert!(
                w.remote.id_at(&["Team"]).is_none(),
                "the folder is not made yet"
            );
            the_share_arrives(&mut w);
        }
        look_at_both(&mut w, &mut e);
        look_at_both(&mut w, &mut e);
        look_at_both(&mut w, &mut e);
        let tag = format!("may_create {may_create}, held_later {held_later}");
        assert_eq!(
            w.fs.read_file(&["Team", "g.txt"]).as_deref(),
            Some(&b"g edited here"[..]),
            "{tag}: it stays where the person put it"
        );
        let club = in_club(&w);
        if may_create {
            assert_eq!(
                club.get("Club/g.txt").map(Vec::as_slice),
                Some(&b"g edited here"[..]),
                "{tag}: {club:?}"
            );
            assert_eq!(listed(&e), vec![hold], "{tag}");
        } else {
            assert_eq!(club.len(), 1, "{tag}: {club:?}");
            let mut want = vec![hold, (ProblemKind::ReadOnly, "Team/g.txt".to_owned())];
            want.sort();
            let mut got = listed(&e);
            got.sort();
            assert_eq!(got, want, "{tag}");
        }
        // Nothing of the person's went into the share whose place the
        // held folder stands at.
        let team: Vec<String> = w
            .remote
            .files()
            .into_keys()
            .filter(|k| k.starts_with("Team/"))
            .collect();
        assert_eq!(team, ["Team/theirs.txt"], "{tag}");
        assert_nothing_lost(&w, &[b"g edited here", b"keep", b"mine", b"theirs"]);
    }
}
