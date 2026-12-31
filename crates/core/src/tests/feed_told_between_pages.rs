//! What a page of the feed or of a listing tells ahead of its own
//! entries (contract 6.3 and 6.4, changelog (y) and (bb)), and that the
//! engine comes out equal to Hearth whatever happens before the next page:
//! a folder trashed or gone into a share, a restart of the device.
//!
//! The last scenes are about devices that read their feed before (bb) and
//! hold an entry Hearth no longer has, with nothing left to tell them.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::ids::RemoteId;
use crate::observe::RemoteView;

/// The requests that change something on Hearth.
const WRITES: [&str; 9] = [
    "create_file",
    "replace_content",
    "make_folder",
    "move",
    "copy",
    "upload_start",
    "blocks_start",
    "delete_file",
    "delete_folder",
];

fn writes_since(w: &World, from: usize) -> Vec<String> {
    w.remote.log[from..]
        .iter()
        .filter(|r| WRITES.contains(&r.as_str()))
        .cloned()
        .collect()
}

/// Hearth's picture of an entry, as the engine holds it.
fn held(e: &Engine<MemStore>, id: &RemoteId) -> Option<RemoteView> {
    e.observe()
        .expect("observable")
        .nodes
        .into_iter()
        .filter_map(|n| n.remote)
        .find(|r| r.id == *id)
}

/// Home's cursor, and whether home's feed is read to its end.
fn home_cursor(e: &Engine<MemStore>) -> (Option<String>, bool) {
    let mounts = e.observe().expect("observable").mounts;
    let home = mounts.into_iter().find(|m| m.id.0 == "home");
    let home = home.expect("home is known");
    (home.cursor.map(|c| c.0), home.settled)
}

/// Steps until one page of home's feed is applied, and checks that more
/// follows.
fn one_page(w: &mut World, e: &mut Engine<MemStore>) {
    let (before, _) = home_cursor(e);
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        if home_cursor(e).0 != before {
            assert!(!home_cursor(e).1, "the page is not the last");
            return;
        }
        if e.step(&mut w.env()).expect("no store failure") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("no store failure");
        }
    }
    panic!("home's feed was not read");
}

/// The device's program ends and starts again on the same state.
fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings")
}

/// The entry that moves, and how it changes once more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    FileEdited,
    FolderRenamed,
    /// A change that is no move (its encryption turned on): no marker of
    /// its own tells of it later.
    FolderChanged,
}

/// What becomes of the folder the entry moved into before the next page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Trashed,
    IntoTheShare,
    Stays,
}

