//! The lead's rulings of 2026-12-05 on the sixth review's notes N5 and N6
//! (docs/reviews/2026-12-05-core-fixes-6.md; docs/decisions.md).
//!
//! - N5: a circle (R53 point 4: its first refusal "as a single move's")
//!   refused 403 though the rights the device holds allow it gets what a
//!   single move gets: one read of the mounts, the circle sent once more,
//!   and R18 after a second refusal. Before, the first refusal undid the
//!   person's swap at once.
//! - N6: an undo by R18 never moves a person's new item aside. Where the
//!   old name of the refused move is held by a file the person made
//!   there, the moved item stays where the person put it, listed
//!   `read_only_move`, and the person's file is left as it is, listed for
//!   the name Hearth keeps. Before, the new file was renamed to a conflict
//!   copy and uploaded, and the rename then undone.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::ProblemKind;

const HOUR: i64 = 3_600_000_000_000;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn refuse_moves(w: &mut World, times: usize) {
    for _ in 0..times {
        w.remote
            .faults
            .push_back(crate::testkit::Fault::RefuseRequest(
                "move".into(),
                403,
                "no_permission".into(),
            ));
    }
}

fn told(e: &mut Engine<MemStore>) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    e.notify(Event::FolderChanged(LocalPath::root()));
}

/// A device synced to the share `Team` (every right) with `x.txt`,
/// `y.txt` and `f.txt`.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    w.remote.client_write(&["Team", "x.txt"], b"X");
    w.remote.client_write(&["Team", "y.txt"], b"Y");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// N5: the person swaps two files' names; Hearth refuses the circle's
/// first move once, though the mounts give every right. The mounts are
/// read once, the circle is sent again, and Hearth takes it: the swap
/// stands on both sides, nothing listed.
#[test]
fn n5_a_circle_refused_once_against_the_rights_held_is_sent_once_more() {
    let (mut w, mut e) = share(61_300);
    w.fs.rename(&["Team", "x.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "y.txt"], &["Team", "x.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "y.txt"]);
    refuse_moves(&mut w, 1);
    let from = w.remote.log.len();
    told(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, from, "mounts"), 1, "{:?}", &w.remote.log[from..]);
    assert_eq!(
        w.remote.read_path(&["Team", "x.txt"]).as_deref(),
        Some(&b"Y"[..]),
        "{:?}",
        &w.remote.log[from..]
    );
    assert_eq!(
        w.remote.read_path(&["Team", "y.txt"]).as_deref(),
        Some(&b"X"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "x.txt"]).as_deref(),
        Some(&b"Y"[..])
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// N5's other half: refused twice, the circle is undone by R18 (the
/// device's names go back), and nothing more is sent for days.
#[test]
fn n5_a_circle_refused_twice_is_undone_and_rests() {
    let (mut w, mut e) = share(61_301);
    w.fs.rename(&["Team", "x.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "y.txt"], &["Team", "x.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "y.txt"]);
    refuse_moves(&mut w, 400);
    let from = w.remote.log.len();
    told(&mut e);
    settle(&mut w, &mut e);
    for _ in 0..72 {
        w.clock.advance(HOUR);
        settle(&mut w, &mut e);
    }
    assert_eq!(sent(&w, from, "mounts"), 1, "{:?}", &w.remote.log[from..]);
    assert_eq!(sent(&w, from, "move"), 2, "{:?}", &w.remote.log[from..]);
    assert_eq!(
        w.fs.read_file(&["Team", "x.txt"]).as_deref(),
        Some(&b"X"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "y.txt"]).as_deref(),
        Some(&b"Y"[..])
    );
}

