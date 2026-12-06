//! A file Hearth has no hash of (R19) is checked by size and etag only on
//! the way; the hash the engine records for it must still be a content
//! the disk holds. The simulator's seed 23078: a file on an outside mount,
//! renamed behind Hearth's back (so `hash: null`), was downloaded while
//! one read of the disk was altered (`bitrot`); the engine recorded the
//! hash of that read as the base, a content the disk never held (I5, and
//! R27: the synced tree takes only a content both sides had).
//!
//! The lead's R19 ruling excuses an alteration on the way from Hearth,
//! not one of the engine's own read of what it wrote: the read of the
//! finished temp file must equal the bytes received (3.6, a content
//! observed twice), or nothing is placed and the download starts again.

use super::*;
use crate::config::Config;
use crate::engine::Event;
use crate::fs::layout;

fn run(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// The base hash recorded for `f.txt`.
fn base_hash(e: &Engine<MemStore>) -> Option<Hash> {
    e.observe()
        .expect("ok")
        .nodes
        .iter()
        .find_map(|n| n.synced.as_ref().filter(|s| s.name == "f.txt"))
        .and_then(|s| s.hash)
}

/// After the run: the disk holds Hearth's bytes, and the base records
/// their hash, not the altered read's.
fn holds_and_records(w: &World, e: &Engine<MemStore>, body: &[u8]) {
    assert!(
        w.fs.bitrot_next_read_under.is_none(),
        "the altered read happened"
    );
    assert_eq!(w.fs.read_file(&["f.txt"]).as_deref(), Some(body));
    assert_eq!(
        base_hash(e),
        Some(Hash::of(body)),
        "the base is a content the disk holds, never an altered read"
    );
    assert_converged(w, e);
}

/// The read of the finished temp file is altered once: the download is
/// not taken as that read; it is placed as received, and recorded so.
#[test]
fn r19_an_altered_read_of_the_downloaded_temp_is_never_the_base() {
    let body = b"hearth's own bytes";
    let (mut w, mut e) = setup(230, VolumeRules::LINUX);
    w.remote.client_write(&["f.txt"], body);
    w.remote.client_set_hash(&["f.txt"], false, false);
    w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
    run(&mut w, &mut e);
    holds_and_records(&w, &e, body);
}

/// The same after a restart in the middle of the ranges: what an earlier
/// run of the engine received is not known, so the download starts
/// again from the first byte and the read is checked against it.
#[test]
fn r19_an_altered_read_after_a_restart_mid_download_is_never_the_base() {
    let body = b"hearth's own bytes, in pieces";
    let cfg = || -> Config {
        let mut c = World::config(VolumeRules::LINUX);
        c.range_size = 4;
        c
    };
    let mut w = World::new(231, VolumeRules::LINUX);
    let store = new_store(&mut w);
    w.remote.client_write(&["f.txt"], body);
    w.remote.client_set_hash(&["f.txt"], false, false);
    let mut e = Engine::new(store, cfg()).expect("valid settings");
    e.notify(Event::RemoteHint);
    let mut steps = 0;
    while w
        .remote
        .busy_requests_since(0)
        .iter()
        .filter(|r| *r == "read")
        .count()
        < 2
    {
        let _ = step_or_wake(&mut w, &mut e);
        steps += 1;
        assert!(steps < BOUND, "two ranges read");
    }
    // The crash: memory is gone, the store and the temp file stay.
    let store = e.into_store();
    let mut e = Engine::new(store, cfg()).expect("valid settings");
    w.fs.bitrot_next_read_under = Some(layout::tmp_dir());
    run(&mut w, &mut e);
    holds_and_records(&w, &e, body);
}
