//! Review core-24's adversarial scenes on dc9d29f (an unhashed download's
//! base is the bytes received, confirmed by the read). Each scene names the
//! mutant of the received-hash lines it is meant to kill.

use super::*;
use crate::config::Config;
use crate::engine::Event;
use crate::fs::{FsError, layout};
use crate::tree::ProblemKind;

const BODY: &[u8] = b"hearth's bytes, read in ranges of four";

/// Ranges of four bytes, so a download takes many steps.
fn cfg() -> Config {
    let mut c = World::config(VolumeRules::LINUX);
    c.range_size = 4;
    c
}

/// `f.txt` on Hearth, with no hash (R19) unless `hashed`, not yet on the
/// device; the engine has heard of it.
fn world(seed: u64, body: &[u8], hashed: bool) -> (World, Engine<MemStore>) {
    let mut w = World::new(seed, VolumeRules::LINUX);
    let store = new_store(&mut w);
    w.remote.client_write(&["f.txt"], body);
    w.remote.client_set_hash(&["f.txt"], hashed, false);
    let mut e = Engine::new(store, cfg()).expect("valid settings");
    e.notify(Event::RemoteHint);
    (w, e)
}

fn base_hash(e: &Engine<MemStore>) -> Option<Hash> {
    e.observe()
        .expect("ok")
        .nodes
        .iter()
        .find_map(|n| n.synced.as_ref().filter(|s| s.name == "f.txt"))
        .and_then(|s| s.hash)
}

