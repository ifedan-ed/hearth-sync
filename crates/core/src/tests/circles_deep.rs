//! Circles of folder moves three deep on both sides (the eleventh
//! review's F1, docs/reviews/2026-12-05-core-fixes-11.md in the review's
//! branch). Six folders, `a`, `a/p`, `a/p/q`, `b`, `b/r` and `c`, a file
//! in each, synced; then up to two folder moves on the device and up to
//! three changes on Hearth (folder moves, or a write at a folder's first
//! path, which makes a new folder where the old one left). Folders are
//! tracked by identity on each side, so a folder carried by its parent is
//! still moved by a later change; a move into itself is skipped, as the
//! person could not make it. Each case runs to rest under the property's
//! own checks (`run_checked`, `check_settled`): converged, nothing
//! listed, nothing lost, quiet.
//!
//! The family, as the rules ask of an adversarial one:
//! - `known_failing_cases`: every case the review's search found failing
//!   at ee790c3 (357 of 150,000), run in every ordinary test run;
//! - `sampled`: the review's generator (splitmix64 from a fixed state, the
//!   same cases every run), `HEARTH_CIRCLE_CASES` cases (2,000 in an
//!   ordinary run; 150,000 is the review's full search);
//! - `one_by_two_exhaustive` and `three_folders_two_by_three`: the
//!   review's exhaustive one-by-two search (79,200 cases) and the tenth
//!   review's three-folder search (97,872 cases), run by name.
//!
//! Included as a child of `tests::props` (its runner and checks).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::names::LocalPath;
use Deep::{Move as M, Write as W};

/// The folders of the world, by their first path: three deep under `a`.
const DEEP: [&[&str]; 6] = [
    &["a"],
    &["a", "p"],
    &["a", "p", "q"],
    &["b"],
    &["b", "r"],
    &["c"],
];

/// One change of the search.
#[derive(Clone, Copy, Debug)]
enum Deep {
    /// Folder `s` moved into folder `d` as `m<s>`, where each is now.
    Move(usize, usize),
    /// Hearth writes `n.txt` at folder `k`'s first path (a new folder
    /// where that path is free now).
    Write(usize),
    /// Hearth renames folder `k`, where it is now, to `n<k>:`, a name a
    /// Windows volume cannot hold (the thirteenth review's L3 shape).
    Rename(usize),
}

/// One case: the seed of its world, the device's changes, Hearth's.
type Case = (u64, Vec<Deep>, Vec<Deep>);

/// The current paths of the folders on one side, by folder.
struct Places(Vec<Vec<String>>);

impl Places {
    fn new() -> Self {
        Places(
            DEEP.iter()
                .map(|p| p.iter().map(|s| (*s).to_owned()).collect())
                .collect(),
        )
    }

    /// The new path of `s` moved into `d`, or none when `d` is `s` or
    /// below it.
    fn target(&self, s: usize, d: usize) -> Option<Vec<String>> {
        if s == d || self.0[d].starts_with(&self.0[s]) {
            return None;
        }
        let mut t = self.0[d].clone();
        t.push(format!("m{s}"));
        Some(t)
    }

    /// Records the move of `s` to `to`: every folder below it follows.
    fn moved(&mut self, s: usize, to: &[String]) {
        let from = self.0[s].clone();
        for p in &mut self.0 {
            if p.starts_with(&from) {
                let rest: Vec<String> = p[from.len()..].to_vec();
                *p = to.iter().cloned().chain(rest).collect();
            }
        }
    }
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// One case: the deep tree synced, the device's changes, Hearth's, then
/// the run and the checks of `random_case`, on a Linux volume.
fn deep_case(seed: u64, locals: &[Deep], remotes: &[Deep]) -> Result<(), TestCaseError> {
    deep_case_on(VolumeRules::LINUX, seed, locals, remotes)
}

/// `deep_case` on a volume of these rules. On one that compares names
/// regardless of case (Windows) what does not converge must be listed,
/// and nothing `Stuck` (`check_settled`, as `random_case`).
fn deep_case_on(
    rules: VolumeRules,
    seed: u64,
    locals: &[Deep],
    remotes: &[Deep],
) -> Result<(), TestCaseError> {
    let mut w = World::new(seed, rules);
    let mut saved = Vec::new();
    for (i, p) in DEEP.iter().enumerate() {
        let mut f: Vec<&str> = p.to_vec();
        f.push("f.txt");
        let body = format!("initial {i}").into_bytes();
        w.remote.client_write(&f, &body);
        saved.push(body);
    }
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let mut e = run_checked(&mut w, e, None, rules)?;
    prop_assert_eq!(w.fs.user_files(), w.remote.files());
    let mut here = Places::new();
    for c in locals {
        if let Deep::Move(s, d) = *c
            && let Some(t) = here.target(s, d)
            && w.fs.exists(&strs(&here.0[s]))
            && w.fs.exists(&strs(&here.0[d]))
        {
            w.fs.rename(&strs(&here.0[s]), &strs(&t));
            here.moved(s, &t);
        }
    }
    saved.extend(w.fs.user_files().into_values());
    let mut there = Places::new();
    for (k, c) in remotes.iter().enumerate() {
        match *c {
            Deep::Move(s, d) => {
                if let Some(t) = there.target(s, d)
                    && w.remote.id_at(&strs(&there.0[s])).is_some()
                    && w.remote.id_at(&strs(&there.0[d])).is_some()
                    && w.remote.id_at(&strs(&t)).is_none()
                {
                    w.remote.client_move(&strs(&there.0[s]), &strs(&t));
                    there.moved(s, &t);
                }
            }
            Deep::Write(f) => {
                let mut p: Vec<&str> = DEEP[f].to_vec();
                p.push("n.txt");
                let body = format!("remote {k}").into_bytes();
                saved.push(body.clone());
                w.remote.client_write(&p, &body);
            }
            Deep::Rename(f) => {
                let mut t = there.0[f].clone();
                t.pop();
                t.push(format!("n{f}:"));
                if w.remote.id_at(&strs(&there.0[f])).is_some()
                    && w.remote.id_at(&strs(&t)).is_none()
                {
                    w.remote.client_move(&strs(&there.0[f]), &strs(&t));
                    there.moved(f, &t);
                }
            }
        }
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, None, rules)?;
    check_settled(&mut w, e, &saved, !rules.case_insensitive(), seed)
}

/// Every move of one folder into another.
fn moves() -> Vec<Deep> {
    let mut v = Vec::new();
    for s in 0..DEEP.len() {
        for d in 0..DEEP.len() {
            if s != d {
                v.push(Deep::Move(s, d));
            }
        }
    }
    v
}

/// Hearth's choices of one change: none, a move, or a write.
fn remote_options() -> Vec<Option<Deep>> {
    let mut v: Vec<Option<Deep>> = vec![None];
    v.extend(moves().into_iter().map(Some));
    v.extend((0..DEEP.len()).map(|k| Some(Deep::Write(k))));
    v
}

/// `remote_options` and a rename to a name Windows cannot hold.
fn remote_options_with_renames() -> Vec<Option<Deep>> {
    let mut v = remote_options();
    v.extend((0..DEEP.len()).map(|k| Some(Deep::Rename(k))));
    v
}

/// Runs every case on all the machine's threads and returns the failing
/// ones, each with the start of its error, in the order of `cases` (so the
/// output of a run is the same whatever the threads do). A case that
/// panics (the engine's step returned an error) is a failure of its own,
/// and the search goes on.
pub(super) fn run_all<C: Sync>(
    cases: &[C],
    run: impl Fn(&C) -> Result<(), TestCaseError> + Sync,
) -> Vec<(usize, String)> {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let next = AtomicUsize::new(0);
    let mut failed: Vec<(usize, String)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(c) = cases.get(i) else {
                            break;
                        };
                        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(c))) {
                            Ok(Ok(())) => {}
                            Ok(Err(e)) => {
                                mine.push((i, format!("{e}").chars().take(240).collect()));
                            }
                            Err(_) => mine.push((i, "panicked".into())),
                        }
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|h| h.join().expect("a worker of the search"))
            .collect()
    });
    failed.sort();
    failed
}

