//! The simulator's faults E54 to E61 (sim-fix runs 11; docs/progress.md,
//! 2026-12-02), each fixed at its root, with its regressions here.
//!
//! E61 (the simulator's seed 7122, I1; the lead's widening of R52,
//! docs/decisions.md 2026-12-02): a `trashed` marker says the entry went to
//! Hearth's trash, not with which content. The feed gives an entry once, at
//! its latest change, so a replace on the web followed by its delete reaches
//! the device as the marker alone. On a mount that keeps no versions the
//! replaced content is then nowhere on Hearth, and the device's copy may be
//! the last one anywhere. So a `trashed` removal on such a mount goes to the
//! computer's trash, unless a current file on Hearth holds the very content
//! the device removes.

use super::*;
use crate::engine::Event;
use crate::store::Store;

/// The computer's trash, as (original path, bytes).
fn trashed(w: &World) -> Vec<(String, Vec<u8>)> {
    w.fs.trash
        .iter()
        .map(|t| (t.original.display(), t.bytes.clone()))
        .collect()
}

/// A synced device whose home mount keeps a trash and no versions, with
/// `files` synced.
fn trash_no_versions(seed: u64, files: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.home_mut().trash = true;
    w.remote.home_mut().versions = false;
    for (p, b) in files {
        w.remote.client_write(p, b);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The simulator's scene, on one device: the web replaces the file, which
/// keeps no version of the old content, then deletes it. Hearth's trash
/// holds only the new content; the device learns only `trashed`, and its
/// copy of the old content must go to the computer's trash, not away.
#[test]
fn e61_a_trashed_file_on_a_mount_without_versions_goes_to_the_computers_trash() {
    let (mut w, mut e) = trash_no_versions(6101, &[(&["n1"], b"c2")]);
    w.remote.client_write(&["n1"], b"c7");
    w.remote.client_delete(&["n1"]);
    assert!(
        !w.remote.keeps(&Hash::of(b"c2")),
        "Hearth kept nothing of c2"
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["n1"]));
    assert_eq!(trashed(&w), vec![("n1".to_string(), b"c2".to_vec())]);
    assert_nothing_lost(&w, &[b"c2", b"c7"]);
}

/// The same with no replace: the device cannot tell this case from the one
/// above, so its copy goes to the computer's trash as well (a second copy
/// of what Hearth's trash holds, the cost the ruling accepts).
#[test]
fn e61_a_plain_trash_on_a_mount_without_versions_also_goes_to_the_computers_trash() {
    let (mut w, mut e) = trash_no_versions(6102, &[(&["n1"], b"c2")]);
    w.remote.client_delete(&["n1"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(trashed(&w), vec![("n1".to_string(), b"c2".to_vec())]);
    assert_nothing_lost(&w, &[b"c2"]);
}

/// The device can show Hearth keeps the very content when a current file
/// of the mount holds it (the hash check): then the file is removed, not
/// trashed.
#[test]
fn e61_a_trashed_file_whose_content_a_current_file_holds_is_removed() {
    let (mut w, mut e) = trash_no_versions(6103, &[(&["n1"], b"c2"), (&["keep"], b"c2")]);
    w.remote.client_delete(&["n1"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["n1"]));
    assert_empty(&w.fs.trash);
    assert_nothing_lost(&w, &[b"c2"]);
}

/// On a mount with versions the marker suffices, as before: the replaced
/// content is a version of the trashed entry.
#[test]
fn e61_a_replaced_then_trashed_file_on_a_mount_with_versions_is_removed() {
    let (mut w, mut e) = synced(6104, VolumeRules::LINUX, &[(&["n1"], b"c2")]);
    w.remote.client_write(&["n1"], b"c7");
    w.remote.client_delete(&["n1"]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(!w.fs.exists(&["n1"]));
    assert_empty(&w.fs.trash);
    assert_nothing_lost(&w, &[b"c2", b"c7"]);
}

// ----- E59: removals after a confirmed mass replace -----

/// `n` files `d/fNNN.txt` synced on the home mount.
pub(super) fn many_in_d(seed: u64, n: usize) -> (World, Engine<MemStore>, Vec<String>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    let names: Vec<String> = (0..n).map(|i| format!("f{i:03}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e, names)
}

/// Runs until idle or paused for a mass change; the pause's view, if any.
pub(super) fn run_to_question(
    w: &mut World,
    e: &mut Engine<MemStore>,
) -> Option<crate::observe::MassChangeView> {
    match run_to_idle(e, w, BOUND).expect("ok") {
        Settled::Idle { .. } => None,
        Settled::Paused(crate::engine::PauseReason::MassChange(v)) => Some(v),
        other => panic!("{other:?}"),
    }
}

/// E59 (the simulator's quick seed 20119): sixty files replaced on the web
/// pause the device, the person approves, and they are downloaded. Later
/// the web removes fifty-five of those files: more than 50 and more than a
/// quarter of the mount, so the device must ask again before the first
/// removal. Before, the approval kept the sixty as counted items for good,
/// and the removals of the same files were never counted.
#[test]
fn e59_removals_after_a_confirmed_mass_replace_are_counted_afresh() {
    let (mut w, mut e, names) = many_in_d(5901, 80);
    for nm in &names[..60] {
        w.remote
            .client_write(&["d", nm.as_str()], b"replaced on the web");
    }
    let v = run_to_question(&mut w, &mut e).expect("the replace asks");
    assert!(v.items.iter().any(|i| i.count == 60), "{v:?}");
    e.approve_mass_change(v.token);
    assert!(run_to_question(&mut w, &mut e).is_none(), "approved once");
    assert_converged(&w, &e);
    for nm in &names[..55] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    let v = run_to_question(&mut w, &mut e).expect("R1: the removals ask");
    assert!(
        v.items.iter().any(|i| i.count == 55 && i.total == 80),
        "{v:?}"
    );
    assert_eq!(
        w.fs.user_files().len(),
        80,
        "nothing removed before the question"
    );
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 25);
}

/// What an approval carries is not asked about again while it is still to
/// be carried out: the approved downloads are dropped by a restart before
/// any runs, and planned again with no question (the reason the approval
/// carries its items at all); once they are done, a removal of the same
/// files counts afresh, as above.
#[test]
fn e59_an_approved_change_planned_again_after_a_restart_is_not_asked_again() {
    let (mut w, mut e, names) = many_in_d(5902, 80);
    for nm in &names[..60] {
        w.remote
            .client_write(&["d", nm.as_str()], b"replaced on the web");
    }
    let v = run_to_question(&mut w, &mut e).expect("the replace asks");
    e.approve_mass_change(v.token);
    // One step: the approving pass journals the plan; then a restart drops
    // every operation not begun.
    let _ = e.step(&mut w.env()).expect("ok");
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    assert!(
        run_to_question(&mut w, &mut e).is_none(),
        "the approved replace is not asked about again"
    );
    assert_converged(&w, &e);
    for nm in &names[..55] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    assert!(
        run_to_question(&mut w, &mut e).is_some(),
        "R1: the removals ask"
    );
}

/// The approved items carried in the store, as (node, kind). The store
/// reads an item by its node only, so every node id these scenes can have
/// given is asked (each gives under a hundred and fifty).
fn approved_items(e: &Engine<MemStore>) -> Vec<(crate::ids::NodeId, Option<crate::tree::OpKind>)> {
    let mut out = Vec::new();
    for m in e.store().mounts().expect("reads") {
        for side in [crate::observe::Side::Local, crate::observe::Side::Remote] {
            for n in 0..400 {
                let n = crate::ids::NodeId(n);
                if let Some(i) = e.store().mass_counted(&m.id, side, n).expect("reads")
                    && i.approved
                {
                    out.push((n, i.kind));
                }
            }
        }
    }
    out
}

/// Review 2026-12-04, finding 2: a folder deleted on the device, sixty
/// files in it, is one `DeleteRemoteFolder` counted by its files. Approved
/// and done, it leaves no approved item behind: an approval carries its
/// items only until the operation that covers them is done (the
/// invariant of `plan_pass.rs`). Before, only the folder's own node lost
/// its items, and the files' stayed approved until the count's quiet
/// period ended.
#[test]
fn e59_a_folder_delete_approved_and_done_leaves_no_approved_item() {
    let (mut w, mut e, _) = many_in_d(5903, 60);
    for i in 0..20 {
        w.remote
            .client_write(&[format!("k{i:02}.txt").as_str()], b"kept");
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.remove(&["d"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let v = run_to_question(&mut w, &mut e).expect("R1: the folder's files ask");
    e.approve_mass_change(v.token);
    assert!(run_to_question(&mut w, &mut e).is_none(), "approved once");
    assert_converged(&w, &e);
    assert!(
        w.remote.read_path(&["d", "f000.txt"]).is_none(),
        "the folder went"
    );
    assert_eq!(approved_items(&e), vec![], "no approval left behind");
}

/// The same for a file whose node outlives the folder's delete: the
/// person moved it out of the folder before deleting the folder, and the
/// device learns of the folder it went to only after the approval. The
/// delete takes its entry with the folder (Hearth's trash keeps it), and
/// the approval carries nothing for the file found again: it is the
/// person's new file where it is. (The scene passes too without
/// `Engine::op_done`'s removal for the entries a folder's delete took:
/// the file's own upload ends its items. That removal is for a node
/// still there when the delete ends with no operation of its own to
/// follow; no scene stages that yet.)
#[test]
fn e59_a_file_found_again_after_its_folders_approved_delete_carries_no_approval() {
    let (mut w, mut e, _) = many_in_d(5904, 60);
    for i in 0..20 {
        w.remote
            .client_write(&[format!("k{i:02}.txt").as_str()], b"kept");
    }
    w.remote.client_write(&["other", "o.txt"], b"o");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.fs.rename(&["d", "f000.txt"], &["other", "f000.txt"]);
    w.fs.remove(&["d"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::root()));
    let v = run_to_question(&mut w, &mut e).expect("R1: the folder's files ask");
    e.approve_mass_change(v.token);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "other",
    ])));
    assert!(run_to_question(&mut w, &mut e).is_none(), "approved once");
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["other", "f000.txt"]).as_deref(),
        Some(&b"f000.txt"[..]),
        "the moved file is on Hearth where the person put it"
    );
    assert!(
        w.remote.read_path(&["d", "f001.txt"]).is_none(),
        "the folder went"
    );
    assert_eq!(approved_items(&e), vec![], "no approval left behind");
}

// ----- E60: a file made in a denied folder -----

/// E60 (the simulator's generated seed 7097): the disk denies the engine
/// the synced folder `p0`; the person saves `p0/n1.pdf` in it, and the web
/// adds `n2.pdf` at the top. The permission comes back and the watcher
/// reports only the top folder. The folder `p0` must be read again and
/// `n1.pdf` sent: before, the web's file came down and `p0` was never read
/// again, so `n1.pdf` was neither on Hearth nor listed.
#[test]
fn e60_a_file_made_in_a_denied_folder_is_sent_after_a_web_change() {
    use crate::names::LocalPath;
    let (mut w, mut e) = setup(6001, VolumeRules::LINUX);
    w.remote.client_mkdir(&["p0"]);
    settle(&mut w, &mut e);
    w.fs.denied.push(LocalPath::from_strs(&["p0"]));
    w.fs.write(&["p0", "n1.pdf"], b"c2");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["p0"])));
    w.remote.client_write(&["n2.pdf"], b"c3");
    settle(&mut w, &mut e);
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["p0", "n1.pdf"]).as_deref(),
        Some(&b"c2"[..]),
        "{:#?}",
        e.observe()
    );
    assert_converged(&w, &e);
}

