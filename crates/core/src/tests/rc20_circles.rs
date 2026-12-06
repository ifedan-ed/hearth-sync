//! The fourteenth review's search (docs/reviews/2026-12-05-core-fixes-14.md):
//! wider than `rc19_circles`. Ten folders (`a`, `a/p`, `a/p/q`, `b`,
//! `b/r`, `c`, `c/t`, `Team/s`, `Team/s/v`, `Club/u`; the shares' roots
//! `Team` and `Club` are targets too) and three devices: this one's
//! changes and another device's on Hearth before the run, and a third
//! device's on Hearth after a number of the run's steps. Changes: folder
//! moves (across shares too), moves to odd names (on the device a name
//! Hearth refuses; on Hearth one Windows cannot hold), removals, new
//! files; on Hearth also a share leaving and (third device) coming back,
//! a folder's making refused 423 for a while (listed `locked`, the slow
//! retry's kind that a start does not plan again), and moves refused 403
//! for a while. Each case may stop and start the engine at one step and
//! cut the power at another. The kit's runner checks every step and, at
//! rest, five quiet rounds (`quiet_at_rest`) and its oracle of waits
//! (`waits_hold_when_decided_again`, the kit's one, in `run_cut`); then
//! `check_settled`
//! (strict with no odd name and no share leaving, else every difference
//! listed or inside a listing, nothing `Stuck`, nothing lost).
//!
//! `sampled` (`HEARTH_CIRCLE_CASES`, 2,000 in an ordinary run) and
//! `replay` (`HEARTH_RC20_CASE`: one case by its number, printed).

use super::circles_deep::{run_all, sample_size};
use super::*;

const FOLDERS: [&[&str]; 12] = [
    &["a"],
    &["a", "p"],
    &["a", "p", "q"],
    &["b"],
    &["b", "r"],
    &["c"],
    &["c", "t"],
    &["Team", "s"],
    &["Team", "s", "v"],
    &["Club", "u"],
    &["Team"],
    &["Club"],
];

const MOVABLE: usize = 10;

#[derive(Clone, Copy, Debug)]
enum Ch {
    Move(usize, usize),
    Odd(usize, usize),
    Remove(usize),
    Write(usize),
    /// Hearth only: share 0 (`Team`) or 1 (`Club`) leaves.
    Leave(usize),
    /// Hearth only: the share comes back.
    Back(usize),
    /// Hearth only: the next folders made are refused 423 (three times).
    Lock,
    /// Hearth only: the next moves are refused 403 (three times).
    Deny,
}

/// seed, windows, device, Hearth (second device), steps before the third,
/// Hearth (third device), crash step, power cut (step, keep).
type Case = (
    u64,
    bool,
    Vec<Ch>,
    Vec<Ch>,
    usize,
    Vec<Ch>,
    Option<usize>,
    Option<(usize, usize)>,
);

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
        let from = self.0[s].clone().expect("there");
        for p in self.0.iter_mut().flatten() {
            if p.starts_with(&from) {
                let rest: Vec<String> = p[from.len()..].to_vec();
                *p = to.iter().cloned().chain(rest).collect();
            }
        }
    }
    fn removed_under(&mut self, from: &[String]) {
        for p in &mut self.0 {
            if p.as_ref().is_some_and(|p| p.starts_with(from)) {
                *p = None;
            }
        }
    }
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

fn refused_name(s: usize) -> String {
    let mut n = format!("m{s}");
    while n.len() < 251 {
        n.push('x');
    }
    n
}

const SHARES: [(&str, &str); 2] = [("share:1", "Team"), ("share:2", "Club")];