/// Runs the deep cases, prints each failure and the count, and fails when
/// any case failed.
fn assert_deep_cases(name: &str, cases: &[Case]) {
    assert_deep_cases_on(VolumeRules::LINUX, name, cases);
}

/// `assert_deep_cases` on a volume of these rules.
fn assert_deep_cases_on(rules: VolumeRules, name: &str, cases: &[Case]) {
    let failed = run_all(cases, |(seed, l, r)| deep_case_on(rules, *seed, l, r));
    for (i, msg) in &failed {
        let (seed, l, r) = &cases[*i];
        println!("CIRCLE FAIL {name} seed {seed} locals {l:?} remotes {r:?}: {msg}");
    }
    println!(
        "CIRCLE {name} cases {} failures {}",
        cases.len(),
        failed.len()
    );
    assert!(
        failed.is_empty(),
        "{} of {} cases failed",
        failed.len(),
        cases.len()
    );
}

/// The review's generator: `on_device` device moves and three Hearth
/// changes drawn by splitmix64 from the fixed `state`, a move on each side
/// at least; the first `n` such cases.
fn sampled_cases(n: usize, on_device: usize, state: u64) -> Vec<Case> {
    sampled_cases_of(n, on_device, state, &remote_options())
}

/// `sampled_cases` with Hearth's changes drawn from `ropts`.
fn sampled_cases_of(
    n: usize,
    on_device: usize,
    mut state: u64,
    ropts: &[Option<Deep>],
) -> Vec<Case> {
    let mv = moves();
    let mut lopts: Vec<Option<Deep>> = vec![None];
    lopts.extend(mv.iter().copied().map(Some));
    let mut next = move |m: usize| -> usize {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        usize::try_from(z % (m as u64)).expect("below m, which is a usize")
    };
    let mut cases = Vec::with_capacity(n);
    while cases.len() < n {
        let locals: Vec<Deep> = (0..on_device)
            .filter_map(|_| lopts[next(lopts.len())])
            .collect();
        let remotes: Vec<Deep> = (0..3).filter_map(|_| ropts[next(ropts.len())]).collect();
        if locals.is_empty() || !remotes.iter().any(|c| matches!(c, Deep::Move(..))) {
            continue;
        }
        let seed = next(1 << 20) as u64;
        cases.push((seed, locals, remotes));
    }
    cases
}

/// The number of sampled cases: `HEARTH_CIRCLE_CASES` when set (150,000
/// is the review's full search), else 2,000, a few seconds of an
/// ordinary run.
pub(super) fn sample_size() -> usize {
    match std::env::var("HEARTH_CIRCLE_CASES") {
        Ok(v) => v.parse().expect("HEARTH_CIRCLE_CASES is a number of cases"),
        Err(_) => 2_000,
    }
}

/// The review's search, sampled (`sample_size`), on a Linux volume and on a
/// Windows one.
#[test]
fn sampled() {
    let cases = sampled_cases(sample_size(), 2, 0x1717_1717_1717_1717);
    assert_deep_cases("sampled", &cases);
    assert_deep_cases_on(VolumeRules::WINDOWS, "sampled_windows", &cases);
}

/// The thirteenth review's dimension: Hearth may also rename a folder to
/// a name Windows cannot hold, and every case runs on a Linux volume and
/// on a Windows one; two folder moves on the device, three changes on
/// Hearth, from another fixed state (`sample_size` cases on each).
#[test]
fn with_renames_sampled() {
    let cases = sampled_cases_of(
        sample_size(),
        2,
        0x4444_1313_4444_1313,
        &remote_options_with_renames(),
    );
    assert_deep_cases_on(VolumeRules::LINUX, "renames_linux", &cases);
    assert_deep_cases_on(VolumeRules::WINDOWS, "renames_windows", &cases);
}

/// Wider than the review's: three folder moves on the device, three
/// changes on Hearth, from another fixed state (`sample_size` cases).
#[test]
#[ignore = "the three-by-three search: run by name"]
fn three_by_three_sampled() {
    assert_deep_cases(
        "three_by_three",
        &sampled_cases(sample_size(), 3, 0x3333_0000_3333_0000),
    );
}

