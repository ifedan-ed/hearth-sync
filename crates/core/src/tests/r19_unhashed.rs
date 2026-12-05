//! Files whose hash Hearth does not know (`hash: null`, sync-api.md 7,
//! docs/sync.md 3.17 R19 and 4.5 item 2): what the engine checks of such
//! a download, what it says of it, and what it does when Hearth later
//! gives the hash. The simulator's seed 22798 (an admin's backend retype
//! of a folder into a file, read with one byte altered on the way) is the
//! case these scenes were written for.
//!
//! The plan's line, which these tests pin and do not go beyond: such a
//! download is verified by size and etag only, and a same-size alteration
//! on the way is therefore placed (an accepted limit, docs/decisions.md
//! "Unhashed downloads"); the hash the device computed is what it records,
//! and when Hearth's hash for that same etag arrives and differs, the file
//! is downloaded again and verified, never uploaded over.

use super::*;
use crate::engine::Event;
use crate::observe::Checked;

fn run(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// A world with one file on Hearth whose hash Hearth does not know, not
/// yet on the device.
fn unhashed_on_hearth(seed: u64, body: &[u8]) -> (World, Engine<MemStore>) {
    let (mut w, e) = setup(seed, VolumeRules::LINUX);
    w.remote.client_write(&["f.txt"], body);
    w.remote.client_set_hash(&["f.txt"], false, false);
    (w, e)
}

/// The scene of seed 22798, end to end: an unhashed file read with one
/// byte altered on the way (same size) is placed, as the plan accepts;
/// when the feed then gives Hearth's hash for that same etag, the device's
/// recorded hash differs, so the file is downloaded again, verified, and
/// ends as Hearth's bytes; nothing is uploaded, and I8 holds at the end.
#[test]
fn r19_an_unhashed_download_altered_on_the_way_is_downloaded_again_once_hashed() {
    let body = b"hearth's own bytes";
    let (mut w, mut e) = unhashed_on_hearth(190, body);
    w.remote.corrupt_reads = 1;
    run(&mut w, &mut e);
    let placed = w.fs.read_file(&["f.txt"]).expect("placed");
    assert_eq!(placed.len(), body.len(), "the same size");
    assert_ne!(
        placed,
        body.to_vec(),
        "the altered bytes were placed (the plan's limit)"
    );
    let obs = e.observe().expect("ok");
    let n = obs
        .nodes
        .iter()
        .find(|n| n.synced.as_ref().is_some_and(|s| s.name == "f.txt"))
        .expect("synced");
    assert_eq!(
        n.synced.as_ref().and_then(|s| s.hash),
        Some(Hash::of(&placed)),
        "the device records the hash it computed, its own"
    );
    assert_eq!(w.remote.read_path(&["f.txt"]).as_deref(), Some(&body[..]));

    // Hearth's hash job reaches the file: same content, same etag.
    let before = w.remote.log.len();
    w.remote.client_set_hash(&["f.txt"], true, false);
    run(&mut w, &mut e);
    let log = w.remote.busy_requests_since(before);
    assert!(
        !log.iter()
            .any(|r| r == "replace_content" || r == "create_file" || r.starts_with("upload")),
        "never uploaded over: {log:?}"
    );
    assert!(log.iter().any(|r| r == "read"), "downloaded again: {log:?}");
    assert_eq!(w.fs.read_file(&["f.txt"]).as_deref(), Some(&body[..]));
    assert_eq!(w.remote.read_path(&["f.txt"]).as_deref(), Some(&body[..]));
    assert_converged(&w, &e);
}

/// What the engine says of such a file (the plan's 4.5 item 2: "verified
/// by size and etag only, and says so"): its base is marked checked by
/// size and etag while Hearth has no hash for the etag it records, and by
/// hash once Hearth's hash is the recorded one.
#[test]
fn r19_an_unhashed_file_is_observed_as_checked_by_size_and_etag_only() {
    let (mut w, mut e) = unhashed_on_hearth(191, b"plain");
    run(&mut w, &mut e);
    assert_converged(&w, &e);
    let checked = |e: &Engine<MemStore>| {
        e.observe()
            .expect("ok")
            .nodes
            .iter()
            .find_map(|n| {
                n.synced
                    .as_ref()
                    .filter(|s| s.name == "f.txt")
                    .map(|s| s.checked)
            })
            .expect("synced")
    };
    assert_eq!(checked(&e), Some(Checked::SizeAndEtagOnly));
    w.remote.client_set_hash(&["f.txt"], true, false);
    run(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(checked(&e), Some(Checked::Hash));
}

/// Runs a world whose Hearth misdescribes every read (size or etag) for
/// a bounded number of steps: the engine retries by the ordinary backoff
/// (a read that may be answered rightly next time is not listed), so the
/// run never settles while the fault lasts. Then the answers are right
/// again, and the file comes as Hearth has it.
fn misreported_then_right(seed: u64, size: bool) {
    let (mut w, mut e) = unhashed_on_hearth(seed, b"described");
    w.remote.misreported_reads = u32::MAX;
    w.remote.misreport_size = size;
    e.notify(Event::RemoteHint);
    run_to_idle(&mut e, &mut w, 2_000).expect("no store failure");
    assert!(
        !w.fs.exists(&["f.txt"]),
        "never placed on a misdescribed read"
    );
    assert!(
        w.remote.misreported_reads < u32::MAX - 2,
        "read, and tried again"
    );
    w.remote.misreported_reads = 0;
    run(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// The size half of the check: a read whose answer gives another whole
/// size than the feed announced is not placed.
#[test]
fn r19_an_unhashed_read_of_another_size_is_not_placed() {
    misreported_then_right(192, true);
}

/// The etag half: a read answered for another version than the one asked
/// (the answer's `ETag` is not the `If-Match` sent: a server or proxy that
/// did not keep the condition) is not placed; for a file Hearth has no
/// hash of, the etag is the only mark of which content the bytes are.
#[test]
fn r19_an_unhashed_read_answered_for_another_etag_is_not_placed() {
    misreported_then_right(193, false);
}

/// R19's window: Hearth gives the hash of an unhashed file for the same
/// etag, and it is not the hash the device recorded (the bytes were
/// altered on the way, same size). Until the second download is verified
/// the device's copy stands checked by size and etag only: it was never
/// checked by hash, and Hearth's hash has just said it is wrong. Read at
/// every step from Hearth's news to the end, the base never says `Hash`
/// while the altered bytes are in place; at the end it does.
#[test]
fn r19_checked_says_size_and_etag_until_the_second_download_is_verified() {
    let body = b"hearth's own bytes";
    let (mut w, mut e) = unhashed_on_hearth(192, body);
    w.remote.corrupt_reads = 1;
    run(&mut w, &mut e);
    let base = |e: &Engine<MemStore>| {
        e.observe()
            .expect("ok")
            .nodes
            .into_iter()
            .find_map(|n| {
                let s = n.synced.filter(|s| s.name == "f.txt")?;
                Some((s.checked, n.remote.and_then(|r| r.hash)))
            })
            .expect("synced")
    };
    w.remote.client_set_hash(&["f.txt"], true, false);
    e.notify(Event::RemoteHint);
    let mut window = 0;
    for _ in 0..200 {
        let altered = w.fs.read_file(&["f.txt"]).as_deref() != Some(&body[..]);
        let (checked, hearths) = base(&e);
        if altered && hearths.is_some() {
            window += 1;
            assert_eq!(
                checked,
                Some(Checked::SizeAndEtagOnly),
                "the altered copy reads as checked by hash"
            );
        }
        if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked && !altered {
            break;
        }
    }
    assert!(window > 0, "the window was never seen");
    assert_eq!(w.fs.read_file(&["f.txt"]).as_deref(), Some(&body[..]));
    assert_eq!(base(&e).0, Some(Checked::Hash));
    assert_converged(&w, &e);
}
