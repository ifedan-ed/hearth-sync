//! Block transfer (contract section 21; phase 2 of Hearth's
//! docs/plans/sync-real-folders.md): a large file moves as the chunks the
//! other side lacks, both ways; every refusal that is the feature's own
//! sends the file whole and lists nothing; a crash at any step of a block
//! transfer ends converged, with nothing lost.

use super::*;
use crate::config::Config;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::remote::BlocksLimits;
use crate::store::Store;
use crate::testkit::remote::Fault;

/// The contract's limits (21.2).
const CONTRACT: BlocksLimits = BlocksLimits {
    min_file: 8_388_609,
    chunks_max: 100_000,
    sources_max: 8,
};

/// `n` bytes that look random (no long repeats, so `cdc1` cuts at its
/// usual sizes), the same for the same seed.
fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed | 1;
    let mut out = Vec::with_capacity(n + 8);
    while out.len() < n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.truncate(n);
    out
}

/// A world whose Hearth offers blocks with these limits.
fn offering(seed: u64, limits: BlocksLimits) -> (World, Engine<MemStore>) {
    let (mut w, e) = setup(seed, VolumeRules::LINUX);
    w.remote.limits.blocks = Some(limits);
    (w, e)
}

/// How many requests of a kind the fake Hearth was asked since `from`.
fn asked(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|n| *n == name).count()
}

/// Phase 2's proof in small: 1 MiB changed inside a 24 MiB file goes up
/// as the few chunks it touches, and the same kind of change made on
/// Hearth comes down as the few ranges it touches, the rest taken from
/// the device's own earlier version; both ends hold exactly the bytes.
#[test]
fn a_change_inside_a_large_file_moves_a_few_chunks_both_ways() {
    let (mut w, mut e) = offering(9300, CONTRACT);
    settle(&mut w, &mut e);
    let mut body = noise(1, 24 << 20);
    w.fs.write(&["big.bin"], &body);
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.read_path(&["big.bin"]).as_deref(), Some(&body[..]));
    let first = w.remote.blocks_sent;
    assert!(first >= 5, "the first upload sends every chunk: {first}");

    // Up: 1 MiB overwritten in the middle.
    body[12 << 20..13 << 20].copy_from_slice(&noise(2, 1 << 20));
    w.fs.write(&["big.bin"], &body);
    let mark = w.remote.log.len();
    e.notify(Event::FolderChanged(LocalPath::root()));
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.read_path(&["big.bin"]).as_deref(), Some(&body[..]));
    let sent = w.remote.blocks_sent - first;
    assert!(
        (1..=3).contains(&sent),
        "a few chunks, not the file: {sent}"
    );
    assert_eq!(asked(&w, mark, "upload_start"), 0, "nothing went whole");

    // Down: 1 MiB overwritten near the start, on Hearth.
    body[3 << 20..4 << 20].copy_from_slice(&noise(3, 1 << 20));
    w.remote.client_write(&["big.bin"], &body);
    let mark = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["big.bin"]).as_deref(), Some(&body[..]));
    assert_eq!(asked(&w, mark, "manifest"), 1);
    let reads = asked(&w, mark, "read");
    assert!(
        (1..=2).contains(&reads),
        "the changed ranges only: {reads} reads"
    );
}

/// A file below `blocksMinFile` goes whole, and a server without the
/// feature is never asked for it.
#[test]
fn small_files_and_servers_without_blocks_go_whole() {
    for blocks in [Some(CONTRACT), None] {
        let (mut w, mut e) = setup(9301, VolumeRules::LINUX);
        w.remote.limits.blocks = blocks;
        settle(&mut w, &mut e);
        let size = if blocks.is_some() { 8 << 20 } else { 12 << 20 };
        w.fs.write(&["f.bin"], &noise(4, size));
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(asked(&w, 0, "blocks_start"), 0, "{blocks:?}");
        assert_eq!(asked(&w, 0, "manifest"), 0, "{blocks:?}");
    }
}

/// 21.7: `blocks_unsupported` or `manifest_invalid` at the start, and
/// `blocks_missing` twice or `hash_mismatch` at the finish, send the file
/// whole (an abort first where a session was made); nothing is listed.
#[test]
fn the_features_own_refusals_send_the_file_whole() {
    let refusals: [(&str, u16, &str, usize); 4] = [
        ("blocks_start", 409, "blocks_unsupported", 1),
        ("blocks_start", 422, "manifest_invalid", 1),
        ("blocks_finish", 409, "blocks_missing", 2),
        ("blocks_finish", 422, "hash_mismatch", 1),
    ];
    for (i, (request, status, code, times)) in refusals.into_iter().enumerate() {
        let (mut w, mut e) = offering(9302 + i as u64, CONTRACT);
        settle(&mut w, &mut e);
        let body = noise(5, 9 << 20);
        w.fs.write(&["f.bin"], &body);
        for _ in 0..times {
            w.remote
                .faults
                .push_back(Fault::RefuseRequest(request.into(), status, code.into()));
        }
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(w.remote.read_path(&["f.bin"]), Some(body), "{code}");
        assert_eq!(asked(&w, 0, "upload_start"), 1, "{code}: whole once");
        let aborted = asked(&w, 0, "blocks_abort");
        assert_eq!(aborted, usize::from(request == "blocks_finish"), "{code}");
        assert!(
            e.observe().expect("ok").problems.is_empty(),
            "{code}: nothing listed"
        );
    }
}

