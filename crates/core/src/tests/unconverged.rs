//! Three seeds of the simulator (found on core-fix 50b5342) in which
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
//! - Seed 21177: the device's creation in a share without the right to
//!   create, listed `read_only_create`, held its name for good when Hearth
//!   then made a file of exactly that name (E66's other order): its
//!   listing was decided before the entry arrived, and nothing planned it
//!   again (`Planner::stale_read_only_holder`).
//! - Seed 20983: a synced file Hearth moved into a folder this device
//!   cannot hold stayed at its old place, waiting for that folder,
//!   unlisted (`Planner::remote_place`).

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

// ----- seed 21177 -----

/// The seed's name, composed (NFC), as the device's person typed it. The
/// web sent it decomposed (`Cafe\u{301}.txt`); Hearth keeps names in NFC
/// (3.8), so its entry bears exactly this name, and the test kit's Hearth,
/// which keeps a name as given, is given it so.
const CAFE: &str = "Caf\u{e9}.txt";

/// A share `Team` with every right but the right to create, synced.
fn team_without_create(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.mount_mut("share:1").perms = 31 & !4;
    w.remote.client_write(&["Team", "kept.txt"], b"kept");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Seed 21177. The person makes `Café.txt` in a share where they may not
/// create: it stays, listed `read_only_create` (3.5, permissions). The web
/// then makes a file of that name (sent decomposed; Hearth keeps NFC, so
/// it is exactly the device's name: not E40's other spelling). Two creations of one name with
/// different content (3.5, creations): Hearth keeps the name; the device's
/// file steps aside as a conflict copy, which the share cannot take, so
/// the copy is what is listed `read_only_create`; Hearth's file comes down
/// at the name. E66 ruled this for the two met in one round; here the
/// device's file was listed first. Before, Hearth's entry waited for the
/// listed file, which nothing planned again: it was never downloaded and
/// never listed.
#[test]
fn seed_21177_hearths_file_takes_the_name_a_listed_read_only_creation_held() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS, VolumeRules::WINDOWS] {
        let tag = format!("{rules:?}");
        let (mut w, mut e) = team_without_create(21177, rules);
        w.fs.write(&["Team", CAFE], b"c11");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_eq!(
            listed(&e),
            vec![(
                ProblemKind::ReadOnly,
                format!("Team/{CAFE}"),
                "read_only_create".to_owned()
            )],
            "{tag}"
        );
        w.remote.client_write(&["Team", CAFE], b"c12");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["Team", CAFE]).as_deref(),
            Some(&b"c12"[..]),
            "{tag}: Hearth's file at the name\n{}",
            shown(&w, &e)
        );
        let copies = conflict_copies(&w);
        assert_eq!(copies.len(), 1, "{tag}: one conflict copy: {copies:?}");
        let (copy, bytes) = copies.iter().next().expect("one");
        assert_eq!(bytes, b"c11", "{tag}: the device's content, untouched");
        assert_eq!(
            listed(&e),
            vec![(
                ProblemKind::ReadOnly,
                copy.clone(),
                "read_only_create".to_owned()
            )],
            "{tag}: the copy is the listing"
        );
        assert_eq!(
            w.remote.files().keys().cloned().collect::<Vec<_>>(),
            vec![format!("Team/{CAFE}"), "Team/kept.txt".to_owned()],
            "{tag}: nothing was sent into the share"
        );
        let obs = e.observe().expect("ok");
        assert_empty(&guarantees::i8_converged(&obs));
        assert_empty(&check_consistency(e.store()).expect("readable"));
        assert_nothing_lost(&w, &[b"c11", b"c12", b"kept"]);
        assert_quiet(&mut w, &mut e, &tag);
        // The person removes the copy: the listing goes, the sides agree.
        let parts: Vec<&str> = copy.split('/').collect();
        w.fs.remove(&parts);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
    }
}

/// The neighbours of seed 21177, each the device's listed creation met
/// later by an entry of exactly its name.
///
/// - Equal content: the two are one item (3.5, creations), adopted with no
///   transfer and no copy; the listing goes.
/// - Hearth makes a folder of the name: the folder keeps it, the device's
///   file steps aside as a conflict copy, listed; the folder is made here.
#[test]
fn seed_21177_a_listed_read_only_creation_met_by_an_equal_file_or_a_folder() {
    // Equal content.
    let (mut w, mut e) = team_without_create(21178, VolumeRules::LINUX);
    w.fs.write(&["Team", CAFE], b"same");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(listed(&e).len(), 1);
    w.remote.client_write(&["Team", CAFE], b"same");
    e.notify(Event::RemoteHint);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_empty(&conflict_copies(&w));
    assert_converged(&w, &e);
    let mut asked = w.remote.busy_requests_since(from);
    asked.retain(|r| r != "changes");
    assert_empty(&asked);

    // A folder of the name.
    let (mut w, mut e) = team_without_create(21179, VolumeRules::LINUX);
    w.fs.write(&["Team", "n"], b"c11");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(listed(&e).len(), 1);
    w.remote.client_write(&["Team", "n", "in.txt"], b"inside");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "n", "in.txt"]).as_deref(),
        Some(&b"inside"[..]),
        "Hearth's folder at the name\n{}",
        shown(&w, &e)
    );
    let copies = conflict_copies(&w);
    assert_eq!(
        copies.values().collect::<Vec<_>>(),
        vec![&b"c11".to_vec()],
        "the file stepped aside"
    );
    let l = listed(&e);
    assert!(
        l.len() == 1 && l[0].0 == ProblemKind::ReadOnly && copies.contains_key(&l[0].1),
        "{l:?}"
    );
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
    assert_quiet(&mut w, &mut e, "a folder of the name");
}