/// Every case of the review's 150,000 that failed at ee790c3 (332 listed
/// folders `Stuck`, 25 a move retried for ever and listed nowhere): its
/// seed, the device's changes, Hearth's.
const KNOWN_FAILING: &[(u64, &[Deep], &[Deep])] = &[
    (114, &[M(4, 1), M(3, 4)], &[M(0, 1), M(5, 4), M(0, 4)]),
    (373, &[M(2, 3), M(1, 2)], &[W(0), M(0, 1), M(2, 1)]),
    (1_616, &[M(4, 5), M(3, 4)], &[M(5, 3), M(5, 3), M(4, 3)]),
    (5_308, &[M(2, 3), M(0, 2)], &[M(3, 2), M(4, 5), W(2)]),
    (6_984, &[M(4, 2), M(3, 4)], &[W(0), W(4), M(2, 4)]),
    (11_965, &[M(4, 1), M(3, 4)], &[M(0, 4), M(5, 2), M(3, 0)]),
    (11_978, &[M(2, 3), M(1, 2)], &[M(4, 1), M(2, 1)]),
    (13_766, &[M(2, 5), M(0, 2)], &[M(2, 1), M(4, 2), M(0, 2)]),
    (18_321, &[M(1, 5), M(0, 1)], &[M(1, 0), M(1, 2), W(1)]),
    (19_299, &[M(1, 4), M(0, 1)], &[M(3, 1), M(2, 1), M(1, 0)]),
    (20_893, &[M(1, 4), M(0, 1)], &[M(5, 3), M(3, 1), M(0, 4)]),
    (25_617, &[M(1, 4), M(0, 2)], &[W(1), W(5), M(4, 1)]),
    (32_102, &[M(2, 3), M(0, 2)], &[M(2, 1), W(2), M(4, 0)]),
    (32_171, &[M(1, 3), M(0, 2)], &[M(4, 1), M(1, 0), M(4, 0)]),
    (33_711, &[M(1, 4), M(0, 1)], &[M(3, 2), W(3), M(5, 3)]),
    (49_000, &[M(4, 0), M(3, 4)], &[M(0, 4), M(3, 1), M(5, 2)]),
    (54_550, &[M(4, 1), M(3, 4)], &[M(1, 4), W(3), M(4, 2)]),
    (58_947, &[M(2, 4), M(0, 2)], &[W(0), M(4, 2), M(2, 4)]),
    (61_928, &[M(4, 5), M(3, 4)], &[M(5, 4), M(5, 1), M(5, 4)]),
    (62_336, &[M(1, 4), M(0, 1)], &[M(0, 2), M(3, 2), M(1, 2)]),
    (66_277, &[M(1, 3), M(0, 2)], &[M(2, 1), M(3, 1), M(5, 1)]),
    (69_684, &[M(2, 5), M(1, 2)], &[W(0), M(2, 1), M(4, 1)]),
    (70_929, &[M(1, 5), M(0, 2)], &[M(0, 2), M(5, 4), M(1, 0)]),
    (76_147, &[M(4, 0), M(3, 4)], &[M(0, 4), M(1, 0), M(1, 0)]),
    (76_586, &[M(2, 5), M(1, 2)], &[M(3, 2), M(5, 4), M(4, 5)]),
    (82_240, &[M(2, 0), M(1, 2)], &[M(2, 1), M(4, 5), M(0, 5)]),
    (83_195, &[M(1, 3), M(0, 1)], &[M(2, 3), M(1, 0), M(2, 3)]),
    (89_939, &[M(1, 3), M(0, 2)], &[M(5, 4), M(3, 2), W(2)]),
    (94_852, &[M(2, 5), M(0, 2)], &[M(1, 2), M(5, 3), M(3, 2)]),
    (96_912, &[M(2, 3), M(1, 2)], &[M(5, 1), M(3, 2), W(2)]),
    (97_480, &[M(1, 3), M(0, 1)], &[M(5, 2), M(1, 0), M(3, 4)]),
    (102_890, &[M(2, 5), M(0, 2)], &[M(5, 1), M(2, 1), M(4, 2)]),
    (103_755, &[M(1, 5), M(0, 2)], &[M(3, 0), W(5), M(5, 2)]),
    (118_023, &[M(4, 2), M(3, 4)], &[M(5, 4), M(3, 4), M(1, 4)]),
    (118_578, &[M(1, 3), M(0, 1)], &[M(1, 0), M(1, 0), M(5, 2)]),
    (118_966, &[M(4, 2), M(3, 4)], &[M(4, 3), M(2, 1), W(5)]),
    (120_685, &[M(1, 4), M(0, 2)], &[M(3, 2), M(4, 5), M(5, 2)]),
    (121_793, &[M(1, 4), M(0, 2)], &[M(1, 0), W(3), M(3, 2)]),
    (122_383, &[M(1, 4), M(0, 1)], &[M(1, 0), M(4, 1)]),
    (123_919, &[M(1, 4), M(0, 1)], &[M(3, 0), M(1, 0), W(2)]),
    (124_873, &[M(2, 3), M(0, 2)], &[M(3, 4), M(2, 1)]),
    (126_285, &[M(4, 1), M(3, 4)], &[M(0, 4), M(2, 4)]),
    (129_420, &[M(1, 5), M(0, 2)], &[W(5), W(1), M(5, 1)]),
    (134_317, &[M(1, 4), M(0, 1)], &[W(2), M(4, 2)]),
    (137_863, &[M(2, 4), M(1, 2)], &[M(4, 5), W(0), M(2, 1)]),
    (138_319, &[M(1, 4), M(0, 2)], &[M(1, 0), M(4, 2), W(3)]),
    (139_857, &[M(1, 4), M(0, 1)], &[M(3, 1), M(3, 5), M(3, 1)]),
    (143_819, &[M(1, 4), M(0, 2)], &[M(4, 3), M(1, 2), M(4, 1)]),
    (147_323, &[M(2, 3), M(0, 2)], &[M(3, 5), M(2, 1), M(5, 1)]),
    (150_736, &[M(2, 3), M(1, 2)], &[M(2, 1), M(3, 4), M(5, 2)]),
    (159_233, &[M(4, 5), M(3, 4)], &[M(4, 3), M(0, 1), M(2, 5)]),
    (159_488, &[M(1, 4), M(0, 2)], &[M(3, 2), M(0, 1), M(0, 2)]),
    (167_015, &[M(4, 5), M(3, 4)], &[M(2, 0), M(5, 4), M(0, 5)]),
    (172_362, &[M(1, 3), M(0, 2)], &[M(5, 2), M(2, 1), M(3, 2)]),
    (173_132, &[M(1, 3), M(0, 2)], &[M(3, 4), W(3), M(3, 2)]),
    (175_768, &[M(1, 5), M(0, 1)], &[W(5), M(4, 3), M(5, 2)]),
    (176_198, &[M(1, 3), M(0, 1)], &[M(1, 2), M(1, 0), M(2, 5)]),
    (177_511, &[M(1, 4), M(0, 2)], &[M(1, 0), M(5, 3), M(4, 0)]),
    (185_611, &[M(1, 4), M(0, 1)], &[M(1, 0), W(5), M(3, 1)]),
    (188_445, &[M(1, 5), M(0, 1)], &[M(1, 2), M(2, 1), M(1, 0)]),
    (191_219, &[M(1, 3), M(0, 1)], &[W(4), M(3, 1), M(2, 3)]),
    (191_993, &[M(2, 4), M(1, 2)], &[M(5, 3), M(3, 2), M(3, 4)]),
    (194_615, &[M(2, 3), M(0, 2)], &[M(2, 1), M(4, 2), M(4, 5)]),
    (196_100, &[M(2, 4), M(0, 2)], &[M(4, 3), M(2, 1), W(1)]),
    (202_940, &[M(1, 4), M(0, 1)], &[W(1), M(4, 1), M(3, 2)]),
    (207_157, &[M(4, 1), M(3, 4)], &[M(1, 4), M(0, 1), W(4)]),
    (208_685, &[M(4, 1), M(3, 4)], &[M(2, 3), M(5, 1), M(1, 4)]),
    (213_581, &[M(2, 3), M(1, 2)], &[M(3, 2), M(4, 3), M(0, 5)]),
    (216_923, &[M(2, 4), M(0, 2)], &[M(4, 2), M(5, 4), M(2, 1)]),
    (219_499, &[M(2, 3), M(0, 2)], &[M(2, 1), W(1)]),
    (220_606, &[M(4, 2), M(3, 4)], &[M(5, 3), M(0, 5), M(4, 3)]),
    (220_929, &[M(2, 3), M(1, 2)], &[W(4), M(2, 3), M(2, 1)]),
    (222_696, &[M(2, 0), M(1, 2)], &[M(2, 1), W(5)]),
    (222_919, &[M(4, 0), M(3, 4)], &[W(2), M(4, 3), W(2)]),
    (224_885, &[M(1, 5), M(0, 1)], &[M(1, 0), M(3, 0), M(5, 1)]),
    (231_042, &[M(1, 3), M(0, 2)], &[W(3), M(1, 0), M(5, 2)]),
    (236_885, &[M(2, 4), M(1, 2)], &[M(3, 2), W(0), M(0, 2)]),
    (237_710, &[M(1, 4), M(0, 2)], &[M(3, 4), M(4, 2), W(1)]),
    (242_512, &[M(2, 3), M(0, 2)], &[W(4), M(3, 2), M(2, 1)]),
    (244_147, &[M(2, 4), M(1, 2)], &[M(2, 5), M(2, 0), M(2, 1)]),
    (245_816, &[M(4, 1), M(3, 4)], &[M(1, 0), M(0, 4), W(3)]),
    (251_901, &[M(1, 5), M(0, 2)], &[M(4, 2), M(5, 1), M(4, 0)]),
    (251_920, &[M(2, 5), M(0, 2)], &[M(3, 2), M(5, 3), M(4, 3)]),
    (256_898, &[M(1, 4), M(0, 1)], &[M(3, 4), M(5, 0), M(3, 2)]),
    (257_145, &[M(2, 3), M(1, 2)], &[M(5, 1), M(3, 2), M(5, 2)]),
    (261_281, &[M(1, 3), M(0, 1)], &[W(3), M(3, 1), M(5, 0)]),
    (262_044, &[M(1, 5), M(0, 1)], &[W(1), M(1, 0), W(2)]),
    (262_865, &[M(1, 4), M(0, 2)], &[M(3, 2), M(0, 3), M(4, 1)]),
    (264_595, &[M(4, 5), M(3, 4)], &[M(5, 4), M(0, 3), M(0, 3)]),
    (267_118, &[M(2, 3), M(1, 2)], &[M(2, 1), W(3), M(5, 2)]),
    (267_821, &[M(4, 5), M(3, 4)], &[M(2, 0), M(4, 3), M(1, 2)]),
    (273_767, &[M(2, 4), M(0, 2)], &[M(0, 2), M(2, 1), M(3, 0)]),
    (277_319, &[M(2, 3), M(1, 2)], &[W(3), M(3, 2), W(0)]),
    (279_807, &[M(1, 3), M(0, 1)], &[M(1, 0), W(1), M(4, 5)]),
    (281_154, &[M(4, 5), M(3, 4)], &[M(5, 0), M(4, 0), M(4, 3)]),
    (286_306, &[M(4, 5), M(3, 4)], &[M(4, 3), M(1, 5), M(1, 0)]),
    (287_863, &[M(2, 5), M(0, 2)], &[M(4, 1), M(3, 0), M(2, 1)]),
    (292_629, &[M(4, 1), M(3, 4)], &[M(2, 1), M(2, 0), M(0, 4)]),
    (297_356, &[M(4, 5), M(3, 4)], &[M(2, 4), W(3), M(4, 3)]),
    (298_037, &[M(1, 4), M(0, 1)], &[M(3, 2), W(4), W(4)]),
    (298_790, &[M(4, 2), M(3, 4)], &[M(2, 4), M(4, 2), M(1, 3)]),
    (299_851, &[M(4, 2), M(3, 4)], &[M(1, 4), M(3, 2), M(3, 1)]),
    (310_349, &[M(1, 5), M(0, 2)], &[M(4, 0), M(5, 1), M(4, 3)]),
    (314_303, &[M(4, 2), M(3, 4)], &[M(1, 4), M(1, 4), M(4, 2)]),
    (317_718, &[M(1, 4), M(0, 1)], &[M(0, 2), M(4, 5), M(5, 2)]),
    (321_173, &[M(4, 2), M(3, 4)], &[M(4, 3), M(1, 5), M(0, 4)]),
    (326_481, &[M(1, 5), M(0, 1)], &[M(5, 4), M(4, 0), M(1, 0)]),
    (332_034, &[M(1, 4), M(0, 1)], &[M(4, 2), M(2, 1), M(1, 0)]),
    (334_394, &[M(1, 4), M(0, 2)], &[M(4, 2), W(4), M(0, 1)]),
    (335_159, &[M(4, 5), M(3, 4)], &[W(3), M(0, 5), M(4, 3)]),
    (340_801, &[M(2, 3), M(0, 2)], &[M(4, 2), M(2, 4), M(3, 4)]),
    (344_508, &[M(2, 4), M(0, 2)], &[M(2, 1), M(4, 5), M(4, 3)]),
    (356_804, &[M(2, 4), M(1, 2)], &[M(4, 0), M(3, 4), M(2, 1)]),
    (357_514, &[M(1, 4), M(0, 2)], &[M(5, 0), M(1, 2), M(4, 2)]),
    (359_845, &[M(4, 2), M(3, 4)], &[M(1, 4), M(1, 4)]),
    (363_083, &[M(1, 4), M(0, 2)], &[W(5), W(0), M(3, 1)]),
    (367_103, &[M(4, 5), M(3, 4)], &[M(5, 4), M(1, 0)]),
    (370_170, &[M(1, 4), M(0, 2)], &[M(3, 1), M(1, 3), W(4)]),
    (371_757, &[M(1, 5), M(0, 2)], &[M(5, 2), M(2, 1), M(3, 1)]),
    (376_231, &[M(1, 4), M(0, 2)], &[M(3, 1), M(3, 2), M(5, 4)]),
    (378_919, &[M(4, 1), M(3, 4)], &[M(2, 1), M(1, 4), W(0)]),
    (381_529, &[M(1, 4), M(0, 1)], &[M(3, 0), M(0, 2), M(4, 2)]),
    (390_623, &[M(1, 5), M(0, 1)], &[M(2, 5), M(5, 1), M(5, 1)]),
    (391_647, &[M(1, 3), M(0, 2)], &[M(3, 1), M(4, 5), W(2)]),
    (392_492, &[M(2, 0), M(1, 2)], &[M(1, 2), M(2, 1), M(2, 1)]),
    (392_952, &[M(2, 3), M(1, 2)], &[W(0), M(3, 2), W(3)]),
    (397_975, &[M(1, 3), M(0, 1)], &[M(5, 2), M(5, 1), M(1, 0)]),
    (405_065, &[M(4, 0), M(3, 4)], &[M(0, 3), M(0, 2), M(4, 3)]),
    (413_964, &[M(2, 4), M(0, 2)], &[M(4, 2), M(0, 1), M(1, 0)]),
    (415_668, &[M(1, 3), M(0, 1)], &[M(1, 0), M(5, 4), M(2, 5)]),
    (424_239, &[M(4, 5), M(3, 4)], &[M(0, 5), M(0, 5), M(4, 3)]),
    (424_548, &[M(1, 5), M(0, 2)], &[M(5, 1), M(4, 2), M(0, 1)]),
    (431_826, &[M(4, 2), M(3, 4)], &[M(1, 0), M(1, 4), M(5, 2)]),
    (434_216, &[M(2, 4), M(0, 2)], &[M(3, 1), M(4, 2), W(2)]),
    (438_079, &[M(1, 5), M(0, 1)], &[M(5, 1), M(0, 2), M(4, 2)]),
    (438_703, &[M(1, 5), M(0, 1)], &[M(5, 1), M(3, 0), W(4)]),
    (443_441, &[M(4, 5), M(3, 4)], &[M(1, 2), M(4, 1), M(4, 3)]),
    (450_643, &[M(2, 3), M(1, 2)], &[M(3, 1), M(3, 2), W(2)]),
    (453_034, &[M(2, 4), M(1, 2)], &[M(3, 0), M(3, 2), M(5, 0)]),
    (453_356, &[M(1, 3), M(0, 1)], &[M(0, 2), M(3, 0), M(1, 0)]),
    (457_321, &[M(2, 4), M(1, 2)], &[M(0, 4), M(2, 1), M(0, 3)]),
    (458_014, &[M(1, 4), M(0, 2)], &[M(0, 2), M(4, 1), M(3, 1)]),
    (458_995, &[M(1, 4), M(0, 1)], &[M(0, 2), M(1, 0), M(2, 3)]),
    (468_853, &[M(2, 3), M(0, 2)], &[M(5, 3), M(3, 2), M(4, 0)]),
    (470_678, &[M(2, 3), M(0, 2)], &[M(4, 2), M(1, 2), M(3, 2)]),
    (474_449, &[M(1, 5), M(0, 1)], &[M(5, 1), M(4, 1), M(3, 0)]),
    (474_720, &[M(4, 0), M(3, 4)], &[M(1, 5), M(1, 0), M(0, 4)]),
    (484_758, &[M(1, 5), M(0, 1)], &[M(4, 3), M(5, 2), M(0, 2)]),
    (486_324, &[M(1, 4), M(0, 2)], &[M(1, 3), M(1, 0), M(3, 0)]),
    (487_048, &[M(2, 4), M(1, 2)], &[M(2, 1), M(4, 1), M(3, 4)]),
    (487_453, &[M(4, 0), M(3, 4)], &[M(4, 3), M(1, 3), M(0, 4)]),
    (488_854, &[M(4, 0), M(3, 4)], &[M(0, 5), M(2, 1), M(0, 4)]),
    (489_312, &[M(2, 3), M(0, 2)], &[M(2, 1), M(4, 3), M(4, 3)]),
    (491_723, &[M(2, 4), M(1, 2)], &[W(4), M(3, 2), M(4, 2)]),
    (491_824, &[M(4, 2), M(3, 4)], &[W(0), M(4, 3), M(0, 1)]),
    (494_543, &[M(4, 0), M(3, 4)], &[M(0, 4), M(0, 4), M(0, 2)]),
    (500_807, &[M(1, 5), M(0, 1)], &[M(2, 0), W(5), M(5, 1)]),
    (500_895, &[M(4, 5), M(3, 4)], &[M(0, 5), M(0, 3), M(4, 3)]),
    (501_503, &[M(4, 2), M(3, 4)], &[M(0, 4), M(5, 3)]),
    (501_969, &[M(1, 4), M(0, 1)], &[M(5, 0), M(3, 2), M(4, 1)]),
    (502_335, &[M(4, 5), M(3, 4)], &[M(5, 0), W(5), M(0, 4)]),
    (502_962, &[M(1, 4), M(0, 1)], &[W(2), M(4, 3), M(4, 2)]),
    (505_313, &[M(4, 1), M(3, 4)], &[M(0, 5), M(4, 3), M(0, 4)]),
    (509_141, &[M(1, 4), M(0, 2)], &[W(1), M(5, 1), M(3, 1)]),
    (511_571, &[M(1, 3), M(0, 1)], &[M(2, 3), W(4), M(1, 0)]),
    (511_827, &[M(4, 0), M(3, 4)], &[M(1, 5), M(5, 4), M(0, 4)]),
    (512_310, &[M(1, 4), M(0, 2)], &[M(3, 1), M(5, 0), M(1, 2)]),
    (514_436, &[M(4, 1), M(3, 4)], &[M(5, 0), M(1, 4), M(5, 0)]),
    (519_747, &[M(2, 4), M(1, 2)], &[M(0, 2), M(2, 1), M(3, 5)]),
    (520_152, &[M(2, 5), M(1, 2)], &[M(4, 5), M(1, 2), M(2, 1)]),
    (520_861, &[M(2, 5), M(0, 2)], &[M(4, 2), M(5, 4), M(1, 4)]),
    (535_563, &[M(2, 4), M(1, 2)], &[M(2, 1), M(2, 1), M(4, 1)]),
    (537_894, &[M(4, 0), M(3, 4)], &[M(0, 4), M(0, 2), M(1, 4)]),
    (539_202, &[M(4, 2), M(3, 4)], &[M(5, 3), M(0, 4), W(1)]),
    (541_184, &[M(1, 5), M(0, 1)], &[M(3, 1), M(3, 5), M(1, 0)]),
    (543_930, &[M(1, 5), M(0, 2)], &[M(3, 2), M(5, 1), M(3, 2)]),
    (544_678, &[M(1, 3), M(0, 2)], &[M(5, 0), M(5, 1), M(1, 0)]),
    (554_880, &[M(1, 4), M(0, 1)], &[M(2, 5), M(1, 5), M(1, 0)]),
    (560_508, &[M(4, 0), M(3, 4)], &[M(1, 2), M(4, 3), M(1, 2)]),
    (560_694, &[M(2, 4), M(1, 2)], &[M(3, 0), M(5, 4), M(2, 1)]),
    (562_066, &[M(2, 4), M(1, 2)], &[M(5, 2), M(1, 5), M(3, 2)]),
    (563_425, &[M(4, 2), M(3, 4)], &[M(2, 4), M(0, 5), M(0, 2)]),
    (564_478, &[M(1, 4), M(0, 2)], &[M(0, 2), M(5, 1), M(3, 5)]),
    (564_717, &[M(2, 5), M(1, 2)], &[M(5, 4), M(3, 0), M(3, 2)]),
    (566_894, &[M(4, 0), M(3, 4)], &[M(0, 4), M(3, 1), W(1)]),
    (574_500, &[M(1, 4), M(0, 1)], &[M(5, 0), M(4, 1), M(2, 4)]),
    (575_003, &[M(4, 2), M(3, 4)], &[W(5), M(0, 2), M(4, 3)]),
    (576_001, &[M(4, 0), M(3, 4)], &[M(0, 4), W(3), M(2, 0)]),
    (580_126, &[M(1, 4), M(0, 2)], &[M(4, 1), M(3, 0), M(3, 1)]),
    (580_186, &[M(4, 2), M(3, 4)], &[M(2, 4), M(5, 4), W(5)]),
    (595_780, &[M(1, 4), M(0, 2)], &[M(5, 2), M(1, 2), M(3, 2)]),
    (597_068, &[M(1, 4), M(0, 2)], &[M(2, 1), M(5, 1), M(1, 0)]),
    (597_097, &[M(1, 4), M(0, 1)], &[M(3, 2), M(5, 0), M(5, 3)]),
    (598_773, &[M(4, 5), M(3, 4)], &[M(5, 1), M(4, 3), W(5)]),
    (600_586, &[M(2, 4), M(1, 2)], &[M(5, 1), M(2, 1), M(3, 4)]),
    (602_954, &[M(2, 4), M(1, 2)], &[M(2, 1), M(4, 1), M(5, 0)]),
    (603_621, &[M(1, 5), M(0, 1)], &[W(2), M(5, 0), M(5, 2)]),
    (604_451, &[M(4, 2), M(3, 4)], &[M(1, 4), M(0, 4), M(5, 1)]),
    (606_777, &[M(1, 3), M(0, 2)], &[M(0, 1), M(3, 4), M(3, 1)]),
    (608_376, &[M(1, 4), M(0, 2)], &[W(1), M(5, 0), M(4, 1)]),
    (609_329, &[M(4, 1), M(3, 4)], &[M(0, 1), M(1, 4), M(2, 1)]),
    (615_055, &[M(1, 4), M(0, 2)], &[M(5, 2), M(3, 5), M(5, 4)]),
    (615_786, &[M(1, 3), M(0, 1)], &[M(1, 0), M(5, 4), M(3, 1)]),
    (616_794, &[M(4, 1), M(3, 4)], &[W(2), M(0, 4), M(3, 1)]),
    (620_832, &[M(4, 0), M(3, 4)], &[M(0, 5), M(5, 4), M(4, 2)]),
    (622_001, &[M(2, 4), M(1, 2)], &[M(2, 1), W(2), M(5, 2)]),
    (626_546, &[M(1, 3), M(0, 2)], &[W(4), M(2, 1), M(1, 0)]),
    (629_845, &[M(4, 5), M(3, 4)], &[M(1, 4), M(1, 2), M(5, 4)]),
    (635_863, &[M(1, 5), M(0, 1)], &[M(3, 2), M(2, 3), M(5, 3)]),
    (636_016, &[M(2, 5), M(1, 2)], &[M(5, 2), M(1, 5)]),
    (636_835, &[M(2, 3), M(1, 2)], &[W(1), M(3, 2), W(1)]),
    (643_436, &[M(1, 3), M(0, 1)], &[W(0), M(1, 0), M(2, 1)]),
    (649_792, &[M(2, 3), M(1, 2)], &[M(0, 3), M(2, 1), M(0, 2)]),
    (651_644, &[M(4, 2), M(3, 4)], &[W(4), M(1, 2), M(4, 3)]),
    (654_889, &[M(4, 0), M(3, 4)], &[M(5, 3), M(5, 1), M(4, 3)]),
    (656_163, &[M(1, 5), M(0, 1)], &[M(5, 1), M(4, 3), M(3, 1)]),
    (657_692, &[M(2, 4), M(1, 2)], &[M(3, 2), M(4, 3), W(5)]),
    (660_143, &[M(4, 0), M(3, 4)], &[M(2, 3), M(5, 1), M(4, 3)]),
    (662_013, &[M(4, 1), M(3, 4)], &[M(4, 3), M(0, 5), M(5, 2)]),
    (666_609, &[M(2, 4), M(0, 2)], &[W(5), M(2, 1), W(3)]),
    (666_819, &[M(1, 3), M(0, 2)], &[M(1, 0), M(4, 0), M(5, 3)]),
    (671_188, &[M(1, 5), M(0, 1)], &[M(3, 2), M(5, 1), M(0, 4)]),
    (671_250, &[M(4, 2), M(3, 4)], &[W(0), M(5, 4), M(1, 5)]),
    (671_697, &[M(1, 5), M(0, 2)], &[M(1, 0), M(3, 2), M(5, 0)]),
    (674_831, &[M(1, 4), M(0, 1)], &[W(3), M(1, 0), M(3, 0)]),
    (675_194, &[M(1, 5), M(0, 1)], &[W(3), M(5, 2), W(0)]),
    (675_448, &[M(1, 5), M(0, 1)], &[M(3, 1), M(2, 0), M(5, 1)]),
    (679_982, &[M(4, 1), M(3, 4)], &[M(3, 4), W(0), M(4, 3)]),
    (681_590, &[M(4, 1), M(3, 4)], &[W(3), M(4, 3), M(0, 5)]),
    (682_169, &[M(4, 0), M(3, 4)], &[M(2, 0), M(2, 4), M(0, 4)]),
    (682_196, &[M(4, 0), M(3, 4)], &[M(1, 2), M(5, 0), M(0, 4)]),
    (689_937, &[M(4, 1), M(3, 4)], &[M(5, 0), W(0), M(4, 3)]),
    (691_794, &[M(1, 4), M(0, 1)], &[M(3, 1), M(4, 3), M(5, 1)]),
    (691_939, &[M(2, 5), M(0, 2)], &[W(2), M(2, 1), W(3)]),
    (692_825, &[M(2, 0), M(1, 2)], &[M(5, 3), M(2, 1), M(4, 2)]),
    (695_911, &[M(1, 5), M(0, 1)], &[M(5, 2), M(5, 1), M(2, 1)]),
    (705_501, &[M(4, 2), M(3, 4)], &[M(1, 4), M(2, 1), W(3)]),
    (707_359, &[M(4, 2), M(3, 4)], &[M(5, 4), M(2, 3), M(2, 4)]),
    (708_648, &[M(4, 2), M(3, 4)], &[W(5), M(0, 4), M(5, 1)]),
    (709_756, &[M(2, 4), M(1, 2)], &[M(5, 3), M(5, 3), M(4, 2)]),
    (717_689, &[M(2, 3), M(1, 2)], &[M(4, 5), M(0, 2), M(2, 1)]),
    (719_909, &[M(1, 4), M(0, 2)], &[M(3, 0), M(4, 1), M(0, 2)]),
    (722_005, &[M(2, 4), M(1, 2)], &[M(2, 1), M(5, 4), M(4, 0)]),
    (723_378, &[M(1, 5), M(0, 1)], &[M(3, 5), M(0, 1), M(5, 2)]),
    (723_417, &[M(1, 4), M(0, 1)], &[M(3, 1), M(2, 3), M(0, 3)]),
    (731_372, &[M(1, 3), M(0, 1)], &[M(2, 0), M(5, 3), M(1, 0)]),
    (734_190, &[M(1, 5), M(0, 1)], &[M(5, 1), M(4, 1), M(4, 0)]),
    (735_250, &[M(1, 4), M(0, 2)], &[M(3, 2), M(1, 4), M(5, 1)]),
    (737_623, &[M(2, 5), M(1, 2)], &[M(2, 1), M(0, 2), M(4, 2)]),
    (741_375, &[M(2, 4), M(0, 2)], &[M(2, 1), M(4, 0), M(3, 0)]),
    (742_354, &[M(1, 3), M(0, 1)], &[M(5, 1), M(1, 0), M(4, 2)]),
    (746_305, &[M(2, 4), M(0, 2)], &[M(0, 2), M(2, 1), M(3, 2)]),
    (752_417, &[M(2, 5), M(0, 2)], &[W(2), M(1, 0), M(5, 2)]),
    (753_361, &[M(2, 0), M(1, 2)], &[M(2, 1), M(3, 4), W(4)]),
    (754_708, &[M(1, 4), M(0, 2)], &[M(4, 1), M(5, 4), M(5, 3)]),
    (759_286, &[M(2, 3), M(0, 2)], &[M(2, 1), M(5, 0)]),
    (762_299, &[M(2, 3), M(1, 2)], &[M(1, 2), M(0, 4), M(2, 1)]),
    (763_810, &[M(4, 1), M(3, 4)], &[M(5, 4), M(2, 0), M(1, 5)]),
    (768_296, &[M(1, 4), M(0, 1)], &[M(4, 5), M(4, 1), W(0)]),
    (769_298, &[M(2, 3), M(1, 2)], &[M(3, 0), M(2, 1), W(2)]),
    (773_063, &[M(4, 5), M(3, 4)], &[W(5), M(0, 5), M(4, 3)]),
    (773_366, &[M(1, 5), M(0, 2)], &[W(5), M(4, 1), M(5, 2)]),
    (775_863, &[M(4, 0), M(3, 4)], &[M(0, 4), M(4, 2), M(1, 2)]),
    (776_250, &[M(2, 3), M(0, 2)], &[M(5, 2), M(4, 0), M(3, 5)]),
    (776_980, &[M(4, 0), M(3, 4)], &[M(5, 1), M(3, 4), M(0, 4)]),
    (783_265, &[M(4, 2), M(3, 4)], &[M(4, 3), W(1), M(5, 3)]),
    (783_325, &[M(1, 4), M(0, 2)], &[M(1, 0), M(5, 0), W(3)]),
    (784_983, &[M(2, 0), M(1, 2)], &[M(2, 1), W(0), M(4, 5)]),
    (786_559, &[M(1, 5), M(0, 1)], &[M(1, 0), M(1, 0)]),
    (786_928, &[M(4, 1), M(3, 4)], &[M(4, 3), M(2, 4), M(0, 4)]),
    (794_862, &[M(1, 4), M(0, 2)], &[M(1, 0), M(4, 3), M(4, 2)]),
    (794_941, &[M(2, 0), M(1, 2)], &[M(2, 1), M(0, 4), M(4, 1)]),
    (796_066, &[M(2, 4), M(0, 2)], &[W(4), M(3, 2), M(5, 1)]),
    (797_477, &[M(2, 5), M(1, 2)], &[M(5, 4), W(5), M(4, 2)]),
    (803_155, &[M(1, 4), M(0, 1)], &[M(2, 0), M(4, 1)]),
    (809_347, &[M(2, 5), M(1, 2)], &[M(5, 4), M(5, 4), M(3, 2)]),
    (810_957, &[M(4, 0), M(3, 4)], &[M(2, 4), M(0, 4), M(5, 3)]),
    (811_009, &[M(1, 4), M(0, 1)], &[M(3, 1), M(0, 2), W(5)]),
    (812_053, &[M(2, 4), M(1, 2)], &[M(5, 3), M(5, 4), M(2, 1)]),
    (812_733, &[M(4, 0), M(3, 4)], &[M(0, 4), M(0, 2), M(5, 2)]),
    (814_364, &[M(2, 4), M(1, 2)], &[M(5, 2), M(4, 2), M(2, 5)]),
    (820_625, &[M(1, 4), M(0, 2)], &[M(1, 4), M(2, 1), M(1, 0)]),
    (822_560, &[M(2, 5), M(1, 2)], &[M(5, 2), W(0), W(0)]),
    (823_611, &[M(1, 5), M(0, 2)], &[M(5, 2), M(3, 1), M(1, 5)]),
    (824_112, &[M(1, 4), M(0, 2)], &[M(4, 2), M(3, 4), M(3, 1)]),
    (842_366, &[M(1, 3), M(0, 1)], &[M(1, 0), M(2, 1), M(3, 5)]),
    (845_215, &[M(2, 5), M(0, 2)], &[M(4, 3), M(4, 0), M(5, 2)]),
    (848_134, &[M(1, 5), M(0, 1)], &[M(5, 2), W(0), W(0)]),
    (850_445, &[M(1, 5), M(0, 2)], &[M(1, 0), M(4, 5), M(3, 0)]),
    (852_334, &[M(4, 2), M(3, 4)], &[M(5, 4), M(0, 5), M(1, 5)]),
    (852_411, &[M(1, 4), M(0, 2)], &[M(5, 2), M(4, 2), M(3, 2)]),
    (855_112, &[M(4, 2), M(3, 4)], &[M(5, 1), M(5, 1), M(1, 4)]),
    (857_315, &[M(1, 5), M(0, 2)], &[M(3, 2), M(2, 4), M(5, 1)]),
    (861_305, &[M(1, 3), M(0, 1)], &[M(5, 2), M(2, 5), M(3, 2)]),
    (862_454, &[M(2, 4), M(0, 2)], &[M(1, 0), W(4), M(3, 2)]),
    (872_462, &[M(4, 0), M(3, 4)], &[M(2, 5), M(0, 4), M(2, 0)]),
    (875_720, &[M(1, 4), M(0, 1)], &[M(3, 1), M(3, 1), M(0, 4)]),
    (877_030, &[M(4, 2), M(3, 4)], &[M(2, 0), M(4, 3), M(0, 5)]),
    (880_546, &[M(2, 4), M(1, 2)], &[M(5, 2), M(3, 2), M(0, 3)]),
    (881_074, &[M(1, 5), M(0, 1)], &[W(0), M(1, 0), W(5)]),
    (882_500, &[M(1, 3), M(0, 1)], &[W(5), M(3, 1), M(2, 0)]),
    (885_529, &[M(2, 5), M(0, 2)], &[W(0), M(3, 2), M(2, 1)]),
    (886_369, &[M(2, 4), M(0, 2)], &[M(2, 1), M(5, 4), W(1)]),
    (892_148, &[M(1, 3), M(0, 1)], &[M(2, 1), M(3, 1), M(2, 0)]),
    (899_786, &[M(1, 3), M(0, 1)], &[W(1), M(4, 2), M(3, 2)]),
    (901_568, &[M(1, 4), M(0, 1)], &[M(5, 2), W(5), M(3, 5)]),
    (904_978, &[M(4, 2), M(3, 4)], &[M(1, 0), M(1, 3), M(4, 3)]),
    (907_741, &[M(4, 5), M(3, 4)], &[M(4, 3), M(2, 0), W(5)]),
    (909_928, &[M(2, 0), M(1, 2)], &[W(1), M(2, 1), M(2, 1)]),
    (912_761, &[M(4, 1), M(3, 4)], &[M(1, 5), M(0, 3), M(1, 4)]),
    (913_406, &[M(1, 4), M(0, 2)], &[M(3, 1), W(1), M(0, 4)]),
    (913_816, &[M(1, 3), M(0, 1)], &[M(4, 3), M(3, 0), M(3, 1)]),
    (917_561, &[M(2, 4), M(1, 2)], &[M(3, 4), M(2, 1), M(3, 4)]),
    (918_094, &[M(4, 2), M(3, 4)], &[W(2), M(4, 3), W(3)]),
    (921_795, &[M(4, 5), M(3, 4)], &[M(2, 1), M(4, 1), M(4, 3)]),
    (923_085, &[M(1, 4), M(0, 2)], &[M(3, 2), M(0, 1), M(3, 4)]),
    (925_052, &[M(2, 5), M(1, 2)], &[M(0, 5), W(5), M(2, 1)]),
    (927_936, &[M(4, 5), M(3, 4)], &[M(0, 5), M(5, 4), M(0, 1)]),
    (932_764, &[M(1, 5), M(0, 2)], &[M(5, 4), M(3, 2), M(1, 2)]),
    (934_386, &[M(2, 3), M(1, 2)], &[M(4, 3), M(5, 1), M(2, 1)]),
    (937_027, &[M(4, 0), M(3, 4)], &[M(5, 4), M(2, 3), M(0, 4)]),
    (941_210, &[M(1, 4), M(0, 1)], &[M(3, 2), M(5, 3), M(5, 2)]),
    (942_265, &[M(2, 3), M(1, 2)], &[M(5, 1), M(3, 2), M(5, 1)]),
    (942_291, &[M(1, 4), M(0, 1)], &[M(3, 2), M(3, 1), M(1, 3)]),
    (946_426, &[M(2, 3), M(1, 2)], &[M(3, 2), M(4, 0), M(4, 0)]),
    (950_957, &[M(1, 5), M(0, 1)], &[M(5, 4), M(1, 0), M(5, 1)]),
    (961_541, &[M(4, 2), M(3, 4)], &[M(1, 4), M(1, 2), M(3, 4)]),
    (964_369, &[M(2, 3), M(1, 2)], &[M(4, 3), M(3, 2), M(2, 4)]),
    (964_673, &[M(2, 5), M(0, 2)], &[M(5, 0), M(5, 4), M(2, 1)]),
    (967_747, &[M(1, 4), M(0, 2)], &[M(5, 2), M(0, 5), M(1, 0)]),
    (969_977, &[M(2, 5), M(1, 2)], &[M(2, 1), M(5, 4)]),
    (970_287, &[M(4, 5), M(3, 4)], &[M(2, 1), M(5, 2), M(1, 4)]),
    (974_402, &[M(4, 5), M(3, 4)], &[M(1, 3), M(4, 3), M(1, 5)]),
    (976_623, &[M(2, 5), M(1, 2)], &[M(4, 3), M(2, 1), M(5, 1)]),
    (983_846, &[M(1, 3), M(0, 1)], &[W(0), M(3, 1), M(0, 3)]),
    (992_884, &[M(4, 1), M(3, 4)], &[W(0), M(4, 3), M(2, 1)]),
    (995_407, &[M(4, 1), M(3, 4)], &[M(1, 4)]),
    (995_448, &[M(2, 4), M(0, 2)], &[M(1, 2), M(3, 0), M(3, 2)]),
    (1_002_565, &[M(4, 5), M(3, 4)], &[M(2, 0), M(0, 3), M(4, 3)]),
    (1_003_873, &[M(1, 5), M(0, 1)], &[M(5, 2), W(0)]),
    (1_007_109, &[M(2, 3), M(0, 2)], &[M(4, 3), M(2, 1), W(2)]),
    (1_011_060, &[M(1, 4), M(0, 1)], &[M(4, 0), M(0, 2), M(4, 1)]),
    (1_011_732, &[M(4, 1), M(3, 4)], &[W(5), M(1, 4), M(5, 0)]),
    (1_012_130, &[M(2, 0), M(1, 2)], &[M(4, 5), M(4, 1), M(2, 1)]),
    (1_016_508, &[M(1, 4), M(0, 1)], &[M(4, 1), M(5, 2), M(2, 0)]),
    (1_017_661, &[M(1, 3), M(0, 1)], &[M(1, 0), M(4, 1), M(3, 5)]),
    (1_020_981, &[M(1, 4), M(0, 2)], &[M(4, 0), M(2, 1), M(4, 1)]),
    (1_029_978, &[M(1, 3), M(0, 1)], &[M(5, 1), M(3, 5), M(1, 3)]),
    (1_032_872, &[M(2, 5), M(1, 2)], &[M(4, 2), M(4, 5), M(5, 2)]),
    (1_033_334, &[M(1, 3), M(0, 1)], &[M(5, 2), M(4, 1), M(3, 4)]),
    (1_033_498, &[M(1, 3), M(0, 2)], &[W(4), M(3, 4), M(1, 0)]),
    (1_033_699, &[M(2, 3), M(1, 2)], &[M(2, 1), M(5, 4), M(3, 0)]),
    (1_037_740, &[M(2, 3), M(1, 2)], &[M(4, 0), M(3, 2), M(5, 0)]),
    (1_042_360, &[M(4, 1), M(3, 4)], &[M(5, 4), M(4, 3), W(2)]),
    (1_042_931, &[M(4, 2), M(3, 4)], &[M(5, 0), M(5, 3), M(1, 4)]),
    (1_044_584, &[M(1, 3), M(0, 1)], &[M(4, 2), M(3, 1), M(5, 1)]),
    (1_045_587, &[M(1, 4), M(0, 1)], &[W(4), M(3, 2), W(3)]),
];

