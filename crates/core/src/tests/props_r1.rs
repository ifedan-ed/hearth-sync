//! R1 judged from outside over random runs (docs/core-design.md, "The
//! guards around a pass", the mass-change guard; the sixth review's
//! `rc12_a5` is the seed of it).
//!
//! Two mounts (home's folder `d` and the share `Team`), files of unique
//! contents, and random sequences of: removals and replaces on the web,
//! the web putting removed files back, moves between the two mounts, the
//! person's own removals and edits on the device, partial runs and runs
//! to rest, answers (taken at once, late after more changes, or never),
//! stops and starts, Hearth not reached for hours (an approved change
//! then waits long before it is carried out), and days passing. The
//! operations budget varies, so a pass is cut and counts ahead.
//!
//! The judge sees only the disk and Hearth. After every step of the
//! engine, the contents gone from the device (the local side) and from
//! Hearth's current files (the remote side) in that step are a mount's
//! removals or overwrites on that side (contents are unique, so a move
//! or a conflict copy, which keeps the content, is not one). Between two
//! answers taken for a mount and side, those never exceed the line: the
//! absolute threshold (6 in these runs, for small mounts), or a quarter
//! of the mount's files then (every path of it on either side) and what
//! this window
//! already took from it, plus, right after an answer, the number that
//! answer showed. And no question is asked again and again: answered
//! each time, the questions end.

use proptest::prelude::*;

use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::env::Clock;
use crate::ids::MountId;
use crate::names::LocalPath;
use crate::observe::MassChangeView;
use crate::testkit::Fault;
use crate::tree::Side;

const HOUR: i64 = 3_600_000_000_000;
/// Home's files: over four times the absolute threshold, so that the
/// quarter of the mount is the line there.
const HOME_FILES: usize = 48;
/// The share's files: under four times it, so that the threshold is.
const TEAM_FILES: usize = 12;
/// The absolute threshold of these runs (`Config::mass_change_count`),
/// lower than the recommended 50 so that a run of small mounts crosses
/// both lines in few steps; the rule is the same.
const ABSOLUTE: usize = 6;

/// One act of the person, another device, or the passing of time.
#[derive(Clone, Debug)]
enum Act {
    /// The web removes `k` files of a mount (true: the share).
    WebRemove(bool, usize),
    /// The web replaces `k` files of a mount with new contents.
    WebReplace(bool, usize),
    /// The web puts back up to `k` files it removed.
    WebRestore(usize),
    /// The web moves `k` files from one mount into the other (true: into
    /// the share).
    WebMove(bool, usize),
    /// The person removes `k` files of a mount on the device.
    LocalRemove(bool, usize),
    /// The person edits `k` files of a mount on the device.
    LocalEdit(bool, usize),
    /// The engine takes up to `n` steps.
    Steps(usize),
    /// The engine runs to rest or to a question.
    Settle,
    /// The person answers the question standing, if any.
    Answer,
    /// The engine is stopped and started again.
    Restart,
    /// Hearth is not reached for the next `n` requests, `h` hours pass.
    Unreached(usize, i64),
    /// `d` days pass, the engine running.
    Days(i64),
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        4 => (any::<bool>(), 1..28usize).prop_map(|(t, k)| Act::WebRemove(t, k)),
        2 => (any::<bool>(), 1..20usize).prop_map(|(t, k)| Act::WebReplace(t, k)),
        1 => (1..20usize).prop_map(Act::WebRestore),
        1 => (any::<bool>(), 1..24usize).prop_map(|(t, k)| Act::WebMove(t, k)),
        2 => (any::<bool>(), 1..24usize).prop_map(|(t, k)| Act::LocalRemove(t, k)),
        1 => (any::<bool>(), 1..20usize).prop_map(|(t, k)| Act::LocalEdit(t, k)),
        2 => (1..30usize).prop_map(Act::Steps),
        3 => Just(Act::Settle),
        3 => Just(Act::Answer),
        1 => Just(Act::Restart),
        1 => (1..40usize, 1..20i64).prop_map(|(n, h)| Act::Unreached(n, h)),
        1 => (1..3i64).prop_map(Act::Days),
    ]
}

