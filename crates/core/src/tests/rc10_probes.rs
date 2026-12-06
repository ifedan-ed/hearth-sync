//! Scenes of the fourth review (docs/reviews/2026-12-05-core-fixes-4.md
//! on the review's branch), kept as regressions. Each asserts the end the
//! contract, the invariants and the rulings give, and prints what it
//! found (run with `--nocapture` to see it). At 6947237 these failed:
//! `rc10_a1` (must fix 1), `rc10_a2_..._twice_the_line` (must fix 2),
//! `rc10_a3_..._where_that_name_is_taken` (must fix 3),
//! `rc10_a2_..._same_count` (N1) and `rc10_a5` (N2, the lead's ruling on
//! R18 and R46). All pass since their fixes; `rc10_a2c` also kills a
//! mutant the rest of the suite does not (the review's M24).

use super::*;
use crate::engine::{Event, PauseReason};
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

fn show(tag: &str, w: &World, e: &Engine<MemStore>) {
    let s = |m: BTreeMap<String, Vec<u8>>| -> Vec<String> {
        m.into_iter()
            .map(|(k, v)| format!("{k}={}", String::from_utf8_lossy(&v)))
            .collect()
    };
    let obs = e.observe().expect("observable");
    println!(
        "RC10 {tag}\n  disk:   {:?}\n  hearth: {:?}\n  listed: {:?}\n  I8:     {:?}",
        s(w.fs.user_files()),
        s(w.remote.files()),
        obs.problems
            .iter()
            .map(|p| format!("{:?} {} ({})", p.kind, p.path, p.reason))
            .collect::<Vec<_>>(),
        guarantees::i8_converged(&obs),
    );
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

/// A device that synced the share `Team` (every right) with `f.txt`.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

// ----- A1: what a 403 against held rights leaves behind (R22) -----

/// A new file in a share is refused 403 `no_permission` twice in a row
/// though the share gives every right (a server that contradicts
/// itself): listed `read_only`, as the author's rule says. Then Hearth
/// is restored (a new epoch): R22, nothing held of the mount from Hearth
/// is used again. The file is sent again and refused once more for
/// rights, which Hearth then gives back. A refusal after the restore is
/// a first one: the mounts are read again and the file goes up. With
/// `before` false the scene has no refusals before the restore, the
/// control.
#[test]
fn rc10_a1_a_refusal_for_rights_is_forgotten_at_a_restore() {
    for before in [false, true] {
        let tag = format!("refused twice before the restore: {before}");
        let (mut w, mut e) = share(52_000);
        w.fs.write(&["Team", "new.txt"], b"new here");
        if before {
            refuse(&mut w, "create_file");
            refuse(&mut w, "create_file");
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
            settle(&mut w, &mut e);
            assert!(w.remote.faults.is_empty(), "{tag}: both refusals used");
            show(&format!("A1 {tag}: before the restore"), &w, &e);
            assert!(
                listed(&e).iter().any(|(_, p)| p == "Team/new.txt"),
                "{tag}: listed after two refusals"
            );
        }
        w.remote.new_epoch("restored");
        refuse(&mut w, "create_file");
        let from = w.remote.log.len();
        e.notify(Event::RemoteHint);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        show(&format!("A1 {tag}: after the restore"), &w, &e);
        println!(
            "RC10 A1 {tag}: create_file {} mounts {} since the restore",
            sent(&w, from, "create_file"),
            sent(&w, from, "mounts")
        );
        assert!(w.remote.faults.is_empty(), "{tag}: the refusal was used");
        assert_eq!(
            w.remote.read_path(&["Team", "new.txt"]).as_deref(),
            Some(&b"new here"[..]),
            "{tag}: the file is not on Hearth after one refusal since the restore"
        );
        assert_empty(&listed(&e));
    }
}

// ----- A2: an approval taken for a plan that was not shown (R1) -----

fn mass_world(seed: u64, names: &[String]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    for n in names {
        w.remote.client_write(&["d", n.as_str()], n.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

fn edit(w: &mut World, names: &[String], range: std::ops::Range<usize>, how: &str) {
    for n in &names[range] {
        w.remote
            .client_write(&["d", n.as_str()], format!("{n} {how}").as_bytes());
    }
}

fn put_back(w: &mut World, names: &[String], range: std::ops::Range<usize>) {
    for n in &names[range] {
        w.remote.client_write(&["d", n.as_str()], n.as_bytes());
    }
}

fn replaced_on_disk(w: &World, names: &[String]) -> usize {
    names
        .iter()
        .filter(|n| w.fs.read_file(&["d", n.as_str()]).as_deref() != Some(n.as_bytes()))
        .count()
}

/// 200 files. The web edits 51 (m0..m50): the device asks, naming 51 of
/// 200. Before the pass after the answer, the web puts those 51 back and
/// edits 50 others (m100..m149): under the line, they go without a
/// question, as they would have. Then the web edits 50 more
/// (m150..m199). Since the confirmation the device has replaced 100
/// files, none of which was shown; R1: "between two confirmations, an
/// engine that is not paused never removes or replaces more than that in
/// one mount on one side". It must ask.
#[test]
fn rc10_a2_an_answer_taken_for_a_smaller_other_plan_lets_twice_the_line_through() {
    let names: Vec<String> = (0..200).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = mass_world(52_100, &names);
    edit(&mut w, &names, 0..51, "edited");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question at 51 of 200: {r:?}");
    };
    println!("RC10 A2 asked: {:?}", v.items);
    put_back(&mut w, &names, 0..51);
    edit(&mut w, &names, 100..150, "other edit");
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!(
        "RC10 A2 after the answer: {r:?}; replaced on the disk: {}",
        replaced_on_disk(&w, &names)
    );
    edit(&mut w, &names, 150..200, "third edit");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let replaced = replaced_on_disk(&w, &names);
    println!("RC10 A2 after 50 more: {r:?}; replaced on the disk: {replaced}");
    assert!(
        matches!(r, Settled::Paused(PauseReason::MassChange(_))),
        "R1: {replaced} files replaced since the confirmation, none of them shown, and no question"
    );
}

/// The same with a plan of the very count shown: the web puts the 51
/// back and edits 51 others (m100..m150). The answer was for m0..m50;
/// the 51 replaced were never shown. R1 and 3.11 ("pauses and asks,
/// showing what and where from"): it must ask.
#[test]
fn rc10_a2_an_answer_taken_for_another_plan_of_the_same_count() {
    let names: Vec<String> = (0..200).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = mass_world(52_110, &names);
    edit(&mut w, &names, 0..51, "edited");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question at 51 of 200: {r:?}");
    };
    put_back(&mut w, &names, 0..51);
    edit(&mut w, &names, 100..151, "other edit");
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let replaced = replaced_on_disk(&w, &names);
    println!("RC10 A2 same count: {r:?}; replaced on the disk: {replaced}");
    assert!(
        matches!(r, Settled::Paused(PauseReason::MassChange(_))),
        "R1: {replaced} files replaced that the question never named"
    );
}

// ----- A3: a file brought back under the base's name (seed 21045's fix) -----

/// Seed 21045's world, with `Team` holding a file of its own named
/// `f4.txt`, the name the deleted file had. The person deletes
/// `Team (2)/f4.txt`; the web moves it into `Team` as `time 10:30`. It
/// must come back (no right to delete there), and its old name is taken
/// in that folder by another file: nothing may be overwritten or lost,
/// the run must settle, and it must stay quiet.
#[test]
fn rc10_a3_a_file_brought_back_under_its_old_name_where_that_name_is_taken() {
    for taken_by_folder in [true, false] {
        let tag = format!("taken by a folder: {taken_by_folder}");
        let (mut w, mut e) = setup(52_200, VolumeRules::WINDOWS);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote.mount_mut("team:1").perms = 5;
        w.remote.mount_mut("team:1").trash = false;
        w.remote
            .add_mount("team:2", "share", "team:2", "Team (2)", "bob");
        if taken_by_folder {
            w.remote
                .client_write(&["Team", "f4.txt", "in.txt"], b"inside");
        } else {
            w.remote.client_write(&["Team", "f4.txt"], b"other");
        }
        w.remote.client_write(&["Team (2)", "f4.txt"], b"c2");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.fs.remove(&["Team (2)", "f4.txt"]);
        w.remote
            .client_move(&["Team (2)", "f4.txt"], &["Team", "time 10:30"]);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        show(&format!("A3 {tag}"), &w, &e);
        if taken_by_folder {
            assert_nothing_lost(&w, &[b"c2", b"inside"]);
        } else {
            assert_nothing_lost(&w, &[b"c2", b"other"]);
        }
        // No listing says "a fault" (`Stuck`: the engine found no way
        // forward), and every one names what the disk holds.
        assert!(
            listed(&e).iter().all(|(k, _)| *k != ProblemKind::Stuck),
            "{tag}: {:?}",
            listed(&e)
        );
        if taken_by_folder {
            assert_eq!(
                w.fs.read_file(&["Team", "f4.txt", "in.txt"]).as_deref(),
                Some(&b"inside"[..]),
                "{tag}"
            );
        } else {
            assert_eq!(
                w.fs.read_file(&["Team", "f4.txt"]).as_deref(),
                Some(&b"other"[..]),
                "{tag}: the file of that name is untouched"
            );
        }
        let from = w.remote.log.len();
        let before = listed(&e);
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let mut asked = w.remote.busy_requests_since(from);
        asked.retain(|r| r != "changes");
        assert_empty(&asked);
        assert_eq!(listed(&e), before, "{tag}: the listings stay");
        // Every listed path is on the disk or names Hearth's.
        for (_, p) in listed(&e) {
            let parts: Vec<&str> = p.split('/').collect();
            assert!(
                w.fs.exists(&parts) || w.remote.id_at(&parts).is_some(),
                "{tag}: listed {p}, which neither side has"
            );
        }
        assert_eq!(
            listed(&e),
            [(ProblemKind::NameClash, "Team/time 10:30".to_owned())],
            "{tag}"
        );
    }
}

/// A file renamed on Hearth to a name this volume cannot hold while the
/// person deletes it here, in a mount that gives every right. Whatever
/// the end, it must be one where the listing is true: if the file is
/// still on Hearth it is on the disk (under its old name, listed
/// `other_name`), and if it is not, nothing is listed. Also with the
/// rename into another folder, and in a share without the right to
/// delete (where it comes back).
#[test]
fn rc10_a3_a_local_delete_meets_hearths_rename_to_a_name_the_volume_cannot_hold() {
    for (case, to, perms) in [
        ("same folder, home", &["d", "time 10:30"][..], None),
        ("other folder, home", &["e", "time 10:30"][..], None),
        (
            "same folder, share without delete",
            &["d", "time 10:30"][..],
            Some(7u32),
        ),
    ] {
        let (mut w, mut e) = setup(52_210, VolumeRules::WINDOWS);
        let base: Vec<&str> = match perms {
            None => vec![],
            Some(_) => vec!["S"],
        };
        let at = |p: &[&str]| -> Vec<String> {
            base.iter()
                .chain(p.iter())
                .map(|s| (*s).to_string())
                .collect()
        };
        if let Some(p) = perms {
            w.remote.add_mount("s:1", "share", "s:1", "S", "ada");
            w.remote.mount_mut("s:1").perms = p;
        }
        let f = at(&["d", "f.txt"]);
        let f: Vec<&str> = f.iter().map(String::as_str).collect();
        let keep = at(&["d", "keep.txt"]);
        let keep: Vec<&str> = keep.iter().map(String::as_str).collect();
        let e_keep = at(&["e", "keep.txt"]);
        let e_keep: Vec<&str> = e_keep.iter().map(String::as_str).collect();
        let to = at(to);
        let to: Vec<&str> = to.iter().map(String::as_str).collect();
        w.remote.client_write(&f, b"c1");
        w.remote.client_write(&keep, b"k");
        w.remote.client_write(&e_keep, b"k");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.fs.remove(&f);
        w.remote.client_move(&f, &to);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        show(&format!("A3b {case}"), &w, &e);
        assert_nothing_lost(&w, &[b"c1"]);
        let on_hearth = w.remote.read_path(&to).is_some();
        let l = listed(&e);
        if on_hearth {
            assert!(w.fs.exists(&f), "{case}: on Hearth, not on the disk: {l:?}");
        } else {
            assert_empty(&l);
        }
        for (_, p) in l {
            let parts: Vec<&str> = p.split('/').collect();
            assert!(
                w.fs.exists(&parts),
                "{case}: listed {p}, which the disk does not have"
            );
        }
    }
}

/// Round two of the come-back family (seed 21045's fix): the file Hearth
/// moved, under a name the volume cannot hold, into a folder the device
/// does not have yet; into a folder holding a file whose name differs
/// from the old one only in case (one name on this volume); and the
/// person deleting it a second time once it is back. Each: nothing lost
/// or overwritten, no listing of a fault, and quiet.
#[test]
fn rc10_a3c_a_file_brought_back_under_its_old_name_round_two() {
    for case in ["new folder", "case twin", "deleted again"] {
        let (mut w, mut e) = setup(52_220, VolumeRules::WINDOWS);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        w.remote.mount_mut("team:1").perms = 5;
        w.remote.mount_mut("team:1").trash = false;
        w.remote
            .add_mount("team:2", "share", "team:2", "Team (2)", "bob");
        w.remote.client_write(&["Team", "keep.txt"], b"keep");
        if case == "case twin" {
            w.remote.client_write(&["Team", "F4.TXT"], b"twin");
        }
        w.remote.client_write(&["Team (2)", "f4.txt"], b"c2");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        w.fs.remove(&["Team (2)", "f4.txt"]);
        if case == "new folder" {
            w.remote.client_mkdir(&["Team", "sub"]);
            w.remote
                .client_move(&["Team (2)", "f4.txt"], &["Team", "sub", "time 10:30"]);
        } else {
            w.remote
                .client_move(&["Team (2)", "f4.txt"], &["Team", "time 10:30"]);
        }
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        if case == "deleted again" {
            show(&format!("A3c {case}: back"), &w, &e);
            w.fs.remove(&["Team", "f4.txt"]);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
            settle(&mut w, &mut e);
        }
        show(&format!("A3c {case}"), &w, &e);
        assert_nothing_lost(&w, &[b"c2", b"keep"]);
        if case == "case twin" {
            assert_nothing_lost(&w, &[b"twin"]);
            assert_eq!(
                w.fs.read_file(&["Team", "F4.TXT"]).as_deref(),
                Some(&b"twin"[..]),
                "{case}: the twin is untouched"
            );
        }
        assert!(
            listed(&e).iter().all(|(k, _)| *k != ProblemKind::Stuck),
            "{case}: {:?}",
            listed(&e)
        );
        let before = listed(&e);
        let from = w.remote.log.len();
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let mut asked = w.remote.busy_requests_since(from);
        asked.retain(|r| r != "changes");
        assert!(asked.is_empty(), "{case}: asked {asked:?}");
        assert_eq!(listed(&e), before, "{case}: the listings stay");
    }
}

// ----- A4: news under an old path, on a volume blind to case -----

/// `D/sub/f.txt` synced on a volume with Windows' names; Hearth renames
/// `D/sub` to `D/sub2` and the engine follows; the person had added a
/// file in the folder just before, and the watcher tells the old path
/// late, spelled in another case (`d/SUB`). It is read at the new place.
/// Also with the engine's rename a case-only one (`D/sub` to `D/Sub`).
#[test]
fn rc10_a4_news_under_an_old_path_spelled_in_another_case() {
    for (to, told) in [("sub2", ["d", "SUB"]), ("Sub", ["d", "SUB"])] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..16u64 {
            let (mut w, mut e) = setup(52_400 + steps, VolumeRules::WINDOWS);
            w.remote.client_write(&["D", "sub", "f.txt"], b"synced");
            w.remote.client_write(&["D", "keep.txt"], b"keep");
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            w.remote.client_move(&["D", "sub"], &["D", to]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            let renamed = w.fs.user_files().contains_key(&format!("D/{to}/f.txt"));
            if renamed {
                continue;
            }
            tried += 1;
            w.fs.write(&["D", "sub", "new.txt"], b"new");
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&told)));
            settle(&mut w, &mut e);
            let want_key = format!("D/{to}/new.txt");
            let ok = w.remote.files().get(&want_key).map(Vec::as_slice) == Some(&b"new"[..])
                && w.fs.user_files() == w.remote.files()
                && listed(&e).is_empty();
            if !ok {
                show(&format!("A4 to {to} steps {steps}"), &w, &e);
                bad.push(steps);
            }
        }
        println!("RC10 A4 to {to}: tried {tried}, bad {bad:?}");
        assert!(tried > 0, "to {to}: the window was met");
        assert_empty(&bad);
    }
}

