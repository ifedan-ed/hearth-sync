//! Five terms that earlier scenes held and that the whole core suite let
//! go at 682a1c4 (mutants A11, A-wait, W1, RC-P1 and RR5 of the mutant
//! list). Each scene here puts back the strength its former killer lost.
//!
//! A11, A-wait and W1 are wakes: a node that waits must be woken by the
//! change it waits for. Since the once-per-stall decision of every
//! waiting node (`list_stuck`, `stall_replanned`), a wake that is lost
//! still ends the same, one stall later, and the older scenes, which
//! look only at the end, no longer tell the two apart. These scenes
//! check that the node is woken before any stall decides the waiting
//! nodes again (`Engine::stall_replans`).
//!
//! RC-P1: a pass cut at the operations budget asks whether its plan
//! holds a change no count holds (`holds_a_change_no_count_holds`)
//! before the approvals this pass ends are written; an approved item
//! whose print changed since the question is such a change, and the
//! rest of the plan is counted ahead. The full-budget scene (seed
//! 20619) ends those approvals in the same pass before counting, so it
//! no longer needed the term.
//!
//! RR5: a refusal noted against the rights held ends with the write that
//! went through. The older scene settled between the two edits, and the
//! clean decision at the node's next plan dropped the note as well.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::names::LocalPath;
use crate::testkit::Fault;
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

/// A full look at both sides, settled.
fn look_at_both(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// Steps as a host does (a timer due is waited for, Hearth's wait asked
/// when idle) until `done` holds; fails at the bound.
fn step_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    what: &str,
    done: impl Fn(&World, &Engine<MemStore>) -> bool,
) {
    for _ in 0..BOUND {
        if done(w, e) {
            return;
        }
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    panic!("never: {what}");
}

/// Mutant A11 (`place_onto_hearth` gives no folder to wait at): an edit
/// whose entry Hearth deleted, moved below two new folders (`New/Sub`),
/// waits at the topmost of them, `New`. `New` is refused for a full
/// quota (the edit waits), then, at the slow timer, for its name (a
/// hold): that listing wakes the edit, which goes up at its last synced
/// folder before any stall. Waiting at `Sub` it slept through the
/// listing, and only the stall's decision of every waiting node sent it
/// (the scene of `rv7_a11_*`, which sees only the end).
#[test]
fn a11_the_topmost_folders_listing_wakes_the_edit_before_any_stall() {
    let (mut w, mut e) = synced(47_193, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    w.fs.mkdir_all(&["New", "Sub"]);
    w.fs.write(&["a", "f.txt"], b"f edited here");
    w.fs.rename(&["a", "f.txt"], &["New", "Sub", "f.txt"]);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "make_folder".into(),
        507,
        "quota".into(),
    ));
    w.remote.client_delete(&["a", "f.txt"]);
    look_at_both(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::Quota, "New".to_owned())]);
    assert!(w.remote.read_path(&["a", "f.txt"]).is_none());
    w.remote.faults.push_back(Fault::RefuseRequest(
        "make_folder".into(),
        400,
        "name_refused".into(),
    ));
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    let stalls = e.stall_replans();
    step_until(&mut w, &mut e, "the edit goes up", |w, _| {
        w.remote.read_path(&["a", "f.txt"]).as_deref() == Some(&b"f edited here"[..])
    });
    assert_eq!(
        e.stall_replans(),
        stalls,
        "the edit was sent only by a stall's decision of the waiting nodes"
    );
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::NameRefused, "New".to_owned())]
    );
    assert_eq!(
        w.fs.read_file(&["New", "Sub", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..])
    );
}

