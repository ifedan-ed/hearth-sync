//! Contract (o), "A mount's name" (Hearth f6fb4f35, sync-api.md 4): a
//! mount's path is a name in the folder that holds it, so a write onto it
//! is refused 409 `exists` naming the mount's root; a mount never arrives
//! on a home entry's name and takes a numbered one ("Team (2)"); a mount
//! found sitting on one is moved off it, which a device sees as any change
//! of a mount's path. The names are compared byte for byte, so `team` and
//! a mount `Team` stand side by side on Hearth, which a case-folding disk
//! cannot hold (R42).
//!
//! The test kit's Hearth keeps the rule (`FakeRemote::name_holder`).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::store::Store;
use crate::tree::{OpKind, ProblemKind};

/// The listings, as kind and path.
fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

/// How many requests of a name Hearth received.
fn sent(w: &World, name: &str) -> usize {
    w.remote.log.iter().filter(|l| *l == name).count()
}

/// (o) a: the person makes a folder `Team` with a file while a share
/// arrives at `Team` on Hearth; the device's `mkdir` reaches Hearth after
/// the share and is refused 409 `exists` with the share's root. That
/// refusal names a mount: the engine reads the mounts again, lists the
/// folder `mount_place_taken` (the lead's ruling on E49) and never sends
/// the `mkdir` again; nothing of the folder goes to Hearth.
#[test]
fn o_a_409_exists_naming_a_mount_root_is_listed_and_not_sent_again() {
    let (mut w, mut e) = setup(1501, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    w.fs.mkdir_all(&["Team"]);
    w.fs.write(&["Team", "mine.txt"], b"private");
    e.notify(Event::WatcherOverflow);
    // Step until the folder's `mkdir` is planned but not yet sent.
    let mut planned = false;
    for _ in 0..BOUND {
        if e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::MkdirRemote)
        {
            planned = true;
            break;
        }
        if matches!(step_or_wake(&mut w, &mut e), StepOutcome::Idle { .. }) {
            break;
        }
    }
    assert!(planned, "the folder's mkdir was planned");
    assert_eq!(sent(&w, "make_folder"), 0, "not sent yet");
    // The share arrives at that name before the request does.
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote
        .client_write(&["Team", "shared.txt"], b"shared by ada");
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, "make_folder"), 1, "{:?}", w.remote.log);
    assert!(
        listed(&e).contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{:?}",
        listed(&e)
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
    // Once more, and still nothing is sent (the listing waits for a
    // change of the folder).
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, "make_folder"), 1, "{:?}", w.remote.log);
    // The person moves the folder away: it goes to their own files and the
    // share comes down at its place.
    w.fs.rename(&["Team"], &["Mine"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["Mine", "mine.txt"]).as_deref(),
        Some(&b"private"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "shared.txt"]).as_deref(),
        Some(&b"shared by ada"[..])
    );
}

/// A world with a share `Team` synced, holding two files.
fn share_synced(seed: u64, rules: VolumeRules) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "d", "b.txt"], b"b by ada");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// (o) b: Hearth moves a mount to another name ("Team (2)", as it does to
/// one found on a home entry's name). The mounts answer gives the new
/// path; the share's folder is moved there on the disk with what it holds,
/// and nothing is read again from Hearth or sent to it.
#[test]
fn o_b_a_mount_whose_path_changes_is_moved_on_the_disk_with_no_download() {
    let (mut w, mut e) = share_synced(1502, VolumeRules::LINUX);
    let log = w.remote.log.len();
    w.remote.mount_mut("share:1").path = "Team (2)".into();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team (2)", "d", "b.txt"]).as_deref(),
        Some(&b"b by ada"[..])
    );
    assert!(w.fs.read_file(&["Team", "a.txt"]).is_none());
    let after: Vec<&String> = w.remote.log[log..].iter().collect();
    assert!(
        !after.iter().any(|l| *l == "read"),
        "nothing downloaded: {after:?}"
    );
    assert!(
        !after.iter().any(|l| {
            [
                "create_file",
                "make_folder",
                "move",
                "copy",
                "upload_start",
                "replace_content",
            ]
            .contains(&l.as_str())
        }),
        "nothing sent: {after:?}"
    );
}