/// The window of one mount and side since its last answer taken.
#[derive(Default)]
struct Window {
    /// The files (by the path they had) whose content the engine took
    /// from the mount on that side: R1 counts files, so one overwritten
    /// twice is one.
    used: BTreeSet<String>,
    /// What the answer that opened the window showed.
    allow: usize,
    /// When the engine last took something here (the judge's quiet day).
    last_ns: i64,
}

/// The judge: the windows, by (in the share, side), and the paths of
/// each mount at the engine's last rest.
#[derive(Default)]
struct Judge {
    windows: BTreeMap<(bool, Side), Window>,
    rested: BTreeSet<String>,
    /// The paths when the engine began its present run: what it plans in
    /// that run is planned against at least these (R1's "when the plan is
    /// made"); what it carries out in the run, on either side, does not
    /// shrink the line of the plan already made.
    run_start: BTreeSet<String>,
    /// The contents the web moved from one mount into the other since
    /// the engine's last rest: until the engine has followed the move,
    /// the path the judge sees does not say which mount takes one of them
    /// if it is removed meanwhile, so such a file is not judged (moves are
    /// not counted; its removal is judged once it rests in its mount).
    moved: BTreeSet<Vec<u8>>,
    /// The paths those files had (the same on the device until it follows
    /// the move), each with the path it was moved to: what leaves such a
    /// path, the device's own older content included, is not judged
    /// either; and in the line such a file is not in the mount it went to
    /// until the engine rests (the lead's ruling of 2026-12-05 on the
    /// eighth review's F1: out of the line of the mount it left once the
    /// move is heard, and not in the line of the mount it went to until
    /// the move is followed).
    moved_to: BTreeMap<String, String>,
}

