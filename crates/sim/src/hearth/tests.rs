//! Table tests of the simulated server, one group per section of the
//! contract (docs/sync-api.md with its changelog entries 2026-11-25 (f),
//! 2026-11-26 (g) and 2026-11-27 (l)), written from
//! the document's own rules and examples. Until the shared request
//! scripts exist (sync-api.md 17, 20.6; gate G3) these and a reader's eye
//! are what keeps this server to the contract (finding 14 of the review).

use std::collections::BTreeSet;

use hearth_sync_core::ids::{Cursor, Etag, Hash, Kind, MountId, RemoteId};
use hearth_sync_core::remote::{
    Change, E2eePolicy, ErrorCode, FileCondition, FinishAnswer, GoneReason, MoveCondition,
    MoveRequest, RemoteError, UploadStart, UploadState, UploadTarget,
};

use super::{Answer, Caller, GUARD_PERIOD_US, Hearth, Refusal, Request, Service, rid};
use crate::clock::WorldTime;
use crate::testing::assert_none;

/// A Hearth with a home mount and one share, `Team`, with every right,
/// trash and versions.
/// The Hearth of the table tests, with the largest `pageMax` a run may
/// have, so a test reads up to sixteen changes in one page; paging itself
/// has tests of its own (`feed` follows every page).
fn hearth() -> Hearth {
    let mut h = Hearth::new(
        WorldTime::new(),
        1,
        &[crate::scenario::MountSpec::share("Team", 31, true, true)],
    );
    h.page_max = 16;
    h
}

fn home() -> MountId {
    MountId("home".into())
}

fn share() -> MountId {
    MountId("share:1".into())
}

fn id_at(h: &Hearth, path: &str) -> RemoteId {
    rid(h
        .at_path(path)
        .unwrap_or_else(|| panic!("nothing at {path}")))
}

fn etag_at(h: &Hearth, path: &str) -> Etag {
    let id = h.at_path(path).expect("a file");
    Etag(
        h.state.entries[&id]
            .etag
            .clone()
            .expect("a file has an etag"),
    )
}

/// The status and code of a refusal.
fn refused<T: std::fmt::Debug>(r: Result<T, RemoteError>) -> (u16, ErrorCode) {
    match r {
        Err(RemoteError::Api(e)) => (e.status, e.code),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// A listing's cursor for a mount.
fn cursor(h: &Hearth, mount: &MountId) -> Cursor {
    h.tree(mount, None, None, h.page_max)
        .expect("a listing")
        .cursor
}

/// The feed from a cursor, every page of it in the run's `pageMax`:
/// (kind of change, id, list flag) and the cursor after the last page.
fn feed(h: &Hearth, mount: &MountId, c: &Cursor) -> (Vec<(String, String, bool)>, Cursor) {
    let mut out = Vec::new();
    let mut c = c.clone();
    loop {
        let page = h.changes(mount, &c, h.page_max).expect("a page");
        out.extend(page.changes.iter().map(|c| match c {
            Change::Upsert(e) => ("upsert".to_owned(), e.id.0.clone(), e.list),
            Change::Gone { id, reason, .. } => (format!("gone {reason:?}"), id.0.clone(), false),
            Change::Policy { seq, e2ee } => (format!("policy {e2ee:?}"), seq.to_string(), false),
        }));
        c = page.cursor;
        if !page.more {
            return (out, c);
        }
    }
}

fn start(id: &str, target: UploadTarget, bytes: &[u8]) -> UploadStart {
    UploadStart {
        id: id.to_owned(),
        target,
        size: bytes.len() as u64,
        hash: Hash::of(bytes),
        chunk_size: 1024,
        mtime_us: 5,
        exec: false,
    }
}

fn send_chunks(h: &mut Hearth, id: &str, bytes: &[u8]) {
    for (n, chunk) in (1u64..).zip(bytes.chunks(1024)) {
        h.upload_chunk(id, n, chunk, Hash::of(chunk))
            .expect("a chunk");
    }
}

// ----- 1.4, 6.8, R22, R29: ids, epochs, a restored server -------------------

#[test]
fn ids_are_never_given_out_twice_after_a_restore() {
    let mut h = hearth();
    h.take_backup();
    assert!(h.web_mkdir("made-after-the-backup"));
    let lost = h.at_path("made-after-the-backup").unwrap();
    assert!(h.restore());
    assert!(h.at_path("made-after-the-backup").is_none());
    assert!(h.web_mkdir("made-after-the-restore"));
    let new = h.at_path("made-after-the-restore").unwrap();
    // R22, part 1: new epochs move the id sequence on by 2^32, so the
    // lineage the restore lost is not reached.
    assert!(new > lost, "the id {lost} is not given to another entry");
    assert!(new - lost >= (1 << 32) - 1);
    // A second restore of the same backup moves it on again.
    assert!(h.restore());
    assert!(h.web_mkdir("again"));
    assert!(h.at_path("again").unwrap() > new);
}

#[test]
fn a_restore_changes_the_epoch_and_expires_every_cursor() {
    let mut h = hearth();
    h.take_backup();
    let c = cursor(&h, &home());
    assert!(h.restore());
    assert_eq!(refused(h.changes(&home(), &c, 10)).0, 410);
    let Err(RemoteError::Api(e)) = h.changes(&home(), &c, 10) else {
        panic!()
    };
    assert_eq!(e.details.reason.as_deref(), Some("epoch"));
}

#[test]
fn a_restore_by_hand_answers_ahead_until_the_guard_finds_it() {
    let mut h = hearth();
    h.take_backup();
    assert!(h.web_mkdir("a"));
    let made = id_at(&h, "a");
    let c = cursor(&h, &home());
    let tag = h.tag();
    assert!(h.restore_by_hand());
    // The epoch stands, the head went back: the cursor is ahead (6.8).
    let Err(RemoteError::Api(e)) = h.changes(&home(), &c, 10) else {
        panic!()
    };
    assert_eq!(
        (e.status, e.details.reason.as_deref()),
        (410, Some("ahead"))
    );
    // The entry of the lost lineage is a 404 with no marker (6.6 rule 8).
    assert_eq!(refused(h.entry_info(&made)).0, 404);
    // Nothing in the mounts answer changed, so neither did its tag.
    assert_eq!(h.tag(), tag);
    // G1: at the next start the guard makes new epochs.
    h.restart();
    let Err(RemoteError::Api(e)) = h.changes(&home(), &c, 10) else {
        panic!()
    };
    assert_eq!(e.details.reason.as_deref(), Some("epoch"));
    assert_ne!(h.tag(), tag, "an epoch is part of the mounts answer");
}

/// 6.8, "what the guard does not catch": until the guard runs, the server
/// serves the database as it was put back. An id and a number the lost
/// lineage gave out are given again: the answers "that cannot be true" of
/// 6.6 rule 9, which a device must survive (R22, part 3).
#[test]
fn before_the_guard_runs_an_id_and_a_number_can_be_given_again() {
    let mut h = hearth();
    h.take_backup();
    assert!(h.web_mkdir("lost"));
    let lost = h.at_path("lost").unwrap();
    let lost_seq = h.state.entries[&lost].seq;
    let c = cursor(&h, &home());
    assert!(h.restore_by_hand());
    assert!(h.web_mkdir("other"));
    let other = h.at_path("other").unwrap();
    assert_eq!(other, lost, "the id of the lost lineage, for another entry");
    assert_eq!(h.state.entries[&other].seq, lost_seq);
    // The head has caught up with the device's cursor, in the same epoch:
    // the cursor reads on and is told nothing of what it missed. Only the
    // guard ends that.
    assert_none(&h.changes(&home(), &c, 10).unwrap().changes);
    assert_eq!(h.guard_due_us(), Some(h.time.now_us() + GUARD_PERIOD_US));
    h.time.advance(GUARD_PERIOD_US * 1000);
    let _ = h.request(&Request::Hello);
    assert_eq!(h.guard_due_us(), None);
    let Err(RemoteError::Api(e)) = h.changes(&home(), &c, 10) else {
        panic!()
    };
    assert_eq!(e.details.reason.as_deref(), Some("epoch"));
    // From here on ids are far from the lost lineage's again.
    assert!(h.web_mkdir("after"));
    assert!(h.at_path("after").unwrap() - lost >= (1 << 32) - 1);
}

// ----- 4, 6.10: R30, R31, R37 --------------------------------------------------

/// R37: a removal behind Hearth's back is `deleted` on a mount with a
/// trash too, and the content is not in the trash.
#[test]
fn a_removal_behind_hearths_back_is_deleted_whatever_the_mount_says() {
    let mut h = hearth();
    assert!(h.web_write("f", b"bytes".to_vec(), true));
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/g", b"more".to_vec(), true));
    let c = cursor(&h, &home());
    let (f, d) = (id_at(&h, "f"), id_at(&h, "d"));
    assert!(h.backend_delete("f"));
    assert!(h.backend_delete("d"));
    let (changes, _) = feed(&h, &home(), &c);
    assert_eq!(
        changes,
        vec![
            ("gone Deleted".to_owned(), f.0.clone(), false),
            ("gone Deleted".to_owned(), d.0.clone(), false),
        ],
        "one marker each, `deleted`, nothing for what was in the folder"
    );
    assert!(h.trash_hashes().is_empty(), "it is not in the trash");
    assert!(!h.web_restore("f"));
    assert!(!h.backend_delete(""), "never a mount's root");
}

/// R37: an id never changes kind.
#[test]
fn a_change_of_kind_behind_hearths_back_is_a_removal_and_a_new_id() {
    let mut h = hearth();
    assert!(h.web_write("x", b"a file".to_vec(), true));
    let old = id_at(&h, "x");
    let c = cursor(&h, &home());
    assert!(h.backend_retype("x", Vec::new()));
    let new = id_at(&h, "x");
    assert_ne!(new, old);
    let page = h.changes(&home(), &c, 10).unwrap();
    let [
        Change::Gone {
            id,
            seq: gone_seq,
            reason,
        },
        Change::Upsert(e),
    ] = &page.changes[..]
    else {
        panic!("the marker first, then the new entry: {:?}", page.changes);
    };
    assert_eq!((id, *reason), (&old, GoneReason::Deleted));
    assert_eq!(
        (e.id.clone(), e.kind, e.seq),
        (new.clone(), Kind::Folder, gone_seq + 1)
    );
    // And back: a file found where the folder was has no hash until the
    // hashing job runs (6.10).
    let c = page.cursor;
    assert!(h.backend_retype("x", b"now a file".to_vec()));
    let page = h.changes(&home(), &c, 10).unwrap();
    let [Change::Gone { id, .. }, Change::Upsert(e)] = &page.changes[..] else {
        panic!("{:?}", page.changes);
    };
    assert_eq!(id, &new);
    assert_eq!((e.kind, e.hash), (Kind::File, None));
    assert_ne!(e.id, new);
    assert_ne!(e.id, old);
}

/// R31: a mount whose storage is down stays in the list with the tag
/// unchanged; reading and writing contents there is 503 `unavailable`;
/// the feed and the other mounts answer.
#[test]
fn a_storage_that_is_down_keeps_its_mount_and_refuses_contents() {
    let mut h = hearth();
    assert!(h.web_write("Team/f", b"in the share".to_vec(), true));
    assert!(h.web_write("mine", b"at home".to_vec(), true));
    let (tag, mounts) = (h.tag(), h.request(&Request::Mounts).unwrap());
    let c = cursor(&h, &share());
    let (f, team) = (id_at(&h, "Team/f"), id_at(&h, "Team"));
    assert!(h.set_storage_down("Team", true));
    assert_eq!(h.tag(), tag);
    assert_eq!(
        format!("{mounts:?}"),
        format!("{:?}", h.request(&Request::Mounts).unwrap())
    );
    let read = |h: &mut Hearth, path: &str| {
        h.request(&Request::Read {
            id: id_at(h, path),
            etag: etag_at(h, path),
            offset: 0,
            len: 100,
        })
        .map(|_| ())
    };
    assert_eq!(
        refused(read(&mut h, "Team/f")),
        (503, ErrorCode::Unavailable)
    );
    let create = Request::CreateFile {
        parent: team,
        name: "new".into(),
        body: b"x".to_vec(),
        hash: Hash::of(b"x"),
        mtime_us: 0,
        exec: false,
    };
    assert_eq!(
        refused(h.request(&create).map(|_| ())),
        (503, ErrorCode::Unavailable)
    );
    assert!(h.at_path("Team/new").is_none(), "nothing was made");
    // The database answers: the feed, one entry, a rename.
    assert!(h.changes(&share(), &c, 10).is_ok());
    assert!(h.request(&Request::Entry(f)).is_ok());
    // Home is untouched.
    assert!(read(&mut h, "mine").is_ok());
    assert!(h.set_storage_down("Team", false));
    assert!(read(&mut h, "Team/f").is_ok());
    assert!(h.request(&create).is_ok());
}

/// R30: the owner renames the shared folder's top. The recipient's mount
/// keeps its place, its name and its tag; the root entry takes a number
/// and is delivered once, and no change of the share is lost.
#[test]
fn the_owner_renaming_a_shares_top_changes_no_mount_and_loses_no_change() {
    let mut h = hearth();
    assert!(h.web_write("Team/f", b"one".to_vec(), true));
    let c = cursor(&h, &share());
    let (tag, root) = (h.tag(), id_at(&h, "Team"));
    assert!(h.web_write("Team/g", b"two".to_vec(), true));
    assert!(h.owner_moves_top("Team", "Their own name for it"));
    assert!(h.web_write("Team/h", b"three".to_vec(), true));
    assert_eq!(h.tag(), tag);
    assert_eq!(
        id_at(&h, "Team"),
        root,
        "the recipient's path still leads to it"
    );
    let page = h.changes(&share(), &c, 10).unwrap();
    let upserts: Vec<(String, bool)> = page
        .changes
        .iter()
        .map(|c| match c {
            Change::Upsert(e) => (e.name.clone(), e.list),
            Change::Gone { .. } => panic!("the root is still in its mount: no marker"),
            Change::Policy { .. } => panic!("a share's feed carries no policy item"),
        })
        .collect();
    assert_eq!(
        upserts,
        vec![
            ("g".to_owned(), false),
            ("Their own name for it".to_owned(), true),
            ("h".to_owned(), false),
        ]
    );
    assert!(!h.owner_moves_top("", "x"), "home has no other owner");
    assert!(!h.owner_moves_top("Team", "a/b"));
}

#[test]
fn cursors_are_sealed_and_expire_by_retention() {
    let mut h = hearth();
    let c = cursor(&h, &home());
    assert_eq!(
        refused(h.changes(&home(), &Cursor(format!("{}x", c.0)), 10)).0,
        400
    );
    assert_eq!(
        refused(h.changes(&share(), &c, 10)).0,
        400,
        "another mount's"
    );
    assert!(h.web_mkdir("a"));
    h.expire_cursors();
    let Err(RemoteError::Api(e)) = h.changes(&home(), &c, 10) else {
        panic!()
    };
    assert_eq!(
        (e.status, e.details.reason.as_deref()),
        (410, Some("retention"))
    );
}

// ----- 6.2, 6.3, 6.10: the feed ------------------------------------------------

#[test]
fn the_feed_gives_each_entry_once_in_its_present_state() {
    let mut h = hearth();
    let c0 = cursor(&h, &home());
    assert!(h.web_write("f", b"one".to_vec(), true));
    assert!(h.web_write("f", b"two".to_vec(), false));
    assert!(h.web_mkdir("d"));
    let (changes, c1) = feed(&h, &home(), &c0);
    assert_eq!(
        changes.len(),
        2,
        "a file edited twice comes once: {changes:?}"
    );
    assert!(changes.iter().all(|(k, _, list)| k == "upsert" && !list));
    // Nothing new: an empty page, and reading again gives the same (F2).
    assert_none(&feed(&h, &home(), &c1).0);
    assert_eq!(feed(&h, &home(), &c0).0, changes);
}

#[test]
fn a_page_never_ends_between_equal_numbers_and_limits_are_checked() {
    let mut h = hearth();
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/f", b"x".to_vec(), true));
    let c0 = cursor(&h, &home());
    assert!(h.web_delete("d"));
    assert!(h.web_mkdir("e"));
    let page = h.changes(&home(), &c0, 1).unwrap();
    assert_eq!(page.changes.len(), 1);
    assert!(page.more);
    assert_eq!(refused(h.changes(&home(), &c0, 0)).0, 422);
    assert_eq!(refused(h.changes(&home(), &c0, h.page_max + 1)).0, 422);
    assert_eq!(refused(h.tree(&home(), None, None, 0)).0, 422);
}

/// 6.3: a page never ends between two changes of one number (review N31,
/// N36: the test above has no two). Two entries are given one number by
/// hand, as one act numbering several entries would; a page of two
/// that would end between them takes the third as well.
#[test]
fn a_page_takes_every_change_of_the_number_it_would_end_on() {
    let mut h = hearth();
    let c0 = cursor(&h, &home());
    for name in ["a", "b", "c"] {
        assert!(h.web_write(name, name.as_bytes().to_vec(), true));
    }
    let b = id_at(&h, "b").0.parse::<u64>().unwrap();
    let c = id_at(&h, "c").0.parse::<u64>().unwrap();
    let seq_c = h.state.entries[&c].seq;
    h.state.entries.get_mut(&b).unwrap().seq = seq_c;
    let page = h.changes(&home(), &c0, 2).unwrap();
    assert_eq!(
        page.changes.len(),
        3,
        "the page does not end between b and c"
    );
    assert!(!page.more);
    // The next page from the cursor of one that ended on that number
    // has neither of them again.
    let (rest, _) = feed(&h, &home(), &page.cursor);
    assert!(rest.is_empty(), "{rest:?}");
}

/// One page of home's feed: each upsert's name, number, parent and `list`,
/// and whether more follows.
type Told = (String, u64, Option<RemoteId>, bool);

fn told(h: &Hearth, c: &Cursor, limit: u32) -> (Vec<Told>, Cursor, bool) {
    let page = h.changes(&home(), c, limit).expect("a page");
    let upserts = page
        .changes
        .into_iter()
        .map(|c| match c {
            Change::Upsert(e) => (e.name, e.seq, e.parent, e.list),
            other => panic!("only upserts here: {other:?}"),
        })
        .collect();
    (upserts, page.cursor, page.more)
}

/// Changelog (bb), the server's own case: an entry moves inside the mount
/// and changes once more, and a page ends between the two. The page tells
/// of it where it is now, numbered with the page's end, on top of the
/// limit; its own change comes in the next page.
#[test]
fn a_page_between_a_move_and_the_next_change_tells_of_the_moved_entry() {
    for folder in [false, true] {
        let mut h = hearth();
        assert!(h.web_mkdir("into"));
        assert!(h.web_mkdir("dir"));
        assert!(h.web_write("dir/x", b"x".to_vec(), true));
        assert!(h.web_write("f", b"f".to_vec(), true));
        let into = id_at(&h, "into");
        let c0 = cursor(&h, &home());
        let name = if folder { "dir" } else { "f" };
        assert!(h.web_rename(name, &format!("into/{name}")));
        assert!(h.web_write("other", b"o".to_vec(), true));
        let end = h.state.storages[&h.mount("home").unwrap().storage].head;
        if folder {
            // A change that is no move, as its encryption turned on.
            let id = h.at_path("into/dir").unwrap();
            let storage = h.state.entries[&id].storage.clone();
            let seq = h.next_seq(&storage);
            h.state.entries.get_mut(&id).unwrap().seq = seq;
        } else {
            assert!(h.web_write("into/f", b"edited".to_vec(), false));
        }
        let (changes, c1, more) = told(&h, &c0, 1);
        assert!(more);
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert_eq!((changes[0].0.as_str(), changes[0].1), ("other", end));
        assert_eq!(
            changes[1],
            (name.to_owned(), end, Some(into.clone()), folder),
            "as it is now, with the page's number"
        );
        let (changes, _, more) = told(&h, &c1, 1);
        assert!(!more);
        assert_eq!(
            changes,
            vec![(name.to_owned(), end + 1, Some(into.clone()), folder)],
            "its own change follows"
        );
        // The folder it moved into leaves before the next page: the one
        // marker is the folder's, which now covers it.
        assert!(h.web_delete("into"));
        let (changes, _) = feed(&h, &home(), &c1);
        assert_eq!(
            changes,
            vec![(format!("gone {:?}", GoneReason::Trashed), into.0, false)]
        );
    }
}

/// Changelog (y): a page that is not the last carries the folders above
/// its entries whose own number is after its end, the upper one first; and
/// so does a page of a listing for the folders the paging reaches later.
#[test]
fn a_page_carries_the_folders_above_its_entries() {
    let mut h = hearth();
    assert!(h.web_write("f", b"x".to_vec(), true));
    let c0 = cursor(&h, &home());
    assert!(h.web_mkdir("top"));
    assert!(h.web_mkdir("top/mid"));
    assert!(h.web_rename("f", "top/mid/f"));
    for path in ["top/mid", "top"] {
        let id = h.at_path(path).unwrap();
        let storage = h.state.entries[&id].storage.clone();
        let seq = h.next_seq(&storage);
        h.state.entries.get_mut(&id).unwrap().seq = seq;
    }
    let (changes, _, more) = told(&h, &c0, 1);
    assert!(more);
    let names: Vec<&str> = changes.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["f", "top", "mid"]);
    assert!(changes.iter().all(|c| c.1 == changes[0].1), "{changes:?}");
    // The listing goes by id: the file is older than both folders.
    let first = h.tree(&home(), None, None, 2).unwrap();
    let names: Vec<&str> = first
        .entries
        .iter()
        .skip(1)
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["f", "top", "mid"],
        "the root, the file, its folders"
    );
    let second = h.tree(&home(), None, first.page.as_deref(), 2).unwrap();
    let names: Vec<&str> = second.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["top", "mid"], "they come again in their own page");
    // Listed from the upper folder, that folder is no news.
    let mid = id_at(&h, "top/mid");
    let below = h.tree(&home(), Some(&mid), None, 1).unwrap();
    assert_eq!(below.entries.len(), 1, "{:?}", below.entries);
}

