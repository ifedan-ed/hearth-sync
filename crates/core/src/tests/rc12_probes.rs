//! Scenes of the sixth review (docs/reviews/2026-12-05-core-fixes-6.md),
//! run as `crates/core/src/tests/rc12_probes.rs` (with `mod rc12_probes;`
//! in `tests.rs`) at 4166c7e. Each asserts the end the plan and the
//! rulings give, and prints what it found (`RC12 ...`, run with
//! `--nocapture --test-threads=1`). A scene that fails is a finding of
//! the review; the review's text says which fail at that head.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::testkit::Fault;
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

fn refuse(w: &mut World, request: &str) {
    w.remote.faults.push_back(Fault::RefuseRequest(
        request.into(),
        403,
        "no_permission".into(),
    ));
}

fn changed(e: &mut Engine<MemStore>, folder: &str) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[folder])));
    e.notify(Event::FolderChanged(LocalPath::root()));
}

/// Hours pass, the engine settling at each (the slow timer reads).
fn hours(w: &mut World, e: &mut Engine<MemStore>, n: usize) {
    for _ in 0..n {
        w.clock.advance(HOUR);
        settle(w, e);
    }
}

// ----- A: the mass-change count (R1; 73796b2, 08746a3) -----

// ----- B: the notes of a refused change (4c6c17c) -----

/// A device that synced the share `Team` (every right) with `f.txt`.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    w.remote.client_write(&["home.txt"], b"h");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// A Hearth that refuses a change for rights every time, though the
/// mounts give every right (a server that contradicts itself). The
/// ruling: one read of the mounts, sent once more, then no further
/// request. Three days of it: the requests are counted. For an edit, a
/// rename, a rename to a name not in NFC on the disk, a move into a
/// folder, and a rename with an edit.
#[test]
// The review's scene as written: its short names are the requests it
// counts at each rest (moves, reads, replaces).
#[allow(clippy::many_single_char_names)]
fn rc12_b1_a_change_refused_every_time_is_not_sent_again_and_again() {
    let mut bad = Vec::new();
    for case in [
        "edit",
        "rename",
        "rename, name not NFC",
        "move into a folder",
        "rename and edit",
    ] {
        let (mut w, mut e) = share(54_100);
        w.remote.client_mkdir(&["Team", "sub"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        match case {
            "edit" => w.fs.write(&["Team", "f.txt"], b"edit"),
            "rename" => w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]),
            "rename, name not NFC" => {
                w.fs.rename(&["Team", "f.txt"], &["Team", "Cafe\u{301}.txt"]);
            }
            "move into a folder" => w.fs.rename(&["Team", "f.txt"], &["Team", "sub", "f.txt"]),
            _ => {
                w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
                w.fs.write(&["Team", "g.txt"], b"edit");
            }
        }
        // The faults are a queue, and the first waits for its request:
        // the request each case sends first is refused 400 times; the
        // rename with an edit has its moves refused, and then (the
        // rename undone) its edit as often.
        for _ in 0..400 {
            refuse(
                &mut w,
                if case == "edit" {
                    "replace_content"
                } else {
                    "move"
                },
            );
        }
        let from = w.remote.log.len();
        changed(&mut e, "Team");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "sub"])));
        let first = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let (m1, r1, q1) = (
            sent(&w, from, "move"),
            sent(&w, from, "replace_content"),
            sent(&w, from, "mounts"),
        );
        let mut rested = matches!(first, Settled::Idle { .. });
        for _ in 0..72 {
            w.clock.advance(HOUR);
            rested &= matches!(
                run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
                Settled::Idle { .. }
            );
        }
        let (m, r, q) = (
            sent(&w, from, "move"),
            sent(&w, from, "replace_content"),
            sent(&w, from, "mounts"),
        );
        println!(
            "RC12 B1 {case}: at first rest: move {m1} replace_content {r1} mounts {q1}; after three days: move {m} replace_content {r} mounts {q}; at rest {rested}; disk {:?}; listed {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        // Each refused step: sent, the mounts read, sent once more.
        if !rested || m > 2 || r > 2 || q > 2 {
            bad.push(format!(
                "{case}: move {m} replace_content {r} mounts {q} at rest {rested}"
            ));
        }
        // Hearth took nothing that was refused (the edit of the last
        // case goes up at the old name once the rename is undone: R18).
        let want: &[u8] = if case == "rename and edit" {
            b"edit"
        } else {
            b"c1"
        };
        assert_eq!(
            w.remote.read_path(&["Team", "f.txt"]).as_deref(),
            Some(want),
            "{case}"
        );
    }
    assert!(bad.is_empty(), "requests without end: {bad:?}");
}

