//! The eleventh review of the core fixes (docs/reviews/2026-12-05-core-fixes-11.md):
//! its scenes as written there. Each prints what it found; the review's
//! logs hold the runs. Scope A: point 5 across a stop (F1) with a second
//! stop in the start's sweep, and a start on the state the old order left.
//! Scope B: the R1 shapes the tenth review only read.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpRow};

fn ops_of(e: &Engine<MemStore>, kind: OpKind) -> Vec<OpRow> {
    e.store()
        .ops()
        .expect("readable")
        .into_iter()
        .filter(|o| o.kind == kind)
        .collect()
}

/// Steps without waking timers (a waiting retry stays waiting) until `f`
/// holds; whether it did.
fn step_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    mut f: impl FnMut(&World, &Engine<MemStore>) -> bool,
) -> bool {
    for _ in 0..2_000 {
        if f(w, e) {
            return true;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            _ => return f(w, e),
        }
    }
    f(w, e)
}

fn refuse(w: &mut World, name: &str, k: usize) {
    for _ in 0..k {
        w.remote
            .faults
            .push_back(Fault::RefuseRequest(name.into(), 503, "unavailable".into()));
    }
}

// ----- Scope B 1: moves across three mounts with a count waiting -----

// ----- Scope B 2: a mount leaving while its count waits -----

// ----- Scope B 3: a quiet day crossing an answer -----

// ----- Scope B 4: a restart between a heard move and its carrying out -----

// ----- Scope A, F1: point 5 across a stop -----

// ----- Scope A, F3: a creation retried by the same operation -----

/// Steps for `minutes` of the clock, waking at each timer; the number of
/// requests named `name` sent (the tenth review's `requests_in`).
fn requests_in(w: &mut World, e: &mut Engine<MemStore>, name: &str, minutes: i64) -> usize {
    let from = w.remote.log.len();
    let end = w.clock.now_ns() + minutes * 60_000_000_000;
    for _ in 0..20_000 {
        if w.clock.now_ns() >= end {
            break;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Idle { wake_at } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                let t = wake_at
                    .unwrap_or(end)
                    .min(end)
                    .max(w.clock.now_ns() + 1_000_000_000);
                w.clock.set(t);
            }
            StepOutcome::Paused(PauseReason::MassChange(_)) => break,
            _ => {}
        }
    }
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// F3's folder half: a new folder against an hour of 503s to every
/// `make_folder`, beside an edit against an hour of 503s to every
/// `replace_content`.
#[test]
fn rc17_f3_a_folder_creation_refused_503_keeps_its_backoff() {
    let mut sent = Vec::new();
    for request in ["make_folder", "replace_content"] {
        let (mut w, mut e) = setup(17_030, VolumeRules::LINUX);
        w.remote.client_write(&["d", "old.txt"], b"old");
        settle(&mut w, &mut e);
        refuse(&mut w, request, 2_000);
        if request == "make_folder" {
            w.fs.mkdir_all(&["d", "new"]);
        } else {
            w.fs.write(&["d", "old.txt"], b"device");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let n = requests_in(&mut w, &mut e, request, 60);
        println!("RC17 F3 {request}: {n} sent in an hour of 503s");
        sent.push(n);
    }
    assert!(sent[0] <= sent[1] * 2, "{sent:?}");
}

/// F3 with the file renamed between two tries: `d/a.txt` is new, its
/// creation refused 503 once; before the retry the person renames it to
/// `b.txt` and writes a new `a.txt`. The retry sends the old operation
/// (same content, unchecked place). Both must end on Hearth as on the
/// device, nothing lost, nothing listed.
#[test]
fn rc17_f3_a_file_renamed_between_two_tries_of_its_creation() {
    let (mut w, mut e) = synced(17_031, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
    refuse(&mut w, "create_file", 1);
    w.fs.write(&["d", "a.txt"], b"first");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let tried = step_until(&mut w, &mut e, |_, e| {
        ops_of(e, OpKind::UploadNew).iter().any(|o| o.attempt > 0)
    });
    assert!(tried, "the creation was refused once");
    let from = w.remote.log.len();
    w.fs.rename(&["d", "a.txt"], &["d", "b.txt"]);
    w.fs.write(&["d", "a.txt"], b"second");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    println!(
        "RC17 F3r requests after the rename {:?} hearth a {:?} b {:?} problems {:?}",
        w.remote.log[from..]
            .iter()
            .filter(|r| !matches!(r.as_str(), "changes" | "wait" | "ack" | "hello" | "mounts"))
            .collect::<Vec<_>>(),
        w.remote.read_path(&["d", "a.txt"]),
        w.remote.read_path(&["d", "b.txt"]),
        e.observe().expect("ok").problems
    );
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["d", "b.txt"]).as_deref(),
        Some(&b"first"[..])
    );
    assert_eq!(
        w.remote.read_path(&["d", "a.txt"]).as_deref(),
        Some(&b"second"[..])
    );
}

