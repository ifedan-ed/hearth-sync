//! A write Hearth refuses for rights (403 `no_permission`) though the
//! rights the device holds allow it (the simulator's scenes
//! races/rights-edit-6-back, -7-back and -8-back; the lead's ruling of
//! 2026-12-05, R46 kept as written).
//!
//! Rights were taken away and the device had not heard; when they came
//! back before it read the mounts, the mounts tag was the one it held,
//! so the feed never told it anything, and the item stayed listed
//! `read_only` and unsent for good while the share was writable. Such a
//! refusal now has the mounts read again, once, and the item planned
//! again on that answer.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// A device that synced the share `Team` (every right) with `f.txt`.
fn share(seed: u64, content: &[u8]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], content);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// How many requests of this name Hearth got since `from`.
fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn refuse(w: &mut World, request: &str) {
    w.remote.faults.push_back(Fault::RefuseRequest(
        request.into(),
        403,
        "no_permission".into(),
    ));
}

/// The simulator's shape: the person's edit is refused for rights, and
/// the rights are back before the device reads the mounts (Hearth's
/// mounts are what the device holds). One read of the mounts, the write
/// once more, and the edit is up within the same settle with nothing
/// listed. In one request, and in a session whose finish is refused.
#[test]
fn an_edit_refused_for_rights_that_are_back_goes_up_after_one_read_of_the_mounts() {
    for (request, size) in [
        ("replace_content", 20usize),
        ("upload_finish", (8 << 20) + 5),
    ] {
        let (mut w, mut e) = share(51_000, b"c1");
        let edit = vec![b'x'; size];
        w.fs.write(&["Team", "f.txt"], &edit);
        refuse(&mut w, request);
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert!(w.remote.faults.is_empty(), "{request}: it was refused");
        assert_empty(&listed(&e));
        assert!(
            w.remote.read_path(&["Team", "f.txt"]).as_deref() == Some(&edit[..]),
            "{request}: the edit is on Hearth"
        );
        assert_eq!(
            sent(&w, from, "mounts"),
            1,
            "{request}: one read of the mounts"
        );
        assert_eq!(
            sent(&w, from, request),
            2,
            "{request}: the write went twice"
        );
        assert_converged(&w, &e);
        // The write that went through ends it: a refusal of a later
        // edit of the same file is a first one again.
        let edit = vec![b'y'; size];
        w.fs.write(&["Team", "f.txt"], &edit);
        refuse(&mut w, request);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert!(
            w.remote.faults.is_empty(),
            "{request}: it was refused again"
        );
        assert_empty(&listed(&e));
        assert_eq!(sent(&w, from, "mounts"), 2, "{request}: read again");
        assert_converged(&w, &e);
    }
}

/// The same for the other writes a device makes: a new file, a new
/// folder and a delete, each refused once for rights the device holds.
#[test]
fn a_creation_and_a_delete_refused_for_rights_that_are_back_go_through() {
    let (mut w, mut e) = share(51_010, b"c1");
    w.fs.write(&["Team", "new.txt"], b"new");
    refuse(&mut w, "create_file");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Team", "dir"]);
    refuse(&mut w, "make_folder");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    w.fs.remove(&["Team", "f.txt"]);
    refuse(&mut w, "delete_file");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "all three were refused");
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 1);
    assert!(w.remote.id_at(&["Team", "dir"]).is_some());
}

/// Rights still gone when the mounts are read: the answer says so, the
/// edit is listed `read_only` by the rights the device now holds, and
/// when Hearth gives them back the feed reports it and the edit goes
/// up. (A neighbour: it ended so before.)
#[test]
fn an_edit_refused_for_rights_still_gone_is_listed_until_the_feed_reports_their_return() {
    let (mut w, mut e) = share(51_020, b"c1");
    w.fs.write(&["Team", "f.txt"], b"edited here");
    w.remote.mount_mut("team:1").perms = 1;
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    // An edit in a share that gives no right to update is kept as a
    // conflict copy, listed, and the share's file comes back (3.9).
    let l = listed(&e);
    assert!(
        matches!(l.as_slice(), [(ProblemKind::ReadOnly, p)] if p.starts_with("Team/f (conflict ")),
        "{l:?}"
    );
    assert_eq!(w.remote.files().len(), 1);
    assert_eq!(
        w.fs.read_file(&["Team", "f.txt"]).as_deref(),
        Some(&b"c1"[..])
    );
    w.remote.mount_mut("team:1").perms = 31;
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert!(w.remote.files().values().any(|v| v == b"edited here"));
    assert_converged(&w, &e);
}