/// The contents of a side, each with the path it is at.
fn contents(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<Vec<u8>, String> {
    files.iter().map(|(p, c)| (c.clone(), p.clone())).collect()
}

/// The paths on the device or on Hearth, conflict copies included: a
/// conflict copy uploaded is a file of the synced tree (R1's line counts
/// it; a shrunk case of the property, where five copies of files edited on
/// both sides raised the engine's line from 48 to 53).
fn paths_of(
    dev: &BTreeMap<String, Vec<u8>>,
    hearth: &BTreeMap<String, Vec<u8>>,
) -> BTreeSet<String> {
    dev.keys().chain(hearth.keys()).cloned().collect()
}

impl Judge {
    /// The engine is at rest (`idle`) or asks. At rest it has followed
    /// every change: the paths of each mount now are the synced tree's
    /// from here on. A question stops it before it follows them: what was
    /// removed on both sides meanwhile is still in its synced tree, so the
    /// paths now are added to those kept, and the web's moves stay
    /// unjudged.
    fn rest(&mut self, w: &World, idle: bool) {
        let (dev, hearth) = (w.fs.user_files(), w.remote.files());
        let now = paths_of(&dev, &hearth);
        if idle {
            self.rested = now;
            self.moved.clear();
            self.moved_to.clear();
        } else {
            self.rested.extend(now);
        }
    }

    /// The files of a mount as the synced tree has them, seen from
    /// outside: every path of it on either side now, and every one it had
    /// at the engine's last rest (a file removed on both sides by the
    /// person and the web is still one of the synced tree until the
    /// engine plans it: R1's "when the plan is made").
    fn tree(
        &self,
        dev: &BTreeMap<String, Vec<u8>>,
        hearth: &BTreeMap<String, Vec<u8>>,
        team: bool,
    ) -> BTreeSet<String> {
        let prefix = if team { "Team/" } else { "d/" };
        // Where a moved file went is no file of that mount's line until
        // the device has followed the move (holds it there); where it came
        // from is kept (the engine leaves it out once it hears of the
        // move: the judge is the more lenient there, never the stricter).
        let moved: BTreeSet<&String> = self
            .moved_to
            .values()
            .filter(|p| !dev.contains_key(*p))
            .collect();
        paths_of(dev, hearth)
            .into_iter()
            .chain(self.rested.iter().cloned())
            .chain(self.run_start.iter().cloned())
            .filter(|p| p.starts_with(prefix) && !moved.contains(p))
            .collect()
    }

    /// One step of the engine, judged.
    fn step(
        &mut self,
        w: &mut World,
        e: &mut Engine<MemStore>,
    ) -> Result<StepOutcome, TestCaseError> {
        self.quiet_days(w.clock.now_ns());
        let dev_files = w.fs.user_files();
        let hearth_files = w.remote.files();
        let dev = contents(&dev_files);
        let hearth = contents(&hearth_files);
        let out = e.step(&mut w.env()).expect("no store failure");
        let dev_after = contents(&w.fs.user_files());
        let hearth_after = contents(&w.remote.files());
        let now = w.clock.now_ns();
        for (side, before, after) in [
            (Side::Local, &dev, &dev_after),
            (Side::Remote, &hearth, &hearth_after),
        ] {
            for (c, path) in before {
                if after.contains_key(c)
                    || path.contains(" (conflict ")
                    || self.moved.contains(c)
                    || self.moved_to.contains_key(path)
                {
                    continue;
                }
                let team = path.starts_with("Team/");
                let tree = self.tree(&dev_files, &hearth_files, team);
                let win = self.windows.entry((team, side)).or_default();
                let left = win.used.iter().filter(|p| !tree.contains(*p)).count();
                let line = tree.len() + left;
                let allowed = win.allow + ABSOLUTE.max(line / 4);
                // A file taken again in the window (replaced, then
                // removed) is the same file (R1 counts files): judged when
                // first taken, against the line then.
                let first = win.used.insert(path.clone());
                win.last_ns = now;
                prop_assert!(
                    !first || win.used.len() <= allowed,
                    "R1: {} taken from {} on the {side:?} side since the last answer, line {line} (allowed {allowed}); the engine's counts {:?}",
                    win.used.len(),
                    if team { "the share" } else { "home" },
                    crate::store::Store::mass_counts(e.store()),
                );
            }
        }
        Ok(out)
    }

    /// The person's answer to `v` opens new windows for what it names.
    /// What the last answer there approved and is not yet carried out is
    /// carried into the new window (an approval runs until its changes
    /// are carried out, also across a later answer).
    fn answered(&mut self, v: &MassChangeView, now: i64) {
        for i in &v.items {
            let team = i.mount == MountId("team:1".into());
            let win = self.windows.entry((team, i.side)).or_default();
            let carried = win.allow.saturating_sub(win.used.len());
            win.used.clear();
            // The answered count's quiet day starts at the answer.
            win.last_ns = now;
            win.allow = usize::try_from(i.count)
                .unwrap_or(usize::MAX)
                .saturating_add(carried);
        }
    }

    /// The engine's count ends after a quiet day (R1): so does the window.
    fn quiet_days(&mut self, now: i64) {
        for win in self.windows.values_mut() {
            if !win.used.is_empty() && now - win.last_ns >= 24 * HOUR {
                *win = Window::default();
            }
        }
    }
}

/// Runs, judged, until rest, a question, or `limit` steps. A wake within
/// the hour is waited for, as a host sleeps until it, while work follows
/// it; a timer that brings no work three times in a row is rest.
fn drive(
    judge: &mut Judge,
    w: &mut World,
    e: &mut Engine<MemStore>,
    limit: usize,
) -> Result<Option<MassChangeView>, TestCaseError> {
    judge.run_start = paths_of(&w.fs.user_files(), &w.remote.files());
    let mut idle_wakes = 0;
    for _ in 0..limit {
        match judge.step(w, e)? {
            StepOutcome::Worked => idle_wakes = 0,
            StepOutcome::Paused(PauseReason::MassChange(v)) => {
                // A question never names more files than its line: the
                // files that stay and the count's own that left.
                for i in &v.items {
                    prop_assert!(
                        i.count <= i.total,
                        "a question names {} files against a line of {}: {v:?}",
                        i.count,
                        i.total
                    );
                }
                judge.rest(w, false);
                return Ok(Some(v));
            }
            StepOutcome::Paused(other) => {
                prop_assert!(false, "paused for {other:?}");
            }
            StepOutcome::Idle { wake_at } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                idle_wakes += 1;
                if idle_wakes > 3 {
                    judge.rest(w, true);
                    return Ok(None);
                }
                if let Some(t) = wake_at
                    && t > w.clock.now_ns()
                    && t - w.clock.now_ns() <= HOUR
                {
                    w.clock.set(t);
                }
            }
        }
    }
    Ok(None)
}

