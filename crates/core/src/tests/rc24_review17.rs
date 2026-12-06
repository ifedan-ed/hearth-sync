//! The seventeenth review's should-fix findings (docs/reviews/2026-12-06-
//! core-fixes-17.md on review-core23): F3, the 404 record's terms, and F4,
//! other terms of the round held by no test. Each scene here kills the
//! mutant it names (the reviewer's `-mkmut.py` and `-mkmut2.py`, in the
//! mutant list as R17-*); the terms answered by a reason at the code
//! instead are listed in docs/decisions.md.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::tree::{OpKind, ProblemKind};

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("ok")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn has_op(e: &Engine<MemStore>, kind: OpKind) -> bool {
    e.observe().expect("ok").ops.iter().any(|o| o.kind == kind)
}

/// Steps in place until `done` or the bound.
fn step_until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    done: impl Fn(&World, &Engine<MemStore>) -> bool,
) {
    for _ in 0..BOUND {
        if done(w, e) {
            return;
        }
        if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// F3, taken from the review: seed 22899's scene with the team mount's id
/// sorting before home's (`club:1`), so the team folder's feed is read to
/// its end first. The one 404 must wait for home's feed, which explains
/// it, not resync the team folder on the team feed alone (mutant
/// `unexpl-no-wait`).
#[test]
fn rc23_22899_with_the_team_feed_read_first() {
    let (mut w, mut e) = setup(22_899, VolumeRules::MACOS);
    w.remote
        .add_mount("club:1", "team", "club:1", "Club", "ada");
    w.remote.client_mkdir(&["d2"]);
    w.remote.client_write(&["Club", "f7.txt"], b"c5");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.fs.remove(&["Club", "f7.txt"]);
    w.fs.rename(&["d2"], &["Club", "d9"]);
    w.remote.client_delete(&["d2"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let log: Vec<&String> = w.remote.log[from..].iter().collect();
    assert!(log.iter().any(|r| *r == "move"), "the move was sent");
    assert!(
        w.fs.read_file(&["Club", "f7.txt"]).is_none(),
        "the delete was undone"
    );
    assert!(
        w.remote.read_path(&["Club", "f7.txt"]).is_none(),
        "the delete never reached Hearth"
    );
    assert!(
        !log.iter().any(|r| *r == "tree"),
        "a mount was resynced: {log:?}"
    );
}

/// The seq the engine holds for the entry named `name` of `mount`, and
/// the highest held of any entry of `other` (its storage's last number
/// while nothing there was removed or moved).
fn held_seqs(e: &Engine<MemStore>, mount: &str, name: &str, other: &str) -> (u64, u64) {
    let obs = e.observe().expect("ok");
    let held = obs
        .nodes
        .iter()
        .filter(|n| n.mount.as_str() == mount)
        .filter_map(|n| n.remote.as_ref())
        .find(|r| r.name == name)
        .map(|r| r.seq)
        .expect("held");
    let last = obs
        .nodes
        .iter()
        .filter(|n| n.mount.as_str() == other)
        .filter_map(|n| n.remote.as_ref())
        .map(|r| r.seq)
        .max()
        .expect("held");
    (held, last)
}

/// F3 (`unexpl-retain-any`): a 404 naming entries of two mounts (a move
/// from home into the team folder, refused 404 once), and the team
/// folder's cursor expires (`retention`) before its feed is read, so it
/// is listed from the start; a refused page of that listing holds the
/// listing back while the engine asks whether the 404 still waits. A
/// mount listed from the start needs no explanation: the record goes,
/// and the move is sent again and done, with no mount resynced. Kept
/// while home alone is still followed, the 404 was judged after the
/// listing on feeds that cannot explain it, and both mounts were resynced
/// without their base (`x.txt` came back down to home).
#[test]
fn rf3_a_404_whose_second_mount_is_listed_from_the_start_waits_no_more() {
    let (mut w, mut e) = setup(24_301, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "team", "club:1", "Club", "ada");
    w.remote.client_write(&["x.txt"], b"x");
    w.remote.client_write(&["Club", "c.txt"], b"c");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "move".into(),
            404,
            "not_found".into(),
        ));
    w.fs.rename(&["x.txt"], &["Club", "x.txt"]);
    e.notify(Event::WatcherOverflow);
    step_until(&mut w, &mut e, |w, _| {
        w.remote.log[from..].iter().any(|r| r == "move")
    });
    assert!(w.remote.faults.is_empty(), "the move was refused 404");
    // The team folder's storage moves on and its older numbers expire:
    // its feed answers `cursor_expired` (`retention`), and its listing's
    // first page is refused once.
    w.remote.client_write(&["Club", "n.txt"], b"n");
    w.remote.expire_markers();
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "tree".into(),
            503,
            "unavailable".into(),
        ));
    settle(&mut w, &mut e);
    let log: Vec<&String> = w.remote.log[from..].iter().collect();
    assert_eq!(
        log.iter().filter(|r| **r == "move").count(),
        2,
        "the move was sent again: {log:?}"
    );
    assert_eq!(
        log.iter().filter(|r| **r == "tree").count(),
        2,
        "only the team folder's listing (refused once, then read): {log:?}"
    );
    assert!(w.remote.read_path(&["x.txt"]).is_none(), "x.txt left home");
    assert_eq!(
        w.remote.read_path(&["Club", "x.txt"]).as_deref(),
        Some(&b"x"[..])
    );
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"x", b"c", b"n"]);
}