// ----- A5: a rename on Hearth refused for rights the device holds -----

/// The person renames a file in a share that gives every right; Hearth
/// refuses the move once 403 `no_permission` (rights taken and given
/// back before the device read the mounts, as in races/rights-edit-N-back).
/// The rename must reach Hearth, nothing listed, nothing lost.
#[test]
fn rc10_a5_a_rename_refused_once_for_rights_the_device_holds() {
    let (mut w, mut e) = share(52_500);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    for _ in 0..3 {
        w.clock.advance(3_600_000_000_000);
        e.notify(Event::FolderChanged(LocalPath::root()));
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
    }
    show("A5", &w, &e);
    println!(
        "RC10 A5: move {} mounts {} sent: {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        &w.remote.log[from..]
    );
    assert!(w.remote.faults.is_empty(), "the refusal was used");
    assert_nothing_lost(&w, &[b"c1"]);
    assert_empty(&listed(&e));
    assert_eq!(
        w.remote.read_path(&["Team", "g.txt"]).as_deref(),
        Some(&b"c1"[..]),
        "the rename is on Hearth"
    );
}

// ----- Round two of A1 and A2 -----

/// A1's family, the case the rule is built for across a restore: a
/// refusal for rights that goes through on the read of the mounts ends
/// the record (the write is done), so after a restore a new refusal of
/// the same item is a first one again.
#[test]
fn rc10_a1b_a_refusal_that_went_through_is_not_held_across_a_restore() {
    let (mut w, mut e) = share(52_010);
    w.fs.write(&["Team", "new.txt"], b"new here");
    refuse(&mut w, "create_file");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "new.txt"]).as_deref(),
        Some(&b"new here"[..])
    );
    w.remote.new_epoch("restored");
    w.fs.write(&["Team", "new.txt"], b"edited after the restore");
    refuse(&mut w, "replace_content");
    refuse(&mut w, "create_file");
    e.notify(Event::RemoteHint);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    show("A1b", &w, &e);
    assert_nothing_lost(&w, &[b"new here", b"edited after the restore"]);
    assert_empty(&listed(&e));
    assert_eq!(w.fs.user_files(), w.remote.files());
}

/// A2's family, the half the author built: the plan shrinks between the
/// question and the pass after the answer but stays over the line (60
/// shown, 55 left). The answer covers it: no second question, and the
/// count starts again (nine more files ask nothing).
#[test]
fn rc10_a2c_an_answer_covers_a_plan_that_shrank_but_stays_over_the_line() {
    let names: Vec<String> = (0..200).map(|i| format!("m{i}.txt")).collect();
    let (mut w, mut e) = mass_world(52_120, &names);
    edit(&mut w, &names, 0..60, "edited");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("R1: no question at 60 of 200: {r:?}");
    };
    put_back(&mut w, &names, 55..60);
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    println!("RC10 A2c: {r:?}; replaced {}", replaced_on_disk(&w, &names));
    assert!(
        matches!(r, Settled::Idle { .. }),
        "asked again for less: {r:?}"
    );
    assert_eq!(replaced_on_disk(&w, &names), 55);
    edit(&mut w, &names, 100..109, "more");
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert!(matches!(r, Settled::Idle { .. }), "asked for nine: {r:?}");
}