/// The files of a mount on one side: their paths.
fn paths_in(files: &BTreeMap<String, Vec<u8>>, team: bool) -> Vec<String> {
    let prefix = if team { "Team/" } else { "d/" };
    files
        .keys()
        .filter(|p| p.starts_with(prefix) && !p.contains(" (conflict "))
        .cloned()
        .collect()
}

/// `k` of `from`, chosen by `x`.
fn pick(from: Vec<String>, k: usize, x: &mut u64) -> Vec<String> {
    let mut from = from;
    let mut out = Vec::new();
    while out.len() < k && !from.is_empty() {
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        let i = usize::try_from(*x % from.len() as u64).expect("small");
        out.push(from.swap_remove(i));
    }
    out
}

fn parts(p: &str) -> Vec<&str> {
    p.split('/').collect()
}

/// The synced world every case starts from: built once per thread (a
/// first sync of the two mounts), and copied for each case.
struct Template {
    fs: crate::testkit::FakeFs,
    remote: crate::testkit::FakeRemote,
    store: MemStore,
    now_ns: i64,
    monotonic_ns: u64,
}

thread_local! {
    static TEMPLATE: std::cell::OnceCell<Template> = const { std::cell::OnceCell::new() };
}

fn template() -> Template {
    // Built without the durability witness: a witness is shared by every
    // copy of the store that carries it, so each case's copy gets its own
    // (`from_template`). Shared, one case's batches not yet durable were
    // judged in the next case's calls.
    let rules = VolumeRules::LINUX;
    let mut w = World::new(1, rules);
    let mut e = Engine::new(MemStore::new(), World::config(rules)).expect("valid settings");
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    for i in 0..HOME_FILES {
        w.remote
            .client_write(&["d", &format!("h{i:03}.txt")], format!("h {i}").as_bytes());
    }
    for i in 0..TEAM_FILES {
        w.remote.client_write(
            &["Team", &format!("t{i:03}.txt")],
            format!("t {i}").as_bytes(),
        );
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    Template {
        fs: w.fs.clone(),
        remote: (*w.remote).clone(),
        store: e.into_store(),
        now_ns: w.clock.now_ns(),
        monotonic_ns: w.clock.monotonic_ns(),
    }
}

/// A world and its store copied from the template, with this case's
/// seed: the same disk, Hearth, state and clock (wall and elapsed).
fn from_template(seed: u64) -> (World, MemStore) {
    TEMPLATE.with(|t| {
        let t = t.get_or_init(template);
        let mut w = World::new(seed, VolumeRules::LINUX);
        w.fs = t.fs.clone();
        w.remote = crate::testkit::Watched::new(t.remote.clone());
        let back = i64::try_from(t.monotonic_ns).unwrap_or(i64::MAX);
        w.clock = crate::testkit::FakeClock::at(t.now_ns.saturating_sub(back));
        w.clock.advance(back);
        let mut store = t.store.clone();
        watch_durability(&mut w, &mut store);
        (w, store)
    })
}

/// One random run, judged.
// One scenario in one place: the world, the acts and the judge.
#[allow(clippy::too_many_lines)]
fn r1_case(
    seed: u64,
    budget: usize,
    acts: &[Act],
    answer_at_end: bool,
) -> Result<(), TestCaseError> {
    let (mut w, store) = from_template(seed);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.max_ops_in_flight = budget;
    cfg.mass_change_count = ABSOLUTE as u64;
    let mut e = Engine::new(store, cfg.clone()).expect("valid settings");
    let mut fresh = 0u64;
    let mut next = |tag: &str| {
        fresh += 1;
        format!("{tag} {fresh}").into_bytes()
    };
    let mut rng = seed | 1;
    let mut judge = Judge::default();
    judge.rest(&w, true);
    let mut asked: Option<MassChangeView> = None;
    let mut trashed = Vec::new();
    for next_act in acts {
        match next_act {
            Act::WebRemove(team, k) => {
                for p in pick(paths_in(&w.remote.files(), *team), *k, &mut rng) {
                    if let Some(id) = w.remote.id_at(&parts(&p)) {
                        trashed.push(id);
                    }
                    w.remote.client_delete(&parts(&p));
                }
                e.notify(Event::RemoteHint);
            }
            Act::WebReplace(team, k) => {
                for p in pick(paths_in(&w.remote.files(), *team), *k, &mut rng) {
                    w.remote.client_write(&parts(&p), &next("web"));
                }
                e.notify(Event::RemoteHint);
            }
            Act::WebRestore(k) => {
                for _ in 0..*k {
                    let Some(id) = trashed.pop() else { break };
                    w.remote.client_restore(&id);
                }
                e.notify(Event::RemoteHint);
            }
            Act::WebMove(into_team, k) => {
                for p in pick(paths_in(&w.remote.files(), !*into_team), *k, &mut rng) {
                    if let Some(c) = w.remote.read_path(&parts(&p)) {
                        judge.moved.insert(c);
                    }
                    let name = p.rsplit('/').next().expect("a name").to_owned();
                    let to = if *into_team { "Team" } else { "d" };
                    judge.moved_to.insert(p.clone(), format!("{to}/{name}"));
                    w.remote.client_move(&parts(&p), &[to, name.as_str()]);
                }
                e.notify(Event::RemoteHint);
            }
            Act::LocalRemove(team, k) => {
                for p in pick(paths_in(&w.fs.user_files(), *team), *k, &mut rng) {
                    w.fs.remove(&parts(&p));
                }
                e.notify(Event::FolderChanged(LocalPath::from_strs(&[if *team {
                    "Team"
                } else {
                    "d"
                }])));
            }
            Act::LocalEdit(team, k) => {
                for p in pick(paths_in(&w.fs.user_files(), *team), *k, &mut rng) {
                    w.fs.write(&parts(&p), &next("dev"));
                }
                e.notify(Event::FolderChanged(LocalPath::from_strs(&[if *team {
                    "Team"
                } else {
                    "d"
                }])));
            }
            Act::Steps(n) => {
                if asked.is_none() {
                    asked = drive(&mut judge, &mut w, &mut e, *n)?;
                }
            }
            Act::Settle => {
                if asked.is_none() {
                    asked = drive(&mut judge, &mut w, &mut e, BOUND)?;
                }
            }
            Act::Answer => {
                if let Some(v) = asked.take() {
                    e.approve_mass_change(v.token);
                    judge.answered(&v, w.clock.now_ns());
                }
            }
            Act::Restart => {
                e = Engine::new(e.into_store(), cfg.clone()).expect("ok");
                asked = None;
            }
            Act::Unreached(n, h) => {
                for _ in 0..*n {
                    w.remote.faults.push_back(Fault::LostBefore);
                }
                if asked.is_none() {
                    asked = drive(&mut judge, &mut w, &mut e, BOUND)?;
                }
                w.clock.advance(h * HOUR);
                w.remote.faults.clear();
            }
            Act::Days(d) => {
                if asked.is_none() {
                    asked = drive(&mut judge, &mut w, &mut e, BOUND)?;
                }
                w.clock.advance(d * 24 * HOUR + HOUR);
                // A count whose question stands keeps no reading and does
                // not run out (point 6): nor does its window.
                if asked.is_none() {
                    judge.quiet_days(w.clock.now_ns());
                }
                if asked.is_none() {
                    asked = drive(&mut judge, &mut w, &mut e, BOUND)?;
                }
            }
        }
    }
    if asked.is_none() {
        asked = drive(&mut judge, &mut w, &mut e, BOUND)?;
    }
    if answer_at_end {
        // Answered each time, the questions end: none is asked again and
        // again for the same plan.
        let mut questions = 0;
        while let Some(v) = asked.take() {
            questions += 1;
            prop_assert!(questions <= 12, "asked without end: {v:?}");
            e.approve_mass_change(v.token);
            judge.answered(&v, w.clock.now_ns());
            asked = drive(&mut judge, &mut w, &mut e, BOUND)?;
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        .. ProptestConfig::default()
    })]

    /// Between two answers taken for a mount and side, no more than the
    /// line is removed or overwritten there without a question, and no
    /// question is asked again and again (R1, 3.11).
    #[test]
    fn r1_never_more_than_the_line_between_two_answers(
        seed in any::<u64>(),
        budget in prop_oneof![Just(1000usize), Just(8), Just(3)],
        acts in proptest::collection::vec(act(), 1..14),
        answer_at_end in any::<bool>(),
    ) {
        r1_case(seed, budget, &acts, answer_at_end)?;
    }
}