/// N6: the person renames `f.txt` to `g.txt` and makes a new `f.txt`;
/// Hearth refuses the rename every time though the rights are there.
/// After one read of the mounts and the rename sent once more, R18 would
/// put `g.txt` back at `f.txt`, which the person's new file holds: the
/// moved file stays at `g.txt`, listed `read_only_move`; the new `f.txt`
/// is left as it is (not renamed, not uploaded), listed for the name
/// Hearth keeps; Hearth's file is unchanged. Three days later nothing
/// more was sent.
#[test]
fn n6_an_undo_never_moves_the_persons_new_file_aside() {
    let (mut w, mut e) = share(61_310);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.fs.write(&["Team", "f.txt"], b"new at the old name");
    refuse_moves(&mut w, 400);
    let from = w.remote.log.len();
    told(&mut e);
    settle(&mut w, &mut e);
    for _ in 0..72 {
        w.clock.advance(HOUR);
        settle(&mut w, &mut e);
    }
    let sent_here = &w.remote.log[from..];
    assert!(sent(&w, from, "move") <= 2, "{sent_here:?}");
    for kind in ["create_file", "upload_start", "replace_content"] {
        assert_eq!(sent(&w, from, kind), 0, "{sent_here:?}");
    }
    let disk = w.fs.user_files();
    assert_eq!(
        disk.get("Team/f.txt").map(Vec::as_slice),
        Some(&b"new at the old name"[..]),
        "{disk:?}"
    );
    assert_eq!(disk.get("Team/g.txt").map(Vec::as_slice), Some(&b"c1"[..]));
    assert!(
        !disk.keys().any(|k| k.contains(" (conflict ")),
        "no conflict copy of the person's file: {disk:?}"
    );
    assert_eq!(
        w.remote.read_path(&["Team", "f.txt"]).as_deref(),
        Some(&b"c1"[..])
    );
    assert!(w.remote.read_path(&["Team", "g.txt"]).is_none());
    let l = listed(&e);
    assert!(
        l.contains(&(ProblemKind::ReadOnly, "Team/g.txt".into())),
        "{l:?}"
    );
    assert!(
        l.iter().any(|(_, p)| p == "Team/f.txt"),
        "the person's file is listed: {l:?}"
    );
}

/// N6's neighbour: once the person's file at the old name is gone, the
/// undo goes through and nothing stays listed.
#[test]
fn n6_the_undo_goes_through_once_the_old_name_is_free() {
    let (mut w, mut e) = share(61_311);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.fs.write(&["Team", "f.txt"], b"new at the old name");
    refuse_moves(&mut w, 400);
    told(&mut e);
    settle(&mut w, &mut e);
    w.fs.remove(&["Team", "f.txt"]);
    told(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "f.txt"]).as_deref(),
        Some(&b"c1"[..])
    );
    assert!(!w.fs.exists(&["Team", "g.txt"]));
    assert_empty(&listed(&e));
}