/// Changelog (y): `list` is on a folder a restore placed also when the
/// restore came before the cursor and the folder changed once more since.
#[test]
fn a_placed_folder_carries_list_wherever_the_cursor_stands() {
    let mut h = hearth();
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/f", b"x".to_vec(), true));
    assert!(h.web_delete("d"));
    assert!(h.web_restore("d"));
    let c = cursor(&h, &home());
    let id = h.at_path("d").unwrap();
    let storage = h.state.entries[&id].storage.clone();
    let seq = h.next_seq(&storage);
    h.state.entries.get_mut(&id).unwrap().seq = seq;
    let (changes, _) = feed(&h, &home(), &c);
    assert_eq!(changes, vec![("upsert".to_owned(), rid(id).0, true)]);
}

/// The run's `pageMax` is one of the small choices and is announced as
/// such (review N4: with 1000 no run ever had a second page).
#[test]
fn the_page_size_is_small_and_announced() {
    let h = hearth();
    assert!(super::PAGE_MAX_CHOICES.contains(&h.page_max));
    let seeds: std::collections::BTreeSet<u32> = (0..64)
        .map(|seed| Hearth::new(WorldTime::new(), seed, &[]).page_max)
        .collect();
    assert!(seeds.len() > 1, "the seed chooses among them");
}

#[test]
fn a_delete_is_one_marker_and_a_restore_from_the_trash_an_upsert_with_list() {
    let mut h = hearth();
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/f", b"x".to_vec(), true));
    let folder = id_at(&h, "d");
    let c0 = cursor(&h, &home());
    assert!(h.web_delete("d"));
    let (changes, c1) = feed(&h, &home(), &c0);
    assert_eq!(
        changes,
        vec![(
            format!("gone {:?}", GoneReason::Trashed),
            folder.0.clone(),
            false
        )],
        "one marker, for the folder itself (6.10)"
    );
    assert!(h.web_restore("d"));
    assert!(
        h.at_path("d/f").is_some(),
        "what went with it comes back with it"
    );
    let (changes, _) = feed(&h, &home(), &c1);
    assert_eq!(changes, vec![("upsert".to_owned(), folder.0, true)]);
    assert!(
        !h.web_restore("d"),
        "nothing of that name is in the trash now"
    );
}