/// The limit of seed 21177's fix: the device's listed creation bears
/// another spelling of the name Hearth's entry then takes (decomposed
/// here, NFC there). That stays E40: the person's file is never renamed
/// or planned to step aside. On a volume holding both spellings Hearth's
/// file comes down beside it; on one holding one, Hearth's entry is
/// listed `name_clash` and nothing comes down.
#[test]
fn seed_21177_a_listed_creation_in_another_spelling_stays_e40s() {
    const DECOMPOSED: &str = "Cafe\u{301}.txt";
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS] {
        let tag = format!("{rules:?}");
        let (mut w, mut e) = team_without_create(21180, rules);
        w.fs.write(&["Team", DECOMPOSED], b"c11");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
        settle(&mut w, &mut e);
        assert_eq!(listed(&e).len(), 1, "{tag}: {:?}", listed(&e));
        w.remote.client_write(&["Team", CAFE], b"c12");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["Team", DECOMPOSED]).as_deref(),
            Some(&b"c11"[..]),
            "{tag}: the person's file is untouched\n{}",
            shown(&w, &e)
        );
        assert_empty(&conflict_copies(&w));
        let kinds: Vec<ProblemKind> = listed(&e).into_iter().map(|(k, _, _)| k).collect();
        if rules.forms_distinct {
            assert_eq!(
                w.fs.read_file(&["Team", CAFE]).as_deref(),
                Some(&b"c12"[..]),
                "{tag}: Hearth's file beside it"
            );
            assert_eq!(kinds, vec![ProblemKind::ReadOnly], "{tag}");
        } else {
            assert_eq!(w.fs.user_files().len(), 2, "{tag}: nothing came down");
            assert_eq!(
                kinds,
                vec![ProblemKind::NameClash, ProblemKind::ReadOnly],
                "{tag}"
            );
        }
        assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
        assert_quiet(&mut w, &mut e, &tag);
    }
}

/// Seed 21177 with Hearth's entry known to the device before the
/// creation: it stands under a name the volume cannot hold (listed), the
/// person makes a file in the share (listed `read_only_create`), and the
/// web renames the entry onto that file's name. The entry is planned
/// before the file in every pass; it asks for the file to be planned
/// again once, not in every pass for ever (`Planner::is_dirty`).
#[test]
fn seed_21177_an_entry_known_first_and_renamed_onto_a_listed_creation() {
    let (mut w, mut e) = team_without_create(21181, VolumeRules::WINDOWS);
    w.remote.client_write(&["Team", "n?.txt"], b"c12");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "n.txt"], b"c11");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e)
            .into_iter()
            .map(|(k, _, _)| k)
            .collect::<Vec<_>>(),
        vec![ProblemKind::NameNotHoldable, ProblemKind::ReadOnly]
    );
    w.remote
        .client_move(&["Team", "n?.txt"], &["Team", "n.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "n.txt"]).as_deref(),
        Some(&b"c12"[..]),
        "Hearth's file at the name\n{}",
        shown(&w, &e)
    );
    let copies = conflict_copies(&w);
    assert_eq!(copies.values().collect::<Vec<_>>(), vec![&b"c11".to_vec()]);
    let l = listed(&e);
    assert!(
        l.len() == 1 && l[0].0 == ProblemKind::ReadOnly && copies.contains_key(&l[0].1),
        "{l:?}"
    );
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
    assert_quiet(&mut w, &mut e, "known first");
}

// ----- seed 20983 -----

/// A device whose volume cannot hold `what?` (Windows' names), with
/// f8.txt synced and Hearth's folder `what?` listed as not holdable.
fn seed_20983_scene(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::WINDOWS, &[(&["f8.txt"], b"c5")]);
    w.remote.client_mkdir(&["what?"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        listed(&e)
            .into_iter()
            .map(|(k, p, _)| (k, p))
            .collect::<Vec<_>>(),
        vec![(ProblemKind::NameNotHoldable, "what?".to_owned())]
    );
    (w, e)
}

