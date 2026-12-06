//! Circles of folder moves with odd names, two shares, removals and
//! writes (the thirteenth review's search, docs/reviews/
//! 2026-12-05-core-fixes-13.md in the review's branch; wider than
//! `rc18_circles`). Eight folders: `a`, `a/p`, `a/p/q`, `b`, `b/r`, `c`,
//! `Team/s` and `Club/u`, the last two in two shares on the same storage,
//! whose roots are targets too. On each side up to three changes: a
//! folder move (across mounts as well), a move to an odd name (on the
//! device a name Hearth refuses, too long; on Hearth a name Windows
//! cannot hold, with a `:`), a folder removed with all in it, or a new
//! file written in a folder where it is now; a move on each side at
//! least. Every odd case runs on Windows' rules, half the others too.
//! Cases drawn by splitmix64 from a fixed state; each runs to rest under
//! the property's checks (`run_checked`, `check_settled`: strict with no
//! odd name, else every difference listed or inside a listing, nothing
//! `Stuck`, nothing lost, quiet).
//!
//! The family: `known_failing_cases` (the review's 102 cases at e0fca72
//! that ended `Stuck` or apart and listed nowhere, and the first 40 of its
//! 6,859 loops) and `sampled` (`HEARTH_CIRCLE_CASES`, 2,000 in an
//! ordinary run; 150,000 is the review's full search).
//!
//! Included as a child of `tests::props` (its runner and checks).

use super::circles_deep::{run_all, sample_size};
use super::*;

/// The folders, by their first path; `Team` and `Club` (the last two)
/// are the shares' roots: targets only.
const FOLDERS: [&[&str]; 10] = [
    &["a"],
    &["a", "p"],
    &["a", "p", "q"],
    &["b"],
    &["b", "r"],
    &["c"],
    &["Team", "s"],
    &["Club", "u"],
    &["Team"],
    &["Club"],
];

/// How many of `FOLDERS` may be moved, removed or written into.
const MOVABLE: usize = 8;

/// One change of the search.
#[derive(Clone, Copy, Debug)]
enum Wide {
    /// Folder `s` moved into folder `d` as `m<s>`, where each is now.
    Move(usize, usize),
    /// Folder `s` moved into folder `d` under an odd name: on the device
    /// one Hearth refuses, on Hearth one Windows cannot hold.
    Odd(usize, usize),
    /// Folder `k` removed with all in it.
    Remove(usize),
    /// A new file written in folder `k` where it is now.
    Write(usize),
}

use Wide::{Move as M, Odd as O, Remove as R, Write as W};

/// One case: the seed of its world, whether on Windows' rules, the
/// device's changes, Hearth's.
type Case = (u64, bool, Vec<Wide>, Vec<Wide>);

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

    fn target(&self, s: usize, d: usize, name: String) -> Option<Vec<String>> {
        let (sp, dp) = (self.at(s)?, self.at(d)?);
        if s == d || dp.starts_with(sp) {
            return None;
        }
        let mut t = dp.clone();
        t.push(name);
        Some(t)
    }

    fn moved(&mut self, s: usize, to: &[String]) {
        let from = self.0[s].clone().expect("a folder moved is there");
        for p in self.0.iter_mut().flatten() {
            if p.starts_with(&from) {
                let rest: Vec<String> = p[from.len()..].to_vec();
                *p = to.iter().cloned().chain(rest).collect();
            }
        }
    }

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

/// A name Hearth refuses (longer than its 250 bytes) that both volumes
/// hold.
fn refused_name(s: usize) -> String {
    let mut n = format!("m{s}");
    while n.len() < 251 {
        n.push('x');
    }
    n
}

