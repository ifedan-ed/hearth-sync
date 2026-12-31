//! E144, Maintainer's ruling of 2026-12-30 ("easiest, server as source of
//! truth"): a share withdrawn and given again while its old folder is still
//! on the device comes from Hearth as it is now. The old folder is set
//! aside whole in `.hearthsync/recovered/`, listed once, and nothing of it
//! is sent. Joined by content, as before, what was deleted or renamed on
//! Hearth meanwhile came back for everyone (the trial of 2026-12-29: 81
//! old names).

use super::*;
use crate::engine::{Event, PauseReason};
use crate::fs::FsError;
use crate::ids::{Hash, RemoteId};
use crate::tree::ProblemKind;

/// Every content of the old folder at the time the share is back.
const OLD: [&[u8]; 5] = [b"a edited here", b"b by ada", b"gone", b"mine", b"kept"];

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    let seen = e.observe().expect("observable").problems;
    seen.into_iter().map(|p| (p.kind, p.path)).collect()
}

fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    let cfg = e.config().clone();
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

/// `Team` synced, then withdrawn; Ada and the device's person both work on;
/// then the share is back (under `id`), and the device has not heard yet.
fn back_again(seed: u64, id: &str) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    let files: [(&[&str], &[u8]); 4] = [
        (&["Team", "a.txt"], b"a by ada"),
        (&["Team", "d", "b.txt"], b"b by ada"),
        (&["Team", "gone.txt"], b"gone"),
        (&["Team", "kept.txt"], b"kept"),
    ];
    for (p, b) in files {
        w.remote.client_write(p, b);
    }
    w.remote.client_write(&["own.txt"], b"own");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.mount_mut("share:1").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), [(ProblemKind::MountGone, "Team".into())]);
    w.fs.write(&["Team", "a.txt"], b"a edited here");
    w.fs.write(&["Team", "d", "mine.txt"], b"mine");
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    // Back before the device hears of anything: what Ada did while it was
    // away is then in the mount as it comes.
    let m = w.remote.mount_mut("share:1");
    m.id = id.into();
    m.listed = true;
    w.remote.client_delete(&["Team", "gone.txt"]);
    w.remote
        .client_move(&["Team", "d", "b.txt"], &["Team", "b2.txt"]);
    w.remote.client_write(&["Team", "new.txt"], b"new by ada");
    e.notify(Event::RemoteHint);
    (w, e)
}

/// The two trees as they are to end: Hearth's unchanged, the device's the
/// same, and every old content kept.
fn hearth_won(w: &World, e: &Engine<MemStore>, before: &BTreeMap<String, Vec<u8>>, what: &str) {
    assert_eq!(&w.remote.files(), before, "{what}: Hearth was changed");
    let l = listed(e);
    assert_eq!(&w.fs.user_files(), before, "{what}: the device, {l:?}");
    assert_converged(w, e);
    let all: BTreeSet<Hash> = w.fs.files().into_iter().map(|f| f.hash).collect();
    for c in OLD {
        assert!(all.contains(&Hash::of(c)), "{what}: {c:?} is lost");
    }
}

/// Settles over `minutes`, answering a stop for the root as a host does.
fn minutes_later(w: &mut World, e: &mut Engine<MemStore>, minutes: usize) {
    for _ in 0..minutes {
        w.clock.advance(61_000_000_000);
        for _ in 0..20 {
            match run_to_idle(e, w, BOUND).expect("no store failure") {
                Settled::Idle { .. } => break,
                Settled::Paused(PauseReason::RootUnavailable) => e.resume(),
                other => panic!("did not settle: {other:?}"),
            }
        }
    }
}

const WRITES: [&str; 6] = [
    "create_file",
    "replace_content",
    "make_folder",
    "move",
    "delete_file",
    "delete_folder",
];

#[test]
fn a_share_given_again_comes_from_hearth_and_the_old_folder_is_set_aside() {
    for (seed, id) in [(14_400, "share:1"), (14_401, "share:2")] {
        let (mut w, mut e) = back_again(seed, id);
        let before = w.remote.files();
        let from = w.remote.log.len();
        settle(&mut w, &mut e);
        hearth_won(&w, &e, &before, id);
        let sent: Vec<_> = w.remote.log[from..]
            .iter()
            .filter(|r| WRITES.contains(&r.as_str()))
            .collect();
        assert!(sent.is_empty(), "{id}: {sent:?}");
        // Whole, in one place, listed once; also after a start.
        for round in ["at once", "after a start"] {
            let o = e.observe().expect("observable");
            assert_eq!(o.recovered.len(), 1, "{id}, {round}: {:?}", o.recovered);
            assert_eq!(o.recovered[0].original_path.display(), "Team");
            let place = o.recovered[0].path.clone();
            assert_eq!(
                listed(&e),
                [(ProblemKind::Recovered, place.display())],
                "{id}, {round}"
            );
            let kept = w.fs.files();
            let kept = kept.iter().filter(|f| f.path.0.starts_with(&place.0));
            assert_eq!(kept.count(), OLD.len(), "{id}, {round}");
            e = restarted(e);
            settle(&mut w, &mut e);
            hearth_won(&w, &e, &before, id);
        }
        // From now on it is a share as any other.
        w.fs.write(&["Team", "after.txt"], b"after");
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["Team", "after.txt"]).as_deref(),
            Some(&b"after"[..])
        );
        assert_converged(&w, &e);
    }
}

/// A refused disk call anywhere on the way: the share waits, nothing is
/// sent, and it comes when the disk lets the old folder go.
#[test]
fn a_refusal_while_the_old_folder_is_set_aside_changes_nothing_on_hearth() {
    for error in [FsError::PermissionDenied, FsError::InUse] {
        for at in 0..60 {
            let what = format!("{error:?} at {at}");
            let (mut w, mut e) = back_again(14_410, "share:1");
            let before = w.remote.files();
            w.fs.fail_at = Some((w.fs.calls.len() + at, error.clone()));
            minutes_later(&mut w, &mut e, 1);
            let hit = w.fs.fail_at.take().is_none();
            assert_eq!(w.remote.files(), before, "{what}: Hearth was changed");
            e.notify(Event::WatcherOverflow);
            minutes_later(&mut w, &mut e, 65);
            hearth_won(&w, &e, &before, &what);
            if !hit {
                break;
            }
        }
    }
}

/// The program is stopped after any step on the way.
#[test]
fn a_stop_while_the_old_folder_is_set_aside_changes_nothing_on_hearth() {
    for steps in 0..40 {
        let what = format!("stopped after {steps} steps");
        let (mut w, mut e) = back_again(14_420, "share:2");
        let before = w.remote.files();
        for _ in 0..steps {
            let _ = step_or_wake(&mut w, &mut e);
        }
        e = restarted(e);
        settle(&mut w, &mut e);
        hearth_won(&w, &e, &before, &what);
        let kept = e.observe().expect("observable").recovered.len();
        assert_eq!(kept, 1, "{what}");
    }
}

/// Two old folders of one share, each left at another place: the one that
/// stands where Hearth puts the share makes way, whichever left last; the
/// other stays where it is.
#[test]
fn an_older_left_folder_at_the_place_makes_way_too() {
    for ids in [["share:1"; 3], ["share:1", "share:2", "share:3"]] {
        let what = format!("{ids:?}");
        let (mut w, mut e) = setup(14_430, VolumeRules::LINUX);
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "a.txt"], b"first");
        settle(&mut w, &mut e);
        let mut now_id = "share:1";
        let mut at = "Team";
        for (id, place) in [(ids[1], "Other"), (ids[2], "Team")] {
            w.remote.mount_mut(now_id).listed = false;
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            w.fs.write(&[at, "mine.txt"], at.as_bytes());
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            let m = w.remote.mount_mut(now_id);
            m.id = id.into();
            m.path = place.into();
            m.listed = true;
            (now_id, at) = (id, place);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
        }
        let there = w.remote.files();
        assert_eq!(there.keys().collect::<Vec<_>>(), ["Team/a.txt"], "{what}");
        let here = w.fs.user_files();
        let names: Vec<_> = here.keys().map(String::as_str).collect();
        let want = ["Other/a.txt", "Other/mine.txt", "Team/a.txt"];
        assert_eq!(names, want, "{what}: {:?}", listed(&e));
        let kinds: Vec<_> = listed(&e).into_iter().map(|(k, _)| k).collect();
        assert_eq!(kinds.len(), 2, "{what}: {kinds:?}");
        assert!(kinds.contains(&ProblemKind::MountGone), "{what}: {kinds:?}");
        assert!(kinds.contains(&ProblemKind::Recovered), "{what}: {kinds:?}");
        assert_nothing_lost(&w, &[b"first", b"Team", b"Other"]);
    }
}

