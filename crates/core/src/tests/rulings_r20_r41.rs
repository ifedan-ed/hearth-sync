//! The rulings of 2026-11-25 (docs/sync.md 3.17, R20 to R41) and the
//! contract changes (f) and (g) that fall on the engine, each with a test
//! named after the ruling, and the simulator's engine findings (E1, E5 to
//! E9 of docs/sim-findings.md), each with a regression named after it.
//! Where the engine already did what a ruling says, the test shows it;
//! where it did not, the test is the regression for the fix.

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome, WaitOutcome};
use crate::env::Clock;
use crate::observe::Observation;
use crate::remote::Details;
use crate::testkit::Fault;
use crate::tree::{OpKind, ProblemKind};

fn obs(e: &Engine<MemStore>) -> Observation {
    e.observe().expect("observable")
}

fn kinds(e: &Engine<MemStore>) -> Vec<ProblemKind> {
    obs(e).problems.iter().map(|p| p.kind).collect()
}

/// Tells the engine to look at both sides, then runs to idle.
fn run(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// A world with a share `Team` beside home, on a storage of its own.
fn with_share(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, e) = setup(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    (w, e)
}

/// How often a request of this name was sent since a place in the log.
fn count(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

/// The names of Hearth's files, and of the disk's.
fn remote_names(w: &World) -> Vec<String> {
    w.remote.files().keys().cloned().collect()
}

fn local_names(w: &World) -> Vec<String> {
    w.fs.user_files().keys().cloned().collect()
}

/// The content of a file is kept in the engine's own folder outside its
/// temporary places (since R52 only `recovered/` keeps anything).
fn kept_by_the_engine(w: &World, bytes: &[u8]) -> bool {
    w.fs.files().iter().any(|f| {
        f.hash == Hash::of(bytes)
            && f.path
                .0
                .first()
                .is_some_and(|n| n.0 == crate::names::ENGINE_DIR.as_bytes())
            && f.path.0.get(1).is_some_and(|n| n.0 != b"tmp")
    })
}

// ----- R21: ignored names, the engine's names, folder deletes -----

/// R21 (a): a synced file renamed on the device to an ignored name is, for
/// sync, deleted there. The delete goes to Hearth (its trash); the file
/// under its ignored name is not touched, and nothing is listed.
#[test]
fn r21_a_local_rename_to_an_ignored_name_is_a_delete_for_hearth() {
    let (mut w, mut e) = synced(210, VolumeRules::LINUX, &[(&["report.txt"], b"report")]);
    w.fs.rename(&["report.txt"], &["report.tmp"]);
    run(&mut w, &mut e);
    assert!(remote_names(&w).is_empty(), "{:?}", remote_names(&w));
    assert!(w.remote.keeps(&Hash::of(b"report")), "in the trash");
    assert_eq!(
        w.fs.read_file(&["report.tmp"]).as_deref(),
        Some(&b"report"[..])
    );
    assert_eq!(kinds(&e), vec![]);
    assert_eq!(obs(&e).ignored, 1);
}

/// E89 (simulator seed 71053): as R21 (a), on a volume that takes names
/// as one regardless of case, by a rename that changes only the case,
/// into an ignored name (`.ds_sTORE` to `.DS_Store`). The look just
/// before the delete on Hearth asks the disk for the old name and is
/// answered with the item now held under the ignored one; that item is
/// no longer synced, so the delete goes to Hearth once, and the engine
/// settles. It used to turn the delete back at every try and never rest.
#[test]
fn e89_a_case_only_rename_to_an_ignored_name_is_a_delete_for_hearth() {
    let (mut w, mut e) = synced(213, VolumeRules::MACOS, &[(&[".ds_sTORE"], b"notes")]);
    w.fs.rename(&[".ds_sTORE"], &[".DS_Store"]);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert!(remote_names(&w).is_empty(), "{:?}", remote_names(&w));
    assert!(w.remote.keeps(&Hash::of(b"notes")), "in the trash");
    assert_eq!(
        count(&w, before, "delete_file"),
        1,
        "{:?}",
        &w.remote.log[before..]
    );
    assert_eq!(
        w.fs.read_file(&[".DS_Store"]).as_deref(),
        Some(&b"notes"[..])
    );
    assert_eq!(kinds(&e), vec![]);
    assert_eq!(obs(&e).ignored, 1);
}

/// R21 (b): renamed on Hearth to a name this device ignores, the file is
/// for this device deleted on Hearth: it leaves the device, and the entry
/// under the ignored name is never downloaded.
#[test]
fn r21_a_rename_on_hearth_to_an_ignored_name_takes_the_file_off_the_device() {
    let (mut w, mut e) = synced(211, VolumeRules::LINUX, &[(&["report.txt"], b"report")]);
    w.remote.client_move(&["report.txt"], &["report.tmp"]);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert!(local_names(&w).is_empty(), "{:?}", local_names(&w));
    assert_eq!(remote_names(&w), vec!["report.tmp".to_owned()]);
    assert_eq!(count(&w, before, "read"), 0, "never downloaded");
    // R52: no copy in the engine's folder. The entry left this device's
    // picture under a name it ignores, and Hearth's current file there
    // holds the content (R21 part 2), so the copy is unlinked, not sent to
    // the computer's trash (E34).
    assert!(!kept_by_the_engine(&w, b"report"));
    assert_eq!(kinds(&e), vec![]);
}

/// R21 (c): as (b), with an edit on the device not yet sent: the edit
/// wins (row B) and goes up as a new file under its old name.
#[test]
fn r21_an_unsent_edit_survives_a_rename_to_an_ignored_name_on_hearth() {
    let (mut w, mut e) = synced(212, VolumeRules::LINUX, &[(&["report.txt"], b"report")]);
    w.remote.client_move(&["report.txt"], &["report.tmp"]);
    w.fs.write(&["report.txt"], b"edited here");
    run(&mut w, &mut e);
    let remote = w.remote.files();
    assert_eq!(
        remote.get("report.tmp").map(Vec::as_slice),
        Some(&b"report"[..])
    );
    assert_eq!(
        remote.get("report.txt").map(Vec::as_slice),
        Some(&b"edited here"[..])
    );
    assert_eq!(
        w.fs.read_file(&["report.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert!(!w.fs.exists(&["report.tmp"]));
    assert_nothing_lost(&w, &[b"report", b"edited here"]);
}

/// R21 (d): a folder on Hearth holds a synced file and litter another
/// client uploaded, which this device ignores. The device deletes its
/// folder: the file goes to Hearth's trash, the folder and the litter
/// stay on Hearth, no folder delete is sent, and the folder is back on
/// the device, listed `kept_for_ignored` for as long as that is so.
#[test]
fn r21_a_folder_is_not_deleted_on_hearth_over_what_the_device_does_not_sync() {
    let (mut w, mut e) = synced(213, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.remote.client_write(&["d", "Thumbs.db"], b"litter");
    run(&mut w, &mut e);
    assert!(!w.fs.exists(&["d", "Thumbs.db"]), "ignored: not downloaded");
    w.fs.remove(&["d"]);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert_eq!(count(&w, before, "delete_folder"), 0);
    assert_eq!(count(&w, before, "delete_file"), 1);
    assert_eq!(remote_names(&w), vec!["d/Thumbs.db".to_owned()]);
    assert!(w.remote.keeps(&Hash::of(b"a")));
    assert!(w.fs.exists(&["d"]), "the folder is back on the device");
    assert_empty(&local_names(&w));
    let o = obs(&e);
    assert_eq!(o.problems.len(), 1, "{:#?}", o.problems);
    assert_eq!(o.problems[0].kind, ProblemKind::KeptForIgnored);
    assert!(o.problems[0].reason.starts_with("kept_for_ignored"));
    assert_eq!(o.problems[0].path, "d");
    // It stays listed across another look at both sides and a restart.
    run(&mut w, &mut e);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![ProblemKind::KeptForIgnored]);
    // And goes when its cause does (R49, R21's test (d) continued): the
    // web deletes the litter; settled, the folder is on both sides, empty,
    // not listed, and no delete was sent. The delete the device dropped
    // is not kept in mind.
    let before = w.remote.log.len();
    w.remote.client_delete(&["d", "Thumbs.db"]);
    run(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![]);
    assert!(w.fs.exists(&["d"]), "the folder stays on the device");
    assert!(w.remote.id_at(&["d"]).is_some(), "and on Hearth");
    assert!(local_names(&w).is_empty() && remote_names(&w).is_empty());
    assert_eq!(count(&w, before, "delete_folder"), 0);
    assert_eq!(count(&w, before, "delete_file"), 0);
    assert_converged(&w, &e);
}

/// R21 (d), the other half: with nothing in it that the device does not
/// sync, the folder still goes in one request.
#[test]
fn r21_a_wholly_synced_folder_still_goes_in_one_request() {
    let (mut w, mut e) = synced(
        214,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["d", "sub", "b.txt"], b"b")],
    );
    w.fs.remove(&["d"]);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert_eq!(count(&w, before, "delete_folder"), 1);
    assert_eq!(count(&w, before, "delete_file"), 0);
    assert_converged(&w, &e);
}

/// R21 part 3 with part 2: a file renamed on Hearth to an ignored name
/// inside a folder the device then deletes is not taken with the folder.
#[test]
fn r21_an_entry_renamed_to_an_ignored_name_is_not_deleted_with_its_folder() {
    let (mut w, mut e) = synced(
        217,
        VolumeRules::LINUX,
        &[(&["d", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.remote.client_move(&["d", "a.txt"], &["d", "a.tmp"]);
    w.fs.remove(&["d"]);
    let before = w.remote.log.len();
    // The device has not read the feed when it sees its folder gone.
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    run(&mut w, &mut e);
    assert_eq!(remote_names(&w), vec!["d/a.tmp".to_owned()]);
    assert_eq!(
        w.remote.read_path(&["d", "a.tmp"]).as_deref(),
        Some(&b"a"[..])
    );
    assert!(w.remote.keeps(&Hash::of(b"b")));
    assert!(
        count(&w, before, "delete_folder") <= 1,
        "at most the one refused for the change below it"
    );
    assert!(w.fs.exists(&["d"]));
    assert_eq!(kinds(&e), vec![ProblemKind::KeptForIgnored]);
}

/// R21 (e): one of the engine's own names on Hearth is listed
/// `engine_name` and never downloaded, whatever the ignore list says (the
/// default list also matches it); on the device it is counted among the
/// ignored, not listed, and never uploaded.
#[test]
fn r21_an_engine_name_is_listed_on_hearth_and_only_counted_on_the_device() {
    let (mut w, mut e) = synced(215, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.remote
        .client_write(&["sub", "x.hearthtmp"], b"somebody's");
    w.fs.write(&["y.hearthtmp"], b"mine");
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    let o = obs(&e);
    assert_eq!(o.problems.len(), 1, "{:#?}", o.problems);
    assert!(
        o.problems[0].reason.starts_with("engine_name"),
        "{}",
        o.problems[0].reason
    );
    assert_eq!(o.problems[0].path, "sub/x.hearthtmp");
    assert!(!w.fs.exists(&["sub", "x.hearthtmp"]));
    assert_eq!(count(&w, before, "read"), 0);
    assert_eq!(count(&w, before, "create_file"), 0);
    assert!(!w.remote.files().contains_key("y.hearthtmp"));
    assert_eq!(o.ignored, 1);
    // A list that tries to take the two patterns out changes nothing.
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.ignore = vec!["!*.hearthtmp".into()];
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    run(&mut w, &mut e);
    assert!(!w.fs.exists(&["sub", "x.hearthtmp"]));
    assert!(!w.remote.files().contains_key("y.hearthtmp"));
    assert_eq!(obs(&e).problems.len(), 1);
}

/// R21 part 2, a rule added to the list: a name now ignored on both sides
/// is gone from both pictures, the node is dropped, and nothing is touched
/// on either side. Taken out again, it is a creation on both sides, and
/// equal contents are adopted without a transfer.
#[test]
fn r21_a_rule_added_drops_the_node_and_touches_neither_side() {
    let (mut w, e) = synced(216, VolumeRules::LINUX, &[(&["notes.log"], b"log")]);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.ignore.push("*.log".into());
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["notes.log"]).as_deref(), Some(&b"log"[..]));
    assert_eq!(
        w.remote.read_path(&["notes.log"]).as_deref(),
        Some(&b"log"[..])
    );
    let busy = w.remote.busy_requests_since(before);
    assert!(
        busy.iter()
            .all(|r| ["hello", "mounts", "changes"].contains(&r.as_str())),
        "{busy:?}"
    );
    let o = obs(&e);
    assert_empty(&o.recovered);
    assert!(
        o.nodes
            .iter()
            .all(|n| n.synced.is_none() || n.local.is_some())
    );
    assert_empty(&o.problems);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "read") + count(&w, before, "create_file"),
        0
    );
    assert_converged(&w, &e);
}

// ----- R22: ids and a restored server -----

/// R22 part 2 (restore-rollback): a file edited and synced after the
/// backup, then the server restored (a new epoch, the older content). The
/// device resyncs without its base: Hearth's content keeps the name, the
/// device's newer one becomes a conflict copy and is uploaded, and at no
/// step is the newer content anywhere but at a real name on the device.
#[test]
fn r22_a_changed_epoch_resyncs_the_mount_without_its_base() {
    let (mut w, mut e) = synced(220, VolumeRules::LINUX, &[(&["f.txt"], b"at the backup")]);
    w.fs.write(&["f.txt"], b"edited after the backup");
    run(&mut w, &mut e);
    assert_converged(&w, &e);
    // The restore: the older content is back, and the epoch is new.
    w.remote.client_write(&["f.txt"], b"at the backup");
    w.remote.new_epoch("e2");
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        let more = matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
        assert!(
            w.fs.user_files()
                .values()
                .any(|b| b == b"edited after the backup"),
            "the newer content is at a real name on the device at every step"
        );
        if !more {
            break;
        }
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["f.txt"]).as_deref(),
        Some(&b"at the backup"[..])
    );
    let copies = conflict_copies(&w);
    assert_eq!(copies.len(), 1, "{:?}", copies.keys());
    assert!(copies.values().any(|b| b == b"edited after the backup"));
    assert!(
        obs(&e).recovered.is_empty(),
        "nothing went to the holding area"
    );
}

/// R48 restore-then-news: Hearth is restored from a backup older than the
/// device's last synced edit, and before the device has listed again the
/// web deletes that file. Nothing of the old base counts after the
/// resync: the device's newer content is at a real name on the device at
/// every step, and ends on Hearth as a new file.
#[test]
fn r48_restore_then_news() {
    let (mut w, mut e) = synced(480, VolumeRules::LINUX, &[(&["f.txt"], b"at the backup")]);
    w.fs.write(&["f.txt"], b"edited after the backup");
    run(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.client_write(&["f.txt"], b"at the backup");
    w.remote.new_epoch("e2");
    w.remote.client_delete(&["f.txt"]);
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        let more = matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
        assert_eq!(
            w.fs.read_file(&["f.txt"]).as_deref(),
            Some(&b"edited after the backup"[..]),
            "the newer content is never taken off the device"
        );
        if !more {
            break;
        }
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.files().get("f.txt").map(Vec::as_slice),
        Some(&b"edited after the backup"[..])
    );
    assert_empty(&obs(&e).recovered);
}

/// R22 part 2: what the device held of the mount is dropped when the
/// resync starts, not when its listing ends: no base or operation of the
/// mount outlives the answer that told of the new epoch. And a tree that
/// did not change moves no bytes.
#[test]
fn r22_the_base_and_the_ids_are_dropped_before_the_listing() {
    let (mut w, mut e) = synced(
        221,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["d", "b.txt"], b"b")],
    );
    w.remote.new_epoch("e2");
    let before = w.remote.log.len();
    e.notify(Event::RemoteHint);
    let mut seen = false;
    for _ in 0..BOUND {
        if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
            break;
        }
        let o = obs(&e);
        if o.mounts[0].cursor.is_none() && !seen {
            seen = true;
            assert!(
                o.nodes
                    .iter()
                    .all(|n| n.synced.is_none() && n.remote.is_none()),
                "nothing held from Hearth is kept: {:#?}",
                o.nodes
            );
            assert_empty(&o.ops);
        }
    }
    assert!(seen, "the mount was listed from the start");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let busy = w.remote.busy_requests_since(before);
    assert!(
        busy.iter()
            .all(|r| ["changes", "tree", "mounts"].contains(&r.as_str())),
        "{busy:?}"
    );
}