/// (o) c: on Hearth `team` (a home folder) and a share `Team` are two names
/// and stand side by side; a case-folding disk holds one. The first on the
/// device keeps its name and syncs; the share waits on Hearth listed
/// `name_clash` (R42 with R10), nothing of either moves, and nothing of
/// the home folder goes into the share.
#[test]
fn o_c_team_beside_a_mount_team_on_a_case_folding_disk_is_listed_as_r42() {
    for (seed, rules) in [(1503, VolumeRules::MACOS), (1504, VolumeRules::WINDOWS)] {
        let (mut w, mut e) = synced(seed, rules, &[(&["team", "mine.txt"], b"mine")]);
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "a.txt"], b"a by ada");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let kinds: Vec<ProblemKind> = listed(&e).into_iter().map(|(k, _)| k).collect();
        assert!(
            kinds.contains(&ProblemKind::NameClash),
            "{rules:?}: {:?}",
            listed(&e)
        );
        assert_eq!(
            w.fs.user_files().into_iter().collect::<Vec<_>>(),
            vec![("team/mine.txt".to_owned(), b"mine".to_vec())],
            "{rules:?}: the disk holds the person's folder alone"
        );
        assert_eq!(
            w.remote.read_path(&["team", "mine.txt"]).as_deref(),
            Some(&b"mine"[..])
        );
        assert_eq!(
            w.remote.read_path(&["Team", "a.txt"]).as_deref(),
            Some(&b"a by ada"[..])
        );
        assert!(
            w.remote.read_path(&["Team", "mine.txt"]).is_none(),
            "{rules:?}: nothing of the home folder went into the share"
        );
        // The person's folder goes on syncing under its name.
        w.fs.write(&["team", "more.txt"], b"more");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["team", "more.txt"]).as_deref(),
            Some(&b"more"[..]),
            "{rules:?}"
        );
    }
}

/// E50 (the simulator's `world/c2-a-mount-on-a-home-name-is-moved-off-it`):
/// a share sat at `Team` and home held a folder `Team` too (data from
/// before (o)); at its start Hearth moves the share to `Team (2)`. The
/// device moves the share's folder to `Team (2)` with what it holds,
/// brings home's `Team` down, and lists nothing. Played three ways: the
/// device sees both at once, it first sees home's folder at the share's
/// name and then the move, or home's folder holds a file.
#[test]
fn e50_a_mount_moved_off_a_home_name_syncs_both() {
    for (seed, settle_between, file) in [
        (1505, false, false),
        (1506, true, false),
        (1507, true, true),
    ] {
        let (mut w, mut e) = share_synced(seed, VolumeRules::LINUX);
        let home: &[(&str, &[u8])] = if file {
            &[("home.txt", b"home's own")]
        } else {
            &[]
        };
        w.remote.legacy_home_folder("Team", home);
        if settle_between {
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            // Two of Hearth's names at one place: home's folder waits,
            // listed as the clash, never `Stuck` (I10).
            assert_eq!(
                listed(&e),
                vec![(ProblemKind::NameClash, "Team".into())],
                "seed {seed}"
            );
        }
        w.remote.move_mounts_off_taken_names();
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_empty(&listed(&e));
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["Team (2)", "a.txt"]).as_deref(),
            Some(&b"a by ada"[..]),
            "seed {seed}"
        );
        assert!(
            w.fs.exists(&["Team"]),
            "seed {seed}: home's own Team came down"
        );
        assert!(w.fs.read_file(&["Team", "a.txt"]).is_none(), "seed {seed}");
    }
}

/// (o) at the test kit's own door (review 2026-12-04, finding 3): a mount
/// that arrives at a name a home entry or another mount holds is placed
/// under the first free numbered name, in the folder that holds it; at a
/// free name, or in a folder Hearth does not have, it is placed as asked.
#[test]
fn o_a_mount_arriving_at_a_taken_name_takes_the_first_free_numbered_name() {
    let (mut w, _e) = setup(1509, VolumeRules::LINUX);
    w.remote.client_write(&["Team"], b"a file of home");
    w.remote.client_write(&["in", "Club", "c.txt"], b"c");
    let path = |w: &World, id: &str| {
        let m = w.remote.mounts.iter().find(|m| m.id == id);
        m.map(|m| m.path.clone())
    };
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    assert_eq!(path(&w, "share:1").as_deref(), Some("Team (2)"));
    w.remote
        .add_mount("share:2", "share", "home:9", "Team", "ada");
    assert_eq!(path(&w, "share:2").as_deref(), Some("Team (3)"));
    w.remote
        .add_mount("share:3", "share", "home:9", "in/Club", "ada");
    assert_eq!(path(&w, "share:3").as_deref(), Some("in/Club (2)"));
    w.remote
        .add_mount("share:4", "share", "home:9", "team", "ada");
    assert_eq!(
        path(&w, "share:4").as_deref(),
        Some("team"),
        "another name, byte for byte (13)"
    );
    w.remote
        .add_mount("share:5", "share", "home:9", "nowhere/Free", "ada");
    assert_eq!(path(&w, "share:5").as_deref(), Some("nowhere/Free"));
}