/// Hearth's changes of one device; whether any was odd for this volume,
/// whether a share left or came back.
fn on_hearth(
    w: &mut World,
    there: &mut Places,
    changes: &[Ch],
    tag: &str,
    windows: bool,
    saved: &mut Vec<Vec<u8>>,
    gone: &mut [bool; 2],
) -> (bool, bool) {
    let (mut odd, mut shares) = (false, false);
    for (i, c) in changes.iter().enumerate() {
        match *c {
            Ch::Move(s, d) | Ch::Odd(s, d) => {
                let name = if matches!(c, Ch::Odd(..)) {
                    format!("m{s}:")
                } else {
                    format!("m{s}")
                };
                if let Some(t) = there.target(s, d, name)
                    && w.remote.id_at(&strs(&t)).is_none()
                    && w.remote.id_at(&strs(there.at(s).expect("there"))).is_some()
                {
                    odd |= matches!(c, Ch::Odd(..)) && windows;
                    w.remote
                        .client_move(&strs(there.at(s).expect("there")), &strs(&t));
                    there.moved(s, &t);
                }
            }
            Ch::Remove(k) => {
                if let Some(p) = there.at(k).cloned()
                    && w.remote.id_at(&strs(&p)).is_some()
                {
                    w.remote.client_delete(&strs(&p));
                    there.removed_under(&p);
                }
            }
            Ch::Write(k) => {
                if let Some(mut f) = there.at(k).cloned()
                    && w.remote.id_at(&strs(&f)).is_some()
                {
                    f.push(format!("{tag}{i}.txt"));
                    let body = format!("remote {tag} {i}").into_bytes();
                    saved.push(body.clone());
                    w.remote.client_write(&strs(&f), &body);
                }
            }
            Ch::Leave(s) => {
                if !gone[s] {
                    gone[s] = true;
                    shares = true;
                    w.remote.mount_mut(SHARES[s].0).listed = false;
                    // Nothing more is changed under it on Hearth here.
                    there.removed_under(&[SHARES[s].1.to_owned()]);
                }
            }
            Ch::Back(s) => {
                if gone[s] {
                    gone[s] = false;
                    shares = true;
                    w.remote.mount_mut(SHARES[s].0).listed = true;
                }
            }
            Ch::Lock => {
                for _ in 0..3 {
                    w.remote
                        .faults
                        .push_back(crate::testkit::Fault::RefuseRequest(
                            "make_folder".into(),
                            423,
                            "locked".into(),
                        ));
                }
            }
            Ch::Deny => {
                for _ in 0..3 {
                    w.remote
                        .faults
                        .push_back(crate::testkit::Fault::RefuseRequest(
                            "move".into(),
                            403,
                            "no_permission".into(),
                        ));
                }
            }
        }
    }
    (odd, shares)
}

