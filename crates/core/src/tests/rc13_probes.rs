//! Scenes of the seventh review (docs/reviews/2026-12-05-core-fixes-7.md),
//! run as `crates/core/src/tests/rc13_probes.rs` (with `mod rc13_probes;`
//! in `tests.rs`) at 6f067cd. Each asserts the end the plan, the rulings
//! and the guard's written invariants (docs/core-design.md, "The guards
//! around a pass", points 1 to 6) give, and prints what it found
//! (`RC13 ...`; run with `--nocapture --test-threads=1`). A scene that
//! fails is a finding of the review; the review's text says which fail.

use super::e54_e61::{many_in_d, run_to_question};
use super::*;
use crate::engine::Event;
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

fn changed(e: &mut Engine<MemStore>, folder: &[&str]) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(folder)));
    e.notify(Event::FolderChanged(LocalPath::root()));
}

// ----- Q: the quiet day against what is carried out -----

// ----- M: mounts -----

// ----- K: kinds of change -----

/// Conflict copies are no removal: the person edits 60 of 80 files and the
/// web replaces the same 60. Every version is kept (as conflict copies),
/// nothing is counted, no question.
#[test]
fn rc13_k2_conflict_copies_are_not_counted() {
    let (mut w, mut e, names) = many_in_d(63_210, 80);
    for nm in &names[..60] {
        w.fs.write(&["d", nm.as_str()], format!("dev {nm}").as_bytes());
        w.remote
            .client_write(&["d", nm.as_str()], format!("web {nm}").as_bytes());
    }
    changed(&mut e, &["d"]);
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!("RC13 K2 asked {:?}", asked.as_ref().map(|v| &v.items));
    assert!(asked.is_none());
    settle(&mut w, &mut e);
    let disk = w.fs.user_files();
    for nm in &names[..60] {
        for c in [format!("dev {nm}"), format!("web {nm}")] {
            assert!(disk.values().any(|v| v == c.as_bytes()), "{c} kept");
        }
    }
}

// ----- S: stops after an answer -----

// ----- N: the rulings N5, N6 -----

/// N5 by its own text: a single move's first refusal against the rights
/// held gets a read of the mounts and a second try; another move is
/// another change, with its own first try. A circle's note is of its
/// kind alone. The person swaps x and y; Hearth refuses once; the device
/// reads the mounts. Before it sends the circle again the person swaps y
/// and f as well (now a circle of three, another change). Hearth refuses
/// that circle once (a passing refusal). Ruled: its first refusal, a read
/// and a second try, which Hearth takes. Read as the note of the first
/// circle, it is undone at once by R18.
#[test]
fn rc13_n5_another_circle_after_a_first_refusal_has_its_own_first_try() {
    let (mut w, mut e) = setup(63_400, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"F");
    w.remote.client_write(&["Team", "x.txt"], b"X");
    w.remote.client_write(&["Team", "y.txt"], b"Y");
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "x.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "y.txt"], &["Team", "x.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "y.txt"]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "move".into(),
        403,
        "no_permission".into(),
    ));
    let from = w.remote.log.len();
    changed(&mut e, &["Team"]);
    // Up to the read of the mounts after the first refusal.
    for _ in 0..BOUND {
        if sent(&w, from, "mounts") >= 1 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    // The person turns the swap into a circle of three: y.txt (holding Y's
    // content... X) goes to f.txt and f.txt to y.txt.
    w.fs.rename(&["Team", "y.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "f.txt"], &["Team", "y.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "f.txt"]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "move".into(),
        403,
        "no_permission".into(),
    ));
    changed(&mut e, &["Team"]);
    settle(&mut w, &mut e);
    let disk = w.fs.user_files();
    println!(
        "RC13 N5 mounts reads {}, moves {}; disk {:?}; Hearth {:?}; listed {:?}",
        sent(&w, from, "mounts"),
        sent(&w, from, "move"),
        disk,
        w.remote.files(),
        listed(&e)
    );
    // The person's names stand on the device (x: Y, y: F, f: X).
    assert_eq!(disk.get("Team/x.txt").map(Vec::as_slice), Some(&b"Y"[..]));
    assert_eq!(disk.get("Team/y.txt").map(Vec::as_slice), Some(&b"F"[..]));
    assert_eq!(disk.get("Team/f.txt").map(Vec::as_slice), Some(&b"X"[..]));
}

/// N6 after the ruling: the moved file stays at g.txt (Hearth's f.txt
/// entry), the person's new f.txt stays untouched. Then the web edits
/// Hearth's f.txt. The review asked whether the new content reaches the
/// moved file; the lead's ruling of 2026-12-05 (the seventh review's N5):
/// it does not, by I10 (what cannot sync is left untouched where it is,
/// listed), and the listing stays while it holds. Adopted with that end:
/// the person's new f.txt is not overwritten, not moved aside, not
/// uploaded; g.txt keeps its content and stays listed `read_only_move`.
#[test]
fn rc13_n6_the_web_edits_the_entry_while_the_persons_new_file_holds_its_name() {
    let (mut w, mut e) = setup(63_410, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.fs.write(&["Team", "f.txt"], b"new at the old name");
    for _ in 0..400 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "move".into(),
            403,
            "no_permission".into(),
        ));
    }
    changed(&mut e, &["Team"]);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote
        .client_write(&["Team", "f.txt"], b"c2 from the web");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    for _ in 0..24 {
        w.clock.advance(HOUR);
        settle(&mut w, &mut e);
    }
    let disk = w.fs.user_files();
    println!(
        "RC13 N6 disk {disk:?}; Hearth {:?}; sent {:?}; listed {:?}",
        w.remote.files(),
        w.remote.log[from..]
            .iter()
            .filter(|r| *r != "wait" && *r != "changes" && *r != "ack")
            .collect::<Vec<_>>(),
        listed(&e)
    );
    assert_eq!(
        disk.get("Team/f.txt").map(Vec::as_slice),
        Some(&b"new at the old name"[..])
    );
    assert!(!disk.keys().any(|k| k.contains(" (conflict ")), "{disk:?}");
    for kind in ["create_file", "upload_start", "replace_content"] {
        assert_eq!(sent(&w, from, kind), 0, "{kind}");
    }
    assert_eq!(
        disk.get("Team/g.txt").map(Vec::as_slice),
        Some(&b"c1"[..]),
        "the listed item is left untouched (I10)"
    );
    assert!(
        listed(&e).contains(&(ProblemKind::ReadOnly, "Team/g.txt".into())),
        "the listing stays while it holds: {:?}",
        listed(&e)
    );
}

// ----- L: the lead's two simulator findings on 6f067cd -----