/// R22 part 2: a proof recorded for a held file that rested on the
/// storage's trash is void once its epoch changed; the entry then stays.
#[test]
fn r22_a_changed_epoch_voids_the_recorded_proofs() {
    // Since R52 no proof is recorded: a delete applied before the restore
    // went to Hearth's trash and the device kept nothing; the resync after
    // the new epoch deletes nothing more and brings nothing back.
    let (mut w, mut e) = synced(
        222,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.remote.client_delete(&["a.txt"]);
    run(&mut w, &mut e);
    assert!(!kept_by_the_engine(&w, b"a"));
    w.remote.new_epoch("e2");
    run(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(local_names(&w), vec!["b.txt".to_owned()]);
}

/// R22 part 3 (impossible-answer, and the simulator's E9): Hearth answers
/// a new folder with an id the device holds for another folder. The
/// answer is not applied, the request is not repeated in a loop, the
/// mount is resynced, and the run settles with both folders on both
/// sides.
#[test]
fn r22_a_creation_answered_with_a_held_id_is_not_applied_e9() {
    let (mut w, mut e) = setup(223, VolumeRules::LINUX);
    w.remote.client_mkdir(&["first"]);
    settle(&mut w, &mut e);
    let held: u64 = w
        .remote
        .id_at(&["first"])
        .expect("there")
        .0
        .parse()
        .expect("a number");
    w.fs.mkdir_all(&["second"]);
    // The server's past is not the device's: it gives that id out again,
    // and so no longer has the first folder.
    w.remote.force_next_id = Some(held);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert!(count(&w, before, "tree") >= 1, "the mount is resynced");
    assert!(
        count(&w, before, "make_folder") <= 2,
        "no loop: {:?}",
        &w.remote.log[before..]
    );
    assert!(w.fs.exists(&["first"]) && w.fs.exists(&["second"]));
    assert!(w.remote.id_at(&["first"]).is_some() && w.remote.id_at(&["second"]).is_some());
    assert_eq!(kinds(&e), vec![]);
}

/// R22 part 3 (review note 24): a session's finish answered with the id
/// of an entry the device holds only from the feed, but another entry
/// than the one this upload made (another name, another content), is no
/// echo of this creation. It is not applied, the mount is resynced, the
/// finish is not asked again in a loop, and the upload ends on Hearth.
/// (The other file has an ignored name, so it is held from the feed and
/// never downloaded, whatever the order of the steps.)
#[test]
fn r22_a_finish_answered_with_the_id_of_another_entry_held_from_the_feed_is_not_applied() {
    let mut w = World::new(265, VolumeRules::LINUX);
    w.remote.limits.chunk_min = 1;
    let mut c = World::config(VolumeRules::LINUX);
    c.small_file_max = 8;
    c.chunk_size = 4;
    c.range_size = 4;
    c.ignore.push("*.log".into());
    let mut e = Engine::new(new_store(&mut w), c).expect("ok");
    w.remote.client_write(&["other.log"], b"another file");
    settle(&mut w, &mut e);
    let other = w.remote.id_at(&["other.log"]).expect("there");
    let held = e.observe().expect("ok").nodes.iter().any(|n| {
        n.remote.as_ref().is_some_and(|r| r.id == other) && n.local.is_none() && n.synced.is_none()
    });
    assert!(held, "held from the feed only");
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    w.remote.force_next_id = Some(other.0.parse().expect("a number"));
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert!(count(&w, before, "tree") >= 1, "the mount is resynced");
    assert!(
        count(&w, before, "upload_finish") <= 2,
        "no loop: {:?}",
        &w.remote.log[before..]
    );
    // The fake gave the id out again and so no longer has the other file
    // (a server whose past is not the device's); the upload is there.
    assert_eq!(
        w.remote.read_path(&["big.bin"]).as_deref(),
        Some(&b"a file sent in chunks"[..])
    );
    assert_eq!(
        w.fs.read_file(&["big.bin"]).as_deref(),
        Some(&b"a file sent in chunks"[..])
    );
    assert_eq!(kinds(&e), vec![]);
}

/// The other half of note 24: a finish whose answer was lost, whose file
/// the feed brought before the finish was asked again, is this upload's
/// own creation (8.5). The repeated finish's answer names the entry the
/// device holds from the feed, as it is: the two nodes become one, with
/// no resync and no second upload.
#[test]
fn r22_a_repeated_finish_whose_file_the_feed_brought_first_is_its_echo() {
    let (mut w, mut e) = sessions(266);
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    for _ in 0..BOUND {
        if count(&w, 0, "upload_chunk") == 6 {
            break;
        }
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    // The next request is the finish: it is done, its answer lost.
    w.remote.faults.push_back(Fault::LostAfter);
    let before = w.remote.log.len();
    while count(&w, before, "upload_finish") == 0 {
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    assert!(
        w.remote.read_path(&["big.bin"]).is_some(),
        "the finish made it"
    );
    e.notify(Event::RemoteHint);
    let fed =
        |e: &Engine<MemStore>| {
            e.observe().expect("ok").nodes.iter().any(|n| {
                n.local.is_none() && n.remote.as_ref().is_some_and(|r| r.name == "big.bin")
            })
        };
    while !fed(&e) {
        assert_eq!(count(&w, before, "upload_finish"), 1, "the feed first");
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    settle(&mut w, &mut e);
    assert_eq!(count(&w, before, "upload_finish"), 2, "asked again once");
    assert_eq!(count(&w, before, "tree"), 0, "no resync");
    assert_eq!(count(&w, 0, "upload_start"), 1);
    assert_eq!(remote_names(&w), vec!["big.bin".to_owned()]);
    assert_converged(&w, &e);
}

/// R22 part 3: an entry whose `type` is not the one held for its id is
/// not applied; the mount is resynced and nothing is deleted or held.
#[test]
fn r22_an_entry_of_another_kind_than_held_is_not_applied() {
    let (mut w, mut e) = synced(224, VolumeRules::LINUX, &[(&["a.txt"], b"a file")]);
    w.remote.dishonest_retype(&["a.txt"]);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert!(count(&w, before, "tree") >= 1, "the mount is resynced");
    assert_empty(&obs(&e).recovered);
    assert!(
        w.fs.user_files().values().any(|b| b == b"a file"),
        "the device's file is still at a real name: {:?}",
        local_names(&w)
    );
    assert_nothing_lost(&w, &[b"a file"]);
}

/// R22 parts 3 and 4 (unexplained-404): a server that dropped an entry
/// without a marker. The 404 is not a deletion: the device's file never
/// enters the holding area, the refused write is not sent again, and
/// after the feed fails to explain the 404 the mount is resynced and the
/// file uploaded again.
#[test]
fn r22_a_404_the_feed_does_not_explain_deletes_nothing() {
    let (mut w, mut e) = synced(225, VolumeRules::LINUX, &[(&["a.txt"], b"synced")]);
    w.remote.dishonest_vanish(&["a.txt"]);
    w.fs.write(&["a.txt"], b"edited here");
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    for _ in 0..BOUND {
        assert!(!kept_by_the_engine(&w, b"edited here") && !kept_by_the_engine(&w, b"synced"));
        if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
            break;
        }
    }
    settle(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "replace_content"),
        1,
        "the refused write is not repeated"
    );
    assert!(count(&w, before, "tree") >= 1, "the mount is resynced");
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_empty(&obs(&e).recovered);
    assert_converged(&w, &e);
}

/// R22 part 4, the honest case: a 404 for an entry Hearth trashed while
/// the device was about to write it. The feed's marker explains it, no
/// resync follows, and the ordinary row applies (the edit is uploaded as a
/// new file).
#[test]
fn r22_a_404_the_feed_explains_is_followed_by_the_ordinary_rows() {
    let (mut w, mut e) = synced(226, VolumeRules::LINUX, &[(&["a.txt"], b"synced")]);
    w.remote.client_delete(&["a.txt"]);
    w.fs.write(&["a.txt"], b"edited here");
    // Only the disk is looked at: the device has not read the feed yet.
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(count(&w, before, "replace_content"), 1);
    assert_eq!(count(&w, before, "tree"), 0, "explained: no resync");
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_converged(&w, &e);
}

/// R22 part 4 with contract 8.5: a delete whose answer was lost is asked
/// again and answered 404. The entry leaves the remote picture by the
/// feed's marker, not by the 404; no resync, and the run settles.
#[test]
fn r22_a_repeated_delete_answered_404_waits_for_the_feed() {
    let (mut w, mut e) = synced(
        227,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.fs.remove(&["a.txt"]);
    // The feed is caught up and only the disk is hinted, so the first
    // request sent is the delete: it takes effect and its answer is lost.
    w.remote.faults.push_back(Fault::LostAfter);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    while count(&w, before, "delete_file") == 0 {
        // The scan's missing `a.txt` waits out its quiet period first.
        assert_eq!(step_or_wake(&mut w, &mut e), StepOutcome::Worked);
    }
    // Its retry comes due before the device has heard anything of Hearth.
    let retry = obs(&e).ops[0].next_try.expect("a retry time");
    w.clock.set(retry);
    assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    assert_eq!(count(&w, before, "delete_file"), 2);
    assert!(
        obs(&e)
            .nodes
            .iter()
            .any(|n| n.remote.as_ref().is_some_and(|r| r.name == "a.txt")),
        "the 404 removed nothing from the remote picture"
    );
    settle(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "delete_file"),
        2,
        "{:?}",
        &w.remote.log[before..]
    );
    assert_eq!(count(&w, before, "tree"), 0, "the marker explains the 404");
    assert_converged(&w, &e);
}

/// R22 part 5: a mount is the one held only if its id, storage and root
/// are all the ones held. With another root under the same id, the held
/// one has left (its folder kept, unsynced, listed) and the listed one is
/// new: nothing of the old folder is sent into it.
#[test]
fn r22_a_mount_with_another_root_under_a_held_id_is_another_mount() {
    let (mut w, mut e) = with_share(228, VolumeRules::LINUX);
    w.remote.client_write(&["Team", "f.txt"], b"shared");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.write(&["Team", "mine.txt"], b"not yet sent");
    w.remote.dishonest_new_root("share:1");
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "create_file"),
        0,
        "nothing goes into the new mount"
    );
    assert!(
        remote_names(&w).iter().all(|k| !k.starts_with("Team/")),
        "{:?}",
        remote_names(&w)
    );
    assert_eq!(
        w.fs.read_file(&["Team", "f.txt"]).as_deref(),
        Some(&b"shared"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "mine.txt"]).as_deref(),
        Some(&b"not yet sent"[..])
    );
    let o = obs(&e);
    assert!(
        o.problems
            .iter()
            .any(|p| p.kind == ProblemKind::MountGone && p.reason.starts_with("no_longer_shared")),
        "{:#?}",
        o.problems
    );
    assert_empty(&o.recovered);
}