#[test]
fn a_move_inside_a_mount_gives_no_marker_unless_the_entry_left_later() {
    let mut h = hearth();
    assert!(h.web_mkdir("a"));
    assert!(h.web_mkdir("b"));
    assert!(h.web_write("a/f", b"x".to_vec(), true));
    let file = id_at(&h, "a/f");
    let c0 = cursor(&h, &home());
    assert!(h.web_rename("a/f", "b/f"));
    let (changes, _) = feed(&h, &home(), &c0);
    assert_eq!(changes, vec![("upsert".to_owned(), file.0.clone(), false)]);
    // The folder it was moved into leaves: now the inner marker is
    // delivered too (changelog 2026-11-24 (b)).
    assert!(h.web_delete("b"));
    let (changes, _) = feed(&h, &home(), &c0);
    assert!(
        changes
            .iter()
            .any(|(k, id, _)| k.starts_with("gone") && *id == file.0),
        "{changes:?}"
    );
}

/// R23, test N-cross: numbers never cross storages.
#[test]
fn a_folder_moved_to_another_storage_is_numbered_anew_with_all_it_carries() {
    let mut h = hearth();
    // Raise home's numbers well above the share's.
    for i in 0..20 {
        assert!(h.web_mkdir(&format!("pad{i}")));
    }
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/f", b"x".to_vec(), true));
    assert!(h.web_write("d/g", b"y".to_vec(), true));
    let (folder, f, g) = (id_at(&h, "d"), id_at(&h, "d/f"), id_at(&h, "d/g"));
    let ch = cursor(&h, &home());
    let cs = cursor(&h, &share());
    let head_before = h.state.storages["home:2"].head;
    assert!(h.web_rename("d", "Team/d"));
    // The old mount: one marker, `moved`.
    let (changes, _) = feed(&h, &home(), &ch);
    assert_eq!(
        changes,
        vec![(
            format!("gone {:?}", GoneReason::Moved),
            folder.0.clone(),
            false
        )]
    );
    // The new mount: the folder with `list`, and everything it carries,
    // through the feed, above every cursor made before the move.
    let (changes, _) = feed(&h, &share(), &cs);
    let ids: Vec<&str> = changes.iter().map(|(_, id, _)| id.as_str()).collect();
    assert_eq!(ids.len(), 3);
    for id in [&folder, &f, &g] {
        assert!(ids.contains(&id.0.as_str()));
    }
    assert!(changes.iter().any(|(_, id, list)| *id == folder.0 && *list));
    let numbers: Vec<u64> = [&folder, &f, &g]
        .iter()
        .map(|id| h.state.entries[&id.0.parse::<u64>().unwrap()].seq)
        .collect();
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        vec![head_before + 1, head_before + 2, head_before + 3],
        "consecutive numbers of the new storage"
    );
    // "Unchanged since" compares numbers and a cursor of one storage.
    let stale = cs;
    assert_eq!(refused(h.delete_folder(&folder, &stale)).0, 412);
    let fresh = cursor(&h, &share());
    assert!(h.delete_folder(&folder, &fresh).is_ok());
}

// ----- 6.4, 6.7: listings and the wait ---------------------------------------------

#[test]
fn a_listing_pages_by_id_and_a_page_value_belongs_to_its_listing() {
    let mut h = hearth();
    for i in 0..5 {
        assert!(h.web_write(&format!("f{i}"), vec![i], true));
    }
    assert!(h.web_mkdir("Team/sub"));
    let first = h.tree(&home(), None, None, 2).unwrap();
    assert_eq!(first.entries.len(), 2);
    let token = first.page.expect("more pages");
    let second = h.tree(&home(), None, Some(&token), 2).unwrap();
    assert_eq!(second.cursor, first.cursor, "the cursor of the first page");
    // The same value for another mount or another root is refused.
    assert_eq!(refused(h.tree(&share(), None, Some(&token), 2)).0, 400);
    assert_eq!(
        refused(h.tree(&home(), None, Some("p1.nonsense"), 2)).0,
        400
    );
    // An hour later it has aged.
    h.time.advance(3_601_000_000_000);
    assert_eq!(refused(h.tree(&home(), None, Some(&token), 2)).0, 400);
}

#[test]
fn the_wait_answers_on_news_and_checks_its_arguments() {
    let mut h = hearth();
    let c = cursor(&h, &home());
    let tag = h.tag();
    let quiet = h.wait(&[(home(), c.clone())], &tag, 30).unwrap();
    assert!(quiet.changed.is_empty() && !quiet.mounts_changed);
    assert!(h.web_mkdir("a"));
    let news = h.wait(&[(home(), c.clone())], &tag, 30).unwrap();
    assert_eq!(news.changed, vec![home()]);
    assert!(h.set_share_present("Team", false));
    assert!(
        h.wait(&[(home(), c.clone())], &tag, 30)
            .unwrap()
            .mounts_changed
    );
    assert_eq!(refused(h.wait(&[], &tag, 30)).0, 422);
    assert_eq!(refused(h.wait(&[(home(), c)], &tag, 56)).0, 422);
}

// ----- 7: reading contents ------------------------------------------------------------

#[test]
fn a_read_needs_the_present_etag_and_a_range_inside_the_file() {
    let mut h = hearth();
    assert!(h.web_write("f", b"0123456789".to_vec(), true));
    let (id, etag) = (id_at(&h, "f"), etag_at(&h, "f"));
    let part = h.read(&id, &etag, 2, 3).unwrap();
    assert_eq!((part.bytes.as_slice(), part.total), (&b"234"[..], 10));
    assert_eq!(refused(h.read(&id, &etag, 10, 1)).0, 416);
    assert!(h.web_write("f", b"new".to_vec(), false));
    assert_eq!(refused(h.read(&id, &etag, 0, 3)).0, 412);
}

// ----- 8, 9: writes --------------------------------------------------------------------

#[test]
fn a_refused_write_changes_nothing_and_carries_the_present_entry() {
    let mut h = hearth();
    assert!(h.web_write("f", b"one".to_vec(), true));
    let id = id_at(&h, "f");
    let old = etag_at(&h, "f");
    assert!(h.web_write("f", b"two".to_vec(), false));
    let head = h.change_mark();
    let r = h.replace(
        &id,
        &FileCondition::IfMatch(old),
        b"mine",
        Hash::of(b"mine"),
        1,
    );
    let Err(RemoteError::Api(e)) = r else {
        panic!()
    };
    assert_eq!(e.status, 412);
    assert_eq!(e.details.failed.as_deref(), Some("ifMatch"));
    assert_eq!(
        e.details.entry.and_then(|x| x.etag),
        Some(etag_at(&h, "f")),
        "8.4: the entry as it is now"
    );
    assert_eq!(h.change_mark(), head, "no number taken");
    assert_eq!(h.content_at("f").as_deref(), Some(&b"two"[..]));
}

#[test]
fn creates_are_one_winner_per_name_and_a_wrong_hash_is_refused() {
    let mut h = hearth();
    let root = id_at(&h, "");
    assert!(
        h.create_file(&root, "f", b"a", Hash::of(b"a"), 1, false)
            .is_ok()
    );
    assert_eq!(
        refused(h.create_file(&root, "f", b"b", Hash::of(b"b"), 1, false)),
        (409, ErrorCode::Exists)
    );
    assert_eq!(
        refused(h.create_file(&root, "g", b"b", Hash::of(b"other"), 1, false)).0,
        422
    );
    assert!(h.at_path("g").is_none());
    assert_eq!(refused(h.make_folder(&root, "f")).0, 409);
    let too_big = vec![0u8; 20_000];
    assert_eq!(
        refused(h.create_file(&root, "big", &too_big, Hash::of(&too_big), 1, false)).0,
        413
    );
}

#[test]
fn the_same_write_again_changes_nothing() {
    let mut h = hearth();
    assert!(h.web_write("f", b"one".to_vec(), true));
    let id = id_at(&h, "f");
    let etag = etag_at(&h, "f");
    let mtime = h.state.entries[&h.at_path("f").unwrap()].mtime_us;
    let head = h.change_mark();
    let e = h
        .replace(
            &id,
            &FileCondition::IfMatch(etag.clone()),
            b"one",
            Hash::of(b"one"),
            mtime,
        )
        .unwrap();
    assert_eq!((e.etag, h.change_mark()), (Some(etag), head), "9.2");
}

#[test]
fn hash_conditions_work_and_an_unknown_hash_says_so() {
    let mut h = hearth();
    assert!(h.web_write("f", b"one".to_vec(), true));
    let id = id_at(&h, "f");
    assert_eq!(
        refused(h.delete_file(&id, &FileCondition::IfHash(Hash::of(b"other")))).0,
        412
    );
    assert!(h.backend_change("f", b"behind".to_vec()));
    assert_eq!(
        refused(h.delete_file(&id, &FileCondition::IfHash(Hash::of(b"behind")))),
        (409, ErrorCode::HashUnknown)
    );
    h.web_hash_all();
    assert!(
        h.delete_file(&id, &FileCondition::IfHash(Hash::of(b"behind")))
            .is_ok()
    );
}

#[test]
fn moves_keep_ids_answer_already_there_and_refuse_what_9_5_lists() {
    let mut h = hearth();
    assert!(h.web_mkdir("d"));
    assert!(h.web_mkdir("d/inner"));
    assert!(h.web_write("f", b"x".to_vec(), true));
    let (f, d, inner, root) = (
        id_at(&h, "f"),
        id_at(&h, "d"),
        id_at(&h, "d/inner"),
        id_at(&h, ""),
    );
    let etag = etag_at(&h, "f");
    let req = |parent: &RemoteId, name: &str, condition| MoveRequest {
        parent: parent.clone(),
        name: name.to_owned(),
        condition,
    };
    let moved = h
        .move_entry(
            &f,
            &req(
                &d,
                "g",
                MoveCondition::File(FileCondition::IfMatch(etag.clone())),
            ),
        )
        .unwrap();
    assert_eq!(moved.id, f, "the id stays");
    assert_ne!(moved.etag, Some(etag.clone()), "a file gets a new etag");
    // Already there: done, whatever the condition says (8.5).
    let head = h.change_mark();
    assert!(
        h.move_entry(
            &f,
            &req(&d, "g", MoveCondition::File(FileCondition::IfMatch(etag)))
        )
        .is_ok()
    );
    assert_eq!(h.change_mark(), head);
    let seq = h.state.entries[&h.at_path("d").unwrap()].seq;
    assert_eq!(
        refused(h.move_entry(&d, &req(&inner, "x", MoveCondition::Folder(seq)))),
        (409, ErrorCode::IntoItself)
    );
    assert_eq!(
        refused(h.move_entry(&d, &req(&root, "x", MoveCondition::Folder(seq + 9)))).0,
        412
    );
    assert_eq!(
        refused(h.move_entry(&root, &req(&d, "x", MoveCondition::Folder(1)))),
        (403, ErrorCode::MountRoot)
    );
    assert_eq!(
        refused(h.move_entry(&d, &req(&root, ".htaccess", MoveCondition::Folder(seq)))).0,
        422
    );
}

#[test]
fn a_folder_is_deleted_only_if_nothing_below_it_changed_since_the_cursor() {
    let mut h = hearth();
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/f", b"x".to_vec(), true));
    let d = id_at(&h, "d");
    let c = cursor(&h, &home());
    assert!(h.web_write("d/new", b"y".to_vec(), true));
    let Err(RemoteError::Api(e)) = h.delete_folder(&d, &c) else {
        panic!()
    };
    assert_eq!(
        (e.status, e.details.failed.as_deref()),
        (412, Some("unchangedSince"))
    );
    assert!(h.at_path("d/new").is_some());
    // An expired cursor is 412 as well, never 410 (9.7).
    h.expire_cursors();
    assert_eq!(refused(h.delete_folder(&d, &c)).0, 412);
    let c = cursor(&h, &home());
    assert_eq!(h.delete_folder(&d, &c).unwrap(), GoneReason::Trashed);
    assert_eq!(refused(h.delete_folder(&d, &c)).0, 404, "already deleted");
}