/// After two refusals against the rights held an edit is listed
/// `read_only` "and left to a change of the item or of the mounts".
/// Days later the person saves the file again, and Hearth refuses
/// nothing any more: that is a change of the item, and the edit goes.
#[test]
fn rc12_b2_an_edit_listed_after_two_refusals_goes_when_the_person_saves_again() {
    let (mut w, mut e) = share(54_110);
    w.fs.write(&["Team", "f.txt"], b"edit one");
    refuse(&mut w, "replace_content");
    refuse(&mut w, "replace_content");
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    println!(
        "RC12 B2 after two refusals: replace_content {} mounts {}; listed {:?}",
        sent(&w, from, "replace_content"),
        sent(&w, from, "mounts"),
        listed(&e)
    );
    assert_eq!(sent(&w, from, "replace_content"), 2);
    hours(&mut w, &mut e, 48);
    assert_eq!(sent(&w, from, "replace_content"), 2, "no timer sends it");
    w.clock.advance(HOUR);
    w.fs.write(&["Team", "f.txt"], b"edit two");
    let from2 = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    hours(&mut w, &mut e, 3);
    let on_hearth = w.remote.read_path(&["Team", "f.txt"]);
    println!(
        "RC12 B2 saved again two days later, nothing refused: replace_content {} mounts {}; on Hearth {:?}; listed {:?}",
        sent(&w, from2, "replace_content"),
        sent(&w, from2, "mounts"),
        on_hearth.as_deref().map(String::from_utf8_lossy),
        listed(&e)
    );
    assert_eq!(
        on_hearth.as_deref(),
        Some(&b"edit two"[..]),
        "a new save of a file listed for a refusal of the past is never sent"
    );
    assert_empty(&listed(&e));
}