/// The same without the web's file. Both need the read of the top folder
/// to be a hint for the refused folder in it: neither went up before the
/// slow timer's turn in the test kit (the simulator's quiet point came
/// sooner with the web's file).
#[test]
fn e60_a_file_made_in_a_denied_folder_is_sent_with_no_web_change() {
    use crate::names::LocalPath;
    let (mut w, mut e) = setup(6002, VolumeRules::LINUX);
    w.remote.client_mkdir(&["p0"]);
    settle(&mut w, &mut e);
    w.fs.denied.push(LocalPath::from_strs(&["p0"]));
    w.fs.write(&["p0", "n1.pdf"], b"c2");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["p0"])));
    settle(&mut w, &mut e);
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["p0", "n1.pdf"]).as_deref(),
        Some(&b"c2"[..])
    );
    assert_converged(&w, &e);
}

// ----- E57: an upload of a file moved unseen -----

/// E57 (the simulator's generated seed 7140, I7): the person makes
/// `n2.md` and, while its upload is planned, moves it into the folder `p0`;
/// the watcher misses the move. The upload's step finds nothing at the
/// name. The engine must settle in bounded steps (the file is missing, not
/// yet confirmed gone, and waits for that time), and the move is found by
/// the next full scan, never planned again and dropped for ever. Before,
/// the upload was planned, dropped by the executor's missing guard, and
/// planned again, with no request and no time passing.
#[test]
fn e57_an_upload_of_a_file_moved_unseen_does_not_loop() {
    use crate::names::LocalPath;
    use crate::tree::OpKind;
    let (mut w, mut e) = setup(5701, VolumeRules::LINUX);
    w.remote.client_mkdir(&["p0"]);
    settle(&mut w, &mut e);
    w.fs.write(&["n2.md"], b"c4");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("ok")
        .iter()
        .any(|o| o.kind == OpKind::UploadNew || o.kind == OpKind::Upload)
    {
        let _ = e.step(&mut w.env()).expect("ok");
        steps += 1;
        assert!(steps < BOUND, "the upload is planned");
    }
    w.fs.rename(&["n2.md"], &["p0", "n2.md"]);
    settle(&mut w, &mut e);
    // The full scan's turn finds the file at its new place.
    w.clock.advance(25 * 3600 * 1_000_000_000);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["p0", "n2.md"]).as_deref(),
        Some(&b"c4"[..])
    );
    assert!(w.remote.read_path(&["n2.md"]).is_none());
    assert_converged(&w, &e);
}