/// R22 part 5 for the home mount: under another root it is synced with
/// the new one as after a lost database; nothing is deleted.
#[test]
fn r22_the_home_mount_under_another_root_is_resynced_by_content() {
    let (mut w, mut e) = synced(229, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&["b.txt"], b"b");
    w.remote.dishonest_new_root("home");
    run(&mut w, &mut e);
    assert_eq!(w.remote.read_path(&["a.txt"]).as_deref(), Some(&b"a"[..]));
    assert_eq!(w.remote.read_path(&["b.txt"]).as_deref(), Some(&b"b"[..]));
    assert_empty(&obs(&e).recovered);
    assert_eq!(local_names(&w).len(), 2);
}

/// A `cursor_expired` whose reason is `ahead` or `invalid` is a resync
/// without the base, like `epoch`; `retention` keeps the base (6.8).
#[test]
fn r22_ahead_and_invalid_are_resynced_like_a_changed_epoch() {
    for (reason, keeps_base) in [("ahead", false), ("invalid", false), ("retention", true)] {
        let (mut w, mut e) = synced(320, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
        w.remote.faults.push_back(Fault::RefuseWith(
            "changes".into(),
            410,
            "cursor_expired".into(),
            Box::new(Details {
                reason: Some(reason.into()),
                ..Details::default()
            }),
        ));
        e.notify(Event::RemoteHint);
        let mut kept = true;
        for _ in 0..BOUND {
            if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
                break;
            }
            let o = obs(&e);
            if !o.mounts[0].settled {
                kept &= o.nodes.iter().any(|n| n.synced.is_some());
            }
        }
        assert_eq!(kept, keeps_base, "{reason}");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
    }
}

// ----- R23: numbers never cross storages -----

/// R23: a file held from one storage with a high number arrives in a
/// mount of another storage with a low one, and an edit numbered just
/// above that is applied (contract 6.6 rule 4: the arriving state and
/// number are taken, whatever number was held).
#[test]
fn r23_a_node_arriving_from_another_mount_takes_the_arriving_number() {
    let (mut w, mut e) = with_share(230, VolumeRules::LINUX);
    for i in 0..40u8 {
        w.remote.client_write(&["Team", "f.txt"], &[b'v', i]);
    }
    settle(&mut w, &mut e);
    let held_seq = |e: &Engine<MemStore>| {
        obs(e)
            .nodes
            .iter()
            .filter_map(|n| n.remote.as_ref())
            .find(|r| r.name == "f.txt")
            .map(|r| r.seq)
            .expect("held")
    };
    let in_share = held_seq(&e);
    w.remote.client_move(&["Team", "f.txt"], &["f.txt"]);
    run(&mut w, &mut e);
    let in_home = held_seq(&e);
    assert!(
        in_home < in_share,
        "{in_home} is a number of home's storage, below {in_share}"
    );
    w.remote.client_write(&["f.txt"], b"edited in home");
    run(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["f.txt"]).as_deref(),
        Some(&b"edited in home"[..])
    );
    assert_converged(&w, &e);
}

// ----- R24: the replaced file between the swap and its check -----

/// A file edited on both sides: Hearth's version comes by a replace, and
/// the device's edit is kept beside it as a conflict copy (3.5, cell A).
/// This crosses R24's window: between the swap and its check the unsynced
/// edit is under the operation's temporary name.
fn edited_on_both_sides(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["f.txt"], b"base")]);
    w.remote.client_write(&["f.txt"], b"edited on Hearth");
    w.fs.write(&["f.txt"], b"local edit");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    (w, e)
}

/// Whether the unsynced edit is at its conflict copy's name.
fn edit_at_copy_name(w: &World) -> bool {
    conflict_copies(w).values().any(|b| b == b"local edit")
}

/// Whether the unsynced edit is at any real name.
fn edit_visible(w: &World) -> bool {
    w.fs.user_files().values().any(|b| b == b"local edit")
}

/// Steps until the download's temp file is whole and verified, the last
/// durable point before its swap.
fn step_to_verified(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..BOUND {
        if obs(e)
            .ops
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == "Verified")
        {
            return;
        }
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    panic!("no download reached its verified point");
}