/// Shrunk cases of the property, kept as named tests (AGENTS.md). This
/// one was the judge's: a day passed while Hearth was not reached, the
/// engine's count ended by its quiet day (R1), and the judge's window did
/// not; the judge now reads the quiet day at every step.
#[test]
fn regression_r1_a_replace_after_files_moved_out_of_home() {
    let acts = [
        Act::WebRemove(false, 1),
        Act::Settle,
        Act::WebMove(true, 21),
        Act::Unreached(1, 15),
        Act::WebReplace(false, 6),
    ];
    if let Err(e) = r1_case(0, 1000, &acts, false) {
        panic!("{e}");
    }
}

/// A shrunk case of the judge's own (the engine was right): the person
/// and the web removed some of the same files, and a question of the
/// share stopped the engine before it planned them. Those files are still
/// in the synced tree when the plan is made (R1), so the judge keeps the
/// paths of its last rest at a question and replaces them only at rest.
#[test]
fn regression_r1_files_removed_on_both_sides_stay_in_the_tree_at_a_question() {
    let acts = [
        Act::WebMove(true, 10),
        Act::WebReplace(true, 3),
        Act::Unreached(1, 1),
        Act::LocalRemove(false, 16),
        Act::WebRemove(true, 5),
        Act::WebRemove(false, 15),
    ];
    if let Err(e) = r1_case(5_146_725_175_461_280_460, 1000, &acts, true) {
        panic!("{e}");
    }
}

