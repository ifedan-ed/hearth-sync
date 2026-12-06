//! Circles of folder moves with removals, writes and a share (the
//! twelfth review's F4 and its wide search, docs/reviews/
//! 2026-12-05-core-fixes-12.md in the review's branch): the six folders
//! of `circles_deep` and a seventh, `Team/s`, in a share on the same
//! storage, whose root `Team` is a target too. On each side up to three
//! changes, each a folder move (across mounts as well), a folder removed
//! with all in it, or a new file written in a folder where it is now; a
//! move on each side at least. Cases drawn by splitmix64 from a fixed
//! state, the same every run; each runs to rest under the property's own
//! checks (`run_checked`, `check_settled`).
//!
//! The family: `known_failing_cases` (every case of the review's 150,000
//! that ended `Stuck` at 6b0b52f) and `sampled` (`HEARTH_CIRCLE_CASES`,
//! 2,000 in an ordinary run) run every time; the full search is `sampled`
//! with 150,000. Its two cases where the store refused a batch (the
//! review's F3) are scenes of their own (`tests::rc18_store_constraint`)
//! and ordinary cases here.
//!
//! Included as a child of `tests::props` (its runner and checks).

use super::circles_deep::{run_all, sample_size};
use super::*;

/// The folders, by their first path; `Team` (the last) is the share's
/// root: a target only, never moved or removed.
const FOLDERS: [&[&str]; 8] = [
    &["a"],
    &["a", "p"],
    &["a", "p", "q"],
    &["b"],
    &["b", "r"],
    &["c"],
    &["Team", "s"],
    &["Team"],
];

/// How many of `FOLDERS` may be moved, removed or written into.
const MOVABLE: usize = 7;

/// One change of the search.
#[derive(Clone, Copy, Debug)]
enum Wide {
    /// Folder `s` moved into folder `d` as `m<s>`, where each is now.
    Move(usize, usize),
    /// Folder `k` removed with all in it.
    Remove(usize),
    /// A new file written in folder `k` where it is now.
    Write(usize),
    /// Folder `k` renamed where it is now to `n<k>:`, a name a Windows
    /// volume cannot hold (on Hearth only; the thirteenth review's L3
    /// shape).
    Rename(usize),
}

use Wide::{Move as M, Remove as R, Write as W};

/// One case: the seed of its world, the device's changes, Hearth's.
type Case = (u64, Vec<Wide>, Vec<Wide>);

/// The current paths of the folders on one side (`None`: removed).
struct Places(Vec<Option<Vec<String>>>);

impl Places {
    fn new() -> Self {
        Places(
            FOLDERS
                .iter()
                .map(|p| Some(p.iter().map(|s| (*s).to_owned()).collect()))
                .collect(),
        )
    }

    fn at(&self, k: usize) -> Option<&Vec<String>> {
        self.0[k].as_ref()
    }

    /// The new path of `s` moved into `d`, or none when either is gone or
    /// `d` is `s` or below it.
    fn target(&self, s: usize, d: usize) -> Option<Vec<String>> {
        let (sp, dp) = (self.at(s)?, self.at(d)?);
        if s == d || dp.starts_with(sp) {
            return None;
        }
        let mut t = dp.clone();
        t.push(format!("m{s}"));
        Some(t)
    }

    /// Records the move of `s` to `to`: every folder below it follows.
    fn moved(&mut self, s: usize, to: &[String]) {
        let from = self.0[s].clone().expect("a folder moved is there");
        for p in self.0.iter_mut().flatten() {
            if p.starts_with(&from) {
                let rest: Vec<String> = p[from.len()..].to_vec();
                *p = to.iter().cloned().chain(rest).collect();
            }
        }
    }

