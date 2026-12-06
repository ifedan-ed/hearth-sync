//! Scenes for mutants that survived the whole core suite (the R1 guard's
//! approvals and counts, a mount's folder found back, a circle's notes):
//! each scene passes at the head and fails with its mutant.
//!
//! - MG3, MG4, MG13 (`approvals_ended_by`): an approval whose change
//!   went away before the answer (the folder's files edited on the web,
//!   the files put back from Hearth's trash) ends at its plan, and is not
//!   taken for a removal still going when the line of another count of
//!   the mount is read in the same pass.
//! - R10g4 (`count_without`): a count lowered by a departed mount names
//!   only what stays in it.
//! - R12begun (`counts_of_a_departed_mount`): a removal begun on the disk
//!   (an outside storage's trash step) when its mount leaves keeps its
//!   mark.
//! - SM6 (a mount's folder found back is read through): a file the person
//!   made in it while it was away goes up with news of the folder above
//!   alone.
//! - C2 (`RefusedChange::is`): a circle planned otherwise in between,
//!   never sent, ends the note of its carrier, and the first circle
//!   refused again has its own first try.

use super::e54_e61::run_to_question;
use super::*;
use crate::engine::{Event, StepOutcome};
use crate::ids::MountId;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::{OpKind, OpState, ProblemKind, Side};

// ----- MG3, MG4, MG13: an approval whose change went away ends -----
//
// An approval that the plan no longer holds ends at that plan
// (`approvals_ended_by`), before the count reads the marks. Kept, it is
// read as a removal still going (`mass_line`): the files it carries leave
// the line, and a count judged in the same pass is held against a line
// too small. (Putting the files back on the device makes new nodes, whose
// old ones end with their marks, so such a scene shows nothing.)

/// Home with `big` (60 files) and `d` (160 files), synced.
fn big_and_d(seed: u64) -> World {
    let mut w = World::new(seed, VolumeRules::LINUX);
    for i in 0..60 {
        w.remote.client_write(
            &["big", &format!("b{i:02}.txt")],
            format!("b{i}").as_bytes(),
        );
    }
    for i in 0..160 {
        w.remote
            .client_write(&["d", &format!("o{i:03}.txt")], format!("o{i}").as_bytes());
    }
    w
}