/// Mutant A-wait (`wait_at` keeps the wait at the folder the file is
/// in): ruling A below a held folder found in one look. The person
/// moves the synced `a/f.txt` into `Team/sub`, a new folder inside their
/// own folder `Team`, which stands at a share's place, and edits it. The
/// file waits for `Team`, the topmost folder not on Hearth, and `Team`'s
/// listing (`mount_place_taken`) wakes it: the edit goes onto its entry
/// at `a/f.txt` before any stall. Parked on `sub`, it slept through the
/// listing until the stall's decision of every waiting node (the scene
/// of `ruling_a_an_edit_moved_below_a_held_folder_goes_onto_its_entry`,
/// its second half, which sees only the end).
#[test]
fn a_wait_a_held_folders_listing_wakes_the_edit_moved_below_it_before_any_stall() {
    let (mut w, mut e) = synced(14_260, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    let id = w.remote.id_at(&["a", "f.txt"]).expect("synced");
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "mine.txt"], b"mine");
    w.fs.mkdir_all(&["Team", "sub"]);
    w.fs.rename(&["a", "f.txt"], &["Team", "sub", "f.txt"]);
    w.fs.write(&["Team", "sub", "f.txt"], b"f edited here");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    e.notify(Event::RemoteHint);
    let stalls = e.stall_replans();
    step_until(&mut w, &mut e, "the edit goes onto its entry", |w, _| {
        w.remote.read_path(&["a", "f.txt"]).as_deref() == Some(&b"f edited here"[..])
    });
    assert_eq!(
        e.stall_replans(),
        stalls,
        "the edit was sent only by a stall's decision of the waiting nodes"
    );
    settle(&mut w, &mut e);
    look_at_both(&mut w, &mut e);
    assert_eq!(w.remote.id_at(&["a", "f.txt"]).as_ref(), Some(&id));
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::MountPlaceTaken, "Team".to_owned())]
    );
    assert_eq!(
        w.fs.read_file(&["Team", "sub", "f.txt"]).as_deref(),
        Some(&b"f edited here"[..])
    );
    let in_share: Vec<String> = w
        .remote
        .files()
        .into_keys()
        .filter(|k| k.starts_with("Team/"))
        .collect();
    assert_eq!(in_share, vec!["Team/theirs.txt".to_owned()]);
}

/// Mutant W1 (the folder that stays no longer wakes the file waiting for
/// it to go): the simulator's seed 20556 (the scene of
/// `seed_20556_a_folder_that_stays_wakes_the_file_waiting_for_it_to_go`).
/// Once Hearth's edit below the folder is heard, the folder stays and
/// the person's file at its name, which waited for the folder to go,
/// decides again at once and steps aside as a conflict copy: from the
/// news to the end, no stall decides the waiting nodes again. Without
/// the planner's wake the two waited for each other, and only the
/// stall's decision moved them.
#[test]
fn w1_the_folder_that_stays_wakes_the_file_with_no_stall() {
    for (seed, birth_times) in [(20_660, false), (20_661, true)] {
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
        step_until(&mut w, &mut e, "the session starts", |w, _| {
            w.remote.log[from..].iter().any(|r| r == "upload_start")
        });
        w.remote
            .client_write(&["n1.pdf", "n3.pdf"], b"c0 from work");
        w.fs.remove(&["n1.pdf"]);
        w.fs.write(&["n1.pdf"], b"c5");
        e.notify(Event::FolderChanged(LocalPath::root()));
        let mark = w.remote.log.len();
        let mut steps = 0;
        while !w.remote.log[mark..].iter().any(|r| r == "upload_abort") {
            steps += 1;
            assert!(steps < BOUND, "the session is given up");
            assert_eq!(step_or_wake(&mut w, &mut e), StepOutcome::Worked);
        }
        w.remote
            .client_write(&["n1 (conflict Desk, 2026-11-25 14.07.01).pdf"], b"c7");
        e.notify(Event::RemoteHint);
        let stalls = e.stall_replans();
        settle(&mut w, &mut e);
        assert_eq!(
            e.stall_replans(),
            stalls,
            "birth times {birth_times}: the file moved only at a stall's decision of the waiting nodes"
        );
        assert_empty(&listed(&e));
        assert_eq!(
            w.fs.read_file(&["n1.pdf", "n3.pdf"]).as_deref(),
            Some(&b"c0 from work"[..])
        );
        let mine: Vec<_> = conflict_copies(&w)
            .into_iter()
            .filter(|(_, v)| v == b"c5")
            .collect();
        assert_eq!(mine.len(), 1, "{:?}", conflict_copies(&w));
        assert_converged(&w, &e);
    }
}

