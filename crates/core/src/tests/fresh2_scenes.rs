//! Scenes of the simulator's fresh range (seeds 23466 to 24236) that
//! failed on the engine: each is the shrunk run cut down to what makes the
//! engine fail, named after its seed and what it shows.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

/// What the engine lists, as (kind, path).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// Lets the slow timer's period pass (and not the full rescan's), and runs
/// to idle again.
fn after_one_slow_period(w: &mut World, e: &mut Engine<MemStore>) {
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(w, e);
}

/// Seed 23803 (I10): another device edits d1/f3.txt and swaps the names
/// of d1/f2.txt and d1/f3.txt; this device's disk denies d1/f3.txt, so
/// the download of the edit is refused and listed `denied`, and f2.txt,
/// whose new name f3.txt is held by the listed file, is listed
/// `name_clash` against it. Once the denial ends, a slow period later the
/// two swap their names here too and nothing stays listed.
#[test]
fn seed_23803_a_denial_ended_under_a_swap_of_names_ends_its_listing() {
    let (mut w, mut e) = synced(
        23803,
        VolumeRules::WINDOWS,
        &[(&["d1", "f2.txt"], b"c1"), (&["d1", "f3.txt"], b"c2")],
    );
    w.remote.client_write(&["d1", "f3.txt"], b"c7");
    e.notify(Event::RemoteHint);
    w.fs.denied.push(LocalPath::from_strs(&["d1", "f3.txt"]));
    settle(&mut w, &mut e);
    w.remote.client_move(&["d1", "f2.txt"], &["d1", "swap-c12"]);
    w.remote.client_move(&["d1", "f3.txt"], &["d1", "f2.txt"]);
    w.remote.client_move(&["d1", "swap-c12"], &["d1", "f3.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    eprintln!("while denied: {:?}", listed(&e));
    assert!(
        listed(&e).contains(&(ProblemKind::Denied, "d1/f3.txt".to_owned())),
        "the refused write is listed: {:?}",
        listed(&e)
    );
    // The denial ends with nothing the disk reports (as the simulator's
    // settle lifts it).
    w.fs.denied.clear();
    after_one_slow_period(&mut w, &mut e);
    eprintln!("a period later: {:?}\n{:#?}", listed(&e), e.observe());
    assert_empty(&listed(&e));
    assert_nothing_lost(&w, &[b"c1", b"c7"]);
    assert_converged(&w, &e);
}

/// Seed 23577 (I10): on APFS, which folds a final sigma as any sigma,
/// the device's file "Σοφίας" and Hearth's "σοφίασ" are one name here and
/// two on Hearth: Hearth's is listed `name_clash` with the device's. Then
/// another device moves the device's entry into a folder, freeing the
/// name, and deletes a folder of 101 files, so the pass that ends the
/// clash stops for the mass-change question. Once it is answered, Hearth's
/// file comes down at its name and nothing stays listed.
#[test]
fn seed_23577_a_clash_ended_in_a_pass_the_mass_change_question_stopped_is_unlisted() {
    let names: Vec<String> = (0..101).map(|i| format!("m{i}.txt")).collect();
    let mut files: Vec<(Vec<&str>, &[u8])> = names
        .iter()
        .map(|n| (vec!["d12", n.as_str()], b"m".as_slice()))
        .collect();
    files.push((vec!["d9", "a.txt"], b"c0"));
    let files: Vec<(&[&str], &[u8])> = files.iter().map(|(p, c)| (p.as_slice(), *c)).collect();
    let (mut w, mut e) = synced(23577, VolumeRules::MACOS, &files);
    w.fs.write(&["Σοφίας"], b"c69");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    w.remote.client_write(&["σοφίασ"], b"c70");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e),
        vec![(ProblemKind::NameClash, "σοφίασ".to_owned())],
        "one name here, two on Hearth"
    );
    w.remote.client_move(&["Σοφίας"], &["d9", "σοφίασ"]);
    w.remote.client_delete(&["d12"]);
    e.notify(Event::RemoteHint);
    let mut asked = 0;
    loop {
        match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
            Settled::Idle { .. } => break,
            Settled::Paused(crate::engine::PauseReason::MassChange(v)) => {
                asked += 1;
                assert!(asked < 5, "asked again and again");
                e.approve_mass_change(v.token);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(asked, 1, "the deletion of d12 is asked about");
    assert_empty(&listed(&e));
    assert!(w.fs.exists(&["σοφίασ"]), "{:?}", w.fs.user_files());
    assert_nothing_lost(&w, &[b"c69", b"c70"]);
    assert_converged(&w, &e);
}

/// Seed 23466 (I8): after a lost database, the person's folder at a
/// read-only share's place holds a file of theirs, so it is listed
/// `mount_place_taken` and stays out of sync. A new file of the person's
/// at the top is to go up; the person moves it into that folder before
/// the upload's first step, or while its session is under way (the
/// simulator's race, the file read from its new place). Nothing may be
/// made on Hearth where the device no longer has the file: the creation
/// is planned again from where the file is, and waits there with the
/// folder (the session, if any, aborted first, R26).
fn new_file_moved_into_a_held_folder(seed: u64, in_session: bool) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    let m = w
        .remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.mounts[m].perms = 1;
    w.remote.mounts[m].trash = false;
    w.remote.mounts[m].versions = false;
    w.remote.client_write(&["n1.pdf"], b"c2");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let body: &[u8] = if in_session {
        b"c2, sent in a session"
    } else {
        b"c2"
    };
    w.fs.write(&["n3"], body);
    drop(e);
    let mut cfg = World::config(VolumeRules::LINUX);
    if in_session {
        // Above this, an upload goes in a session (contract 10).
        cfg.small_file_max = 8;
    }
    let mut e = Engine::new(new_store(&mut w), cfg).expect("ok");
    w.fs.write(&["Team", "n4.pdf"], b"c6");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    let state = if in_session {
        "Transferring"
    } else {
        "Planned"
    };
    let mut steps = 0;
    while !e
        .observe()
        .expect("ok")
        .ops
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::UploadNew && o.state.contains(state))
    {
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "the upload reaches {state}");
    }
    w.fs.rename(&["n3"], &["Team", "n3"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert!(
        listed(&e).contains(&(ProblemKind::MountPlaceTaken, "Team".to_owned())),
        "{:?}",
        listed(&e)
    );
    assert!(
        w.remote.read_path(&["n3"]).is_none(),
        "n3 is not on Hearth where the device no longer has it: {:?}",
        w.remote.files()
    );
    assert!(
        w.remote.read_path(&["Team", "n3"]).is_none(),
        "nothing into the share"
    );
    assert!(w.remote.open_uploads().is_empty(), "no session left open");
    assert_eq!(w.fs.read_file(&["Team", "n3"]).as_deref(), Some(body));
}

#[test]
fn seed_23466_a_new_file_moved_into_a_held_folder_before_its_upload_is_not_sent() {
    new_file_moved_into_a_held_folder(23466, false);
}

#[test]
fn seed_23466_a_new_file_moved_into_a_held_folder_during_its_upload_is_not_made() {
    new_file_moved_into_a_held_folder(23467, true);
}

/// Seed 23686 (I10, I8): a server put back from an image the guard never
/// finds (6.8) gives a folder's id out again: the device synced the file
/// n2 and the folder p6; the restored server has no p6, deletes n2 (the
/// marker below the device's cursor, never delivered) and makes a folder
/// n2 under p6's old id. The device reads p6 renamed to n2, while it
/// still holds Hearth's file at n2: two entries at one name in one
/// folder, which no honest server has. Taken as true, p6 waited for the
/// file to leave the name for good, listed `Stuck` as the engine's own
/// fault. Read back by id, the file's entry answers 404, which the feed
/// does not explain: the mount is resynced (6.6 rules 8 and 9), and
/// nothing stays listed.
#[test]
fn seed_23686_two_entries_at_one_name_are_read_back_and_the_mount_resynced() {
    let (mut w, mut e) = synced(23686, VolumeRules::LINUX, &[(&["n2"], b"c2")]);
    w.remote.client_mkdir(&["p6"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.dishonest_vanish(&["n2"]);
    w.remote.client_move(&["p6"], &["n2"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    after_one_slow_period(&mut w, &mut e);
    eprintln!(
        "23686: {:?}\n{:?}\n{:?}",
        listed(&e),
        w.fs.user_files(),
        w.remote.files()
    );
    assert!(
        !listed(&e).iter().any(|(k, _)| *k == ProblemKind::Stuck),
        "{:?}",
        listed(&e)
    );
    assert_nothing_lost(&w, &[b"c2"]);
    assert_converged(&w, &e);
}

/// Seed 24037 (I10): the person removed a team's folder and made a
/// folder of their own at its name; the mount is listed
/// `mount_root_missing` and the folder `mount_place_taken` (the ruling of
/// 2026-12-02, points 1 and 2). A restore of Hearth (a new epoch) resyncs
/// the mount without its history; that ends nothing of the hold, which
/// is the device's knowledge of its own disk (point 1 names what ends
/// it: the person's choice, a lost database, a replaced root). The
/// running engine kept it; after a restart the listing was gone.
#[test]
fn seed_24037_a_removed_mounts_folder_stays_listed_across_a_restore_and_a_restart() {
    let (mut w, mut e) = setup(24037, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "team", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f3.txt"], b"c3");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "f3.txt"]));
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "f13.txt"], b"c14");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[])));
    settle(&mut w, &mut e);
    let both = vec![
        (ProblemKind::MountRootMissing, "Team".to_owned()),
        (ProblemKind::MountPlaceTaken, "Team".to_owned()),
    ];
    let sorted = |mut v: Vec<(ProblemKind, String)>| {
        v.sort();
        v
    };
    assert_eq!(
        sorted(listed(&e)),
        sorted(both.clone()),
        "the ruling's two listings"
    );
    w.remote.new_epoch("e2");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        sorted(listed(&e)),
        sorted(both.clone()),
        "after the restore"
    );
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(sorted(listed(&e)), sorted(both), "after a restart");
    assert_eq!(
        w.remote.read_path(&["Team", "f3.txt"]).as_deref(),
        Some(&b"c3"[..])
    );
    assert!(
        w.remote.read_path(&["Team", "f13.txt"]).is_none(),
        "nothing sent into the team"
    );
}
