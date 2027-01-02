//! Property tests over random runs (docs/sync.md 7.2, at the core's own
//! scale): from a synced tree, random changes on both sides, a run to idle,
//! and the guarantees checked. The number of cases is proptest's
//! `PROPTEST_CASES` (a modest number locally; the nightly runs with
//! millions belong to CI). A failing case is shrunk and printed with its
//! seed, and replays exactly.

use proptest::prelude::*;

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::store::Store;
use crate::tree::OpKind;

/// One change by the person or by another device.
#[derive(Clone, Debug)]
enum Change {
    Write(usize, usize, u8),
    Delete(usize, usize),
    Move(usize, usize, usize, usize),
    DeleteFolder(usize),
    MoveFolder(usize, usize),
}

const FOLDERS: [&str; 3] = ["a", "b", "c"];
const NAMES: [&str; 4] = ["f.txt", "g.txt", "F.txt", "h"];

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        4 => (0..3usize, 0..4usize, any::<u8>()).prop_map(|(d, n, b)| Change::Write(d, n, b)),
        2 => (0..3usize, 0..4usize).prop_map(|(d, n)| Change::Delete(d, n)),
        2 => (0..3usize, 0..4usize, 0..3usize, 0..4usize).prop_map(|(a, b, c, d)| Change::Move(a, b, c, d)),
        1 => (0..3usize).prop_map(Change::DeleteFolder),
        1 => (0..3usize, 0..3usize).prop_map(|(a, b)| Change::MoveFolder(a, b)),
    ]
}

fn content(b: u8, side: &str) -> Vec<u8> {
    format!("{side} {b}").into_bytes()
}

// Short names as the tests use them throughout: `w` the world, `e` the

// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
fn apply_local(w: &mut World, c: &Change, saved: &mut Vec<Vec<u8>>) {
    match c {
        Change::Write(d, n, b) => {
            let body = content(*b, "local");
            saved.push(body.clone());
            w.fs.write(&[FOLDERS[*d], NAMES[*n]], &body);
        }
        Change::Delete(d, n) => w.fs.remove(&[FOLDERS[*d], NAMES[*n]]),
        Change::Move(a, b, c, d) => {
            if w.fs.exists(&[FOLDERS[*a], NAMES[*b]]) && w.fs.exists(&[FOLDERS[*c]]) {
                w.fs.rename(&[FOLDERS[*a], NAMES[*b]], &[FOLDERS[*c], NAMES[*d]]);
            }
        }
        Change::DeleteFolder(d) => w.fs.remove(&[FOLDERS[*d]]),
        Change::MoveFolder(a, b) => {
            if a != b && w.fs.exists(&[FOLDERS[*a]]) && w.fs.exists(&[FOLDERS[*b]]) {
                w.fs.rename(&[FOLDERS[*a]], &[FOLDERS[*b], "moved"]);
            }
        }
    }
}

// Short names as the tests use them throughout: `w` the world, `e` the

// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
fn apply_remote(w: &mut World, c: &Change, saved: &mut Vec<Vec<u8>>) {
    match c {
        Change::Write(d, n, b) => {
            let body = content(*b, "remote");
            saved.push(body.clone());
            w.remote.client_write(&[FOLDERS[*d], NAMES[*n]], &body);
        }
        Change::Delete(d, n) => w.remote.client_delete(&[FOLDERS[*d], NAMES[*n]]),
        Change::Move(a, b, c, d) => {
            if w.remote.id_at(&[FOLDERS[*c]]).is_some() {
                w.remote
                    .client_move(&[FOLDERS[*a], NAMES[*b]], &[FOLDERS[*c], NAMES[*d]]);
            }
        }
        Change::DeleteFolder(d) => w.remote.client_delete(&[FOLDERS[*d]]),
        Change::MoveFolder(a, b) => {
            if a != b && w.remote.id_at(&[FOLDERS[*b]]).is_some() {
                w.remote
                    .client_move(&[FOLDERS[*a]], &[FOLDERS[*b], "moved"]);
            }
        }
    }
}

/// The places of the second kind of random run: two folders of the home
/// mount and a share on a storage of its own, and among the names one the
/// default rules ignore. So random changes also rename into and out of
/// an ignored name on either side (R21), delete folders that hold what
/// the device does not sync, and move files and folders between two
/// mounts on the device (a copy and a delete) and on Hearth (the same
/// ids, new numbers: R23).
const PLACES: [&str; 3] = ["a", "b", "Team"];
const MIXED_NAMES: [&str; 4] = ["f.txt", "g.txt", "x.tmp", "h"];
/// The share's folder is the mount itself: sync neither deletes nor moves
/// it, and a person who does so pauses that mount (I6 for mounts), which
/// is not what these runs are about.
const SHARE: usize = 2;

// Short names as the tests use them throughout: `w` the world, `e` the

// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
fn apply_local_mixed(w: &mut World, c: &Change) {
    match c {
        Change::Write(d, n, b) => {
            w.fs.write(&[PLACES[*d], MIXED_NAMES[*n]], &content(*b, "local"));
        }
        Change::Delete(d, n) => w.fs.remove(&[PLACES[*d], MIXED_NAMES[*n]]),
        Change::Move(a, b, c, d) => {
            if w.fs.exists(&[PLACES[*a], MIXED_NAMES[*b]]) && w.fs.exists(&[PLACES[*c]]) {
                w.fs.rename(
                    &[PLACES[*a], MIXED_NAMES[*b]],
                    &[PLACES[*c], MIXED_NAMES[*d]],
                );
            }
        }
        Change::DeleteFolder(d) if *d != SHARE => w.fs.remove(&[PLACES[*d]]),
        Change::MoveFolder(a, b)
            if a != b
                && *a != SHARE
                && w.fs.exists(&[PLACES[*a]])
                && w.fs.exists(&[PLACES[*b]]) =>
        {
            w.fs.rename(&[PLACES[*a]], &[PLACES[*b], "moved"]);
        }
        Change::DeleteFolder(_) | Change::MoveFolder(..) => {}
    }
}

// Short names as the tests use them throughout: `w` the world, `e` the

// engine, and their few short-lived values.
#[allow(clippy::many_single_char_names)]
fn apply_remote_mixed(w: &mut World, c: &Change, saved: &mut Vec<Vec<u8>>) {
    match c {
        Change::Write(d, n, b) => {
            let body = content(*b, "remote");
            saved.push(body.clone());
            w.remote.client_write(&[PLACES[*d], MIXED_NAMES[*n]], &body);
        }
        Change::Delete(d, n) => w.remote.client_delete(&[PLACES[*d], MIXED_NAMES[*n]]),
        Change::Move(a, b, c, d) => {
            if w.remote.id_at(&[PLACES[*c]]).is_some() {
                w.remote.client_move(
                    &[PLACES[*a], MIXED_NAMES[*b]],
                    &[PLACES[*c], MIXED_NAMES[*d]],
                );
            }
        }
        Change::DeleteFolder(d) if *d != SHARE => w.remote.client_delete(&[PLACES[*d]]),
        Change::MoveFolder(a, b)
            if a != b && *a != SHARE && w.remote.id_at(&[PLACES[*b]]).is_some() =>
        {
            w.remote.client_move(&[PLACES[*a]], &[PLACES[*b], "moved"]);
        }
        Change::DeleteFolder(_) | Change::MoveFolder(..) => {}
    }
}