/// The cases of `KNOWN_FAILING`, each run as the search runs it.
#[test]
fn known_failing_cases() {
    let cases: Vec<Case> = KNOWN_FAILING
        .iter()
        .map(|(s, l, r)| (*s, l.to_vec(), r.to_vec()))
        .collect();
    assert_deep_cases("known", &cases);
}

/// The review's `Stuck` scene (seed 126285): the device moves `b/r` into
/// `a/p` (as `a/p/m4`) and then `b` into it (`a/p/m4/m3`); Hearth moves
/// `a` into `b/r` (`b/r/m0`) and `a/p/q` into `b/r` (`b/r/m2`). On the
/// device `a` holds `p`, which holds `r`, which holds `b`; on Hearth `b`
/// holds `r`, which holds `a`. Three folders were listed `Stuck`.
#[test]
fn three_deep_circle_listed_stuck() {
    let r = deep_case(126_285, &[M(4, 1), M(3, 4)], &[M(0, 4), M(2, 4)]);
    assert!(r.is_ok(), "{r:?}");
}

/// The review's loop (seed 220606): the device moves `b/r` into `a/p/q`
/// and `b` into it; Hearth moves `c` into `b`, `a` into the moved `c`, and
/// `b/r` into `b`. A move on the disk was retried every four minutes for
/// ever, listed nowhere (I7, I10).
#[test]
fn three_deep_circle_retried_for_ever() {
    let r = deep_case(220_606, &[M(4, 2), M(3, 4)], &[M(5, 3), M(0, 5), M(4, 3)]);
    assert!(r.is_ok(), "{r:?}");
}