/// Finding 2 of the review: 9.5 and 9.7, "the entry or anything below it".
#[test]
fn a_lock_below_a_folder_stops_the_folders_move_and_delete() {
    let mut h = hearth();
    assert!(h.web_mkdir("d"));
    assert!(h.web_mkdir("d/sub"));
    assert!(h.web_write("d/sub/f", b"x".to_vec(), true));
    assert!(h.web_write("free", b"y".to_vec(), true));
    h.refuse_path("d/sub/f", Refusal::Locked);
    let (d, root) = (id_at(&h, "d"), id_at(&h, ""));
    let c = cursor(&h, &home());
    assert_eq!(refused(h.delete_folder(&d, &c)), (423, ErrorCode::Locked));
    let seq = h.state.entries[&h.at_path("d").unwrap()].seq;
    let req = MoveRequest {
        parent: root,
        name: "e".into(),
        condition: MoveCondition::Folder(seq),
    };
    assert_eq!(refused(h.move_entry(&d, &req)), (423, ErrorCode::Locked));
    assert!(h.at_path("d/sub/f").is_some());
    // A lock elsewhere is nobody else's business (I10).
    let free = id_at(&h, "free");
    assert!(
        h.delete_file(&free, &FileCondition::IfMatch(etag_at(&h, "free")))
            .is_ok()
    );
    assert!(h.unrefuse_path("d/sub/f"));
    assert!(h.delete_folder(&d, &c).is_ok());
}

/// 9.5's 423 counts the entry, the occupant, or what is below a folder:
/// a lock the operator set on a name nothing holds stops no move to it
/// (quick seed 20387).
#[test]
fn a_lock_on_a_free_name_stops_no_move_to_it() {
    let mut h = hearth();
    assert!(h.web_write("f", b"x".to_vec(), true));
    h.refuse_path("g", Refusal::Locked);
    let (f, root) = (id_at(&h, "f"), id_at(&h, ""));
    let req = MoveRequest {
        parent: root,
        name: "g".into(),
        condition: MoveCondition::File(FileCondition::IfMatch(etag_at(&h, "f"))),
    };
    assert!(h.move_entry(&f, &req).is_ok());
    assert!(h.at_path("g").is_some() && h.at_path("f").is_none());
}

/// Finding 5 of the review: rights are per mount (5.2).
#[test]
fn a_right_taken_back_is_the_mounts_rights_and_tag_changing() {
    let mut h = hearth();
    assert!(h.web_write("Team/f", b"x".to_vec(), true));
    let f = id_at(&h, "Team/f");
    let tag = h.tag();
    assert!(
        !h.revoke_rights("in-home"),
        "home's rights are nobody's to revoke"
    );
    assert!(h.revoke_rights("Team/f"));
    assert_ne!(h.tag(), tag);
    assert_eq!(
        h.mounts()
            .mounts
            .iter()
            .find(|m| m.id == share())
            .unwrap()
            .perms,
        1
    );
    let etag = etag_at(&h, "Team/f");
    assert_eq!(
        refused(h.replace(
            &f,
            &FileCondition::IfMatch(etag.clone()),
            b"y",
            Hash::of(b"y"),
            1
        )),
        (403, ErrorCode::NoPermission)
    );
    assert!(h.read(&f, &etag, 0, 1).is_ok(), "reading stays");
    assert!(h.restore_rights("Team/f"));
    assert!(
        h.replace(&f, &FileCondition::IfMatch(etag), b"y", Hash::of(b"y"), 1)
            .is_ok()
    );
}

#[test]
fn a_share_moved_or_with_other_rights_changes_the_tag_and_no_entry() {
    let mut h = hearth();
    assert!(h.web_write("Team/f", b"x".to_vec(), true));
    let c = cursor(&h, &share());
    let tag = h.tag();
    assert!(h.move_share("Team", "Crew"));
    assert_ne!(h.tag(), tag);
    assert!(h.at_path("Crew/f").is_some() && h.at_path("Team/f").is_none());
    assert!(
        feed(&h, &share(), &c).0.is_empty(),
        "no entry is renumbered"
    );
    assert!(!h.move_share("Crew", "a/b"));
    assert!(h.set_share_perms("Crew", 1));
    assert!(!h.set_share_perms("Crew", 1));
}

#[test]
fn names_of_section_13_are_refused() {
    let mut h = hearth();
    let root = id_at(&h, "");
    for name in [
        "",
        ".",
        "..",
        "a/b",
        "a\\b",
        "x\u{7}",
        " ",
        ".htaccess",
        "Cafe\u{301}",
    ] {
        assert_eq!(
            refused(h.make_folder(&root, name)).0,
            422,
            "{name:?} must be refused"
        );
    }
    assert!(h.make_folder(&root, "Caf\u{e9}").is_ok());
    assert!(h.make_folder(&root, "README").is_ok());
    assert!(
        h.make_folder(&root, "readme").is_ok(),
        "names are compared exactly"
    );
}

// ----- 10: upload sessions --------------------------------------------------------------

#[test]
fn a_session_needs_every_chunk_and_the_whole_hash() {
    let mut h = hearth();
    let root = id_at(&h, "");
    let bytes = vec![7u8; 2500];
    let s = start(
        "session-0001",
        UploadTarget::Create {
            parent: root,
            name: "big".into(),
        },
        &bytes,
    );
    assert_eq!(h.upload_start(&s).unwrap().state, UploadState::Open);
    assert!(
        h.upload_start(&s).is_ok(),
        "the same start again is the same session"
    );
    let mut other = s.clone();
    other.size += 1;
    assert_eq!(refused(h.upload_start(&other)).0, 409);
    assert_eq!(
        refused(h.upload_chunk("session-0001", 9, &[0; 1024], Hash::of(&[0; 1024]))).0,
        422
    );
    assert_eq!(
        refused(h.upload_chunk("session-0001", 1, &[7; 1024], Hash::of(b"no"))).0,
        422
    );
    h.upload_chunk("session-0001", 1, &bytes[..1024], Hash::of(&bytes[..1024]))
        .unwrap();
    let Err(RemoteError::Api(e)) = h.join("session-0001") else {
        panic!()
    };
    assert_eq!((e.status, e.details.missing.clone()), (409, vec![2, 3]));
    send_chunks(&mut h, "session-0001", &bytes);
    let entry = h.join("session-0001").unwrap();
    assert_eq!(entry.hash, Some(Hash::of(&bytes)));
    assert!(
        matches!(h.upload_finish("session-0001"), Ok(FinishAnswer::Done(e)) if e == entry),
        "the same answer again"
    );
    assert_eq!(
        refused(h.upload_chunk("session-0001", 1, &bytes[..1024], Hash::of(&bytes[..1024]))).0,
        409
    );
}

/// 10.5: the join compares the whole file's hash with the announced one
/// (review N36: no test sent chunks, each right, whose whole differs).
/// Each chunk matches its own hash; the whole is not the announced
/// file; the join is 422 `hash_mismatch` and nothing is written.
#[test]
fn a_join_whose_whole_differs_from_the_announced_hash_is_refused() {
    let mut h = hearth();
    let root = id_at(&h, "");
    let announced = vec![7u8; 2500];
    let s = start(
        "session-0009",
        UploadTarget::Create {
            parent: root,
            name: "whole".into(),
        },
        &announced,
    );
    h.upload_start(&s).unwrap();
    let mut sent = announced.clone();
    sent[2000] = 8;
    send_chunks(&mut h, "session-0009", &sent);
    let Err(RemoteError::Api(e)) = h.join("session-0009") else {
        panic!("a whole that is not the announced file is joined")
    };
    assert_eq!((e.status, e.code), (422, ErrorCode::HashMismatch));
    assert!(h.at_path("whole").is_none(), "nothing is written");
}

/// Finding 3 of the review: 10.5, "the join does not depend on the
/// request staying open".
#[test]
fn a_join_answered_202_is_carried_out_while_the_client_is_away() {
    let mut seen_202 = false;
    for seed in 0..40 {
        let mut h = Hearth::new(WorldTime::new(), seed, &[]);
        let root = id_at(&h, "");
        let bytes = vec![3u8; 2000];
        let s = start(
            "session-0002",
            UploadTarget::Create {
                parent: root,
                name: "big".into(),
            },
            &bytes,
        );
        h.upload_start(&s).unwrap();
        send_chunks(&mut h, "session-0002", &bytes);
        let Ok(Answer::Finish(first)) = h.request(&Request::UploadFinish("session-0002".into()))
        else {
            panic!()
        };
        if !matches!(first, FinishAnswer::Finishing(_)) {
            continue;
        }
        seen_202 = true;
        assert!(h.at_path("big").is_none(), "202: nothing is visible yet");
        // The client goes away. Others' requests arrive.
        for _ in 0..3 {
            let _ = h.request(&Request::Hello);
        }
        assert_eq!(
            h.content_at("big"),
            Some(bytes.clone()),
            "the file is there"
        );
        let joins = h.take_joins();
        assert_eq!(joins.len(), 1);
        assert_eq!(joins[0].path.as_deref(), Some("big"));
        // And the client, back, is told the same.
        assert!(matches!(
            h.request(&Request::UploadFinish("session-0002".into())),
            Ok(Answer::Finish(FinishAnswer::Done(_)))
        ));
    }
    assert!(seen_202, "some seed answers 202");
}

/// R26: after a refused finish the session is open and judged afresh.
#[test]
fn a_refused_finish_is_judged_afresh_the_next_time() {
    let mut h = hearth();
    let root = id_at(&h, "");
    let bytes = vec![5u8; 1500];
    let s = start(
        "session-0003",
        UploadTarget::Create {
            parent: root,
            name: "f".into(),
        },
        &bytes,
    );
    h.upload_start(&s).unwrap();
    send_chunks(&mut h, "session-0003", &bytes);
    // The name is taken meanwhile: 409, and the session stays open.
    assert!(h.web_write("f", b"theirs".to_vec(), true));
    assert_eq!(refused(h.join("session-0003")), (409, ErrorCode::Exists));
    assert_eq!(
        h.upload_status("session-0003").unwrap().state,
        UploadState::Open
    );
    assert_eq!(
        refused(h.join("session-0003")).0,
        409,
        "repeated while its cause stands"
    );
    // The name is free again: the next finish succeeds, no byte sent again.
    assert!(h.web_delete("f"));
    assert!(h.join("session-0003").is_ok());
    assert_eq!(h.content_at("f"), Some(bytes));
}

#[test]
fn a_restart_reopens_a_join_and_an_idle_session_expires() {
    let mut h = hearth();
    let root = id_at(&h, "");
    let bytes = vec![1u8; 1200];
    let s = start(
        "session-0004",
        UploadTarget::Create {
            parent: root,
            name: "f".into(),
        },
        &bytes,
    );
    h.upload_start(&s).unwrap();
    send_chunks(&mut h, "session-0004", &bytes);
    h.restart();
    let view = h.upload_status("session-0004").unwrap();
    assert_eq!((view.state, view.chunks), (UploadState::Open, vec![1, 2]));
    h.time.advance(86_401_000_000_000);
    assert_eq!(
        refused(h.upload_status("session-0004")),
        (404, ErrorCode::UploadGone)
    );
    h.upload_abort("session-0004").unwrap();
    h.upload_abort("never-was").unwrap();
}

/// Changelog 2026-11-26 (g), 10.5: a join cut by a restart is answered as
/// joining for 30 seconds, then the session is open with its chunks and
/// the next finish joins again.
#[test]
fn a_dead_join_is_finishing_for_thirty_seconds_then_open() {
    for seed in 0..40 {
        let mut h = Hearth::new(WorldTime::new(), seed, &[]);
        let root = id_at(&h, "");
        let bytes = vec![4u8; 1800];
        let s = start(
            "session-0005",
            UploadTarget::Create {
                parent: root,
                name: "f".into(),
            },
            &bytes,
        );
        h.upload_start(&s).unwrap();
        send_chunks(&mut h, "session-0005", &bytes);
        if !matches!(
            h.upload_finish("session-0005"),
            Ok(FinishAnswer::Finishing(_))
        ) {
            continue;
        }
        h.restart();
        assert_eq!(
            h.upload_status("session-0005").unwrap().state,
            UploadState::Finishing,
            "a dead join looks like a slow one at first"
        );
        assert!(matches!(
            h.upload_finish("session-0005"),
            Ok(FinishAnswer::Finishing(_))
        ));
        h.time.advance(29_000_000_000);
        assert_eq!(
            h.upload_status("session-0005").unwrap().state,
            UploadState::Finishing
        );
        assert!(h.at_path("f").is_none(), "nothing made by the dead join");
        h.time.advance(1_000_000_000);
        let view = h.upload_status("session-0005").unwrap();
        assert_eq!((view.state, view.chunks), (UploadState::Open, vec![1, 2]));
        assert!(
            h.join("session-0005").is_ok(),
            "the next finish joins again"
        );
        return;
    }
    panic!("no seed answered 202");
}