/// The index, in the disk's call log, of the download's swap, found by a
/// run of the same seed without faults.
fn exchange_call(seed: u64) -> usize {
    let (mut w, mut e) = edited_on_both_sides(seed);
    step_to_verified(&mut w, &mut e);
    for _ in 0..50 {
        if let Some(i) = w.fs.calls.iter().position(|c| *c == "exchange") {
            return i;
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    panic!("no swap");
}

/// R24 (b), window-offline: the swap and its check are one step: the
/// replaced edit is never left under the temporary name between two
/// steps, and with the network cut the conflict copy is at its real name
/// before the device makes any request.
#[test]
fn r24_the_check_follows_the_swap_in_the_same_step_without_a_network() {
    let (mut w, mut e) = edited_on_both_sides(240);
    step_to_verified(&mut w, &mut e);
    for _ in 0..1000 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    let before = w.remote.log.len();
    assert!(edit_visible(&w));
    assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    assert!(
        edit_at_copy_name(&w),
        "one step: swap, check, conflict copy"
    );
    assert!(
        w.remote.log[before..].is_empty(),
        "no request before the check"
    );
    w.remote.faults.clear();
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(conflict_copies(&w).len(), 1);
    assert_nothing_lost(&w, &[b"base", b"local edit", b"edited on Hearth"]);
}

/// R24 (b): when the disk refuses a call of the check, the operation
/// waits for its own retry and for nothing else, and nothing else runs
/// meanwhile: no request (not even the wait), no other operation. The
/// edit is at a real name before any request.
#[test]
fn r24_a_refused_check_is_retried_before_anything_else() {
    let seed = 241;
    let at = exchange_call(seed);
    let (mut w, mut e) = edited_on_both_sides(seed);
    w.fs.fail_at = Some((at + 1, crate::fs::FsError::Io("refused once".into())));
    step_to_verified(&mut w, &mut e);
    // The swap, and the first call of the check refused.
    assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    assert!(w.fs.fail_at.is_none() && !edit_visible(&w));
    // Another change waits on Hearth, and the host says so: it must not
    // be fetched before the check is done.
    w.remote.client_write(&["other.txt"], b"other");
    e.notify(Event::RemoteHint);
    let before = w.remote.log.len();
    for _ in 0..200 {
        if edit_at_copy_name(&w) {
            break;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Idle { wake_at: Some(t) } => {
                // The host's wait, which the engine must not send now.
                assert_eq!(
                    e.wait_remote(&mut w.env(), 0).expect("ok"),
                    WaitOutcome::NotAsked
                );
                w.clock.set(t);
            }
            StepOutcome::Idle { wake_at: None } => panic!("idle with nothing to wake it"),
            _ => {}
        }
    }
    assert!(edit_at_copy_name(&w), "the conflict copy is made");
    assert!(
        w.remote.log[before..].is_empty(),
        "{:?}",
        &w.remote.log[before..]
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"base", b"local edit", b"edited on Hearth"]);
}

/// R24 (c) and (d), window-crash: the device is killed at every disk call
/// from the swap to the end of its check. After the restart the check is
/// finished before any request: the edit is at a real name (still the
/// file's own if the swap had not happened, else its conflict copy's)
/// when the first request goes out.
#[test]
fn r24_after_a_crash_in_the_window_the_check_comes_before_any_request() {
    let seed = 242;
    let at = exchange_call(seed);
    let mut crossed = 0;
    for k in at..at + 24 {
        let (mut w, mut e) = edited_on_both_sides(seed);
        w.fs.fail_at = Some((k, crate::fs::FsError::Io("cut".into())));
        step_to_verified(&mut w, &mut e);
        // The step that reaches call k; then the process dies.
        let _ = e.step(&mut w.env()).expect("ok");
        if w.fs.fail_at.is_some() {
            // The swap's step made fewer calls than k: past the window.
            break;
        }
        crossed += 1;
        let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
        let before = w.remote.log.len();
        for _ in 0..500 {
            if !w.remote.log[before..].is_empty() {
                break;
            }
            match e.step(&mut w.env()).expect("ok") {
                StepOutcome::Idle { wake_at: Some(t) } => w.clock.set(t),
                StepOutcome::Worked => {}
                other => panic!("crash at call {k}: {other:?}"),
            }
        }
        assert!(
            edit_visible(&w),
            "crash at call {k} ({}): the edit is at a real name before the first request ({:?}); ops {:#?}; problems {:#?}; files {:?}",
            w.fs.calls[k],
            w.remote.log[before..].first(),
            obs(&e).ops,
            obs(&e).problems,
            w.fs.files()
                .iter()
                .map(|f| f.path.display())
                .collect::<Vec<_>>()
        );
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(conflict_copies(&w).len(), 1, "crash at call {k}");
        assert_nothing_lost(&w, &[b"base", b"local edit", b"edited on Hearth"]);
    }
    assert!(crossed >= 3, "the window was crossed at {crossed} calls");
}

/// R24 (e), window-double-fault: a crash inside the window and the state
/// database lost before recovery. Nothing names the file's path any more:
/// it goes to the holding area, is listed `recovered`, and is never
/// emptied by the engine.
#[test]
fn r24_a_crash_in_the_window_and_a_lost_database_hold_the_edit() {
    let seed = 243;
    let at = exchange_call(seed);
    let (mut w, mut e) = edited_on_both_sides(seed);
    w.fs.fail_at = Some((at + 1, crate::fs::FsError::Io("cut".into())));
    step_to_verified(&mut w, &mut e);
    let _ = e.step(&mut w.env()).expect("ok");
    assert!(w.fs.fail_at.is_none(), "the cut fell inside the window");
    assert!(!edit_visible(&w), "the edit is under the temporary name");
    drop(e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(kept_by_the_engine(&w, b"local edit"));
    assert!(kinds(&e).contains(&ProblemKind::Recovered));
    w.clock.advance(30 * 86_400 * 1_000_000_000);
    settle(&mut w, &mut e);
    assert!(
        kept_by_the_engine(&w, b"local edit"),
        "never emptied without proof"
    );
    assert_nothing_lost(&w, &[b"base", b"local edit", b"edited on Hearth"]);
}

// ----- R25: what a settled device sends -----

/// R25: a network change at a settled point is followed by the wait and
/// nothing else: no feed page, listing, mounts or hello.
#[test]
fn r25_a_network_change_while_settled_sends_only_a_wait() {
    let (mut w, mut e) = synced(250, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let before = w.remote.log.len();
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    let busy = w.remote.busy_requests_since(before);
    assert!(
        busy.is_empty(),
        "only waits after a network change: {busy:?}"
    );
    assert!(
        w.remote.log[before..].iter().any(|r| r == "wait"),
        "a new wait was started"
    );
}

/// Contract 6.7 (review note 20): `/sync/ack` tells each mount's cursor
/// once it is applied, at most once a minute per mount, and a settled
/// device sends it once for its last cursor and then only the wait.
#[test]
fn ack_each_applied_cursor_is_told_once_at_most_once_a_minute() {
    let (mut w, mut e) = synced(251, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let home = |w: &World| w.remote.acks.last().expect("an ack")[0].clone();
    assert_eq!(w.remote.acks.len(), 1, "the start's cursor, told once");
    let (mount, first) = home(&w);
    assert_eq!(mount.0, "home");
    // Settled: more waits, no more acks, also after minutes.
    for _ in 0..3 {
        w.clock.advance(120_000_000_000);
        settle(&mut w, &mut e);
    }
    assert_eq!(w.remote.acks.len(), 1);
    // A change within the minute is applied, but told only once the
    // minute since the last ack has passed, by a later wait's call.
    w.clock.advance(120_000_000_000);
    settle(&mut w, &mut e);
    w.remote.client_write(&["b.txt"], b"b");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.acks.len(), 2, "a minute had passed: told");
    let (_, second) = home(&w);
    assert_ne!(second, first);
    w.remote.client_write(&["c.txt"], b"c");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.acks.len(), 2, "within the minute: not yet");
    w.clock.advance(61_000_000_000);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.acks.len(), 3, "the minute passed: told");
    assert_ne!(home(&w).1, second);
    w.clock.advance(120_000_000_000);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.acks.len(), 3, "then only waits");
    assert_converged(&w, &e);
}

/// Contract 6.7 (review note 20): an ack is advice. One that fails is not
/// sent again for that cursor and holds back nothing, not even the wait
/// sent right after it; a 401 to it stops the engine as any request's.
#[test]
fn ack_a_failed_one_is_not_repeated_and_a_401_stops() {
    let (mut w, mut e) = setup(252, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"a");
    w.remote.faults.push_back(Fault::RefuseRequest(
        "ack".into(),
        503,
        "unavailable".into(),
    ));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let first = w
        .remote
        .log
        .iter()
        .position(|r| r == "ack")
        .expect("an ack");
    assert_eq!(
        w.remote.log.get(first + 1).map(String::as_str),
        Some("wait")
    );
    assert!(w.remote.acks.is_empty(), "refused, never answered");
    for _ in 0..3 {
        w.clock.advance(120_000_000_000);
        settle(&mut w, &mut e);
    }
    assert_eq!(count(&w, 0, "ack"), 1, "not sent again for that cursor");
    w.clock.advance(120_000_000_000);
    w.remote.client_write(&["b.txt"], b"b");
    w.remote.faults.push_back(Fault::RefuseRequest(
        "ack".into(),
        401,
        "unauthorized".into(),
    ));
    e.notify(Event::RemoteHint);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert!(
        matches!(&r, Settled::Paused(PauseReason::SignedOut(_))),
        "{r:?}"
    );
}

/// R25 (the start): while Hearth cannot be reached at start, the hello is
/// retried on its backoff timer, not on every step, and a network change
/// tries it at once.
#[test]
fn r25_an_unreachable_hello_waits_for_its_backoff() {
    let (mut w, mut e) = setup(251, VolumeRules::LINUX);
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    for _ in 0..20 {
        if let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok") {
            assert!(wake_at.is_some(), "a backoff timer");
            break;
        }
    }
    assert_eq!(count(&w, 0, "hello"), 1, "one hello, then the backoff");
    assert_eq!(
        e.wait_remote(&mut w.env(), 0).expect("ok"),
        WaitOutcome::NotAsked
    );
    w.remote.faults.clear();
    e.notify(Event::NetworkChanged);
    assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    assert_eq!(count(&w, 0, "hello"), 2, "tried at once");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// The host's side of R25: a wait that fails says so with the retry time,
/// and is not sent again before that time, so a host that is offline
/// cannot spin between `Idle` and the wait.
#[test]
fn r25_a_failed_wait_is_not_sent_again_before_its_retry_time() {
    let (mut w, mut e) = synced(252, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let before = w.remote.log.len();
    for _ in 0..5 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    assert!(matches!(
        e.step(&mut w.env()).expect("ok"),
        StepOutcome::Idle { .. }
    ));
    let WaitOutcome::Unreachable { retry_at_ns } = e.wait_remote(&mut w.env(), 55).expect("ok")
    else {
        panic!("the wait was lost");
    };
    assert!(retry_at_ns > w.clock.now_ns());
    let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok") else {
        panic!("idle while backing off");
    };
    assert_eq!(wake_at, Some(retry_at_ns), "the step names the same time");
    assert_eq!(
        e.wait_remote(&mut w.env(), 55).expect("ok"),
        WaitOutcome::BackingOff {
            until_ns: retry_at_ns
        }
    );
    assert_eq!(
        count(&w, before, "wait"),
        1,
        "nothing sent while backing off"
    );
    w.remote.faults.clear();
    w.clock.set(retry_at_ns);
    assert!(matches!(
        e.step(&mut w.env()).expect("ok"),
        StepOutcome::Idle { .. }
    ));
    assert_eq!(
        e.wait_remote(&mut w.env(), 55).expect("ok"),
        WaitOutcome::Answered { news: false }
    );
    assert!(
        w.remote.busy_requests_since(before).is_empty(),
        "still only waits"
    );
    w.remote.client_write(&["b.txt"], b"b");
    assert_eq!(
        e.wait_remote(&mut w.env(), 55).expect("ok"),
        WaitOutcome::Answered { news: true }
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

// ----- R26 and contract (g): upload sessions -----

/// Settings and a Hearth that send even small files through sessions.
pub(super) fn sessions(seed: u64) -> (World, Engine<MemStore>) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    w.remote.limits.chunk_min = 1;
    let mut c = World::config(VolumeRules::LINUX);
    c.small_file_max = 8;
    c.chunk_size = 4;
    c.range_size = 4;
    let e = Engine::new(new_store(&mut w), c).expect("ok");
    (w, e)
}

/// Steps until the first finish was sent.
pub(super) fn step_to_finish(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..BOUND {
        if w.remote.log.iter().any(|r| r == "upload_finish") {
            return;
        }
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    panic!("no finish");
}

/// R26: a finish refused 412 leaves the session open on Hearth (10.5).
/// The device, planning again, aborts the session before the new plan's
/// first request, so no late or repeated finish can land.
#[test]
fn r26_a_refused_finish_aborts_the_session_before_planning_again() {
    let (mut w, mut e) = sessions(260);
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    w.remote.faults.push_back(Fault::RefuseRequest(
        "upload_finish".into(),
        412,
        "precondition".into(),
    ));
    settle(&mut w, &mut e);
    let log = &w.remote.log;
    let refused = log
        .iter()
        .position(|r| r == "upload_finish")
        .expect("a finish");
    assert_eq!(log[refused + 1], "upload_abort", "{:?}", &log[refused..]);
    assert_empty(&w.remote.open_uploads());
    assert_eq!(
        count(&w, 0, "upload_start"),
        2,
        "then planned and sent again"
    );
    assert_converged(&w, &e);
}

/// R26 with contract (g), 10.6: an abort answered 503 (a finish is making
/// the file) is asked again, and nothing of the node is sent until it is
/// answered. A crash meanwhile changes nothing of that.
#[test]
fn r26_an_abort_answered_503_is_asked_again_also_after_a_crash() {
    let (mut w, mut e) = sessions(261);
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    w.remote.faults.push_back(Fault::RefuseRequest(
        "upload_finish".into(),
        412,
        "precondition".into(),
    ));
    step_to_finish(&mut w, &mut e);
    for _ in 0..2 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "upload_abort".into(),
            503,
            "unavailable".into(),
        ));
    }
    let before = w.remote.log.len();
    let _ = e.step(&mut w.env()).expect("ok");
    assert_eq!(
        w.remote.log[before..].to_vec(),
        vec!["upload_abort".to_owned()]
    );
    // The process dies; the operation is still in the journal, aborting.
    let cfg = e.config().clone();
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    settle(&mut w, &mut e);
    let after: Vec<&str> = w.remote.log[before..]
        .iter()
        .map(String::as_str)
        .filter(|r| r.starts_with("upload_") || *r == "create_file")
        .collect();
    assert_eq!(
        after.iter().filter(|r| **r == "upload_abort").count(),
        3,
        "{after:?}"
    );
    assert_eq!(
        after[..3],
        ["upload_abort"; 3],
        "nothing of the upload before the abort is answered: {after:?}"
    );
    assert_empty(&w.remote.open_uploads());
    assert_converged(&w, &e);
}