/// A server that contradicts itself: the write is refused for rights,
/// the mounts read confirms the rights, and the write is refused again.
/// The item is listed `read_only` and left: exactly one read of the
/// mounts, two writes, and nothing more across three periods of the
/// slow timer (R46: never a timer for rights). A change of the item is
/// tried, once.
#[test]
fn a_second_refusal_against_rights_just_confirmed_is_listed_and_left() {
    let (mut w, mut e) = share(51_030, b"c1");
    w.fs.write(&["Team", "f.txt"], b"edited here");
    refuse(&mut w, "replace_content");
    refuse(&mut w, "replace_content");
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "refused twice");
    assert_eq!(
        listed(&e),
        [(ProblemKind::ReadOnly, "Team/f.txt".to_owned())]
    );
    for _ in 0..3 {
        w.clock.advance(3_600_000_000_000);
        settle(&mut w, &mut e);
    }
    assert_eq!(sent(&w, from, "mounts"), 1);
    assert_eq!(sent(&w, from, "replace_content"), 2);
    assert_eq!(
        listed(&e),
        [(ProblemKind::ReadOnly, "Team/f.txt".to_owned())]
    );
    // The person saves again: tried once, with no read of the mounts,
    // and this time Hearth takes it.
    w.fs.write(&["Team", "f.txt"], b"edited once more");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, from, "mounts"), 1);
    assert_eq!(sent(&w, from, "replace_content"), 3);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// ... and a third refusal, of that later save, is listed again with no
/// read of the mounts: the rights were confirmed and nothing changed
/// them since.
#[test]
fn a_later_refusal_of_the_same_item_reads_no_mounts_again() {
    let (mut w, mut e) = share(51_040, b"c1");
    w.fs.write(&["Team", "f.txt"], b"edited here");
    for _ in 0..3 {
        refuse(&mut w, "replace_content");
    }
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "f.txt"], b"edited once more");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "refused three times");
    assert_eq!(sent(&w, from, "mounts"), 1);
    assert_eq!(sent(&w, from, "replace_content"), 3);
    assert_eq!(
        listed(&e),
        [(ProblemKind::ReadOnly, "Team/f.txt".to_owned())]
    );
}