// ----- E56: every mount's folder made again after a replaced root -----

/// E56 (the simulator's seed 20069): two shares, one read-only and one
/// writable, synced. The sync root is replaced by an empty folder with no
/// marker; the engine starts again, pauses for the root, and the person
/// confirms the folder found there as the new root (R5). Every mount's
/// folder is made again and its files come down, as home's do. Before,
/// the start's scan had noted the shares' folders as gone from the disk,
/// and that note outlived the confirmation, which forgets the old disk:
/// each share stayed listed `MountRootMissing` for good.
#[test]
fn e56_every_mounts_folder_is_made_again_after_a_replaced_root_is_confirmed() {
    use crate::engine::PauseReason;
    let (mut w, mut e) = setup(5601, VolumeRules::LINUX);
    w.remote.client_write(&["d2", "h.txt"], b"home");
    let ro = w
        .remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.mounts[ro].perms = 1;
    w.remote.client_write(&["Team", "f7.txt"], b"read only");
    w.remote
        .add_mount("share:2", "share", "home:8", "Club", "ada");
    w.remote.client_write(&["Club", "g.txt"], b"writable");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "f7.txt"]) && w.fs.exists(&["Club", "g.txt"]));
    w.fs = crate::testkit::FakeFs::new(VolumeRules::LINUX);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    e.confirm_replaced_root(&mut w.env()).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&e.observe().expect("ok").problems);
    assert_eq!(
        w.fs.read_file(&["Team", "f7.txt"]).as_deref(),
        Some(&b"read only"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Club", "g.txt"]).as_deref(),
        Some(&b"writable"[..])
    );
    assert_eq!(
        w.fs.read_file(&["d2", "h.txt"]).as_deref(),
        Some(&b"home"[..])
    );
}