/// Contract (g), 10.5: a finish answered 202 (a slow join, or one whose
/// predecessor died less than 30 seconds ago) is asked again after
/// `Retry-After`, as often as needed; nothing is sent twice.
#[test]
fn r26_a_finish_answered_202_is_asked_again() {
    let (mut w, mut e) = sessions(262);
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    w.remote.slow_finishes = 3;
    settle(&mut w, &mut e);
    assert_eq!(count(&w, 0, "upload_finish"), 4);
    assert_eq!(count(&w, 0, "upload_start"), 1);
    assert_eq!(count(&w, 0, "upload_abort"), 0);
    assert_converged(&w, &e);
}

/// R26: a file that changes under an upload whose finish was already
/// sent (answered 202) is not finished later behind the device's back:
/// the session is aborted before the changed file is planned.
#[test]
fn r26_a_file_changed_under_a_joining_upload_aborts_the_session() {
    let (mut w, mut e) = sessions(263);
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    w.remote.slow_finishes = 1000;
    step_to_finish(&mut w, &mut e);
    w.fs.write(&["big.bin"], b"changed while Hearth was joining");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let log = &w.remote.log;
    let abort = log
        .iter()
        .position(|r| r == "upload_abort")
        .expect("an abort");
    let second_start = log
        .iter()
        .rposition(|r| r == "upload_start")
        .expect("a second start");
    assert!(abort < second_start, "{log:?}");
    w.remote.slow_finishes = 0;
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["big.bin"]).as_deref(),
        Some(&b"changed while Hearth was joining"[..])
    );
    assert_empty(&w.remote.open_uploads());
    assert_converged(&w, &e);
}

/// R26 with R5 (review note 22): "go on" for a replaced root forgets the
/// old root's journal, but not an upload whose session was started. It is
/// aborted on Hearth, under the session's own id though the root has a new
/// marker, before anything of the new root is sent, so the old root's
/// bytes can never be finished into the entry later. (The id was once read
/// from the marker: the abort then named a session that did not exist.)
#[test]
fn r26_a_confirmed_replaced_root_aborts_an_open_upload_session() {
    let (mut w, mut e) = sessions(264);
    w.fs.write(&["big.bin"], b"a file sent in chunks");
    for _ in 0..BOUND {
        if w.remote.log.iter().any(|r| r == "upload_chunk") {
            break;
        }
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    assert_eq!(w.remote.open_uploads().len(), 1, "a session is open");
    // The process stops; another folder stands at the root's place.
    w.fs = crate::testkit::FakeFs::new(VolumeRules::LINUX);
    w.fs.write(&["big.bin"], b"the other folder's file");
    let cfg = e.config().clone();
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    let r = crate::testkit::run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    let before = w.remote.log.len();
    e.confirm_replaced_root(&mut w.env()).expect("ok");
    settle(&mut w, &mut e);
    let after: Vec<&str> = w.remote.log[before..]
        .iter()
        .map(String::as_str)
        .filter(|r| r.starts_with("upload_") || *r == "create_file")
        .collect();
    assert_eq!(after.first(), Some(&"upload_abort"), "{after:?}");
    assert_eq!(count(&w, before, "upload_abort"), 1, "{after:?}");
    assert!(w.remote.open_uploads().is_empty(), "{after:?}");
    assert_converged(&w, &e);
}

// ----- R31: a mount that is gone, and one that is down -----

/// R31: a mounts answer without the home mount is not acted on at all: it
/// is treated as a 500. Nothing is paused, forgotten or listed, and the
/// next good answer goes on as if nothing had been.
#[test]
fn r31_a_mounts_list_without_the_home_mount_is_not_acted_on() {
    let (mut w, e) = synced(270, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let before = obs(&e);
    w.remote.omit_home = true;
    // A restart reads the mounts again.
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let mut asked = 0;
    for _ in 0..200 {
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Worked => {}
            StepOutcome::Idle { wake_at: Some(t) } => {
                asked += 1;
                if asked > 3 {
                    break;
                }
                w.clock.set(t);
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(asked > 3, "it backs off and asks again");
    assert!(count(&w, 0, "mounts") >= 4);
    let now = obs(&e);
    assert_eq!(now.mounts, before.mounts, "the mount rows are as they were");
    assert_eq!(now.problems, before.problems);
    assert_eq!(now.nodes, before.nodes);
    w.remote.omit_home = false;
    w.remote.client_write(&["b.txt"], b"b");
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// R31 (M-down's client half): a 503 `unavailable` naming a mount holds
/// back that mount's transfers together and changes nothing of it on
/// disk; it is never read as the mount having left; the other mounts
/// converge, and the mount converges when its storage is back.
#[test]
fn r31_a_503_naming_a_mount_holds_back_that_mount_only() {
    let (mut w, mut e) = with_share(271, VolumeRules::LINUX);
    w.remote.client_write(&["Team", "old.txt"], b"old");
    settle(&mut w, &mut e);
    for name in ["s1.txt", "s2.txt", "s3.txt", "s4.txt"] {
        w.remote.client_write(&["Team", name], name.as_bytes());
    }
    w.remote.client_write(&["h.txt"], b"home");
    w.remote.mount_mut("share:1").down = true;
    let before = w.remote.log.len();
    e.notify(Event::RemoteHint);
    // Until the first time the engine has nothing to do but wait for the
    // mount: the share's four reads went together in the step that met
    // the refusal (`exec::group`), each refused, as one hold of the
    // mount; none is sent after it.
    for _ in 0..BOUND {
        if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
            break;
        }
    }
    assert_eq!(
        count(&w, before, "read"),
        5,
        "home's file, and the share's four reads of the one step, refused: {:?}",
        &w.remote.log[before..]
    );
    assert_eq!(
        w.fs.read_file(&["h.txt"]).as_deref(),
        Some(&b"home"[..]),
        "home converges"
    );
    assert!(!w.fs.exists(&["Team", "s1.txt"]));
    assert_eq!(
        w.fs.read_file(&["Team", "old.txt"]).as_deref(),
        Some(&b"old"[..])
    );
    let o = obs(&e);
    assert!(
        o.mounts
            .iter()
            .any(|m| m.id.as_str() == "share:1" && m.held_back && m.selected)
    );
    assert!(
        o.mounts
            .iter()
            .any(|m| m.id.as_str() == "home" && !m.held_back)
    );
    assert!(
        o.problems.is_empty(),
        "nothing listed as no longer shared: {:#?}",
        o.problems
    );
    // It tries again on its own timer, one request per try.
    let StepOutcome::Idle { wake_at: Some(t) } = e.step(&mut w.env()).expect("ok") else {
        panic!("a timer for the held mount");
    };
    w.clock.set(t);
    for _ in 0..BOUND {
        if !matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
            break;
        }
    }
    assert_eq!(count(&w, before, "read"), 6);
    w.remote.mount_mut("share:1").down = false;
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(obs(&e).mounts.iter().all(|m| !m.held_back));
}

// ----- R32, R36: sign-in codes and events -----

/// Contract 14.1 with R34 (review note 25): a 403 `forbidden` to a request
/// of the whole root (a guest's credentials on any address of the API) is
/// no backoff loop that nobody sees: the root stops with Hearth's message
/// and sends nothing more, at the start's hello and on a feed page alike;
/// once the device is connected again, `resume()` goes on.
#[test]
fn r34_a_forbidden_feed_request_stops_and_shows_the_message() {
    for at_start in [true, false] {
        let (mut w, mut e) = if at_start {
            setup(282, VolumeRules::LINUX)
        } else {
            synced(282, VolumeRules::LINUX, &[(&["a.txt"], b"a")])
        };
        w.remote.client_write(&["b.txt"], b"new on Hearth");
        let disk = w.fs.user_files();
        w.remote
            .faults
            .push_back(Fault::Refuse(403, "forbidden".into()));
        e.notify(Event::RemoteHint);
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
        assert_eq!(
            r,
            Settled::Paused(PauseReason::Forbidden("forbidden".into())),
            "at start {at_start}"
        );
        assert_eq!(w.fs.user_files(), disk, "nothing changes on disk");
        let before = w.remote.log.len();
        assert!(matches!(
            e.wait_remote(&mut w.env(), 0).expect("ok"),
            WaitOutcome::Paused(PauseReason::Forbidden(_))
        ));
        assert_eq!(w.remote.log.len(), before, "nothing more is sent");
        e.resume();
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["b.txt"]).as_deref(),
            Some(&b"new on Hearth"[..])
        );
    }
}

/// R32: `unauthorized` and `device_revoked` are handled alike: the root
/// stops, nothing on disk changes, only the words differ.
#[test]
fn r32_the_two_401_codes_are_one_handling() {
    for code in ["unauthorized", "device_revoked"] {
        let (mut w, mut e) = synced(280, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
        w.remote.client_write(&["a.txt"], b"changed on Hearth");
        w.remote.client_write(&["b.txt"], b"new on Hearth");
        let disk = w.fs.user_files();
        w.remote.faults.push_back(Fault::Refuse(401, code.into()));
        e.notify(Event::RemoteHint);
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
        assert!(
            matches!(&r, Settled::Paused(PauseReason::SignedOut(m)) if m == code),
            "{code}: {r:?}"
        );
        assert_eq!(w.fs.user_files(), disk, "{code}: nothing changes on disk");
        // The wait says the same, and sends nothing.
        let before = w.remote.log.len();
        assert!(matches!(
            e.wait_remote(&mut w.env(), 0).expect("ok"),
            WaitOutcome::Paused(PauseReason::SignedOut(_))
        ));
        assert_eq!(w.remote.log.len(), before);
        // Connected again, it goes on.
        e.resume();
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
    }
}

/// R36: an event carries nothing (`Event::RemoteHint` has no data); it is
/// a hint to read Hearth, and a hint with nothing new behind it changes
/// nothing and writes nothing.
#[test]
fn r36_an_event_is_only_a_hint() {
    let (mut w, mut e) = synced(281, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let before = w.remote.log.len();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let busy = w.remote.busy_requests_since(before);
    assert!(
        busy.iter().all(|r| r == "changes"),
        "a hint reads the feed and writes nothing: {busy:?}"
    );
    assert_converged(&w, &e);
}

// ----- R35: `owner` is a key -----

/// R35: after a 507 naming an owner, uploads to every mount with that
/// owner key wait, listed, without being sent; mounts of another owner go
/// on, whatever the names shown. The slow timer tries again.
#[test]
fn r35_a_full_quota_holds_uploads_by_the_owner_key_only() {
    let (mut w, mut e) = setup(290, VolumeRules::LINUX);
    w.remote.add_mount("share:1", "share", "home:9", "A", "ada");
    w.remote.add_mount("share:2", "share", "home:8", "B", "ada");
    w.remote
        .add_mount("share:3", "share", "home:7", "C", "grace");
    // The names shown are the same for two different owners, and differ
    // for the two mounts of one owner: only the key counts.
    w.remote.mount_mut("share:1").owner_name = "Ada L.".into();
    w.remote.mount_mut("share:2").owner_name = "Somebody".into();
    w.remote.mount_mut("share:3").owner_name = "Ada L.".into();
    settle(&mut w, &mut e);
    assert_eq!(
        obs(&e)
            .mounts
            .iter()
            .find(|m| m.id.as_str() == "share:2")
            .map(|m| m.owner_name.clone()),
        Some("Somebody".to_owned())
    );
    w.remote.quota_full.insert("ada".into());
    w.fs.write(&["A", "a.txt"], b"a");
    w.fs.write(&["B", "b.txt"], b"b");
    w.fs.write(&["C", "c.txt"], b"c");
    w.fs.write(&["h.txt"], b"h");
    let before = w.remote.log.len();
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let remote = w.remote.files();
    assert!(
        remote.contains_key("C/c.txt") && remote.contains_key("h.txt"),
        "{:?}",
        remote.keys()
    );
    assert!(!remote.contains_key("A/a.txt") && !remote.contains_key("B/b.txt"));
    assert_eq!(kinds(&e), vec![ProblemKind::Quota, ProblemKind::Quota]);
    // The four uploads went together in one step (`exec::group`): the
    // owner's two are each refused, once, and neither is sent again
    // before the slow retry.
    assert_eq!(
        count(&w, before, "create_file"),
        4,
        "one refusal for each of the owner's uploads of the step, none after: {:?}",
        &w.remote.log[before..]
    );
    // Room is made: the slow timer's retry finds out.
    w.remote.quota_full.clear();
    w.clock.advance(3601 * 1_000_000_000);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(kinds(&e), vec![]);
}

// ----- R37: the trash basis -----

/// R37 under R55 (the owner's ruling of 2026-12-06): a file trashed on
/// Hearth and one removed behind Hearth's back (a `deleted` marker) on the
/// home mount are both taken off the device with no copy in the
/// computer's trash; the marker decides nothing about the device's copy.
#[test]
fn r37_trashed_and_deleted_removals_are_both_taken() {
    let (mut w, mut e) = synced(
        300,
        VolumeRules::LINUX,
        &[
            (&["in-trash.txt"], b"trashed"),
            (&["gone.txt"], b"removed behind"),
        ],
    );
    w.remote.client_delete(&["in-trash.txt"]);
    w.remote.backend_delete(&["gone.txt"]);
    run(&mut w, &mut e);
    assert_empty(&local_names(&w));
    assert!(!kept_by_the_engine(&w, b"trashed"));
    assert!(!kept_by_the_engine(&w, b"removed behind"));
    assert_nothing_lost(&w, &[b"trashed"]);
}

/// R37: a restore from the trash is an upsert of the same id. The node
/// that held it holds it again (the file is neither taken off the disk
/// nor fetched anew), and it is no longer "in the trash"; removed behind
/// Hearth's back afterwards, the copy is taken off the disk as any removal
/// Hearth made on its own storage (R55).
#[test]
fn r37_a_restored_entry_is_held_again_and_no_longer_in_the_trash() {
    let (mut w, mut e) = synced(301, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let id = w.remote.id_at(&["a.txt"]).expect("there");
    w.remote.client_delete(&["a.txt"]);
    w.remote.client_restore(&id);
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    assert_eq!(count(&w, before, "read"), 0, "not fetched anew");
    assert_eq!(
        local_names(&w),
        vec!["a.txt".to_owned()],
        "not taken off the disk"
    );
    assert_converged(&w, &e);
    // Trashed, restored, then removed behind Hearth's back: taken off the
    // disk, nothing in the computer's trash.
    w.remote.client_delete(&["a.txt"]);
    w.remote.client_restore(&id);
    w.remote.backend_delete(&["a.txt"]);
    run(&mut w, &mut e);
    assert_empty(&local_names(&w));
}

// ----- the simulator's engine findings -----

/// E1 (docs/sim-findings.md): Hearth holds `A.txt` and `a.txt`; a
/// case-insensitive device holds one and lists the other as a name clash.
/// When the held one leaves Hearth the clash is over: the other arrives
/// and the listing goes, at once and not at the hourly retry.
#[test]
fn e1_a_case_clash_ends_when_the_other_name_leaves_hearth() {
    let (mut w, mut e) = setup(310, VolumeRules::WINDOWS);
    w.remote.client_write(&["A.txt"], b"upper");
    w.remote.client_write(&["a.txt"], b"lower");
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![ProblemKind::NameClash]);
    let on_disk = local_names(&w);
    assert_eq!(on_disk.len(), 1);
    let other = if on_disk[0] == "A.txt" {
        "a.txt"
    } else {
        "A.txt"
    };
    w.remote.client_delete(&[on_disk[0].as_str()]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![], "{:#?}", obs(&e).problems);
    assert_eq!(local_names(&w), vec![other.to_owned()]);
    assert_converged(&w, &e);
}

/// E5: a file moved on Hearth out of a share into home keeps its id; the
/// feeds say `gone moved` in the share and an upsert in home (contract
/// 6.6 rule 4). The device follows the move by a rename: nothing is
/// created or deleted on Hearth, and the move is not undone.
#[test]
fn e5_a_move_on_hearth_out_of_a_share_into_home_is_followed() {
    let (mut w, mut e) = with_share(311, VolumeRules::LINUX);
    w.remote.client_write(&["Team", "f"], b"content");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.client_move(&["Team", "f"], &["g"]);
    let before = w.remote.log.len();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let busy = w.remote.busy_requests_since(before);
    assert!(
        busy.iter().all(|r| r == "changes" || r == "tree"),
        "the move is followed on disk, nothing is written to Hearth: {busy:?}"
    );
    assert_eq!(local_names(&w), vec!["g".to_owned()]);
    assert_eq!(remote_names(&w), vec!["g".to_owned()]);
    assert_converged(&w, &e);
    // And back into the share, inside a folder.
    w.remote.client_mkdir(&["dir"]);
    w.remote.client_move(&["g"], &["dir", "g"]);
    w.remote.client_move(&["dir"], &["Team", "dir"]);
    let before = w.remote.log.len();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "create_file") + count(&w, before, "delete_file"),
        0
    );
    assert_eq!(local_names(&w), vec!["Team/dir/g".to_owned()]);
    assert_converged(&w, &e);
}

/// E5's other direction stays what it was: a move made on the device into
/// another mount's folder is a copy there and a delete here (plan 4.3).
#[test]
fn e5_a_move_on_the_device_into_a_share_is_still_a_copy_and_a_delete() {
    let (mut w, mut e) = with_share(312, VolumeRules::LINUX);
    w.remote.client_write(&["f"], b"content");
    settle(&mut w, &mut e);
    w.fs.rename(&["f"], &["Team", "f"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(remote_names(&w), vec!["Team/f".to_owned()]);
    assert_converged(&w, &e);
}

/// E6: a share that leaves is listed once, `no_longer_shared`, at its
/// folder, and not item by item; its folder stays as it is. When the same
/// share comes back it comes from Hearth, and the old folder, the file made
/// meanwhile included, is set aside whole and listed there (E144).
#[test]
fn e6_a_share_that_leaves_and_returns_is_synced_again() {
    let (mut w, mut e) = with_share(313, VolumeRules::LINUX);
    w.remote.client_write(&["Team", "f"], b"shared");
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "new"], b"made here");
    w.remote.mount_mut("share:1").listed = false;
    let before = w.remote.log.len();
    run(&mut w, &mut e);
    let o = obs(&e);
    assert_eq!(o.problems.len(), 1, "{:#?}", o.problems);
    assert_eq!(o.problems[0].kind, ProblemKind::MountGone);
    assert!(o.problems[0].reason.starts_with("no_longer_shared"));
    assert_eq!(o.problems[0].path, "Team");
    assert_eq!(
        count(&w, before, "create_file"),
        0,
        "nothing in it is uploaded anywhere"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "f"]).as_deref(),
        Some(&b"shared"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "new"]).as_deref(),
        Some(&b"made here"[..])
    );
    assert_empty(&o.recovered);
    // The listing survives the slow timer's retry and a restart.
    w.clock.advance(3601 * 1_000_000_000);
    settle(&mut w, &mut e);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![ProblemKind::MountGone]);
    // Back.
    w.remote.mount_mut("share:1").listed = true;
    run(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![ProblemKind::Recovered]);
    assert_converged(&w, &e);
    assert!(w.remote.read_path(&["Team", "new"]).is_none());
    assert_nothing_lost(&w, &[b"shared", b"made here"]);
}