/// F3 (`unexpl-no-mount-check`): the entry a request named moves to
/// another mount between the 404 and the feed (the web moves the file
/// into the team folder while the device renames it in home), and it
/// arrives there under its id with the very number it had in home (each
/// storage numbers its own changes; the scene lines the two up). The
/// team folder's feed is read first and takes it into that mount; home's
/// `moved` marker then speaks of a mount the entry is no longer held in,
/// so it is not departed. Only its mount explains the 404: judged on
/// number and departure alone, home was resynced without its base.
#[test]
fn rf3_an_entry_moved_to_another_mount_explains_its_404() {
    let (mut w, mut e) = setup(24_302, VolumeRules::LINUX);
    w.remote
        .add_mount("club:1", "team", "club:1", "Club", "ada");
    w.remote.client_write(&["x.txt"], b"x");
    w.remote.client_write(&["Club", "c.txt"], b"c");
    settle(&mut w, &mut e);
    // Line the numbers up: the team storage's next number is the one
    // x.txt holds in home.
    let mut body = b"x".to_vec();
    for i in 0..40u8 {
        let (held, last) = held_seqs(&e, "home", "x.txt", "club:1");
        if last + 1 == held {
            break;
        }
        if last + 1 < held {
            w.remote.client_write(&["Club", &format!("f{i}.txt")], b"f");
        } else {
            body = vec![b'x', i];
            w.remote.client_write(&["x.txt"], &body);
        }
        settle(&mut w, &mut e);
    }
    let (held, last) = held_seqs(&e, "home", "x.txt", "club:1");
    assert_eq!(last + 1, held, "the numbers line up");
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.remote
        .faults
        .push_back(crate::testkit::Fault::RefuseRequest(
            "move".into(),
            404,
            "not_found".into(),
        ));
    w.fs.rename(&["x.txt"], &["y.txt"]);
    e.notify(Event::WatcherOverflow);
    step_until(&mut w, &mut e, |w, _| {
        w.remote.log[from..].iter().any(|r| r == "move")
    });
    assert!(w.remote.faults.is_empty(), "the rename was refused 404");
    w.remote.client_move(&["x.txt"], &["Club", "x.txt"]);
    e.notify(Event::RemoteHint);
    step_until(&mut w, &mut e, |_, e| {
        e.observe().expect("ok").nodes.iter().any(|n| {
            n.mount.as_str() == "club:1" && n.remote.as_ref().is_some_and(|r| r.name == "x.txt")
        })
    });
    let (moved, _) = held_seqs(&e, "club:1", "x.txt", "club:1");
    assert_eq!(
        moved, held,
        "it arrived in the team folder with the number it had"
    );
    settle(&mut w, &mut e);
    let log: Vec<&String> = w.remote.log[from..].iter().collect();
    assert!(
        !log.iter().any(|r| *r == "tree"),
        "a mount was resynced: {log:?}"
    );
    assert_nothing_lost(&w, &[&body, b"c"]);
}

/// F4 (`denied-read-upload-only`): a new file, hashed and planned for
/// creation, is denied to the engine before the creation reads it; the
/// permission comes back with no event from the disk. A creation's
/// `denied` is a refused read too: read again within one slow period, the
/// file goes up and the listing ends.
#[test]
fn rf4_a_new_files_denied_read_is_read_again_within_a_slow_period() {
    let (mut w, mut e) = synced(24_303, VolumeRules::LINUX, &[(&["a", "f.txt"], b"f")]);
    w.fs.write(&["a", "n.txt"], b"new");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["a"])));
    step_until(&mut w, &mut e, |_, e| has_op(e, OpKind::UploadNew));
    assert!(has_op(&e, OpKind::UploadNew), "the creation is planned");
    w.fs.denied.push(LocalPath::from_strs(&["a", "n.txt"]));
    settle(&mut w, &mut e);
    assert!(
        listed(&e).iter().any(|(k, _)| *k == ProblemKind::Denied),
        "the creation's read is refused and listed: {:?}",
        listed(&e)
    );
    w.fs.denied.clear();
    let period = i64::try_from(e.config().problem_retry_s).expect("small");
    w.clock.advance(period * 1_000_000_000 + 1);
    settle(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["a", "n.txt"]).as_deref(),
        Some(&b"new"[..])
    );
    assert_empty(&listed(&e));
}