/// One case: the tree synced (the shares at `Team` and `Club`), the
/// device's changes, Hearth's, then the run and the checks.
fn wide_case(
    seed: u64,
    windows: bool,
    locals: &[Wide],
    remotes: &[Wide],
) -> Result<(), TestCaseError> {
    let rules = if windows {
        VolumeRules::WINDOWS
    } else {
        VolumeRules::LINUX
    };
    let mut w = World::new(seed, rules);
    w.remote
        .add_mount("share:1", "share", "home:9", "Team", "ada");
    w.remote
        .add_mount("share:2", "share", "home:9", "Club", "ada");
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
    let mut odd = false;
    let mut here = Places::new();
    for (i, c) in locals.iter().enumerate() {
        match *c {
            Wide::Move(s, d) | Wide::Odd(s, d) => {
                let name = if matches!(c, Wide::Odd(..)) {
                    refused_name(s)
                } else {
                    format!("m{s}")
                };
                if let Some(t) = here.target(s, d, name)
                    && !w.fs.exists(&strs(&t))
                {
                    odd |= matches!(c, Wide::Odd(..));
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
            Wide::Move(s, d) | Wide::Odd(s, d) => {
                let name = if matches!(c, Wide::Odd(..)) {
                    format!("m{s}:")
                } else {
                    format!("m{s}")
                };
                if let Some(t) = there.target(s, d, name)
                    && w.remote.id_at(&strs(&t)).is_none()
                {
                    odd |= matches!(c, Wide::Odd(..)) && windows;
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
        }
    }
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    let e = run_checked(&mut w, e, None, rules)?;
    check_settled(&mut w, e, &saved, !odd, seed)
}

/// Each side's choices of one change.
fn options() -> Vec<Option<Wide>> {
    let mut v: Vec<Option<Wide>> = vec![None];
    for s in 0..MOVABLE {
        for d in 0..FOLDERS.len() {
            if s != d {
                v.push(Some(Wide::Move(s, d)));
                v.push(Some(Wide::Odd(s, d)));
            }
        }
    }
    for k in 0..MOVABLE {
        v.push(Some(Wide::Remove(k)));
        v.push(Some(Wide::Write(k)));
    }
    v
}

/// The review's generator: the first `n` cases from its fixed state.
fn sampled_cases(n: usize) -> Vec<Case> {
    let opts = options();
    let mut state: u64 = 0x1919_1919_1919_1919;
    let mut next = move |m: usize| -> usize {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        usize::try_from(z % (m as u64)).expect("below m")
    };
    let moves = |c: &Wide| matches!(c, Wide::Move(..) | Wide::Odd(..));
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let l: Vec<Wide> = (0..3).filter_map(|_| opts[next(opts.len())]).collect();
        let r: Vec<Wide> = (0..3).filter_map(|_| opts[next(opts.len())]).collect();
        if !l.iter().any(moves) || !r.iter().any(moves) {
            continue;
        }
        let seed = next(1 << 20) as u64;
        let any_odd = l.iter().chain(r.iter()).any(|c| matches!(c, Wide::Odd(..)));
        let windows = any_odd || next(2) == 1;
        out.push((seed, windows, l, r));
    }
    out
}

/// Runs the cases, prints each failure and the count, and fails when any
/// case failed.
fn assert_cases(name: &str, cases: &[Case]) {
    let failed = run_all(cases, |(seed, win, l, r)| wide_case(*seed, *win, l, r));
    for (i, msg) in &failed {
        let (seed, win, l, r) = &cases[*i];
        println!(
            "RC19 FAIL {name} #{i} seed {seed} windows {win} locals {l:?} remotes {r:?}: {msg}"
        );
    }
    println!(
        "RC19 {name} cases {} failures {}",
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
/// search).
#[test]
fn sampled() {
    assert_cases("sampled", &sampled_cases(sample_size()));
}

/// The review's cases at e0fca72 that ended `Stuck` (11) or apart and
/// listed nowhere (91), the first 40 of its loops, and seven found by the
/// full search in this round: its seed, whether on Windows' rules, the
/// device's changes, Hearth's.
const KNOWN_FAILING: &[(u64, bool, &[Wide], &[Wide])] = &[
    (
        512_321,
        true,
        &[O(4, 2), O(7, 8), O(0, 4)],
        &[M(3, 4), O(1, 4), M(4, 1)],
    ),
    (
        570_225,
        true,
        &[O(3, 9), R(4), M(5, 1)],
        &[O(3, 0), M(3, 1), O(0, 5)],
    ),
    (
        911_014,
        true,
        &[M(2, 4), O(1, 7), O(0, 2)],
        &[O(3, 2), O(2, 4), W(5)],
    ),
    (
        304_421,
        true,
        &[O(0, 2), O(4, 6), O(0, 8)],
        &[M(1, 6), M(7, 3), O(0, 1)],
    ),
    (
        786_883,
        true,
        &[M(6, 1), M(5, 8), O(6, 1)],
        &[M(4, 9), M(2, 1), O(1, 6)],
    ),
    (
        988_463,
        true,
        &[M(3, 1), O(1, 5), O(7, 9)],
        &[M(2, 1), O(0, 7), O(5, 2)],
    ),
    (
        7_604,
        true,
        &[O(0, 5), O(0, 3), O(3, 2)],
        &[O(3, 2), O(5, 4), O(7, 9)],
    ),
    (
        514_576,
        true,
        &[M(5, 4), O(1, 4), O(6, 5)],
        &[O(5, 7), O(3, 2), O(0, 9)],
    ),
    (
        612_488,
        true,
        &[M(6, 4), O(3, 2), M(4, 8)],
        &[O(2, 8), O(7, 2), O(4, 6)],
    ),
    (
        748_776,
        true,
        &[R(5), M(3, 6), O(1, 8)],
        &[O(6, 3), M(4, 9), M(3, 8)],
    ),
    (
        99_751,
        true,
        &[M(6, 0), O(0, 4), O(6, 5)],
        &[M(1, 7), M(4, 1), O(7, 1)],
    ),
    (
        998_712,
        true,
        &[M(7, 1), O(2, 6), M(7, 0)],
        &[O(6, 2), O(4, 8), M(2, 6)],
    ),
    (
        981_098,
        true,
        &[O(0, 3), O(1, 4), O(7, 3)],
        &[O(4, 6), O(4, 6), O(3, 7)],
    ),
    (
        386_549,
        true,
        &[M(1, 3), O(7, 6), O(5, 9)],
        &[O(3, 1), O(0, 3), M(6, 9)],
    ),
    (
        1_009_313,
        true,
        &[M(2, 4), M(2, 1), O(3, 2)],
        &[M(7, 5), M(6, 4), O(1, 3)],
    ),
    (
        49_184,
        true,
        &[M(0, 6), W(2), M(7, 1)],
        &[O(0, 7), M(6, 9), O(3, 6)],
    ),
    (
        36_860,
        true,
        &[O(0, 4), M(6, 1), O(2, 1)],
        &[O(5, 0), M(2, 9), M(4, 2)],
    ),
    (
        759_456,
        true,
        &[M(7, 3), M(5, 7), O(1, 5)],
        &[O(5, 2), M(2, 3), M(1, 7)],
    ),
    (
        668_319,
        true,
        &[O(5, 1), M(1, 4), M(2, 6)],
        &[M(0, 9), M(7, 8), O(6, 2)],
    ),
    (
        730_306,
        true,
        &[M(2, 5), M(6, 5), M(6, 2)],
        &[R(0), M(6, 8), O(5, 6)],
    ),
    (
        306_690,
        true,
        &[O(6, 4), O(0, 7), O(1, 7)],
        &[M(5, 3), O(7, 2), O(5, 3)],
    ),
    (
        96_626,
        true,
        &[O(5, 4), O(5, 9), O(7, 6)],
        &[O(1, 3), O(6, 7), M(1, 4)],
    ),
    (
        492_217,
        true,
        &[M(6, 4), M(1, 4), O(0, 7)],
        &[M(1, 2), M(3, 8), O(3, 6)],
    ),
    (
        799_165,
        true,
        &[O(7, 5), O(7, 4), O(0, 3)],
        &[M(1, 0), O(3, 0), M(2, 5)],
    ),
    (
        508_518,
        true,
        &[O(6, 8), O(6, 1), M(7, 5)],
        &[O(0, 6), W(4), O(4, 5)],
    ),
    (
        638_997,
        true,
        &[O(5, 4), O(4, 0), O(4, 2)],
        &[O(1, 4), O(6, 0), O(2, 1)],
    ),
    (
        908_978,
        true,
        &[O(3, 0), O(1, 4), O(6, 2)],
        &[O(5, 0), M(1, 5), O(4, 6)],
    ),
    (
        1_031_653,
        true,
        &[O(3, 8), M(0, 5), M(3, 1)],
        &[M(3, 9), M(4, 8), O(5, 0)],
    ),
    (
        664_698,
        true,
        &[M(6, 4), W(6), M(1, 4)],
        &[M(6, 5), O(1, 7), O(3, 6)],
    ),
    (
        210_036,
        true,
        &[O(6, 5), O(3, 6), M(0, 5)],
        &[M(5, 4), O(4, 3), M(4, 0)],
    ),
    (
        81_406,
        true,
        &[O(1, 3), R(3), M(3, 1)],
        &[O(7, 9), O(1, 8), O(1, 4)],
    ),
    (
        408_513,
        true,
        &[O(1, 3), M(7, 2), M(6, 7)],
        &[O(2, 6), O(1, 3), W(3)],
    ),
    (
        807_189,
        true,
        &[M(1, 3), O(7, 0), O(5, 0)],
        &[O(0, 7), O(2, 7), O(2, 4)],
    ),
    (
        793_790,
        true,
        &[M(5, 8), O(4, 3), M(6, 7)],
        &[M(2, 5), O(1, 2), M(0, 1)],
    ),
    (
        311_001,
        true,
        &[M(1, 7), M(3, 4), M(5, 6)],
        &[O(5, 3), M(2, 5), O(7, 1)],
    ),
    (
        916_031,
        true,
        &[M(7, 4), O(0, 2), M(3, 5)],
        &[R(0), O(4, 7), O(0, 5)],
    ),
    (
        883_510,
        true,
        &[O(2, 6), M(1, 4), O(2, 0)],
        &[M(3, 8), O(3, 1), M(2, 8)],
    ),
    (
        680_749,
        true,
        &[M(1, 2), O(4, 6), M(3, 4)],
        &[O(4, 3), O(5, 8), R(7)],
    ),
    (
        46_776,
        true,
        &[M(3, 7), M(7, 2), M(6, 5)],
        &[O(6, 0), O(1, 7), O(4, 3)],
    ),
    (
        850_684,
        true,
        &[O(3, 6), M(2, 4), O(2, 6)],
        &[O(6, 4), O(6, 2), O(7, 6)],
    ),
    (
        49_439,
        true,
        &[M(6, 1), O(0, 5), M(3, 1)],
        &[O(0, 4), M(2, 5), M(5, 0)],
    ),
    (
        66_657,
        true,
        &[M(4, 3), O(2, 3), O(1, 4)],
        &[O(3, 7), O(3, 2), O(4, 2)],
    ),
    (
        623_432,
        true,
        &[M(4, 2), O(2, 6), O(3, 0)],
        &[O(6, 1), O(0, 3), O(6, 3)],
    ),
    (
        300_813,
        true,
        &[M(0, 7), O(5, 6), O(0, 6)],
        &[M(2, 3), M(6, 2), O(7, 3)],
    ),
    (
        149_032,
        true,
        &[M(4, 1), O(0, 6), M(6, 2)],
        &[M(6, 2), O(2, 5), M(2, 8)],
    ),
    (
        918_580,
        true,
        &[O(6, 2), M(3, 1), M(4, 6)],
        &[M(4, 9), M(5, 4), M(1, 4)],
    ),
    (
        330_936,
        true,
        &[O(7, 3), M(7, 4), O(4, 1)],
        &[M(1, 7), M(7, 6), O(5, 6)],
    ),
    (
        472_504,
        true,
        &[O(0, 8), O(1, 7), O(0, 5)],
        &[M(7, 2), M(2, 5), O(2, 7)],
    ),
    (
        296_053,
        true,
        &[M(1, 3), M(7, 6), O(3, 7)],
        &[M(1, 9), M(7, 2)],
    ),
    (
        534_590,
        true,
        &[O(1, 3), M(7, 2), M(5, 4)],
        &[M(3, 2), M(2, 7), M(6, 0)],
    ),
    (
        43_225,
        true,
        &[O(6, 5), O(0, 6)],
        &[M(5, 2), O(7, 4), M(1, 8)],
    ),
    (
        306_420,
        true,
        &[O(5, 0), M(7, 5), M(1, 7)],
        &[M(1, 6), M(4, 9), M(0, 2)],
    ),
    (
        363_203,
        true,
        &[O(4, 0), O(2, 7), O(7, 5)],
        &[O(2, 7), M(5, 2), M(2, 6)],
    ),
    (
        864_735,
        true,
        &[M(2, 5), O(3, 2), M(1, 7)],
        &[M(0, 3), M(2, 4), M(4, 6)],
    ),
    (
        365_318,
        true,
        &[O(1, 4), W(3), M(0, 1)],
        &[M(2, 8), M(3, 2), O(2, 4)],
    ),
    (
        661_811,
        true,
        &[O(0, 6), O(0, 5), O(7, 0)],
        &[M(5, 1), M(1, 3), O(1, 5)],
    ),
    (
        370_122,
        true,
        &[M(6, 2), O(0, 3), M(5, 8)],
        &[R(0), M(7, 3), M(3, 6)],
    ),
    (
        152_382,
        true,
        &[M(2, 4), O(5, 7), O(3, 7)],
        &[M(4, 2), M(6, 7), M(7, 4)],
    ),
    (
        210_151,
        true,
        &[O(0, 6), M(6, 3), O(6, 1)],
        &[M(6, 4), M(3, 1), M(1, 9)],
    ),
    (
        242_155,
        true,
        &[O(2, 5), M(3, 7), O(5, 4)],
        &[M(7, 2), R(5), M(5, 9)],
    ),
    (
        648_509,
        true,
        &[O(1, 4), W(3), M(7, 9)],
        &[M(2, 5), M(0, 1), M(3, 2)],
    ),
    (
        633_689,
        true,
        &[O(7, 6), O(3, 2), O(7, 4)],
        &[R(3), O(2, 9), M(2, 7)],
    ),
    (
        78_062,
        true,
        &[O(6, 4), O(3, 2), M(3, 6)],
        &[M(2, 6), R(1), O(6, 2)],
    ),
    (
        266_249,
        true,
        &[O(0, 6), R(4), M(7, 9)],
        &[M(1, 7), M(6, 1), M(3, 0)],
    ),
    (
        694_921,
        true,
        &[O(0, 6), W(0), W(4)],
        &[O(2, 1), M(6, 1), M(1, 8)],
    ),
    (
        770_248,
        true,
        &[O(1, 4), O(6, 8), M(0, 5)],
        &[M(2, 3), M(4, 2), M(7, 5)],
    ),
    (
        59_369,
        true,
        &[O(2, 4), O(6, 2), O(7, 9)],
        &[O(5, 6), M(4, 6), O(0, 5)],
    ),
    (
        113_340,
        true,
        &[O(3, 6), M(5, 0), O(3, 7)],
        &[M(7, 4), O(0, 1), M(4, 1)],
    ),
    (
        461_066,
        true,
        &[O(0, 6), M(5, 8), M(4, 7)],
        &[M(1, 4), M(6, 4), M(6, 1)],
    ),
    (
        957_937,
        true,
        &[O(5, 2), O(6, 4), O(3, 2)],
        &[M(6, 9), O(5, 9), M(2, 6)],
    ),
    (
        1_040_249,
        true,
        &[O(6, 1), O(7, 6), O(5, 8)],
        &[M(5, 0), M(7, 9), M(0, 7)],
    ),
    (
        141_479,
        true,
        &[O(0, 7), O(7, 1), M(5, 0)],
        &[M(3, 6), M(7, 2), M(1, 6)],
    ),
    (
        196_926,
        true,
        &[O(0, 6), M(7, 2), O(3, 4)],
        &[M(1, 6), M(6, 7), M(7, 1)],
    ),
    (
        123_854,
        true,
        &[O(6, 4), O(7, 6), M(5, 4)],
        &[M(7, 3), M(4, 7), O(1, 4)],
    ),
    (
        162_330,
        true,
        &[M(1, 7), O(3, 2), O(7, 0)],
        &[W(6), O(6, 7), M(0, 3)],
    ),
    (
        422_167,
        true,
        &[O(0, 5), M(7, 9), M(4, 2)],
        &[M(1, 4), M(5, 4), M(5, 4)],
    ),
    (
        983_899,
        true,
        &[O(0, 3), M(0, 2), O(5, 3)],
        &[M(2, 7), M(3, 2), W(2)],
    ),
    (
        886_327,
        true,
        &[O(3, 1), O(6, 8), O(7, 3)],
        &[M(7, 9), M(4, 0), M(1, 7)],
    ),
    (
        143_251,
        true,
        &[M(0, 2), O(2, 9), O(3, 1)],
        &[M(1, 4), M(0, 5), M(4, 9)],
    ),
    (
        879_968,
        true,
        &[M(2, 0), O(4, 3), O(0, 4)],
        &[M(3, 1), M(1, 7), O(5, 2)],
    ),
    (
        83_142,
        true,
        &[O(0, 4), O(6, 2), O(5, 6)],
        &[M(4, 6), M(6, 7), W(4)],
    ),
    (
        1_003_786,
        true,
        &[M(3, 6), O(0, 4), M(2, 0)],
        &[O(1, 4), M(1, 7), M(3, 1)],
    ),
    (
        839_568,
        true,
        &[O(7, 6), M(2, 3), O(3, 7)],
        &[M(2, 8), M(7, 4), M(4, 1)],
    ),
    (
        884_834,
        true,
        &[O(5, 4), O(1, 6), M(6, 5)],
        &[M(1, 8), M(0, 2), M(4, 2)],
    ),
    (
        531_621,
        true,
        &[O(7, 2), M(3, 1), O(3, 5)],
        &[M(5, 4), M(3, 4), M(4, 0)],
    ),
    (
        260_530,
        true,
        &[O(3, 1), O(7, 2), M(2, 3)],
        &[M(1, 7), M(0, 8), M(0, 9)],
    ),
    (
        283_829,
        true,
        &[M(5, 2), O(0, 6), O(2, 3)],
        &[M(3, 5), W(1), R(0)],
    ),
    (
        798_571,
        true,
        &[O(3, 6), O(7, 6), O(2, 7)],
        &[M(6, 2), M(2, 5), O(3, 5)],
    ),
    (
        645_596,
        true,
        &[O(0, 3), M(3, 6), O(1, 0)],
        &[O(4, 1), M(3, 2), M(2, 6)],
    ),
    (
        479_934,
        true,
        &[O(0, 2), W(7), O(3, 6)],
        &[M(4, 2), M(6, 3), M(6, 4)],
    ),
    (
        429_664,
        true,
        &[O(7, 2), O(0, 3), M(6, 2)],
        &[O(6, 3), M(3, 7), M(2, 7)],
    ),
    (
        335_519,
        true,
        &[M(4, 1), O(6, 7), O(0, 7)],
        &[M(2, 9), O(7, 8), M(7, 2)],
    ),
    (
        382_855,
        true,
        &[W(5), M(7, 2), O(0, 4)],
        &[M(4, 1), M(5, 2), M(1, 9)],
    ),
    (
        700_809,
        true,
        &[O(5, 7), M(5, 6), O(1, 4)],
        &[M(2, 0), M(3, 0), M(3, 2)],
    ),
    (
        10_351,
        true,
        &[O(3, 0), O(1, 7), M(5, 2)],
        &[R(0), M(7, 5), M(3, 0)],
    ),
    (
        213_350,
        true,
        &[O(4, 7), O(0, 4), R(6)],
        &[M(3, 1), M(7, 0), M(1, 7)],
    ),
    (
        692_664,
        true,
        &[O(5, 2), O(7, 4), M(4, 5)],
        &[M(4, 7), M(1, 4), M(0, 6)],
    ),
    (
        597_593,
        true,
        &[O(2, 1), O(3, 1), M(0, 4)],
        &[M(4, 9), O(6, 3), M(1, 4)],
    ),
    (
        15_782,
        true,
        &[O(1, 3), M(7, 2), M(4, 2)],
        &[R(1), M(3, 7), O(7, 4)],
    ),
    (
        203_806,
        true,
        &[M(1, 7), O(7, 0), M(3, 1)],
        &[O(0, 5), O(3, 4), M(0, 3)],
    ),
    (
        957_739,
        true,
        &[O(0, 5), M(6, 2), W(4)],
        &[M(2, 9), M(1, 5), M(5, 2)],
    ),
    (
        810_059,
        true,
        &[O(6, 7), M(1, 4), O(1, 6)],
        &[M(7, 2), M(1, 9), M(5, 6)],
    ),
    (
        298_450,
        true,
        &[M(6, 3), O(1, 6), O(6, 3)],
        &[M(3, 2), O(0, 8), M(2, 9)],
    ),
    (
        322_172,
        true,
        &[O(6, 1), O(7, 6), O(6, 7)],
        &[W(5), M(1, 7), M(7, 9)],
    ),
    (
        390_062,
        true,
        &[O(1, 7), M(3, 0), R(3)],
        &[M(2, 6), M(7, 2), O(0, 5)],
    ),
    (
        275_131,
        true,
        &[O(4, 5), M(4, 3), O(0, 7)],
        &[O(1, 7), M(2, 8), M(7, 2)],
    ),
    (
        171_570,
        true,
        &[O(3, 5), O(0, 4), M(1, 4)],
        &[O(4, 5), M(5, 1), O(6, 4)],
    ),
    (
        361_041,
        true,
        &[W(6), M(5, 3), O(1, 7)],
        &[M(7, 2), M(2, 0), M(5, 3)],
    ),
    (
        627_495,
        true,
        &[O(2, 6), O(7, 4), O(4, 6)],
        &[M(7, 3), O(0, 5), M(6, 7)],
    ),
    (
        660_848,
        true,
        &[O(1, 3), R(6), O(7, 6)],
        &[M(3, 2), W(0), M(2, 8)],
    ),
    (
        60_800,
        true,
        &[O(2, 5), O(1, 5), O(0, 5)],
        &[O(4, 3), M(3, 2), M(5, 4)],
    ),
    (
        126_251,
        true,
        &[R(2), O(5, 3), M(1, 5)],
        &[M(4, 8), M(1, 4), M(3, 1)],
    ),
    (
        376_506,
        true,
        &[O(1, 7), O(5, 1), O(7, 6)],
        &[M(7, 2), O(6, 4), M(4, 7)],
    ),
    (
        945_014,
        true,
        &[W(1), O(0, 3), O(6, 0)],
        &[M(3, 6), M(6, 5), M(4, 6)],
    ),
    (
        325_336,
        true,
        &[M(7, 9), O(0, 4), M(3, 6)],
        &[M(1, 5), M(3, 2), M(5, 4)],
    ),
    (
        314_111,
        true,
        &[O(5, 1), O(0, 8), M(3, 5)],
        &[M(3, 6), M(0, 3), M(3, 8)],
    ),
    (
        739_928,
        true,
        &[O(0, 4), O(3, 0), M(4, 2)],
        &[M(7, 8), M(1, 6), M(4, 2)],
    ),
    (
        592_811,
        true,
        &[M(2, 5), O(1, 5), O(0, 1)],
        &[M(2, 0), O(5, 4), M(4, 2)],
    ),
    (
        363_904,
        true,
        &[O(4, 2), O(1, 6), W(1)],
        &[M(4, 0), O(6, 2), M(6, 4)],
    ),
    (
        201_337,
        true,
        &[O(3, 0), M(5, 6), M(2, 5)],
        &[O(2, 5), M(4, 8), M(0, 4)],
    ),
    (
        393_139,
        true,
        &[O(5, 3), O(0, 5)],
        &[M(3, 2), M(0, 6), M(4, 8)],
    ),
    (
        607_038,
        true,
        &[M(7, 2), O(0, 3), W(7)],
        &[M(3, 2), M(1, 9), M(5, 3)],
    ),
    (
        256_792,
        true,
        &[M(0, 4), O(4, 6), M(2, 4)],
        &[M(6, 2), M(2, 5), R(1)],
    ),
    (
        1_043_215,
        true,
        &[M(3, 7), M(4, 0)],
        &[M(7, 4), O(0, 7), O(1, 0)],
    ),
    (
        259_035,
        true,
        &[O(7, 4), M(5, 2), O(0, 4)],
        &[M(4, 5), R(0), O(6, 8)],
    ),
    (
        340_206,
        true,
        &[M(1, 7), O(4, 6), O(1, 4)],
        &[M(5, 2), R(4), M(6, 1)],
    ),
    (
        771_432,
        true,
        &[O(0, 9), O(3, 7), M(0, 4)],
        &[M(7, 1), O(2, 4), M(0, 8)],
    ),
    (
        819_386,
        true,
        &[O(5, 0), O(5, 4), O(3, 0)],
        &[O(3, 7), M(0, 5), R(7)],
    ),
    (
        902_222,
        true,
        &[R(5), O(7, 2), O(0, 4)],
        &[M(6, 3), M(4, 7), M(2, 7)],
    ),
    (
        515_613,
        true,
        &[O(6, 2), M(5, 6), O(1, 4)],
        &[M(3, 5), O(0, 2), O(6, 3)],
    ),
    (
        1_020_996,
        true,
        &[W(6), O(1, 6), O(5, 6)],
        &[M(6, 2), M(2, 8), O(3, 8)],
    ),
    (
        89_177,
        true,
        &[O(0, 4), M(6, 4), O(4, 1)],
        &[O(6, 4), M(2, 7), M(3, 2)],
    ),
    (
        22_405,
        true,
        &[O(7, 6), M(6, 9), M(7, 1)],
        &[M(1, 7), M(3, 1), O(0, 3)],
    ),
    (
        559_687,
        true,
        &[O(6, 7), O(5, 6), O(7, 3)],
        &[M(6, 5), M(3, 5), M(2, 4)],
    ),
    (
        35_578,
        true,
        &[M(3, 7), O(1, 4), O(7, 5)],
        &[M(1, 9), M(3, 8), M(5, 2)],
    ),
    (
        779_187,
        true,
        &[O(2, 6), O(5, 2), R(7)],
        &[R(2), M(3, 5), O(6, 4)],
    ),
    (
        503_119,
        true,
        &[O(0, 7), O(5, 3), R(6)],
        &[M(1, 9), O(2, 1), M(7, 1)],
    ),
    (
        1_000_191,
        true,
        &[O(0, 7), W(4), O(5, 2)],
        &[M(1, 5), M(3, 7), M(7, 1)],
    ),
    (
        380_331,
        true,
        &[M(6, 1), O(1, 4), O(2, 9)],
        &[M(6, 8), M(4, 6), M(5, 4)],
    ),
    (
        532_299,
        true,
        &[M(3, 4), O(3, 6), O(7, 0)],
        &[M(6, 4), M(7, 2), M(4, 1)],
    ),
    (
        897_807,
        true,
        &[O(1, 3), O(4, 1), M(7, 4)],
        &[M(3, 7), M(0, 5), W(7)],
    ),
    (
        37_798,
        true,
        &[O(3, 2), O(2, 6), R(1)],
        &[M(1, 5), M(6, 4), R(5)],
    ),
    // Seven more, found by this round's full search before the way also
    // started at the folder a node should enter (c21-full.log).
    (
        891_381,
        true,
        &[M(4, 2), M(6, 4), O(3, 6)],
        &[O(0, 4), M(1, 3), R(1)],
    ),
    (
        922_587,
        true,
        &[M(1, 5), O(0, 2), O(3, 0)],
        &[O(2, 3), O(4, 2), M(5, 2)],
    ),
    (
        557_778,
        true,
        &[R(0), M(7, 0), M(1, 8)],
        &[O(1, 6), O(4, 2), O(3, 4)],
    ),
    (
        1_018_024,
        true,
        &[O(7, 2), M(5, 4), M(0, 5)],
        &[M(3, 0), M(5, 7), O(3, 5)],
    ),
    (
        113_860,
        true,
        &[M(1, 4), M(0, 6), O(6, 2)],
        &[O(5, 8), O(3, 2), W(5)],
    ),
    (
        653_459,
        true,
        &[O(2, 5), O(1, 5), M(5, 6)],
        &[O(6, 2), M(3, 5), O(5, 4)],
    ),
    (
        240_284,
        true,
        &[O(3, 7), O(4, 0), O(7, 1)],
        &[M(6, 4), O(0, 6), O(1, 4)],
    ),
];

/// The cases of `KNOWN_FAILING`, each run as the search runs it.
#[test]
fn known_failing_cases() {
    let cases: Vec<Case> = KNOWN_FAILING
        .iter()
        .map(|(s, win, l, r)| (*s, *win, l.to_vec(), r.to_vec()))
        .collect();
    assert_cases("known", &cases);
}