/// The old folder cannot be moved for as long as a program holds it: the
/// share waits, listed where the folder stands, with nothing sent. It comes
/// by itself within minutes of the folder being let go, told of nothing.
#[test]
fn a_share_waits_while_its_old_folder_cannot_be_set_aside() {
    let (mut w, mut e) = back_again(14_440, "share:2");
    let before = w.remote.files();
    let team = crate::names::LocalPath::from_strs(&["Team"]);
    w.fs.in_use.push(team);
    for _ in 0..3 {
        // It tries again each minute, so it is never without a timer near.
        for _ in 0..300 {
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(w.remote.files(), before, "Hearth was changed");
        assert_eq!(listed(&e), [(ProblemKind::MountGone, "Team".into())]);
        let here = w.fs.read_file(&["Team", "a.txt"]);
        assert_eq!(here.as_deref(), Some(&b"a edited here"[..]));
        e = restarted(e);
    }
    w.fs.in_use.clear();
    minutes_later(&mut w, &mut e, 5);
    hearth_won(&w, &e, &before, "let go");
    assert_eq!(e.observe().expect("observable").recovered.len(), 1);
}

/// A file of the person's own, synced and then moved into the left folder:
/// Hearth keeps it (R6, the ruling of 2026-12-16), also when the folder is
/// set aside with it, and it comes down again at its place.
#[test]
fn an_own_file_moved_into_the_left_folder_stays_on_hearth() {
    for id in ["share:1", "share:2"] {
        let (mut w, mut e) = setup(14_450, VolumeRules::LINUX);
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "a.txt"], b"a by ada");
        w.remote.client_write(&["own.txt"], b"own");
        settle(&mut w, &mut e);
        let before = w.remote.files();
        w.remote.mount_mut("share:1").listed = false;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
        e.notify(Event::WatcherOverflow);
        minutes_later(&mut w, &mut e, 65);
        let own = w.remote.read_path(&["own.txt"]);
        assert_eq!(own.as_deref(), Some(&b"own"[..]), "{id}: while away");
        let m = w.remote.mount_mut("share:1");
        m.id = id.into();
        m.listed = true;
        e.notify(Event::RemoteHint);
        minutes_later(&mut w, &mut e, 65);
        assert_eq!(w.remote.files(), before, "{id}: Hearth was changed");
        assert_eq!(w.fs.user_files(), before, "{id}: {:?}", listed(&e));
        assert_converged(&w, &e);
    }
}

/// A device that was off from before the share went until after it was back
/// under the same id has seen nothing leave: it is an ordinary device that
/// was offline. What Ada deleted goes, what the person changed is sent, and
/// nothing is set aside.
#[test]
fn a_device_off_for_the_whole_time_goes_on_from_its_base() {
    let (mut w, mut e) = setup(14_460, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["Team", "gone.txt"], b"gone");
    settle(&mut w, &mut e);
    w.fs.write(&["Team", "a.txt"], b"a edited here");
    w.remote.client_delete(&["Team", "gone.txt"]);
    w.remote.mount_mut("share:1").listed = false;
    w.remote.mount_mut("share:1").listed = true;
    e = restarted(e);
    settle(&mut w, &mut e);
    assert_eq!(listed(&e), vec![]);
    let there = w.remote.files();
    assert_eq!(there.keys().collect::<Vec<_>>(), ["Team/a.txt"]);
    assert_eq!(there["Team/a.txt"], b"a edited here");
    assert_converged(&w, &e);
}

/// `Team` synced and withdrawn, with the person's own synced `own.txt` and
/// `box/in.txt` beside it.
fn withdrawn_beside_own_files(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a by ada");
    w.remote.client_write(&["own.txt"], b"own");
    w.remote.client_write(&["box", "in.txt"], b"in the box");
    settle(&mut w, &mut e);
    told(&mut w, &mut e, false);
    (w, e)
}

/// The share goes or is back, and the device hears of it and settles.
fn told(w: &mut World, e: &mut Engine<MemStore>, listed: bool) {
    w.remote.mount_mut("share:1").listed = listed;
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// The device hears that something changed on Hearth; with `off`, by being
/// started after it.
fn heard(mut e: Engine<MemStore>, off: bool) -> Engine<MemStore> {
    if off {
        return restarted(e);
    }
    e.notify(Event::RemoteHint);
    e
}

/// Hearth is as it was, the device the same, and nothing was asked to be
/// deleted or moved there.
fn hearth_untouched(
    w: &World,
    e: &Engine<MemStore>,
    before: &BTreeMap<String, Vec<u8>>,
    from: usize,
    what: &str,
) {
    let asked: Vec<_> = w.remote.log[from..]
        .iter()
        .filter(|r| r.starts_with("delete") || r.starts_with("move"))
        .collect();
    assert!(asked.is_empty(), "{what}: {asked:?}");
    assert_eq!(&w.remote.files(), before, "{what}: Hearth was changed");
    assert_eq!(&w.fs.user_files(), before, "{what}: {:?}", listed(e));
    assert_converged(w, e);
}

/// The review of E144, finding 1: the person moved their own synced file
/// and folder into the left folder, and the share is back before any read
/// has seen it. Set aside unseen, each read as deleted by the person and
/// was deleted on Hearth.
#[test]
fn own_items_moved_in_unread_stay_on_hearth() {
    for (seed, off) in [(14_470, false), (14_471, true)] {
        let what = format!("off: {off}");
        let (mut w, mut e) = withdrawn_beside_own_files(seed);
        w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
        w.fs.rename(&["box"], &["Team", "box"]);
        w.remote.mount_mut("share:1").listed = true;
        let (before, from) = (w.remote.files(), w.remote.log.len());
        if off {
            e = restarted(e);
        } else {
            e.notify(Event::RemoteHint);
            for _ in 0..100 {
                let _ = step_or_wake(&mut w, &mut e);
            }
            e.notify(Event::WatcherOverflow);
        }
        minutes_later(&mut w, &mut e, 65);
        hearth_untouched(&w, &e, &before, from, &what);
        assert_nothing_lost(&w, &[b"own", b"in the box"]);
    }
}

/// The same finding: the file was held in the left folder, and the person
/// empties that folder while the program is off.
#[test]
fn an_own_file_deleted_in_the_left_folder_unread_comes_down_again() {
    let (mut w, mut e) = withdrawn_beside_own_files(14_472);
    w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
    e.notify(Event::WatcherOverflow);
    minutes_later(&mut w, &mut e, 65);
    w.fs.remove(&["Team", "own.txt"]);
    w.fs.remove(&["Team", "a.txt"]);
    w.remote.mount_mut("share:1").listed = true;
    let (before, from) = (w.remote.files(), w.remote.log.len());
    e = restarted(e);
    minutes_later(&mut w, &mut e, 65);
    hearth_untouched(&w, &e, &before, from, "emptied");
}

/// Finding 2: the left folder's nodes had passed to the home mount, the
/// person's own file in it held, when a share arrived at its place.
#[test]
fn an_own_file_in_an_older_left_folder_stays_on_hearth() {
    let (mut w, mut e) = withdrawn_beside_own_files(14_473);
    w.remote.mount_mut("share:1").path = "Other".into();
    told(&mut w, &mut e, true);
    w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
    e.notify(Event::WatcherOverflow);
    minutes_later(&mut w, &mut e, 65);
    told(&mut w, &mut e, false);
    w.remote.mount_mut("share:1").path = "Team".into();
    let from = w.remote.log.len();
    w.remote.mount_mut("share:1").listed = true;
    let before = w.remote.files();
    e.notify(Event::RemoteHint);
    minutes_later(&mut w, &mut e, 65);
    assert_eq!(w.remote.files(), before, "Hearth was changed");
    let asked = &w.remote.log[from..];
    assert!(!asked.iter().any(|r| r.starts_with("delete")), "{asked:?}");
    let own = w.fs.read_file(&["own.txt"]);
    assert_eq!(own.as_deref(), Some(&b"own"[..]), "{:?}", listed(&e));
}

/// Finding 3: one answer has the old share gone and another in its place,
/// under an id of its own or under the old one.
#[test]
fn another_share_at_the_place_in_the_same_answer_comes_too() {
    for (id, off) in [
        ("share:5", false),
        ("share:1", false),
        ("share:5", true),
        ("share:1", true),
    ] {
        let (mut w, mut e) = setup(14_474, VolumeRules::LINUX);
        w.remote
            .add_mount("share:1", "share", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "a.txt"], b"the first");
        settle(&mut w, &mut e);
        w.fs.write(&["Team", "mine.txt"], b"mine");
        let old = w.remote.mount_mut("share:1");
        old.listed = false;
        old.id = "gone".into();
        old.path = "gone".into();
        w.remote.add_mount(id, "share", "home:8", "Team", "bob");
        w.remote.client_write(&["Team", "b.txt"], b"the second");
        let before = w.remote.files();
        e = heard(e, off);
        minutes_later(&mut w, &mut e, 5);
        assert_eq!(w.remote.files(), before, "{id}: Hearth was changed");
        assert_eq!(w.fs.user_files(), before, "{id} {off}: {:?}", listed(&e));
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"the first", b"mine", b"the second"]);
    }
}

