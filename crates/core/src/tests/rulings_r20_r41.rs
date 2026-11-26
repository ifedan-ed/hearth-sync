//! The rulings of 2026-11-25 (docs/sync.md 3.17, R20 to R41) and the
//! contract changes (f) and (g) that fall on the engine, one test each,
//! named after the ruling. Where the engine already did what a ruling
//! says, the test shows it; where it did not, the test is the regression
//! for the fix.

use super::*;
use crate::engine::{Event, PauseReason};
use crate::testkit::Fault;
use crate::tree::ProblemKind;

fn kinds(e: &Engine<MemStore>) -> Vec<ProblemKind> {
    e.observe()
        .expect("ok")
        .problems
        .iter()
        .map(|p| p.kind)
        .collect()
}

fn run(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// R25: a network change at a settled point is followed by the wait and
/// nothing else: no feed page, listing, mounts or hello.
#[test]
fn r25_a_network_change_while_settled_sends_only_a_wait() {
    let (mut w, mut e) = synced(200, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let before = w.remote.log.len();
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    let busy = w.remote.busy_requests_since(before);
    assert!(busy.is_empty(), "only waits after a network change: {busy:?}");
    assert!(
        w.remote.log[before..].iter().any(|r| r == "wait"),
        "a new wait was started"
    );
}

/// R25 (the start): while Hearth cannot be reached at start, the hello is
/// retried on its backoff timer, not on every step.
#[test]
fn r25_an_unreachable_hello_waits_for_its_backoff() {
    let (mut w, mut e) = setup(201, VolumeRules::LINUX);
    for _ in 0..3 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    let mut hellos_at_once = 0;
    for _ in 0..20 {
        match e.step(&mut w.env()).expect("ok") {
            crate::engine::StepOutcome::Idle { wake_at } => {
                assert!(wake_at.is_some(), "a backoff timer");
                break;
            }
            _ => hellos_at_once += 1,
        }
    }
    assert_eq!(
        w.remote.log.iter().filter(|r| *r == "hello").count(),
        1,
        "one hello, then the backoff ({hellos_at_once} steps)"
    );
    e.notify(Event::NetworkChanged);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// R32: `unauthorized` and `device_revoked` are handled alike: the root
/// stops, nothing on disk changes, only the words differ.
#[test]
fn r32_the_two_401_codes_are_one_handling() {
    for code in ["unauthorized", "device_revoked"] {
        let (mut w, mut e) = synced(202, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
        w.remote.client_write(&["a.txt"], b"changed on Hearth");
        w.remote.client_write(&["b.txt"], b"new on Hearth");
        let disk = w.fs.user_files();
        w.remote.faults.push_back(Fault::Refuse(401, code.into()));
        e.notify(Event::RemoteHint);
        let r = run_to_idle(&mut e, &mut w, BOUND).expect("ok");
        assert!(
            matches!(&r, Settled::Paused(PauseReason::SignedOut(m)) if m == code),
            "{code}: {r:?}"
        );
        assert_eq!(w.fs.user_files(), disk, "{code}: nothing changes on disk");
    }
}

/// R36: an event carries nothing (`Event::RemoteHint` has no data); it is
/// a hint to read Hearth, and a hint with nothing new behind it changes
/// nothing and writes nothing.
#[test]
fn r36_an_event_is_only_a_hint() {
    let (mut w, mut e) = synced(203, VolumeRules::LINUX, &[(&["a.txt"], b"a")]);
    let before = w.remote.log.len();
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let busy = w.remote.busy_requests_since(before);
    assert!(
        busy.iter().all(|r| r == "changes"),
        "a hint reads the feed and writes nothing: {busy:?}"
    );
    assert_converged(&w, &e);
}

/// A read-only mount where the device edited a synced file: Hearth's
/// version comes back by a replace, and the edit is kept beside it as a
/// conflict copy (3.5). This crosses R24's window: between the swap and
/// its check the unsynced edit is under the operation's temporary name.
fn read_only_edit(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["f.txt"], b"base")]);
    w.remote.perms = 1;
    run(&mut w, &mut e);
    w.fs.write(&["f.txt"], b"local edit");
    e.notify(Event::WatcherOverflow);
    (w, e)
}

/// Whether the unsynced edit is at a real name (a conflict copy).
fn edit_at_real_name(w: &World) -> bool {
    conflict_copies(w).values().any(|b| b == b"local edit")
}

/// Whether the unsynced edit is in the holding area.
fn edit_held(w: &World) -> bool {
    w.fs.files().iter().any(|f| {
        f.hash == Hash::of(b"local edit")
            && f.path.0.get(1).is_some_and(|n| n.0 == b"held")
    })
}

/// Steps until the download's temp file is whole and verified, the last
/// point before its swap. Returns false if the run ended first.
fn step_to_verified(w: &mut World, e: &mut Engine<MemStore>) -> bool {
    for _ in 0..BOUND {
        let verified = e
            .observe()
            .expect("ok")
            .ops
            .iter()
            .any(|o| o.kind == crate::tree::OpKind::Download && o.state == "Verified");
        if verified {
            return true;
        }
        match e.step(&mut w.env()).expect("ok") {
            crate::engine::StepOutcome::Worked => {}
            _ => return false,
        }
    }
    false
}

/// R24 (b), window-offline: with the network cut after the download is
/// verified, the swap and its check need nothing from Hearth: the edit is
/// at its conflict copy's name before the device makes any request.
#[test]
fn r24_the_check_follows_the_swap_without_a_network() {
    let (mut w, mut e) = read_only_edit(204);
    assert!(step_to_verified(&mut w, &mut e), "a download is planned");
    for _ in 0..1000 {
        w.remote.faults.push_back(Fault::LostBefore);
    }
    let before = w.remote.log.len();
    for _ in 0..50 {
        if edit_at_real_name(&w) {
            break;
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    assert!(edit_at_real_name(&w), "the conflict copy is made");
    assert_eq!(
        w.remote.log[before..].to_vec(),
        Vec::<String>::new(),
        "no request before the check"
    );
    w.remote.faults.clear();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"base", b"local edit"]);
}

/// The index in the disk's call log of the swap of the download, found by
/// a run of the same seed without faults.
fn exchange_call(seed: u64) -> usize {
    let (mut w, mut e) = read_only_edit(seed);
    assert!(step_to_verified(&mut w, &mut e));
    for _ in 0..50 {
        if let Some(i) = w.fs.calls.iter().position(|c| *c == "exchange") {
            return i;
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    panic!("no swap");
}

/// R24 (b): a step after the swap that the disk refuses waits for its
/// retry, and nothing else happens meanwhile, not even the wait: the edit
/// is at a real name before any request.
#[test]
fn r24_a_refused_check_waits_for_nothing_but_its_retry() {
    let seed = 205;
    let at = exchange_call(seed);
    let (mut w, mut e) = read_only_edit(seed);
    w.fs.fail_at = Some((at + 1, crate::fs::FsError::Io("refused once".into())));
    assert!(step_to_verified(&mut w, &mut e));
    let before = w.remote.log.len();
    for _ in 0..200 {
        if edit_at_real_name(&w) {
            break;
        }
        match e.step(&mut w.env()).expect("ok") {
            crate::engine::StepOutcome::Idle { wake_at: Some(t) } => {
                // The host's wait, which the engine must not send now.
                e.wait_remote(&mut w.env(), 0).expect("ok");
                w.clock.set(t);
            }
            crate::engine::StepOutcome::Idle { wake_at: None } => {
                panic!("idle with nothing to wake it")
            }
            _ => {}
        }
    }
    assert!(edit_at_real_name(&w), "the conflict copy is made");
    assert!(w.remote.log[before..].is_empty(), "{:?}", &w.remote.log[before..]);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_nothing_lost(&w, &[b"base", b"local edit"]);
}

/// R24 (d), window-crash: the device stops at every disk call from the
/// swap to the end of its check; after the restart the first thing done
/// is the check (the edit at a real name, or its content held), before
/// any request.
#[test]
fn r24_after_a_crash_in_the_window_the_check_comes_first() {
    let seed = 206;
    let at = exchange_call(seed);
    for k in at..at + 40 {
        let (mut w, mut e) = read_only_edit(seed);
        w.fs.fail_at = Some((k, crate::fs::FsError::Io("cut".into())));
        assert!(step_to_verified(&mut w, &mut e));
        // The step that reaches call k, then the crash.
        while w.fs.calls.len() <= k {
            if !matches!(
                e.step(&mut w.env()).expect("ok"),
                crate::engine::StepOutcome::Worked
            ) {
                break;
            }
        }
        let store = e.into_store();
        let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
        let before = w.remote.log.len();
        for _ in 0..200 {
            if edit_at_real_name(&w) || edit_held(&w) || !w.remote.log[before..].is_empty() {
                break;
            }
            match e.step(&mut w.env()).expect("ok") {
                crate::engine::StepOutcome::Idle { wake_at: Some(t) } => w.clock.set(t),
                crate::engine::StepOutcome::Worked => {}
                other => panic!("crash at call {k}: {other:?}"),
            }
        }
        let first_request = w.remote.log[before..].first().cloned();
        assert!(
            edit_at_real_name(&w) || edit_held(&w) || w.fs.read_file(&["f.txt"]).as_deref() == Some(&b"local edit"[..]),
            "crash at call {k}: the edit is placed before {first_request:?}"
        );
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert_nothing_lost(&w, &[b"base", b"local edit"]);
    }
}

/// R24 (e), window-double-fault: a crash in the window and the database
/// lost: the replaced edit is moved to the holding area, listed
/// `recovered`, and still there at the end.
#[test]
fn r24_a_crash_in_the_window_and_a_lost_database_hold_the_edit() {
    let seed = 207;
    let at = exchange_call(seed);
    let (mut w, mut e) = read_only_edit(seed);
    w.fs.fail_at = Some((at + 1, crate::fs::FsError::Io("cut".into())));
    assert!(step_to_verified(&mut w, &mut e));
    while w.fs.calls.len() <= at + 1 {
        let _ = e.step(&mut w.env()).expect("ok");
    }
    drop(e);
    let mut e = Engine::new(MemStore::new(), World::config(VolumeRules::LINUX)).expect("ok");
    settle(&mut w, &mut e);
    assert!(edit_held(&w), "the edit is in the holding area");
    assert!(kinds(&e).contains(&ProblemKind::Recovered));
    w.clock.advance(30 * 86_400 * 1_000_000_000);
    settle(&mut w, &mut e);
    assert!(edit_held(&w), "never emptied without proof");
    assert_nothing_lost(&w, &[b"base", b"local edit"]);
}