fn reads(w: &World) -> usize {
    w.remote
        .busy_requests_since(0)
        .iter()
        .filter(|r| *r == "read")
        .count()
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn ranges(body: &[u8]) -> usize {
    body.len().div_ceil(4)
}

fn step_until_reads(w: &mut World, e: &mut Engine<MemStore>, n: usize) {
    let mut steps = 0;
    while reads(w) < n {
        let _ = step_or_wake(w, e);
        steps += 1;
        assert!(steps < BOUND, "{n} ranges read");
    }
}

/// Runs until idle, resuming after a pause the failed call caused.
fn to_rest(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..8 {
        match crate::testkit::run_to_idle(e, w, BOUND).expect("no store failure") {
            crate::testkit::Settled::Idle { .. } => return,
            // A pause for a disk call that failed once (the root's
            // marker, the temp folder) ends when the host resumes.
            crate::testkit::Settled::Paused(_) => e.resume(),
            other @ crate::testkit::Settled::Unbounded => panic!("did not settle: {other:?}"),
        }
    }
    panic!("paused again and again");
}

fn ends_right(w: &mut World, e: &mut Engine<MemStore>, tag: &str, body: &[u8]) {
    to_rest(w, e);
    w.clock.advance(3_600_000_000_000);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    to_rest(w, e);
    assert_eq!(w.fs.read_file(&["f.txt"]).as_deref(), Some(body), "{tag}");
    assert_eq!(base_hash(e), Some(Hash::of(body)), "{tag}: base");
    // After a lost database a temp file of an operation nobody knows any
    // more is kept in `recovered/` and listed so (R17, R24 (e)).
    let other: Vec<_> = listed(e)
        .into_iter()
        .filter(|(k, _)| *k != ProblemKind::Recovered)
        .collect();
    assert!(other.is_empty(), "{tag}: {other:?}");
    assert_converged(w, e);
}

/// I11/I12: a failed call (`restart` false), a kill (true) or a kill and
/// a lost database at every call of the disk, then one altered read of
/// the temp folder: the file ends as Hearth's bytes and its base records
/// them, never an altered read.
fn every_cut(restart: bool, lost_db: bool) {
    let calls = {
        let (mut w, mut e) = world(24_100, BODY, false);
        let from = w.fs.calls.len();
        settle(&mut w, &mut e);
        assert_eq!(base_hash(&e), Some(Hash::of(BODY)));
        from..w.fs.calls.len()
    };
    let n = calls.len();
    for cut in calls {
        let (mut w, mut e) = world(24_100, BODY, false);
        w.fs.fail_at = Some((cut, FsError::Io("cut".into())));
        for _ in 0..BOUND {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(w.fs.fail_at.is_none(), "cut {cut}: met");
        let tag = format!(
            "restart {restart}, lost db {lost_db}, cut {cut} of {n}: {}",
            w.fs.calls[cut]
        );
        if restart {
            let store = if lost_db {
                new_store(&mut w)
            } else {
                e.into_store()
            };
            e = Engine::new(store, cfg()).expect("valid settings");
        }
        w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        ends_right(&mut w, &mut e, &tag, BODY);
    }
}

#[test]
fn rc24r_cut_at_every_disk_call_no_restart() {
    every_cut(false, false);
}

#[test]
fn rc24r_kill_at_every_disk_call() {
    every_cut(true, false);
}

#[test]
fn rc24r_kill_and_lost_database_at_every_disk_call() {
    every_cut(true, true);
}

/// I7/I10: the disk alters every read of the temp file, differently each
/// time. Nothing is placed; the tries back off and the item is listed
/// `HashMismatch` after `MISMATCHES_BEFORE_LISTING` downloads. Kills a
/// mismatch keyed by the read (`known.unwrap_or(got)` -> `got`): each try
/// would be a first, never listed, at the first backoff for ever.
#[test]
fn rc24r_a_disk_that_alters_every_read_differently_lists_the_item() {
    let (mut w, mut e) = world(24_101, BODY, false);
    let mut mask: u8 = 1;
    let mut steps = 0;
    while !listed(&e)
        .iter()
        .any(|(k, _)| *k == ProblemKind::HashMismatch)
    {
        if w.fs.bitrot_next_read_under.is_none() {
            w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
            mask = mask.wrapping_add(1).max(1);
            w.fs.bitrot_mask = mask;
        }
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(
            steps < BOUND,
            "listed within the bound; reads {} {:?}",
            reads(&w),
            listed(&e)
        );
    }
    assert!(!w.fs.exists(&["f.txt"]), "never placed");
    assert_eq!(base_hash(&e), None);
    assert!(
        reads(&w) <= 3 * ranges(BODY),
        "three downloads before the listing: {} reads",
        reads(&w)
    );
}

/// An empty unhashed file: placed, its base the hash of nothing. Kills a
/// mutant that takes no received hash for a file of size 0.
#[test]
fn rc24r_an_empty_unhashed_file_is_placed_with_the_empty_hash() {
    let (mut w, mut e) = world(24_102, b"", false);
    w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
    ends_right(&mut w, &mut e, "empty", b"");
}

/// The lead's ruling (a), pinned: a restart in the middle of an unhashed
/// download starts it again at byte 0, once, with no mismatch round (no
/// second whole download). Kills the removal of the restart guard, which
/// still ends right through `hash_mismatch` but downloads twice (and
/// counts a mismatch for a correct download at every restart).
#[test]
fn rc24r_a_restart_mid_download_reads_each_range_once_more_from_byte_0() {
    let (mut w, mut e) = world(24_103, BODY, false);
    step_until_reads(&mut w, &mut e, 3);
    let before = reads(&w);
    let store = e.into_store();
    let mut e = Engine::new(store, cfg()).expect("valid settings");
    e.notify(Event::RemoteHint);
    ends_right(&mut w, &mut e, "restart", BODY);
    assert_eq!(
        reads(&w) - before,
        ranges(BODY),
        "after the restart: every range once, from byte 0"
    );
}

/// Three restarts in a row mid-download, no fault: never listed (a correct
/// download is never refused).
#[test]
fn rc24r_restarts_mid_download_never_list_a_correct_file() {
    let (mut w, mut e) = world(24_104, BODY, false);
    for k in 0..4 {
        let at = reads(&w) + 3;
        step_until_reads(&mut w, &mut e, at);
        let store = e.into_store();
        e = Engine::new(store, cfg()).expect("valid settings");
        e.notify(Event::RemoteHint);
        assert!(listed(&e).is_empty(), "restart {k}");
    }
    ends_right(&mut w, &mut e, "restarts", BODY);
}

/// A refused read (503) in the middle, the engine running on: the
/// received hash keeps its place; one extra read, no restart, no mismatch.
#[test]
fn rc24r_a_refused_read_mid_download_keeps_the_received_bytes() {
    let (mut w, mut e) = world(24_105, BODY, false);
    step_until_reads(&mut w, &mut e, 3);
    let before = reads(&w);
    w.remote
        .faults
        .push_back(crate::testkit::remote::Fault::RefuseRequest(
            "read".into(),
            503,
            "busy".into(),
        ));
    w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
    settle(&mut w, &mut e);
    let after_first = reads(&w);
    ends_right(&mut w, &mut e, "503", BODY);
    // One altered read of the temp: exactly one mismatch round.
    assert_eq!(
        after_first - before,
        ranges(BODY) - 3 + 1 + ranges(BODY),
        "the rest, the refused one again, then one whole download after the altered read"
    );
}

/// Hearth's hash comes for the same etag in the middle of the download,
/// and goes again: the file ends as Hearth's bytes, its base theirs.
#[test]
fn rc24r_a_hash_that_comes_or_goes_mid_download() {
    for (from, to) in [(false, true), (true, false)] {
        let (mut w, mut e) = world(24_106, BODY, from);
        step_until_reads(&mut w, &mut e, 3);
        w.remote.client_set_hash(&["f.txt"], to, false);
        e.notify(Event::RemoteHint);
        w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
        ends_right(&mut w, &mut e, &format!("{from} -> {to}"), BODY);
    }
}

/// A hashed download with an altered read of the temp: one mismatch round
/// against Hearth's hash, as before the change (two whole downloads).
#[test]
fn rc24r_a_hashed_download_with_an_altered_read_is_as_before() {
    let (mut w, mut e) = world(24_107, BODY, true);
    w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
    ends_right(&mut w, &mut e, "hashed", BODY);
    assert_eq!(reads(&w), 2 * ranges(BODY));
}

/// What the new restart guard (exec.rs, `received != Some(t.done)`) is
/// for in fact: a restart already starts an unhashed download at byte 0
/// (`start_recover`, review note 26), so the guard only meets a hash that
/// goes in the middle of one run. Then it starts again at byte 0, once,
/// with no mismatch round; without it (mutant `no-restart-guard`) the
/// rest is hashed alone, the read-back differs, a correct download counts
/// a mismatch and is fetched whole a second time.
#[test]
fn rc24r_a_hash_that_goes_mid_download_starts_again_once_with_no_mismatch() {
    let (mut w, mut e) = world(24_108, BODY, true);
    step_until_reads(&mut w, &mut e, 3);
    let before = reads(&w);
    w.remote.client_set_hash(&["f.txt"], false, false);
    e.notify(Event::RemoteHint);
    ends_right(&mut w, &mut e, "hash goes", BODY);
    assert_eq!(
        reads(&w) - before,
        ranges(BODY),
        "after the hash went: every range once, from byte 0"
    );
}