/// The server's own case for (bb): the entry (a file, or a folder with a
/// file in it) moves into `into` and changes once more after the page's
/// end. After the page the device holds it in `into`, numbered with the
/// page's end; whatever follows, it ends equal to Hearth and sends
/// nothing.
fn moved_then_changed(seed: u64, entry: What, then: Then, page: u32, restart: bool) {
    let what = format!("{entry:?}, {then:?}, pages of {page}, restart {restart}");
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.limits.page_max = page;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_mkdir(&["into"]);
    w.remote.client_write(&["f.txt"], b"f");
    w.remote.client_write(&["dir", "x.txt"], b"x");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let into = w.remote.id_at(&["into"]).expect("there");
    let old = if entry == What::FileEdited {
        "f.txt"
    } else {
        "dir"
    };
    let id = w.remote.id_at(&[old]).expect("there");
    let from = w.remote.log.len();

    w.remote.client_move(&[old], &["into", old]);
    for i in 0..page {
        w.remote
            .client_write(&[format!("other{i}.txt").as_str()], b"other");
    }
    match entry {
        What::FileEdited => w.remote.client_write(&["into", "f.txt"], b"edited"),
        What::FolderRenamed => w.remote.client_move(&["into", "dir"], &["into", "named"]),
        What::FolderChanged => w.remote.client_change_folder(&["into", "dir"]),
    }
    one_page(&mut w, &mut e);
    let r = held(&e, &id).expect("held");
    assert_eq!(r.parent.as_ref(), Some(&into), "{what}: told of the move");
    let cursor = home_cursor(&e).0.expect("a cursor");
    assert!(
        cursor.ends_with(&format!("|{}", r.seq)),
        "{what}: numbered with the page's end: {} at {cursor}",
        r.seq
    );
    if restart {
        e = restarted(e);
    }
    match then {
        Then::Trashed => w.remote.client_delete(&["into"]),
        Then::IntoTheShare => w.remote.client_move(&["into"], &["Team", "into"]),
        Then::Stays => {}
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(writes_since(&w, from), Vec::<String>::new(), "{what}");
    assert!(!w.fs.exists(&[old]), "{what}: not at its old place");
    assert_eq!(w.fs.exists(&["into"]), then == Then::Stays, "{what}");
    assert_eq!(held(&e, &id).is_some(), then != Then::Trashed, "{what}");
    assert_empty(&conflict_copies(&w));
}

fn every_way(seed: u64, entry: What) {
    let mut seed = seed;
    for then in [Then::Trashed, Then::IntoTheShare, Then::Stays] {
        for page in [1, 2] {
            for restart in [false, true] {
                moved_then_changed(seed, entry, then, page, restart);
                seed += 1;
            }
        }
    }
}

#[test]
fn bb_a_file_moved_before_the_pages_end_and_edited_after_it() {
    every_way(30_100, What::FileEdited);
}

#[test]
fn bb_a_folder_moved_before_the_pages_end_and_renamed_after_it() {
    every_way(30_200, What::FolderRenamed);
}

#[test]
fn bb_a_folder_moved_before_the_pages_end_and_changed_in_place_after_it() {
    every_way(30_250, What::FolderChanged);
}

/// (y), the feed: a new file's page ends before the changes of the two
/// folders above it, and the upper one is trashed before the next page.
/// Its marker reaches the file, since the page told of both folders.
#[test]
fn y_a_new_file_whose_folders_come_after_the_pages_end() {
    for restart in [false, true] {
        let (mut w, mut e) = setup(30_300, VolumeRules::LINUX);
        w.remote.limits.page_max = 1;
        w.remote.client_write(&["keep.txt"], b"k");
        settle(&mut w, &mut e);
        let from = w.remote.log.len();
        w.remote.client_write(&["top", "mid", "f.txt"], b"f");
        w.remote.client_change_folder(&["top", "mid"]);
        w.remote.client_change_folder(&["top"]);
        let ids = [&["top"][..], &["top", "mid"], &["top", "mid", "f.txt"]]
            .map(|p| w.remote.id_at(p).expect("there"));
        one_page(&mut w, &mut e);
        for id in &ids {
            assert!(held(&e, id).is_some(), "told in one page: {id:?}");
        }
        if restart {
            e = restarted(e);
        }
        w.remote.client_delete(&["top"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        for id in &ids {
            assert!(held(&e, id).is_none(), "nothing kept aside: {id:?}");
        }
        assert!(!w.fs.exists(&["top"]));
        assert_eq!(writes_since(&w, from), Vec::<String>::new());
    }
}

/// (y), a first listing: the page holds a file whose two folders have
/// higher ids, and the upper one is trashed before the next page.
#[test]
fn y_a_listed_file_whose_folders_come_in_a_later_page() {
    for restart in [false, true] {
        let (mut w, mut e) = setup(30_400, VolumeRules::LINUX);
        w.remote.limits.page_max = 1;
        w.remote.client_write(&["f.txt"], b"f");
        w.remote.client_mkdir(&["top", "mid"]);
        w.remote.client_move(&["f.txt"], &["top", "mid", "f.txt"]);
        w.remote.client_write(&["keep.txt"], b"k");
        let ids = [&["top"][..], &["top", "mid"], &["top", "mid", "f.txt"]]
            .map(|p| w.remote.id_at(p).expect("there"));
        // The first page is the root, the second the file.
        let mut steps = 0;
        while w.remote.log.iter().filter(|r| *r == "tree").count() < 2 {
            e.step(&mut w.env()).expect("no store failure");
            steps += 1;
            assert!(steps < BOUND, "the listing starts");
        }
        for id in &ids {
            assert!(held(&e, id).is_some(), "told in one page: {id:?}");
        }
        if restart {
            e = restarted(e);
        }
        w.remote.client_delete(&["top"]);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        for id in &ids {
            assert!(held(&e, id).is_none(), "nothing kept aside: {id:?}");
        }
        assert!(!w.fs.exists(&["top"]));
        assert_eq!(writes_since(&w, 0), Vec::<String>::new());
    }
}

/// (y), `list`: a folder is restored, a page passes the restore's number,
/// and the folder changes once more. It comes with `list` all the same, so
/// what is in it, which has only old numbers, is listed and comes back.
#[test]
fn y_a_restored_folder_changed_after_the_pages_end_comes_with_its_contents() {
    for restart in [false, true] {
        let (mut w, mut e) = setup(30_500, VolumeRules::LINUX);
        w.remote.limits.page_max = 1;
        w.remote.client_write(&["d", "x.txt"], b"x");
        w.remote.client_write(&["keep.txt"], b"k");
        settle(&mut w, &mut e);
        let d = w.remote.id_at(&["d"]).expect("there");
        w.remote.client_delete(&["d"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(!w.fs.exists(&["d"]));
        let from = w.remote.log.len();
        w.remote.client_restore(&d);
        w.remote.client_write(&["other.txt"], b"other");
        w.remote.client_change_folder(&["d"]);
        one_page(&mut w, &mut e);
        assert!(held(&e, &d).is_none(), "the page passed the restore");
        if restart {
            e = restarted(e);
        }
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(w.fs.read_file(&["d", "x.txt"]).as_deref(), Some(&b"x"[..]));
        assert_converged(&w, &e);
        assert_eq!(writes_since(&w, from), Vec::<String>::new());
    }
}

// ----- entries a device kept from before (bb) ---------------------------------

/// A device that read its feed from a Hearth before (bb): `f.txt` and
/// `g.txt` moved into a folder and were edited after the page's end, and
/// the folder was trashed. Hearth has neither; the device holds both at
/// their old places, takes them for synced, and is at rest.
fn with_two_stale_files(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.limits.page_max = 1;
    w.remote.silent_on_moves_between_pages = true;
    w.remote.client_mkdir(&["into"]);
    w.remote.client_write(&["f.txt"], b"f");
    w.remote.client_write(&["g.txt"], b"g");
    w.remote.client_write(&["keep.txt"], b"k");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.client_move(&["f.txt"], &["into", "f.txt"]);
    w.remote.client_move(&["g.txt"], &["into", "g.txt"]);
    w.remote.client_write(&["other.txt"], b"other");
    w.remote.client_write(&["into", "f.txt"], b"f edited");
    w.remote.client_write(&["into", "g.txt"], b"g edited");
    one_page(&mut w, &mut e);
    w.remote.client_delete(&["into"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.silent_on_moves_between_pages = false;
    for f in ["f.txt", "g.txt"] {
        assert!(w.fs.exists(&[f]), "{f} was kept: the fault (bb) ends");
        assert_eq!(w.remote.id_at(&[f]), None, "{f} is in Hearth's trash");
    }
    (w, e)
}

/// The person deletes the one stale file; the device settles. Gives where
/// the log stood before.
fn delete_one_stale_file(w: &mut World, e: &mut Engine<MemStore>) -> usize {
    let from = w.remote.log.len();
    w.fs.remove(&["f.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(w, e);
    eprintln!(
        "requests {:?}\nHearth {:?}\ndisk {:?}",
        &w.remote.log[from..],
        w.remote.files().keys().collect::<Vec<_>>(),
        w.fs.user_files().keys().collect::<Vec<_>>()
    );
    from
}

/// What happens today: the delete is answered 404, the feed does not
/// explain it, and the mount is listed afresh without its base (6.6 rule
/// 9, 6.8 `invalid`: what is only on the device is uploaded). The other
/// stale file, which somebody trashed on Hearth, goes up as a new file.
/// Nothing is lost, and the file the person deleted stays deleted.
#[test]
fn a_stale_file_deleted_lists_the_mount_afresh_and_loses_nothing() {
    let (mut w, mut e) = with_two_stale_files(30_600);
    let from = delete_one_stale_file(&mut w, &mut e);
    assert!(w.remote.log[from..].iter().any(|r| r == "tree"), "listed");
    assert_eq!(
        writes_since(&w, from),
        ["delete_file", "create_file"],
        "one delete, not repeated, and the neighbour's upload"
    );
    assert!(!w.fs.exists(&["f.txt"]) && w.remote.id_at(&["f.txt"]).is_none());
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"f", b"g", b"k", b"f edited", b"g edited"]);
    assert_empty(&conflict_copies(&w));
}

/// What a person would want of the same: the neighbour, trashed on Hearth
/// and never touched here, is not made again on Hearth.
#[test]
#[ignore = "the neighbour goes up as new after an unexplained 404: reported, not repaired"]
fn a_stale_files_neighbour_is_not_uploaded_as_new() {
    let (mut w, mut e) = with_two_stale_files(30_600);
    delete_one_stale_file(&mut w, &mut e);
    assert_eq!(
        w.remote.id_at(&["g.txt"]),
        None,
        "g.txt came back on Hearth"
    );
}
