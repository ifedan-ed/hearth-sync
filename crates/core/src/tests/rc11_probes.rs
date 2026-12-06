//! Scenes of the fifth review (docs/reviews/2026-12-05-core-fixes-5.md
//! on the review's branch), kept as regressions. Each asserts the end
//! the plan, the invariants and the rulings give, and prints what it
//! found (`RC11 ...`, with `--nocapture`). At 57b151c three failed:
//! `rc11_b3` (F1), `rc11_c2` (F2) and `rc11_c4` (F3); all pass since
//! their fixes. `rc11_b4` and `rc11_b8` are the tests of most of MQ12's
//! print (Hearth's content, the device's content, folder and name, the
//! look before an upload's step).

use super::*;
use crate::engine::{Event, StepOutcome};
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

// ----- B: the mass-change answer (R1, 32ec6d9) -----

/// The engine is stopped and started on the same store.
fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok")
}

// ----- C: a move refused 403 (R18, R46; 92e1ce7) -----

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

/// The person moves a file out of a share into home. (a) Hearth refuses
/// once though the rights are there: one read of the mounts, sent
/// again, taken. (b) The share lost the right to delete, unknown to
/// the device: one move, one read, undone (R18). (c) As (b), and the
/// person has made a new file at the old name meanwhile: nothing is
/// overwritten, both contents are kept, the move is listed, and three
/// hours bring no further request.
#[test]
fn rc11_c1_a_move_out_of_a_share_refused_for_rights() {
    for case in ["refused once", "rights gone", "rights gone, old name taken"] {
        let (mut w, mut e) = share(53_100);
        w.fs.rename(&["Team", "f.txt"], &["moved.txt"]);
        match case {
            "refused once" => refuse(&mut w, "move"),
            _ => w.remote.mount_mut("team:1").perms = 1,
        }
        if case == "rights gone, old name taken" {
            w.fs.write(&["Team", "f.txt"], b"new at the old name");
        }
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::FolderChanged(LocalPath::root()));
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            let _ = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        }
        println!(
            "RC11 C1 {case}: {r:?}; moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert!(matches!(r, Settled::Idle { .. }), "{case}: {r:?}");
        assert_nothing_lost(&w, &[b"c1", b"h"]);
        match case {
            "refused once" => {
                assert_eq!(sent(&w, from, "move"), 2, "{case}");
                assert_eq!(sent(&w, from, "mounts"), 1, "{case}");
                assert_eq!(
                    w.remote.read_path(&["moved.txt"]).as_deref(),
                    Some(&b"c1"[..])
                );
                assert_empty(&listed(&e));
                assert_converged(&w, &e);
            }
            "rights gone" => {
                assert_eq!(sent(&w, from, "move"), 1, "{case}");
                assert!(sent(&w, from, "mounts") <= 2, "{case}");
                assert!(w.fs.exists(&["Team", "f.txt"]), "{case}: undone (R18)");
                assert!(!w.fs.exists(&["moved.txt"]), "{case}");
                assert_eq!(
                    w.remote.read_path(&["Team", "f.txt"]).as_deref(),
                    Some(&b"c1"[..])
                );
                assert!(
                    w.remote.read_path(&["moved.txt"]).is_none(),
                    "{case}: nothing of the share entered home"
                );
                assert_empty(&listed(&e));
            }
            _ => {
                assert_eq!(sent(&w, from, "move"), 1, "{case}");
                assert_nothing_lost(&w, &[b"new at the old name"]);
                assert_eq!(
                    w.remote.read_path(&["Team", "f.txt"]).as_deref(),
                    Some(&b"c1"[..])
                );
                assert!(
                    w.remote.read_path(&["moved.txt"]).is_none(),
                    "{case}: nothing of the share entered home"
                );
                assert!(!listed(&e).is_empty(), "{case}: apart and nothing listed");
            }
        }
    }
}