/// The person removes `big` on the device: one delete on Hearth, its 60
/// files counted, 60 of 220, and the device asks. Before the answer the
/// web edits all 60 on Hearth (an edit beats a removal: each comes back
/// by a download, once `big` is made again). The answer is taken; `big`
/// is made, its files wait for it meanwhile and keep their approvals (a
/// change held up still stands). Once it is made, and before the files
/// are planned again, the web removes 51 of `d`'s files. The pass plans
/// the 60 downloads, which end the folder's approvals, and the 51
/// removals from the device: 51 of 220 is not over a quarter, so they go
/// with no question. With the approvals kept (never ended, or a file of a
/// folder's delete taken as still carried while it comes back), the line
/// drops the 60 as going and the device asks "51 of 160".
///
/// (Heard while the files still wait, the 51 are asked about as "51 of
/// 160" at the head too: an approval held up by a wait is kept, by
/// design, and is read as going.)
#[test]
fn a_folders_approval_ended_by_its_files_downloads_leaves_the_line_whole() {
    let mut w = big_and_d(62_400);
    let store = new_store(&mut w);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    w.fs.remove(&["big"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let v = run_to_question(&mut w, &mut e).expect("60 of 220 files: R1 asks");
    assert!(v.items.iter().any(|i| i.count == 60), "{v:?}");
    for i in 0..60 {
        w.remote
            .client_write(&["big", &format!("b{i:02}.txt")], b"edited on the web");
    }
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    // Steps until `big` is made again (its operation has left the
    // journal), before the files waiting for it are planned again.
    let mkdir = |e: &Engine<MemStore>| {
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .any(|o| o.kind == OpKind::MkdirLocal)
    };
    let mut seen = false;
    for _ in 0..2_000 {
        if mkdir(&e) {
            seen = true;
        } else if seen {
            break;
        }
        assert_eq!(
            e.step(&mut w.env()).expect("ok"),
            StepOutcome::Worked,
            "{:?}",
            e.store().ops()
        );
    }
    assert!(
        seen && !mkdir(&e) && w.fs.exists(&["big"]),
        "big is made again"
    );
    assert!(
        !w.fs.exists(&["big", "b00.txt"]),
        "the files are not planned yet"
    );
    for i in 0..51 {
        w.remote.client_delete(&["d", &format!("o{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let again = run_to_question(&mut w, &mut e);
    assert!(
        again.is_none(),
        "51 of 220 asked about against a line without the 60 coming back: {:?}",
        again.map(|v| v.items)
    );
    assert_eq!(
        w.fs.read_file(&["big", "b00.txt"]).as_deref(),
        Some(&b"edited on the web"[..])
    );
    assert!(!w.fs.exists(&["d", "o000.txt"]));
    assert_converged(&w, &e);
}

/// The web removes the 60 files of `big`: 60 of 220 to remove from the
/// device, and the device asks. Before the answer the web puts the 60
/// back from its trash (the same entries) and removes 51 of `d`'s files.
/// The answer is taken; the 60 are planned clean, which ends their
/// approvals, and the 51 removals are 51 of 220: no question. With the
/// approvals kept (a clean plan ending nothing, or none ever ended), the
/// line drops the 60 as going and the device asks "51 of 160".
#[test]
fn approvals_ended_by_a_clean_plan_leave_the_line_whole() {
    let mut w = big_and_d(62_401);
    let store = new_store(&mut w);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let ids: Vec<_> = (0..60)
        .map(|i| {
            w.remote
                .id_at(&["big", &format!("b{i:02}.txt")])
                .expect("on Hearth")
        })
        .collect();
    for i in 0..60 {
        w.remote.client_delete(&["big", &format!("b{i:02}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("60 of 220 files: R1 asks");
    assert!(v.items.iter().any(|i| i.count == 60), "{v:?}");
    for id in &ids {
        w.remote.client_restore(id);
    }
    for i in 0..51 {
        w.remote.client_delete(&["d", &format!("o{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let again = run_to_question(&mut w, &mut e);
    assert!(
        again.is_none(),
        "51 of 220 asked about against a line without the 60 put back: {:?}",
        again.map(|v| v.items)
    );
    assert!(w.fs.exists(&["big", "b00.txt"]));
    assert!(!w.fs.exists(&["d", "o000.txt"]));
    assert_converged(&w, &e);
}

// ----- R10g4 and R12begun: what a departed mount takes out of a count -----

/// Home's `h` with eight files and `k` with twelve, the share `Team` with
/// `t000..t011`; absolute threshold 6; synced.
fn world(seed: u64) -> (World, Engine<MemStore>) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..8 {
        w.remote
            .client_write(&["h", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..12 {
        w.remote
            .client_write(&["k", &format!("k{i:03}.txt")], format!("k {i}").as_bytes());
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    (w, e)
}

/// Steps without waking timers until `f` holds; whether it did.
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

fn team_count(e: &Engine<MemStore>) -> Option<u64> {
    e.store()
        .mass_counts()
        .expect("ok")
        .into_iter()
        .find(|c| c.mount == MountId("team:1".into()) && c.side == Side::Remote)
        .map(|c| c.count)
}

/// Team's `t000..t002` removed on the device and carried out (Team's
/// count 3); then `t003..t005` removed, refused 503, waiting (count 6, the
/// threshold: no question). Team leaves: the three not carried out leave
/// the count, the three carried out stay (the seventh review's M3): the
/// count is 3. Team comes back, `t003..t005` come down again, and the
/// person removes `t006..t009`: the question names seven, not ten (the
/// three that left counted twice).
#[test]
fn a_count_a_departed_mount_lowered_names_only_what_stays() {
    let (mut w, mut e) = world(24_101);
    for i in 0..3 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    for _ in 0..5_000 {
        if (0..3).all(|i| {
            w.remote
                .read_path(&["Team", &format!("t{i:03}.txt")])
                .is_none()
        }) {
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    settle(&mut w, &mut e);
    for _ in 0..200 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "delete_file".into(),
            503,
            "unavailable".into(),
        ));
    }
    for i in 3..6 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let mut waiting = false;
    for _ in 0..5_000 {
        let d: Vec<_> = e
            .store()
            .ops()
            .expect("ok")
            .into_iter()
            .filter(|o| o.kind == OpKind::DeleteRemote)
            .collect();
        if d.len() == 3
            && d.iter()
                .all(|o| o.attempt > 0 && o.state == OpState::Planned)
        {
            waiting = true;
            break;
        }
        step_or_wake(&mut w, &mut e);
    }
    assert!(waiting, "three removals wait: {:?}", e.store().ops());
    assert_eq!(team_count(&e), Some(6), "{:?}", e.store().mass_counts());
    w.remote.mount_mut("team:1").listed = false;
    e.notify(Event::RemoteHint);
    step_until(&mut w, &mut e, |_, _| false);
    println!("R10g4 left: counts {:?}", e.store().mass_counts());
    assert_eq!(
        team_count(&e),
        Some(3),
        "the three not carried out left Team's count: {:?}",
        e.store().mass_counts()
    );
    w.remote.faults.clear();
    w.remote.mount_mut("team:1").listed = true;
    e.notify(Event::RemoteHint);
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "asked at the return"
    );
    for i in 6..10 {
        w.fs.remove(&["Team", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let v = run_to_question(&mut w, &mut e).expect("seven asked");
    println!("R10g4 question {:?}", v.items);
    assert!(
        v.items
            .iter()
            .any(|i| i.mount == MountId("team:1".into()) && i.count == 7),
        "three carried out and four new: {:?}",
        v.items
    );
}

/// The seventh review's M3 with the departure heard while a removal is
/// begun on the disk. `rc19_probes::rc19_b1_a_*` meant this on a share,
/// but a share's removal now leaves the disk with no copy (R55 as amended
/// on 2026-12-06): its only begun states are R24's window (`Swapping`,
/// `Swapped`), which holds every other work, the departure included,
/// until the removal is done, so that scene hears the departure only
/// after. An outside storage without a trash keeps a removal in the
/// computer's trash (`Trashing`, begun on the disk and outside the
/// window): here another device removes five of its files, the first
/// trash is refused once, and that removal waits, begun, for its retry.
/// The mount leaves before the retry: the begun removal stays in the
/// journal (`drop_held_of_mount`) and keeps its mark in the mount's
/// count, and so does it once carried out.
// One scene from the setup through the departure to its checks.
#[allow(clippy::too_many_lines)]
#[test]
fn a_removal_begun_on_the_disk_when_its_mount_leaves_keeps_its_mark() {
    let mut w = World::new(24_102, VolumeRules::LINUX);
    let store = new_store(&mut w);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.mass_change_count = 6;
    w.remote
        .add_mount("ext:1", "external", "ext:1", "Ext", "ada");
    w.remote.mount_mut("ext:1").trash = false;
    w.remote.mount_mut("ext:1").versions = false;
    for i in 0..8 {
        w.remote.client_write(
            &["Ext", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    let mut e = Engine::new(store, cfg).expect("valid settings");
    settle(&mut w, &mut e);
    w.fs.fail_call = Some((
        "move_to_system_trash",
        crate::fs::FsError::Io("busy".into()),
    ));
    for i in 0..5 {
        w.remote.client_delete(&["Ext", &format!("t{i:03}.txt")]);
    }
    e.notify(Event::RemoteHint);
    let ext = MountId("ext:1".into());
    let mut begun = None;
    for _ in 0..2_000 {
        let ops = e.store().ops().expect("ok");
        if w.fs.fail_call.is_none()
            && let Some(o) = ops
                .iter()
                .find(|o| o.kind == OpKind::DeleteLocal && o.state == OpState::Trashing)
        {
            begun = Some((o.id, o.node));
            break;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let (id, item) = begun.expect("a removal waits begun on the disk, in the trash step");
    assert!(
        e.store()
            .mass_counted_nodes(&ext, Side::Local)
            .expect("ok")
            .contains(&item)
    );
    w.remote.mount_mut("ext:1").listed = false;
    e.notify(Event::RemoteHint);
    // No timer is woken: the begun removal's retry waits while the
    // departure is heard.
    let left = |e: &Engine<MemStore>| {
        e.store()
            .mounts()
            .expect("ok")
            .iter()
            .all(|m| m.id != ext || m.has_left())
    };
    for _ in 0..2_000 {
        if left(&e) {
            break;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let marks = e.store().mass_counted_nodes(&ext, Side::Local).expect("ok");
    println!(
        "R12begun after the departure: mounts {:?} marks {marks:?} journal {:?} counts {:?}",
        e.store()
            .mounts()
            .expect("ok")
            .iter()
            .map(|m| (m.id.clone(), m.has_left()))
            .collect::<Vec<_>>(),
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .map(|o| (o.id, o.node, o.kind, o.state))
            .collect::<Vec<_>>(),
        e.store().mass_counts()
    );
    assert!(left(&e), "the mount left");
    assert!(
        e.store().op(id).expect("ok").is_some(),
        "the begun removal is still in the journal at the departure"
    );
    assert!(
        marks.contains(&item),
        "a removal begun on the disk lost its mark with the departure"
    );
    settle(&mut w, &mut e);
    assert!(
        e.store().op(id).expect("ok").is_none(),
        "the removal begun on the disk is carried out"
    );
    assert!(
        e.store()
            .mass_counted_nodes(&ext, Side::Local)
            .expect("ok")
            .contains(&item),
        "carried out, it stays counted"
    );
}

// ----- SM6: a mount's folder found back is read through -----

/// The share `Team` (every right) with three files, synced, on a volume
/// with or without birth times.
fn synced_share_on(seed: u64, birth: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = birth;
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").perms = 31;
    for i in 0..3 {
        w.remote.client_write(
            &["Team", &format!("f{i:02}.txt")],
            format!("c{i}").as_bytes(),
        );
    }
    settle(&mut w, &mut e);
    assert_eq!(w.fs.user_files().len(), 3);
    (w, e)
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// The share's folder is moved away and the engine reads it missing; the
/// person puts it back and, before any look, makes a file in it. News
/// comes of the folder above alone (inotify's own news of a folder made
/// in it). The folder found back is read through: the new file goes up
/// into the share. Unread, the file stayed on the device alone, nothing
/// listed.
#[test]
fn a_shares_folder_found_back_is_read_through_with_news_of_the_folder_above_alone() {
    for birth in [false, true] {
        let (mut w, mut e) = synced_share_on(62_410, birth);
        w.fs.rename(&["Team"], &["Team.tmp"]);
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(ProblemKind::MountRootMissing, "Team".to_string())]
        );
        w.fs.rename(&["Team.tmp"], &["Team"]);
        w.fs.write(&["Team", "new.txt"], b"made while away");
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "{birth}: {:?}", listed(&e));
        assert_eq!(
            w.remote.read_path(&["Team", "new.txt"]).as_deref(),
            Some(&b"made while away"[..]),
            "{birth}: the file made in the folder found back went up"
        );
        assert_converged(&w, &e);
    }
}

// ----- C2: a circle's note ends with a circle planned otherwise -----

fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn refuse_moves(w: &mut World, times: usize) {
    for _ in 0..times {
        w.remote.faults.push_back(Fault::RefuseRequest(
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

/// N5 with the eighth review's F5 (mutant C2), circle B never sent. A
/// device synced to the share `Team` (every right) with `x.txt`, `y.txt`,
/// `z.txt`, and home's `d` with 80 files. The three are turned round
/// (circle A) and Hearth refuses once: the mounts are read. Before A is
/// sent again the person turns them the other way round (circle B) and
/// edits 60 of `d`'s files: the pass that plans B asks about the 60
/// overwrites, and nothing of it is journaled. B's plan ends A's note of
/// the member it is planned on (B gives that member another place, though
/// it gives another member the place A gave it). The person turns the
/// files back as in A and answers; Hearth refuses A once more. That is a
/// first refusal of A planned anew: the mounts are read again, A is sent
/// once more and the person's names stand. With the note kept, A's every
/// member reads as noted, the refusal as A's second, and the person's
/// names are undone (R18) with no read of the mounts.
#[test]
fn a_circle_planned_otherwise_and_never_sent_ends_its_carriers_note() {
    let (mut w, mut e) = setup(62_420, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "x.txt"], b"X");
    w.remote.client_write(&["Team", "y.txt"], b"Y");
    w.remote.client_write(&["Team", "z.txt"], b"Z");
    settle(&mut w, &mut e);
    for i in 0..80 {
        w.remote
            .client_write(&["d", &format!("o{i:02}.txt")], format!("o{i}").as_bytes());
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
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
    assert_eq!(sent(&w, from, "mounts"), 1);
    // B, the other way round, with 60 overwrites in the same pass.
    turn(&mut w, ["x.txt", "y.txt", "z.txt"]);
    turn(&mut w, ["x.txt", "y.txt", "z.txt"]);
    for i in 0..60 {
        w.fs.write(&["d", &format!("o{i:02}.txt")], b"edited");
    }
    told(&mut e);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    let v = run_to_question(&mut w, &mut e).expect("60 overwrites of 80: R1 asks");
    assert_eq!(sent(&w, from, "move"), 1, "nothing sent since A's refusal");
    assert!(
        e.store()
            .ops()
            .expect("ok")
            .iter()
            .all(|o| o.kind != OpKind::SwapRemote),
        "B was not journaled"
    );
    // Back as in A, then the answer.
    turn(&mut w, ["x.txt", "z.txt", "y.txt"]);
    turn(&mut w, ["x.txt", "z.txt", "y.txt"]);
    refuse_moves(&mut w, 1);
    told(&mut e);
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    println!("C2 requests: {:?}", &w.remote.log[from..]);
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
        "the person's names stand"
    );
    assert_converged(&w, &e);
}