/// E50's other half (found with the simulator's seed 46119), in a world
/// Hearth can hold: data from before (o), the other way round. Home's
/// folder `Team` is synced on the device, and a share is then found
/// sitting at `Team` too. The share's root has no place on the device and
/// home's folder, where Hearth keeps it, never leaves: the share is listed
/// `name_clash`, never `Stuck` as a fault, and nothing of it comes down.
/// At its start Hearth moves the share to `Team (2)`; the device brings it
/// down there and lists nothing.
#[test]
fn e50_a_mount_found_on_a_synced_home_name_is_the_listed_clash_until_moved_off() {
    let (mut w, mut e) = synced(
        1508,
        VolumeRules::LINUX,
        &[(&["Team", "home.txt"], b"home's own")],
    );
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team (2)", "a.txt"], b"a by ada");
    // From before (o): the share sits on the home folder's name.
    w.remote.mount_mut("share:1").path = "Team".into();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![(ProblemKind::NameClash, "Team".into())]);
    assert_eq!(
        w.fs.user_files().keys().cloned().collect::<Vec<_>>(),
        vec!["Team/home.txt".to_owned()],
        "nothing of the share comes down into home's folder"
    );
    w.remote.move_mounts_off_taken_names();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["Team (2)", "a.txt"]).as_deref(),
        Some(&b"a by ada"[..])
    );
    assert_eq!(
        w.fs.read_file(&["Team", "home.txt"]).as_deref(),
        Some(&b"home's own"[..])
    );
}

/// (o), the server's answers at Hearth 7a2af5b1: a move onto a mount's
/// name, by parent and name, is 409 `exists` naming the mount's root (no
/// longer 403 `mount_root`). The person renames their synced folder `Mine`
/// to `Team` while a share arrives at `Team`: the move is refused, the
/// refusal's entry (the share's root) is not taken as the person's folder,
/// the mounts are read again, and the folder is listed
/// `mount_place_taken`; nothing of it goes into the share and `Mine` stays
/// where it was on Hearth.
#[test]
fn o_a_409_exists_on_a_move_onto_a_mount_name_is_listed_and_not_sent_again() {
    let (mut w, mut e) = synced(
        1508,
        VolumeRules::LINUX,
        &[(&["Mine", "mine.txt"], b"private")],
    );
    w.fs.rename(&["Mine"], &["Team"]);
    e.notify(Event::WatcherOverflow);
    let mut planned = false;
    for _ in 0..BOUND {
        if e.store()
            .ops()
            .expect("readable")
            .iter()
            .any(|o| o.kind == OpKind::MoveRemote)
        {
            planned = true;
            break;
        }
        if matches!(step_or_wake(&mut w, &mut e), StepOutcome::Idle { .. }) {
            break;
        }
    }
    assert!(planned, "the folder's move was planned");
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote
        .client_write(&["Team", "shared.txt"], b"shared by ada");
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, "move"), 1, "{:?}", w.remote.log);
    assert_eq!(
        w.remote.read_path(&["Mine", "mine.txt"]).as_deref(),
        Some(&b"private"[..]),
        "the person's folder stays where it was on Hearth"
    );
    assert!(
        w.remote.read_path(&["Team", "mine.txt"]).is_none(),
        "nothing went into the share"
    );
    assert_eq!(
        w.fs.read_file(&["Team", "mine.txt"]).as_deref(),
        Some(&b"private"[..]),
        "the folder is left as it is on the disk"
    );
    let l = listed(&e);
    assert!(
        l.contains(&(ProblemKind::MountPlaceTaken, "Team".into())),
        "{l:?}"
    );
}