/// E7: two names on Hearth that this volume's rules fold to one (`ẞ` and
/// `ß`; a final and a medial sigma) arrive together. One is placed; the
/// other is listed as a name clash. The engine never plans both for one
/// name, also where the disk itself would have held both (the key is the
/// engine's estimate of the volume, R7), so the store is never asked to
/// hold one key twice.
#[test]
fn e7_two_names_on_hearth_that_fold_to_one_here_list_a_clash() {
    for (a, b) in [("Straße", "STRAẞE"), ("Σοφίας", "σοφίασ")] {
        // A disk that keeps names as bytes, under an engine told the
        // volume folds case: the disk refuses nothing the engine tries.
        let mut w = World::new(314, VolumeRules::LINUX);
        let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::MACOS)).expect("ok");
        w.remote.client_write(&["d1", a], b"one");
        w.remote.client_write(&["d1", b], b"two");
        for _ in 0..BOUND {
            let downloads = obs(&e)
                .ops
                .iter()
                .filter(|o| o.kind == OpKind::Download)
                .count();
            assert!(downloads <= 1, "{a}/{b}: both planned for one name");
            match e.step(&mut w.env()) {
                Ok(StepOutcome::Worked) => {}
                Ok(_) => break,
                Err(err) => panic!("{a}/{b}: the engine stopped: {err}"),
            }
        }
        settle(&mut w, &mut e);
        assert_eq!(local_names(&w).len(), 1, "{a}/{b}");
        assert_eq!(kinds(&e), vec![ProblemKind::NameClash], "{a}/{b}");
        assert_empty(&check_consistency(e.store()).expect("ok"));
    }
}

