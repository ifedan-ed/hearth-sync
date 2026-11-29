//! The guards against catastrophe (docs/sync.md 3.11), the holding area's
//! days (3.7), resync after cursor expiry (sync-api.md 6.8), selective
//! sync (3.13) and refusals that must block nothing else (I10).

use super::*;
use crate::engine::{Event, PauseReason};
use crate::testkit::Fault;

#[test]
fn a_missing_root_is_never_everything_deleted() {
    let (mut w, mut e) = synced(
        70,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.fs.set_root_present(false);
    e.notify(Event::WatcherOverflow);
    let before = w.remote.log.len();
    let at_start = e.observe().expect("ok");
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    let obs = e.observe().expect("ok");
    assert_empty(&guarantees::i6_no_deletion_from_missing_root(
        &at_start, &obs, false,
    ));
    assert!(
        !w.remote
            .busy_requests_since(before)
            .iter()
            .any(|r| r.starts_with("delete")),
        "nothing deleted on Hearth"
    );
    assert_eq!(w.remote.files().len(), 2);
    // Plugged in again: carries on, nothing lost.
    w.fs.set_root_present(true);
    e.resume();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 2);
}

#[test]
fn an_emptied_root_with_its_marker_gone_pauses() {
    let (mut w, mut e) = synced(71, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    // A folder replaced by another (a restored backup): the marker differs.
    w.fs.remove(&[".hearthsync"]);
    w.fs.remove(&["a.txt"]);
    e.notify(Event::WatcherOverflow);
    // The marker is checked at every start (here), and also under a
    // running engine: see `faults::an_emptied_root_under_a_running_engine_sends_no_delete`.
    let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("ok");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    assert_eq!(w.remote.files().len(), 1);
}

#[test]
fn a_mass_deletion_pauses_and_goes_on_only_when_approved() {
    let names: Vec<String> = (0..80).map(|i| format!("f{i:03}.txt")).collect();
    let files: Vec<(Vec<&str>, Vec<u8>)> = names
        .iter()
        .map(|n| (vec![n.as_str()], n.as_bytes().to_vec()))
        .collect();
    let refs: Vec<(&[&str], &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_slice(), b.as_slice()))
        .collect();
    let (mut w, mut e) = synced(72, VolumeRules::LINUX, &refs);
    for n in &names {
        w.fs.remove(&[n.as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    let Settled::Paused(PauseReason::MassChange(v)) = r else {
        panic!("expected a mass-change pause, got {r:?}");
    };
    assert_eq!(
        w.remote.files().len(),
        80,
        "nothing deleted before approval"
    );
    assert!(v.items.iter().any(|i| i.count == 80));
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&w.remote.files());
    assert_nothing_lost(&w, &[b"f000.txt", b"f079.txt"]);
}

#[test]
fn another_instance_pauses_and_loses_nothing_when_confirmed() {
    let (mut w, e) = synced(73, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    w.fs.write(&["local-only.txt"], b"mine");
    // A rebuilt Hearth: new instance, empty.
    w.remote = crate::testkit::Watched::new(crate::testkit::FakeRemote::new());
    w.remote.instance = "instance-2".into();
    let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("ok");
    assert!(
        matches!(r, Settled::Paused(PauseReason::InstanceChanged { .. })),
        "{r:?}"
    );
    e2.confirm_new_instance().expect("ok");
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
    // Everything on the device went up to the new instance; nothing local
    // was deleted.
    assert_eq!(w.remote.files().len(), 2);
    assert!(w.fs.exists(&["a.txt"]) && w.fs.exists(&["local-only.txt"]));
}

/// An outside storage the mounts answer says to ask about (`prompt: ask`),
/// with a file in it, under the same mount id on both instances.
fn add_ask_mount(r: &mut crate::testkit::FakeRemote, file: &[u8]) {
    let i = r.add_mount("ext:1", "remote", "ext:1", "Ext", "Maintainer");
    r.mounts[i].prompt = "ask".into();
    r.mounts[i].trash = false;
    r.mounts[i].versions = false;
    r.client_write(&["Ext", "on-hearth.txt"], file);
}

/// E49 from the simulator (seed e49-an-allowed-outside-mount-is-not-synced-
/// after-a-rebuilt-instance), by the lead's ruling: the person allowed an
/// ask mount; Hearth is then rebuilt (a new instance with the same mount
/// ids, new entries) and the person confirms it. The yes stands: the mount
/// resyncs without base and ids (R22) with every other selected mount, and
/// is not asked about again. The choice outlives a restart between the
/// confirmation and the first mounts answer of the new instance. It was
/// lost with the old instance's mount rows, and the mount was never synced
/// again, with no listing and no question.
#[test]
fn e49_an_allowed_ask_mount_stays_allowed_across_a_confirmed_new_instance() {
    let (mut w, mut e) = setup(4901, VolumeRules::LINUX);
    add_ask_mount(&mut w.remote, b"old instance");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["Ext", "on-hearth.txt"]), "asked first");
    e.select_mount(&crate::ids::MountId("ext:1".into()), true)
        .expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(w.fs.exists(&["Ext", "on-hearth.txt"]));
    // A rebuilt Hearth: a new instance, the same mounts, new entries.
    let mut rebuilt = crate::testkit::FakeRemote::new();
    add_ask_mount(&mut rebuilt, b"new instance");
    w.remote = crate::testkit::Watched::new(rebuilt);
    w.remote.instance = "instance-2".into();
    let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("ok");
    assert!(
        matches!(r, Settled::Paused(PauseReason::InstanceChanged { .. })),
        "{r:?}"
    );
    e2.confirm_new_instance().expect("ok");
    let mut e3 = Engine::new(e2.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e3);
    assert_converged(&w, &e3);
    let obs = e3.observe().expect("ok");
    assert!(
        obs.mounts.iter().any(|m| m.id.0 == "ext:1" && m.selected),
        "{:#?}",
        obs.mounts
    );
    assert_empty(&obs.problems);
    // Both contents are kept: the device's as a conflict copy of Hearth's
    // new file at the same name (no base after the resync).
    assert_eq!(
        w.remote.read_path(&["Ext", "on-hearth.txt"]).as_deref(),
        Some(&b"new instance"[..])
    );
    assert_nothing_lost(&w, &[b"old instance", b"new instance"]);
}

#[test]
fn a_restored_hearth_new_epoch_uploads_what_it_lacks_and_deletes_nothing() {
    let (mut w, mut e) = synced(74, VolumeRules::LINUX, &[(&["old.txt"], b"old")]);
    // Made after the backup: Hearth's restored state lacks it.
    w.fs.write(&["newer.txt"], b"newer");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert!(w.remote.read_path(&["newer.txt"]).is_some());
    w.remote.client_delete(&["newer.txt"]);
    w.remote.new_epoch("e2");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["newer.txt"]).as_deref(),
        Some(&b"newer"[..]),
        "uploaded again, never deleted locally"
    );
}