/// F3's folder half with the folder renamed between two tries: never
/// made at the place it left.
#[test]
fn rc17_f3_a_folder_renamed_between_two_tries_of_its_creation() {
    let (mut w, mut e) = synced(17_032, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
    refuse(&mut w, "make_folder", 1);
    w.fs.mkdir_all(&["d", "n"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let tried = step_until(&mut w, &mut e, |_, e| {
        ops_of(e, OpKind::MkdirRemote).iter().any(|o| o.attempt > 0)
    });
    assert!(tried, "the creation was refused once");
    w.fs.rename(&["d", "n"], &["d", "m"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let mut seen_n = false;
    for _ in 0..BOUND {
        if w.remote.id_at(&["d", "n"]).is_some() {
            seen_n = true;
        }
        if let StepOutcome::Idle { wake_at: None } = step_or_wake(&mut w, &mut e) {
            break;
        }
    }
    settle(&mut w, &mut e);
    println!(
        "RC17 F3f made at the old place {seen_n}; hearth m {:?}",
        w.remote.id_at(&["d", "m"])
    );
    assert_converged(&w, &e);
    assert!(!seen_n, "made at the place it left");
}

/// F3's settle waits for the feed (`feed_read_since_asked`) before it
/// sends a creation again: the creation's answer is lost (it was made on
/// Hearth), the process goes on, and the retry must adopt what was made,
/// never send a second creation. For a file and for a folder.
#[test]
fn rc17_f3_a_lost_answer_is_adopted_not_sent_again() {
    for (request, folder) in [("create_file", false), ("make_folder", true)] {
        let (mut w, mut e) = synced(17_033, VolumeRules::LINUX, &[(&["d", "x.txt"], b"x")]);
        w.remote.faults.push_back(Fault::LostAfter);
        // `LostAfter` takes the next request whatever it is: stepped to the
        // creation first.
        w.remote.faults.clear();
        if folder {
            w.fs.mkdir_all(&["d", "n"]);
        } else {
            w.fs.write(&["d", "n"], b"new");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
        let kind = if folder {
            OpKind::MkdirRemote
        } else {
            OpKind::UploadNew
        };
        let mut armed = false;
        for _ in 0..2_000 {
            if !armed && !ops_of(&e, kind).is_empty() {
                w.remote.faults.push_back(Fault::LostAfter);
                armed = true;
            }
            if armed && w.remote.faults.is_empty() {
                break;
            }
            if let StepOutcome::Idle { wake_at: None } = e.step(&mut w.env()).expect("ok") {
                break;
            }
        }
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        let again = w.remote.log[from..]
            .iter()
            .filter(|r| *r == request)
            .count();
        println!(
            "RC17 F3l {request}: armed {armed}, sent again {again}, repeated {:?}, log {:?}",
            w.remote.repeated,
            w.remote.log[from..]
                .iter()
                .filter(|r| !matches!(r.as_str(), "changes" | "wait" | "ack" | "hello" | "mounts"))
                .collect::<Vec<_>>()
        );
        assert!(armed);
        assert_converged(&w, &e);
        assert_eq!(again, 0, "{request} sent again after its answer was lost");
    }
}