/// A side's files without the names the default rules ignore: those are
/// outside sync in both directions (R16).
// The default rule `*.tmp`, matched case for case as the ignore matcher does.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
fn synced_names(files: BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>> {
    files
        .into_iter()
        .filter(|(path, _)| !path.split('/').any(|part| part.ends_with(".tmp")))
        .collect()
}

/// One random case with an ignored name and a share (see `PLACES`): the
/// two sides converge on everything that is not ignored; what is under an
/// ignored name is never touched, uploaded or downloaded; nothing is
/// lost; the only listing allowed is a folder kept for what one side does
/// not sync (`kept_for_ignored`).
// The default rule `*.tmp`, matched case for case as the ignore matcher does.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
fn mixed_case(
    seed: u64,
    locals: &[Change],
    remotes: &[Change],
    crash: Option<usize>,
) -> Result<(), TestCaseError> {
    let rules = VolumeRules::LINUX;
    let mut w = World::new(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    let mut saved = Vec::new();
    for (i, d) in PLACES.iter().enumerate() {
        let body = format!("initial {i}").into_bytes();
        w.remote.client_write(&[d, "f.txt"], &body);
        saved.push(body);
    }
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let mut e = run_checked(&mut w, e, None, rules)?;
    prop_assert_eq!(w.fs.user_files(), w.remote.files());
    for c in locals {
        apply_local_mixed(&mut w, c);
    }
    // What is under an ignored name on the device now must be there,
    // byte for byte, at the end; what Hearth holds under one must never
    // arrive.
    let ignored_local: BTreeMap<String, Vec<u8>> =
        w.fs.user_files()
            .into_iter()
            .filter(|(p, _)| p.ends_with(".tmp"))
            .collect();
    saved.extend(w.fs.user_files().into_values());
    for c in remotes {
        apply_remote_mixed(&mut w, c, &mut saved);
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, crash, rules)?;
    let obs = e.observe().expect("ok");
    let problems: Vec<_> = obs
        .problems
        .iter()
        .filter(|p| p.kind != crate::tree::ProblemKind::KeptForIgnored)
        .map(|p| (p.kind, p.path.clone(), p.reason.clone()))
        .collect();
    prop_assert!(problems.is_empty(), "problems: {:?}", problems);
    prop_assert_eq!(
        synced_names(w.fs.user_files()),
        synced_names(w.remote.files()),
        "seed {}",
        seed
    );
    let v = guarantees::i8_converged(&obs);
    prop_assert!(v.is_empty(), "I8: {:?}", v);
    // R16, R21: an ignored file on the device is where and what it was,
    // unless the person's own later change (a folder they deleted or
    // moved) took it; sync itself never removes, moves or rewrites one.
    // A whole folder may be moved by sync with what is in it (Hearth
    // moved the folder), so the content is looked for by name.
    for (path, body) in &ignored_local {
        let name = path.rsplit('/').next().unwrap_or(path);
        let still =
            w.fs.user_files()
                .iter()
                .any(|(p, b)| p.ends_with(name) && b == body);
        prop_assert!(still, "an ignored file was touched: {}", path);
    }
    // Nothing under an ignored name is ever read from Hearth or sent to
    // it. The changes on Hearth are made before the device syncs any of
    // its own, so a content written on one side under such a name can be
    // on the other only if sync carried it.
    for (path, body) in w.fs.user_files() {
        if path.ends_with(".tmp") {
            prop_assert!(
                !body.starts_with(b"remote"),
                "an ignored name was downloaded: {}",
                path
            );
        }
    }
    for (path, body) in w.remote.files() {
        if path.ends_with(".tmp") {
            prop_assert!(
                !body.starts_with(b"local"),
                "an ignored name was uploaded: {}",
                path
            );
        }
    }
    let world = guarantees::WorldHashes {
        device: w.fs.files().into_iter().map(|f| f.hash).collect(),
        hearth: w.remote.all_hashes(),
    };
    let saved: BTreeSet<Hash> = saved.iter().map(|b| Hash::of(b)).collect();
    let v = guarantees::i1_saved_bytes_present(&saved, &world);
    prop_assert!(v.is_empty(), "I1: {:?}", v);
    // Quiescence (I7): at rest, nothing is asked of Hearth but the wait
    // and nothing is written to the store (`quiet_at_rest`).
    let mut e = e;
    quiet_at_rest(&mut w, &mut e)?;
    Ok(())
}

/// The kinds that write to Hearth: each must carry a condition (I3).
fn writes_remotely(k: OpKind) -> bool {
    matches!(
        k,
        OpKind::Upload
            | OpKind::UploadNew
            | OpKind::MkdirRemote
            | OpKind::MoveRemote
            | OpKind::DeleteRemote
            | OpKind::DeleteRemoteFolder
            | OpKind::ConflictAsideRemote
    )
}

/// Steps to idle, checking after every step that no operation that writes
/// to Hearth lacks a condition, and that the store stays consistent.
/// Optionally crashes (drops and rebuilds the engine) at `crash_at`.
fn run_checked(
    w: &mut World,
    e: Engine<MemStore>,
    crash_at: Option<usize>,
    rules: VolumeRules,
) -> Result<Engine<MemStore>, TestCaseError> {
    run_cut(w, e, crash_at, &[], rules, None)
}

/// `run_checked`, with power cuts as well: at each `(step, keep)` of
/// `cuts` the disk loses what it had not flushed (`FakeFs::power_cut`) and
/// the store every batch but the first `keep` of those not yet durable
/// (`MemStore::lose_unsynced`), and the engine starts again. With `saved`,
/// I1, I4 and I5 are checked after every step as well.
///
/// At rest, the engine is held quiet (`quiet_at_rest`), and its waits are
/// checked without asking it (`waits_hold_when_decided_again`).
fn run_cut(
    w: &mut World,
    e: Engine<MemStore>,
    crash_at: Option<usize>,
    cuts: &[(usize, usize)],
    rules: VolumeRules,
    saved: Option<&[Vec<u8>]>,
) -> Result<Engine<MemStore>, TestCaseError> {
    let mut e = run_to_rest(w, e, crash_at, cuts, rules, saved)?;
    quiet_at_rest(w, &mut e)?;
    waits_hold_when_decided_again(w, e, rules, saved)
}

/// The fourteenth review's oracle of waits, which asks the engine nothing
/// (the lead's ruling on its F4: the kit does not trust the engine's wait
/// records): at rest, every waiting node is marked to be planned again, as
/// a wake would, and the engine runs to rest again. The device's files and
/// Hearth's must be as they were. A wait that was stale (its way changed,
/// the listing it named no longer on it, a restart lost what would wake
/// it) lets its node sync now, and the trees change. With no operation in
/// the journal, no node waits for itself.
fn waits_hold_when_decided_again(
    w: &mut World,
    mut e: Engine<MemStore>,
    rules: VolumeRules,
    saved: Option<&[Vec<u8>]>,
) -> Result<Engine<MemStore>, TestCaseError> {
    use crate::store::Write;
    let waiting = e.store().waiting(usize::MAX).expect("ok");
    if e.store().op_count().expect("ok") == 0 {
        for n in &waiting {
            prop_assert!(
                !e.store().waiters_on(*n).expect("ok").contains(n),
                "{:?} waits for itself at rest",
                n
            );
        }
    }
    if waiting.is_empty() {
        return Ok(e);
    }
    let before = (w.fs.user_files(), w.remote.files());
    e.store_mut()
        .apply(waiting.iter().map(|n| Write::MarkDirty(*n)).collect())
        .expect("ok");
    let mut e = run_to_rest(w, e, None, &[], rules, saved)?;
    let after = (w.fs.user_files(), w.remote.files());
    prop_assert!(
        before == after,
        "stale waits: decided again, {:?} synced (disk {:?} -> {:?}; hearth {:?} -> {:?})",
        waiting,
        before.0.keys().collect::<Vec<_>>(),
        after.0.keys().collect::<Vec<_>>(),
        before.1.keys().collect::<Vec<_>>(),
        after.1.keys().collect::<Vec<_>>()
    );
    quiet_at_rest(w, &mut e)?;
    Ok(e)
}

/// The runner's loop: steps to rest (idle twice with nothing near to wake
/// it), with `run_cut`'s checks at every step and its crash and cuts.
fn run_to_rest(
    w: &mut World,
    mut e: Engine<MemStore>,
    crash_at: Option<usize>,
    cuts: &[(usize, usize)],
    rules: VolumeRules,
    saved: Option<&[Vec<u8>]>,
) -> Result<Engine<MemStore>, TestCaseError> {
    let mut steps = 0;
    let mut idle = 0;
    loop {
        steps += 1;
        prop_assert!(steps < BOUND, "no bound: a sync loop (I7)");
        if Some(steps) == crash_at {
            let store = e.into_store();
            e = Engine::new(store, World::config(rules)).expect("ok");
        }
        for (_, keep) in cuts.iter().filter(|(at, _)| *at == steps) {
            let mut store = e.into_store();
            store.lose_unsynced(*keep);
            w.fs.power_cut();
            e = Engine::new(store, World::config(rules)).expect("ok");
        }
        let out = e.step(&mut w.env()).expect("no store failure");
        let obs = e.observe().expect("ok");
        for op in &obs.ops {
            prop_assert!(
                !writes_remotely(op.kind) || op.condition.is_some(),
                "an unconditional write planned: {op:?}"
            );
        }
        if let Some(saved) = saved {
            check_every_step(w, &obs, saved)?;
        }
        match out {
            StepOutcome::Worked => idle = 0,
            StepOutcome::Paused(p) => {
                return Err(TestCaseError::fail(format!("paused: {p:?}")));
            }
            StepOutcome::Idle { wake_at } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                match e.step(&mut w.env()).expect("ok") {
                    StepOutcome::Worked => idle = 0,
                    StepOutcome::Paused(p) => {
                        return Err(TestCaseError::fail(format!("paused: {p:?}")));
                    }
                    StepOutcome::Idle { wake_at: w2 } => match w2.or(wake_at) {
                        Some(t) if t - w.clock.now_ns() < 3_600_000_000_000 => {
                            w.clock.set(t.max(w.clock.now_ns()));
                            idle += 1;
                            prop_assert!(idle < 50, "never idle");
                        }
                        _ => break,
                    },
                }
            }
        }
    }
    let c = check_consistency(e.store()).expect("ok");
    prop_assert!(c.is_empty(), "I11: {c:?}");
    Ok(e)
}

/// How many rounds an engine at rest is watched (`quiet_at_rest`).
const REST_ROUNDS: usize = 5;

/// I7 at rest, widened (the lead's ask of 2026-12-05, after the
/// thirteenth review's blocking self-wake, which every property and search
/// missed): an engine at rest, stepped `REST_ROUNDS` more rounds (a step,
/// the feed's wait, a step), sends Hearth nothing but the wait, and writes
/// nothing to its store: its problems, marks, operations and every other
/// row stay as they were. A node that wakes itself (its own listing
/// marking it to be planned again, for ever) writes at every round and
/// fails here, though each round ends idle. The clock does not move: a
/// timer that is due is the run's, which ends only past the near ones.
fn quiet_at_rest(w: &mut World, e: &mut Engine<MemStore>) -> Result<(), TestCaseError> {
    let rows = crate::store::conformance::dump(e.store());
    let writes = e.store().writes_applied();
    let asked = w.remote.log.len();
    for _ in 0..REST_ROUNDS {
        let _ = e.step(&mut w.env()).expect("no store failure");
        e.wait_remote(&mut w.env(), 0).expect("ok");
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    let busy = w.remote.busy_requests_since(asked);
    prop_assert!(busy.is_empty(), "requests at rest (I7): {:?}", busy);
    prop_assert_eq!(
        e.store().writes_applied(),
        writes,
        "writes to the store at rest (I7): {} writes in {} rounds",
        e.store().writes_applied() - writes,
        REST_ROUNDS
    );
    let after = crate::store::conformance::dump(e.store());
    prop_assert!(after == rows, "the store changed at rest (I7)");
    Ok(())
}

/// I1, I4 and I5 between two steps: every saved content is somewhere it
/// may be (the device, Hearth's files, versions or trash, the computer's
/// trash), no file at a person's name holds a content that was never
/// whole, and every file recorded as synced and unchanged holds its
/// recorded content.
fn check_every_step(
    w: &World,
    obs: &crate::observe::Observation,
    saved: &[Vec<u8>],
) -> Result<(), TestCaseError> {
    let disk = w.fs.files();
    let saved: BTreeSet<Hash> = saved.iter().map(|b| Hash::of(b)).collect();
    let hearth = w.remote.all_hashes();
    let world = guarantees::WorldHashes {
        device: disk.iter().map(|f| f.hash).collect(),
        hearth: hearth.clone(),
    };
    let v = guarantees::i1_saved_bytes_present(&saved, &world);
    prop_assert!(v.is_empty(), "I1: {:?}", v);
    let known: BTreeSet<Hash> = saved.union(&hearth).copied().collect();
    let v = guarantees::i4_nothing_half_written(&disk, &known);
    prop_assert!(v.is_empty(), "I4: {:?}", v);
    let v = guarantees::i5_hashes_verified(obs, &disk);
    prop_assert!(v.is_empty(), "I5: {:?}", v);
    // The test kit's own count of used bytes, kept at every change, is the
    // walk's.
    prop_assert_eq!(w.fs.used_bytes(), w.fs.used_bytes_walked());
    Ok(())
}

/// Random changes on both sides, with power cuts at random steps of the
/// sync that follows (`run_cut`); then the same end as `random_case`.
fn power_cut_case(
    seed: u64,
    locals: &[Change],
    remotes: &[Change],
    cuts: &[(usize, usize)],
) -> Result<(), TestCaseError> {
    let rules = VolumeRules::LINUX;
    let mut w = World::new(seed, rules);
    let mut saved = initial(&mut w);
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let mut e = run_checked(&mut w, e, None, rules)?;
    prop_assert_eq!(w.fs.user_files(), w.remote.files());
    let mut written = Vec::new();
    for c in locals {
        apply_local(&mut w, c, &mut written);
    }
    saved.extend(w.fs.user_files().into_values());
    for c in remotes {
        apply_remote(&mut w, c, &mut saved);
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_cut(&mut w, e, None, cuts, rules, Some(&saved))?;
    check_settled(&mut w, e, &saved, true, seed)
}

/// Initial files: one per folder.
fn initial(w: &mut World) -> Vec<Vec<u8>> {
    let mut saved = Vec::new();
    for (i, d) in FOLDERS.iter().enumerate() {
        let body = format!("initial {i}").into_bytes();
        w.remote.client_write(&[d, "f.txt"], &body);
        saved.push(body);
    }
    saved
}

/// One random case. On a case-sensitive volume everything must converge
/// with nothing listed; on an insensitive one, what is not converged must
/// be listed (two Hearth names that are one name here).
fn random_case(
    rules: VolumeRules,
    seed: u64,
    locals: &[Change],
    remotes: &[Change],
    crash: Option<usize>,
) -> Result<(), TestCaseError> {
    let strict = !rules.case_insensitive();
    let mut w = World::new(seed, rules);
    let mut saved = initial(&mut w);
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let mut e = run_checked(&mut w, e, None, rules)?;
    prop_assert_eq!(w.fs.user_files(), w.remote.files());
    let mut written = Vec::new();
    for c in locals {
        apply_local(&mut w, c, &mut written);
    }
    // Saved means seen at rest: what the person wrote and still has when
    // sync looks (a file written and deleted before is not).
    saved.extend(w.fs.user_files().into_values());
    for c in remotes {
        apply_remote(&mut w, c, &mut saved);
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, crash, rules)?;
    check_settled(&mut w, e, &saved, strict, seed)
}

/// Random changes, then more changes by the person after `after` steps of
/// the sync they started: renames, edits and deletes land between a
/// plan and its steps, and the scans that see them run between the two
/// (the end-to-end kill stage's lost file: a base written at the local
/// row's new place, and the person's rename undone).
fn midway_case(
    rules: VolumeRules,
    seed: u64,
    locals: &[Change],
    remotes: &[Change],
    later: &[Change],
    after: usize,
) -> Result<(), TestCaseError> {
    midway_cut_case(rules, seed, locals, remotes, later, after, &[])
}

/// `midway_case`, with power cuts after the later changes (`run_cut`).
fn midway_cut_case(
    rules: VolumeRules,
    seed: u64,
    locals: &[Change],
    remotes: &[Change],
    later: &[Change],
    after: usize,
    cuts: &[(usize, usize)],
) -> Result<(), TestCaseError> {
    let strict = !rules.case_insensitive();
    let mut w = World::new(seed, rules);
    let mut saved = initial(&mut w);
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let mut e = run_checked(&mut w, e, None, rules)?;
    let mut written = Vec::new();
    for c in locals {
        apply_local(&mut w, c, &mut written);
    }
    // Saved is what the engine saw at rest; what the person wrote now and
    // removes again before the engine looked is not (I1's "saved"). So
    // only what is still on disk after the later changes counts.
    for c in remotes {
        apply_remote(&mut w, c, &mut saved);
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    for _ in 0..after {
        if e.step(&mut w.env()).expect("ok") != crate::engine::StepOutcome::Worked {
            break;
        }
    }
    for c in later {
        apply_local(&mut w, c, &mut written);
    }
    saved.extend(w.fs.user_files().into_values());
    e.notify(Event::WatcherOverflow);
    let e = run_cut(&mut w, e, None, cuts, rules, None)?;
    check_settled(&mut w, e, &saved, strict, seed)
}

/// What a settled run must show: converged (or, on a case-insensitive
/// volume, every difference listed), nothing saved lost, and quiet.
fn check_settled(
    w: &mut World,
    e: Engine<MemStore>,
    saved: &[Vec<u8>],
    strict: bool,
    seed: u64,
) -> Result<(), TestCaseError> {
    let obs = e.observe().expect("ok");
    // E23: no request Hearth refused for the state it assumed went out
    // again unchanged before Hearth's state was read.
    prop_assert!(
        w.remote.repeated.is_empty(),
        "refused requests sent again unchanged: {:?}",
        w.remote.repeated
    );
    if strict {
        let problems: Vec<_> = obs
            .problems
            .iter()
            .map(|p| (p.kind, p.path.clone()))
            .collect();
        prop_assert!(problems.is_empty(), "problems: {:?}", problems);
        prop_assert_eq!(
            w.fs.user_files(),
            w.remote.files(),
            "seed {}\n{:#?}\n{:#?}",
            seed,
            obs.nodes,
            obs.ops
        );
        let v = guarantees::i8_converged(&obs);
        prop_assert!(v.is_empty(), "I8: {:?}", v);
    } else {
        let v = guarantees::i10_problems_listed(&obs);
        prop_assert!(v.is_empty(), "I10: {:?}", v);
        let stuck: Vec<_> = obs
            .problems
            .iter()
            .filter(|p| p.kind == crate::tree::ProblemKind::Stuck)
            .collect();
        prop_assert!(stuck.is_empty(), "stuck: {:?}\n{:#?}", stuck, obs.nodes);
    }
    let world = guarantees::WorldHashes {
        device: w.fs.files().into_iter().map(|f| f.hash).collect(),
        hearth: w.remote.all_hashes(),
    };
    let saved: BTreeSet<Hash> = saved.iter().map(|b| Hash::of(b)).collect();
    let v = guarantees::i1_saved_bytes_present(&saved, &world);
    prop_assert!(v.is_empty(), "I1: {:?}", v);
    // Quiescence (I7): at rest, nothing is asked of Hearth but the wait
    // and nothing is written to the store (`quiet_at_rest`).
    let mut e = e;
    quiet_at_rest(w, &mut e)?;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        .. ProptestConfig::default()
    })]

    /// Random changes on both sides converge, lose nothing and never write
    /// without a condition; if a crash is thrown in anywhere, the same.
    /// On a case-sensitive volume.
    #[test]
    fn random_changes_converge_and_lose_nothing(
        seed in any::<u64>(),
        locals in proptest::collection::vec(change(), 0..6),
        remotes in proptest::collection::vec(change(), 0..6),
        crash in proptest::option::of(1usize..200),
    ) {
        random_case(VolumeRules::LINUX, seed, &locals, &remotes, crash)?;
    }

    /// The same on a case-insensitive volume, where `f.txt` and `F.txt`
    /// are one name: what cannot sync must be listed (I10), nothing lost.
    #[test]
    fn random_changes_on_a_case_insensitive_volume(
        seed in any::<u64>(),
        locals in proptest::collection::vec(change(), 0..6),
        remotes in proptest::collection::vec(change(), 0..6),
        crash in proptest::option::of(1usize..200),
    ) {
        random_case(VolumeRules::WINDOWS, seed, &locals, &remotes, crash)?;
    }

    /// Random changes, and more by the person while the sync they started
    /// runs (between a plan and its steps): converge and lose nothing.
    /// (That a rename then stays is the named tests' in tests/faults.rs.)
    #[test]
    fn random_changes_during_a_sync_converge_and_lose_nothing(
        seed in any::<u64>(),
        locals in proptest::collection::vec(change(), 0..6),
        remotes in proptest::collection::vec(change(), 0..6),
        later in proptest::collection::vec(change(), 1..6),
        after in 1usize..60,
    ) {
        midway_case(VolumeRules::LINUX, seed, &locals, &remotes, &later, after)?;
    }

    /// Power cuts at random steps of a sync (docs/core-design.md, "The
    /// durability boundary"): the disk loses what it had not flushed and the
    /// store a random part of the batches not yet durable, newest first.
    /// Nothing breaks I1 to I5 after any step, and the sync still converges
    /// with nothing lost (I11).
    #[test]
    fn random_changes_with_power_cuts_lose_nothing(
        seed in any::<u64>(),
        locals in proptest::collection::vec(change(), 0..6),
        remotes in proptest::collection::vec(change(), 0..6),
        cuts in proptest::collection::vec((1usize..200, 0usize..6), 1..4),
    ) {
        power_cut_case(seed, &locals, &remotes, &cuts)?;
    }

    /// Random changes with a name the rules ignore and a share on another
    /// storage (the rulings R21 and R23, and moves between mounts).
    #[test]
    fn random_changes_with_an_ignored_name_and_a_share(
        seed in any::<u64>(),
        locals in proptest::collection::vec(change(), 0..6),
        remotes in proptest::collection::vec(change(), 0..6),
        crash in proptest::option::of(1usize..200),
    ) {
        mixed_case(seed, &locals, &remotes, crash)?;
    }

    /// Applying the same feed twice changes nothing (F2): a converged
    /// engine whose cursor is set back reads the same changes again and
    /// stays converged without a request beyond the reads.
    #[test]
    fn a_replayed_feed_is_harmless(seed in any::<u64>()) {
        let mut w = World::new(seed, VolumeRules::LINUX);
        initial(&mut w);
        let e = Engine::new(new_store(&mut w), World::config(VolumeRules::LINUX)).expect("ok");
        let mut e = run_checked(&mut w, e, None, VolumeRules::LINUX)?;
        let before_dump = crate::store::conformance::dump(e.store());
        let mounts = e.store().mounts().expect("ok");
        let mut m = mounts[0].clone();
        m.cursor = Some(crate::ids::Cursor(format!("c{}|home|1", w.remote.epoch)));
        m.caught_up = false;
        e.store_mut().apply(vec![crate::store::Write::PutMount(m)]).expect("ok");
        let before = w.remote.log.len();
        let e = run_checked(&mut w, e, None, VolumeRules::LINUX)?;
        let busy: Vec<_> = w
            .remote
            .busy_requests_since(before)
            .into_iter()
            .filter(|r| r != "changes")
            .collect();
        prop_assert!(busy.is_empty(), "{:?}", busy);
        prop_assert_eq!(w.fs.user_files(), w.remote.files());
        let after_dump = crate::store::conformance::dump(e.store());
        // The trees are the same; only the mount's round counters moved.
        let strip = |s: &str| s.lines().filter(|l| !l.contains("MountRow") && !l.starts_with("meta feed_round")).collect::<Vec<_>>().join("\n");
        prop_assert_eq!(strip(&before_dump), strip(&after_dump));
    }
}

/// Regression, from the build copy's CI (2026-11-24): two local moves on a
/// case-insensitive volume, the second onto a name the first one left
/// (`b/F.txt` is `b/f.txt` there). Both nodes changed names in one read
/// of the folder, and the store refused the batch (a name key held twice).
#[test]
fn regression_two_moves_pass_a_name_in_one_read() {
    let r = random_case(
        VolumeRules::WINDOWS,
        0,
        &[Change::Move(0, 0, 0, 1), Change::Move(1, 2, 0, 2)],
        &[],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, shrunk from
/// `random_changes_during_a_sync_converge_and_lose_nothing`:
/// the person deletes folder `b`, and makes `b/f.txt` again two steps into
/// the sync. The first read of the root marked `b` missing; the next read
/// found the new `b` by its name (rule 2) but left the node marked
/// missing, so the settle removed its picture and its file's, the folder's
/// delete went to Hearth, and the new file never reached it. A node a read
/// finds is no longer missing (`scan_folder`); see also
/// `faults::a_folder_deleted_and_made_again_before_the_settle_is_kept`.
#[test]
fn regression_a_folder_made_again_before_its_delete_is_sent() {
    midway_case(
        VolumeRules::LINUX,
        0,
        &[Change::DeleteFolder(1)],
        &[],
        &[Change::Write(1, 0, 0)],
        2,
    )
    .expect("converges and loses nothing");
}

/// Regression, found by the 20,000-case run of
/// `random_changes_during_a_sync_converge_and_lose_nothing` on 8e53e76:
/// the person deletes `b` and moves `a` into `c` while Hearth moves `c`
/// into `a` (a move against a move that would make a cycle: Hearth's
/// wins, 3.5 C), and writes `a/f.txt` three steps into the sync.
#[test]
fn regression_folders_moved_into_each_other_and_a_write_during_the_sync() {
    midway_case(
        VolumeRules::LINUX,
        0,
        &[Change::DeleteFolder(1), Change::MoveFolder(0, 2)],
        &[Change::MoveFolder(2, 0)],
        &[Change::Write(0, 0, 0)],
        3,
    )
    .expect("converges and loses nothing");
}

/// Regression, found by the 20,000-case run of
/// `random_changes_during_a_sync_converge_and_lose_nothing` on 389cfcf
/// (and older: it fails on 9b41be7 too). The person writes `a/f.txt`,
/// moves `b` into `a` and writes `a/g.txt`; three steps into the sync
/// they write `b/f.txt` (a new folder `b`), move `a` into it and write
/// `a/f.txt` (a new folder `a`). OPEN: the run ends with every node of
/// the moved folders `Stuck` and the new `b` listed `NameClash`. The scan
/// follows 3.4 (the new `a` keeps the old node by its name, rule 2, so
/// the old `a` found in `b/moved` is a new folder); the planner then
/// meets a circle of waits across Hearth's side: the old `b` waits for
/// its new parent (`b/moved`, not on Hearth) to be made, that one for
/// the new `b`, and the new `b` for the old one to leave Hearth's name
/// `b`. Breaking it needs a transient name on Hearth (R53's means).
#[test]
fn regression_folders_moved_into_new_folders_of_their_old_names() {
    midway_case(
        VolumeRules::LINUX,
        0,
        &[
            Change::Write(0, 0, 0),
            Change::MoveFolder(1, 0),
            Change::Write(0, 1, 0),
        ],
        &[],
        &[
            Change::Write(1, 0, 0),
            Change::MoveFolder(0, 1),
            Change::Write(0, 0, 0),
        ],
        3,
    )
    .expect("converges and loses nothing");
}

/// Regression, from the 20,000-case run after the circle fix
/// (2026-11-27): the circle of `regression_folders_moved_into_new_folders_
/// of_their_old_names` while Hearth deletes `a` and makes a new `a` with a
/// file. Every member ended `Stuck` or listed.
#[test]
fn regression_folders_moved_into_new_folders_while_hearth_remakes_one() {
    midway_case(
        VolumeRules::LINUX,
        80_657_253_278_861_178,
        &[Change::MoveFolder(1, 0), Change::Write(2, 0, 0)],
        &[Change::DeleteFolder(0), Change::Write(0, 0, 0)],
        &[Change::Write(1, 0, 0), Change::MoveFolder(0, 1)],
        3,
    )
    .expect("converges and loses nothing");
}

/// Regression, found by the 20,000-case run of the missing-not-confirmed
/// change: both sides make `a/g.txt`, and three steps into the sync the
/// person deletes theirs. Hearth's file must then come to the device.
#[test]
fn regression_a_new_file_deleted_while_hearth_made_one_of_its_name() {
    midway_case(
        VolumeRules::LINUX,
        0,
        &[Change::Write(0, 1, 0)],
        &[Change::Write(0, 1, 0)],
        &[Change::Delete(0, 1)],
        3,
    )
    .expect("converges and loses nothing");
}

/// Regression, found by the local run of 20,000 cases (2026-11-28, with
/// R44): the device moves `a`, holding an ignored `.tmp`, into `b` while
/// Hearth deletes both. `b/moved` stays for its ignored file (3.14); `b`,
/// holding only that, stays for the same reason and is listed
/// `kept_for_ignored`, not `holds_listed`, and is not made again on Hearth.
#[test]
fn regression_a_folder_holding_only_a_folder_kept_for_ignored_files() {
    let r = mixed_case(
        0,
        &[Change::Write(0, 2, 0), Change::MoveFolder(0, 1)],
        &[Change::DeleteFolder(0), Change::DeleteFolder(1)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, from the build copy's CI (2026-11-24): on a
/// case-insensitive volume Hearth moves `c/f.txt` to `a/F.txt` (one name
/// with `a/f.txt` here, so it is listed and stays in `c`) and then deletes
/// `c`. The folder waited for a child that will never leave; it now stays
/// with it (3.5 F: a folder survives as far as what is in it does).
#[test]
fn regression_folder_deleted_around_a_listed_item() {
    let r = random_case(
        VolumeRules::WINDOWS,
        0,
        &[],
        &[Change::Move(2, 0, 0, 2), Change::DeleteFolder(2)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, found by the local run of 20,000 cases (2026-11-24): the
/// folder `c` is deleted on disk while Hearth moves `a` into `c`, makes a
/// new `a`, and moves `c` into it. The old `a` waited for `c` to be made,
/// `c` for the new `a`, the new `a` for the old one to free its name: a
/// circle, now broken by the old `a` stepping to a parking name.
#[test]
fn regression_a_circle_of_folder_waits() {
    let r = random_case(
        VolumeRules::WINDOWS,
        0,
        &[Change::DeleteFolder(2)],
        &[
            Change::MoveFolder(0, 2),
            Change::Write(0, 0, 0),
            Change::MoveFolder(2, 0),
        ],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
    let r = random_case(
        VolumeRules::LINUX,
        0,
        &[Change::DeleteFolder(2)],
        &[
            Change::MoveFolder(0, 2),
            Change::Write(0, 0, 0),
            Change::MoveFolder(2, 0),
        ],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, found by the local run of 20,000 cases (2026-11-24): the
/// disk deletes `a` and moves `c` to `b/moved`, while Hearth edits inside
/// `a` and moves `a` to `b/moved`. Hearth's `a` comes back to the disk
/// at its place (it holds an edit), so it keeps the name and the local
/// `c` steps aside, instead of each waiting for the other.
#[test]
fn regression_a_deleted_folder_hearth_moved_keeps_its_name() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        let r = random_case(
            rules,
            0,
            &[Change::DeleteFolder(0), Change::MoveFolder(2, 1)],
            &[Change::Write(0, 0, 0), Change::MoveFolder(0, 1)],
            None,
        );
        assert!(r.is_ok(), "{rules:?}: {r:?}");
    }
}

/// Regression, found by the local run of 20,000 cases (2026-11-24): the
/// disk deletes `a` while Hearth moves `a/f.txt` to `c/F.txt` (one name
/// with `c/f.txt` on this volume) and edits it.
#[test]
fn regression_a_moved_out_edit_onto_a_case_twin() {
    let r = random_case(
        VolumeRules::WINDOWS,
        0,
        &[Change::DeleteFolder(0)],
        &[Change::Move(0, 0, 2, 2), Change::Write(2, 2, 0)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, found by the local run of 20,000 cases after the rulings
/// (2026-11-24): on a case-insensitive volume the disk moves `c/f.txt` to
/// `a/g.txt` and deletes `c`, while Hearth moves it to `a/F.txt` (one name
/// with `a/f.txt` here, so the move back is listed). The deleted folder
/// `c` waited for ever on that file's base.
#[test]
fn regression_a_folder_kept_by_the_base_of_a_listed_move() {
    let r = random_case(
        VolumeRules::WINDOWS,
        0,
        &[Change::Move(2, 2, 0, 1), Change::DeleteFolder(2)],
        &[Change::Move(2, 0, 0, 2)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, from the first run of the property with an ignored name
/// (2026-11-27): the device holds an ignored file in a folder that Hearth
/// deletes and makes again. The old folder stays on the device for the
/// ignored file (listed `kept_for_ignored`); the new folder of the same
/// name then waited for ever for a name the kept folder never gives up,
/// with everything in it. The kept folder is that folder from then on.
#[test]
fn regression_a_folder_kept_for_ignored_files_meets_a_new_folder_of_its_name() {
    mixed_case(
        0,
        &[Change::Write(0, 2, 0)],
        &[Change::DeleteFolder(0), Change::Write(0, 0, 0)],
        None,
    )
    .expect("converges");
}

/// Regression, from the first 20,000 cases of the property with a share
/// (2026-11-27): a folder moved on the device into a folder that is then
/// moved into a share, and a new folder made under the first one's old
/// name. The folder found anew inside the share kept the home mount it
/// was first given, so a file below it was sent to Hearth as a move
/// between two storages, refused 409 `cross_storage`, and listed. An item
/// that is only on the device now takes the mount of its folder.
#[test]
fn regression_a_folder_moved_twice_into_a_share() {
    mixed_case(
        0,
        &[
            Change::MoveFolder(0, 1),
            Change::MoveFolder(1, 2),
            Change::Write(0, 1, 0),
        ],
        &[],
        None,
    )
    .expect("converges");
}

/// Regression, from the 20,000-case run on the circle fix (2026-11-27):
/// the device moves `a` into `b` and `b` into the share, while Hearth
/// moves `a` into `b` too. `b` ended `Stuck`.
#[test]
fn regression_a_folder_moved_into_a_share_after_both_sides_moved_into_it() {
    mixed_case(
        0,
        &[Change::MoveFolder(0, 1), Change::MoveFolder(1, 2)],
        &[Change::MoveFolder(0, 1)],
        None,
    )
    .expect("converges");
}

/// Regression, from a 20,000-case run (2026-11-27, case 9,911 of the
/// case-insensitive property): the device moves folder `a` into `c`;
/// meanwhile Hearth moves `c` into `a`, a new `c` is made there with a
/// file, and `a` (with the old `c` in it) is moved into the new `c`.
/// Three items then waited for each other in a circle that was not seen
/// as one (the old `c` cannot go into `a` while `a` is inside it on
/// disk; `a` cannot go into the new `c` before that is on disk; the new
/// `c` cannot be made while the old one holds its name), and all three
/// ended listed as stuck. The circle is now followed through a folder
/// that sits inside the one that should go into it, and broken where a
/// name is held: the old `c` steps aside.
#[test]
fn regression_two_folders_moved_into_each_other_and_a_new_one_of_the_name() {
    for rules in [VolumeRules::WINDOWS, VolumeRules::LINUX] {
        random_case(
            rules,
            0,
            &[Change::MoveFolder(0, 2)],
            &[
                Change::MoveFolder(2, 0),
                Change::Write(2, 0, 0),
                Change::MoveFolder(0, 2),
            ],
            None,
        )
        .expect("settles with nothing stuck");
    }
}

/// Regressions, from the 20,000-case run that followed the fix above
/// (2026-11-27): that fix had a folder which cannot yet enter another
/// (the other sits inside it on disk) wait for that folder alone, where
/// what frees it may be a third folder moving away; it waited for ever
/// and was listed as stuck. It waits for any operation to end again,
/// unless it is the one that steps aside. The two shrunk cases, one from
/// each of the two properties, on both kinds of volume.
#[test]
fn regression_a_folder_waiting_to_enter_one_inside_it_is_freed_by_a_third() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS] {
        random_case(
            rules,
            3_001_125_816_335_170_200,
            &[Change::MoveFolder(1, 2), Change::MoveFolder(2, 0)],
            &[Change::MoveFolder(0, 1)],
            None,
        )
        .expect("settles with nothing stuck");
        random_case(
            rules,
            641_596_828_713_991_269,
            &[
                Change::MoveFolder(1, 0),
                Change::Write(2, 0, 0),
                Change::MoveFolder(0, 2),
            ],
            &[
                Change::Write(0, 1, 0),
                Change::MoveFolder(2, 1),
                Change::Write(1, 0, 0),
            ],
            None,
        )
        .expect("settles with nothing stuck");
    }
}

/// Found by the 20,000-case run after E23 (older than it: it fails on
/// 3082fbc too): the person edits `b/f.txt` while Hearth deletes `b`,
/// and deletes the file four steps into the sync, before it is hashed.
/// The folder was decided "not ready" while the file's content was not
/// known, which nothing wakes; the file then went unhashed, and the empty
/// folder stayed on the device with a base and no entry on Hearth. The
/// folder now waits for the child whose content is unknown.
#[test]
fn regression_an_edit_in_a_folder_hearth_deleted_then_deleted_here() {
    midway_case(
        VolumeRules::LINUX,
        0,
        &[Change::Write(1, 0, 0)],
        &[Change::DeleteFolder(1)],
        &[Change::Delete(1, 0)],
        4,
    )
    .expect("converges and loses nothing");
}

/// Regression, from the first build of R42 (2026-11-28): Hearth moves
/// `a/f.txt` to `b/g.txt` while the device makes a new `b/g.txt`. Both want
/// exactly one name, which is 3.5's row for a name wanted twice, not R42's
/// (a name the device's volume alone makes one): R42 kept the moved file
/// at its old place, listed, and the new file waited for it for good.
#[test]
fn regression_a_new_file_where_hearth_moves_one_is_not_r42() {
    let r = mixed_case(
        0,
        &[Change::Write(1, 1, 0)],
        &[Change::Move(0, 0, 1, 1)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, from the 20,000-case run on R46 (2026-11-28; it fails on
/// 82cae94 too): the device deletes `b` and moves `a` into the share while
/// Hearth moves `a` into `b` and `b` into the share. Folders wait for each
/// other in a circle, and `a` steps to its parking name in `Team`; the
/// crash after that step made the start's full scan read `Team`, where the
/// parking name fell to the ignore list (`*.hearthtmp`): `a` went missing,
/// was confirmed gone, its delete went to Hearth, and its file stayed on
/// the device hidden under the engine's name. A name tied to an item on its
/// way is now the item's place for the scanner.
#[test]
fn regression_a_crash_while_a_folder_waits_under_its_parking_name() {
    let r = mixed_case(
        0,
        &[Change::DeleteFolder(1), Change::MoveFolder(0, 2)],
        &[
            Change::MoveFolder(0, 1),
            Change::MoveFolder(1, 2),
            Change::Write(1, 0, 0),
        ],
        Some(13),
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, from the 20,000-case run on R51's planner change
/// (2026-11-28): on NTFS the device deletes `a/f.txt` and makes `a/F.txt`
/// (one name here, so the scanner takes it for the same file, edited),
/// while Hearth moves `a/f.txt` to `b/F.txt` beside `b/f.txt` (a clash on
/// this device, listed) and makes a new `a/F.txt`. R51's step had the new
/// entry wait for the listed node to step aside, which it never does: it
/// was neither downloaded nor listed (I10). A listed holder is a clash.
#[test]
fn regression_a_new_entry_onto_the_name_of_a_listed_moved_node() {
    let r = random_case(
        VolumeRules::WINDOWS,
        0,
        &[Change::Delete(0, 0), Change::Write(0, 2, 0)],
        &[Change::Move(0, 0, 1, 2), Change::Write(0, 2, 0)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, review 2026-11-29 finding 5 (the 20,000-case run of
/// `random_changes_with_an_ignored_name_and_a_share`, seed
/// 6090435533843523561): the device moves `Team/f.txt` (in the share) to
/// `a/g.txt` (home), then folder `a` into the share as `Team/moved`, while
/// Hearth deletes `a/f.txt`. The first move's answer kept the share as the
/// mount of the row that held a home number, and the home marker of the
/// second move departed it through `a`; the share's upserts at the lower
/// share number were ignored as stale, the departure was resolved as a
/// removal, and the device unlinked `Team/moved/g.txt`, which Hearth keeps
/// and never sent down again. An answer's row now names the mount its
/// parent is in, a marker departs only what is held in its own mount, and
/// what an answer set is never "kept aside" (docs/core-design.md, "Which
/// reading set a remote row").
#[test]
fn regression_a_file_moved_out_of_a_share_in_a_folder_moved_into_it() {
    let r = mixed_case(
        6_090_435_533_843_523_561,
        &[Change::Move(2, 0, 0, 1), Change::MoveFolder(0, 2)],
        &[Change::Delete(0, 0)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, shrunk from
/// `random_changes_during_a_sync_converge_and_lose_nothing` (2026-11-29,
/// evening): the disk's `stat` of `b/g.txt` was made with a batch pending
/// that the witness says it depends on.
#[test]
fn regression_a_stat_with_a_batch_pending_on_its_path() {
    let r = midway_case(
        VolumeRules::LINUX,
        2_857_233_353_786_908_482,
        &[],
        &[Change::Write(1, 1, 0)],
        &[Change::Write(1, 1, 0), Change::Write(2, 1, 0)],
        9,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, shrunk from `random_changes_with_power_cuts_lose_nothing`
/// (2026-11-29, evening): after power cuts, a `create_file` Hearth had
/// refused went out again unchanged before Hearth's state was read (E23).
#[test]
fn regression_a_refused_create_sent_again_after_power_cuts() {
    let r = power_cut_case(
        2_138_198_678_663_444_483,
        &[Change::Write(0, 1, 0)],
        &[Change::DeleteFolder(2), Change::DeleteFolder(1)],
        &[(34, 0), (16, 0), (1, 0)],
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression, shrunk from `random_changes_with_an_ignored_name_and_a_share`
/// (2026-11-30, at 20,000 cases): a folder written into and moved here
/// while Hearth moved another folder onto that name and deleted the first.
/// The device's folder stays for its ignored file (`kept_for_ignored`);
/// it becomes the folder Hearth moved onto its name (R44 widened, the
/// lead's ruling of 2026-11-30). Before, `b` was listed `name_clash` there
/// for ever.
#[test]
fn regression_a_folder_moved_here_onto_a_name_hearth_moved_a_folder_to() {
    let r = mixed_case(
        0,
        &[Change::Write(0, 2, 0), Change::MoveFolder(0, 2)],
        &[Change::MoveFolder(1, 2), Change::DeleteFolder(0)],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regressions, shrunk from all five random-run properties at 20,000
/// cases (2026-11-30, later), with the witness counting a base's place on
/// the disk at or under it: a call under a folder whose base, in a
/// pending batch, held the folder's old name (a folder renamed aside as a
/// conflict copy, a folder Hearth deleted and made again) was taken for a
/// call that depends on that batch. The engine counts a base's place as a
/// folder's node and a name (`durable::places_of`), and what lies under a
/// place by the node of the folder holding it now; the witness now counts
/// a base's place exactly (review 2026-11-30 delta, G2).
#[test]
fn regression_a_call_under_a_folder_whose_old_name_a_pending_base_held() {
    let cases: [(&str, Result<(), TestCaseError>); 5] = [
        (
            "converge",
            random_case(
                VolumeRules::LINUX,
                13_100_899_336_325_521_900,
                &[Change::Write(2, 1, 0), Change::Write(0, 1, 0)],
                &[
                    Change::DeleteFolder(2),
                    Change::Write(1, 1, 0),
                    Change::Write(2, 0, 0),
                ],
                None,
            ),
        ),
        (
            "during a sync",
            midway_case(
                VolumeRules::LINUX,
                11_916_716_275_316_749_659,
                &[
                    Change::Write(1, 1, 0),
                    Change::Write(1, 0, 0),
                    Change::Write(0, 1, 0),
                    Change::Write(2, 0, 0),
                ],
                &[
                    Change::Write(2, 1, 0),
                    Change::DeleteFolder(0),
                    Change::Write(0, 0, 0),
                ],
                &[Change::Write(0, 1, 0)],
                15,
            ),
        ),
        (
            "case-insensitive",
            random_case(
                VolumeRules::WINDOWS,
                7_879_489_523_292_986_248,
                &[Change::MoveFolder(0, 1), Change::Delete(0, 0)],
                &[Change::DeleteFolder(0), Change::Write(0, 0, 0)],
                None,
            ),
        ),
        (
            "ignored name and a share",
            mixed_case(
                4_654_109_470_741_115_446,
                &[Change::Write(1, 1, 0)],
                &[
                    Change::Write(2, 0, 0),
                    Change::DeleteFolder(1),
                    Change::Write(1, 0, 0),
                ],
                None,
            ),
        ),
        (
            "power cuts",
            power_cut_case(
                3_983_574_577_351_450_994,
                &[Change::MoveFolder(0, 1)],
                &[Change::DeleteFolder(0), Change::Write(0, 0, 0)],
                &[(1, 0)],
            ),
        ),
    ];
    for (what, r) in cases {
        assert!(r.is_ok(), "{what}: {r:?}");
    }
}

/// Regression, shrunk from
/// `random_changes_during_a_sync_converge_and_lose_nothing` (2027-01-02, on
/// three systems): while a new file goes up, the person moves it elsewhere
/// and another file to the place it left. The scanner looked at that place
/// to hash the second file, with a batch about the first not yet durable.
#[test]
fn regression_a_file_moved_to_the_place_a_new_one_left() {
    for (name, after) in (3..9).flat_map(|after| [(3, after), (1, after)]) {
        midway_case(
            VolumeRules::LINUX,
            0,
            &[Change::Write(1, name, 0)],
            &[],
            &[Change::Move(1, name, 2, 1), Change::Move(0, 0, 1, name)],
            after,
        )
        .unwrap_or_else(|e| panic!("name {name}, after {after} steps: {e}"));
    }
}

/// The person's changes of the nightly run's case (2027-01-02, after 98,193
/// good ones): the folder a new file is going up from is moved into another
/// one, a new folder takes its name, and another file the new file's place.
const A_NEW_FOLDER_AT_THE_OLD_NAME: [Change; 3] = [
    Change::MoveFolder(1, 0),
    Change::Write(1, 2, 0),
    Change::Move(0, 0, 1, 1),
];

/// Regression, shrunk from
/// `random_changes_during_a_sync_converge_and_lose_nothing`: the scanner
/// looks at the file in the new folder.
#[test]
fn regression_a_file_in_a_new_folder_at_a_moved_ones_name() {
    for after in 3..9 {
        midway_case(
            VolumeRules::LINUX,
            0,
            &[Change::Write(1, 1, 0)],
            &[],
            &A_NEW_FOLDER_AT_THE_OLD_NAME,
            after,
        )
        .unwrap_or_else(|e| panic!("after {after} steps: {e}"));
    }
}

/// The same with the power cut, as below.
#[test]
fn a_power_cut_while_a_new_folder_takes_a_moved_ones_name_loses_nothing() {
    for after in 3..9 {
        for at in 1..40 {
            for keep in 0..3 {
                midway_cut_case(
                    VolumeRules::LINUX,
                    0,
                    &[Change::Write(1, 1, 0)],
                    &[],
                    &A_NEW_FOLDER_AT_THE_OLD_NAME,
                    after,
                    &[(at, keep)],
                )
                .unwrap_or_else(|e| panic!("after {after}, cut at {at}, kept {keep}: {e}"));
            }
        }
    }
}

/// A file moved to the place a new one left, with the power cut before each of the next steps, and none,
/// one or two of the batches not yet durable left: both files reach Hearth
/// at their new places.
#[test]
fn a_power_cut_while_a_file_takes_the_place_a_new_one_left_loses_nothing() {
    for after in 3..9 {
        for at in 1..40 {
            for keep in 0..3 {
                midway_cut_case(
                    VolumeRules::LINUX,
                    0,
                    &[Change::Write(1, 3, 0)],
                    &[],
                    &[Change::Move(1, 3, 2, 1), Change::Move(0, 0, 1, 3)],
                    after,
                    &[(at, keep)],
                )
                .unwrap_or_else(|e| panic!("after {after}, cut at {at}, kept {keep}: {e}"));
            }
        }
    }
}

/// Regression, found by the 20,000-case run of
/// `random_changes_on_a_case_insensitive_volume` on da7698a: on Hearth,
/// `b/f.txt` moves to `a/F.txt` (one name here with `a/f.txt`), `b` is
/// deleted, and a new `b/f.txt` is written. What cannot sync is listed and
/// everything else converges.
#[test]
fn regression_a_case_twin_moved_out_of_a_folder_deleted_and_made_again() {
    random_case(
        VolumeRules::WINDOWS,
        0,
        &[],
        &[
            Change::Move(1, 0, 0, 2),
            Change::DeleteFolder(1),
            Change::Write(1, 0, 0),
        ],
        None,
    )
    .expect("what cannot sync is listed");
}

/// Regression, found by the end-head run of 20,000 cases at 4166c7e
/// (2026-12-05), on a case-insensitive volume: the device writes a file
/// while Hearth writes another and moves files about. A sync loop (I7).
#[test]
fn regression_seed_4871314954049569935_a_write_and_two_moves_on_hearth() {
    let r = random_case(
        VolumeRules::WINDOWS,
        4_871_314_954_049_569_935,
        &[Change::Write(0, 2, 0)],
        &[
            Change::Write(2, 0, 0),
            Change::Move(2, 0, 0, 2),
            Change::Move(1, 0, 2, 2),
        ],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Regression E82, shrunk from the 20,000-case run of
/// `random_changes_converge_and_lose_nothing` (f9-props-a.log): the person
/// moves folder 0 into 1 and 1 into 2 while Hearth moves 2 into 0, writes
/// a file in 2 and moves 1 into 2: a circle of folder moves on both
/// sides, one level deeper than a folder inside the one that enters it.
/// Fails at 38307d4 (f11-e82-before.log): four nodes listed `Stuck`.
#[test]
fn regression_folder_moves_crossing_on_both_sides() {
    let r = random_case(
        VolumeRules::LINUX,
        0,
        &[Change::MoveFolder(0, 1), Change::MoveFolder(1, 2)],
        &[
            Change::MoveFolder(2, 0),
            Change::Write(2, 0, 0),
            Change::MoveFolder(1, 2),
        ],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// E82's second half (the tenth review, F4): the circle seen through the
/// walk alone (`local_blocker`). The person moves `a` into `b` and `b`
/// into `c`; Hearth moves `c` into `a`, writes `c/f.txt` (a new `c`) and
/// moves `a` into the new `c`. The member that must step aside is reached
/// only by another member's walk, through the folder's child on the way
/// down; walked to the inner folder itself, the circle is not seen and
/// three nodes are listed `Stuck`. Found by a search of every small
/// circle with the walk's old form (the review's mutant g2).
#[test]
fn regression_folder_moves_crossing_on_both_sides_seen_by_the_walk() {
    let r = random_case(
        VolumeRules::LINUX,
        0,
        &[Change::MoveFolder(0, 1), Change::MoveFolder(1, 2)],
        &[
            Change::MoveFolder(2, 0),
            Change::Write(2, 0, 0),
            Change::MoveFolder(0, 2),
        ],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Circles of folder moves three deep on both sides (the eleventh
/// review's F1 and its search).
#[path = "circles_deep.rs"]
mod circles_deep;

/// Circles of folder moves with removals, writes and a share (the twelfth
/// review's F4 and its wide search).
#[path = "rc18_circles.rs"]
mod rc18_circles;

/// Circles with odd names, two shares, removals and writes (the
/// thirteenth review's search).
#[path = "rc19_circles.rs"]
mod rc19_circles;

/// The thirteenth review's blocking self-wake (its scene `rc19_l3`), run
/// through the kit's runner, which now holds an engine at rest to writing
/// nothing (`quiet_at_rest`). On NTFS the person moves `a/b` to the top
/// and `a` into it; Hearth renames `a` to `a:`, a name the volume cannot
/// hold (listed), and refuses forty moves 503. A node waiting behind the
/// listed one woke itself through its own listing at every round, for
/// ever: each round ended idle, so no property or search saw it.
#[test]
fn regression_at_rest_a_folder_waiting_behind_a_listed_name_writes_nothing() {
    let (mut w, e) = synced(
        19_013,
        VolumeRules::WINDOWS,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    w.fs.rename(&["a", "b"], &["b"]);
    w.fs.rename(&["a"], &["b", "a"]);
    w.remote.client_move(&["a"], &["a:"]);
    for _ in 0..40 {
        w.remote
            .faults
            .push_back(crate::testkit::Fault::RefuseRequest(
                "move".into(),
                503,
                "unavailable".into(),
            ));
    }
    let mut e = e;
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let r = run_checked(&mut w, e, None, VolumeRules::WINDOWS);
    assert!(r.is_ok(), "{:?}", r.err());
}

/// The fourteenth review's F4, by an ordinary test: a node that waits for
/// any operation (E82's circle of folder moves on both sides) while an
/// unrelated item is listed (a name NTFS cannot hold, written on Hearth).
/// When the operation it waits for ends, the node is woken and the circle
/// converges; the listing covers nothing of it. A wait recorded on the
/// listed item instead (the review's mutant `wait-any-listed`) is never
/// woken; the kit's oracle (every waiting node decided again at rest)
/// sees the trees change, and I10 sees a node apart and unlisted.
#[test]
fn regression_a_wait_for_any_operation_is_not_covered_by_an_unrelated_listing() {
    let rules = VolumeRules::WINDOWS;
    let mut w = World::new(0, rules);
    let mut saved = initial(&mut w);
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let e = run_checked(&mut w, e, None, rules).expect("synced");
    for c in [Change::MoveFolder(0, 1), Change::MoveFolder(1, 2)] {
        apply_local(&mut w, &c, &mut saved);
    }
    saved.extend(w.fs.user_files().into_values());
    for c in [
        Change::MoveFolder(2, 0),
        Change::Write(2, 0, 0),
        Change::MoveFolder(1, 2),
    ] {
        apply_remote(&mut w, &c, &mut saved);
    }
    w.remote
        .client_write(&["x:y.txt"], b"a name NTFS cannot hold");
    let mut e = e;
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, None, rules).expect("comes to rest, its waits holding");
    let obs = e.observe().expect("ok");
    let listed: Vec<String> = obs.problems.iter().map(|p| p.path.clone()).collect();
    assert_eq!(
        listed,
        vec!["x:y.txt".to_owned()],
        "only the unholdable name is listed"
    );
    assert_empty(&guarantees::i10_problems_listed(&obs));
    let mut hearth = w.remote.files();
    hearth.remove("x:y.txt");
    assert_eq!(w.fs.user_files(), hearth, "the circle converged");
}

/// The same with the review's L3 world, where the wait is for any
/// operation through the circle's walk (`Planner::wait_on_the_way`): on
/// NTFS the person moves `a/b` to the top and `a` into it; Hearth's
/// moves are refused for a while, and an unrelated file with a name NTFS
/// cannot hold is listed. `a` waits for the move of `b`, not for that
/// listing: when the move goes, `a` follows, and all but the listed file
/// converge.
#[test]
fn regression_a_circle_waiting_for_a_move_is_not_covered_by_an_unrelated_listing() {
    let (mut w, e) = synced(
        19_015,
        VolumeRules::WINDOWS,
        &[(&["a", "f.txt"], b"a"), (&["a", "b", "g.txt"], b"b")],
    );
    w.fs.rename(&["a", "b"], &["b"]);
    w.fs.rename(&["a"], &["b", "a"]);
    w.remote
        .client_write(&["x:y.txt"], b"a name NTFS cannot hold");
    for _ in 0..40 {
        w.remote
            .faults
            .push_back(crate::testkit::Fault::RefuseRequest(
                "move".into(),
                503,
                "unavailable".into(),
            ));
    }
    let mut e = e;
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, None, VolumeRules::WINDOWS)
        .expect("comes to rest, its waits holding");
    let obs = e.observe().expect("ok");
    let listed: Vec<String> = obs.problems.iter().map(|p| p.path.clone()).collect();
    assert_eq!(
        listed,
        vec!["x:y.txt".to_owned()],
        "only the unholdable name is listed"
    );
    let mut hearth = w.remote.files();
    hearth.remove("x:y.txt");
    assert_eq!(w.fs.user_files(), hearth, "the circle converged");
}

/// Regression, shrunk from `random_changes_with_an_ignored_name_and_a_share`
/// at 20,000 cases (2026-12-06; fails on 539b9ac): the device moves
/// `Team/f.txt` (the share) to `a/h`, `a/f.txt` into the share as
/// `Team/f.txt`, and `a/h` to `a/f.txt`: the two files trade places
/// across the two mounts. The run ended with `Team/f.txt` and `a/f.txt`
/// listed `Stuck`.
#[test]
fn regression_two_files_trade_places_across_mounts() {
    let r = mixed_case(
        0,
        &[
            Change::Move(2, 0, 0, 3),
            Change::Move(0, 0, 2, 0),
            Change::Move(0, 3, 0, 0),
        ],
        &[],
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// The kit's at-rest check itself (the fourteenth review's F6, R13rest):
/// an engine at rest whose store is written in a round that ends idle is
/// caught. A synced world at rest; one of its settled nodes is marked to
/// be planned again behind the engine's back, as a self-wake would: the
/// round plans it (Clean, nothing sent) and writes the mark away. The check
/// must fail; with no rounds it saw nothing.
#[test]
fn the_at_rest_check_catches_a_store_written_by_a_round_that_ends_idle() {
    use crate::store::Write;
    let (mut w, e) = synced(19_016, VolumeRules::LINUX, &[(&["d", "f.txt"], b"f")]);
    let mut e = e;
    let n = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|v| {
            v.local_path
                .as_ref()
                .map(crate::names::LocalPath::display)
                .as_deref()
                == Some("d/f.txt")
        })
        .expect("synced")
        .node;
    e.store_mut().apply(vec![Write::MarkDirty(n)]).expect("ok");
    let r = quiet_at_rest(&mut w, &mut e);
    assert!(r.is_err(), "a write at rest passed the at-rest check");
}

/// The fourteenth review's search: three devices, stops, power cuts,
/// shares leaving, refusals (with its own oracle, `waits_hold_when_decided_again`).
#[path = "rc20_circles.rs"]
mod rc20_circles;