/// From the wider search (three moves on the device, seed 915400): the
/// person moves `a/p/q` into `b` (`b/m2`), `a/p` into it (`b/m2/m1`) and
/// `a` into that (`b/m2/m1/m0`); Hearth moves `c` into `b` and `b` into
/// `a/p` (`a/p/m3`). `a`'s move waits on Hearth for `p`'s, which is sent
/// until `q`'s move, carried out, puts `b` (moved on Hearth) on its way;
/// from then on `p` goes back into `a` on the device, and `a`, woken only
/// by `p`'s own changes, waited for it for good: two folders listed
/// `Stuck`.
#[test]
fn a_wait_on_hearth_for_a_move_that_turns_into_an_undo() {
    let r = deep_case(
        915_400,
        &[M(2, 3), M(1, 2), M(0, 1)],
        &[M(3, 4), M(5, 3), M(3, 1)],
    );
    assert!(r.is_ok(), "{r:?}");
}

/// A move on the disk planned in the same pass as another that, carried
/// out first, puts its target folder inside it. The person moves `b`
/// into `a`; Hearth moves `c` into `b` and `a` into the moved `c`. In one
/// pass `b` is planned back to the top (its move would put it inside
/// itself on Hearth, where Hearth moved `a`), `a` into `c` and `c` into
/// `b`. `b` is held open by another program for good, at its place before
/// and after `a`'s move, so it stays where it is, listed `in_use`. `c`'s
/// move, carried out after `a`'s, goes into a folder now inside `c`: the
/// disk refuses it as a move into itself. Taken for a passing failure of
/// the disk, it was tried again every few minutes for ever, listed
/// nowhere (I7, I10; the shape of the eleventh review's loop, seed
/// 220606). It is a plan made stale by the move before it: it leaves the
/// journal and is planned again, from the disk as it is.
#[test]
fn a_move_whose_target_another_move_put_inside_it_is_planned_again() {
    let rules = VolumeRules::LINUX;
    let mut w = World::new(5, rules);
    for (i, p) in DEEP.iter().enumerate() {
        let mut f: Vec<&str> = p.to_vec();
        f.push("f.txt");
        w.remote.client_write(&f, format!("initial {i}").as_bytes());
    }
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("ok");
    let mut e = run_checked(&mut w, e, None, rules).expect("the first sync");
    w.fs.rename(&["b"], &["a", "m3"]);
    w.remote.client_move(&["c"], &["b", "m5"]);
    w.remote.client_move(&["a"], &["b", "m5", "m0"]);
    // `b` (`a/m3` now, `c/m0/m3` once `a` is in `c`) is held open.
    w.fs.in_use.push(LocalPath::from_strs(&["a", "m3"]));
    w.fs.in_use.push(LocalPath::from_strs(&["c", "m0", "m3"]));
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let c = e
        .observe()
        .expect("ok")
        .nodes
        .iter()
        .find(|n| n.local_path == Some(LocalPath::from_strs(&["c"])))
        .map(|n| n.node)
        .expect("c has a node");
    // Two days of the engine's own timers.
    let until = w.clock.now_ns() + 2 * 86_400 * 1_000_000_000;
    let mut tries = 0;
    for _ in 0..BOUND {
        if w.clock.now_ns() > until {
            break;
        }
        step_or_wake(&mut w, &mut e);
        e.wait_remote(&mut w.env(), 0).expect("ok");
        let obs = e.observe().expect("ok");
        tries = tries.max(
            obs.ops
                .iter()
                .filter(|o| o.node == c && o.kind == OpKind::MoveLocal)
                .map(|o| o.attempt)
                .max()
                .unwrap_or(0),
        );
    }
    assert!(
        tries < 2,
        "`c`'s move into a folder inside it was tried {tries} times"
    );
}