#[test]
fn cursor_retention_expiry_resyncs_by_listing() {
    let (mut w, mut e) = synced(
        75,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.remote.client_delete(&["a.txt"]);
    w.remote.client_write(&["c.txt"], b"c");
    w.remote.expire_markers();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.user_files().into_keys().collect::<Vec<_>>(),
        vec!["b.txt", "c.txt"]
    );
}

#[test]
fn a_locked_file_is_listed_and_blocks_nothing_else() {
    let (mut w, mut e) = synced(
        77,
        VolumeRules::LINUX,
        &[(&["a.txt"], b"a"), (&["b.txt"], b"b")],
    );
    w.fs.write(&["a.txt"], b"a2");
    w.fs.write(&["b.txt"], b"b2");
    e.notify(Event::WatcherOverflow);
    // Scans and hashing first; the first upload meets a lock.
    w.remote
        .faults
        .extend(std::iter::repeat_n(Fault::Refuse(423, "locked".into()), 1));
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    let locked: Vec<_> = obs
        .problems
        .iter()
        .filter(|p| p.kind == crate::tree::ProblemKind::Locked)
        .collect();
    // Whichever request met the lock, the other file went up.
    let up = w.remote.files();
    let both = up.get("a.txt").map(Vec::as_slice) == Some(b"a2")
        && up.get("b.txt").map(Vec::as_slice) == Some(b"b2");
    assert!(both || locked.len() == 1, "{locked:?} {up:?}");
}

#[test]
fn lost_answers_never_duplicate_a_file() {
    let (mut w, mut e) = setup(78, VolumeRules::LINUX);
    w.fs.write(&["a.txt"], b"a");
    w.fs.write(&["d", "b.txt"], b"b");
    // Every write's first answer is lost after it took effect.
    for _ in 0..40 {
        w.remote.faults.push_back(Fault::LostAfter);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 2);
    assert_empty(&conflict_copies(&w));
}