/// Finding 4: a restore brings the share back while the person's own file
/// is held in its old folder. What the set-aside let go of does not come
/// back with the rest of the answer.
#[test]
fn a_restore_that_brings_the_share_back_keeps_the_own_file_on_hearth() {
    let (mut w, mut e) = withdrawn_beside_own_files(14_475);
    w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
    e.notify(Event::WatcherOverflow);
    minutes_later(&mut w, &mut e, 65);
    w.remote.mount_mut("share:1").listed = true;
    w.remote.new_epoch("restored");
    let (before, from) = (w.remote.files(), w.remote.log.len());
    e.notify(Event::RemoteHint);
    minutes_later(&mut w, &mut e, 65);
    hearth_untouched(&w, &e, &before, from, "restored");
}

/// Finding 5: the person gave the left folder another name. It is in
/// nobody's way and stays; the share comes beside it.
#[test]
fn a_left_folder_the_person_renamed_stays_where_it_is() {
    for off in [false, true] {
        let (mut w, mut e) = withdrawn_beside_own_files(14_476);
        w.fs.rename(&["Team"], &["Team 2025"]);
        e.notify(Event::WatcherOverflow);
        minutes_later(&mut w, &mut e, 65);
        w.remote.mount_mut("share:1").listed = true;
        let before = w.remote.files();
        e = heard(e, off);
        settle(&mut w, &mut e);
        assert_eq!(w.remote.files(), before, "Hearth was changed");
        let mut here = w.fs.user_files();
        let kept = here.remove("Team 2025/a.txt");
        assert_eq!(kept.as_deref(), Some(&b"a by ada"[..]), "off: {off}");
        assert_eq!(here, before, "off: {off}, {:?}", listed(&e));
        assert_eq!(listed(&e), [(ProblemKind::MountGone, "Team 2025".into())]);
    }
}

/// Finding 6: another left folder stands inside the old one. It goes along,
/// and its own share comes too when it is back.
#[test]
fn a_left_folder_inside_the_old_one_goes_along() {
    for off in [false, true] {
        let (mut w, mut e) = withdrawn_beside_own_files(14_477);
        w.remote
            .add_mount("share:7", "share", "home:7", "Club", "bob");
        w.remote.client_write(&["Club", "c.txt"], b"c by bob");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.remote.mount_mut("share:7").listed = false;
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.fs.rename(&["Club"], &["Team", "Club"]);
        e.notify(Event::WatcherOverflow);
        minutes_later(&mut w, &mut e, 65);
        w.remote.mount_mut("share:1").listed = true;
        for _ in 0..2 {
            let (before, from) = (w.remote.files(), w.remote.log.len());
            e = heard(e, off);
            minutes_later(&mut w, &mut e, 65);
            hearth_untouched(&w, &e, &before, from, "one inside the other");
            assert_nothing_lost(&w, &[b"c by bob", b"a by ada"]);
            w.remote.mount_mut("share:7").listed = true;
        }
    }
}

/// Two shares are back in one answer: each old folder is moved in a step of
/// its own, and both shares come.
#[test]
fn two_shares_back_at_once_both_come() {
    let (mut w, mut e) = withdrawn_beside_own_files(14_478);
    w.remote
        .add_mount("share:7", "share", "home:7", "Club", "bob");
    w.remote.client_write(&["Club", "c.txt"], b"c by bob");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.mount_mut("share:7").listed = false;
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.mount_mut("share:1").listed = true;
    w.remote.mount_mut("share:7").listed = true;
    let (before, from) = (w.remote.files(), w.remote.log.len());
    e.notify(Event::RemoteHint);
    let there = |w: &World| {
        let tops = [["Team"], ["Club"]];
        tops.iter().filter(|p| w.fs.exists(&p[..])).count()
    };
    let mut fewest = there(&w);
    for _ in 0..200 {
        let was = there(&w);
        let _ = e.step(&mut w.env()).expect("no store failure");
        assert!(was <= there(&w) + 1, "two folders moved in one step");
        fewest = fewest.min(there(&w));
    }
    assert!(fewest < 2, "no old folder was moved");
    settle(&mut w, &mut e);
    hearth_untouched(&w, &e, &before, from, "two at once");
    assert_eq!(e.observe().expect("observable").recovered.len(), 2);
}

/// The second review of E144, finding 1: Hearth names the home mount by
/// another id while the program is off. It is no share that left: the sync
/// root goes on syncing.
#[test]
fn the_home_mount_under_another_id_after_a_start_goes_on_syncing() {
    for off in [false, true] {
        let (mut w, mut e) = setup(14_480, VolumeRules::LINUX);
        w.remote.client_write(&["own.txt"], b"own");
        settle(&mut w, &mut e);
        w.remote.mount_mut("home").id = "home:new".into();
        e = heard(e, off);
        settle(&mut w, &mut e);
        w.fs.write(&["after.txt"], b"after");
        e.notify(Event::WatcherOverflow);
        minutes_later(&mut w, &mut e, 5);
        let sent = w.remote.read_path(&["after.txt"]);
        assert_eq!(
            sent.as_deref(),
            Some(&b"after"[..]),
            "off: {off}, {:?}",
            listed(&e)
        );
        assert_converged(&w, &e);
    }
}

/// The second review, finding 2: the person's own file, held in the left
/// folder and edited there, while that folder cannot be moved. Nothing in
/// it is compared or written meanwhile, and nothing is sent. Also where
/// only another file in it is open (NTFS): the folder cannot be moved, but
/// the own file could be, and without its base it was moved out.
#[test]
fn an_edited_own_file_waits_untouched_in_a_folder_that_cannot_be_moved() {
    for held in [&["Team"][..], &["Team", "a.txt"][..]] {
        let (mut w, mut e) = withdrawn_beside_own_files(14_481);
        w.fs.open_files_pin_folders = true;
        w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
        e.notify(Event::WatcherOverflow);
        minutes_later(&mut w, &mut e, 65);
        w.fs.write(&["Team", "own.txt"], b"own, edited in Team");
        w.fs.in_use.push(crate::names::LocalPath::from_strs(held));
        w.remote.mount_mut("share:1").listed = true;
        let (before, here) = (w.remote.files(), w.fs.user_files());
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        for _ in 0..900 {
            let _ = step_or_wake(&mut w, &mut e);
            assert_eq!(w.remote.files(), before, "{held:?}: Hearth was changed");
            assert_eq!(w.fs.user_files(), here, "{held:?}: {:?}", listed(&e));
        }
        w.fs.in_use.clear();
        let from = w.remote.log.len();
        minutes_later(&mut w, &mut e, 65);
        hearth_untouched(&w, &e, &before, from, "let go");
        assert_nothing_lost(&w, &[b"own, edited in Team"]);
    }
}