/// A file Hearth's manifest cannot describe (21.8: 202, refused, or one
/// whose hash is not the feed's) comes down whole, all of it, and right.
#[test]
fn a_manifest_not_to_be_used_brings_the_file_whole() {
    for (i, code) in ["blocks_unsupported", "precondition"]
        .into_iter()
        .enumerate()
    {
        let (mut w, mut e) = offering(9310 + i as u64, CONTRACT);
        let old = noise(6, 9 << 20);
        w.remote.client_write(&["f.bin"], &old);
        settle(&mut w, &mut e);
        let mut new = old.clone();
        new[..1 << 20].copy_from_slice(&noise(7, 1 << 20));
        w.remote.client_write(&["f.bin"], &new);
        let status = if code == "precondition" { 412 } else { 409 };
        w.remote
            .faults
            .push_back(Fault::RefuseRequest("manifest".into(), status, code.into()));
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(w.fs.read_file(&["f.bin"]), Some(new), "{code}");
        assert!(e.observe().expect("ok").problems.is_empty(), "{code}");
    }
}

/// Settings and limits for the crash test: every piece small, so a file
/// of a few chunks crosses many durable points.
pub(super) fn small_blocks() -> (Config, BlocksLimits) {
    let mut c = World::config(VolumeRules::LINUX);
    c.small_file_max = 1 << 10;
    c.chunk_size = 256 << 10;
    c.range_size = 256 << 10;
    let b = BlocksLimits {
        min_file: 2 << 10,
        chunks_max: 100_000,
        sources_max: 8,
    };
    (c, b)
}

/// A crash between any two steps of a block upload and of a block
/// download that reuses the earlier version: recovered from the store
/// alone (the manifest is cut again, Hearth's status names what is still
/// needed), converged, both ends the new bytes, no conflict copy.
#[test]
fn a_crash_between_any_two_steps_of_a_block_transfer_converges() {
    let (cfg, limits) = small_blocks();
    let old = noise(8, 3 << 20);
    let mut up = old.clone();
    up[1 << 20..(1 << 20) + 4096].copy_from_slice(&noise(9, 4096));
    let mut down = up.clone();
    down[2 << 20..(2 << 20) + 4096].copy_from_slice(&noise(10, 4096));
    let scene = |w: &mut World| {
        w.remote.limits.chunk_min = 1;
        w.remote.limits.blocks = Some(limits);
        w.remote.client_write(&["f.bin"], &old);
    };
    // The steps of the whole scene without a crash.
    let total = {
        let mut w = World::new(9320, VolumeRules::LINUX);
        scene(&mut w);
        let mut e = Engine::new(MemStore::new(), cfg.clone()).expect("ok");
        settle(&mut w, &mut e);
        w.fs.write(&["f.bin"], &up);
        e.notify(Event::FolderChanged(LocalPath::root()));
        let mut n = 0;
        while matches!(e.step(&mut w.env()).expect("ok"), StepOutcome::Worked) {
            n += 1;
            assert!(n < BOUND);
        }
        n
    };
    assert!(total > 10, "the upload crosses many steps: {total}");
    for k in 0..total {
        let mut w = World::new(9320, VolumeRules::LINUX);
        scene(&mut w);
        let mut e = Engine::new(MemStore::new(), cfg.clone()).expect("ok");
        settle(&mut w, &mut e);
        w.fs.write(&["f.bin"], &up);
        e.notify(Event::FolderChanged(LocalPath::root()));
        for _ in 0..k {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        let store = e.into_store();
        assert_empty(&check_consistency(&store).expect("ok"));
        let mut e = Engine::new(store, cfg.clone()).expect("ok");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.remote.read_path(&["f.bin"]).as_deref(),
            Some(&up[..]),
            "k {k}"
        );
        // Then down, with a crash at the same count of steps.
        w.remote.client_write(&["f.bin"], &down);
        for _ in 0..k {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        let store = e.into_store();
        let mut e = Engine::new(store, cfg.clone()).expect("ok");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_eq!(
            w.fs.read_file(&["f.bin"]).as_deref(),
            Some(&down[..]),
            "k {k}"
        );
        assert_eq!(w.fs.user_files().len(), 1, "no conflict copy, k {k}");
    }
}

/// The big stage's large files after a kill: a new file's upload by
/// blocks, planned before a restart, is settled once (E84: it may have
/// been sent before) and then cut piece by piece with no further feed
/// round; each piece waited for one of its own, and backed off.
#[test]
fn a_new_files_cut_after_a_restart_waits_for_one_feed_round() {
    let (cfg, limits) = small_blocks();
    let mut w = World::new(9340, VolumeRules::LINUX);
    w.remote.limits.chunk_min = 1;
    w.remote.limits.blocks = Some(limits);
    let mut e = Engine::new(MemStore::new(), cfg.clone()).expect("ok");
    settle(&mut w, &mut e);
    let body = noise(11, 3 << 20);
    w.fs.write(&["new.bin"], &body);
    e.notify(Event::FolderChanged(LocalPath::root()));
    let mut steps = 0;
    while e.store().ops().expect("ok").is_empty() {
        let _ = e.step(&mut w.env()).expect("ok");
        steps += 1;
        assert!(steps < BOUND);
    }
    // The restart: every planned upload may have been sent before.
    let mut e = Engine::new(e.into_store(), cfg.clone()).expect("ok");
    let mark = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.read_path(&["new.bin"]), Some(body));
    let rounds = asked(&w, mark, "changes");
    assert!(
        rounds <= 4,
        "{rounds} feed reads for one upload of 12 pieces"
    );
}