#[test]
fn unselecting_a_folder_takes_it_off_the_disk_keeping_no_copy() {
    let (mut w, mut e) = synced(
        79,
        VolumeRules::LINUX,
        &[(&["big", "x"], b"x"), (&["keep"], b"k")],
    );
    let obs = e.observe().expect("ok");
    let big = obs
        .nodes
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.name == "big"))
        .expect("the folder")
        .node;
    e.unselect(big).expect("ok");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["big", "x"]));
    assert!(w.fs.exists(&["keep"]));
    assert!(
        w.remote.read_path(&["big", "x"]).is_some(),
        "nothing deleted on Hearth"
    );
    // R52: a current file on Hearth holds it, so the device keeps nothing.
    assert_empty(&w.fs.trash);
    assert!(!w.fs.files().iter().any(|f| f.hash == Hash::of(b"x")));
    assert_nothing_lost(&w, &[b"x"]);
    e.reselect(big).expect("ok");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// Review 2026-11-29 finding 9: unselecting a folder takes its files off
/// the disk without a copy only when Hearth, asked at that moment, holds
/// the content (I1: "at that moment"). Here the web replaced the file on a
/// mount without versions after the last feed page the device read, so the
/// device's copy is the only one left: it goes to the computer's trash.
/// Before, the remote picture's stale hash alone let it be unlinked.
#[test]
fn finding_9_unselecting_asks_hearth_before_it_unlinks() {
    let (mut w, mut e) = synced(
        791,
        VolumeRules::LINUX,
        &[(&["big", "x"], b"x"), (&["keep"], b"k")],
    );
    w.remote.home_mut().versions = false;
    let big = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.remote.as_ref().is_some_and(|r| r.name == "big"))
        .expect("the folder")
        .node;
    e.unselect(big).expect("ok");
    w.remote.client_write(&["big", "x"], b"y");
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["big", "x"]));
    assert_eq!(
        w.fs.trash
            .iter()
            .map(|t| t.bytes.clone())
            .collect::<Vec<_>>(),
        vec![b"x".to_vec()],
        "the only copy left goes to the computer's trash"
    );
    assert_nothing_lost(&w, &[b"x", b"y"]);
}

#[test]
fn a_corrupted_download_is_retried_from_zero_then_listed_never_placed() {
    // Once corrupted: the retry from zero gets it whole.
    let (mut w, mut e) = setup(80, VolumeRules::LINUX);
    w.remote.client_write(&["a.txt"], b"aaaa");
    w.remote.corrupt_reads = 1;
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // Always corrupted: never made visible, listed, and nothing else
    // blocked (I5, I10).
    let (mut w, mut e) = setup(81, VolumeRules::LINUX);
    w.remote.client_write(&["bad.txt"], b"bbbb");
    w.remote.corrupt_reads = 1000;
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["bad.txt"]));
    let obs = e.observe().expect("ok");
    assert!(
        obs.problems
            .iter()
            .any(|p| p.kind == crate::tree::ProblemKind::HashMismatch)
    );
    w.remote.corrupt_reads = 0;
    w.remote.client_write(&["good.txt"], b"g");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["good.txt"]));
}

/// Review 2026-11-29 finding 3: a root replaced under a running engine by a
/// copy (another marker) that has folder `P` but not `P/x.txt`. A hint
/// reads `P` (a subfolder: the marker is not read there) and holds `x`
/// missing; when its quiet period ends, the root is checked before any
/// picture is dropped, and the engine pauses. When the real root is back,
/// `x` is the same entry on Hearth: never deleted there, never uploaded
/// again as a new one.
#[test]
fn finding_3_a_missing_item_under_a_replaced_root_is_never_settled_gone() {
    let (mut w, mut e) = synced(
        76,
        VolumeRules::LINUX,
        &[(&["P", "x.txt"], b"x"), (&["P", "y.txt"], b"y")],
    );
    let id = w.remote.id_at(&["P", "x.txt"]).expect("on Hearth");
    let before = w.remote.log.len();
    let marker = crate::store::Store::meta(e.store(), crate::store::MetaKey::RootMarker)
        .expect("ok")
        .expect("set up");
    // The copy: another marker, and `x.txt` not in it (kept aside, out of
    // the engine's sight, to come back with the real root).
    crate::fs::Fs::write_marker(&mut w.fs, "a restored copy").expect("ok");
    w.fs.rename(&["P", "x.txt"], &[".hearthsync", "aside"]);
    e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(&[
        "P",
    ])));
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
    assert_eq!(r, Settled::Paused(PauseReason::RootUnavailable));
    assert!(
        e.observe().expect("ok").nodes.iter().any(|n| n
            .local_path
            .as_ref()
            .is_some_and(|p| p.display() == "P/x.txt")),
        "the picture of x.txt is kept"
    );
    // The real root again.
    crate::fs::Fs::write_marker(&mut w.fs, &marker).expect("ok");
    w.fs.rename(&[".hearthsync", "aside"], &["P", "x.txt"]);
    e.resume();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.id_at(&["P", "x.txt"]), Some(id), "the same entry");
    let busy = w.remote.busy_requests_since(before);
    assert!(
        !busy
            .iter()
            .any(|r| r.starts_with("delete") || r.starts_with("create") || r.starts_with("upload")),
        "{busy:?}"
    );
}