/// E59 in the simulator's full seed (MQ12): the approved change is
/// overtaken before it is carried out. Sixty replaces are approved, and
/// before the downloads run the web removes fifty-five of those files: the
/// downloads are dropped and removals planned instead. A removal is not the
/// change approved, so each counts afresh and the device asks again. Before,
/// the approval carried the sixty until an operation of theirs was done,
/// which never came, and the removals went with no question.
#[test]
fn e59_a_removal_that_overtakes_an_approved_replace_is_counted_afresh() {
    let (mut w, mut e, names) = many_in_d(5903, 80);
    for nm in &names[..60] {
        w.remote
            .client_write(&["d", nm.as_str()], b"replaced on the web");
    }
    let v = run_to_question(&mut w, &mut e).expect("the replace asks");
    e.approve_mass_change(v.token);
    let _ = e.step(&mut w.env()).expect("ok");
    for nm in &names[..55] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    let v = run_to_question(&mut w, &mut e).expect("R1: the removals ask");
    assert!(v.items.iter().any(|i| i.count >= 51), "{v:?}");
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 25);
}

/// R1 counts files (the lead's ruling, 2026-12-02): a file replaced and then
/// removed within one count is one file. Forty files replaced and then the
/// same forty removed, with no approval between, never reach 50.
#[test]
fn e59_a_file_replaced_then_removed_in_one_count_is_one_file() {
    let (mut w, mut e, names) = many_in_d(5904, 80);
    for nm in &names[..40] {
        w.remote
            .client_write(&["d", nm.as_str()], b"replaced on the web");
    }
    assert!(run_to_question(&mut w, &mut e).is_none(), "40 of 80");
    for nm in &names[..40] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    assert!(run_to_question(&mut w, &mut e).is_none(), "still 40 files");
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 40);
}
// ----- E55: a mount's listings end when the mount leaves -----