/// From the circle family on a Windows volume (seed 46913): the person
/// moves `b` into `a/p` and `c` into `a/p/q`; Hearth renames `a/p` to
/// `n1:` (a name Windows cannot hold: `p` keeps its name here, listed,
/// and syncs on), moves `b` into `c` and `a` into `b/r`. `a`, waiting
/// for the folders inside it to move out, met `p`'s listing on the way
/// and waited for `p` alone; `b` and `c` moved, `p` never changed, and
/// `a` stayed where it was, listed nowhere (I10).
#[test]
fn a_wait_past_a_folder_listed_for_its_name_alone() {
    let r = deep_case_on(
        VolumeRules::WINDOWS,
        46_913,
        &[M(3, 1), M(5, 2)],
        &[Deep::Rename(1), M(3, 5), M(0, 4)],
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Exhaustive: one move on the device, two changes on Hearth (moves or a
/// write at a folder's first path), at least one a move; two seeds.
#[test]
#[ignore = "the one-by-two search (79,200 cases): run by name"]
fn one_by_two_exhaustive() {
    let ropts = remote_options();
    let mut cases = Vec::new();
    for seed in [0u64, 17] {
        for l in moves() {
            for r1 in &ropts {
                for r2 in &ropts {
                    let remotes: Vec<Deep> = [r1, r2].iter().filter_map(|c| **c).collect();
                    if remotes.iter().any(|c| matches!(c, Deep::Move(..))) {
                        cases.push((seed, vec![l], remotes));
                    }
                }
            }
        }
    }
    assert_deep_cases("one_by_two", &cases);
}

/// The tenth review's search (its F4) over the property's three folders:
/// up to two folder moves on the device and three changes on Hearth
/// (folder moves or a write that makes a folder again), two seeds.
#[test]
#[ignore = "the three-folder search (97,872 cases): run by name"]
fn three_folders_two_by_three() {
    let mut opts = vec![None];
    for a in 0..3 {
        for b in 0..3 {
            if a != b {
                opts.push(Some(Change::MoveFolder(a, b)));
            }
        }
    }
    let mut ropts = opts.clone();
    for d in 0..3 {
        ropts.push(Some(Change::Write(d, 0, 0)));
    }
    let mut cases = Vec::new();
    for seed in [0u64, 1] {
        for l1 in &opts {
            for l2 in &opts {
                for r1 in &ropts {
                    for r2 in &ropts {
                        for r3 in &ropts {
                            let locals: Vec<Change> =
                                [l1, l2].iter().filter_map(|c| (*c).clone()).collect();
                            let remotes: Vec<Change> =
                                [r1, r2, r3].iter().filter_map(|c| (*c).clone()).collect();
                            if locals
                                .iter()
                                .chain(remotes.iter())
                                .any(|c| matches!(c, Change::MoveFolder(..)))
                            {
                                cases.push((seed, locals, remotes));
                            }
                        }
                    }
                }
            }
        }
    }
    let failed = run_all(&cases, |(seed, l, r)| {
        random_case(VolumeRules::LINUX, *seed, l, r, None)
    });
    for (i, msg) in &failed {
        let (seed, l, r) = &cases[*i];
        println!("CIRCLE FAIL three_folders seed {seed} locals {l:?} remotes {r:?}: {msg}");
    }
    println!(
        "CIRCLE three_folders cases {} failures {}",
        cases.len(),
        failed.len()
    );
    assert!(
        failed.is_empty(),
        "{} of {} cases failed",
        failed.len(),
        cases.len()
    );
}