/// Changelog (g), 10.5's table: the target and the conditions are
/// checked before the join, so a finish bound to be refused is never
/// answered 202 first, whatever the server's draw.
#[test]
fn a_finish_bound_to_be_refused_is_refused_at_once() {
    for seed in 0..40 {
        let mut h = Hearth::new(WorldTime::new(), seed, &[]);
        let root = id_at(&h, "");
        let bytes = vec![6u8; 1500];
        let s = start(
            "session-0006",
            UploadTarget::Create {
                parent: root,
                name: "f".into(),
            },
            &bytes,
        );
        h.upload_start(&s).unwrap();
        send_chunks(&mut h, "session-0006", &bytes);
        assert!(h.web_write("f", b"theirs".to_vec(), true));
        assert_eq!(
            refused(h.upload_finish("session-0006")),
            (409, ErrorCode::Exists)
        );
        assert_eq!(
            h.upload_status("session-0006").unwrap().state,
            UploadState::Open
        );
    }
}

/// 10.6 with changelog (g): an abort that meets a join still joining
/// makes nothing; one that meets the join making its file visible waits
/// for it (204, the file is there and no file can appear later), or is
/// answered 503 `unavailable` and the file appears with the next act.
#[test]
fn an_abort_meeting_a_join_waits_for_its_commit_or_answers_503() {
    let (mut nothing, mut waited, mut unavailable) = (false, false, false);
    for seed in 0..200 {
        let mut h = Hearth::new(WorldTime::new(), seed, &[]);
        let root = id_at(&h, "");
        let bytes = vec![7u8; 1500];
        let s = start(
            "session-0007",
            UploadTarget::Create {
                parent: root,
                name: "f".into(),
            },
            &bytes,
        );
        h.upload_start(&s).unwrap();
        send_chunks(&mut h, "session-0007", &bytes);
        if !matches!(
            h.upload_finish("session-0007"),
            Ok(FinishAnswer::Finishing(_))
        ) {
            continue;
        }
        // Others' requests move the join on by zero to two steps.
        for _ in 0..seed % 3 {
            let _ = h.request(&Request::Hello);
        }
        if h.at_path("f").is_some() {
            continue;
        }
        let committing = matches!(
            h.state.uploads.get("session-0007").map(|u| &u.stage),
            Some(super::uploads::Stage::Finishing(0))
        );
        match h
            .request(&Request::UploadAbort("session-0007".into()))
            .map(|_| ())
        {
            Ok(()) if committing => {
                waited = true;
                assert_eq!(
                    h.content_at("f"),
                    Some(bytes.clone()),
                    "waited for the commit"
                );
            }
            Ok(()) => {
                nothing = true;
                let _ = h.request(&Request::Hello);
                let _ = h.request(&Request::Hello);
                assert!(
                    h.at_path("f").is_none(),
                    "an abort while joining makes nothing"
                );
            }
            Err(e) => {
                assert!(committing);
                assert_eq!(refused::<()>(Err(e)), (503, ErrorCode::Unavailable));
                unavailable = true;
                let _ = h.request(&Request::Hello);
                assert_eq!(h.content_at("f"), Some(bytes.clone()));
            }
        }
    }
    assert!(
        nothing && waited && unavailable,
        "{nothing} {waited} {unavailable}"
    );
}

// ----- 12, 14.1, 17 --------------------------------------------------------------------

#[test]
fn the_hash_check_answers_within_the_mount_for_current_files_only() {
    let mut h = hearth();
    assert!(h.web_write("f", b"x".to_vec(), true));
    assert!(h.web_write("Team/g", b"y".to_vec(), true));
    let found = h
        .hashes_have(&home(), &[Hash::of(b"x"), Hash::of(b"y")])
        .unwrap();
    assert_eq!(found.len(), 1, "the share's file is not in the home mount");
    assert_eq!(found[0].id, id_at(&h, "f"));
    // R20: never for the trash.
    assert!(h.web_delete("f"));
    assert_none(&h.hashes_have(&home(), &[Hash::of(b"x")]).unwrap());
}

#[test]
fn maintenance_answers_503_to_everything_and_changes_nothing() {
    let mut h = hearth();
    h.service = Service::Maintenance;
    let root = id_at(&h, "");
    let r = h.request(&Request::MakeFolder {
        parent: root,
        name: "a".into(),
    });
    let Err(RemoteError::Api(e)) = r else {
        panic!()
    };
    assert_eq!((e.status, e.retry_after_s.is_some()), (503, true));
    assert_eq!(refused(h.request(&Request::Hello)).0, 503);
    h.service = Service::Up;
    assert!(h.at_path("a").is_none());
}