/// Whether f8.txt is listed where it is, with Hearth's place `at`.
fn waits_listed(e: &Engine<MemStore>, at: &str) -> bool {
    e.observe().expect("ok").problems.iter().any(|p| {
        p.path == "f8.txt"
            && p.kind == ProblemKind::NameNotHoldable
            && p.reason.starts_with("other_name:")
            && p.reason.contains(at)
    })
}

/// Seed 20983. The web moves the synced f8.txt into `what?`, a folder
/// this device's volume cannot hold (listed, 3.8). The move cannot be
/// followed: the file stays where it is, untouched, listed with the
/// reason and Hearth's place (I10; R10 with R42's fourth point: only the
/// place stays behind). Everything else about it syncs by identity: an
/// edit here goes up to the entry, an edit there comes down. When the
/// folder gets a name the device can hold, the file follows and the
/// listing goes. Before, the file waited for the folder, unlisted, at a
/// place where Hearth has nothing.
#[test]
fn seed_20983_a_file_moved_into_a_folder_the_device_cannot_hold_waits_listed() {
    let (mut w, mut e) = seed_20983_scene(20983);
    w.remote.client_move(&["f8.txt"], &["what?", "f8.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["f8.txt"]).as_deref(),
        Some(&b"c5"[..]),
        "the file stays where it is"
    );
    assert!(
        waits_listed(&e, "what?/f8.txt"),
        "listed with Hearth's place\n{}",
        shown(&w, &e)
    );
    assert_eq!(listed(&e).len(), 2, "{:?}", listed(&e));
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
    assert_quiet(&mut w, &mut e, "waiting");

    // By identity: the person's edit goes up to the entry where it is.
    w.fs.write(&["f8.txt"], b"c7 edited here");
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["what?", "f8.txt"]).as_deref(),
        Some(&b"c7 edited here"[..]),
        "the edit reached the entry\n{}",
        shown(&w, &e)
    );
    assert!(waits_listed(&e, "what?/f8.txt"), "{:?}", listed(&e));
    // And Hearth's edit comes down to the file where it is.
    w.remote
        .client_write(&["what?", "f8.txt"], b"c8 from the web");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["f8.txt"]).as_deref(),
        Some(&b"c8 from the web"[..]),
        "Hearth's edit came down\n{}",
        shown(&w, &e)
    );
    assert!(waits_listed(&e, "what?/f8.txt"), "{:?}", listed(&e));
    assert_empty(&conflict_copies(&w));
    assert_quiet(&mut w, &mut e, "after both edits");

    // The folder gets a name the device can hold: the file follows.
    w.remote.client_move(&["what?"], &["what"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["what", "f8.txt"]).as_deref(),
        Some(&b"c8 from the web"[..]),
        "the file followed\n{}",
        shown(&w, &e)
    );
    assert!(!w.fs.exists(&["f8.txt"]));
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// A neighbour of seed 20983: the folder the file went into can be held
/// itself but lies below the one that cannot. The same waiting, the same
/// listing, with Hearth's whole place.
#[test]
fn seed_20983_a_file_moved_below_a_folder_the_device_cannot_hold_waits_listed() {
    let (mut w, mut e) = seed_20983_scene(20984);
    w.remote.client_mkdir(&["what?", "sub"]);
    w.remote
        .client_move(&["f8.txt"], &["what?", "sub", "f8.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["f8.txt"]));
    assert!(waits_listed(&e, "what?/sub/f8.txt"), "{}", shown(&w, &e));
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
    assert_quiet(&mut w, &mut e, "below");
}

/// Neighbours of seed 20983, after the file waits listed: a restart keeps
/// the listing and asks nothing; Hearth moving the file back out ends the
/// listing with nothing moved; Hearth deleting the file where it is takes
/// it off the device (3.5: remove locally), the listing with it.
#[test]
fn seed_20983_the_waiting_file_restarted_moved_back_or_deleted() {
    let waiting = |seed: u64| {
        let (mut w, mut e) = seed_20983_scene(seed);
        w.remote.client_move(&["f8.txt"], &["what?", "f8.txt"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(waits_listed(&e, "what?/f8.txt"), "{}", shown(&w, &e));
        (w, e)
    };
    // A restart on the kept database.
    let (mut w, e) = waiting(20985);
    let mut e = Engine::new(e.into_store(), World::config(VolumeRules::WINDOWS)).expect("ok");
    settle(&mut w, &mut e);
    assert!(waits_listed(&e, "what?/f8.txt"), "{:?}", listed(&e));
    assert!(w.fs.exists(&["f8.txt"]));
    assert_quiet(&mut w, &mut e, "restarted");
    // Moved back out on Hearth.
    w.remote.client_move(&["what?", "f8.txt"], &["f8.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e).len(), 1, "only the folder: {:?}", listed(&e));
    assert_eq!(w.fs.read_file(&["f8.txt"]).as_deref(), Some(&b"c5"[..]));
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));

    // Deleted on Hearth inside the folder.
    let (mut w, mut e) = waiting(20986);
    w.remote.client_delete(&["what?", "f8.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(!w.fs.exists(&["f8.txt"]), "{}", shown(&w, &e));
    assert_eq!(listed(&e).len(), 1, "only the folder: {:?}", listed(&e));
    assert_nothing_lost(&w, &[b"c5"]);
}

/// The limit of seed 20983's fix (R10): the folder the file goes into IS
/// on the device, under its old name, because Hearth renamed it to a name
/// the volume cannot hold. Everything inside it syncs under the old name,
/// so Hearth's move into it is followed into that folder, and the file is
/// not listed.
#[test]
fn seed_20983_a_move_into_a_folder_kept_under_its_old_name_is_followed() {
    let (mut w, mut e) = synced(
        20987,
        VolumeRules::WINDOWS,
        &[(&["f8.txt"], b"c5"), (&["what", "in.txt"], b"in")],
    );
    w.remote.client_move(&["what"], &["what?"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["what", "in.txt"]), "{}", shown(&w, &e));
    w.remote.client_move(&["f8.txt"], &["what?", "f8.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["what", "f8.txt"]).as_deref(),
        Some(&b"c5"[..]),
        "followed into the folder under its old name\n{}",
        shown(&w, &e)
    );
    assert!(!w.fs.exists(&["f8.txt"]));
    assert_eq!(
        listed(&e),
        vec![(
            ProblemKind::NameNotHoldable,
            "what".to_owned(),
            "other_name".to_owned()
        )],
        "only the folder's name is listed"
    );
    assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
    assert_quiet(&mut w, &mut e, "kept under its old name");
}

/// The open point of seed 20983 (docs/decisions.md; no rule is built):
/// the person renames the waiting file on the device. What is held here
/// is only what must hold whatever is ruled: nothing is lost, nothing is
/// sent to the entry Hearth moved, the file is left as the person named
/// it, and the engine settles with its store consistent.
#[test]
fn seed_20983_the_waiting_file_renamed_on_the_device_loses_and_sends_nothing() {
    let (mut w, mut e) = seed_20983_scene(20988);
    w.remote.client_move(&["f8.txt"], &["what?", "f8.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["f8.txt"], &["g8.txt"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["g8.txt"]).as_deref(), Some(&b"c5"[..]));
    assert_eq!(
        w.remote.files().into_iter().collect::<Vec<_>>(),
        vec![("what?/f8.txt".to_owned(), b"c5".to_vec())],
        "Hearth as it was"
    );
    assert_empty(&w.remote.busy_requests_since(from));
    assert_empty(&check_consistency(e.store()).expect("readable"));
    let obs = e.observe().expect("ok");
    let node = obs
        .nodes
        .iter()
        .find(|n| n.local_path == Some(LocalPath::from_strs(&["g8.txt"])))
        .expect("the file's node");
    assert_eq!(
        node.synced.as_ref().map(|s| s.name.as_str()),
        Some("f8.txt"),
        "the base still says what both sides held"
    );
}

/// Seed 20983 where the folder comes to the device by a merge, not by
/// being made: in a share without the right to create, the waiting file's
/// folder on Hearth (`what?`) is renamed to `what`, a name the person's
/// own empty folder holds here. The two folders become one, which wakes
/// no entry below Hearth's folder by itself: the waiting file is planned
/// again as that folder's blocked item (`Engine::blocked_on`) and follows.
#[test]
fn seed_20983_the_waiting_file_follows_when_its_folder_is_merged_with_one_here() {
    let (mut w, mut e) = team_without_create(20989, VolumeRules::WINDOWS);
    w.remote.client_mkdir(&["Team", "what?"]);
    w.remote
        .client_move(&["Team", "kept.txt"], &["Team", "what?", "kept.txt"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "kept.txt"]), "{}", shown(&w, &e));
    w.fs.mkdir_all(&["Team", "what"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    w.remote.client_move(&["Team", "what?"], &["Team", "what"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "what", "kept.txt"]).as_deref(),
        Some(&b"kept"[..]),
        "the file followed into the merged folder\n{}",
        shown(&w, &e)
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

// ----- seed 21045 -----

/// A device on a volume with Windows' names that synced the shares
/// `Team` (no right to delete or update, no trash) and `Team (2)` (every
/// right), with `Team (2)/f4.txt`.
fn seed_21045_scene(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::WINDOWS);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.mount_mut("team:1").perms = 5;
    w.remote.mount_mut("team:1").trash = false;
    w.remote
        .add_mount("team:2", "share", "team:2", "Team (2)", "bob");
    w.remote.client_mkdir(&["d2"]);
    w.remote.client_write(&["d1", "f3.txt"], b"c1");
    w.remote.client_write(&["Team (2)", "f4.txt"], b"c2");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The end the rows give: the file is back on the device in `Team`'s
/// folder under the name it had, listed `other_name` with Hearth's
/// name; Hearth's entry is untouched; nothing else is listed.
fn assert_seed_21045_end(w: &World, e: &Engine<MemStore>, tag: &str) {
    assert_eq!(
        w.fs.read_file(&["Team", "f4.txt"]).as_deref(),
        Some(&b"c2"[..]),
        "{tag}: the file is back under the name it had\n{}",
        shown(w, e)
    );
    assert_eq!(
        w.remote.read_path(&["Team", "time 10:30"]).as_deref(),
        Some(&b"c2"[..]),
        "{tag}: Hearth's entry stands"
    );
    let obs = e.observe().expect("ok");
    assert!(
        obs.problems.len() == 1
            && obs.problems[0].path == "Team/f4.txt"
            && obs.problems[0].kind == ProblemKind::NameNotHoldable
            && obs.problems[0].reason.starts_with("other_name:")
            && obs.problems[0].reason.contains("time 10:30"),
        "{tag}: {:?}",
        obs.problems
    );
    assert_eq!(w.fs.user_files().len(), 2, "{tag}\n{}", shown(w, e));
    assert_empty(&guarantees::i8_converged(&obs));
}

/// Seed 21045. The person deletes `Team (2)/f4.txt` while the web moves
/// that file into the share `Team`, which gives no right to delete,
/// under a name this volume cannot hold (`time 10:30`); the person
/// makes a folder `p6`, and `Team (2)` is moved to it on Hearth. The
/// delete cannot go, so the file is brought back (3.9, the read-only
/// delete); Hearth's name cannot be held, so it comes back under the
/// name it had, in `Team`'s folder, listed `other_name` (R10, R42).
/// Before, the device held nothing of it and listed Hearth's name as
/// one it cannot hold (or, where its delete had gone out first and been
/// refused, `read_only`), for good. Both orders: everything seen at one
/// look, and the delete sent and refused before the feed tells of the
/// move.
#[test]
fn seed_21045_a_deleted_file_hearth_moved_to_a_name_the_volume_cannot_hold_comes_back_under_its_old_name()
 {
    for delete_sent_first in [false, true] {
        let tag = format!("delete sent first {delete_sent_first}");
        let (mut w, mut e) = seed_21045_scene(21_045);
        w.fs.remove(&["Team (2)", "f4.txt"]);
        w.remote
            .client_move(&["Team (2)", "f4.txt"], &["Team", "time 10:30"]);
        let from = w.remote.log.len();
        if delete_sent_first {
            // The device has not heard of the move: its delete goes to
            // the entry and is refused for the rights of `Team`.
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team (2)"])));
            for _ in 0..BOUND {
                if w.remote.log[from..].iter().any(|r| r == "delete_file") {
                    break;
                }
                let _ = step_or_wake(&mut w, &mut e);
            }
            assert!(
                w.remote.log[from..].iter().any(|r| r == "delete_file"),
                "{tag}: the delete went out"
            );
        }
        w.fs.mkdir_all(&["p6"]);
        w.remote.mount_mut("team:2").path = "p6".into();
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_seed_21045_end(&w, &e, &tag);
        assert_quiet(&mut w, &mut e, &tag);
        // After a stop the same.
        let mut e = Engine::new(e.into_store(), World::config(VolumeRules::WINDOWS))
            .expect("valid settings");
        settle(&mut w, &mut e);
        assert_seed_21045_end(&w, &e, &tag);
        // Hearth gives it a name the volume can hold: the file takes it.
        w.remote
            .client_move(&["Team", "time 10:30"], &["Team", "time.txt"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert!(w.fs.exists(&["Team", "time.txt"]), "{tag}");
    }
}

/// Seed 21045's rule while a file is on its way back, where nothing else
/// lists it: in home, the person deletes `f4.txt` while Hearth edits it
/// and renames it to a name this volume cannot hold. The edit wins over
/// the delete (3.5), so the file comes back, under the name it had. From
/// the plan that brings it back it is listed `other_name` with Hearth's
/// name, also while its download waits (here Hearth does not answer the
/// read); the listing is not left to the moment the file is back (the
/// fourth review's mutant M14: the planner's note dropped, nothing was
/// listed while it waited).
#[test]
fn seed_21045_a_file_coming_back_is_listed_with_hearths_name_while_it_waits() {
    let (mut w, mut e) = synced(21_049, VolumeRules::WINDOWS, &[(&["f4.txt"], b"c1")]);
    w.fs.remove(&["f4.txt"]);
    w.remote.client_write(&["f4.txt"], b"c2 edited on the web");
    w.remote.client_move(&["f4.txt"], &["time 10:30"]);
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "read".into(),
            503,
            "unavailable".into(),
        ));
    }
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    for _ in 0..BOUND {
        if w.remote.faults.is_empty() {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(w.remote.faults.is_empty(), "the reads were refused");
    assert!(!w.fs.exists(&["f4.txt"]), "not back yet");
    let l = listed(&e);
    assert!(
        l.iter()
            .any(|(k, p, word)| *k == ProblemKind::NameNotHoldable
                && p == "time 10:30"
                && word == "other_name"),
        "{l:?}\n{}",
        shown(&w, &e)
    );
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["f4.txt"]).as_deref(),
        Some(&b"c2 edited on the web"[..]),
        "{}",
        shown(&w, &e)
    );
    let l = listed(&e);
    assert!(
        l.len() == 1 && l[0].0 == ProblemKind::NameNotHoldable && l[0].2 == "other_name",
        "{l:?}"
    );
}

/// Seed 21045's file coming back under the name it had, where the
/// person makes a file of that name after the plan and the engine reads
/// it before the download's step. The step does not go (the name is no
/// longer free: `hearth_still_holds_it_there`); the item is planned
/// again and listed as a name another item holds (R42, the fourth
/// review's must fix 3), the person's file untouched, Hearth's entry
/// kept.
#[test]
fn seed_21045_a_file_whose_old_name_is_taken_after_the_plan_is_listed_as_a_name_clash() {
    let (mut w, mut e) = seed_21045_scene(21_048);
    w.fs.remove(&["Team (2)", "f4.txt"]);
    w.remote
        .client_move(&["Team (2)", "f4.txt"], &["Team", "time 10:30"]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team (2)"])));
    e.notify(Event::RemoteHint);
    let planned = |e: &Engine<MemStore>| {
        e.observe()
            .expect("observable")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::Download)
    };
    for _ in 0..BOUND {
        if planned(&e) {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(planned(&e), "the file is to come back\n{}", shown(&w, &e));
    w.fs.write(&["Team", "f4.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
    settle(&mut w, &mut e);
    assert_eq!(
        w.fs.read_file(&["Team", "f4.txt"]).as_deref(),
        Some(&b"mine"[..]),
        "{}",
        shown(&w, &e)
    );
    assert_eq!(
        w.remote.read_path(&["Team", "time 10:30"]).as_deref(),
        Some(&b"c2"[..])
    );
    let l = listed(&e);
    assert!(
        l.iter()
            .any(|(k, p, _)| *k == ProblemKind::NameClash && p == "Team/time 10:30"),
        "{l:?}\n{}",
        shown(&w, &e)
    );
    assert!(l.iter().all(|(k, _, _)| *k != ProblemKind::Stuck), "{l:?}");
    assert_nothing_lost(&w, &[b"c2", b"mine"]);
}

/// Seed 21045's shape for a folder, with Hearth's rename coming between
/// the plan that brings the folder back and its step (the executor's
/// look before a folder is made, `hearth_still_holds_it_there`). A
/// folder has no etag, so that look is all that tells the step its plan
/// is stale. The person deletes the empty folder `Team (2)/dir` while
/// the web moves it into `Team` (no right to delete) as `from`; the
/// device plans to make it again; then Hearth renames it to `to`, and
/// the feed tells of it before the step. Returns the world and engine
/// once that news is in, the step not yet taken.
fn seed_21045_folder_renamed_after_the_plan(
    seed: u64,
    from: &str,
    to: &str,
) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = seed_21045_scene(seed);
    w.remote.client_mkdir(&["Team (2)", "dir"]);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team (2)", "dir"]));
    w.fs.remove(&["Team (2)", "dir"]);
    w.remote.client_move(&["Team (2)", "dir"], &["Team", from]);
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team (2)"])));
    e.notify(Event::RemoteHint);
    let planned = |e: &Engine<MemStore>| {
        e.observe()
            .expect("observable")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::MkdirLocal)
    };
    for _ in 0..BOUND {
        if planned(&e) {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(
        planned(&e),
        "the folder is to be made again\n{}",
        shown(&w, &e)
    );
    w.remote.client_move(&["Team", from], &["Team", to]);
    e.wait_remote(&mut w.env(), 0).expect("no store failure");
    (w, e)
}

/// Hearth's name could not be held when the folder's return was planned
/// (under the name it had, `dir`), and can be by its step: the step is
/// planned again and the folder is made at Hearth's name, never at the
/// old one. Mutant SD3 (the base's name taken whatever Hearth's is) made
/// it at `dir` and then moved it.
#[test]
fn seed_21045_a_folder_whose_return_was_planned_under_its_old_name_takes_hearths_new_name() {
    let (mut w, mut e) = seed_21045_folder_renamed_after_the_plan(21_046, "what?", "what");
    for _ in 0..BOUND {
        assert!(
            !w.fs.exists(&["Team", "dir"]),
            "made under a name Hearth no longer gives it\n{}",
            shown(&w, &e)
        );
        if matches!(
            step_or_wake(&mut w, &mut e),
            crate::engine::StepOutcome::Idle { .. }
        ) {
            break;
        }
    }
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "what"]), "{}", shown(&w, &e));
    assert!(!w.fs.exists(&["Team", "dir"]), "{}", shown(&w, &e));
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// The other way: Hearth's name could be held when the return was
/// planned (`what`), and by the step it is one the volume cannot hold.
/// The step is planned again and the folder comes back under the name
/// it had (`dir`), listed `other_name`, as seed 21045's file does.
/// Mutant SD4 (any planned name taken where Hearth's cannot be held)
/// made it at `what`, a name it never had here and Hearth no longer
/// gives.
#[test]
fn seed_21045_a_folder_whose_return_was_planned_under_hearths_name_comes_back_under_its_old_name() {
    let (mut w, mut e) = seed_21045_folder_renamed_after_the_plan(21_047, "what", "what?");
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["Team", "dir"]), "{}", shown(&w, &e));
    assert!(!w.fs.exists(&["Team", "what"]), "{}", shown(&w, &e));
    assert_eq!(
        listed(&e),
        [(
            ProblemKind::NameNotHoldable,
            "Team/dir".to_owned(),
            "other_name".to_owned()
        )],
        "{}",
        shown(&w, &e)
    );
    assert!(w.remote.id_at(&["Team", "what?"]).is_some());
}

/// The lead's question of 2026-12-05, pinned as the engine answers it
/// (it passed before): a FOLDER with files that Hearth moves into a
/// folder this device cannot hold stays at its synced place with what
/// is in it, listed `other_name` with Hearth's place; its contents sync
/// by identity both ways, new files on either side included; and the
/// move is followed when the folder above gets a name the device can
/// hold (R10, R42's fourth point; seed 20983's rule for a folder).
#[test]
fn seed_20983_a_folder_moved_into_a_folder_the_device_cannot_hold_stays_and_syncs_what_it_holds() {
    let (mut w, mut e) = synced(
        20_990,
        VolumeRules::WINDOWS,
        &[(&["dir", "a.txt"], b"a"), (&["dir", "sub", "b.txt"], b"b")],
    );
    w.remote.client_mkdir(&["what?"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_move(&["dir"], &["what?", "dir"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let waits = |e: &Engine<MemStore>| {
        let l = e.observe().expect("ok").problems;
        l.len() == 2
            && l.iter().any(|p| {
                p.path == "dir"
                    && p.kind == ProblemKind::NameNotHoldable
                    && p.reason.starts_with("other_name:")
                    && p.reason.contains("what?/dir")
            })
            && l.iter()
                .any(|p| p.path == "what?" && p.kind == ProblemKind::NameNotHoldable)
    };
    assert!(waits(&e), "{}", shown(&w, &e));
    assert_eq!(
        w.fs.read_file(&["dir", "sub", "b.txt"]).as_deref(),
        Some(&b"b"[..])
    );
    assert_quiet(&mut w, &mut e, "waiting");
    // Both ways, edits and new files.
    w.fs.write(&["dir", "a.txt"], b"a edited here");
    w.fs.write(&["dir", "new.txt"], b"new here");
    w.remote
        .client_write(&["what?", "dir", "sub", "b.txt"], b"b from the web");
    w.remote
        .client_write(&["what?", "dir", "web.txt"], b"web new");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["dir"])));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(waits(&e), "{}", shown(&w, &e));
    let want: BTreeMap<String, Vec<u8>> = [
        ("a.txt", &b"a edited here"[..]),
        ("new.txt", b"new here"),
        ("sub/b.txt", b"b from the web"),
        ("web.txt", b"web new"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_vec()))
    .collect();
    let under = |m: BTreeMap<String, Vec<u8>>, prefix: &str| -> BTreeMap<String, Vec<u8>> {
        m.into_iter()
            .filter_map(|(k, v)| k.strip_prefix(prefix).map(|k| (k.to_owned(), v)))
            .collect()
    };
    assert_eq!(under(w.fs.user_files(), "dir/"), want);
    assert_eq!(under(w.remote.files(), "what?/dir/"), want);
    assert_empty(&conflict_copies(&w));
    // The folder above gets a name the device can hold: followed.
    w.remote.client_move(&["what?"], &["what"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(under(w.fs.user_files(), "what/dir/"), want);
}

/// A volume with Windows' rules for names that keeps two forms of one
/// name side by side (the simulator's FAT).
const WINDOWS_NAMES_BOTH_FORMS: VolumeRules = VolumeRules {
    windows_names: true,
    ..VolumeRules::LINUX
};

/// The simulator's seed 21773: two files whose names are one name in NFC
/// (the Ångström sign and a composed Å) on a volume that keeps both. One
/// goes up; the other, a second spelling of that name, is listed
/// `name_clash` by its path. Hearth then moves the first away (renamed
/// within the folder, or moved out of it), and the engine follows: the
/// name is free in the folder, and the second spelling goes up, nothing
/// listed. Before, it stayed listed for good: nothing read the folder
/// again after the engine's own move of the holder.
#[test]
fn seed_21773_a_second_spelling_goes_up_when_the_holder_of_its_name_leaves() {
    for (rules, to) in [
        (VolumeRules::LINUX, &["d1", "other.txt"][..]),
        (VolumeRules::LINUX, &["time 10:30"][..]),
        // Windows' names on a volume that keeps both forms, as the
        // simulator's FAT does.
        (WINDOWS_NAMES_BOTH_FORMS, &["d1", "other.txt"][..]),
        (WINDOWS_NAMES_BOTH_FORMS, &["time 10:30"][..]),
    ] {
        let (mut w, mut e) = setup(21_773, rules);
        w.remote.client_mkdir(&["d1"]);
        settle(&mut w, &mut e);
        w.fs.write(&["d1", "\u{212b}ngstr\u{f6}m"], b"c6");
        w.fs.write(&["d1", "\u{c5}ngstr\u{f6}m"], b"c7");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["d1"])));
        settle(&mut w, &mut e);
        let l = listed(&e);
        assert!(
            l.iter().any(|(k, _, _)| *k == ProblemKind::NameClash),
            "one is a second spelling: {l:?}\n{}",
            shown(&w, &e)
        );
        let up = w
            .remote
            .files()
            .into_iter()
            .find(|(p, _)| p.starts_with("d1/"))
            .map(|(p, _)| p)
            .expect("one went up");
        let name = up.trim_start_matches("d1/").to_owned();
        w.remote.client_move(&["d1", name.as_str()], to);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        // Nothing is listed as a clash any more, and both contents are on
        // Hearth. (Moved out under a name the volume cannot hold, the
        // first is listed `other_name` where it now stands: R10.)
        let l = listed(&e);
        assert!(
            l.iter().all(|(k, _, _)| *k != ProblemKind::NameClash),
            "to {to:?}: {l:?}\n{}",
            shown(&w, &e)
        );
        let on_hearth: Vec<Vec<u8>> = w.remote.files().into_values().collect();
        assert!(
            on_hearth.contains(&b"c6".to_vec()) && on_hearth.contains(&b"c7".to_vec()),
            "to {to:?}: both went up\n{}",
            shown(&w, &e)
        );
        assert_empty(&guarantees::i8_converged(&e.observe().expect("ok")));
    }
}

/// The simulator's seed 21612: the person's edit of `n1` is going up in a
/// session when another device makes `n1` a folder on Hearth (the file's
/// entry deleted, a folder made at its name); the person then renames the
/// file to a blank name (a no-break space), which Hearth refuses. By the
/// rows the edited file is a new item under a name Hearth refuses
/// (listed, kept), the deleted entry's base goes, and Hearth's folder
/// comes down at the name the file left.
#[test]
fn seed_21612_an_edit_renamed_to_a_blank_name_while_hearth_made_its_name_a_folder() {
    let mut cfg = World::config(VolumeRules::MACOS);
    cfg.small_file_max = 8;
    cfg.chunk_size = 4;
    let mut w = World::new(21_612, VolumeRules::MACOS);
    let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
    w.remote.client_write(&["n1"], b"c1 the first content");
    settle(&mut w, &mut e);
    w.fs.write(&["n1"], b"c2 the device's edit, long enough");
    e.notify(Event::FolderChanged(LocalPath::root()));
    let from = w.remote.log.len();
    for _ in 0..BOUND {
        if w.remote.log[from..].iter().any(|r| r == "upload_chunk") {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(
        w.remote.log[from..].iter().any(|r| r == "upload_chunk"),
        "a session is open"
    );
    w.remote.client_delete(&["n1"]);
    w.remote.client_write(&["n1", "inner.txt"], b"c3");
    w.fs.rename(&["n1"], &["\u{a0}"]);
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let obs = e.observe().expect("ok");
    let stale: Vec<_> = obs
        .nodes
        .iter()
        .filter(|n| n.synced.is_some() && n.remote.is_none())
        .collect();
    // No base of the entry Hearth deleted is left: not on a node of its
    // own, nor on the node of the edited file (now a new item).
    assert!(stale.is_empty(), "{stale:#?}");
    assert_eq!(
        w.fs.read_file(&["n1", "inner.txt"]).as_deref(),
        Some(&b"c3"[..]),
        "Hearth's folder came down\n{}",
        shown(&w, &e)
    );
    assert_eq!(
        w.fs.read_file(&["\u{a0}"]).as_deref(),
        Some(&b"c2 the device's edit, long enough"[..]),
        "the edit is kept"
    );
    assert!(
        listed(&e).iter().any(|(_, p, _)| p == "\u{a0}"),
        "{:?}",
        listed(&e)
    );
    assert_empty(&guarantees::i8_converged(&obs));
}
