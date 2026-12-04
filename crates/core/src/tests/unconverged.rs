//! Seeds of the simulator (found on core-fix 50b5342) in which
//! nothing is lost but the device never converges and lists nothing (I7,
//! I8, I10). Each scene is the seed's, cut to what matters, and fails
//! before its fix.
//!
//! - Seed 20925: Hearth's file, met by the device's own unsynced file of
//!   its name while the disk refused the engine reading that file, was
//!   never downloaded once the read was allowed and the device's file had
//!   stepped aside. The entry had decided "not ready" for a hash that was
//!   the other item's to bring, so nothing woke it
//!   (`Planner::check_local_target`).

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

/// What the engine lists: (kind, path, the reason's first word).
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String, String)> {
    let mut v: Vec<_> = e
        .observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| {
            let word = p.reason.split(':').next().unwrap_or_default().to_owned();
            (p.kind, p.path, word)
        })
        .collect();
    v.sort();
    v
}

/// The state of a scene, for a failing assertion.
fn shown(w: &World, e: &Engine<MemStore>) -> String {
    let obs = e.observe().expect("observable");
    format!(
        "disk {:?}\nHearth {:?}\nlisted {:?}\nI8 {:?}",
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        obs.problems,
        guarantees::i8_converged(&obs),
    )
}

/// Hints of both sides and a settle ask Hearth nothing but the feed read
/// the hint asks for, and change no listing (I7: nothing loops).
fn assert_quiet(w: &mut World, e: &mut Engine<MemStore>, tag: &str) {
    let before = listed(e);
    let from = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(w, e);
    let mut asked = w.remote.busy_requests_since(from);
    asked.retain(|r| r != "changes");
    assert!(asked.is_empty(), "{tag}: settled, yet asked {asked:?}");
    assert_eq!(listed(e), before, "{tag}: the listings stay");
}

// ----- seed 20925 -----

/// How the disk refuses the engine reading the device's file.
#[derive(Clone, Copy, Debug)]
enum Unread {
    /// The system's access rules (`PermissionDenied`, listed `denied`).
    Denied,
    /// Another program holds it open without sharing (listed `in_use`).
    Locked,
}

/// The seed's scene up to the refusal's end: f5.txt synced (c2); offline,
/// the database lost; the person edits f5.txt (c9); the disk refuses the
/// engine reading it; online again, the engine settles with the file
/// listed and Hearth's entry waiting for it.
fn seed_20925_scene(how: Unread) -> (World, Engine<MemStore>) {
    let (mut w, e) = synced(20925, VolumeRules::LINUX, &[(&["f5.txt"], b"c2")]);
    drop(e);
    // Offline: no request arrives.
    for _ in 0..1_000 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    w.fs.write(&["f5.txt"], b"c9");
    let f5 = LocalPath::from_strs(&["f5.txt"]);
    match how {
        Unread::Denied => w.fs.denied.push(f5),
        Unread::Locked => w.fs.locked.push(f5),
    }
    for _ in 0..60 {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    // Online again, the file still refused.
    w.remote.faults.clear();
    e.notify(Event::NetworkChanged);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    (w, e)
}

/// Seed 20925. While the read is refused the device's file is listed, and
/// Hearth's entry is listed as waiting for its name (I10). Once the file
/// can be read, the two are different creations of one name (I12; 3.5,
/// creations): the device's content steps aside as a conflict copy and is
/// uploaded, and Hearth's file comes down at the name. Before, Hearth's
/// entry had answered "not ready" for the device's missing hash, which
/// only the device's own node is woken by: it was unlisted meanwhile,
/// never planned again, and the name stayed free on the device.
#[test]
fn seed_20925_hearths_file_comes_down_once_the_unread_file_of_its_name_stepped_aside() {
    for how in [Unread::Denied, Unread::Locked] {
        let tag = format!("{how:?}");
        let (mut w, mut e) = seed_20925_scene(how);
        let kind = match how {
            Unread::Denied => ProblemKind::Denied,
            Unread::Locked => ProblemKind::InUse,
        };
        assert_eq!(
            listed(&e)
                .into_iter()
                .map(|(k, p, _)| (k, p))
                .collect::<BTreeSet<_>>(),
            [
                (kind, "f5.txt".to_owned()),
                (ProblemKind::NameClash, "f5.txt".to_owned())
            ]
            .into_iter()
            .collect(),
            "{tag}: the unread file is listed, and Hearth's entry as waiting for its name"
        );
        assert_eq!(
            w.fs.read_file(&["f5.txt"]).as_deref(),
            Some(&b"c9"[..]),
            "{tag}: untouched while it cannot be read"
        );
        assert!(
            guarantees::i8_converged(&e.observe().expect("ok")).is_empty(),
            "{tag}: nothing waits unlisted (I10)\n{}",
            shown(&w, &e)
        );
        w.fs.denied.clear();
        w.fs.locked.clear();
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["f5.txt"]).as_deref(),
            Some(&b"c2"[..]),
            "{tag}: Hearth's file at its name\n{}",
            shown(&w, &e)
        );
        let copies = conflict_copies(&w);
        assert_eq!(
            copies.values().collect::<Vec<_>>(),
            vec![&b"c9".to_vec()],
            "{tag}: the device's content is the one conflict copy (I9)"
        );
        assert_converged(&w, &e);
        assert_empty(&listed(&e));
        assert_nothing_lost(&w, &[b"c2", b"c9"]);
        assert_quiet(&mut w, &mut e, &tag);
    }
}

/// The neighbour: the device's unread file holds Hearth's content. Once
/// read, the two are one item (3.5, creations: equal hash, adopted), with
/// no conflict copy and no transfer; Hearth's entry, woken by the hash,
/// pairs with it.
#[test]
fn seed_20925_an_unread_file_equal_to_hearths_is_adopted_once_read() {
    let (mut w, e) = synced(20926, VolumeRules::LINUX, &[(&["f5.txt"], b"c2")]);
    drop(e);
    let mut e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
    w.fs.denied.push(LocalPath::from_strs(&["f5.txt"]));
    settle(&mut w, &mut e);
    assert_eq!(listed(&e).len(), 2, "{:?}", listed(&e));
    w.fs.denied.clear();
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&listed(&e));
    assert_empty(&conflict_copies(&w));
    assert_empty(&w.remote.busy_requests_since(from));
}