#[test]
fn a_rebuilt_empty_instance_has_the_mounts_and_no_file() {
    let mut h = hearth();
    assert!(h.web_write("f", b"x".to_vec(), true));
    assert!(h.web_write("Team/g", b"y".to_vec(), true));
    let (instance, old_root) = (h.instance.clone(), id_at(&h, ""));
    h.new_empty_instance();
    assert_ne!(h.instance, instance);
    assert!(
        h.person_tree().values().all(Option::is_none),
        "folders only: the mounts"
    );
    assert_eq!(h.mounts().mounts.len(), 2);
    assert_ne!(id_at(&h, ""), old_root, "new ids");
    let left = h.all_hashes();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn what_leaves_for_good_is_noted_and_only_that() {
    let mut h = Hearth::new(
        WorldTime::new(),
        1,
        &[crate::scenario::MountSpec::share("Bare", 31, false, false)],
    );
    assert!(h.web_write("f", b"kept".to_vec(), true));
    assert!(h.web_write("Bare/g", b"gone".to_vec(), true));
    assert!(h.web_write("Bare/twice", b"twin".to_vec(), true));
    assert!(h.web_write("Bare/twice2", b"twin".to_vec(), true));
    assert!(h.web_delete("f"));
    assert!(h.take_gone_for_good().is_empty(), "the trash has it");
    assert!(h.web_delete("Bare/g"));
    assert!(h.web_delete("Bare/twice"));
    assert_eq!(
        h.take_gone_for_good(),
        vec![Hash::of(b"gone")],
        "no trash there; the twin is still in another file"
    );
    assert!(h.web_write("Bare/twice2", b"over".to_vec(), false));
    assert_eq!(
        h.take_gone_for_good(),
        vec![Hash::of(b"twin")],
        "no versions there"
    );
    assert_eq!(
        Kind::File,
        h.state.entries[&h.at_path("Bare/twice2").unwrap()].kind
    );
}

/// R52: `kept` records per entry what Hearth's own writes put into that
/// entry's versions or its trash, and nothing else: not what a mount
/// without versions or trash dropped, not what an act behind Hearth's back
/// did; an emptied trash takes nothing out of the record, and a restore
/// puts back the record of the backup's day.
#[test]
fn what_hearths_writes_kept_is_recorded_per_entry() {
    let mut h = Hearth::new(
        WorldTime::new(),
        1,
        &[crate::scenario::MountSpec::share("Bare", 31, false, false)],
    );
    let kept = |h: &Hearth, id: u64| h.state.kept.get(&id).cloned().unwrap_or_default();
    assert!(h.web_write("f", b"one".to_vec(), true));
    assert!(h.web_write("Bare/g", b"bare".to_vec(), true));
    assert!(h.web_mkdir("d"));
    assert!(h.web_write("d/x", b"inside".to_vec(), true));
    let (f, g, x) = (
        h.at_path("f").unwrap(),
        h.at_path("Bare/g").unwrap(),
        h.at_path("d/x").unwrap(),
    );
    assert!(h.web_write("f", b"two".to_vec(), false));
    assert!(h.web_write("Bare/g", b"bare2".to_vec(), false));
    assert_eq!(kept(&h, f), BTreeSet::from([Hash::of(b"one")]), "a version");
    assert!(kept(&h, g).is_empty(), "no versions on Bare");
    h.take_backup();
    assert!(h.web_delete("d"));
    assert_eq!(
        kept(&h, x),
        BTreeSet::from([Hash::of(b"inside")]),
        "a file of a folder sent to the trash"
    );
    assert!(h.web_delete("Bare/g"));
    assert!(kept(&h, g).is_empty(), "no trash on Bare");
    assert!(h.backend_change("f", b"behind".to_vec()));
    assert!(h.state.entries[&f].hash.is_none(), "hashed by the job only");
    assert!(h.backend_edit("f", b"edited".to_vec()));
    assert_eq!(
        h.state.entries[&f].hash,
        Some(Hash::of(b"edited")),
        "hashed as found"
    );
    assert!(h.backend_delete("f"));
    assert_eq!(
        kept(&h, f),
        BTreeSet::from([Hash::of(b"one")]),
        "acts behind Hearth's back keep nothing"
    );
    h.empty_trash();
    assert_eq!(
        kept(&h, x),
        BTreeSet::from([Hash::of(b"inside")]),
        "retention takes nothing out of the record"
    );
    assert!(h.restore());
    assert!(
        kept(&h, x).is_empty(),
        "the backup's day had kept nothing of x"
    );
    assert_eq!(kept(&h, f), BTreeSet::from([Hash::of(b"one")]));
}

// ----- 8.1, 8.2, 10.5, 14.2; changelog (l): the epoch on every write --------

/// The present epoch of the storage the entry at `path` is on.
fn epoch_of(h: &Hearth, path: &str) -> String {
    let id = h.at_path(path).expect("an entry");
    h.state.storages[&h.state.entries[&id].storage]
        .epoch
        .clone()
}

/// A request of device `Lap` with this `X-Hearth-Epoch` header, if any.
fn from_lap(h: &mut Hearth, epoch: Option<&str>, req: &Request) -> Result<Answer, RemoteError> {
    h.request_from(
        &Caller {
            device: "Lap",
            epoch,
        },
        req,
    )
}

/// One write of each kind 8.1 lists, on `f.txt`, `d` and `Team` of
/// `epoch_hearth`, each as a device would send it from its plan.
fn epoch_writes(h: &Hearth) -> Vec<Request> {
    let f = id_at(h, "f.txt");
    let root = id_at(h, "");
    let team = id_at(h, "Team");
    let etag = etag_at(h, "f.txt");
    let body = b"mine".to_vec();
    vec![
        Request::CreateFile {
            parent: root.clone(),
            name: "new.txt".into(),
            body: body.clone(),
            hash: Hash::of(&body),
            mtime_us: 1,
            exec: false,
        },
        Request::Replace {
            id: f.clone(),
            condition: FileCondition::IfMatch(etag.clone()),
            body: body.clone(),
            hash: Hash::of(&body),
            mtime_us: 1,
        },
        Request::MakeFolder {
            parent: root.clone(),
            name: "made".into(),
        },
        Request::Move {
            id: f.clone(),
            req: MoveRequest {
                parent: root.clone(),
                name: "moved.txt".into(),
                condition: MoveCondition::File(FileCondition::IfMatch(etag.clone())),
            },
        },
        Request::Copy {
            id: f.clone(),
            parent: team,
            name: "copied.txt".into(),
            if_hash: Hash::of(b"one"),
        },
        Request::DeleteFile {
            id: f,
            condition: FileCondition::IfMatch(etag),
        },
        Request::DeleteFolder {
            id: id_at(h, "d"),
            cursor: cursor(h, &home()),
        },
        Request::UploadStart(start(
            "session-e001",
            UploadTarget::Create {
                parent: root,
                name: "big.txt".into(),
            },
            &[7u8; 1500],
        )),
    ]
}

/// A Hearth for the epoch tests: `f.txt` (content `one`) and an empty
/// folder `d` at home, the share `Team`.
fn epoch_hearth() -> Hearth {
    let mut h = hearth();
    assert!(h.web_write("f.txt", b"one".to_vec(), true));
    assert!(h.web_mkdir("d"));
    h
}

#[test]
fn hello_offers_epoch_writes() {
    let mut h = hearth();
    let Ok(Answer::Hello(hello)) = h.request(&Request::Hello) else {
        panic!()
    };
    assert!(hello.has("epoch-writes"), "{:?}", hello.features);
}

/// 8.1 and E-epoch of 18.7: every write of 8.1's list on an epoch that is
/// not the storage's is 412 `epoch` with no entry, and nothing changed
/// (no number, no version, no trash item, no entry, no session); the same
/// write naming only a present epoch of another storage, or on the present
/// epochs, is made.
#[test]
fn a_write_on_a_past_epoch_is_refused_and_changes_nothing() {
    let probe = epoch_hearth();
    for n in 0..epoch_writes(&probe).len() {
        let mut h = epoch_hearth();
        let old_home = epoch_of(&h, "");
        let old_team = epoch_of(&h, "Team");
        let req = epoch_writes(&h).swap_remove(n);
        h.take_backup();
        assert!(h.restore(), "new epochs, the backup's entries");
        let before = h.state.clone();
        let header = format!("{old_home}, {old_team}");
        let Err(RemoteError::Api(e)) = from_lap(&mut h, Some(&header), &req) else {
            panic!("{}: made on a past epoch", req.name())
        };
        assert_eq!(
            (e.status, e.code),
            (412, ErrorCode::parse("epoch", 412)),
            "{}",
            req.name()
        );
        assert!(
            e.details.entry.is_none(),
            "{}: a refusal carries no entry",
            req.name()
        );
        assert_eq!(h.state, before, "{}: nothing changed", req.name());
        // A present epoch named, but not the one of the storage the write
        // touches (home): no evidence of a restore, so the write's ordinary
        // conditions decide, and they hold (changelog (m)): made.
        let mut other = epoch_hearth();
        let team_only = epoch_of(&other, "Team");
        let req_now = epoch_writes(&other).swap_remove(n);
        assert!(
            from_lap(&mut other, Some(&team_only), &req_now).is_ok(),
            "{}: a storage not named is judged by the ordinary conditions",
            req.name()
        );
        // The same write, its ids and conditions those of the restored
        // state, on the present epochs: made.
        let present = format!("{}, {}", epoch_of(&h, ""), epoch_of(&h, "Team"));
        let req = epoch_writes(&h).swap_remove(n);
        assert!(
            from_lap(&mut h, Some(&present), &req).is_ok(),
            "{}: made on the present epochs",
            req.name()
        );
    }
}

/// E-epoch: a replace planned on the device's base, Hearth restored from a
/// backup that holds that very version, the replace sent with the old
/// epoch and the base's etag (the simulator's E30): 412 `epoch`, the
/// content as restored. Without the header the condition holds and the
/// restored content is overwritten, which is what (l) closes.
#[test]
fn a_restore_between_the_plan_and_the_write_refuses_the_write() {
    let mut h = epoch_hearth();
    h.take_backup();
    // The device plans on what it read: the file's etag and its epoch.
    let base = etag_at(&h, "f.txt");
    let planned_on = epoch_of(&h, "");
    let f = id_at(&h, "f.txt");
    // Meanwhile the web replaces it, and Hearth is restored from the
    // backup, which holds the version the device planned on.
    assert!(h.web_write("f.txt", b"two".to_vec(), false));
    assert!(h.restore());
    assert_eq!(etag_at(&h, "f.txt"), base, "the backup's version is back");
    let replace = Request::Replace {
        id: f,
        condition: FileCondition::IfMatch(base),
        body: b"mine".to_vec(),
        hash: Hash::of(b"mine"),
        mtime_us: 1,
    };
    assert_eq!(
        refused(from_lap(&mut h, Some(&planned_on), &replace)).0,
        412
    );
    assert_eq!(h.content_at("f.txt").as_deref(), Some(&b"one"[..]));
    // A client that never sends the header writes as before.
    assert!(h.request(&replace).is_ok());
    assert_eq!(h.content_at("f.txt").as_deref(), Some(&b"mine"[..]));
}

/// 8.1: the header's form, and an epoch no storage has, are judged at
/// once, before anything else of the request (an unknown id's 404
/// included).
#[test]
fn a_malformed_header_or_an_unknown_epoch_is_refused_at_once() {
    let mut h = epoch_hearth();
    let ok = epoch_of(&h, "");
    let gone = Request::DeleteFile {
        id: rid(999_999),
        condition: FileCondition::IfHash(Hash::of(b"x")),
    };
    for bad in [
        "",
        "e_1,",
        "e 1",
        "e_1;e_2",
        &"e".repeat(65),
        &[ok.as_str(); 9].join(","),
    ] {
        assert_eq!(
            refused(from_lap(&mut h, Some(bad), &gone)),
            (400, ErrorCode::BadRequest),
            "{bad:?}"
        );
    }
    assert_eq!(refused(from_lap(&mut h, Some("e_nowhere"), &gone)).0, 412);
    // Well formed, spaces around the commas allowed, every epoch a
    // storage's: the unknown id is then the write's own 404.
    let both = format!(" {ok} ,{} ", epoch_of(&h, "Team"));
    assert_eq!(refused(from_lap(&mut h, Some(&both), &gone)).0, 404);
}

/// 18.7, E-epoch's two storages since changelog (m): a move from one
/// storage to another naming both present epochs is made; naming a stale
/// one beside a present one is 412 `epoch`, and nothing changed; naming
/// only the present epoch of the storage it was planned in is judged by
/// its ordinary conditions, which hold here, so it is made.
#[test]
fn a_move_across_storages_is_refused_only_for_a_stale_epoch() {
    let mv = |h: &Hearth, to: &str| Request::Move {
        id: id_at(h, "f.txt"),
        req: MoveRequest {
            parent: id_at(h, "Team"),
            name: to.into(),
            condition: MoveCondition::File(FileCondition::IfMatch(etag_at(h, "f.txt"))),
        },
    };
    // Both present: made.
    let mut h = epoch_hearth();
    let both = format!("{},{}", epoch_of(&h, ""), epoch_of(&h, "Team"));
    let req = mv(&h, "f.txt");
    assert!(from_lap(&mut h, Some(&both), &req).is_ok());
    assert_eq!(h.content_at("Team/f.txt").as_deref(), Some(&b"one"[..]));
    // A stale epoch beside a present one: 412 `epoch`, nothing changed.
    let mut h = epoch_hearth();
    let old_home = epoch_of(&h, "");
    h.take_backup();
    assert!(h.restore());
    let stale_and_present = format!("{old_home},{}", epoch_of(&h, "Team"));
    let req_stale = mv(&h, "f.txt");
    assert_eq!(
        refused(from_lap(&mut h, Some(&stale_and_present), &req_stale)),
        (412, ErrorCode::parse("epoch", 412))
    );
    assert!(h.content_at("f.txt").is_some());
    // The home epoch alone, the share not named: its conditions hold, made.
    let mut h = epoch_hearth();
    let home_only = epoch_of(&h, "");
    let req = mv(&h, "f.txt");
    assert!(from_lap(&mut h, Some(&home_only), &req).is_ok());
    assert_eq!(h.content_at("Team/f.txt").as_deref(), Some(&b"one"[..]));
}

/// C1-unnamed of 18.7 (changelog (m), the simulator's C1, first listed as
/// E37): the device plans a move of `f.txt` inside home; meanwhile the web
/// moves it into the share. The device's move, naming home's epoch alone,
/// is the ordinary 412 `precondition` (`ifMatch`, the web's move gave a
/// new etag) with the entry where it is now, never 412 `epoch`, and
/// nothing changed. A copy out of the share into home naming home's epoch
/// alone is judged by its `ifHash`; the same move naming a stale epoch
/// beside home's is 412 `epoch`; planned again on the refusal's entry, the
/// move is made.
#[test]
fn a_write_whose_entry_moved_into_a_storage_not_named_is_an_ordinary_412() {
    let mut h = epoch_hearth();
    let home_epoch = epoch_of(&h, "");
    let planned_etag = etag_at(&h, "f.txt");
    let f = id_at(&h, "f.txt");
    let d = id_at(&h, "d");
    assert!(h.web_rename("f.txt", "Team/f6.txt"));
    let mv = |etag: &Etag| Request::Move {
        id: f.clone(),
        req: MoveRequest {
            parent: d.clone(),
            name: "a.txt".into(),
            condition: MoveCondition::File(FileCondition::IfMatch(etag.clone())),
        },
    };
    let Err(RemoteError::Api(e)) = from_lap(&mut h, Some(&home_epoch), &mv(&planned_etag)) else {
        panic!("the planned move is refused")
    };
    assert_eq!((e.status, e.code.clone()), (412, ErrorCode::Precondition));
    assert_eq!(e.details.failed.as_deref(), Some("ifMatch"));
    let entry = e
        .details
        .entry
        .clone()
        .expect("the refusal carries the entry");
    assert_eq!(entry.id, f);
    assert!(h.content_at("Team/f6.txt").is_some() && h.at_path("d/a.txt").is_none());
    // A copy out of the share into home, home's epoch alone: its `ifHash`
    // decides.
    let root = id_at(&h, "");
    let copy = |hash: Hash, name: &str| Request::Copy {
        id: f.clone(),
        parent: root.clone(),
        name: name.into(),
        if_hash: hash,
    };
    assert_eq!(
        refused(from_lap(
            &mut h,
            Some(&home_epoch),
            &copy(Hash::of(b"other"), "c1.txt")
        ))
        .0,
        412
    );
    assert!(from_lap(&mut h, Some(&home_epoch), &copy(Hash::of(b"one"), "c2.txt")).is_ok());
    // Named stale beside home's present epoch: 412 `epoch`.
    let mut stale = epoch_hearth();
    let old = epoch_of(&stale, "");
    stale.take_backup();
    assert!(stale.restore());
    let both = format!("{old},{}", epoch_of(&stale, ""));
    let mv_stale = Request::Move {
        id: id_at(&stale, "f.txt"),
        req: MoveRequest {
            parent: id_at(&stale, "d"),
            name: "a.txt".into(),
            condition: MoveCondition::File(FileCondition::IfMatch(etag_at(&stale, "f.txt"))),
        },
    };
    assert_eq!(
        refused(from_lap(&mut stale, Some(&both), &mv_stale)),
        (412, ErrorCode::parse("epoch", 412))
    );
    // Planned again on the refusal's entry (now in the share, so its
    // epoch is named too): made.
    let again = format!("{home_epoch},{}", epoch_of(&h, "Team"));
    let etag = entry.etag.clone().expect("an etag");
    assert!(from_lap(&mut h, Some(&again), &mv(&etag)).is_ok());
    assert!(h.at_path("d/a.txt").is_some() && h.at_path("Team/f6.txt").is_none());
}

/// 8.1: a device that has sent the header once is held to it: its write
/// without the header is 428 `precondition_required` (the condition named
/// in the message, as the engine's `Details` has no field for it). A
/// device that never sent it, and every other door, write as before.
#[test]
fn a_device_that_sent_the_header_once_must_always_send_it() {
    let mut h = epoch_hearth();
    let root = id_at(&h, "");
    let mkdir = |name: &str| Request::MakeFolder {
        parent: root.clone(),
        name: name.into(),
    };
    let present = epoch_of(&h, "");
    assert!(
        from_lap(&mut h, None, &mkdir("before")).is_ok(),
        "never sent: as before"
    );
    assert!(from_lap(&mut h, Some(&present), &mkdir("with")).is_ok());
    let Err(RemoteError::Api(e)) = from_lap(&mut h, None, &mkdir("without")) else {
        panic!("held to the header")
    };
    assert_eq!(
        (e.status, e.code.clone(), e.details.condition.as_deref()),
        (428, ErrorCode::PreconditionRequired, Some("epoch"))
    );
    assert!(h.at_path("without").is_none());
    // Reads take no epoch; another device and the web are not held.
    assert!(from_lap(&mut h, None, &Request::Hello).is_ok());
    let desk = Caller {
        device: "Desk",
        epoch: None,
    };
    assert!(h.request_from(&desk, &mkdir("desk")).is_ok());
    assert!(h.web_mkdir("web"));
    // Held to it across a restore, too.
    h.take_backup();
    assert!(h.restore());
    assert_eq!(refused(from_lap(&mut h, None, &mkdir("after"))).0, 428);
}

/// Changelog (x), seed 217183: the web moves `d` into the share, which
/// happens to give it the number it had in home. A device's rename of it,
/// planned in home, is refused as on any other number; with the share's
/// epoch named it is made; with none named it is 428.
#[test]
fn a_folders_number_of_another_storage_is_no_condition() {
    let mut h = epoch_hearth();
    let (d, root) = (id_at(&h, "d"), id_at(&h, ""));
    let at = h.at_path("d").expect("made");
    let seq = h.state.entries[&at].seq;
    let share = h.state.entries[&h.at_path("Team").expect("a share")]
        .storage
        .clone();
    h.state.storages.get_mut(&share).expect("its feed").head = seq - 1;
    assert!(h.web_rename("d", "Team/d"));
    assert_eq!(h.state.entries[&at].seq, seq, "the same number there");
    let (home, team) = (epoch_of(&h, ""), epoch_of(&h, "Team"));
    let rename = Request::Move {
        id: d,
        req: MoveRequest {
            parent: root,
            name: "e".into(),
            condition: MoveCondition::Folder(seq),
        },
    };
    let Err(RemoteError::Api(e)) = from_lap(&mut h, None, &rename) else {
        panic!("no epoch named")
    };
    assert_eq!(e.status, 428);
    let Err(RemoteError::Api(e)) = from_lap(&mut h, Some(&home), &rename) else {
        panic!("home's number")
    };
    assert_eq!(
        (e.status, e.details.failed.as_deref()),
        (412, Some("ifSeq"))
    );
    assert_eq!(h.at_path("Team/d"), Some(at));
    let both = format!("{home}, {team}");
    assert!(from_lap(&mut h, Some(&both), &rename).is_ok());
    assert_eq!(h.at_path("e"), Some(at));
}

/// 10.1 and 10.5: a session keeps the epochs of its start and judges them
/// at the finish with the finish's own. Started before new epochs and
/// finished after with the new epoch in the header: 412 `epoch`, the
/// session open (it can be aborted), no file.
#[test]
fn a_session_started_before_new_epochs_is_refused_at_its_finish() {
    let mut h = epoch_hearth();
    let root = id_at(&h, "");
    let bytes = vec![5u8; 1500];
    let s = start(
        "session-e002",
        UploadTarget::Create {
            parent: root,
            name: "big.txt".into(),
        },
        &bytes,
    );
    let old = epoch_of(&h, "");
    from_lap(&mut h, Some(&old), &Request::UploadStart(s.clone())).unwrap();
    send_chunks(&mut h, "session-e002", &bytes);
    // New epochs (the guard, or a restore whose backup holds the session).
    h.take_backup();
    assert!(h.restore());
    // A start repeated with the same body, now on the new epoch, answers
    // the session as it is, with the epochs of its first start (10.1).
    let new = epoch_of(&h, "");
    assert!(matches!(
        from_lap(&mut h, Some(&new), &Request::UploadStart(s)),
        Ok(Answer::Session(u)) if u.state == UploadState::Open
    ));
    let finish = Request::UploadFinish("session-e002".into());
    for _ in 0..3 {
        assert_eq!(refused(from_lap(&mut h, Some(&new), &finish)).0, 412);
        assert!(h.at_path("big.txt").is_none());
    }
    assert!(matches!(
        h.upload_status("session-e002").map(|u| u.state),
        Ok(UploadState::Open)
    ));
    assert!(
        from_lap(
            &mut h,
            Some(&new),
            &Request::UploadAbort("session-e002".into())
        )
        .is_ok()
    );
}

/// 10.5 and 6.8: a join answered 202 judges the epochs again when it
/// commits, so new epochs made while the body is joined refuse it; the
/// client's next finish is 412 `epoch` and the session is open.
#[test]
fn a_join_across_new_epochs_is_refused_at_its_commit() {
    let mut seen_202 = false;
    for seed in 0..40 {
        let mut h = Hearth::new(WorldTime::new(), seed, &[]);
        let root = id_at(&h, "");
        let epoch = epoch_of(&h, "");
        let bytes = vec![3u8; 2000];
        let s = start(
            "session-e003",
            UploadTarget::Create {
                parent: root,
                name: "big".into(),
            },
            &bytes,
        );
        from_lap(&mut h, Some(&epoch), &Request::UploadStart(s)).unwrap();
        send_chunks(&mut h, "session-e003", &bytes);
        let finish = Request::UploadFinish("session-e003".into());
        let Ok(Answer::Finish(first)) = from_lap(&mut h, Some(&epoch), &finish) else {
            panic!()
        };
        if !matches!(first, FinishAnswer::Finishing(_)) {
            continue;
        }
        seen_202 = true;
        // A backup that holds the session as joining, restored with new
        // epochs before the join commits.
        h.take_backup();
        assert!(h.restore());
        for _ in 0..3 {
            let _ = h.request(&Request::Hello);
        }
        assert!(h.at_path("big").is_none(), "the join made nothing");
        assert_eq!(h.take_joins(), Vec::new());
        let new = epoch_of(&h, "");
        assert_eq!(refused(from_lap(&mut h, Some(&new), &finish)).0, 412);
    }
    assert!(seen_202, "some seed answers 202");
}

// ----- 4, "A mount's name" (changelog (o); test 18.7 C2-name) ----------

/// The root entry id a 409 `exists` names.
fn exists_entry<T: std::fmt::Debug>(r: Result<T, RemoteError>) -> RemoteId {
    let e = r.expect_err("refused");
    assert_eq!(e.code(), Some(&ErrorCode::Exists), "{e:?}");
    e.entry().expect("details.entry").id.clone()
}

/// A share placed at "Team" in home holds that name: a create, a folder
/// made and a move into home under it are 409 `exists` with the share's
/// root, and change nothing; "team" is another name and is made.
#[test]
fn c2_a_mounts_name_is_taken_in_the_folder_that_holds_it() {
    let mut h = hearth();
    assert!(h.web_write("f.txt", b"one".to_vec(), true));
    let root = id_at(&h, "");
    let team = id_at(&h, "Team");
    let tag = h.tag();
    let create = |name: &str| Request::CreateFile {
        parent: root.clone(),
        name: name.into(),
        body: b"x".to_vec(),
        hash: Hash::of(b"x"),
        mtime_us: 0,
        exec: false,
    };
    assert_eq!(exists_entry(h.request(&create("Team"))), team);
    let mkdir = Request::MakeFolder {
        parent: root.clone(),
        name: "Team".into(),
    };
    assert_eq!(exists_entry(h.request(&mkdir)), team);
    let mv = Request::Move {
        id: id_at(&h, "f.txt"),
        req: MoveRequest {
            parent: root.clone(),
            name: "Team".into(),
            condition: MoveCondition::File(FileCondition::IfMatch(etag_at(&h, "f.txt"))),
        },
    };
    assert_eq!(exists_entry(h.request(&mv)), team);
    assert_eq!(
        h.content_at("f.txt").as_deref(),
        Some(&b"one"[..]),
        "nothing moved"
    );
    assert_eq!(h.tag(), tag, "nothing changed");
    // The web refuses it alike.
    assert!(!h.web_mkdir("Team"));
    assert!(!h.web_rename("f.txt", "Team"));
    assert!(!h.web_write("Team", b"y".to_vec(), true));
    // Another name, by case, is made.
    assert!(h.request(&create("team")).is_ok());
    assert!(h.content_at("team").is_some());
}

/// An arriving share never takes a name a home entry holds: it is placed
/// at the first free numbered name ("Team (2)", then "Team (3)").
#[test]
fn c2_an_arriving_share_takes_the_first_free_numbered_name() {
    let mut h = Hearth::new(
        WorldTime::new(),
        1,
        &[crate::scenario::MountSpec {
            at_start: false,
            ..crate::scenario::MountSpec::share("Team", 31, true, true)
        }],
    );
    assert!(h.web_mkdir("Team"));
    assert!(h.web_write("Team (2)", b"f".to_vec(), true));
    assert!(h.set_share_present("Team", true));
    assert!(h.is_mount_path("Team (3)"), "{:?}", h.state.mounts);
    assert!(!h.is_mount_path("Team"));
    let home_team = h.at_path("Team").expect("home's folder stays");
    assert_eq!(h.state.entries[&home_team].kind, Kind::Folder);
}

/// A restore from the trash onto a name a mount now holds is not refused
/// (changelog (o), section 4): the entry comes back beside the mount under
/// its restored name (contract (r): `<stem> (restored YYYY-MM-DD HH.MM)<ext>`,
/// the minute in UTC), with all it held, as one upsert of its own id; the
/// mount keeps its name. A name an entry holds gives the restored name
/// too; a restored name that is held as well refuses the restore with
/// nothing changed, and no further name is tried.
#[test]
fn c2_a_restore_onto_a_mounts_name_takes_its_restored_name() {
    let mut h = Hearth::new(
        WorldTime::new(),
        1,
        &[crate::scenario::MountSpec {
            at_start: false,
            ..crate::scenario::MountSpec::share("Team", 31, true, true)
        }],
    );
    assert!(h.web_mkdir("Team"));
    assert!(h.web_write("Team/mine.txt", b"m".to_vec(), true));
    let id = h.at_path("Team").expect("home's folder");
    assert!(h.web_delete("Team"));
    assert!(h.set_share_present("Team", true));
    assert!(
        h.is_mount_path("Team"),
        "the name was free: {:?}",
        h.state.mounts
    );
    let seq = h.state.entries[&id].seq;
    let minute = super::write::minute_text(h.time.now_us());
    let team_back = format!("Team (restored {minute})");
    assert!(h.web_restore("Team"));
    assert_eq!(h.at_path(&team_back), Some(id), "the same id, renamed");
    assert_eq!(
        h.content_at(&format!("{team_back}/mine.txt")).as_deref(),
        Some(&b"m"[..])
    );
    assert!(h.is_mount_path("Team"), "the mount keeps its name");
    assert!(
        h.state.entries[&id].seq > seq,
        "the restore is a change of its own"
    );
    // The forms of (r)'s examples.
    let at = |n: &str, k: Kind| h.restored_name(k, n);
    assert_eq!(
        at("Notes.txt", Kind::File),
        format!("Notes (restored {minute}).txt")
    );
    assert_eq!(
        at("a.tar.gz", Kind::File),
        format!("a.tar (restored {minute}).gz")
    );
    assert_eq!(at(".env", Kind::File), format!(".env (restored {minute})"));
    assert_eq!(
        at("Team.d", Kind::Folder),
        format!("Team.d (restored {minute})")
    );
    // A name an entry holds gives the restored name; a second restore of
    // the same name within the minute finds that held too: refused,
    // nothing changed.
    for c in [b"1", b"2"] {
        assert!(h.web_write("b.txt", c.to_vec(), true));
        assert!(h.web_delete("b.txt"));
    }
    assert!(h.web_write("b.txt", b"3".to_vec(), true));
    assert!(h.web_restore("b.txt"), "the newest, at its restored name");
    let b_back = format!("b (restored {minute}).txt");
    assert_eq!(h.content_at(&b_back).as_deref(), Some(&b"2"[..]));
    let tag = h.tag();
    assert!(!h.web_restore("b.txt"), "the restored name is held too");
    assert_eq!(h.tag(), tag, "nothing changed");
    assert_eq!(h.content_at("b.txt").as_deref(), Some(&b"3"[..]));
}

/// Contract (r): the minute of a restore as Go's layout "2006-01-02
/// 15.04" writes it, in UTC.
#[test]
fn the_restore_minute_is_written_as_the_contract_says() {
    assert_eq!(super::write::minute_text(0), "1970-01-01 00.00");
    // 2026-11-29 14:05:59 UTC.
    assert_eq!(
        super::write::minute_text(1_795_961_159_000_000),
        "2026-11-29 14.05"
    );
    assert_eq!(
        super::write::minute_text(951_825_600_000_000),
        "2000-02-29 12.00"
    );
}

/// A mount found on a home entry's name (data made before changelog (o):
/// `legacy_name`) is moved to the next free numbered name at Hearth's
/// start, which a client sees as a change of the mount's path (the tag).
#[test]
fn c2_a_mount_on_a_home_name_is_moved_off_it_at_the_start() {
    let mut h = hearth();
    assert!(h.web_write("Team/in.txt", b"s".to_vec(), true));
    assert!(h.legacy_name("Team"));
    let tag = h.tag();
    h.restart();
    assert!(h.is_mount_path("Team (2)"));
    assert_eq!(h.content_at("Team (2)/in.txt").as_deref(), Some(&b"s"[..]));
    assert!(
        h.at_path("Team")
            .is_some_and(|id| h.state.entries[&id].storage == "home:1")
    );
    assert_ne!(h.tag(), tag);
    // Once off it, a start moves nothing.
    assert_eq!(h.move_mounts_off_taken_names(), []);
}

/// Contract (p): under an "end-to-end required" policy a plain folder
/// made directly in home's root is 403 `e2ee_required`, and nothing is
/// made; a folder inside another folder, or at a share's top, is made, as
/// is any folder once the policy is lifted.
#[test]
fn e2ee_required_refuses_only_a_plain_folder_in_homes_root() {
    let mut h = hearth();
    let root = id_at(&h, "");
    let old = h.make_folder(&root, "Old").expect("no policy yet").id;
    assert!(h.set_e2ee_required(true));
    let tag = h.tag();
    // The contract's word, in whatever form the engine's codes give it.
    assert_eq!(
        refused(h.make_folder(&root, "Secret")),
        (403, ErrorCode::parse("e2ee_required", 403))
    );
    assert!(h.at_path("Secret").is_none(), "nothing made");
    assert_eq!(h.tag(), tag);
    assert!(
        h.make_folder(&old, "inner").is_ok(),
        "inside another folder"
    );
    let team = id_at(&h, "Team");
    assert!(h.make_folder(&team, "new").is_ok(), "at a share's top");
    assert!(!h.web_mkdir("Plain"), "the web refuses it too");
    assert!(h.web_mkdir("Old/web"), "inside another folder");
    assert!(h.set_e2ee_required(false));
    assert!(h.make_folder(&root, "Secret").is_ok(), "the policy lifted");
}

/// The web's retype is all or nothing: where the folder it would make is
/// refused (contract (p), home's root under an "end-to-end required"
/// policy), the file stays as it was, not deleted with the act counted as
/// not carried out (quick 20691 on c176228). Allowed, both halves happen.
#[test]
fn a_web_retype_refused_halfway_changes_nothing() {
    let mut h = hearth();
    assert!(h.web_write("f.txt", b"kept".to_vec(), true));
    assert!(h.web_mkdir("Old"));
    assert!(h.web_write("Old/g.txt", b"inner".to_vec(), true));
    assert!(h.set_e2ee_required(true));
    let tag = h.tag();
    assert!(!h.web_retype("f.txt", Vec::new()), "a plain folder refused");
    assert_eq!(h.content_at("f.txt"), Some(b"kept".to_vec()), "not deleted");
    assert_eq!(h.tag(), tag, "nothing changed");
    assert!(
        h.web_retype("Old/g.txt", Vec::new()),
        "inside another folder"
    );
    assert!(h.at_path("Old/g.txt").is_some() && h.content_at("Old/g.txt").is_none());
    assert!(h.web_retype("Old/g.txt", b"a file".to_vec()), "and back");
    assert_eq!(h.content_at("Old/g.txt"), Some(b"a file".to_vec()));
    assert!(
        !h.web_retype("Team", Vec::new()),
        "a mount's top is never deleted"
    );
    assert!(h.at_path("Team").is_some());
}

/// The lead's ruling Q3: where a share left from stays a departed mount's
/// place after the share comes back at another one (home took the name
/// meanwhile), and the new place is not.
#[test]
fn a_departed_place_stays_one_when_the_share_returns_elsewhere() {
    let mut h = hearth();
    assert!(h.set_share_present("Team", false));
    assert!(h.is_departed_mount_path("Team"));
    assert!(h.web_mkdir("Team"));
    assert!(h.set_share_present("Team", true));
    assert!(h.is_mount_path("Team (2)"));
    assert!(h.is_departed_mount_path("Team"), "the old place");
    assert!(!h.is_departed_mount_path("Team (2)"), "the share is there");
}

/// Changelog (o), every door onto a mount's name answers 409 `exists`
/// naming the mount's root: a copy, and an upload at its start and at
/// its finish (a share that arrived at the name during the session).
#[test]
fn c2_a_copy_and_an_upload_onto_a_mounts_name_are_exists() {
    let mut h = hearth();
    assert!(h.web_write("f.txt", b"one".to_vec(), true));
    let root = id_at(&h, "");
    let team = id_at(&h, "Team");
    let copy = Request::Copy {
        id: id_at(&h, "f.txt"),
        parent: root.clone(),
        name: "Team".into(),
        if_hash: Hash::of(b"one"),
    };
    assert_eq!(exists_entry(h.request(&copy)), team);
    let to_team = UploadTarget::Create {
        parent: root.clone(),
        name: "Team".into(),
    };
    assert_eq!(
        exists_entry(h.upload_start(&start("session-0010", to_team.clone(), b"up"))),
        team
    );
    // At its finish: the share arrives at the name while the session runs.
    let mut finished_once = false;
    for seed in 0..40 {
        let mut h = Hearth::new(
            WorldTime::new(),
            seed,
            &[crate::scenario::MountSpec {
                at_start: false,
                ..crate::scenario::MountSpec::share("Team", 31, true, true)
            }],
        );
        let root = id_at(&h, "");
        let s = start(
            "session-0011",
            UploadTarget::Create {
                parent: root,
                name: "Team".into(),
            },
            b"up",
        );
        h.upload_start(&s).expect("the name is free");
        send_chunks(&mut h, "session-0011", b"up");
        assert!(h.set_share_present("Team", true));
        let team = id_at(&h, "Team");
        match h.upload_finish("session-0011") {
            // A join under way (202) is judged at its commit: not this test.
            Ok(FinishAnswer::Finishing(_)) => {}
            other => {
                assert_eq!(exists_entry(other), team, "seed {seed}");
                finished_once = true;
            }
        }
    }
    assert!(finished_once, "some seed finishes at once");
}

/// 9.5 with `replace`: onto a mount's top it stays 403 `mount_root`
/// (changelog (o) leaves it so); onto a mount's name with another
/// `replace.id`, 409 `exists` naming the root (o); onto a file it takes the file's place,
/// the occupant to the trash, under the occupant's condition; the wrong
/// occupant is 412 `replace.id`, and a folder cannot be replaced.
#[test]
fn a_replacing_move_onto_a_mounts_top_is_mount_root_and_onto_a_file_takes_its_place() {
    let mut h = hearth();
    assert!(h.web_write("a.txt", b"a".to_vec(), true));
    assert!(h.web_write("b.txt", b"b".to_vec(), true));
    assert!(h.web_mkdir("D"));
    let root = id_at(&h, "");
    let team = id_at(&h, "Team");
    let a = id_at(&h, "a.txt");
    let etag = etag_at(&h, "a.txt");
    let req = |name: &str| MoveRequest {
        parent: root.clone(),
        name: name.into(),
        condition: MoveCondition::File(FileCondition::IfMatch(etag.clone())),
    };
    let team_req = req("Team");
    let tag = h.tag();
    assert_eq!(
        refused(h.move_replacing(&a, &team_req, &team, &FileCondition::IfHash(Hash::of(b"x")))),
        (403, ErrorCode::MountRoot)
    );
    assert_eq!(
        exists_entry(h.move_entry(&a, &team_req)),
        team,
        "without replace"
    );
    // With `replace` naming another file, onto the mount's name: (o)'s
    // 409 `exists` naming the mount's root, not 412 (review P10).
    let b_id = id_at(&h, "b.txt");
    assert_eq!(
        exists_entry(h.move_replacing(
            &a,
            &team_req,
            &b_id,
            &FileCondition::IfHash(Hash::of(b"b"))
        )),
        team,
        "replace onto a mount's name"
    );
    assert_eq!(h.tag(), tag, "nothing changed");
    let b_req = req("b.txt");
    let d = id_at(&h, "D");
    assert_eq!(
        refused(h.move_replacing(&a, &b_req, &d, &FileCondition::IfHash(Hash::of(b"b")))).0,
        412,
        "the wrong occupant"
    );
    assert_eq!(
        refused(h.move_replacing(
            &a,
            &b_req,
            &id_at(&h, "b.txt"),
            &FileCondition::IfHash(Hash::of(b"x"))
        ))
        .0,
        412,
        "the occupant's condition"
    );
    let d_req = req("D");
    assert_eq!(
        refused(h.move_replacing(&a, &d_req, &d, &FileCondition::IfHash(Hash::of(b"b")))),
        (409, ErrorCode::IsFolder)
    );
    let b = id_at(&h, "b.txt");
    h.move_replacing(&a, &b_req, &b, &FileCondition::IfHash(Hash::of(b"b")))
        .expect("takes its place");
    assert_eq!(h.at_path("b.txt"), Some(a.0.parse().expect("an id")));
    assert_eq!(h.content_at("b.txt").as_deref(), Some(&b"a"[..]));
    assert!(h.at_path("a.txt").is_none());
}

/// Changelog (q), 6.3: a change of the person's effective encryption
/// policy puts one `policy` item, with the new value and a number of its
/// own, in the home mount's feed only; a change that leaves the value as
/// it was makes none; a share's feed never carries one; hello offers
/// `policy-events`.
#[test]
fn a_policy_change_is_one_item_in_the_home_feed_only() {
    let mut h = hearth();
    assert!(h.hello().features.iter().any(|f| f == "policy-events"));
    let at_home = cursor(&h, &home());
    let at_team = cursor(&h, &share());
    assert!(h.set_e2ee_required(true));
    assert!(!h.set_e2ee_required(true), "the same value makes none");
    assert!(h.web_write("f.txt", b"f".to_vec(), true));
    assert!(h.set_e2ee_required(false));
    let (home_feed, _) = feed(&h, &home(), &at_home);
    let kinds: Vec<&str> = home_feed.iter().map(|(k, _, _)| k.as_str()).collect();
    assert_eq!(
        kinds,
        ["policy Required", "upsert", "policy Off"],
        "{home_feed:?}"
    );
    let seqs: Vec<u64> = home_feed
        .iter()
        .filter(|(k, _, _)| k.starts_with("policy"))
        .map(|(_, n, _)| n.parse().expect("a number"))
        .collect();
    assert!(seqs[0] < seqs[1], "numbers of their own, in order");
    assert_eq!(feed(&h, &share(), &at_team).0, [], "never in a share");
}

/// Review 2026-12-01 P10: the policy value `default` is reachable. It
/// refuses nothing (6.3: end to end unless the person turns it off; only
/// `required` refuses, 9.4), so a plain top folder is made, and each
/// change to or from it is one `policy` item saying the new value.
#[test]
fn the_default_policy_refuses_nothing_and_is_one_item() {
    let mut h = hearth();
    let at_home = cursor(&h, &home());
    assert!(h.set_e2ee_policy(E2eePolicy::Default));
    assert!(
        !h.set_e2ee_policy(E2eePolicy::Default),
        "the same value makes none"
    );
    assert!(!h.e2ee_required());
    assert!(h.web_mkdir("Plain"), "default refuses no plain folder");
    assert!(h.set_e2ee_required(true));
    assert!(h.set_e2ee_policy(E2eePolicy::Default));
    let (home_feed, _) = feed(&h, &home(), &at_home);
    let kinds: Vec<&str> = home_feed
        .iter()
        .map(|(k, _, _)| k.as_str())
        .filter(|k| k.starts_with("policy"))
        .collect();
    assert_eq!(
        kinds,
        ["policy Default", "policy Required", "policy Default"],
        "{home_feed:?}"
    );
}

/// Contract (o): the person moves a mount (`admin mount-move`, or the web
/// renaming its top): it keeps its id and all it holds, the mounts answer
/// changes; a taken place, a place inside a folder or a refused name
/// changes nothing. The scenario's name still names it afterwards.
#[test]
fn a_mount_moved_by_the_person_keeps_its_identity() {
    let mut h = hearth();
    assert!(h.web_write("Team/in.txt", b"s".to_vec(), true));
    assert!(h.web_mkdir("Home"));
    let root = id_at(&h, "Team");
    let tag = h.tag();
    assert!(!h.mount_move("Team", "Home"), "taken by a home entry");
    assert!(!h.mount_move("Team", "Home/inner"), "inside a folder");
    assert!(!h.mount_move("Team", ".htaccess"), "a refused name");
    assert_eq!(h.tag(), tag);
    assert!(h.mount_move("Team", "Team elsewhere"));
    assert!(h.is_mount_path("Team elsewhere"));
    assert_eq!(id_at(&h, "Team elsewhere"), root);
    assert_eq!(
        h.content_at("Team elsewhere/in.txt").as_deref(),
        Some(&b"s"[..])
    );
    assert_ne!(h.tag(), tag);
    assert!(
        h.web_rename("Team elsewhere", "Team again"),
        "the web's rename of its top"
    );
    assert!(h.is_mount_path("Team again"));
    assert!(
        h.set_share_present("Team", false),
        "still named by the scenario's name"
    );
}