// ----- the moment of the rename itself (2026-12-31) -----

/// The share is back over its left folder, and in the moment between the
/// engine's look through that folder and its rename the person moves
/// `what`, their own and synced, into it. Nothing has run yet.
fn carried_in_at_the_rename(
    seed: u64,
    what: &str,
    then_fails: Option<(&'static str, FsError)>,
) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = withdrawn_beside_own_files(seed);
    let at = crate::names::LocalPath::from_strs;
    w.fs.at_rename = Some(crate::testkit::AtRename {
        of: at(&["Team"]),
        carried: (at(&[what]), at(&["Team", what])),
        then_fails,
    });
    w.remote.mount_mut("share:1").listed = true;
    e.notify(Event::RemoteHint);
    (w, e)
}

/// Where the old folder is kept, from a run without a fault.
fn kept_at(mut w: World, mut e: Engine<MemStore>) -> crate::names::LocalPath {
    settle(&mut w, &mut e);
    let kept = e.observe().expect("observable").recovered;
    assert_eq!(kept.len(), 1, "{kept:?}");
    kept[0].path.clone()
}

/// The program is stopped and started again, and `minutes` pass.
fn started_again(w: &mut World, e: Engine<MemStore>, minutes: usize) -> Engine<MemStore> {
    let mut e = restarted(e);
    minutes_later(w, &mut e, minutes);
    e
}

/// Runs until the store fails its write number `at`, as a stop there: the
/// step ends with that batch lost. None when it rests before.
fn stopped_at_write(w: &mut World, mut e: Engine<MemStore>, at: usize) -> Option<Engine<MemStore>> {
    use crate::store::Store;
    e.store_mut().fail_writes_after(Some(at));
    if run_to_idle(&mut e, w, BOUND).is_ok() {
        return None;
    }
    let cfg = e.config().clone();
    let mut store = e.into_store();
    store.fail_writes_after(None);
    Some(Engine::new(store, cfg).expect("valid settings"))
}

/// `what`, carried into the old folder at its rename, is still the same
/// entry on Hearth and is back on the device; and what the person does
/// delete is deleted there.
fn own_item_kept_and_deletes_go(
    w: &mut World,
    e: &mut Engine<MemStore>,
    (before, ids, from): &(BTreeMap<String, Vec<u8>>, [Option<RemoteId>; 2], usize),
    what: &str,
    told: &str,
) {
    hearth_untouched(w, e, before, *from, told);
    let now = [&["own.txt"][..], &["box", "in.txt"]].map(|p| w.remote.id_at(p));
    assert_eq!(&now, ids, "{told}: another entry");
    let all: BTreeSet<Hash> = w.fs.files().into_iter().map(|f| f.hash).collect();
    assert!(all.contains(&Hash::of(b"a by ada")), "{told}");
    let other: &[&str] = if what == "box" {
        &["own.txt"]
    } else {
        &["box", "in.txt"]
    };
    w.fs.remove(other);
    e.notify(Event::WatcherOverflow);
    minutes_later(w, e, 65);
    let mut want = before.clone();
    want.remove(&other.join("/"));
    assert_eq!(
        w.remote.files(),
        want,
        "{told}: the delete, {:?}",
        listed(e)
    );
    assert_converged(w, e);
}

fn as_it_was(w: &World) -> (BTreeMap<String, Vec<u8>>, [Option<RemoteId>; 2], usize) {
    let ids = [&["own.txt"][..], &["box", "in.txt"]].map(|p| w.remote.id_at(p));
    (w.remote.files(), ids, w.remote.log.len())
}

/// The look after the rename is refused once.
#[test]
fn an_own_item_carried_in_at_the_rename_stays_when_the_look_is_refused_once() {
    for what in ["own.txt", "box"] {
        let refused = Some(("list_dir", FsError::PermissionDenied));
        let (mut w, mut e) = carried_in_at_the_rename(14_490, what, refused);
        let was = as_it_was(&w);
        minutes_later(&mut w, &mut e, 65);
        for _ in 0..2 {
            e = started_again(&mut w, e, 65);
        }
        own_item_kept_and_deletes_go(&mut w, &mut e, &was, what, what);
    }
}

/// The folder cannot be looked through where it is kept, over two starts;
/// then it can.
#[test]
fn an_own_item_carried_in_at_the_rename_stays_while_nothing_can_look() {
    for what in ["own.txt", "box"] {
        for starts in [0, 2] {
            let told = format!("{what}, {starts} starts");
            let (w, e) = carried_in_at_the_rename(14_491, what, None);
            let kept = kept_at(w, e);
            let (mut w, mut e) = carried_in_at_the_rename(14_491, what, None);
            let was = as_it_was(&w);
            w.fs.unlistable.push(kept);
            for start in 0..=starts {
                if start > 0 {
                    e = restarted(e);
                }
                // It looks again each minute, so it is never without a
                // timer near.
                for _ in 0..600 {
                    let _ = step_or_wake(&mut w, &mut e);
                }
                assert_eq!(w.remote.files(), was.0, "{told}: Hearth was changed");
            }
            w.fs.unlistable.clear();
            minutes_later(&mut w, &mut e, 65);
            own_item_kept_and_deletes_go(&mut w, &mut e, &was, what, &told);
        }
    }
}

/// The program is stopped at each of its writes, the ones right after the
/// rename among them.
#[test]
fn an_own_item_carried_in_at_the_rename_stays_over_a_stop_at_any_write() {
    for what in ["own.txt", "box"] {
        for at in 0..500 {
            let told = format!("{what}, stopped at write {at}");
            let (mut w, e) = carried_in_at_the_rename(14_492, what, None);
            let was = as_it_was(&w);
            let Some(e) = stopped_at_write(&mut w, e, at) else {
                assert!(at > 10, "never stopped");
                break;
            };
            let mut e = started_again(&mut w, e, 5);
            e = started_again(&mut w, e, 65);
            own_item_kept_and_deletes_go(&mut w, &mut e, &was, what, &told);
        }
    }
}