/// A shrunk case of the property that broke the durability boundary:
/// Hearth was asked to replace a file's content while a batch it may
/// depend on was not yet durable.
#[test]
fn regression_r1_an_answer_then_hearth_not_reached_keeps_the_durability_boundary() {
    let acts = [
        Act::WebRemove(false, 1),
        Act::LocalEdit(true, 7),
        Act::Settle,
        Act::WebMove(false, 1),
        Act::Answer,
        Act::Unreached(1, 1),
    ];
    if let Err(e) = r1_case(2_171_437_048_930_165_735, 1000, &acts, false) {
        panic!("{e}");
    }
}

/// The seventh review: the property's two shrunk failures at 6f067cd
/// (head-props.log at 20,000 cases; mutlogs/M0b.log at 2,000), replayed.
#[test]
fn rc13_shrunk_the_share_a_removal_carried_out_late() {
    let acts = [
        Act::Settle,
        Act::LocalRemove(true, 1),
        Act::Unreached(2, 15),
        Act::Steps(6),
        Act::LocalRemove(true, 6),
    ];
    if let Err(e) = r1_case(0, 1000, &acts, false) {
        panic!("{e}");
    }
}

#[test]
fn rc13_shrunk_home_removals_moves_and_a_day() {
    let acts = [
        Act::WebRemove(false, 9),
        Act::WebRemove(false, 12),
        Act::Steps(12),
        Act::WebMove(true, 12),
        Act::Answer,
        Act::WebReplace(true, 2),
        Act::WebReplace(true, 5),
        Act::Days(1),
    ];
    if let Err(e) = r1_case(3_138_863_229_247_983_184, 8, &acts, true) {
        panic!("{e}");
    }
}

/// A shrunk case of the property, found while the count learnt to know a
/// file by its place (the seventh review's F3): files of home removed on
/// the web and put back from its trash came back as new nodes and synced
/// files, and were still counted in the line as the count's items that
/// left, so a line too high let 15 of 59 go with no question. A file put
/// back at its place is not also an item that left.
#[test]
fn regression_r1_files_put_back_are_not_also_counted_as_left() {
    let acts = [
        Act::WebMove(false, 11),
        Act::WebRemove(false, 15),
        Act::Unreached(1, 1),
        Act::WebRestore(1),
        Act::WebRestore(5),
        Act::Settle,
        Act::WebRemove(false, 4),
    ];
    if let Err(e) = r1_case(7_195_911_704_623_183_254, 1000, &acts, false) {
        panic!("{e}");
    }
}