fn wide_case(case: &Case) -> Result<(), TestCaseError> {
    let (seed, windows, locals, remotes, mid, thirds, crash, cut) = case;
    let rules = if *windows {
        VolumeRules::WINDOWS
    } else {
        VolumeRules::LINUX
    };
    let mut w = World::new(*seed, rules);
    for (id, path) in SHARES {
        w.remote.add_mount(id, "share", "home:9", path, "ada");
    }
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
            Ch::Move(s, d) | Ch::Odd(s, d) => {
                let name = if matches!(c, Ch::Odd(..)) {
                    refused_name(s)
                } else {
                    format!("m{s}")
                };
                if let Some(t) = here.target(s, d, name)
                    && !w.fs.exists(&strs(&t))
                {
                    odd |= matches!(c, Ch::Odd(..));
                    w.fs.rename(&strs(here.at(s).expect("there")), &strs(&t));
                    here.moved(s, &t);
                }
            }
            Ch::Remove(k) => {
                if let Some(p) = here.at(k).cloned() {
                    w.fs.remove(&strs(&p));
                    here.removed_under(&p);
                }
            }
            Ch::Write(k) => {
                if let Some(mut f) = here.at(k).cloned() {
                    f.push(format!("w{i}.txt"));
                    w.fs.write(&strs(&f), format!("device {i}").as_bytes());
                }
            }
            _ => {}
        }
    }
    saved.extend(w.fs.user_files().into_values());
    let mut there = Places::new();
    let mut gone = [false; 2];
    let (o2, s2) = on_hearth(
        &mut w, &mut there, remotes, "v", *windows, &mut saved, &mut gone,
    );
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    for _ in 0..*mid {
        let out = e.step(&mut w.env()).expect("no store failure");
        if let crate::engine::StepOutcome::Idle { .. } = out {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    let (o3, s3) = on_hearth(
        &mut w, &mut there, thirds, "x", *windows, &mut saved, &mut gone,
    );
    e.notify(Event::RemoteHint);
    let cuts: Vec<(usize, usize)> = cut.iter().copied().collect();
    let e = run_cut(&mut w, e, *crash, &cuts, rules, None)?;
    let any_refusal = remotes
        .iter()
        .chain(thirds.iter())
        .any(|c| matches!(c, Ch::Lock | Ch::Deny));
    let strict = !(odd || o2 || o3 || s2 || s3 || any_refusal);
    check_settled(&mut w, e, &saved, strict, *seed)
}

fn options(hearth: bool, third: bool) -> Vec<Option<Ch>> {
    let mut v: Vec<Option<Ch>> = vec![None];
    for s in 0..MOVABLE {
        for d in 0..FOLDERS.len() {
            if s != d {
                v.push(Some(Ch::Move(s, d)));
                v.push(Some(Ch::Odd(s, d)));
            }
        }
    }
    for k in 0..MOVABLE {
        v.push(Some(Ch::Remove(k)));
        v.push(Some(Ch::Write(k)));
    }
    if hearth {
        // Weighted so that each appears in a few percent of the cases.
        for _ in 0..8 {
            v.push(Some(Ch::Leave(0)));
            v.push(Some(Ch::Leave(1)));
            v.push(Some(Ch::Lock));
            v.push(Some(Ch::Deny));
            if third {
                v.push(Some(Ch::Back(0)));
                v.push(Some(Ch::Back(1)));
            }
        }
    }
    v
}

fn sampled_cases(n: usize) -> Vec<Case> {
    let (lo, ro, to) = (
        options(false, false),
        options(true, false),
        options(true, true),
    );
    let mut state: u64 = 0x2020_1414_2020_1414;
    let mut next = move |m: usize| -> usize {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        usize::try_from(z % (m as u64)).expect("below m")
    };
    let moves = |c: &Ch| matches!(c, Ch::Move(..) | Ch::Odd(..));
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let l: Vec<Ch> = (0..3).filter_map(|_| lo[next(lo.len())]).collect();
        let r: Vec<Ch> = (0..3).filter_map(|_| ro[next(ro.len())]).collect();
        if !l.iter().any(moves) || !r.iter().any(moves) {
            continue;
        }
        let mid = next(40);
        let t: Vec<Ch> = (0..2).filter_map(|_| to[next(to.len())]).collect();
        let seed = next(1 << 20) as u64;
        let any_odd = l
            .iter()
            .chain(r.iter())
            .chain(t.iter())
            .any(|c| matches!(c, Ch::Odd(..)));
        let windows = any_odd || next(2) == 1;
        let crash = if next(3) == 0 {
            Some(1 + next(80))
        } else {
            None
        };
        let cut = if next(4) == 0 {
            Some((1 + next(80), next(3)))
        } else {
            None
        };
        out.push((seed, windows, l, r, mid, t, crash, cut));
    }
    out
}