/// E49's second half: a share (an ordinary mount, `prompt: always`) across
/// a new instance the person confirmed. The share's folder is still on the
/// disk with its local picture when the new instance's mounts are read;
/// it is the new mount's root, and the two contents of one name are kept
/// (Hearth's file at its name, the device's as a conflict copy). It was a
/// node of its own: planned as a new folder of the person's own files,
/// made at the share's place on Hearth, while the share's root waited for
/// that name, listed `Stuck`.
#[test]
fn e49_a_shares_folder_is_its_root_again_after_a_confirmed_new_instance() {
    let share = |r: &mut crate::testkit::FakeRemote, f: &[u8]| {
        r.add_mount("share:1", "share", "home:9", "Team", "ada");
        r.client_write(&["Team", "on-hearth.txt"], f);
    };
    let (mut w, mut e) = setup(4902, VolumeRules::LINUX);
    share(&mut w.remote, b"old instance");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "on-hearth.txt"]));
    let mut rebuilt = crate::testkit::FakeRemote::new();
    share(&mut rebuilt, b"new instance");
    w.remote = crate::testkit::Watched::new(rebuilt);
    w.remote.instance = "instance-2".into();
    let mut e2 = Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok");
    let r = run_to_idle(&mut e2, &mut w, BOUND).expect("ok");
    assert!(
        matches!(r, Settled::Paused(PauseReason::InstanceChanged { .. })),
        "{r:?}"
    );
    e2.confirm_new_instance().expect("ok");
    settle(&mut w, &mut e2);
    assert_converged(&w, &e2);
    assert_empty(&e2.observe().expect("ok").problems);
    assert_eq!(
        w.remote.read_path(&["Team", "on-hearth.txt"]).as_deref(),
        Some(&b"new instance"[..])
    );
    assert_eq!(conflict_copies(&w).len(), 1);
    assert_nothing_lost(&w, &[b"old instance", b"new instance"]);
}

/// A share's place on the device, `Team`, under the lead's ruling on E49:
/// a folder there becomes the share's root only when the device's store
/// knew it as that share's folder, or when it holds nothing the person
/// made. Hearth adds the share while the device holds `Team` as given.
fn share_arrives_at_a_folder_of_the_device(
    seed: u64,
    mine: &[(&[&str], &[u8])],
) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Team"]);
    for (p, b) in mine {
        w.fs.write(p, b);
    }
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote
        .client_write(&["Team", "shared.txt"], b"shared by ada");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    (w, e)
}

/// The ruling's first case: a folder of the person's, with their files in
/// it, where a share arrives. It is never the share's root: nothing of it
/// is uploaded (into the share, where others see it, nor anywhere), it is
/// left untouched, and the share is listed. Once the person moves the
/// folder away, the share is made at its place.
#[test]
fn a_private_folder_where_a_share_arrives_is_listed_and_nothing_is_uploaded() {
    let (mut w, mut e) =
        share_arrives_at_a_folder_of_the_device(4903, &[(&["Team", "mine.txt"], b"private")]);
    let kinds: Vec<_> = e
        .observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect();
    assert!(
        kinds.contains(&(crate::tree::ProblemKind::MountPlaceTaken, "Team".into())),
        "{kinds:?}"
    );
    assert!(
        !w.remote.all_hashes().contains(&Hash::of(b"private")),
        "nothing of the folder went to Hearth: {:?}",
        w.remote.files()
    );
    assert_eq!(
        w.fs.user_files().into_iter().collect::<Vec<_>>(),
        vec![("Team/mine.txt".to_owned(), b"private".to_vec())],
        "the folder is left as it was"
    );
    w.fs.rename(&["Team"], &["Mine"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team", "shared.txt"]).as_deref(),
        Some(&b"shared by ada"[..])
    );
    assert_eq!(
        w.remote.read_path(&["Mine", "mine.txt"]).as_deref(),
        Some(&b"private"[..]),
        "in the person's own files, not the share"
    );
}

/// The ruling's second case: an empty folder where a share arrives is the
/// share's root, and the share's files come down into it.
#[test]
fn an_empty_folder_where_a_share_arrives_is_its_root() {
    let (w, e) = share_arrives_at_a_folder_of_the_device(4904, &[]);
    assert_empty(&e.observe().expect("ok").problems);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team", "shared.txt"]).as_deref(),
        Some(&b"shared by ada"[..])
    );
    assert_eq!(w.remote.files().len(), 1, "{:?}", w.remote.files());
}