/// E8: a device offline makes a file; its upload fails and backs off;
/// then its clock is set back two hours and the network returns. The
/// retry does not wait for a time that now lies hours ahead.
#[test]
fn e8_a_clock_set_back_does_not_strand_what_backs_off() {
    let (mut w, mut e) = with_share(315, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    for _ in 0..10_000 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    w.fs.write(&["Team", "n1.pdf"], b"made offline");
    e.notify(Event::WatcherOverflow);
    for _ in 0..200 {
        if obs(&e).ops.iter().any(|o| o.attempt >= 4) {
            break;
        }
        if let StepOutcome::Idle { wake_at: Some(t) } = e.step(&mut w.env()).expect("ok") {
            let _ = e.wait_remote(&mut w.env(), 0).expect("ok");
            w.clock.set(t.max(w.clock.now_ns()));
        }
    }
    assert!(
        obs(&e).ops.iter().any(|o| o.next_try.is_some()),
        "the upload backs off"
    );
    w.clock.set(w.clock.now_ns() - 7200 * 1_000_000_000);
    w.remote.faults.clear();
    // No event tells the engine: its own timers must not be stranded.
    let mut steps = 0;
    while !w.remote.files().contains_key("Team/n1.pdf") {
        steps += 1;
        assert!(steps < 500, "never uploaded");
        if let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("ok") {
            let t = wake_at.expect("a timer");
            assert!(
                t - w.clock.now_ns() <= 301 * 1_000_000_000,
                "a retry more than the longest backoff ahead: {} s",
                (t - w.clock.now_ns()) / 1_000_000_000
            );
            let _ = e.wait_remote(&mut w.env(), 0).expect("ok");
            w.clock.set(t.max(w.clock.now_ns()));
        }
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// E8, the other half: when the host reports that the network is back,
/// what backs off is tried at once.
#[test]
fn e8_a_network_change_retries_what_backs_off_now() {
    let (mut w, mut e) = synced(316, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    for _ in 0..50 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    w.fs.write(&["b.txt"], b"b");
    e.notify(Event::WatcherOverflow);
    for _ in 0..100 {
        if obs(&e).ops.iter().any(|o| o.attempt >= 3) {
            break;
        }
        if let StepOutcome::Idle { wake_at: Some(t) } = e.step(&mut w.env()).expect("ok") {
            w.clock.set(t.max(w.clock.now_ns()));
        }
    }
    assert!(obs(&e).ops.iter().any(|o| o.next_try.is_some()));
    w.remote.faults.clear();
    let at = w.clock.now_ns();
    e.notify(Event::NetworkChanged);
    while matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {}
    assert_eq!(w.clock.now_ns(), at, "no waiting for a timer");
    assert_eq!(w.remote.read_path(&["b.txt"]).as_deref(), Some(&b"b"[..]));
}

// ----- found while following R24 -----

/// A step that fails after it reached and recorded a further durable
/// point is failed from that point, not from the one it began with.
/// Found by the R24 tests above (a download whose check the disk refused
/// was put back before its swap, and its retry would have taken the
/// replaced file for its own leftover); the same fault could leave an
/// item under a temporary name when the second half of a case-only
/// rename failed. Here: Hearth renames `a.txt` to `A.txt`, a volume that
/// folds case does it through a temp name, and the disk refuses the
/// second rename once.
#[test]
fn regression_a_failed_step_is_failed_from_the_point_it_reached() {
    let renames = |w: &World| {
        w.fs.calls
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == "rename_noreplace")
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    let scene = || {
        let (mut w, mut e) = synced(330, VolumeRules::WINDOWS, &[(&["a.txt"], b"a")]);
        w.remote.client_move(&["a.txt"], &["A.txt"]);
        e.notify(Event::RemoteHint);
        (w, e)
    };
    // The index of the second rename of the two, from a run without
    // faults.
    let (mut w, mut e) = scene();
    let before = renames(&w).len();
    settle(&mut w, &mut e);
    let all = renames(&w);
    assert_eq!(all.len(), before + 2, "a rename through a temp name");
    let second = all[before + 1];

    let (mut w, mut e) = scene();
    w.fs.fail_at = Some((second, crate::fs::FsError::Io("refused once".into())));
    settle(&mut w, &mut e);
    assert!(w.fs.fail_at.is_none(), "the fault was met");
    assert_eq!(local_names(&w), vec!["A.txt".to_owned()]);
    assert!(
        w.fs.files()
            .iter()
            .all(|f| !f.path.display().ends_with(".hearthtmp")),
        "nothing is left under a temporary name"
    );
    assert_converged(&w, &e);
}

// ----- found by the first runs of the real client -----

/// Delivers watcher hints for folders, by path, and runs to idle. No full
/// scan is asked for: only what the hints lead to is read.
fn hinted(w: &mut World, e: &mut Engine<MemStore>, folders: &[&[&str]]) {
    for f in folders {
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(f)));
    }
    settle(w, e);
}

/// Found by the first end-to-end runs of the real client: files made or
/// changed inside a folder shortly after that folder was renamed stayed
/// unsynced until the six-hour scan. The watcher's hint named the folder
/// by its new path, which the tree did not know yet; it fell on the
/// folder above, whose scan found the renamed folder and did not look
/// inside it. Whatever order the hints come in, what changed inside is
/// read.
#[test]
fn regression_a_hint_for_a_folder_just_renamed_is_not_lost() {
    let orders: [&[&[&str]]; 3] = [&[&["e"]], &[&[], &["e"]], &[&["e"], &[]]];
    for hints in orders {
        let (mut w, mut e) = synced(340, VolumeRules::LINUX, &[(&["d", "f"], b"f")]);
        w.fs.rename(&["d"], &["e"]);
        w.fs.write(&["e", "g"], b"made after the rename");
        w.fs.write(&["e", "f"], b"changed after the rename");
        hinted(&mut w, &mut e, hints);
        assert_eq!(
            remote_names(&w),
            vec!["e/f".to_owned(), "e/g".to_owned()],
            "hints {hints:?}"
        );
        assert_converged(&w, &e);
    }
}

/// The same for a folder moved to another folder, with the change deep
/// inside it and the hint for that deep folder alone.
#[test]
fn regression_a_hint_below_a_folder_just_moved_is_not_lost() {
    let (mut w, mut e) = synced(
        341,
        VolumeRules::LINUX,
        &[(&["p1", "d", "sub", "f"], b"f"), (&["p2", "keep"], b"k")],
    );
    w.fs.rename(&["p1", "d"], &["p2", "d"]);
    w.fs.write(&["p2", "d", "sub", "g"], b"made after the move");
    let before = w.remote.log.len();
    hinted(&mut w, &mut e, &[&["p2", "d", "sub"]]);
    assert_eq!(
        remote_names(&w),
        vec![
            "p2/d/sub/f".to_owned(),
            "p2/d/sub/g".to_owned(),
            "p2/keep".to_owned()
        ]
    );
    assert_eq!(
        count(&w, before, "move"),
        1,
        "the folder's move is one request"
    );
    assert_converged(&w, &e);
}

/// And for two folders that swap names, with a change inside one and
/// the hint for that one alone. The folder at a hinted path is checked to
/// be the folder the tree has there before it is read; here it is not, so
/// the folder above is read and finds both where they are. Without that,
/// the files of the one were taken for deleted and deleted on Hearth.
///
/// The two names are then swapped on Hearth too (R53): one folder steps
/// aside under a transient name there, the other takes its name, and the
/// first moves on. Before R53 the two were listed and left swapped.
#[test]
fn regression_a_hint_in_one_of_two_folders_that_swapped_names_is_not_lost() {
    let (mut w, mut e) = synced(
        342,
        VolumeRules::LINUX,
        &[(&["x", "in-x"], b"x"), (&["y", "in-y"], b"y")],
    );
    w.fs.rename(&["x"], &["t"]);
    w.fs.rename(&["y"], &["x"]);
    w.fs.rename(&["t"], &["y"]);
    w.fs.write(&["y", "new"], b"made after the swap");
    let before = w.remote.log.len();
    hinted(&mut w, &mut e, &[&["y"]]);
    assert_eq!(
        count(&w, before, "delete_file") + count(&w, before, "delete_folder"),
        0,
        "nothing is taken for deleted"
    );
    // The disk is as the person left it, and Hearth is the same.
    assert_eq!(
        local_names(&w),
        vec!["x/in-y".to_owned(), "y/in-x".to_owned(), "y/new".to_owned()]
    );
    assert_eq!(w.fs.user_files(), w.remote.files());
    // Moved by identity: the entries are the ones they were.
    assert_eq!(
        count(&w, before, "create_file"),
        1,
        "only the new file is sent"
    );
    assert_eq!(count(&w, before, "move"), 3, "aside, across, back");
    assert!(obs(&e).problems.is_empty(), "{:?}", obs(&e).problems);
    assert_empty(&obs(&e).recovered);
}

// ----- R27: what a refusal's entry may be used for -----

/// R27 (rename-then-edit): the web renames a file and the device edits it
/// before reading the feed. One 412, whose entry is applied; the content
/// on Hearth is still the device's base, so the edit goes up under the
/// new etag, and the file takes Hearth's new name. No conflict copy.
#[test]
fn r27_an_edit_refused_for_a_rename_goes_up_under_the_new_etag() {
    let (mut w, mut e) = synced(350, VolumeRules::LINUX, &[(&["a.txt"], b"base")]);
    w.remote.client_move(&["a.txt"], &["b.txt"]);
    w.fs.write(&["a.txt"], b"edited here");
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "replace_content"),
        2,
        "one refused, one under the new etag: {:?}",
        &w.remote.log[before..]
    );
    assert_eq!(remote_names(&w), vec!["b.txt".to_owned()]);
    assert_eq!(
        w.remote.read_path(&["b.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_empty(&conflict_copies(&w));
    assert_converged(&w, &e);
}

/// R27, the other half: refused because the content on Hearth is no
/// longer the device's base, the write is never sent again with the
/// refusal's etag. Hearth's content keeps the name and the device's edit
/// becomes a conflict copy (3.5, cell A).
#[test]
fn r27_an_edit_refused_for_another_content_is_never_sent_again() {
    let (mut w, mut e) = synced(351, VolumeRules::LINUX, &[(&["a.txt"], b"base")]);
    w.remote.client_write(&["a.txt"], b"edited on Hearth");
    w.fs.write(&["a.txt"], b"edited here");
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(
        count(&w, before, "replace_content"),
        1,
        "{:?}",
        &w.remote.log[before..]
    );
    assert_eq!(
        w.remote.read_path(&["a.txt"]).as_deref(),
        Some(&b"edited on Hearth"[..])
    );
    assert_eq!(conflict_copies(&w).len(), 1);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"base", b"edited here", b"edited on Hearth"]);
}

/// The same at depth: the hint that matters names a folder two or three
/// levels below anything the tree knows under that name, and comes
/// before or after the hint for the folder above the renamed one. For a
/// rename, a move to another folder, and a move whose new parent is then
/// renamed as well.
#[test]
fn regression_a_hint_deep_below_a_renamed_or_moved_folder_is_not_lost() {
    // (what is done on disk after the sync, the deep folder as it is then)
    type Act = fn(&mut World);
    let cases: [(&str, Act, &[&'static str]); 3] = [
        (
            "rename",
            |w| w.fs.rename(&["t2"], &["t2r"]),
            &["t2r", "sub", "deep"],
        ),
        (
            "move",
            |w| w.fs.rename(&["t2"], &["t4", "t3m"]),
            &["t4", "t3m", "sub", "deep"],
        ),
        (
            "move, then the parent renamed",
            |w| {
                w.fs.rename(&["t2"], &["t4", "t3m"]);
                w.fs.rename(&["t4"], &["t5"]);
            },
            &["t5", "t3m", "sub", "deep"],
        ),
    ];
    for (what, act, deep) in cases {
        for depth in [2usize, 3] {
            for parent_first in [true, false] {
                let (mut w, mut e) = synced(
                    343,
                    VolumeRules::LINUX,
                    &[
                        (&["t2", "sub", "old"], b"old"),
                        (&["t2", "sub", "deep", "old"], b"old, deeper"),
                        (&["t4", "keep"], b"k"),
                    ],
                );
                act(&mut w);
                // The folder the changes are in: `sub` (two levels below
                // the renamed folder's parent) or `sub/deep` (three).
                let dir = &deep[..deep.len() - (3 - depth)];
                let at = |name: &'static str| -> Vec<&'static str> {
                    let mut p = dir.to_vec();
                    p.push(name);
                    p
                };
                w.fs.write(&at("new"), b"made after");
                w.fs.write(&at("old"), b"changed after");
                // What the watcher tells: the folder above the renamed
                // one, and the folder the changes are in, as they are on
                // disk now, in either order.
                let above: &[&str] = &deep[..deep.len() - 3];
                let hints: [&[&str]; 2] = if parent_first {
                    [above, dir]
                } else {
                    [dir, above]
                };
                hinted(&mut w, &mut e, &hints);
                let tag = format!("{what}, depth {depth}, parent first {parent_first}");
                assert_eq!(
                    w.remote.read_path(&at("new")).as_deref(),
                    Some(&b"made after"[..]),
                    "{tag}"
                );
                assert_eq!(
                    w.remote.read_path(&at("old")).as_deref(),
                    Some(&b"changed after"[..]),
                    "{tag}"
                );
                assert_eq!(w.fs.user_files(), w.remote.files(), "{tag}");
            }
        }
    }
}

// ----- found by the kill stage of the real client's end-to-end runs -----

/// Found by the end-to-end kill stage: folders the device made and
/// removed moments later ended listed as stuck, still on Hearth. The
/// folder's delete in one request is conditional on "nothing below
/// changed since my cursor", and the device's own creation of the folder
/// is above its cursor until it reads the feed; the refusal was
/// remembered for good, and an empty folder then had nothing to delete
/// child by child. After such a refusal the feed is read and the delete
/// planned again.
#[test]
fn regression_a_folder_made_and_removed_before_the_feed_is_read_leaves_hearth() {
    let (mut w, mut e) = synced(360, VolumeRules::LINUX, &[(&["keep.txt"], b"k")]);
    w.fs.mkdir_all(&["d", "sub"]);
    w.fs.mkdir_all(&["empty"]);
    e.notify(Event::WatcherOverflow);
    // The folders go up; the device does not get to read the feed before
    // the person removes them again.
    while count(&w, 0, "make_folder") < 3 || !obs(&e).ops.is_empty() {
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    w.fs.remove(&["d"]);
    w.fs.remove(&["empty"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.id_at(&["d"]).is_none(), "removed on Hearth");
    assert!(w.remote.id_at(&["empty"]).is_none(), "removed on Hearth");
    assert_eq!(kinds(&e), vec![], "{:#?}", obs(&e).problems);
    assert_converged(&w, &e);
}

/// Beside the one above: a folder the person deleted here while Hearth
/// made a file in it. Once the feed is read the new entry is known,
/// survives, and keeps its folder, which comes back on the device; the
/// deleted file is deleted. This passes by the child-by-child path whether
/// or not a refused folder delete is planned again (review note 42, the
/// mutation check), so it is named for what it shows; the replan after a
/// refusal is the test above.
#[test]
fn regression_a_folder_deleted_here_keeps_what_hearth_made_in_it_meanwhile() {
    let (mut w, mut e) = synced(361, VolumeRules::LINUX, &[(&["d", "a.txt"], b"a")]);
    w.remote
        .client_write(&["d", "new.txt"], b"made on Hearth meanwhile");
    w.fs.remove(&["d"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["d", "new.txt"]).as_deref(),
        Some(&b"made on Hearth meanwhile"[..])
    );
    assert!(w.remote.files().contains_key("d/new.txt"));
    assert!(
        !w.remote.files().contains_key("d/a.txt"),
        "the deleted file is deleted"
    );
    assert_eq!(kinds(&e), vec![]);
    assert_converged(&w, &e);
}

/// Found by the same stage: a file only this device ever wrote ended as
/// a conflict copy of itself. Its creation reached Hearth, the answer
/// was lost (or the process killed), and the file was edited before the
/// device heard of its own upload; with no base, Hearth's copy and the
/// edit looked like two unrelated versions. An entry at the place with
/// exactly the hash that was sent is the device's own upload: it becomes
/// the base and the edit goes up as an edit. With and without a restart
/// in between, for a new file and for a replaced one.
#[test]
fn regression_an_edit_after_an_upload_whose_answer_was_lost_is_a_plain_edit() {
    for restart in [false, true] {
        for replace in [false, true] {
            let tag = format!("restart {restart}, replace {replace}");
            let (mut w, mut e) = synced(362, VolumeRules::LINUX, &[(&["old.txt"], b"v0")]);
            let (name, request) = if replace {
                ("old.txt", "replace_content")
            } else {
                ("new.txt", "create_file")
            };
            w.fs.write(&[name], b"first content");
            w.remote.faults.push_back(Fault::LostAfter);
            e.notify(Event::WatcherOverflow);
            let before = w.remote.log.len();
            while count(&w, before, request) == 0 {
                assert_eq!(
                    e.step(&mut w.env()).expect("ok"),
                    StepOutcome::Worked,
                    "{tag}"
                );
            }
            assert_eq!(
                w.remote.read_path(&[name]).as_deref(),
                Some(&b"first content"[..]),
                "{tag}: it did reach Hearth"
            );
            if restart {
                e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
            }
            w.fs.write(&[name], b"edited before hearing of it");
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            assert!(
                conflict_copies(&w).is_empty(),
                "{tag}: {:?}",
                local_names(&w)
            );
            assert_eq!(
                w.remote.read_path(&[name]).as_deref(),
                Some(&b"edited before hearing of it"[..]),
                "{tag}"
            );
            assert_eq!(
                count(&w, before, "create_file"),
                usize::from(!replace),
                "{tag}"
            );
            assert!(e.conflict_copies().expect("ok").is_empty(), "{tag}");
            assert_converged(&w, &e);
            assert_nothing_lost(
                &w,
                &[b"v0", b"first content", b"edited before hearing of it"],
            );
        }
    }
}

/// And when what Hearth holds at the place is not what this device sent
/// (somebody else made a file of that name), nothing is assumed: two
/// versions, one conflict copy.
#[test]
fn regression_an_upload_never_sent_is_not_taken_for_ones_own() {
    let (mut w, mut e) = synced(363, VolumeRules::LINUX, &[(&["old.txt"], b"v0")]);
    w.fs.write(&["new.txt"], b"first content");
    w.remote.faults.push_back(Fault::LostBefore);
    e.notify(Event::WatcherOverflow);
    while count(&w, 0, "create_file") == 0 {
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    w.remote.client_write(&["new.txt"], b"somebody else's");
    w.fs.write(&["new.txt"], b"edited here");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["new.txt"]).as_deref(),
        Some(&b"somebody else's"[..])
    );
    assert_eq!(conflict_copies(&w).len(), 1);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"somebody else's", b"edited here"]);
}

/// R47 window-busy: two downloads, the second replacing an unsynced file
/// while the first, a file of several ranges, is still in flight. While
/// the replaced edit is under its temporary name (the first call of its
/// check refused) no wait is opened and no request at all goes out, the
/// first download's included: the engine closes the window before
/// anything else goes on (stricter than R47 asks, which allows other
/// operations' requests). Then both downloads complete.
#[test]
fn r47_window_busy() {
    let seed = 471;
    let range = World::config(VolumeRules::LINUX).range_size;
    let big = vec![7u8; usize::try_from(range * 3).expect("small")];
    let busy = |seed| {
        // `big.bin` is new to the device, so its download ends in a rename
        // and the one exchange of the run is `f.txt`'s.
        let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["f.txt"], b"base")]);
        w.remote.client_write(&["big.bin"], &big);
        w.remote.client_write(&["f.txt"], b"edited on Hearth");
        w.fs.write(&["f.txt"], b"local edit");
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        (w, e)
    };
    // Where the swap falls, by a dry run of the same seed.
    let at = {
        let (mut w, mut e) = busy(seed);
        let mut found = None;
        for _ in 0..BOUND {
            if let Some(i) = w.fs.calls.iter().position(|c| *c == "exchange") {
                found = Some(i);
                break;
            }
            let _ = e.step(&mut w.env()).expect("ok");
        }
        found.expect("a swap")
    };
    let (mut w, mut e) = busy(seed);
    w.fs.fail_at = Some((at + 1, crate::fs::FsError::Io("refused once".into())));
    while !w.fs.calls.contains(&"exchange") {
        assert_eq!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked);
    }
    assert!(w.fs.fail_at.is_none() && !edit_visible(&w), "in the window");
    let big_in_flight = obs(&e)
        .ops
        .iter()
        .any(|o| o.kind == OpKind::Download && o.state != "Verified" && o.state != "Swapping");
    assert!(
        big_in_flight,
        "the first download is in flight: {:#?}",
        obs(&e).ops
    );
    let before = w.remote.log.len();
    for _ in 0..200 {
        if edit_at_copy_name(&w) {
            break;
        }
        match e.step(&mut w.env()).expect("ok") {
            StepOutcome::Idle { wake_at: Some(t) } => {
                assert_eq!(
                    e.wait_remote(&mut w.env(), 0).expect("ok"),
                    WaitOutcome::NotAsked
                );
                w.clock.set(t);
            }
            StepOutcome::Idle { wake_at: None } => panic!("idle with nothing to wake it"),
            _ => {}
        }
    }
    assert!(edit_at_copy_name(&w), "the conflict copy is made");
    assert!(
        w.remote.log[before..].is_empty(),
        "{:?}",
        &w.remote.log[before..]
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["big.bin"]).as_deref(), Some(&big[..]));
    assert_nothing_lost(&w, &[b"base", b"local edit", b"edited on Hearth"]);
}