/// The rename is made and a flush of one of its two folders fails; some
/// steps later the power goes, which undoes the rename. What the store
/// recorded meanwhile must not have the old folder taken for new.
#[test]
fn a_rename_undone_by_a_power_cut_is_made_again() {
    let (w, e) = back_again(14_493, "share:1");
    let kept = kept_at(w, e);
    let sides = [
        ("no", None),
        ("where it is kept", kept.parent()),
        ("where it was", Some(crate::names::LocalPath::root())),
    ];
    let mut wrong = Vec::new();
    for (side, folder) in sides {
        for steps in 0..16 {
            for keep in [0, usize::MAX] {
                let told = format!("{side} flush fails, cut {steps} steps later, keep {keep}");
                let (mut w, mut e) = back_again(14_493, "share:1");
                let before = w.remote.files();
                let old = w.fs.file_id_at(&["Team"]);
                w.fs.unflushable.extend(folder.clone());
                while w.fs.file_id_at(&["Team"]) == old {
                    let _ = step_or_wake(&mut w, &mut e);
                }
                for _ in 0..steps {
                    let _ = step_or_wake(&mut w, &mut e);
                }
                let undone = w.fs.power_cut();
                w.fs.unflushable.clear();
                let cfg = e.config().clone();
                let mut store = e.into_store();
                store.lose_unsynced(keep);
                e = Engine::new(store, cfg).expect("valid settings");
                minutes_later(&mut w, &mut e, 65);
                let all: BTreeSet<Hash> = w.fs.files().into_iter().map(|f| f.hash).collect();
                let lost = OLD.iter().any(|c| !all.contains(&Hash::of(c)));
                if w.remote.files() != before || w.fs.user_files() != before || lost {
                    wrong.push(format!(
                        "{told}, {undone} undone: Hearth {:?}, here {:?}, lost {lost}, {:?}",
                        w.remote.files().keys().collect::<Vec<_>>(),
                        w.fs.user_files().keys().collect::<Vec<_>>(),
                        listed(&e)
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The folder cannot be moved, and the program is stopped at each of its
/// writes, the one between letting go of what is in the folder and taking
/// that back among them. The person's own file in it, edited there, stays
/// where it is until the folder is let go.
#[test]
fn an_edited_own_file_waits_untouched_over_a_stop_at_any_write() {
    for held in [&["Team"][..], &["Team", "a.txt"][..]] {
        for at in 0..500 {
            let told = format!("{held:?}, stopped at write {at}");
            let (mut w, mut e) = withdrawn_beside_own_files(14_494);
            w.fs.open_files_pin_folders = true;
            w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
            e.notify(Event::WatcherOverflow);
            minutes_later(&mut w, &mut e, 65);
            w.fs.write(&["Team", "own.txt"], b"own, edited in Team");
            w.fs.in_use.push(crate::names::LocalPath::from_strs(held));
            w.remote.mount_mut("share:1").listed = true;
            let (before, here) = (w.remote.files(), w.fs.user_files());
            let from = w.remote.log.len();
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            let Some(stopped) = stopped_at_write(&mut w, e, at) else {
                assert!(at > 10, "never stopped");
                break;
            };
            e = stopped;
            for _ in 0..300 {
                let _ = step_or_wake(&mut w, &mut e);
                assert_eq!(w.remote.files(), before, "{told}: Hearth was changed");
                assert_eq!(w.fs.user_files(), here, "{told}: {:?}", listed(&e));
            }
            w.fs.in_use.clear();
            minutes_later(&mut w, &mut e, 65);
            hearth_untouched(&w, &e, &before, from, &told);
            assert_nothing_lost(&w, &[b"own, edited in Team"]);
        }
    }
}

/// The person moves the old folder out of the way, or deletes it, before
/// the next try is due: the read that sees it is enough, and the share
/// comes without a wait.
#[test]
fn a_place_the_person_frees_is_taken_at_once() {
    for renamed in [true, false] {
        let (mut w, mut e) = withdrawn_beside_own_files(14_495);
        w.fs.in_use
            .push(crate::names::LocalPath::from_strs(&["Team"]));
        w.remote.mount_mut("share:1").listed = true;
        let before = w.remote.files();
        e.notify(Event::RemoteHint);
        for _ in 0..100 {
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(listed(&e), [(ProblemKind::MountGone, "Team".into())]);
        w.fs.in_use.clear();
        if renamed {
            w.fs.rename(&["Team"], &["Team 2025"]);
        } else {
            w.fs.remove(&["Team"]);
        }
        e.notify(Event::WatcherOverflow);
        // The clock stands still: no timer falls due.
        for _ in 0..300 {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        let mut here = w.fs.user_files();
        here.remove("Team 2025/a.txt");
        assert_eq!(here, before, "renamed: {renamed}, {:?}", listed(&e));
        assert_eq!(w.remote.files(), before, "Hearth was changed");
    }
}

/// Another share, still given, is moved into the old folder in the moment
/// of the rename. It is not the person's own item that comes down again:
/// what is known of it stays, so that moved back it goes on as it was, what
/// was edited in it sent and nothing deleted.
#[test]
fn a_present_share_carried_in_at_the_rename_goes_on_when_it_is_moved_back() {
    let start = || {
        let (mut w, mut e) = withdrawn_beside_own_files(14_496);
        w.remote
            .add_mount("share:7", "share", "home:7", "Club", "bob");
        w.remote.client_write(&["Club", "c.txt"], b"c by bob");
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let at = crate::names::LocalPath::from_strs;
        w.fs.at_rename = Some(crate::testkit::AtRename {
            of: at(&["Team"]),
            carried: (at(&["Club"]), at(&["Team", "Club"])),
            then_fails: None,
        });
        w.remote.mount_mut("share:1").listed = true;
        e.notify(Event::RemoteHint);
        (w, e)
    };
    let (w, e) = start();
    let kept = kept_at(w, e);
    let (mut w, mut e) = start();
    let before = w.remote.files();
    minutes_later(&mut w, &mut e, 65);
    assert_eq!(w.remote.files(), before, "Hearth was changed");
    let club = kept.join(&crate::names::LocalName(b"Club".to_vec()));
    w.fs.rename_path(&club, &crate::names::LocalPath::from_strs(&["Club"]));
    assert!(w.fs.exists(&["Club", "c.txt"]), "{:?}", listed(&e));
    w.fs.write(&["Club", "c.txt"], b"c edited here");
    e.notify(Event::WatcherOverflow);
    minutes_later(&mut w, &mut e, 65);
    let mut want = before;
    want.insert("Club/c.txt".into(), b"c edited here".to_vec());
    assert_eq!(w.remote.files(), want, "{:?}", listed(&e));
    assert_converged(&w, &e);
}

/// The person's own file is carried in at the rename while it is being
/// sent: the file on its way is not let go of under its operation.
#[test]
fn an_own_file_being_sent_as_it_is_carried_in_stays_on_hearth() {
    use crate::store::Store;
    let mut met = false;
    for steps in 0..40 {
        let told = format!("the share is back {steps} steps into the sending");
        let (mut w, mut e) = carried_in_at_the_rename(14_497, "own.txt", None);
        w.remote.mount_mut("share:1").listed = false;
        settle(&mut w, &mut e);
        w.fs.write(&["own.txt"], b"own, edited");
        e.notify(Event::WatcherOverflow);
        for _ in 0..steps {
            let _ = step_or_wake(&mut w, &mut e);
        }
        w.remote.mount_mut("share:1").listed = true;
        e.notify(Event::RemoteHint);
        for _ in 0..60 {
            let sending = e.store().op_count().expect("readable") > 0;
            let waits = w.fs.at_rename.is_some();
            let _ = step_or_wake(&mut w, &mut e);
            met |= sending && waits && w.fs.at_rename.is_none();
        }
        minutes_later(&mut w, &mut e, 65);
        let own = w.remote.read_path(&["own.txt"]);
        assert!(own.is_some(), "{told}: deleted on Hearth, {:?}", listed(&e));
        assert_nothing_lost(&w, &[b"own", b"own, edited", b"a by ada"]);
        assert_converged(&w, &e);
    }
    assert!(met, "the file was never on its way at the rename");
}

// ----- the review of the above (2026-12-31) -----

/// Steps until the old folder has been moved away, and says when it was not.
fn until_set_aside(w: &mut World, e: &mut Engine<MemStore>) -> bool {
    for _ in 0..400 {
        if w.fs.at_rename.is_none() {
            return true;
        }
        let _ = step_or_wake(w, e);
    }
    false
}

/// The person deletes what is kept in `.hearthsync/recovered/`.
fn kept_folders_deleted(w: &mut World) -> bool {
    let kept = w.fs.files().into_iter().find(|f| {
        let p = &f.path.0;
        p.len() > 4 && p[1] == crate::names::LocalName(b"recovered".to_vec())
    });
    let Some(f) = kept else {
        return false;
    };
    let top: Vec<String> = f.path.0[..4]
        .iter()
        .map(crate::names::LocalName::display)
        .collect();
    let top: Vec<&str> = top.iter().map(String::as_str).collect();
    w.fs.remove(&top);
    true
}

/// Finding 1: the file carried in at the rename has an operation under way,
/// and the watcher tells of it at once. The operation waited for the missing
/// file, the file for the look, and the look for the operation; no delete
/// of the device went out again.
#[test]
fn an_operation_on_a_file_carried_in_at_the_rename_does_not_hold_the_deletes() {
    use crate::store::Store;
    let mut met = BTreeSet::new();
    let mut wrong = Vec::new();
    for how in ["edited", "refused", "moved"] {
        for restart in [false, true] {
            for steps in 0..24 {
                let told = format!("{how}, restart {restart}, {steps} steps");
                let now = if how == "moved" {
                    "own2.txt"
                } else {
                    "own.txt"
                };
                let (mut w, mut e) = withdrawn_beside_own_files(14_500);
                let at = crate::names::LocalPath::from_strs;
                if how == "moved" {
                    w.fs.rename(&["own.txt"], &[now]);
                } else {
                    w.fs.write(&[now], b"own, edited");
                }
                if how == "refused" {
                    for _ in 0..3 {
                        w.remote
                            .faults
                            .push_back(crate::testkit::Fault::RefuseRequest(
                                "replace_content".into(),
                                503,
                                "unavailable".into(),
                            ));
                    }
                }
                e.notify(Event::WatcherOverflow);
                for _ in 0..steps {
                    let _ = step_or_wake(&mut w, &mut e);
                }
                w.fs.at_rename = Some(crate::testkit::AtRename {
                    of: at(&["Team"]),
                    carried: (at(&[now]), at(&["Team", now])),
                    then_fails: None,
                });
                w.remote.mount_mut("share:1").listed = true;
                e.notify(Event::RemoteHint);
                let mut busy = false;
                for _ in 0..400 {
                    if w.fs.at_rename.is_none() {
                        break;
                    }
                    busy = e.store().op_count().expect("readable") > 0;
                    let _ = step_or_wake(&mut w, &mut e);
                }
                assert!(w.fs.at_rename.is_none(), "{told}: not set aside");
                if busy {
                    met.insert(how);
                }
                e.notify(Event::WatcherOverflow);
                if restart {
                    e = restarted(e);
                }
                for _ in 0..1500 {
                    let _ = step_or_wake(&mut w, &mut e);
                }
                w.fs.remove(&["box", "in.txt"]);
                e.notify(Event::WatcherOverflow);
                for _ in 0..1500 {
                    let _ = step_or_wake(&mut w, &mut e);
                }
                let there = w.remote.files();
                let mut names: Vec<&str> = there.keys().map(String::as_str).collect();
                names.retain(|n| !["own.txt", "own2.txt"].contains(n));
                let own = there.len() - names.len();
                if names != ["Team/a.txt"] || own != 1 || there != w.fs.user_files() {
                    wrong.push(format!(
                        "{told}: Hearth {:?}, here {:?}, {:?}",
                        there.keys().collect::<Vec<_>>(),
                        w.fs.user_files().keys().collect::<Vec<_>>(),
                        listed(&e)
                    ));
                    continue;
                }
                assert_nothing_lost(&w, &[b"own", b"a by ada"]);
                settle(&mut w, &mut e);
                assert_converged(&w, &e);
            }
        }
    }
    assert_eq!(met.len(), 3, "never under way at the rename: {met:?}");
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Finding 2: the person's own file was moved into the left folder before
/// the share came back, seen by a read or not. The program stops at any
/// write, or the look after the rename is refused, and the person deletes
/// the kept folder. That deletes nothing on Hearth.
#[test]
fn an_own_file_in_a_kept_folder_that_is_deleted_stays_on_hearth() {
    let start = |read: bool| {
        let (mut w, mut e) = withdrawn_beside_own_files(14_501);
        w.fs.rename(&["own.txt"], &["Team", "own.txt"]);
        if read {
            e.notify(Event::WatcherOverflow);
            minutes_later(&mut w, &mut e, 5);
        }
        w.remote.mount_mut("share:1").listed = true;
        (w, restarted(e))
    };
    for read in [false, true] {
        let mut deleted = 0;
        for at in 0..500 {
            let told = format!("read {read}, stopped at write {at}");
            let (mut w, e) = start(read);
            let was = as_it_was(&w);
            let Some(e) = stopped_at_write(&mut w, e, at) else {
                break;
            };
            deleted += usize::from(kept_folders_deleted(&mut w));
            let mut e = started_again(&mut w, e, 65);
            own_item_kept_and_deletes_go(&mut w, &mut e, &was, "own.txt", &told);
        }
        assert!(deleted > 0, "never stopped with the folder kept");
        let (w, e) = start(read);
        let kept = kept_at(w, e);
        let (mut w, mut e) = start(read);
        let was = as_it_was(&w);
        w.fs.unlistable.push(kept);
        for _ in 0..200 {
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert!(kept_folders_deleted(&mut w));
        w.fs.unlistable.clear();
        e.notify(Event::WatcherOverflow);
        minutes_later(&mut w, &mut e, 65);
        let told = format!("read {read}, not looked through");
        own_item_kept_and_deletes_go(&mut w, &mut e, &was, "own.txt", &told);
    }
}

/// The same with a name that no read takes in (ignored, or not UTF-8), and
/// with the folder held for a while: the share comes in the end, and
/// nothing is deleted on Hearth.
#[test]
fn an_unread_item_in_the_left_folder_does_not_keep_the_share_away() {
    for name in [&b"own.txt"[..], b"own.tmp", b"own\xff.txt"] {
        for held in [false, true] {
            let told = format!("{name:?}, held {held}");
            let (mut w, mut e) = withdrawn_beside_own_files(14_502);
            let at = crate::names::LocalPath::from_strs;
            let to = at(&["Team"]).join(&crate::names::LocalName(name.to_vec()));
            w.fs.rename_path(&at(&["own.txt"]), &to);
            w.remote.mount_mut("share:1").listed = true;
            let was = as_it_was(&w);
            if held {
                w.fs.in_use.push(at(&["Team"]));
            }
            e.notify(Event::RemoteHint);
            for _ in 0..300 {
                let _ = step_or_wake(&mut w, &mut e);
                assert_eq!(w.remote.files(), was.0, "{told}: Hearth was changed");
            }
            w.fs.in_use.clear();
            minutes_later(&mut w, &mut e, 65);
            own_item_kept_and_deletes_go(&mut w, &mut e, &was, "own.txt", &told);
        }
    }
}

/// A share in `Projects`, back over its left folder.
fn back_in_projects(seed: u64) -> (World, Engine<MemStore>, crate::names::LocalPath) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote.client_write(&["Projects", "p.txt"], b"p");
    w.remote
        .add_mount("share:1", "share", "home:9", "Projects/Team", "ada");
    w.remote
        .client_write(&["Projects", "Team", "a.txt"], b"a by ada");
    settle(&mut w, &mut e);
    told(&mut w, &mut e, false);
    w.remote.mount_mut("share:1").listed = true;
    let team = crate::names::LocalPath::from_strs(&["Projects", "Team"]);
    let nowhere = crate::names::LocalPath::from_strs(&["nothing"]);
    w.fs.at_rename = Some(crate::testkit::AtRename {
        of: team.clone(),
        carried: (nowhere.clone(), nowhere),
        then_fails: None,
    });
    e.notify(Event::RemoteHint);
    (w, e, team)
}

/// A file the person makes now goes up.
fn still_syncs(w: &mut World, e: &mut Engine<MemStore>, told: &str) {
    w.fs.write(&["later.txt"], b"later");
    e.notify(Event::WatcherOverflow);
    for _ in 0..400 {
        let _ = step_or_wake(w, e);
    }
    let sent = w.remote.read_path(&["later.txt"]);
    assert_eq!(
        sent.as_deref(),
        Some(&b"later"[..]),
        "{told}: {:?}",
        listed(e)
    );
}

/// Finding 3 (b): the flush failed, the program stopped, and the folder the
/// share stood in is no folder any more or may not be read. That does not
/// stop the device.
#[test]
fn an_old_place_that_cannot_be_flushed_any_more_does_not_stop_the_device() {
    for how in ["a file", "a link", "no right"] {
        let (mut w, mut e, team) = back_in_projects(14_503);
        w.fs.unflushable.extend(team.parent());
        assert!(until_set_aside(&mut w, &mut e), "{how}");
        w.fs.unflushable.clear();
        if how == "no right" {
            w.fs.denied.extend(team.parent());
        } else {
            w.fs.rename(&["Projects"], &["Old projects"]);
            if how == "a file" {
                w.fs.write(&["Projects"], b"a note");
            } else {
                w.fs.symlink(&["Projects"], "Old projects");
            }
        }
        e = restarted(e);
        still_syncs(&mut w, &mut e, how);
    }
}

/// Finding 3 (a): the rename is flushed, only the look is refused. A flush
/// that would fail now is not asked for again.
#[test]
fn a_rename_that_is_durable_is_not_flushed_again() {
    let (w, e) = carried_in_at_the_rename(14_504, "own.txt", None);
    let kept = kept_at(w, e);
    let (mut w, mut e) = carried_in_at_the_rename(14_504, "own.txt", None);
    w.fs.unlistable.push(kept);
    assert!(until_set_aside(&mut w, &mut e));
    w.fs.unflushable.push(crate::names::LocalPath::root());
    w.clock.advance(61_000_000_000);
    still_syncs(&mut w, &mut e, "flushed once");
}

/// Finding 3 (c): the root goes away right after the rename. The engine
/// pauses for it, as for any other look at a root that is gone.
#[test]
fn a_root_gone_at_the_flush_is_a_pause() {
    use crate::engine::StepOutcome;
    let refused = Some(("sync_dir", FsError::RootUnavailable));
    let (mut w, mut e) = carried_in_at_the_rename(14_505, "own.txt", refused);
    let was = as_it_was(&w);
    assert!(until_set_aside(&mut w, &mut e));
    w.fs.set_root_present(false);
    let mut paused = false;
    for _ in 0..50 {
        let out = step_or_wake(&mut w, &mut e);
        paused |= out == StepOutcome::Paused(PauseReason::RootUnavailable);
    }
    assert!(paused, "{:?}", listed(&e));
    w.fs.set_root_present(true);
    e.resume();
    minutes_later(&mut w, &mut e, 65);
    own_item_kept_and_deletes_go(&mut w, &mut e, &was, "own.txt", "the root back");
}

/// Finding 4: while the flush fails Hearth is asked nothing, by the wait
/// neither.
#[test]
fn hearth_is_not_asked_while_a_rename_cannot_be_flushed() {
    let (mut w, mut e) = carried_in_at_the_rename(14_506, "own.txt", None);
    w.fs.unflushable.push(crate::names::LocalPath::root());
    assert!(until_set_aside(&mut w, &mut e));
    let from = w.remote.log.len();
    for _ in 0..100 {
        let _ = e.step(&mut w.env()).expect("no store failure");
        let _ = e.wait_remote(&mut w.env(), 0).expect("no store failure");
        w.clock.advance(1_000_000_000);
    }
    let asked = &w.remote.log[from..];
    assert!(asked.is_empty(), "{} requests: {asked:?}", asked.len());
}

/// Finding 5: an item held for the look says why the look waits.
#[test]
fn an_item_held_for_the_look_says_why() {
    let why = "the disk is not well";
    let failed = Some(("list_dir", FsError::Io(why.into())));
    let (mut w, mut e) = carried_in_at_the_rename(14_507, "own.txt", failed);
    assert!(until_set_aside(&mut w, &mut e));
    e.notify(Event::WatcherOverflow);
    let mut held = Vec::new();
    for _ in 0..60 {
        let _ = e.step(&mut w.env()).expect("no store failure");
        w.clock.advance(500_000_000);
        for p in e.observe().expect("observable").problems {
            if p.kind == ProblemKind::Denied && p.path == "own.txt" {
                held.push(p.reason);
            }
        }
    }
    assert!(!held.is_empty(), "never held");
    assert!(held.iter().all(|r| r.contains(why)), "{held:?}");
}

/// Two shares are back together, an own file carried into each as it is
/// set aside, with a flush or a look that fails for a while. Each folder
/// is moved in a step of its own and nothing is deleted on Hearth.
#[test]
fn two_shares_back_at_once_with_a_failed_flush_or_look() {
    for fails in ["flush", "look"] {
        for start in [false, true] {
            let told = format!("{fails}, started again {start}");
            let (mut w, mut e) = withdrawn_beside_own_files(14_508);
            w.remote
                .add_mount("share:7", "share", "home:7", "Club", "bob");
            w.remote.client_write(&["Club", "c.txt"], b"c by bob");
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            w.remote.mount_mut("share:7").listed = false;
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            w.remote.mount_mut("share:1").listed = true;
            w.remote.mount_mut("share:7").listed = true;
            let was = as_it_was(&w);
            let at = crate::names::LocalPath::from_strs;
            let then_fails = (fails == "look").then_some(("list_dir", FsError::PermissionDenied));
            if fails == "flush" {
                w.fs.unflushable.push(crate::names::LocalPath::root());
            }
            w.fs.at_rename = Some(crate::testkit::AtRename {
                of: at(&["Team"]),
                carried: (at(&["own.txt"]), at(&["Team", "own.txt"])),
                then_fails: then_fails.clone(),
            });
            e.notify(Event::RemoteHint);
            assert!(until_set_aside(&mut w, &mut e), "{told}");
            w.fs.at_rename = Some(crate::testkit::AtRename {
                of: at(&["Club"]),
                carried: (at(&["box"]), at(&["Club", "box"])),
                then_fails,
            });
            e.notify(Event::WatcherOverflow);
            for _ in 0..100 {
                let _ = step_or_wake(&mut w, &mut e);
            }
            if start {
                e = restarted(e);
            }
            w.fs.unflushable.clear();
            minutes_later(&mut w, &mut e, 65);
            assert!(w.fs.at_rename.is_none(), "{told}");
            hearth_untouched(&w, &e, &was.0, was.2, &told);
            assert_nothing_lost(&w, &[b"own", b"in the box", b"a by ada", b"c by bob"]);
            assert_eq!(e.observe().expect("observable").recovered.len(), 2);
            w.fs.remove(&["own.txt"]);
            e.notify(Event::WatcherOverflow);
            minutes_later(&mut w, &mut e, 5);
            assert!(w.remote.read_path(&["own.txt"]).is_none(), "{told}");
            assert_converged(&w, &e);
        }
    }
}

// ----- the second review (2026-12-31) -----

/// The person's new item and how its creation goes unconfirmed.
const UNCONFIRMED: [(&str, &str); 6] = [
    ("new.txt", "answer lost"),
    ("new.txt", "stopped"),
    ("new", "answer lost"),
    ("new", "stopped"),
    ("big.bin", "answer lost"),
    ("big.bin", "joining"),
];

/// A new item of the person's `(what, how)` is on its way to Hearth: `at`
/// steps on, or, for `stopped`, the program stopped at write `at` and was
/// started again; none when it had no such write.
fn new_item_unconfirmed(
    seed: u64,
    (what, how): (&str, &str),
    at: usize,
) -> Option<(World, Engine<MemStore>)> {
    let lose = |w: &mut World, request: &str| {
        let fault = crate::testkit::Fault::LoseAnswerTo(request.into());
        w.remote.faults.push_back(fault);
    };
    let (mut w, mut e) = withdrawn_beside_own_files(seed);
    match what {
        "new" => w.fs.write(&["new", "n.txt"], b"in a new folder"),
        "new.txt" => w.fs.write(&["new.txt"], b"new"),
        _ => {
            w.remote.limits.chunk_min = 1;
            let mut cfg = e.config().clone();
            cfg.small_file_max = 8;
            cfg.chunk_size = 4;
            cfg.range_size = 4;
            e = Engine::new(e.into_store(), cfg).expect("valid settings");
            settle(&mut w, &mut e);
            w.fs.write(&["big.bin"], b"new, sent in chunks");
        }
    }
    e.notify(Event::WatcherOverflow);
    if how == "stopped" {
        return stopped_at_write(&mut w, e, at).map(|e| (w, e));
    }
    match (what, how) {
        (_, "joining") => w.remote.slow_finishes = 1000,
        ("new", _) => lose(&mut w, "make_folder"),
        ("new.txt", _) => lose(&mut w, "create_file"),
        _ => lose(&mut w, "upload_finish"),
    }
    let asked = |w: &World| {
        let sent = ["make_folder", "create_file", "upload_finish"];
        w.remote
            .log
            .iter()
            .filter(|r| sent.contains(&r.as_str()))
            .count()
    };
    let before = asked(&w);
    for _ in 0..400 {
        if asked(&w) > before {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(asked(&w) > before, "{what} was never sent");
    for _ in 0..at {
        let _ = step_or_wake(&mut w, &mut e);
    }
    Some((w, e))
}

/// Hearth stops being slow, and a file still being joined is made when the
/// device gives its session up.
fn the_join_ends(w: &mut World, how: &str) {
    if how == "joining" {
        w.remote.slow_finishes = 0;
        w.remote.join_lands_on_abort = true;
    }
}

/// A: Hearth has made the person's new item, or is making it, and the
/// device does not know when the item is carried into the old folder at
/// the rename. Let go of, it was still taken for the device's own when the
/// creation was settled, and deleted on Hearth.
#[test]
fn a_new_item_not_yet_confirmed_and_carried_in_at_the_rename_stays_on_hearth() {
    use crate::store::Store;
    let mut met = BTreeSet::new();
    let mut wrong = Vec::new();
    for (what, how) in UNCONFIRMED {
        for restart in [false, true] {
            for at in 0..if how == "stopped" { 60 } else { 16 } {
                let told = format!("{what}, {how}, restart {restart}, at {at}");
                let Some((mut w, mut e)) = new_item_unconfirmed(14_509, (what, how), at) else {
                    break;
                };
                let place = crate::names::LocalPath::from_strs;
                w.fs.at_rename = Some(crate::testkit::AtRename {
                    of: place(&["Team"]),
                    carried: (place(&[what]), place(&["Team", what])),
                    then_fails: None,
                });
                w.remote.mount_mut("share:1").listed = true;
                e.notify(Event::RemoteHint);
                let mut busy = false;
                for _ in 0..400 {
                    if w.fs.at_rename.is_none() {
                        break;
                    }
                    busy = e.store().op_count().expect("readable") > 0;
                    let _ = step_or_wake(&mut w, &mut e);
                }
                assert!(w.fs.at_rename.is_none(), "{told}: not set aside");
                the_join_ends(&mut w, how);
                let mut made = w.remote.id_at(&[what]);
                if busy && (made.is_some() || how == "joining") {
                    met.insert((what, how));
                }
                e.notify(Event::WatcherOverflow);
                if restart {
                    e = restarted(e);
                }
                for _ in 0..1500 {
                    let _ = step_or_wake(&mut w, &mut e);
                    made = made.or_else(|| w.remote.id_at(&[what]));
                }
                settle(&mut w, &mut e);
                if w.remote.id_at(&[what]) != made || w.remote.files() != w.fs.user_files() {
                    wrong.push(format!(
                        "{told}: Hearth {:?}, here {:?}, {:?}",
                        w.remote.files().keys().collect::<Vec<_>>(),
                        w.fs.user_files().keys().collect::<Vec<_>>(),
                        listed(&e)
                    ));
                    continue;
                }
                assert_converged(&w, &e);
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert_eq!(met.len(), UNCONFIRMED.len(), "met only {met:?}");
}

/// E146: a big new file whose finish went unanswered, let go of like the
/// above. The device asked the session what became of it, and Hearth's
/// entry, which the feed had brought by then as nobody's, counted as an
/// answer that cannot be true: the whole of home was listed anew.
#[test]
fn e146_a_big_new_file_let_go_of_does_not_have_home_listed_anew() {
    let mut met = 0;
    let mut wrong = Vec::new();
    for how in ["answer lost", "joining"] {
        for at in 0..16 {
            let what = ("big.bin", how);
            let Some((mut w, mut e)) = new_item_unconfirmed(14_512, what, at) else {
                break;
            };
            let place = crate::names::LocalPath::from_strs;
            w.fs.at_rename = Some(crate::testkit::AtRename {
                of: place(&["Team"]),
                carried: (place(&["big.bin"]), place(&["Team", "big.bin"])),
                then_fails: None,
            });
            w.remote.mount_mut("share:1").listed = true;
            e.notify(Event::RemoteHint);
            assert!(until_set_aside(&mut w, &mut e), "{how}, at {at}");
            the_join_ends(&mut w, how);
            met += usize::from(w.remote.id_at(&["big.bin"]).is_some());
            e.notify(Event::WatcherOverflow);
            let mut anew = false;
            for _ in 0..1500 {
                let _ = step_or_wake(&mut w, &mut e);
                anew |= home_is_listed(&e);
            }
            if anew {
                wrong.push(format!("{how}, at {at}"));
            }
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
        }
    }
    assert!(met > 0, "never made before it was let go of");
    assert!(wrong.is_empty(), "home listed anew: {wrong:?}");
}

/// Whether the device is asking for the whole listing of home.
fn home_is_listed(e: &Engine<MemStore>) -> bool {
    use crate::store::Store;
    let mounts = e.store().mounts().expect("readable");
    mounts
        .iter()
        .any(|m| m.local_path.is_empty() && m.listing.is_some())
}

/// The control of the above: the person really deletes the new item while
/// its creation is not confirmed. It goes on Hearth too, as before, also
/// while an old folder is set aside.
#[test]
fn a_new_item_deleted_before_it_is_confirmed_is_deleted_on_hearth() {
    let mut met = BTreeSet::new();
    for (what, how) in UNCONFIRMED {
        for back in [false, true] {
            for restart in [false, true] {
                for at in 0..if how == "stopped" { 60 } else { 16 } {
                    let told = format!("{what}, {how}, back {back}, restart {restart}, at {at}");
                    let Some((mut w, mut e)) = new_item_unconfirmed(14_510, (what, how), at) else {
                        break;
                    };
                    if w.remote.id_at(&[what]).is_some() || how == "joining" {
                        met.insert((what, how));
                    }
                    w.fs.remove(&[what]);
                    the_join_ends(&mut w, how);
                    w.remote.mount_mut("share:1").listed = back;
                    e.notify(Event::RemoteHint);
                    e.notify(Event::WatcherOverflow);
                    if restart {
                        e = restarted(e);
                    }
                    minutes_later(&mut w, &mut e, 65);
                    assert!(
                        w.remote.id_at(&[what]).is_none(),
                        "{told}: still on Hearth, {:?}",
                        listed(&e)
                    );
                    assert!(!w.fs.exists(&[what]), "{told}: came back");
                    if back {
                        assert_converged(&w, &e);
                    }
                }
            }
        }
    }
    assert_eq!(met.len(), UNCONFIRMED.len(), "met only {met:?}");
}

/// B: the root goes away at the first flush, another folder stands there
/// when it is back, and the person confirms it. The same engine goes on.
#[test]
fn a_root_replaced_at_the_flush_and_confirmed_goes_on_syncing() {
    use crate::engine::StepOutcome;
    let refused = Some(("sync_dir", FsError::RootUnavailable));
    let (mut w, mut e) = carried_in_at_the_rename(14_511, "own.txt", refused);
    assert!(until_set_aside(&mut w, &mut e));
    w.fs = crate::testkit::FakeFs::new(VolumeRules::LINUX);
    let mut paused = false;
    for _ in 0..50 {
        let out = step_or_wake(&mut w, &mut e);
        paused |= out == StepOutcome::Paused(PauseReason::RootUnavailable);
    }
    assert!(paused, "{:?}", listed(&e));
    e.confirm_replaced_root(&mut w.env()).expect("confirmed");
    still_syncs(&mut w, &mut e, "another root, confirmed");
    settle(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["own.txt"]).as_deref(), Some(&b"own"[..]));
    assert_converged(&w, &e);
}
