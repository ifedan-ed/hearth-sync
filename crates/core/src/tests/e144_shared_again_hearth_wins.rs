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
use crate::ids::Hash;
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