/// Mutant RC-P1 (an approved item is taken as carried whatever its print
/// now): seed 20619 with an operations budget of 20. The device asks
/// about 51 replaces in `d11` (80 files), the person approves, and
/// Hearth moves `d11` into `d9` before the device acts on the answer.
/// The answer's pass is cut at 20 operations: its plan holds approved
/// items whose print changed since the question, changes no count holds,
/// so the rest of the plan is counted ahead and the device asks again,
/// naming the 51, before any is replaced. Taken as carried, the cut pass
/// counted only its own 20, under the line, and journaled them, pass
/// after pass: 31 files were replaced before the second question.
#[test]
fn rc_p1_a_cut_pass_counts_ahead_for_approved_items_whose_print_changed() {
    let names: Vec<String> = (0..80).map(|i| format!("m{i}.txt")).collect();
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = 20;
    let mut w = World::new(48_975, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut e = Engine::new(store, cfg).expect("valid settings");
    w.remote.client_mkdir(&["d9"]);
    for n in &names {
        w.remote.client_write(&["d11", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for n in &names[0..51] {
        w.remote
            .client_write(&["d11", n.as_str()], format!("{n} edited").as_bytes());
    }
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question: {r:?}");
    };
    assert_eq!(v.items[0].count, 51, "{v:?}");
    w.remote.client_move(&["d11"], &["d9", "d11"]);
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let replaced = names[0..51]
        .iter()
        .filter(|n| {
            [&["d11", n.as_str()][..], &["d9", "d11", n.as_str()][..]]
                .iter()
                .any(|p| w.fs.read_file(p).as_deref() == Some(format!("{n} edited").as_bytes()))
        })
        .count();
    let Settled::Paused(PauseReason::MassChange(again)) = r else {
        panic!("no second question: {r:?}; replaced {replaced}");
    };
    assert_eq!(replaced, 0, "replaced before the second question");
    assert_eq!(again.items[0].count, 51, "{again:?}");
    e.approve_mass_change(again.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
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

/// Mutant RR5 (an operation's end keeps its node's refusal note): an
/// edit of `Team/f.txt` is refused once for rights the device holds; the
/// mounts are read and the write goes through. The person saves the file
/// again before the device has decided it anew, and that write is
/// refused once too: a first refusal of a new change, so the mounts are
/// read again and the edit goes up. Kept past the write that went
/// through, the note (same kind, same place: an upload onto the entry)
/// took the second refusal for a repeat, and the mounts were never read
/// again (the scene of
/// `rights_refused::an_edit_refused_for_rights_that_are_back_goes_up_after_one_read_of_the_mounts`
/// settles between the two edits, and its clean decision drops the note
/// too).
#[test]
fn rr5_a_save_right_after_a_write_that_went_through_is_refused_as_a_first_refusal() {
    let (mut w, mut e) = share(51_100, b"c1");
    let first = vec![b'x'; 20];
    w.fs.write(&["Team", "f.txt"], &first);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "replace_content".into(),
        403,
        "no_permission".into(),
    ));
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    step_until(&mut w, &mut e, "the first edit is up", |w, e| {
        w.remote.read_path(&["Team", "f.txt"]).as_deref() == Some(&first[..])
            && e.observe().expect("observable").ops.is_empty()
    });
    assert!(w.remote.faults.is_empty(), "it was refused");
    assert_eq!(sent(&w, from, "mounts"), 1, "one read of the mounts");
    let second = vec![b'y'; 23];
    w.fs.write(&["Team", "f.txt"], &second);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "replace_content".into(),
        403,
        "no_permission".into(),
    ));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(w.remote.faults.is_empty(), "it was refused again");
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "f.txt"]).as_deref(),
        Some(&second[..]),
        "the second edit is on Hearth"
    );
    assert_eq!(sent(&w, from, "mounts"), 2, "read again for the new change");
    assert_converged(&w, &e);
}