/// What the note of a first refusal leaves behind when the change it
/// was for goes away before it is sent again. The person renames (or
/// edits) a file; Hearth refuses once, the mounts are read and confirm
/// the rights; before the second try the person puts the file back as
/// it was. Days later the person makes the same kind of change, and
/// Hearth refuses once again (rights taken and given back). That is a
/// FIRST refusal since the rights were confirmed: one read of the
/// mounts, sent again, taken (the lead's ruling on R18 and R46).
#[test]
fn rc11_c2_a_refusal_noted_for_a_change_that_went_away() {
    let mut bad = Vec::new();
    for case in ["rename", "edit"] {
        let (mut w, mut e) = share(53_110);
        let request = if case == "rename" {
            "move"
        } else {
            "replace_content"
        };
        if case == "rename" {
            w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        } else {
            w.fs.write(&["Team", "f.txt"], b"edit one");
        }
        refuse(&mut w, request);
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        for _ in 0..BOUND {
            if sent(&w, from, "mounts") > 0 {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(sent(&w, from, request), 1, "{case}: refused once");
        assert_eq!(sent(&w, from, "mounts"), 1, "{case}: the mounts read");
        // The person puts it back before the second try.
        if case == "rename" {
            w.fs.rename(&["Team", "g.txt"], &["Team", "f.txt"]);
        } else {
            w.fs.write(&["Team", "f.txt"], b"c1");
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        let second = sent(&w, from, request);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        // Days later.
        for _ in 0..48 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        if case == "rename" {
            w.fs.rename(&["Team", "f.txt"], &["Team", "h.txt"]);
        } else {
            w.fs.write(&["Team", "f.txt"], b"edit two");
        }
        refuse(&mut w, request);
        let from2 = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        let on_hearth = if case == "rename" {
            w.remote.read_path(&["Team", "h.txt"]).is_some()
        } else {
            w.remote.read_path(&["Team", "f.txt"]).as_deref() == Some(&b"edit two"[..])
        };
        println!(
            "RC11 C2 {case}: sent in the first round {second}; days later: {request} {} mounts {}; on Hearth {on_hearth}; disk {:?}; listed {:?}",
            sent(&w, from2, request),
            sent(&w, from2, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        if !(on_hearth && listed(&e).is_empty() && sent(&w, from2, "mounts") == 1) {
            bad.push(format!(
                "{case}: on Hearth {on_hearth}, mounts read {}, listed {:?}, disk {:?}",
                sent(&w, from2, "mounts"),
                listed(&e),
                w.fs.user_files().keys().collect::<Vec<_>>()
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a first refusal judged as a second: {bad:?}"
    );
}

/// What `refused_moves` leaves behind. (a) A move out of a share that
/// lost its rights cannot be undone (the old name is taken): listed.
/// Then the share gives every right again and the device hears of it:
/// the move is sent, nothing stays listed. (b) A rename refused twice
/// against the rights held is to be undone (R18); the person renames
/// the file back by hand before the engine does. Days later the person
/// renames it again and Hearth refuses nothing: the rename is sent.
#[test]
// The review's three cases are told as one scene, each a block.
#[allow(clippy::too_many_lines)]
fn rc11_c4_a_move_once_refused_is_sent_when_nothing_refuses_it_any_more() {
    let mut bad = Vec::new();
    // (a)
    {
        let (mut w, mut e) = share(53_130);
        w.fs.rename(&["Team", "f.txt"], &["moved.txt"]);
        w.remote.mount_mut("team:1").perms = 1;
        w.fs.write(&["Team", "f.txt"], b"new at the old name");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        println!("RC11 C4a listed while read-only: {:?}", listed(&e));
        assert_ne!(listed(&e), [], "listed while read-only");
        w.remote.mount_mut("team:1").perms = 31;
        let from = w.remote.log.len();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        println!(
            "RC11 C4a rights back: moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert!(sent(&w, from, "mounts") >= 1, "the device read the mounts");
        assert_nothing_lost(&w, &[b"c1", b"new at the old name"]);
        if !(listed(&e).is_empty()
            && w.remote.read_path(&["moved.txt"]).as_deref() == Some(&b"c1"[..]))
        {
            bad.push(format!(
                "(a) rights back, still listed {:?}, hearth {:?}",
                listed(&e),
                w.remote.files().keys().collect::<Vec<_>>()
            ));
        }
    }
    // (b)
    {
        let (mut w, mut e) = share(53_131);
        w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        refuse(&mut w, "move");
        refuse(&mut w, "move");
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        for _ in 0..BOUND {
            if sent(&w, from, "move") == 2 {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(sent(&w, from, "move"), 2, "refused twice");
        if w.fs.exists(&["Team", "g.txt"]) {
            w.fs.rename(&["Team", "g.txt"], &["Team", "f.txt"]);
        }
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        for _ in 0..48 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        w.fs.rename(&["Team", "f.txt"], &["Team", "h.txt"]);
        let from2 = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        println!(
            "RC11 C4b days later, nothing refused: moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from2, "move"),
            sent(&w, from2, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        if w.remote.read_path(&["Team", "h.txt"]).is_none() {
            bad.push(format!(
                "(b) the rename was undone with {} requests, disk {:?}",
                sent(&w, from2, "move"),
                w.fs.user_files().keys().collect::<Vec<_>>()
            ));
        }
    }
    // (c) As (a), but the device hears that the share lost its rights
    // after the move was planned and before its step (the refusal the
    // rights held explain). The old name is taken: listed. Then the
    // rights come back.
    {
        let (mut w, mut e) = share(53_132);
        w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        let planned = |e: &Engine<MemStore>| {
            e.observe()
                .expect("observable")
                .ops
                .iter()
                .any(|o| o.kind == crate::tree::OpKind::MoveRemote)
        };
        for _ in 0..BOUND {
            if planned(&e) {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert!(planned(&e), "the rename is planned");
        w.remote.mount_mut("team:1").perms = 1;
        w.fs.write(&["Team", "f.txt"], b"new at the old name");
        let from = w.remote.log.len();
        e.wait_remote(&mut w.env(), 0).expect("no store failure");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        println!(
            "RC11 C4c read-only: moves {} mounts {}; disk {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        w.remote.mount_mut("team:1").perms = 31;
        let from = w.remote.log.len();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        for _ in 0..3 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        println!(
            "RC11 C4c rights back: moves {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert_nothing_lost(&w, &[b"c1", b"new at the old name"]);
        if !(listed(&e).is_empty()
            && w.remote.read_path(&["Team", "g.txt"]).as_deref() == Some(&b"c1"[..]))
        {
            bad.push(format!(
                "(c) rights back, listed {:?}, hearth {:?}",
                listed(&e),
                w.remote.files().keys().collect::<Vec<_>>()
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a refusal of the past decides a move of today: {bad:?}"
    );
}

/// A stop at every step of the round "rename refused once, mounts read,
/// sent again", and of "refused twice, undone": each ends with the two
/// sides equal, nothing listed, the content kept, and at most three
/// moves sent in all.
#[test]
fn rc11_c3_a_stop_at_every_step_of_a_refused_rename() {
    for refusals in [1usize, 2] {
        let mut k = 0;
        loop {
            let (mut w, mut e) = share(53_120);
            w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
            for _ in 0..refusals {
                refuse(&mut w, "move");
            }
            let from = w.remote.log.len();
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
            let mut done = false;
            for _ in 0..k {
                if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
                    done = true;
                    break;
                }
            }
            let mut e = restart(e);
            settle(&mut w, &mut e);
            for _ in 0..2 {
                w.clock.advance(3_600_000_000_000);
                settle(&mut w, &mut e);
            }
            assert_nothing_lost(&w, &[b"c1", b"h"]);
            assert_converged(&w, &e);
            assert_empty(&listed(&e));
            assert!(
                sent(&w, from, "move") <= 3,
                "{refusals} refusals, stop at {k}: {} moves",
                sent(&w, from, "move")
            );
            assert!(
                w.fs.exists(&["Team", "g.txt"]) != w.fs.exists(&["Team", "f.txt"]),
                "{refusals} refusals, stop at {k}: {:?}",
                w.fs.user_files().keys().collect::<Vec<_>>()
            );
            if done {
                break;
            }
            k += 1;
        }
        println!("RC11 C3 {refusals} refusals: stops at steps 0..={k}");
    }
}

// ----- D: the name clash of a file brought back (R42; 92e1ce7) -----

/// The fourth review's A3 world (`Team` holds `f4.txt`; the person
/// deletes `Team (2)/f4.txt`, which the web moves into `Team` under a
/// name the volume cannot hold): listed `name_clash`. Then the holder
/// of the name goes (the web deletes it, or renames it; or the share
/// gives every right and the person deletes it here). The clash must
/// end: the file comes back under the name it had (or, with the right
/// to delete, the person's first delete goes to Hearth), and no clash
/// stays listed.
#[test]
fn rc11_d1_the_clash_of_a_file_brought_back_ends_when_the_holder_goes() {
    for how in ["deleted on the web", "renamed on the web", "deleted here"] {
        let (mut w, mut e) = setup(53_200, VolumeRules::WINDOWS);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote
            .add_mount("team:2", "share", "team:2", "Team (2)", "bob");
        w.remote.client_write(&["Team", "f4.txt"], b"other");
        w.remote.client_write(&["Team (2)", "f4.txt"], b"c2");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.remote.mount_mut("team:1").perms = 5;
        w.remote.mount_mut("team:1").trash = false;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.remove(&["Team (2)", "f4.txt"]);
        w.remote
            .client_move(&["Team (2)", "f4.txt"], &["Team", "time 10:30"]);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        println!("RC11 D1 {how}: clash {:?}", listed(&e));
        assert_eq!(
            listed(&e),
            [(ProblemKind::NameClash, "Team/time 10:30".to_owned())],
            "{how}"
        );
        match how {
            "deleted on the web" => w.remote.client_delete(&["Team", "f4.txt"]),
            "renamed on the web" => w
                .remote
                .client_move(&["Team", "f4.txt"], &["Team", "g4.txt"]),
            _ => {
                w.remote.mount_mut("team:1").perms = 31;
                e.notify(Event::RemoteHint);
                settle(&mut w, &mut e);
                w.fs.remove(&["Team", "f4.txt"]);
            }
        }
        e.notify(Event::RemoteHint);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        for _ in 0..2 {
            w.clock.advance(3_600_000_000_000);
            settle(&mut w, &mut e);
        }
        println!(
            "RC11 D1 {how}: after: disk {:?}; hearth {:?}; listed {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        assert!(
            listed(&e)
                .iter()
                .all(|(k, _)| *k != ProblemKind::NameClash && *k != ProblemKind::Stuck),
            "{how}: the clash stays though the name is free: {:?}",
            listed(&e)
        );
        if how == "deleted here" {
            // With the right to delete given, the person's two deletes
            // (of the file, at the start, and of the holder) both go to
            // Hearth: nothing is left on either side, nothing listed.
            assert_empty(&listed(&e));
            assert_converged(&w, &e);
        } else {
            assert_nothing_lost(&w, &[b"c2"]);
            assert_eq!(
                w.fs.read_file(&["Team", "f4.txt"]).as_deref(),
                Some(&b"c2"[..]),
                "{how}: the file is not back under the name it had"
            );
        }
    }
}