    /// Records the removal of `k`: every folder below it goes too.
    fn removed(&mut self, k: usize) {
        let from = self.0[k].clone().expect("a folder removed is there");
        for p in &mut self.0 {
            if p.as_ref().is_some_and(|p| p.starts_with(&from)) {
                *p = None;
            }
        }
    }
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// One case: the tree synced (the share mounted at `Team`), the device's
/// changes, Hearth's, then the run and the checks of `random_case`, on a
/// volume of these rules. On one that compares names
/// regardless of case (Windows) what does not converge must be listed,
/// and nothing `Stuck` (`check_settled`, as `random_case`).
fn wide_case_on(
    rules: VolumeRules,
    seed: u64,
    locals: &[Wide],
    remotes: &[Wide],
) -> Result<(), TestCaseError> {
    let mut w = World::new(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    let mut saved = Vec::new();
    for (i, p) in FOLDERS[..MOVABLE].iter().enumerate() {
        let mut f: Vec<&str> = p.to_vec();
        f.push("f.txt");
        let body = format!("initial {i}").into_bytes();
        w.remote.client_write(&f, &body);
        saved.push(body);
    }
    let e = Engine::new(new_store(&mut w), World::config(rules)).expect("valid settings");
    let mut e = run_checked(&mut w, e, None, rules)?;
    prop_assert_eq!(w.fs.user_files(), w.remote.files());
    let mut here = Places::new();
    for (i, c) in locals.iter().enumerate() {
        match *c {
            Wide::Move(s, d) => {
                if let Some(t) = here.target(s, d)
                    && !w.fs.exists(&strs(&t))
                {
                    w.fs.rename(&strs(here.at(s).expect("there")), &strs(&t));
                    here.moved(s, &t);
                }
            }
            Wide::Remove(k) => {
                if let Some(p) = here.at(k).cloned() {
                    w.fs.remove(&strs(&p));
                    here.removed(k);
                }
            }
            // The person cannot give a name the volume refuses.
            Wide::Rename(_) => {}
            Wide::Write(k) => {
                if let Some(mut f) = here.at(k).cloned() {
                    f.push(format!("w{i}.txt"));
                    w.fs.write(&strs(&f), format!("device {i}").as_bytes());
                }
            }
        }
    }
    saved.extend(w.fs.user_files().into_values());
    let mut there = Places::new();
    for (i, c) in remotes.iter().enumerate() {
        match *c {
            Wide::Move(s, d) => {
                if let Some(t) = there.target(s, d)
                    && w.remote.id_at(&strs(&t)).is_none()
                {
                    w.remote
                        .client_move(&strs(there.at(s).expect("there")), &strs(&t));
                    there.moved(s, &t);
                }
            }
            Wide::Remove(k) => {
                if let Some(p) = there.at(k).cloned() {
                    w.remote.client_delete(&strs(&p));
                    there.removed(k);
                }
            }
            Wide::Write(k) => {
                if let Some(mut f) = there.at(k).cloned() {
                    f.push(format!("v{i}.txt"));
                    let body = format!("remote {i}").into_bytes();
                    saved.push(body.clone());
                    w.remote.client_write(&strs(&f), &body);
                }
            }
            Wide::Rename(k) => {
                if let Some(p) = there.at(k).cloned() {
                    let mut t = p.clone();
                    t.pop();
                    t.push(format!("n{k}:"));
                    if w.remote.id_at(&strs(&t)).is_none() {
                        w.remote.client_move(&strs(&p), &strs(&t));
                        there.moved(k, &t);
                    }
                }
            }
        }
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, None, rules)?;
    check_settled(&mut w, e, &saved, !rules.case_insensitive(), seed)
}

/// Each side's choices of one change: none, a move, a removal, a write.
fn options() -> Vec<Option<Wide>> {
    let mut v: Vec<Option<Wide>> = vec![None];
    for s in 0..MOVABLE {
        for d in 0..FOLDERS.len() {
            if s != d {
                v.push(Some(Wide::Move(s, d)));
            }
        }
    }
    for k in 0..MOVABLE {
        v.push(Some(Wide::Remove(k)));
        v.push(Some(Wide::Write(k)));
    }
    v
}

/// The review's generator: the first `n` cases from the fixed state.
fn sampled_cases(n: usize) -> Vec<Case> {
    let opts = options();
    sampled_cases_of(n, 0x1818_1818_1818_1818, &opts, &opts)
}

/// The first `n` cases from `state`, the device's changes drawn from
/// `lopts` and Hearth's from `ropts`.
fn sampled_cases_of(
    n: usize,
    mut state: u64,
    lopts: &[Option<Wide>],
    ropts: &[Option<Wide>],
) -> Vec<Case> {
    let mut next = move |m: usize| -> usize {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        usize::try_from(z % (m as u64)).expect("below m, which is a usize")
    };
    let moves = |c: &Wide| matches!(c, Wide::Move(..));
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let l: Vec<Wide> = (0..3).filter_map(|_| lopts[next(lopts.len())]).collect();
        let r: Vec<Wide> = (0..3).filter_map(|_| ropts[next(ropts.len())]).collect();
        if !l.iter().any(moves) || !r.iter().any(moves) {
            continue;
        }
        let seed = next(1 << 20) as u64;
        out.push((seed, l, r));
    }
    out
}

/// Runs the cases, prints each failure and the count, and fails when any
/// case failed.
fn assert_wide_cases(name: &str, cases: &[Case]) {
    assert_wide_cases_on(VolumeRules::LINUX, name, cases);
}

/// `assert_wide_cases` on a volume of these rules.
fn assert_wide_cases_on(rules: VolumeRules, name: &str, cases: &[Case]) {
    let failed = run_all(cases, |(seed, l, r)| wide_case_on(rules, *seed, l, r));
    for (i, msg) in &failed {
        let (seed, l, r) = &cases[*i];
        println!("WIDE FAIL {name} #{i} seed {seed} locals {l:?} remotes {r:?}: {msg}");
    }
    println!(
        "WIDE {name} cases {} failures {}",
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

/// The review's search, sampled (`sample_size`; 150,000 is the full
/// search), on a Linux volume and on a Windows one.
#[test]
fn sampled() {
    let cases = sampled_cases(sample_size());
    assert_wide_cases("sampled", &cases);
    assert_wide_cases_on(VolumeRules::WINDOWS, "sampled_windows", &cases);
}

/// The thirteenth review's dimension: Hearth may also rename a folder to
/// a name Windows cannot hold; on a Linux volume and on a Windows one,
/// from another fixed state (`sample_size` cases on each).
#[test]
fn with_renames_sampled() {
    let lopts = options();
    let mut ropts = options();
    ropts.extend((0..MOVABLE).map(|k| Some(Wide::Rename(k))));
    let cases = sampled_cases_of(sample_size(), 0x4444_1818_4444_1818, &lopts, &ropts);
    assert_wide_cases_on(VolumeRules::LINUX, "renames_linux", &cases);
    assert_wide_cases_on(VolumeRules::WINDOWS, "renames_windows", &cases);
}

/// Every case of the review's 150,000 that ended with folders listed
/// `Stuck` at 6b0b52f (71; each with a folder removed on the device, 22
/// listing the share's `Team/s`): its seed, the device's changes,
/// Hearth's.
const KNOWN_FAILING: &[(u64, &[Wide], &[Wide])] = &[
    (
        315_354,
        &[M(2, 0), M(2, 4), R(1)],
        &[M(4, 2), M(0, 7), M(0, 5)],
    ),
    (
        1_010_341,
        &[M(4, 0), W(4), R(3)],
        &[M(0, 4), M(6, 4), M(0, 1)],
    ),
    (
        571_777,
        &[M(1, 6), R(0), M(5, 4)],
        &[M(4, 2), M(6, 1), M(1, 2)],
    ),
    (
        330_163,
        &[M(2, 5), M(0, 6), R(0)],
        &[M(6, 7), M(5, 2), R(6)],
    ),
    (
        1_025_636,
        &[M(2, 5), M(6, 3), R(1)],
        &[M(1, 7), M(0, 6), M(5, 2)],
    ),
    (929_486, &[W(3), M(1, 6), R(0)], &[M(4, 1), M(6, 2), W(3)]),
    (514_374, &[M(4, 0), R(3), M(0, 5)], &[M(0, 4), R(6)]),
    (
        967_939,
        &[M(3, 4), M(2, 5), R(0)],
        &[W(2), M(5, 6), M(5, 2)],
    ),
    (
        354_986,
        &[M(4, 6), R(3), M(5, 7)],
        &[M(6, 4), M(3, 6), M(0, 4)],
    ),
    (
        946_703,
        &[W(5), M(1, 6), R(0)],
        &[M(3, 1), M(6, 1), M(4, 3)],
    ),
    (102_408, &[W(5), M(4, 2), R(3)], &[W(5), M(2, 4), M(5, 7)]),
    (
        137_108,
        &[M(4, 6), M(3, 6), R(3)],
        &[M(6, 4), M(2, 5), M(3, 7)],
    ),
    (
        846_625,
        &[M(5, 6), M(4, 2), R(3)],
        &[M(0, 5), M(2, 7), M(2, 4)],
    ),
    (
        645_449,
        &[M(4, 2), M(1, 4), R(3)],
        &[M(6, 0), M(2, 6), M(2, 4)],
    ),
    (
        50_710,
        &[M(2, 3), R(1), M(0, 1)],
        &[M(1, 6), M(3, 2), M(1, 6)],
    ),
    (
        901_391,
        &[M(3, 4), M(4, 0), R(3)],
        &[M(0, 4), M(5, 7), M(3, 5)],
    ),
    (
        319_234,
        &[M(2, 6), R(0), M(0, 4)],
        &[M(6, 5), M(6, 2), M(5, 4)],
    ),
    (
        820_267,
        &[M(6, 2), M(1, 3), R(0)],
        &[M(3, 2), M(6, 5), W(5)],
    ),
    (
        305_918,
        &[M(4, 1), M(2, 6), R(3)],
        &[M(5, 1), M(6, 4), M(1, 6)],
    ),
    (
        754_622,
        &[M(4, 0), R(3), M(0, 4)],
        &[M(6, 7), M(0, 4), M(0, 4)],
    ),
    (477_275, &[M(4, 2), R(3), W(2)], &[R(6), M(3, 7), M(2, 4)]),
    (
        616_032,
        &[M(1, 6), M(4, 6), R(3)],
        &[M(6, 4), M(2, 6), M(3, 6)],
    ),
    (
        677_440,
        &[M(0, 2), M(4, 2), R(3)],
        &[M(2, 4), M(3, 6), W(2)],
    ),
    (
        505_815,
        &[M(1, 5), R(0), M(4, 1)],
        &[M(5, 1), M(4, 2), M(2, 3)],
    ),
    (
        974_225,
        &[M(1, 4), R(0), M(4, 0)],
        &[R(6), M(0, 3), M(4, 1)],
    ),
    (
        542_112,
        &[M(1, 6), R(0), M(3, 2)],
        &[M(6, 0), M(6, 1), M(5, 6)],
    ),
    (
        668_450,
        &[M(4, 1), M(2, 5), R(0)],
        &[M(6, 4), M(5, 2), M(0, 1)],
    ),
    (
        989_296,
        &[M(2, 4), R(1), M(4, 1)],
        &[M(1, 7), M(4, 2), M(1, 5)],
    ),
    (
        1_033_606,
        &[M(1, 4), M(4, 7), R(0)],
        &[M(4, 2), M(6, 5), M(4, 1)],
    ),
    (
        738_245,
        &[M(4, 6), R(3), M(1, 4)],
        &[M(5, 0), M(0, 2), M(6, 1)],
    ),
    (336_460, &[W(5), M(1, 6), R(0)], &[M(6, 1), M(2, 7), W(3)]),
    (
        687_764,
        &[M(1, 6), R(0), R(3)],
        &[M(6, 1), M(3, 0), M(2, 5)],
    ),
    (
        933_951,
        &[M(4, 6), M(1, 3), R(0)],
        &[M(5, 1), M(3, 5), M(3, 1)],
    ),
    (
        100_302,
        &[M(4, 2), R(3), M(5, 2)],
        &[M(6, 5), M(6, 0), M(2, 4)],
    ),
    (
        711_381,
        &[M(4, 6), M(1, 7), R(3)],
        &[M(6, 4), M(1, 4), M(3, 2)],
    ),
    (
        159_609,
        &[M(0, 2), M(2, 5), R(1)],
        &[M(4, 3), M(5, 2), M(3, 2)],
    ),
    (
        515_061,
        &[M(2, 6), M(3, 1), R(0)],
        &[M(3, 2), M(6, 3), M(1, 6)],
    ),
    (
        594_605,
        &[M(2, 5), M(5, 2), R(0)],
        &[W(2), M(5, 2), M(3, 6)],
    ),
    (
        833_733,
        &[M(3, 1), M(4, 6), R(3)],
        &[M(6, 2), W(0), M(0, 4)],
    ),
    (
        855_832,
        &[M(5, 4), M(4, 2), R(3)],
        &[M(0, 4), W(1), M(1, 5)],
    ),
    (
        890_726,
        &[M(1, 6), R(0), M(1, 5)],
        &[M(5, 7), M(5, 0), M(5, 2)],
    ),
    (
        995_405,
        &[M(2, 4), R(1), M(3, 1)],
        &[M(1, 2), R(4), M(3, 2)],
    ),
    (692_270, &[R(5), M(2, 6), R(1)], &[M(4, 5), W(0), M(6, 2)]),
    (
        404_456,
        &[M(1, 5), M(1, 6), R(0)],
        &[M(6, 2), M(1, 2), W(4)],
    ),
    (
        575_754,
        &[M(1, 5), R(0), M(5, 2)],
        &[M(3, 2), M(3, 5), M(5, 1)],
    ),
    (
        916_872,
        &[M(1, 4), M(3, 6), R(0)],
        &[M(3, 6), M(2, 3), M(3, 1)],
    ),
    (
        638_782,
        &[M(1, 6), R(0), M(0, 5)],
        &[M(3, 1), M(6, 3), M(2, 5)],
    ),
    (
        339_816,
        &[M(2, 0), R(1), M(2, 3)],
        &[M(3, 5), M(5, 2), M(1, 4)],
    ),
    (
        8_012,
        &[M(4, 6), M(1, 4), R(3)],
        &[M(6, 5), M(5, 0), M(0, 4)],
    ),
    (
        583_979,
        &[M(4, 2), M(2, 3), R(0)],
        &[W(6), M(3, 2), M(0, 5)],
    ),
    (
        527_273,
        &[M(1, 4), M(2, 1), R(0)],
        &[M(2, 6), M(3, 2), M(4, 1)],
    ),
    (
        491_754,
        &[M(4, 1), R(3), M(1, 7)],
        &[M(1, 0), M(0, 4), M(3, 1)],
    ),
    (899_715, &[M(2, 3), R(1), W(5)], &[M(5, 4), R(6), M(3, 2)]),
    (
        468_374,
        &[M(2, 3), R(1), M(2, 5)],
        &[M(1, 3), W(4), M(5, 2)],
    ),
    (
        527_897,
        &[M(2, 4), R(0), R(5)],
        &[M(4, 6), M(0, 7), M(6, 2)],
    ),
    (853_100, &[M(2, 5), M(2, 4), R(1)], &[M(3, 2), W(2), W(0)]),
    (
        112_118,
        &[M(2, 4), R(1), M(5, 2)],
        &[M(3, 7), M(4, 5), M(5, 2)],
    ),
    (570_916, &[M(4, 6), M(2, 6), R(1)], &[M(6, 2), W(4), W(0)]),
    (
        164_111,
        &[M(5, 6), M(2, 3), R(0)],
        &[M(0, 7), M(4, 2), M(3, 4)],
    ),
    (
        967_186,
        &[M(2, 7), M(2, 6), R(1)],
        &[M(6, 2), M(3, 4), R(3)],
    ),
    (
        127_385,
        &[M(4, 2), M(6, 1), R(3)],
        &[W(5), M(3, 7), M(1, 4)],
    ),
    (378_385, &[M(4, 5), W(0), R(3)], &[M(0, 4), W(5), M(5, 1)]),
    (1_014_241, &[M(1, 5), M(4, 7), R(0)], &[M(3, 5), M(5, 1)]),
    (
        283_396,
        &[M(4, 0), M(1, 4), R(3)],
        &[M(5, 1), M(0, 5), M(0, 4)],
    ),
    (
        723_885,
        &[M(3, 1), M(4, 0), R(1)],
        &[R(1), M(0, 1), M(0, 4)],
    ),
    (869_375, &[W(5), M(1, 4), R(0)], &[W(3), M(4, 1), M(2, 6)]),
    (
        193_975,
        &[M(1, 4), R(0), M(4, 1)],
        &[M(4, 1), M(3, 2), R(3)],
    ),
    (
        181_682,
        &[M(2, 0), M(4, 2), R(3)],
        &[M(2, 4), M(1, 3), R(1)],
    ),
    (
        559_213,
        &[M(2, 4), M(5, 2), R(1)],
        &[M(3, 1), M(3, 5), M(4, 2)],
    ),
    (
        508_546,
        &[M(1, 5), R(0), M(6, 7)],
        &[M(5, 1), M(0, 2), M(3, 1)],
    ),
    (
        803_051,
        &[M(2, 4), M(5, 0), R(1)],
        &[W(3), M(3, 6), M(3, 2)],
    ),
];

/// The cases of `KNOWN_FAILING`, each run as the search runs it.
#[test]
fn known_failing_cases() {
    let cases: Vec<Case> = KNOWN_FAILING
        .iter()
        .map(|(s, l, r)| (*s, l.to_vec(), r.to_vec()))
        .collect();
    assert_wide_cases("known", &cases);
}