/// A refusal the rights the device holds already explain: the device
/// hears that the share lost a right (a mounts answer) after the write
/// was planned and before its request goes; the request is then
/// refused. Nothing contradicts what the device holds, so no mounts are
/// read for it, and when the feed reports the right back both sides
/// end the same with nothing listed. For an edit (the right to update),
/// a new file (to create) and a delete (to delete), each with every
/// other right still held.
#[test]
fn a_refusal_the_held_rights_explain_reads_no_mounts() {
    for (act, request, perms) in [
        ("edit", "replace_content", 31 - 2),
        ("create", "create_file", 31 - 4),
        ("delete", "delete_file", 31 - 8),
    ] {
        let (mut w, mut e) = share(51_050, b"c1");
        match act {
            "edit" => w.fs.write(&["Team", "f.txt"], b"edited here"),
            "create" => w.fs.write(&["Team", "new.txt"], b"new here"),
            _ => w.fs.remove(&["Team", "f.txt"]),
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        for _ in 0..BOUND {
            if !e.observe().expect("observable").ops.is_empty() {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(
            e.observe().expect("observable").ops.len(),
            1,
            "{act}: planned"
        );
        w.remote.mount_mut("team:1").perms = perms;
        let from = w.remote.log.len();
        // The feed's news of the mounts comes first, then the write's
        // step.
        e.wait_remote(&mut w.env(), 0).expect("no store failure");
        settle(&mut w, &mut e);
        assert_eq!(
            sent(&w, from, request),
            1,
            "{act}: the planned write went and was refused: {:?}",
            &w.remote.log[from..]
        );
        assert_eq!(
            sent(&w, from, "mounts"),
            1,
            "{act}: the feed's, and no other"
        );
        w.remote.mount_mut("team:1").perms = 31;
        settle(&mut w, &mut e);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
    }
}

/// The confirmation is of the rights as they were: when a mounts answer
/// changes the share's rights, what was refused before is judged afresh,
/// and a refusal after it has the mounts read again.
#[test]
fn a_change_of_the_rights_ends_what_was_confirmed() {
    let (mut w, mut e) = share(51_060, b"c1");
    w.fs.write(&["Team", "f.txt"], b"edited here");
    for _ in 0..3 {
        refuse(&mut w, "replace_content");
    }
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        [(ProblemKind::ReadOnly, "Team/f.txt".to_owned())]
    );
    assert_eq!(sent(&w, from, "mounts"), 1);
    // Hearth takes the right to share away: the feed reports it, the
    // item is planned again, refused a third time, and that refusal is
    // a first one against the new rights.
    w.remote.mount_mut("team:1").perms = 15;
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "refused three times");
    assert_eq!(
        sent(&w, from, "mounts"),
        3,
        "the feed's, and one for the refusal"
    );
    assert_eq!(sent(&w, from, "replace_content"), 4);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// The same for a rename on Hearth: the person makes a folder `x` while
/// Hearth gets a file `x`, so Hearth's file is to step aside under a
/// conflict copy's name there (R11), which needs both the right to
/// delete and the right to create (sync-api.md 5.3). The device hears
/// that the share lost one of them after the rename was planned; the
/// rename is refused. The held rights explain it: no mounts are read
/// for it, and when the feed reports the right back the file steps
/// aside and the folder goes up. Before this scene no rename on Hearth
/// was refused for rights (mutant RR10: a rename judged by the right to
/// read alone read the mounts again here).
#[test]
fn a_refused_rename_the_held_rights_explain_reads_no_mounts() {
    for (lost, perms) in [("delete", 31 - 8), ("create", 31 - 4)] {
        let (mut w, mut e) = share(51_070, b"c1");
        w.fs.mkdir_all(&["Team", "x"]);
        w.remote.client_write(&["Team", "x"], b"hearth's");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::RemoteHint);
        for _ in 0..BOUND {
            if e.observe()
                .expect("observable")
                .ops
                .iter()
                .any(|o| o.kind == crate::tree::OpKind::ConflictAsideRemote)
            {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert!(
            e.observe()
                .expect("observable")
                .ops
                .iter()
                .any(|o| o.kind == crate::tree::OpKind::ConflictAsideRemote),
            "{lost}: Hearth's file is to step aside"
        );
        w.remote.mount_mut("team:1").perms = perms;
        let from = w.remote.log.len();
        // The feed's news of the mounts comes first, then the rename's
        // step.
        e.wait_remote(&mut w.env(), 0).expect("no store failure");
        settle(&mut w, &mut e);
        assert_eq!(
            sent(&w, from, "move"),
            1,
            "{lost}: the planned rename went and was refused: {:?}",
            &w.remote.log[from..]
        );
        assert_eq!(
            sent(&w, from, "mounts"),
            1,
            "{lost}: the feed's, and no other"
        );
        w.remote.mount_mut("team:1").perms = 31;
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert!(w.remote.id_at(&["Team", "x"]).is_some(), "{lost}");
        assert!(w.fs.exists(&["Team", "x"]), "{lost}");
        assert_eq!(w.remote.files().len(), 2, "{lost}: f.txt and the copy");
    }
}

/// R22 for the note of a refusal against the held rights: it is a fact
/// about Hearth, so a restore (`epoch`), a cursor `ahead` of Hearth's or
/// one Hearth calls `invalid` ends it with everything else held of the
/// mount (`drop_held_of_mount`). A new file refused twice (a server that
/// contradicts itself) is listed `read_only`; after the restore the
/// file is sent again and refused once more, which is a FIRST refusal:
/// one read of the mounts, and it goes up. Before, the note outlived the
/// restore, that refusal counted as the second, and the file stayed
/// listed and unsent with every right given (the fourth review, must
/// fix 1).
#[test]
fn a_refusal_against_held_rights_is_forgotten_at_a_restore() {
    refusal_forgotten_with_the_mounts_past("epoch");
}

/// The same for a cursor ahead of Hearth's.
#[test]
fn a_refusal_against_held_rights_is_forgotten_at_a_cursor_ahead() {
    refusal_forgotten_with_the_mounts_past("ahead");
}

/// The same for a cursor Hearth calls invalid.
#[test]
fn a_refusal_against_held_rights_is_forgotten_at_an_invalid_cursor() {
    refusal_forgotten_with_the_mounts_past("invalid");
}

/// The scene of the three above; `how` is the way the mount's past
/// ends: `epoch`, or the reason of a `cursor_expired`.
fn refusal_forgotten_with_the_mounts_past(how: &str) {
    use crate::remote::Details;
    let (mut w, mut e) = synced(51_080, VolumeRules::LINUX, &[(&["f.txt"], b"c1")]);
    w.fs.write(&["new.txt"], b"new here");
    refuse(&mut w, "create_file");
    refuse(&mut w, "create_file");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "{how}: refused twice");
    assert_eq!(
        listed(&e),
        [(ProblemKind::ReadOnly, "new.txt".to_owned())],
        "{how}"
    );
    if how == "epoch" {
        w.remote.new_epoch("restored");
    } else {
        w.remote.faults.push_back(Fault::RefuseWith(
            "changes".into(),
            410,
            "cursor_expired".into(),
            Box::new(Details {
                reason: Some(how.into()),
                ..Details::default()
            }),
        ));
    }
    e.notify(Event::RemoteHint);
    // The resync's own reading first, then the file's new try,
    // refused once.
    for _ in 0..BOUND {
        if w.remote.faults.is_empty() {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(w.remote.faults.is_empty(), "{how}: the resync began");
    refuse(&mut w, "create_file");
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "{how}: refused after it");
    assert_eq!(sent(&w, from, "create_file"), 2, "{how}");
    assert_eq!(
        w.remote.read_path(&["new.txt"]).as_deref(),
        Some(&b"new here"[..]),
        "{how}: up after one refusal since the restore: {:?}",
        listed(&e)
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

// ----- a rename the person made, refused against the rights held (the
// lead's ruling of 2026-12-05 on R18 and R46) -----

/// The person renames a file in a share that gives every right; Hearth
/// refuses the move once 403 `no_permission` (rights taken and given
/// back before the device read the mounts). The refusal does not show
/// that the rights changed until the mounts are read: they are read
/// once, they confirm the rights, and the move is sent once more and
/// taken. Before, R18 undid the rename at once.
#[test]
fn a_rename_refused_against_the_rights_held_is_sent_again_after_one_read_of_the_mounts() {
    let (mut w, mut e) = share(51_090, b"c1");
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "it was refused");
    assert_eq!(sent(&w, from, "mounts"), 1);
    assert_eq!(sent(&w, from, "move"), 2);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "g.txt"]).as_deref(),
        Some(&b"c1"[..])
    );
    assert!(w.fs.exists(&["Team", "g.txt"]));
    assert_converged(&w, &e);
}

/// The second refusal of the move, against rights just confirmed (a
/// server that contradicts itself), is undone by R18: the file goes
/// back to its name, one read of the mounts, two moves, and nothing
/// more across three periods of the slow timer (no timer for rights).
#[test]
fn a_rename_refused_again_against_rights_just_confirmed_is_undone() {
    let (mut w, mut e) = share(51_091, b"c1");
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    for _ in 0..3 {
        w.clock.advance(3_600_000_000_000);
        settle(&mut w, &mut e);
    }
    assert!(w.remote.faults.is_empty(), "refused twice");
    assert_eq!(sent(&w, from, "mounts"), 1);
    assert_eq!(sent(&w, from, "move"), 2);
    assert!(w.fs.exists(&["Team", "f.txt"]), "undone (R18)");
    assert!(!w.fs.exists(&["Team", "g.txt"]));
    assert_converged(&w, &e);
}

/// Rights truly gone, which the device did not know: the refusal reads
/// the mounts, the answer shows the share read-only, and R18 undoes the
/// rename as written, with one move sent.
#[test]
fn a_rename_refused_for_rights_the_mounts_read_shows_gone_is_undone() {
    let (mut w, mut e) = share(51_092, b"c1");
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.remote.mount_mut("team:1").perms = 1;
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    for _ in 0..BOUND {
        if sent(&w, from, "move") > 0 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert_eq!(sent(&w, from, "move"), 1, "the move went");
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, from, "move"), 1, "and not again");
    assert!(w.fs.exists(&["Team", "f.txt"]), "undone (R18)");
    assert!(!w.fs.exists(&["Team", "g.txt"]));
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