/// The first refusal's note when its change is overtaken, not put back:
/// (a) the person deletes the file; (b) the person renames it (the
/// edit is still to go, with another step first); (c) the web edits
/// the file too (a conflict). Days later an edit of a file in the same
/// place is refused once: a first refusal, one read of the mounts, sent
/// again, taken.
#[test]
fn rc12_b3_a_first_refusals_note_when_its_change_is_overtaken() {
    let mut bad = Vec::new();
    for case in ["deleted", "renamed", "edited on the web too"] {
        let (mut w, mut e) = share(54_120);
        w.fs.write(&["Team", "f.txt"], b"edit one");
        refuse(&mut w, "replace_content");
        let from = w.remote.log.len();
        changed(&mut e, "Team");
        for _ in 0..BOUND {
            if sent(&w, from, "mounts") > 0 {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(sent(&w, from, "replace_content"), 1, "{case}");
        let name = match case {
            "deleted" => {
                w.fs.remove(&["Team", "f.txt"]);
                changed(&mut e, "Team");
                settle(&mut w, &mut e);
                w.fs.write(&["Team", "f.txt"], b"c2");
                "f.txt"
            }
            "renamed" => {
                w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
                "g.txt"
            }
            _ => {
                w.remote.client_write(&["Team", "f.txt"], b"web edit");
                e.notify(Event::RemoteHint);
                "f.txt"
            }
        };
        changed(&mut e, "Team");
        settle(&mut w, &mut e);
        let first_round = (
            sent(&w, from, "replace_content"),
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
        );
        assert_converged(&w, &e);
        hours(&mut w, &mut e, 48);
        w.clock.advance(HOUR);
        w.fs.write(&["Team", name], b"edit two");
        refuse(&mut w, "replace_content");
        let from2 = w.remote.log.len();
        changed(&mut e, "Team");
        settle(&mut w, &mut e);
        hours(&mut w, &mut e, 3);
        let on_hearth = w.remote.read_path(&["Team", name]).as_deref() == Some(&b"edit two"[..]);
        println!(
            "RC12 B3 {case}: first round (replace_content, move, mounts) {first_round:?}; days later: replace_content {} mounts {}; on Hearth {on_hearth}; listed {:?}",
            sent(&w, from2, "replace_content"),
            sent(&w, from2, "mounts"),
            listed(&e)
        );
        if !(on_hearth && listed(&e).is_empty() && sent(&w, from2, "mounts") == 1) {
            bad.push(format!(
                "{case}: on Hearth {on_hearth}, mounts {}, listed {:?}",
                sent(&w, from2, "mounts"),
                listed(&e)
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a first refusal judged by an old note: {bad:?}"
    );
}

/// A rename refused twice and undone (R18); days later the person makes
/// the very same rename again, and Hearth refuses once (rights taken
/// and given back): a first refusal, one read, sent again, taken. And
/// the same rename refused every time when the person has made a new
/// file at the old name: both contents are kept, and three days bring
/// no request without end (what the engine does there is printed).
#[test]
fn rc12_b4_the_same_rename_again_after_an_undo() {
    let (mut w, mut e) = share(54_130);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    println!(
        "RC12 B4 refused twice: move {} mounts {}; disk {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(w.fs.exists(&["Team", "f.txt"]), "undone (R18)");
    hours(&mut w, &mut e, 48);
    w.clock.advance(HOUR);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    let from2 = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    hours(&mut w, &mut e, 3);
    println!(
        "RC12 B4 the same rename two days later, refused once: move {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
        sent(&w, from2, "move"),
        sent(&w, from2, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        w.remote.read_path(&["Team", "g.txt"]).is_some(),
        "a first refusal of a new rename judged by the old one"
    );
    assert_eq!(sent(&w, from2, "mounts"), 1);
    assert_empty(&listed(&e));

    // The undo that cannot be made.
    let (mut w, mut e) = share(54_131);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.fs.write(&["Team", "f.txt"], b"new at the old name");
    for _ in 0..400 {
        refuse(&mut w, "move");
    }
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    let mut last = String::new();
    for step in 0..400 {
        let out = e.step(&mut w.env()).expect("ok");
        let now = format!(
            "disk {:?}; hearth {:?}; listed {:?}; requests {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e),
            &w.remote.log[from..]
        );
        if now != last {
            println!("RC12 B4 step {step}: {now}");
            last = now;
        }
        if !matches!(out, StepOutcome::Worked) {
            break;
        }
    }
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let mut rested = matches!(r, Settled::Idle { .. });
    for _ in 0..72 {
        w.clock.advance(HOUR);
        rested &= matches!(
            run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
            Settled::Idle { .. }
        );
    }
    println!(
        "RC12 B4 undo not possible, three days: move {} mounts {} at rest {rested}; disk {:?}; hearth {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(rested && sent(&w, from, "move") <= 2, "moves without end");
    let all: Vec<Vec<u8>> = w.fs.user_files().values().cloned().collect();
    assert!(
        all.iter().any(|b| b.as_slice() == b"c1")
            && all.iter().any(|b| b.as_slice() == b"new at the old name"),
        "both contents kept"
    );
}

/// A rights change of another mount ends no note it should keep: a
/// rename in a share that Hearth refuses every time (the mounts give
/// every right), while another share's rights change again and again.
/// Each such change lets the engine judge afresh (one more read is not
/// needed: it just had one); the requests stay bounded by the changes.
#[test]
fn rc12_b5_rights_changing_elsewhere_do_not_make_a_storm() {
    let (mut w, mut e) = share(54_140);
    w.remote
        .add_mount("other:1", "share", "other:1", "Other", "bob");
    w.remote.client_write(&["Other", "o.txt"], b"o");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    for _ in 0..400 {
        refuse(&mut w, "move");
    }
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    let before = (sent(&w, from, "move"), sent(&w, from, "mounts"));
    let mut flips = 0;
    for i in 0..10 {
        let perms = w.remote.mount_mut("other:1").perms;
        w.remote.mount_mut("other:1").perms = if i % 2 == 0 { 1 } else { perms | 31 };
        flips += 1;
        e.notify(Event::RemoteHint);
        w.clock.advance(HOUR);
        let _ = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    }
    println!(
        "RC12 B5 before the flips (move, mounts) {before:?}; after {flips} flips of another share's rights: move {} mounts {}; disk {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        sent(&w, from, "move") <= before.0 + 2 * flips,
        "more than two moves per change of rights"
    );
}

/// A circle refused for rights (R53 point 4, R18): two files of a share
/// swap names on the device, and Hearth refuses every move 403 though
/// the mounts give every right. As for a single move: sent, the mounts
/// read, sent once more, then the moves are undone on the device and
/// nothing more is asked. Three days of it, the requests counted.
#[test]
fn rc12_b6_a_circle_refused_every_time_is_undone_and_not_sent_again_and_again() {
    a_circle_refused(400);
}

/// The same circle refused once (rights taken and given back before
/// the device read the mounts): what the engine does is printed. The
/// lead's ruling of 2026-12-05 for a single move is one read of the
/// mounts and the move sent once more; whether a circle is to do the
/// same is put to the lead in the review (the scene asserts only that
/// both contents are kept and the device rests).
#[test]
fn rc12_b6b_a_circle_refused_once() {
    a_circle_refused(1);
}

fn a_circle_refused(times: usize) {
    let (mut w, mut e) = share(54_150);
    w.remote.client_write(&["Team", "x.txt"], b"X");
    w.remote.client_write(&["Team", "y.txt"], b"Y");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "x.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "y.txt"], &["Team", "x.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "y.txt"]);
    for _ in 0..times {
        refuse(&mut w, "move");
    }
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    let first = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let at_first = (sent(&w, from, "move"), sent(&w, from, "mounts"));
    let mut rested = matches!(first, Settled::Idle { .. });
    for _ in 0..72 {
        w.clock.advance(HOUR);
        rested &= matches!(
            run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
            Settled::Idle { .. }
        );
    }
    let files = w.fs.user_files();
    println!(
        "RC12 B6 refused {times} time(s): at first rest (move, mounts) {at_first:?}; after three days: move {} mounts {} at rest {rested}; disk x={:?} y={:?}; hearth x={:?} y={:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        files
            .get("Team/x.txt")
            .map(|b| String::from_utf8_lossy(b).into_owned()),
        files
            .get("Team/y.txt")
            .map(|b| String::from_utf8_lossy(b).into_owned()),
        w.remote
            .read_path(&["Team", "x.txt"])
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        w.remote
            .read_path(&["Team", "y.txt"])
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        listed(&e)
    );
    assert!(rested, "at rest");
    assert!(
        sent(&w, from, "move") <= 8,
        "moves without end: {}",
        sent(&w, from, "move")
    );
    let all: Vec<&[u8]> = files.values().map(Vec::as_slice).collect();
    assert!(
        all.contains(&&b"X"[..]) && all.contains(&&b"Y"[..]),
        "both kept"
    );
    // R18: undone, or listed where it cannot be; never left apart and
    // unlisted.
    let undone = files.get("Team/x.txt").map(Vec::as_slice) == Some(b"X")
        && files.get("Team/y.txt").map(Vec::as_slice) == Some(b"Y");
    let taken = w.remote.read_path(&["Team", "x.txt"]).as_deref() == Some(&b"Y"[..]);
    assert!(
        undone || taken || !listed(&e).is_empty(),
        "the swap is neither taken, undone nor listed"
    );
}

/// A refused move's note ends when the item leaves the place the person
/// gave it, also for another folder under the same name: a rename is
/// refused twice (to be undone); before the engine's step the person
/// moves the file on into a folder, keeping the new name. That is
/// another move, and Hearth takes it.
#[test]
fn rc12_b7_a_refused_rename_moved_on_into_a_folder_under_the_same_name() {
    let (mut w, mut e) = share(54_160);
    w.remote.client_mkdir(&["Team", "sub"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    for _ in 0..BOUND {
        if sent(&w, from, "move") == 2 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert_eq!(sent(&w, from, "move"), 2);
    assert!(
        w.fs.exists(&["Team", "g.txt"]),
        "the scene's premise: not yet undone"
    );
    w.fs.rename(&["Team", "g.txt"], &["Team", "sub", "g.txt"]);
    changed(&mut e, "Team");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "sub"])));
    settle(&mut w, &mut e);
    hours(&mut w, &mut e, 3);
    println!(
        "RC12 B7 move {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        w.fs.exists(&["Team", "sub", "g.txt"]),
        "the person's second move was put back with no request"
    );
    assert!(w.remote.read_path(&["Team", "sub", "g.txt"]).is_some());
    assert_empty(&listed(&e));
}

// ----- C: what the device has heard (the lead's ruling on MQ12) -----