/// A shrunk case of the property at 20,000 cases, the judge's: a day
/// passed while a question stood, and the judge ended its window, though
/// a count whose question stands does not run out (point 6), and the
/// first answer's approvals were still being carried out.
#[test]
fn regression_r1_a_question_standing_through_a_day_keeps_its_window() {
    let acts = [
        Act::WebRemove(false, 16),
        Act::WebRemove(false, 13),
        Act::Unreached(1, 1),
        Act::Answer,
        Act::WebRemove(false, 7),
        Act::Days(1),
    ];
    if let Err(e) = r1_case(159_975_249_170_455_824, 3, &acts, true) {
        panic!("{e}");
    }
}

/// A shrunk case of the property at 20,000 cases, the judge's: files
/// edited on both sides became conflict copies uploaded into home, files
/// of its synced tree, which the judge's line left out.
#[test]
fn regression_r1_conflict_copies_are_files_of_the_line() {
    let acts = [
        Act::WebReplace(false, 10),
        Act::WebReplace(true, 12),
        Act::WebReplace(true, 12),
        Act::LocalRemove(false, 1),
        Act::Steps(12),
        Act::Answer,
        Act::LocalEdit(false, 17),
    ];
    if let Err(e) = r1_case(2_100_542_373_429_119_224, 1000, &acts, false) {
        panic!("{e}");
    }
}

/// The eighth review's shrunk case at 20,000 cases (review-core14
/// head-props.log): three files of the share moved into home on the web
/// and removed there, still under the share's path on the device, were in
/// home's line (57) by the mount the move was heard in; by the lead's
/// ruling a file counts where its synced base is, and such a file is in
/// no line until the move is followed (54).
#[test]
fn rc14_shrunk_home_local_removals_web_moves_replaces_and_removals() {
    let acts = [
        Act::LocalRemove(false, 13),
        Act::WebMove(false, 9),
        Act::WebReplace(true, 3),
        Act::Steps(6),
        Act::LocalRemove(true, 12),
        Act::WebRemove(false, 17),
        Act::WebRemove(true, 3),
        Act::WebReplace(false, 7),
    ];
    if let Err(e) = r1_case(2_794_486_400_655_405_524, 1000, &acts, false) {
        panic!("{e}");
    }
}

/// A shrunk case of the property at 20,000 cases, the judge's: a file of
/// home replaced and later removed is one file taken (R1 counts files);
/// the judge took its second change for a new file and judged it against
/// the line after fourteen files had moved out of home.
#[test]
fn regression_r1_a_file_taken_twice_is_judged_once() {
    let acts = [
        Act::LocalRemove(false, 20),
        Act::WebReplace(false, 15),
        Act::Unreached(1, 1),
        Act::WebRemove(false, 10),
        Act::Answer,
        Act::WebMove(true, 14),
    ];
    if let Err(e) = r1_case(9_972_911_822_411_076_416, 3, &acts, false) {
        panic!("{e}");
    }
}

/// Two shrunk cases of the property at 20,000 cases after the line came
/// to count files by their base (the lead's ruling on the eighth review's
/// F1), both the judge's: a file moved into a mount and followed by the
/// device is that mount's, and the judge left it out until the engine
/// rested.
#[test]
fn regression_r1_a_moved_file_followed_is_the_mount_it_went_to() {
    let cases: [(u64, usize, Vec<Act>); 2] = [
        (
            7_618_142_318_971_025_517,
            8,
            vec![
                Act::WebRemove(false, 5),
                Act::LocalRemove(false, 5),
                Act::WebReplace(false, 9),
                Act::WebMove(true, 22),
            ],
        ),
        (
            7_818_211_565_797_431_998,
            1000,
            vec![
                Act::WebReplace(false, 8),
                Act::WebMove(false, 12),
                Act::LocalEdit(false, 6),
                Act::LocalRemove(false, 9),
            ],
        ),
    ];
    for (seed, budget, acts) in cases {
        if let Err(e) = r1_case(seed, budget, &acts, false) {
            panic!("seed {seed}: {e}");
        }
    }
}
