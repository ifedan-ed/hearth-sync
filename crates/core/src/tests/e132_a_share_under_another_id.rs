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

/// (z): the share goes, the person works in its folder, and it is back. A
/// share that comes back is compared by content (R6, R5): nothing is lost
/// on either side, both contents of an edited file are kept, and a file
/// renamed meanwhile is there under both names.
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

/// At rest, the same on both sides, nothing listed, and every content that
/// was on either side is still there.
fn nothing_lost(w: &World, e: &Engine<MemStore>, what: &str) {
    assert_eq!(listed(e), vec![], "{what}");
    assert_converged(w, e);
    let here = w.fs.user_files();
    let mine: &[u8] = match what {
        "edited" => b"a edited here",
        "added" => b"mine",
        _ => b"a by ada",
    };
    for content in [&b"a by ada"[..], b"b by ada", mine] {
        assert!(here.values().any(|c| c == content), "{what}: {here:?}");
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