/// E55 (the simulator's quick seed 20007): the person deletes a read-only
/// share's folder, and it is listed `MountRootMissing`; then the share
/// leaves Hearth. Nothing of the mount is on the disk or on Hearth for
/// this device any more, so nothing of it stays listed. Before, the
/// listing stayed at the settled point for good. A file of the share listed
/// for its own reason, and gone with the folder, goes with it.
#[test]
fn e55_a_shares_listing_ends_when_the_share_leaves() {
    use crate::names::LocalPath;
    let (mut w, mut e) = setup(5501, VolumeRules::LINUX);
    let i = w
        .remote
        .add_mount("share:1", "share", "home:9", "Club", "ada");
    w.remote.mounts[i].perms = 1;
    w.remote.client_write(&["Club", "a.txt"], b"a");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Club", "a.txt"]));
    w.fs.remove(&["Club"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let kinds: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .iter()
        .map(|p| p.kind)
        .collect();
    assert!(
        kinds.contains(&crate::tree::ProblemKind::MountRootMissing),
        "{kinds:?}"
    );
    w.remote.mount_mut("share:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
}

// ----- E54: a folder at an "ask" mount not allowed -----

/// An outside storage the mounts answer says to ask about, with a file.
fn ask_mount(r: &mut crate::testkit::FakeRemote) {
    let i = r.add_mount("ext:1", "remote", "ext:1", "Ext", "Maintainer");
    r.mounts[i].prompt = "ask".into();
    r.mounts[i].trash = false;
    r.mounts[i].versions = false;
    r.client_write(&["Ext", "on-hearth.txt"], b"on hearth");
}

/// The kinds listed, with their paths.
fn listed_kinds(e: &Engine<MemStore>) -> Vec<(crate::tree::ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// E54 (the simulator's quick seed 20040), first form: the person makes a
/// folder, with a file, at the place of an "ask" mount this device never
/// allowed. It is left alone and listed not synced (3.13), never `Stuck`.
#[test]
fn e54_a_folder_at_an_ask_mount_never_allowed_is_listed_not_selected() {
    use crate::names::LocalPath;
    use crate::tree::ProblemKind;
    let (mut w, mut e) = setup(5401, VolumeRules::LINUX);
    ask_mount(&mut w.remote);
    settle(&mut w, &mut e);
    w.fs.write(&["Ext", "mine.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    let l = listed_kinds(&e);
    assert!(
        l.iter().all(|(k, _)| *k == ProblemKind::NotSelected),
        "{l:?}"
    );
    assert!(l.iter().any(|(_, p)| p == "Ext"), "{l:?}");
    assert_eq!(
        w.fs.read_file(&["Ext", "mine.txt"]).as_deref(),
        Some(&b"mine"[..])
    );
    assert!(w.remote.read_path(&["Ext", "mine.txt"]).is_none());
}

/// E54, second form: the person allowed the mount and its folder was
/// made; then the database is lost, and with it the yes. The folder is
/// left alone and listed not synced, never `Stuck`, until the person
/// allows the mount again.
#[test]
fn e54_a_folder_at_an_ask_mount_whose_yes_was_lost_is_listed_not_selected() {
    use crate::tree::ProblemKind;
    let (mut w, mut e) = setup(5402, VolumeRules::LINUX);
    ask_mount(&mut w.remote);
    settle(&mut w, &mut e);
    e.select_mount(&crate::ids::MountId("ext:1".into()), true)
        .expect("ok");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Ext", "on-hearth.txt"]));
    drop(e);
    let store = new_store(&mut w);
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    let l = listed_kinds(&e);
    assert!(
        l.iter().all(|(k, _)| *k == ProblemKind::NotSelected),
        "{l:?}"
    );
    assert!(l.iter().any(|(_, p)| p == "Ext"), "{l:?}");
    assert!(w.fs.exists(&["Ext", "on-hearth.txt"]));
    e.select_mount(&crate::ids::MountId("ext:1".into()), true)
        .expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&e.observe().expect("ok").problems);
}

// ----- E10: a folder the web renames into an ignored name -----

/// E10 (the simulator's quick seeds 20195 and 20305): the web renames the
/// synced folder `d2` to a name this device ignores. For this device that
/// is a delete on Hearth (R21 part 2): its copy leaves by the ordinary
/// rows, and the folder under the ignored name is never touched. Before,
/// `d2` stayed with its file, listed `Stuck` for good.
#[test]
fn e10_a_folder_the_web_renames_into_an_ignored_name_leaves_the_device() {
    let (mut w, mut e) = synced(1001, VolumeRules::LINUX, &[(&["d2", "f8.txt"], b"c5")]);
    w.remote.client_move(&["d2"], &[".~lock.report.odt#"]);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("ok").problems);
    assert!(!w.fs.exists(&["d2"]), "{:?}", w.fs.user_files());
    assert!(!w.fs.exists(&[".~lock.report.odt#"]));
    assert_eq!(
        w.remote
            .read_path(&[".~lock.report.odt#", "f8.txt"])
            .as_deref(),
        Some(&b"c5"[..]),
        "never touched on Hearth"
    );
    assert_nothing_lost(&w, &[b"c5"]);
}

/// E10 with an edit on the device not yet sent: the edit wins and goes up
/// as a new file under its old place (`d2/f8.txt`); the folder's other,
/// unchanged file leaves the device; nothing under the ignored name is
/// touched.
#[test]
fn e10_an_edit_in_a_folder_renamed_into_an_ignored_name_goes_up_at_its_old_place() {
    let (mut w, mut e) = synced(
        1002,
        VolumeRules::LINUX,
        &[(&["d2", "f8.txt"], b"c5"), (&["d2", "g.txt"], b"g")],
    );
    w.remote.client_move(&["d2"], &[".~lock.report.odt#"]);
    // The edit is on the disk when the rename arrives, the watcher's word
    // of it not yet read: the removal's examination finds it (I2), and
    // row B sends it up as new under its old place. (An edit sent before
    // the device learns of the rename goes to the entry wherever the web
    // put it, as for any move on the web.)
    w.fs.write(&["d2", "f8.txt"], b"edited here");
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("ok").problems);
    assert_eq!(
        w.remote.read_path(&["d2", "f8.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_eq!(
        w.remote
            .read_path(&[".~lock.report.odt#", "f8.txt"])
            .as_deref(),
        Some(&b"c5"[..])
    );
    assert_eq!(
        w.remote
            .read_path(&[".~lock.report.odt#", "g.txt"])
            .as_deref(),
        Some(&b"g"[..])
    );
    assert!(!w.fs.exists(&["d2", "g.txt"]));
    assert_eq!(
        w.fs.read_file(&["d2", "f8.txt"]).as_deref(),
        Some(&b"edited here"[..])
    );
    assert_nothing_lost(&w, &[b"c5", b"g", b"edited here"]);
}