/// E44 from the simulator (quick 73, 85): after a lost database, a share
/// leaves after the engine has read the mounts but before it has read the
/// share's folder. The listing `no_longer_shared` is never shown at a path
/// the folder does not have (it was, for a step, at the sync root's ""):
/// it appears at `Team` once the folder is read, and only then.
#[test]
fn e44_a_share_that_leaves_before_its_folder_is_read_is_listed_at_its_folder() {
    let (mut w, mut e) = with_share(4401, VolumeRules::LINUX);
    w.remote.client_write(&["Team", "f"], b"shared");
    settle(&mut w, &mut e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    // Step until the share is known as a mount, before its folder is read.
    for _ in 0..BOUND {
        if obs(&e).mounts.iter().any(|m| m.id.0 == "share:1") {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    w.remote.mount_mut("share:1").listed = false;
    e.notify(Event::RemoteHint);
    let mut listed_at = Vec::new();
    for _ in 0..BOUND {
        let out = e.step(&mut w.env()).expect("no store failure");
        for p in obs(&e).problems {
            assert_ne!(p.path, "", "listed at no place: {p:?}");
            listed_at.push(p.path);
        }
        if let crate::engine::StepOutcome::Idle { .. } = out {
            e.wait_remote(&mut w.env(), 0).expect("ok");
            if matches!(
                e.step(&mut w.env()).expect("ok"),
                crate::engine::StepOutcome::Idle { .. }
            ) {
                break;
            }
        }
    }
    settle(&mut w, &mut e);
    assert_eq!(kinds(&e), vec![ProblemKind::MountGone]);
    assert_eq!(obs(&e).problems[0].path, "Team");
    assert!(listed_at.iter().all(|p| p == "Team"), "{listed_at:?}");
    assert_eq!(
        w.fs.read_file(&["Team", "f"]).as_deref(),
        Some(&b"shared"[..])
    );
}

/// E46 from the simulator (quick 172): Hearth renames a folder from an
/// ignored name (`Thumbs.db`) to an ordinary one. Out of the ignore rules
/// it is an ordinary folder (R21), and so is what it holds: both come
/// down. They did not: the folder's children, left out of the planner
/// while under the ignored name, were never planned again.
#[test]
fn e46_a_folder_renamed_on_hearth_out_of_an_ignored_name_comes_down_with_its_contents() {
    let (mut w, mut e) = setup(4601, VolumeRules::LINUX);
    w.remote.client_mkdir(&["Thumbs.db"]);
    w.remote.client_write(&["Thumbs.db", "Report.pdf"], b"c1");
    w.remote
        .client_write(&["Thumbs.db", "inner", "deep.txt"], b"c2");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["Thumbs.db"]), "ignored, never downloaded");
    w.remote.client_move(&["Thumbs.db"], &["Shown"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Shown", "Report.pdf"]).as_deref(),
        Some(&b"c1"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Shown", "inner", "deep.txt"]).as_deref(),
        Some(&b"c2"[..])
    );
    assert!(kinds(&e).is_empty(), "{:?}", kinds(&e));
    assert_converged(&w, &e);
}