/// N5: a circle's note is of each member and the place the circle gives
/// that member. Three files are turned round (x to y's name, y to z's, z to
/// x's) and Hearth refuses once, though the rights are there: the mounts
/// are read. Before the circle is sent again the person turns them the
/// other way round: every member now goes where another one was noted to
/// go. That is another circle, with its own first try: the mounts are read
/// again and the person's names stand.
#[test]
fn n5_a_circle_turned_the_other_way_after_a_first_refusal_has_its_own_first_try() {
    let (mut w, mut e) = share(61_320);
    w.remote.client_write(&["Team", "z.txt"], b"Z");
    told(&mut e);
    settle(&mut w, &mut e);
    let turn = |w: &mut World, order: [&str; 3]| {
        w.fs.rename(&["Team", order[0]], &["Team", "t"]);
        w.fs.rename(&["Team", order[1]], &["Team", order[0]]);
        w.fs.rename(&["Team", order[2]], &["Team", order[1]]);
        w.fs.rename(&["Team", "t"], &["Team", order[2]]);
    };
    turn(&mut w, ["x.txt", "z.txt", "y.txt"]);
    refuse_moves(&mut w, 1);
    let from = w.remote.log.len();
    told(&mut e);
    for _ in 0..BOUND {
        if sent(&w, from, "mounts") >= 1 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    // The other way round: each file now goes where another was to go.
    turn(&mut w, ["x.txt", "y.txt", "z.txt"]);
    turn(&mut w, ["x.txt", "y.txt", "z.txt"]);
    refuse_moves(&mut w, 1);
    told(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(
        sent(&w, from, "mounts"),
        2,
        "the second circle's first refusal reads the mounts: {:?}",
        &w.remote.log[from..]
    );
    let disk = w.fs.user_files();
    let hearth = w.remote.files();
    for name in ["Team/x.txt", "Team/y.txt", "Team/z.txt"] {
        assert_eq!(
            disk.get(name),
            hearth.get(name),
            "{name}: {disk:?} {hearth:?}"
        );
    }
}

/// Whether the journal holds a circle that moves Hearth's `from` to `to`.
fn circle_journaled(e: &Engine<MemStore>, from: &str, to: &str) -> bool {
    let st = e.store();
    st.ops().expect("ok").iter().any(|o| {
        o.kind == crate::tree::OpKind::SwapRemote
            && st
                .swap_members(o.id)
                .expect("ok")
                .iter()
                .any(|m| m.from_name.as_deref() == Some(from) && m.to_name == to)
    })
}

/// N5 with the eighth review's F5 (mutant C2): a note of a circle's
/// refusal speaks for that circle only, member by member. Three files are
/// turned round (circle A) and Hearth refuses once: the mounts are read.
/// Before A is sent again the person turns them the other way round
/// (circle B), and a pass plans B: A's note of the member that carries the
/// operation ends, though B sends another member to the place A gave it.
/// The person turns them back as in A before B is sent, and Hearth refuses
/// A once more: a first refusal of A planned anew, so the mounts are read
/// again, A is sent once more and the person's names stand. (Mutant C2,
/// the note kept because any member of B goes to the noted place, is
/// reached here and survives: A planned anew is noted for none of its
/// members as a whole, see `RefusedChange::is`.)
#[test]
fn n5_a_circle_planned_otherwise_in_between_has_its_own_first_try_again() {
    let (mut w, mut e) = share(61_330);
    w.remote.client_write(&["Team", "z.txt"], b"Z");
    told(&mut e);
    settle(&mut w, &mut e);
    let turn = |w: &mut World, order: [&str; 3]| {
        w.fs.rename(&["Team", order[0]], &["Team", "t"]);
        w.fs.rename(&["Team", order[1]], &["Team", order[0]]);
        w.fs.rename(&["Team", order[2]], &["Team", order[1]]);
        w.fs.rename(&["Team", "t"], &["Team", order[2]]);
    };
    // A: x.txt's file goes to y.txt, y.txt's to z.txt, z.txt's to x.txt.
    turn(&mut w, ["x.txt", "z.txt", "y.txt"]);
    refuse_moves(&mut w, 1);
    let from = w.remote.log.len();
    told(&mut e);
    for _ in 0..BOUND {
        if sent(&w, from, "mounts") >= 1 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert_eq!(sent(&w, from, "move"), 1);
    // B, the other way round: x.txt's file goes to z.txt.
    turn(&mut w, ["x.txt", "y.txt", "z.txt"]);
    turn(&mut w, ["x.txt", "y.txt", "z.txt"]);
    told(&mut e);
    let mut planned_b = false;
    for _ in 0..BOUND {
        if circle_journaled(&e, "x.txt", "z.txt") {
            planned_b = true;
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(planned_b, "B is planned: {:?}", &w.remote.log[from..]);
    assert_eq!(sent(&w, from, "move"), 1, "nothing sent since A's refusal");
    // Back as in A, before B is sent.
    turn(&mut w, ["x.txt", "z.txt", "y.txt"]);
    turn(&mut w, ["x.txt", "z.txt", "y.txt"]);
    refuse_moves(&mut w, 1);
    told(&mut e);
    settle(&mut w, &mut e);
    assert_eq!(
        sent(&w, from, "mounts"),
        2,
        "A planned anew reads the mounts at its first refusal: {:?}",
        &w.remote.log[from..]
    );
    let disk = w.fs.user_files();
    assert_eq!(
        disk.get("Team/x.txt").map(Vec::as_slice),
        Some(&b"Z"[..]),
        "{disk:?}"
    );
    let hearth = w.remote.files();
    for name in ["Team/x.txt", "Team/y.txt", "Team/z.txt"] {
        assert_eq!(
            disk.get(name),
            hearth.get(name),
            "{name}: {disk:?} {hearth:?}"
        );
    }
}
