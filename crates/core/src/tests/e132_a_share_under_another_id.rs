//! Hearth's contract of 2026-12-27, (z) and (aa), section 4.
//!
//! - (z) A share of something its maker has from another lasts as long as
//!   the maker's own access: it goes as if withdrawn, and comes back under
//!   the same mount id.
//! - (aa) An item shared with a person several times is one mount. When the
//!   share that holds its place ends and another remains, one answer has
//!   the old id gone and the new id in it, with the same root and storage,
//!   at the same path. For the person nothing happened: the folder goes on
//!   as it was, and what they did in it meanwhile goes up.

use super::*;
use crate::engine::Event;
use crate::ids::MountId;
use crate::store::{Store, Write};
use crate::tree::ProblemKind;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// `Team`, shared under `share:1`, synced: `a.txt` and `d/b.txt`.
fn a_share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "d", "b.txt"], b"b by ada");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The share holding `Team` ends and `share:2` of the same folder takes
/// its place, in one answer. Hearth's stand-in finds an entry's mount by its
/// root, so the one mount there takes the other id: a second one with the
/// same root was never asked, and no listing of it was answered.
fn another_id(w: &mut World) {
    let m = w.remote.mount_mut("share:1");
    m.id = "share:2".into();
    m.listed = true;
}

/// What the person does on the device, not yet uploaded.
fn edits(w: &mut World, what: &str) {
    match what {
        "nothing" => {}
        "edited" => w.fs.write(&["Team", "a.txt"], b"a edited here"),
        "added" => w.fs.write(&["Team", "d", "mine.txt"], b"mine"),
        "renamed" => w.fs.rename(&["Team", "d", "b.txt"], &["Team", "b2.txt"]),
        _ => unreachable!("{what}"),
    }
}

/// Every wrong end of the four edits, for one message with all of them.
fn wrong(w: &World, e: &Engine<MemStore>, what: &str) -> Option<String> {
    let here = w.fs.user_files();
    let read = |p: &[&str]| w.remote.read_path(p);
    let up = match what {
        "nothing" => read(&["Team", "a.txt"]).as_deref() == Some(b"a by ada"),
        "edited" => read(&["Team", "a.txt"]).as_deref() == Some(b"a edited here"),
        "added" => read(&["Team", "d", "mine.txt"]).as_deref() == Some(b"mine"),
        "renamed" => {
            read(&["Team", "b2.txt"]).as_deref() == Some(b"b by ada")
                && read(&["Team", "d", "b.txt"]).is_none()
        }
        _ => unreachable!("{what}"),
    };
    let count = if what == "added" { 3 } else { 2 };
    let l = listed(e);
    (!up || here.len() != count || !l.is_empty()).then(|| {
        format!(
            "{what}: up {up}, listed {l:?}, on the device {:?}",
            here.keys().collect::<Vec<_>>()
        )
    })
}

const EDITS: [&str; 4] = ["nothing", "edited", "added", "renamed"];

/// (z): the share goes, the person works in its folder, and it is back. It
/// comes from Hearth as it is there, and the old folder is set aside whole
/// (E144): nothing is lost, and nothing of it is sent.
#[test]
fn e132_a_share_that_goes_and_comes_back_under_its_id() {
    for (seed, what) in (13_200..).zip(EDITS) {
        let (mut w, mut e) = a_share(seed);
        w.remote.mount_mut("share:1").listed = false;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(listed(&e), vec![(ProblemKind::MountGone, "Team".into())]);
        edits(&mut w, what);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        w.remote.mount_mut("share:1").listed = true;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        nothing_lost(&w, &e, what);
    }
}

/// The same, back under another id: another share of the folder was made.
#[test]
fn e132_a_share_that_went_comes_back_under_another_id() {
    for (seed, what) in (13_220..).zip(EDITS) {
        let (mut w, mut e) = a_share(seed);
        w.remote.mount_mut("share:1").listed = false;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        edits(&mut w, what);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        another_id(&mut w);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        nothing_lost(&w, &e, what);
    }
}

/// At rest, Hearth as Ada left it and the device the same, the old folder
/// listed once where it is kept, and every content still on the device.
fn nothing_lost(w: &World, e: &Engine<MemStore>, what: &str) {
    let l = listed(e);
    assert!(
        matches!(l.as_slice(), [(ProblemKind::Recovered, _)]),
        "{what}: {l:?}"
    );
    assert_converged(w, e);
    let there = w.remote.files();
    assert_eq!(there.len(), 2, "{what}: {:?}", there.keys());
    let here: Vec<_> = w.fs.files().into_iter().map(|f| f.hash).collect();
    let mine: &[u8] = match what {
        "edited" => b"a edited here",
        "added" => b"mine",
        _ => b"a by ada",
    };
    for content in [&b"a by ada"[..], b"b by ada", mine] {
        let hash = crate::ids::Hash::of(content);
        assert!(here.contains(&hash), "{what}: {content:?} is lost");
    }
}

/// (aa): with the person's edits read before, in the same step as, or
/// after the answer that has the new id.
#[test]
fn e132_a_share_that_goes_on_under_another_id() {
    let mut bad = Vec::new();
    for (seed, what) in (13_210..).zip(EDITS) {
        for order in ["before", "with", "after"] {
            let (mut w, mut e) = a_share(seed);
            if order != "after" {
                edits(&mut w, what);
                e.notify(Event::WatcherOverflow);
            }
            if order == "before" {
                for _ in 0..3 {
                    step_or_wake(&mut w, &mut e);
                }
            }
            another_id(&mut w);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            if order == "after" {
                edits(&mut w, what);
                e.notify(Event::WatcherOverflow);
                settle(&mut w, &mut e);
            }
            bad.extend(wrong(&w, &e, what).map(|b| format!("{order}, {b}")));
        }
    }
    assert!(bad.is_empty(), "wrong: {bad:#?}");
}