fn assert_cases(name: &str, cases: &[Case]) {
    let failed = run_all(cases, wide_case);
    for (i, msg) in &failed {
        println!("RC20 FAIL {name} #{i} {:?}: {msg}", cases[*i]);
    }
    println!(
        "RC20 {name} cases {} failures {}",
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

/// The review's search, sampled.
#[test]
#[ignore = "the fourteenth review's search: run by name"]
fn sampled() {
    assert_cases("sampled", &sampled_cases(sample_size()));
}

/// One case of the search by its number (`HEARTH_RC20_CASE`), with its
/// whole error.
#[test]
#[ignore = "run by name"]
fn replay() {
    let i: usize = std::env::var("HEARTH_RC20_CASE")
        .expect("HEARTH_RC20_CASE")
        .parse()
        .expect("a number");
    let cases = sampled_cases(i + 1);
    let r = wide_case(&cases[i]);
    println!("RC20 REPLAY #{i} {:?}: {r:?}", cases[i]);
}

/// The search's cases that end with a stale wait at 78a4194 and pass at
/// e0fca72 with no crash, no share leaving and no refusal (finding F3 of
/// the fourteenth review): a folder waits behind a listed folder with
/// nothing on the way before it (`WAY []`); Hearth then moves the folder
/// it should go into (its target) out from under the listed one; nothing
/// wakes it, and decided again it moves at once.
#[test]
fn known_stale_waits() {
    let all = sampled_cases(20_293);
    let cases: Vec<Case> = [2_844usize, 3_101, 12_913, 13_615, 20_292]
        .iter()
        .map(|i| all[*i].clone())
        .collect();
    assert_cases("stale", &cases);
}

/// Cases of the review's search that tell the mutants of the round's
/// lines from the code (the fourteenth review's F6): 51, 259, 450, 651 and
/// 1005 ended with stale waits when every listed node held its waiters
/// and the ways watched only the walk (the review's `held-always`, before
/// F3), 22154 `Stuck` when the walk follows Hearth's side alone
/// (`walk-hearth-only`); and 2528, found at full size, `Stuck` while a
/// listed folder kept where it stands (Hearth has it in a folder this
/// device cannot hold) was not taken to hold its waiters.
#[test]
fn known_mutant_cases() {
    let all = sampled_cases(22_155);
    let cases: Vec<Case> = [51usize, 259, 450, 651, 1_005, 2_528, 22_154]
        .iter()
        .map(|i| all[*i].clone())
        .collect();
    assert_cases("mutants", &cases);
}

/// The cases of the search at 150,000 that ended `Stuck` (187) or with a
/// stale wait (2) at 124c744 (core-fix's .work/z2-rc20-150k.log): every
/// one with a share leaving. Run by number.
const SHARE_LEAVING_STUCK: &[usize] = &[
    472, 786, 1_641, 1_742, 2_772, 3_913, 4_033, 4_133, 4_408, 4_720, 5_189, 5_664, 6_587, 7_868,
    8_606, 9_063, 9_532, 9_541, 9_991, 10_289, 11_179, 11_237, 14_558, 15_430, 17_261, 17_769,
    18_001, 20_283, 21_588, 21_862, 22_021, 22_266, 22_790, 23_426, 24_859, 25_036, 25_815, 27_231,
    27_235, 27_305, 28_935, 29_162, 29_223, 30_061, 30_287, 30_972, 31_254, 32_674, 33_242, 33_778,
    34_231, 35_579, 35_757, 36_442, 36_789, 37_127, 37_930, 38_514, 39_326, 39_423, 39_484, 42_022,
    42_498, 45_729, 45_957, 48_405, 50_582, 51_515, 51_920, 51_959, 52_075, 52_348, 53_012, 53_960,
    54_082, 54_311, 54_387, 54_408, 56_261, 58_491, 59_177, 59_211, 59_279, 59_607, 59_632, 64_184,
    65_539, 68_525, 69_220, 69_519, 71_062, 71_907, 72_056, 72_286, 72_581, 73_464, 73_717, 74_543,
    74_639, 76_188, 77_017, 77_040, 78_098, 78_185, 78_708, 79_021, 79_811, 81_004, 81_074, 82_236,
    82_452, 82_631, 83_272, 83_436, 84_280, 84_479, 85_586, 86_839, 88_082, 88_761, 91_816, 92_150,
    93_180, 93_267, 93_985, 94_116, 95_255, 95_968, 96_067, 96_599, 96_987, 97_575, 98_795, 99_064,
    99_874, 100_145, 100_728, 102_026, 102_134, 103_243, 103_259, 103_827, 105_455, 105_669,
    106_567, 107_018, 107_887, 107_949, 108_325, 108_421, 108_461, 108_867, 111_333, 113_998,
    114_151, 114_341, 115_050, 116_481, 119_587, 119_608, 119_774, 121_286, 121_732, 124_493,
    125_188, 128_555, 128_730, 129_003, 129_118, 130_067, 133_088, 133_863, 134_102, 134_354,
    134_438, 134_728, 136_485, 136_816, 137_173, 137_241, 138_592, 138_932, 139_394, 140_044,
    140_181, 140_661, 147_387, 147_944, 148_533,
];

/// `SHARE_LEAVING_STUCK`, each run as the search runs it.
#[test]
fn known_share_leaving() {
    let all = sampled_cases(SHARE_LEAVING_STUCK[SHARE_LEAVING_STUCK.len() - 1] + 1);
    let cases: Vec<Case> = SHARE_LEAVING_STUCK
        .iter()
        .map(|i| all[*i].clone())
        .collect();
    assert_cases("share_leaving", &cases);
}

/// Case 17261 (seed 220727): the person moves `Team/s` into `Club` and
/// `a/p/q` into `s/v`; Hearth removes `s`, and `Club` leaves. `q`'s move
/// is a move into a departed share's folder though the folder it is in
/// (`v`) belongs to another mount: it stays where the person put it and
/// its content is removed at home (the lead's ruling on the fourteenth
/// review's F5). Waiting for `v` to be made on Hearth, `q` was listed
/// `Stuck`; its file, a copy that is never sent, then waited for an
/// upload that never comes.
#[test]
fn a_move_into_a_folder_inside_a_departed_share() {
    let all = sampled_cases(17_262);
    assert_cases("into_departed", &[all[17_261].clone()]);
}

/// The search's cases that took an item Hearth holds in a synced mount for
/// an unselected one, through a folder of a share that had left (R6) on
/// one of its pictures' parents: its synced copy was removed from the
/// device and Hearth's entry never came back down, unlisted (#2433, the
/// I10 class of the rc20 family at 150,000 on 124c744), or listed `Stuck`
/// (#472); and what the person put in a folder Hearth holds, below such a
/// folder on Hearth's side, was shut out with it and never sent (#128151,
/// #2177, on 98ddfe5). Decided as any item where Hearth holds it, and so is
/// what is in it (`Exclusion::Departed`).
#[test]
fn known_departed_exclusion() {
    let all = sampled_cases(128_152);
    let cases: Vec<Case> = [2_433usize, 472, 128_151, 2_177]
        .iter()
        .map(|i| all[*i].clone())
        .collect();
    assert_cases("departed", &cases);
}

/// Cases of the search at 150,000 for this round's rules, each failing
/// without its rule: 43938, 50074 and 60311 end with a copy kept in the
/// departed share's folder and listed nowhere when the person's move into a
/// folder there is taken for a move into the share, though Hearth holds
/// that folder in a mount still synced (`left_with_a_departed_folder`);
/// 82452 and 137173, a folder the person removed waiting for one child
/// while another arrived on Hearth (stale waits: the folder an entry comes
/// into decides again, `upsert`).
#[test]
fn known_departure_round_cases() {
    let all = sampled_cases(137_174);
    let cases: Vec<Case> = [43_938usize, 50_074, 60_311, 82_452, 137_173]
        .iter()
        .map(|i| all[*i].clone())
        .collect();
    assert_cases("departure_round", &cases);
}

/// The last I10 cases of the search at 150,000 (on ff0b46d): a folder the
/// person moved into a share's folder before the share left is split off
/// into a node of that share (F5), and what was in it keeps its node in the
/// mount it came from. Below the departed folder that item is shut out
/// (R6), counted in that other mount; when the share comes back, only the
/// share's own nodes are planned again, so the file stays on the device,
/// never sent and never listed. An item only on the device is counted in
/// the mount of its folder there before it is shut out
/// (`Exclusion::Departed`).
#[test]
fn known_share_back_cases() {
    let all = sampled_cases(113_515);
    let cases: Vec<Case> = [
        56usize, 16_349, 36_144, 57_730, 60_364, 78_956, 89_562, 111_092, 113_514,
    ]
    .iter()
    .map(|i| all[*i].clone())
    .collect();
    assert_cases("share_back", &cases);
}

/// Cases of the search at 150,000 where a copy the person moved into a
/// share that left (F5's split) is not waited for by the node it came from
/// (`moved_copy_not_sent`: a copy in a departed mount is not sent, so the
/// original does not wait for it). Waited for, each ended `Stuck` (the
/// fifteenth review's F4, mutant f5-copy-departed-waits: 13 cases on
/// b0ded29, c30-mut-f5copy-rc20.log); killed before only by the family.
#[test]
fn known_copy_in_a_departed_mount() {
    let all = sampled_cases(148_760);
    let cases: Vec<Case> = [
        11_990usize,
        16_284,
        33_807,
        61_933,
        71_125,
        72_936,
        97_680,
        101_800,
        102_905,
        104_550,
        111_005,
        147_448,
        148_759,
    ]
    .iter()
    .map(|i| all[*i].clone())
    .collect();
    assert_cases("copy_in_a_departed_mount", &cases);
}