/// What Ada does while the id changes comes down, with no conflict copy.
#[test]
fn e132_adas_changes_while_the_id_changes() {
    let (mut w, mut e) = a_share(13_230);
    w.remote.client_write(&["Team", "a.txt"], b"a again by ada");
    w.remote
        .client_write(&["Team", "d", "new.txt"], b"new by ada");
    another_id(&mut w);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![]);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team", "a.txt"]).as_deref(),
        Some(&b"a again by ada"[..])
    );
    assert!(w.fs.read_file(&["Team", "d", "new.txt"]).is_some());
    assert!(conflict_copies(&w).is_empty());
}

/// Two mounts of one root, held from an answer before (aa): one goes and
/// the other stays (or both go, and one takes a third id). The folder that
/// stays is synced as before, and nothing in it is removed.
#[test]
fn e132_one_of_two_mounts_of_a_folder_goes() {
    let mut bad = Vec::new();
    for renamed in [false, true] {
        for (seed, what) in (13_240..).zip(EDITS) {
            let (mut w, e) = a_share(seed);
            let mut store = e.into_store();
            let mut twin = store
                .mounts()
                .expect("readable")
                .into_iter()
                .find(|m| m.id.0 == "share:1")
                .expect("held");
            twin.id = MountId("share:5".into());
            twin.local_path = vec!["Team (2)".into()];
            store.apply(vec![Write::PutMount(twin)]).expect("ok");
            let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
            if renamed {
                another_id(&mut w);
            }
            settle(&mut w, &mut e);
            edits(&mut w, what);
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            bad.extend(wrong(&w, &e, what).map(|b| format!("renamed {renamed}, {b}")));
        }
    }
    assert!(bad.is_empty(), "wrong: {bad:#?}");
}

/// The same, where the mount that goes was not yet resynced after a restore
/// of Hearth that the one that stays had seen: what is held through it is of
/// a past Hearth no longer has, and a file absent there now is no removal.
#[test]
fn e132_the_mount_that_goes_is_of_before_a_restore() {
    let (mut w, e) = a_share(13_280);
    let mut store = e.into_store();
    let mounts = store.mounts().expect("readable");
    let m = mounts.iter().find(|m| m.id.0 == "share:1").expect("held");
    let old = MountId("share:5".into());
    let mut stays = m.clone();
    stays.epoch = "e2".into();
    let mut goes = m.clone();
    goes.id = old.clone();
    let mut batch = vec![Write::PutMount(stays), Write::PutMount(goes)];
    for node in store.mount_nodes(&m.id).expect("readable") {
        batch.push(Write::PutNode(node, old.clone()));
        let held = store.node(node).expect("readable");
        if let Some(mut remote) = held.and_then(|h| h.remote) {
            remote.mount = old.clone();
            batch.push(Write::PutRemote(remote));
        }
    }
    store.apply(batch).expect("ok");
    // The restored Hearth has no `b.txt`.
    w.remote.client_delete(&["Team", "d", "b.txt"]);
    w.remote.new_storage_epoch("home:9", "e2");
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![]);
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team", "d", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..])
    );
}

/// The database is lost, the first answer names `share:1`, and the id
/// changes after any number of steps: the equal folder is adopted all the
/// same (Q1), and nothing goes up twice.
#[test]
fn e132_the_id_changes_after_a_lost_database() {
    for steps in 0..12 {
        let (mut w, e) = a_share(13_250);
        drop(e);
        let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
        for _ in 0..steps {
            step_or_wake(&mut w, &mut e);
        }
        another_id(&mut w);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(listed(&e), vec![], "after {steps} steps");
        assert_converged(&w, &e);
        assert!(conflict_copies(&w).is_empty(), "after {steps} steps");
    }
}

/// Hearth is restored (its past is not to be trusted, R22) while the person
/// has edited a file, and the id changes after any number of steps: both
/// contents are kept.
#[test]
fn e132_the_id_changes_while_a_restored_hearth_is_listed() {
    for steps in 0..14 {
        let (mut w, mut e) = a_share(13_260);
        w.fs.write(&["Team", "a.txt"], b"a edited here");
        w.remote.new_storage_epoch("home:9", "e2");
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            step_or_wake(&mut w, &mut e);
        }
        another_id(&mut w);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(listed(&e), vec![], "after {steps} steps");
        assert_converged(&w, &e);
        let here = w.fs.user_files();
        assert!(
            here.values().any(|c| c == b"a edited here") && here.values().any(|c| c == b"b by ada"),
            "after {steps} steps: {here:?}"
        );
    }
}

/// The id changes after any number of steps of a large file's upload.
#[test]
fn e132_the_id_changes_while_a_file_goes_up() {
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    for steps in 0..14 {
        let (mut w, mut e) = a_share(13_270);
        w.fs.write(&["Team", "d", "big.bin"], &big);
        e.notify(Event::WatcherOverflow);
        for _ in 0..steps {
            step_or_wake(&mut w, &mut e);
        }
        another_id(&mut w);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(listed(&e), vec![], "after {steps} steps");
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.read_path(&["Team", "d", "big.bin"]).as_deref(),
            Some(&big[..]),
            "after {steps} steps"
        );
        assert!(conflict_copies(&w).is_empty(), "after {steps} steps");
    }
}
