//! One device, nobody else: whatever the person does and whichever answers
//! are lost, Hearth and the disk end as the person left the disk. The
//! person's acts come in bursts, as in the soak: files written and written
//! again, folders renamed and swapped, a folder removed with everything in
//! it, with the engine at any point between (E116 and what is near it).
//!
//! `ONE_DEVICE_FIRST` and `ONE_DEVICE_COUNT` choose the seeds; the first
//! failures are made short and printed.

// `w` the world, `e` the engine, `t` the person's tree, `c` a case, `r` the
// random numbers, throughout.
#![allow(clippy::many_single_char_names, clippy::similar_names)]

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock as _;
use crate::names::LocalPath;
use crate::remote::BatchLimits;
use crate::store::Store as _;
use crate::testkit::{Fault, SeededRandom};

type Path = Vec<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    Write(Path),
    Mkdir(Path),
    Rename(Path, Path),
    Swap(Path, Path),
    Remove(Path),
    /// The watcher tells what was done since it last told.
    Tell,
    Overflow,
    Steps(usize),
    /// So many requests take effect and their answers are lost, then so
    /// many never arrive.
    Cut(usize, usize),
    Hint,
    Restart,
    /// The engine is killed inside a step: it runs until the store has
    /// taken so many more writes, the next one fails, and a new engine
    /// starts on what the store holds. What Hearth was asked in that step
    /// was done, and nothing recorded it.
    Kill(usize),
    /// The next whole file sent reaches Hearth, which carries it out only
    /// at `Arrive` (at the end, without one).
    Late,
    Arrive,
    /// The engine runs until so many seconds after the answer was lost, or
    /// after the start since; then as `Arrive`.
    ArriveAfter(i64),
}

/// The person's tree: a folder is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tree(BTreeMap<Path, Option<Vec<u8>>>);

fn below(p: &[String], top: &[String]) -> bool {
    p.len() > top.len() && p[..top.len()] == *top
}

impl Tree {
    fn folder(&self, p: &[String]) -> bool {
        p.is_empty() || matches!(self.0.get(p), Some(None))
    }

    fn free(&self, p: &[String]) -> bool {
        !p.is_empty() && !self.0.contains_key(p) && self.folder(&p[..p.len() - 1])
    }

    fn take(&mut self, top: &[String]) -> Vec<(Path, Option<Vec<u8>>)> {
        let keys: Vec<Path> = self
            .0
            .keys()
            .filter(|k| k.as_slice() == top || below(k, top))
            .cloned()
            .collect();
        keys.into_iter()
            .map(|k| {
                let v = self.0.remove(&k).expect("there");
                (k[top.len()..].to_vec(), v)
            })
            .collect()
    }

    fn put(&mut self, top: &[String], items: Vec<(Path, Option<Vec<u8>>)>) {
        for (rest, v) in items {
            let mut p = top.to_vec();
            p.extend(rest);
            self.0.insert(p, v);
        }
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        self.0
            .iter()
            .filter_map(|(k, v)| v.clone().map(|v| (k.join("/"), v)))
            .collect()
    }

    fn folders(&self) -> BTreeSet<String> {
        self.0
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k.join("/"))
            .collect()
    }

    /// Whether the act can be done here; then it is.
    fn apply(&mut self, a: &Act, content: &[u8]) -> bool {
        match a {
            Act::Write(p) => {
                if !(self.free(p) || matches!(self.0.get(p), Some(Some(_)))) {
                    return false;
                }
                self.0.insert(p.clone(), Some(content.to_vec()));
            }
            Act::Mkdir(p) => {
                if !self.free(p) {
                    return false;
                }
                self.0.insert(p.clone(), None);
            }
            Act::Rename(a, b) => {
                if !self.0.contains_key(a) || !self.free(b) || below(b, a) {
                    return false;
                }
                let items = self.take(a);
                self.put(b, items);
            }
            Act::Swap(a, b) => {
                if a == b
                    || !self.0.contains_key(a)
                    || !self.0.contains_key(b)
                    || below(a, b)
                    || below(b, a)
                {
                    return false;
                }
                let (x, y) = (self.take(a), self.take(b));
                self.put(b, x);
                self.put(a, y);
            }
            Act::Remove(p) => {
                if !self.0.contains_key(p) {
                    return false;
                }
                self.take(p);
            }
            _ => {}
        }
        true
    }
}

fn refs(p: &[String]) -> Vec<&str> {
    p.iter().map(String::as_str).collect()
}

#[derive(Debug)]
struct Case {
    batches: bool,
    /// Files of more than 8 bytes go by an upload session, in pieces of 4.
    large: bool,
    full_scan_confirms: bool,
    acts: Vec<Act>,
}

fn pick(r: &mut SeededRandom, n: usize) -> usize {
    use crate::env::Scheduler as _;
    r.pick(n)
}

fn some_path(r: &mut SeededRandom, t: &Tree, folder: Option<bool>) -> Option<Path> {
    let all: Vec<&Path> =
        t.0.iter()
            .filter(|(_, v)| folder.is_none_or(|f| f == v.is_none()))
            .map(|(k, _)| k)
            .collect();
    (!all.is_empty()).then(|| all[pick(r, all.len())].clone())
}

fn new_path(r: &mut SeededRandom, t: &Tree, folder: bool) -> Option<Path> {
    let mut p = some_path(r, t, Some(true))?;
    let names: &[&str] = if folder {
        &["p", "q", "r", "sub"]
    } else {
        &["f1", "f2", "f3", "f4", "f5"]
    };
    p.push(names[pick(r, names.len())].to_owned());
    (t.free(&p) && p.len() < 5).then_some(p)
}

fn person(r: &mut SeededRandom, t: &Tree) -> Option<Act> {
    Some(match pick(r, 12) {
        0..=2 => Act::Write(new_path(r, t, false)?),
        3 | 4 => Act::Write(some_path(r, t, Some(false))?),
        5 => Act::Mkdir(new_path(r, t, true)?),
        6 | 7 => Act::Rename(some_path(r, t, Some(false))?, new_path(r, t, false)?),
        8 => Act::Rename(some_path(r, t, Some(true))?, new_path(r, t, true)?),
        9 => Act::Swap(some_path(r, t, Some(true))?, some_path(r, t, Some(true))?),
        10 => Act::Remove(some_path(r, t, Some(false))?),
        _ => Act::Remove(some_path(r, t, Some(true))?),
    })
}

fn start_tree() -> Tree {
    let mut t = Tree::default();
    for (p, folder) in [
        ("top", true),
        ("top/p", true),
        ("top/p/f1", false),
        ("top/p/sub", true),
        ("top/p/sub/f2", false),
        ("top/q", true),
        ("top/q/f3", false),
        ("k", false),
    ] {
        let path: Path = p.split('/').map(str::to_owned).collect();
        t.0.insert(path, (!folder).then(|| p.as_bytes().to_vec()));
    }
    t
}

fn case(seed: u64) -> Case {
    let mut r = SeededRandom(seed);
    let mut t = start_tree();
    let mut acts = Vec::new();
    for _ in 0..2 + pick(&mut r, 4) {
        let mut last_folder = None;
        for _ in 0..=pick(&mut r, 6) {
            if let Some(a) = person(&mut r, &t)
                && t.apply(&a, b"x")
            {
                if let Act::Write(p) = &a
                    && p.len() > 1
                {
                    last_folder = Some(p[..p.len() - 1].to_vec());
                }
                acts.push(a);
            }
        }
        // A folder written into just now goes with everything in it.
        let doomed = last_folder.filter(|_| pick(&mut r, 2) == 0);
        if doomed.is_some() && pick(&mut r, 2) == 0 {
            acts.push(Act::Tell);
            if pick(&mut r, 2) == 0 {
                acts.push(Act::Cut(pick(&mut r, 3), pick(&mut r, 8)));
            }
            acts.push(Act::Steps(pick(&mut r, 14)));
        }
        if let Some(p) = doomed {
            let a = Act::Remove(p);
            if t.apply(&a, b"x") {
                acts.push(a);
            }
        }
        match pick(&mut r, 8) {
            0 => {}
            1 => acts.push(Act::Overflow),
            _ => acts.push(Act::Tell),
        }
        match pick(&mut r, 6) {
            0..=2 => {
                acts.push(Act::Steps(pick(&mut r, 8)));
                acts.push(Act::Cut(pick(&mut r, 3), pick(&mut r, 8)));
            }
            3 => acts.push(Act::Hint),
            _ => {}
        }
        acts.push(Act::Steps(pick(&mut r, 30)));
        if pick(&mut r, 6) == 0 {
            acts.push(Act::Restart);
        }
    }
    Case {
        batches: pick(&mut r, 2) == 0,
        large: false,
        full_scan_confirms: pick(&mut r, 2) == 0,
        acts,
    }
}

/// What may come between two acts of the person: steps, answers lost, and
/// the engine killed.
fn between(r: &mut SeededRandom, acts: &mut Vec<Act>) {
    acts.push(match pick(r, 6) {
        0 => Act::Overflow,
        1 => Act::Hint,
        _ => Act::Tell,
    });
    acts.push(Act::Steps(pick(r, 12)));
    if pick(r, 4) == 0 {
        acts.push(Act::Cut(pick(r, 3), pick(r, 3)));
    }
    let late = pick(r, 4) == 0;
    if late {
        acts.push(Act::Late);
        acts.push(Act::Steps(pick(r, 12)));
    }
    if pick(r, 2) == 0 {
        acts.push(Act::Kill(pick(r, 24)));
        acts.push(Act::Steps(pick(r, 12)));
    }
    if late {
        acts.push(Act::Arrive);
    }
}

/// One file's way, as in the stage of kills: made, saved again, moved into
/// a folder deeper down, saved there, and a folder above it removed, with
/// the engine killed anywhere between.
fn one_way(seed: u64) -> Case {
    let mut r = SeededRandom(seed);
    let mut t = start_tree();
    let mut acts = Vec::new();
    let way = [
        mkdir("top/r"),
        write("top/f1"),
        write("top/f1"),
        mkdir("top/p/sub/q"),
        rename("top/f1", "top/p/sub/q/f5"),
        write("top/p/sub/q/f5"),
        rename("top/p/sub/q", "top/q/sub"),
        remove("top"),
    ];
    for a in way {
        // Not the same way each time.
        if pick(&mut r, 5) == 0 || !t.apply(&a, b"x") {
            continue;
        }
        acts.push(a);
        if pick(&mut r, 3) > 0 {
            between(&mut r, &mut acts);
        }
    }
    Case {
        batches: pick(&mut r, 2) == 0,
        large: pick(&mut r, 2) == 0,
        full_scan_confirms: pick(&mut r, 2) == 0,
        acts,
    }
}

/// `case`, with the engine killed a few times.
fn killed(seed: u64) -> Case {
    if seed.is_multiple_of(2) {
        return one_way(seed);
    }
    let mut c = case(seed);
    let mut r = SeededRandom(seed ^ 0xe152);
    for _ in 0..=pick(&mut r, 4) {
        let at = pick(&mut r, c.acts.len() + 1);
        c.acts.insert(at, Act::Kill(pick(&mut r, 24)));
    }
    c.large = pick(&mut r, 2) == 0;
    c
}

/// How long a write sent without an answer is waited for
/// (`engine/late_writes.rs`).
const WAITED_S: i64 = 60;

/// How many runs ended with something back that is known to come back
/// (`LateOnes::may_be_back`).
static KNOWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// What a run knows of the writes Hearth has still to carry out.
#[derive(Default)]
struct LateOnes {
    /// Since when the device waits for them: the lost answer, or the start
    /// after it.
    since: Option<i64>,
    /// What they make may come back (`docs/sim-findings.md`, E153): one was
    /// carried out after the wait, or made a file a second time. Where the
    /// person had edited the file, the two versions are then a conflict.
    may_be_back: bool,
}

fn waited_out(since: i64, now: i64) -> bool {
    now - since >= WAITED_S * 1_000_000_000
}

impl LateOnes {
    /// After anything the engine did.
    fn look(&mut self, w: &World, started: bool) {
        let now = w.clock.now_ns();
        // A start begins the wait anew, unless it was over before.
        let anew = self.since.is_none_or(|t| started && !waited_out(t, now));
        if w.remote.late_writes_wait() && anew {
            self.since = Some(now);
        }
    }

    /// Hearth carries them out.
    fn arrive(&mut self, w: &mut World) {
        let twice = w.remote.made_twice;
        let late = self
            .since
            .take()
            .is_some_and(|t| waited_out(t, w.clock.now_ns()));
        if w.remote.late_writes_done() > 0 {
            self.may_be_back |= late || w.remote.made_twice > twice;
        }
    }
}

fn one_step(w: &mut World, e: &mut Engine<MemStore>, at_most_ns: i64) {
    if let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("no store failure") {
        e.wait_remote(&mut w.env(), 0).expect("wait");
        if let Some(at) = wake_at
            && at > w.clock.now_ns()
            && at - w.clock.now_ns() < 600_000_000_000
        {
            w.clock
                .set(at.min(w.clock.now_ns().saturating_add(at_most_ns)));
        }
    }
}

/// Steps until a write to the store fails, the `writes`-th after this, or
/// the engine rests.
fn run_until_killed(w: &mut World, e: &mut Engine<MemStore>, writes: usize) {
    e.store_mut().fail_writes_after(Some(writes));
    for _ in 0..200 {
        match e.step(&mut w.env()) {
            Ok(StepOutcome::Worked) => {}
            Ok(_) | Err(_) => return,
        }
    }
}

fn differences(w: &World, t: &Tree) -> Option<String> {
    let mut out = Vec::new();
    for (side, files, folders) in [
        ("disk", w.fs.user_files(), w.fs.user_folders()),
        ("Hearth", w.remote.files(), w.remote.folders()),
    ] {
        let (tf, td) = (t.files(), t.folders());
        for f in files.keys().filter(|f| !tf.contains_key(*f)) {
            out.push(format!("{side}: file {f} too many"));
        }
        for (f, c) in &tf {
            match files.get(f) {
                None => out.push(format!("{side}: file {f} missing")),
                Some(x) if x != c => out.push(format!("{side}: file {f} has other content")),
                Some(_) => {}
            }
        }
        for d in folders.difference(&td) {
            out.push(format!("{side}: folder {d} too many"));
        }
        for d in td.difference(&folders) {
            out.push(format!("{side}: folder {d} missing"));
        }
    }
    (!out.is_empty()).then(|| out.join("; "))
}

/// What the engine holds and asked since `from`, for a failure's trace.
fn look(w: &World, e: &Engine<MemStore>, from: &mut usize) -> String {
    use crate::store::Store as _;
    use std::fmt::Write as _;
    let mut out = String::new();
    let asked = &w.remote.log[(*from).min(w.remote.log.len())..];
    let _ = write!(
        out,
        "asked {asked:?} (faults left {})",
        w.remote.faults.len()
    );
    *from = w.remote.log.len();
    for o in e.store().ops().expect("ops") {
        let _ = write!(
            out,
            "\n        op {} {:?}/{:?} a{} node {} to {:?}/{:?}",
            o.id.0, o.kind, o.state, o.attempt, o.node.0, o.target_parent, o.target_name
        );
    }
    for n in 1..80 {
        let Some(r) = e.store().node(crate::ids::NodeId(n)).expect("ok") else {
            continue;
        };
        let l = r.local.as_ref().map(|l| {
            format!(
                "{:?}/{} {}",
                l.parent.map(|p| p.0),
                l.name.display(),
                l.hash.is_some()
            )
        });
        let h = r.remote.as_ref().map(|x| {
            format!(
                "{:?}/{} {:?} {:?}",
                x.parent,
                x.name,
                x.etag,
                x.hash.map(|h| h.hex().chars().take(4).collect::<String>())
            )
        });
        let b = r.synced.as_ref().map(|s| {
            format!(
                "{:?}/{} {:?} {:?}",
                s.parent.map(|p| p.0),
                s.name,
                s.remote_etag,
                s.hash.map(|h| h.hex().chars().take(4).collect::<String>())
            )
        });
        let _ = write!(
            out,
            "\n        node {n}: disk {l:?} | Hearth {h:?} | base {b:?}"
        );
    }
    out
}

/// What is wrong at the end, or none.
fn run(seed: u64, c: &Case) -> Option<String> {
    run_told(seed, c, false)
}

#[allow(clippy::too_many_lines)]
fn run_told(seed: u64, c: &Case, trace: bool) -> Option<String> {
    // Where the time of landing counts, time does not leap.
    let in_seconds = c.acts.iter().any(|a| matches!(a, Act::ArriveAfter(_)));
    let leap = if in_seconds { 1_000_000_000 } else { i64::MAX };
    let mut late = LateOnes::default();
    let mut from = 0;
    let mut last = String::new();
    let mut say = |what: &str, w: &World, e: &Engine<MemStore>| {
        if trace {
            let now = look(w, e, &mut from);
            if now != last {
                println!("      {what}: {now}");
                last = now;
            }
        }
    };
    let rules = VolumeRules::LINUX;
    let mut cfg = World::config(rules);
    if c.large {
        cfg.small_file_max = 8;
        cfg.chunk_size = 4;
    }
    let (mut w, e) = setup(seed, rules);
    let mut e = Engine::new(e.into_store(), cfg.clone()).expect("valid settings");
    if c.batches {
        w.remote.limits.batch = Some(BatchLimits {
            files_max: 16,
            bytes_max: 1 << 20,
        });
    }
    let mut t = start_tree();
    for (p, v) in &t.0 {
        match v {
            None => w.fs.mkdir_all(&refs(p)),
            Some(b) => w.fs.write(&refs(p), b),
        }
    }
    if c.full_scan_confirms {
        e.notify(Event::OnlyAFullScanConfirms);
    }
    settle(&mut w, &mut e);
    if let Some(d) = differences(&w, &t) {
        return Some(format!("at the start: {d}"));
    }
    let mut told: BTreeSet<Path> = BTreeSet::new();
    say("start", &w, &e);
    for (i, a) in c.acts.iter().enumerate() {
        if trace {
            println!("    ACT {a:?}");
        }
        let content = format!("content {i}").into_bytes();
        if !t.apply(a, &content) {
            continue;
        }
        let mut seen = |p: &Path| {
            told.insert(p[..p.len() - 1].to_vec());
        };
        match a {
            Act::Write(p) => {
                seen(p);
                w.fs.write(&refs(p), &content);
            }
            Act::Mkdir(p) => {
                seen(p);
                w.fs.mkdir_all(&refs(p));
            }
            Act::Rename(x, y) => {
                seen(x);
                seen(y);
                w.fs.rename(&refs(x), &refs(y));
            }
            Act::Swap(x, y) => {
                seen(x);
                seen(y);
                w.fs.rename(&refs(x), &["between"]);
                w.fs.rename(&refs(y), &refs(x));
                w.fs.rename(&["between"], &refs(y));
            }
            Act::Remove(p) => {
                seen(p);
                w.fs.remove(&refs(p));
            }
            Act::Tell => {
                for p in std::mem::take(&mut told) {
                    e.notify(Event::FolderChanged(LocalPath::from_strs(&refs(&p))));
                }
            }
            Act::Overflow => {
                told.clear();
                e.notify(Event::WatcherOverflow);
            }
            Act::Steps(n) => {
                for _ in 0..*n {
                    one_step(&mut w, &mut e, leap);
                    late.look(&w, false);
                    say("step", &w, &e);
                }
            }
            Act::Cut(after, before) => {
                w.remote
                    .faults
                    .extend((0..*after).map(|_| Fault::LostAfter));
                w.remote
                    .faults
                    .extend((0..*before).map(|_| Fault::LostBefore));
            }
            Act::Late => w.remote.faults.push_back(Fault::DoneLater),
            Act::Arrive => late.arrive(&mut w),
            Act::ArriveAfter(s) => {
                if let Some(at) = late.since.map(|t| t + s * 1_000_000_000) {
                    for _ in 0..3_000 {
                        let left = at - w.clock.now_ns();
                        if left <= 0 {
                            break;
                        }
                        one_step(&mut w, &mut e, leap.min(left));
                        say("step", &w, &e);
                    }
                    w.clock.set(at.max(w.clock.now_ns()));
                }
                late.arrive(&mut w);
            }
            Act::Hint => e.notify(Event::RemoteHint),
            Act::Restart | Act::Kill(_) => {
                if let Act::Kill(writes) = a {
                    run_until_killed(&mut w, &mut e, *writes);
                }
                let mut store = e.into_store();
                store.fail_writes_after(None);
                e = Engine::new(store, cfg.clone()).expect("valid settings");
                if c.full_scan_confirms {
                    e.notify(Event::OnlyAFullScanConfirms);
                }
                late.look(&w, true);
            }
        }
    }
    late.arrive(&mut w);
    for _ in 0..2 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        if trace {
            for _ in 0..120 {
                one_step(&mut w, &mut e, leap);
                say("rest", &w, &e);
            }
        }
        let mut end = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        if matches!(end, Settled::Unbounded) {
            // An upload given up is stepped at once, again and again, while
            // the feed it waits for waits for its own retry, and here time
            // stands still while the engine works. So let it pass.
            for _ in 0..1_000 {
                w.clock.set(w.clock.now_ns() + 1_000_000_000);
                one_step(&mut w, &mut e, leap);
            }
            end = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        }
        match end {
            Settled::Idle { .. } => {}
            other => return Some(format!("did not settle: {other:?}")),
        }
    }
    let why = differences(&w, &t)?;
    if late.may_be_back && only_back(&why) {
        KNOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return None;
    }
    Some(why)
}

/// Whether nothing else is wrong than what may come back.
fn only_back(why: &str) -> bool {
    let conflict = why.contains("(conflict ");
    why.split("; ")
        .all(|d| d.ends_with(" too many") || (conflict && d.ends_with(" has other content")))
}

fn outcome(seed: u64, c: &Case) -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(seed, c))).unwrap_or_else(|p| {
        let text = p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        Some(format!(
            "panic: {}",
            text.chars().take(300).collect::<String>()
        ))
    })
}

/// Failures of one kind, for the shortening to stay with it.
fn kind_of(why: &str) -> &'static str {
    let folder = why.contains(": folder ");
    if why.starts_with("panic") {
        "panic"
    } else if why.contains("(swap ") {
        "a swap's name left"
    } else if why.contains("(conflict ") {
        "a conflict copy"
    } else if why.contains(" missing") {
        "something missing"
    } else if why.contains(": file ") {
        if folder {
            "a removed file back, with its folder"
        } else {
            "a removed file back"
        }
    } else if folder {
        "an empty folder back"
    } else {
        "other"
    }
}

/// The acts still needed for a failure.
fn shorten(seed: u64, mut c: Case) -> Case {
    let wanted = outcome(seed, &c).map(|w| kind_of(&w));
    let mut again = true;
    while again {
        again = false;
        let mut i = c.acts.len();
        while i > 0 {
            i -= 1;
            let gone = c.acts.remove(i);
            if outcome(seed, &c).map(|w| kind_of(&w)) == wanted {
                again = true;
            } else {
                c.acts.insert(i, gone);
            }
        }
        for i in 0..c.acts.len() {
            loop {
                let less = match &c.acts[i] {
                    Act::Steps(n) if *n > 0 => Act::Steps(n - 1),
                    Act::Kill(n) if *n > 0 => Act::Kill(n - 1),
                    Act::Cut(a, b) if *b > 0 => Act::Cut(*a, b - 1),
                    Act::Cut(a, b) if *a > 0 => Act::Cut(a - 1, *b),
                    _ => break,
                };
                let was = std::mem::replace(&mut c.acts[i], less);
                if outcome(seed, &c).map(|w| kind_of(&w)) != wanted {
                    c.acts[i] = was;
                    break;
                }
                again = true;
            }
        }
    }
    c
}

/// Every way of an upload that the person goes on from: a new file or new
/// content, small or by a session, alone or in a group; its answer heard, lost, never sent or
/// the request carried out only later; the engine killed at each write to
/// its store or stepped on; the feed read before the person's next act or
/// not; that act; and when the late request is carried out: so many steps
/// after the act, or so many seconds after the answer was lost (after the
/// start, where the engine was killed), within the wait and after it.
#[test]
#[ignore = "thousands of runs; run by name"]
fn every_way_of_an_unanswered_upload() {
    let firsts = [("new", "top/p/f4"), ("content", "top/p/f1")];
    let mut cells: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut shown = BTreeSet::new();
    let landings = [
        (0, None),
        (2, None),
        (4, None),
        (8, None),
        (16, None),
        (30, None),
        (0, Some(10)),
        (0, Some(30)),
        (0, Some(58)),
        (0, Some(70)),
        (0, Some(200)),
    ];
    for n in 0..2 * 7 * (3 + landings.len()) * 2 * 21 * 2 * 2 * 2 {
        let mut rest = n;
        let mut of = |k: usize| {
            let x = rest % k;
            rest /= k;
            x
        };
        let (first, next, answer) = (of(2), of(7), of(3 + landings.len()));
        let (killed, after, large, feed_first) = (of(2) == 1, of(21), of(2) == 1, of(2) == 1);
        // With a second file, in one request with it where they are small.
        let group = of(2) == 1;
        let (what, file) = firsts[first];
        let moved = "top/q/f5";
        let (then, acts_next) = match next {
            0 => ("edited", vec![write(file)]),
            1 => ("moved", vec![rename(file, moved)]),
            2 => ("removed", vec![remove(file)]),
            3 => ("folder renamed", vec![rename("top/p", "top/q/p")]),
            4 => ("folder removed", vec![remove("top/p")]),
            5 => ("moved, edited", vec![rename(file, moved), write(moved)]),
            _ => (
                "moved, all removed",
                vec![rename(file, moved), remove("top")],
            ),
        };
        let (heard, fault, lands) = match answer {
            0 => ("heard", None, None),
            1 => ("lost after", Some(Act::Cut(1, 0)), None),
            2 => ("lost before", Some(Act::Cut(0, 1)), None),
            k => {
                let at = landings[k - 3];
                let name = match at {
                    (_, Some(s)) if s > WAITED_S => "done after the wait",
                    _ => "done later",
                };
                (name, Some(Act::Late), Some(at))
            }
        };
        // The fault is for the write, not for the feed the engine asks for.
        let mut acts = vec![write(file), Act::Tell, Act::Steps(3)];
        if group {
            acts.insert(0, write("top/q/f6"));
            acts.extend(fault.clone());
        }
        acts.extend(fault);
        acts.push(if killed {
            Act::Kill(after)
        } else {
            Act::Steps(after)
        });
        acts.push(Act::Steps(if feed_first { 12 } else { 0 }));
        for a in acts_next {
            acts.extend([a, Act::Tell, Act::Steps(4)]);
        }
        match lands {
            Some((steps, None)) => acts.extend([Act::Steps(steps), Act::Arrive]),
            Some((_, Some(s))) => acts.push(Act::ArriveAfter(s)),
            None => {}
        }
        let c = Case {
            batches: group,
            large,
            full_scan_confirms: false,
            acts,
        };
        let why = outcome(7, &c);
        let kind = why.as_deref().map_or("right", kind_of);
        let size = if large { "session" } else { "small" };
        let with = if group { "in a group" } else { "alone" };
        let cell = format!("{what}, {size}, {with}, {heard}, {then}");
        let count = cells.entry(cell.clone()).or_default();
        count.0 += 1;
        if let Some(why) = why {
            count.1 += 1;
            if shown.insert((cell, kind)) {
                println!("FIRST {kind}: {c:?}\n  {why}");
            }
        }
    }
    for (cell, (all, failed)) in &cells {
        println!("CELL {cell}: {failed} of {all} failed");
    }
    println!("KNOWN {KNOWN:?} came back as written down");
    assert!(cells.values().all(|(_, failed)| *failed == 0));
}

fn at(p: &str) -> Path {
    p.split('/').map(str::to_owned).collect()
}

fn write(p: &str) -> Act {
    Act::Write(at(p))
}

fn mkdir(p: &str) -> Act {
    Act::Mkdir(at(p))
}

fn rename(a: &str, b: &str) -> Act {
    Act::Rename(at(a), at(b))
}

fn swap(a: &str, b: &str) -> Act {
    Act::Swap(at(a), at(b))
}

fn remove(p: &str) -> Act {
    Act::Remove(at(p))
}

/// The faults this test found, each by the shortest acts that showed it.
/// Every one of them fails on the code before its fix.
// One table; split, each scene would repeat the same three lines.
#[allow(clippy::too_many_lines)]
fn scenes() -> Vec<(&'static str, u64, Case)> {
    use Act::{Cut, Overflow, Restart, Steps, Tell};
    let c = |batches, full_scan_confirms, acts| Case {
        batches,
        large: false,
        full_scan_confirms,
        acts,
    };
    vec![
        (
            "E117: a file saved, its answer lost, then removed",
            1727,
            c(
                false,
                true,
                vec![
                    remove("top"),
                    Tell,
                    Cut(1, 1),
                    write("k"),
                    Steps(4),
                    remove("k"),
                    Steps(2),
                ],
            ),
        ),
        (
            "E117: a file saved, its answer lost, its folder renamed",
            1948,
            c(
                false,
                false,
                vec![
                    write("top/p/f1"),
                    Tell,
                    Cut(1, 0),
                    Steps(4),
                    rename("top/p", "top/q/q"),
                    Steps(9),
                ],
            ),
        ),
        (
            "E117: a file renamed, its answer lost, then moved on",
            12233,
            c(
                true,
                true,
                vec![
                    rename("top/q/f3", "top/q/f4"),
                    Tell,
                    Cut(2, 1),
                    Steps(4),
                    rename("top/q/f4", "top/f1"),
                    Steps(3),
                ],
            ),
        ),
        (
            "E118: two folders swapped, one answer lost",
            1383,
            c(
                false,
                true,
                vec![swap("top/p", "top/q"), Tell, Cut(1, 3), Steps(12)],
            ),
        ),
        (
            "E119: a folder removed, its answer lost, made again",
            9947,
            c(
                false,
                false,
                vec![remove("top/q"), Tell, Cut(2, 1), Steps(5), mkdir("top/q")],
            ),
        ),
        (
            "E119: the same, with the removal sent three times",
            9947,
            c(
                false,
                false,
                vec![
                    remove("top/q"),
                    remove("top/p/sub"),
                    Tell,
                    Steps(3),
                    Cut(2, 5),
                    Steps(12),
                    Cut(0, 1),
                    mkdir("top/q"),
                ],
            ),
        ),
        (
            "E119: the same over a restart",
            11927,
            c(
                false,
                true,
                vec![
                    remove("top/q"),
                    Overflow,
                    remove("top/p"),
                    Steps(5),
                    Cut(2, 2),
                    Steps(5),
                    mkdir("top/p"),
                    Steps(4),
                    Restart,
                ],
            ),
        ),
        (
            "E120: a folder moved out, its answer lost, then all removed",
            3844,
            c(
                false,
                false,
                vec![
                    rename("top/p/sub", "top/r"),
                    Tell,
                    Cut(1, 0),
                    Steps(5),
                    remove("top"),
                ],
            ),
        ),
        (
            "E121: a folder made, its answer lost, then swapped",
            3453,
            c(
                true,
                true,
                vec![
                    mkdir("top/r"),
                    Tell,
                    Cut(1, 0),
                    Steps(4),
                    swap("top/p", "top/r"),
                ],
            ),
        ),
        (
            "E122: a swap broken off by removals",
            10105,
            c(
                true,
                true,
                vec![
                    rename("k", "top/p/sub/f4"),
                    write("top/q/f3"),
                    swap("top/q", "top/p/sub"),
                    Tell,
                    Steps(11),
                    rename("top/p/sub/f3", "top/f2"),
                    remove("top/p"),
                    rename("top/q", "top/sub"),
                    Tell,
                    Steps(2),
                    remove("top/sub"),
                ],
            ),
        ),
        (
            "E122: the same over a restart",
            18309,
            c(
                false,
                false,
                vec![
                    rename("top/p/f1", "top/p/sub/f3"),
                    write("top/p/sub/f3"),
                    swap("top/q", "top/p/sub"),
                    Tell,
                    Steps(3),
                    Cut(2, 3),
                    Steps(17),
                    Restart,
                    remove("top"),
                ],
            ),
        ),
        (
            "E123: a swap broken off by the removal of all of it",
            6079,
            c(
                false,
                false,
                vec![
                    mkdir("top/p/q"),
                    swap("top/q", "top/p/sub"),
                    rename("k", "top/q/f3"),
                    Tell,
                    Steps(12),
                    remove("top"),
                    Steps(2),
                ],
            ),
        ),
        (
            "E124: a folder takes the name of the one it was in",
            1075,
            c(
                true,
                false,
                vec![
                    swap("top/q", "top/p/sub"),
                    swap("top/p", "top/q"),
                    remove("top/q"),
                ],
            ),
        ),
        (
            "E124: the same, the folders swapped in another order",
            3261,
            c(
                false,
                false,
                vec![
                    swap("top/q", "top/p/sub"),
                    swap("top/q", "top/p"),
                    remove("top/q"),
                ],
            ),
        ),
        (
            "E124: a new folder goes up two and takes the name",
            7000,
            c(
                false,
                true,
                vec![
                    mkdir("top/r"),
                    Tell,
                    mkdir("top/q/sub"),
                    rename("top/q", "top/r/sub"),
                    Steps(6),
                    rename("top/r/sub/sub", "top/q"),
                    remove("top/r"),
                ],
            ),
        ),
        (
            "E126: a folder moved into one that a swap has under way",
            38813,
            c(
                true,
                false,
                vec![
                    mkdir("top/q/q"),
                    mkdir("top/p/sub/sub"),
                    Tell,
                    Steps(1),
                    mkdir("top/r"),
                    remove("top/q"),
                    Steps(10),
                    swap("top/r", "top/p/sub/sub"),
                    rename("top/p/sub", "top/r/p"),
                ],
            ),
        ),
    ]
}

#[test]
fn the_faults_found_stay_fixed() {
    let failed: Vec<String> = scenes()
        .iter()
        .filter_map(|(name, seed, c)| outcome(*seed, c).map(|why| format!("{name}: {why}")))
        .collect();
    assert!(
        failed.is_empty(),
        "{} scenes failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(otherwise)
}

#[test]
fn one_device_ends_as_the_person_left_it() {
    if let Ok(seeds) = std::env::var("ONE_DEVICE_TRACE") {
        for seed in seeds.split_whitespace().filter_map(|s| s.parse().ok()) {
            let c = shorten(seed, case(seed));
            println!(
                "TRACE {seed} (batches {}, full scan confirms {}): {:?}",
                c.batches, c.full_scan_confirms, c.acts
            );
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                println!("  END {seed}: {:?}", run_told(seed, &c, true));
            }));
        }
        return;
    }
    let first = number("ONE_DEVICE_FIRST", 1);
    let count = number("ONE_DEVICE_COUNT", 300);
    let mut failed = Vec::new();
    for seed in first..first + count {
        if let Some(why) = outcome(seed, &case(seed)) {
            failed.push((seed, why));
        }
    }
    for (seed, why) in failed.iter().take(12) {
        let c = shorten(*seed, case(*seed));
        println!(
            "SEED {seed}: {why}\n  short (batches {}, full scan confirms {}): {}",
            c.batches,
            c.full_scan_confirms,
            outcome(*seed, &c).unwrap_or_default()
        );
        for a in &c.acts {
            println!("    {a:?}");
        }
    }
    let seeds: Vec<String> = failed.iter().map(|(s, w)| format!("{s}: {w}")).collect();
    assert!(
        failed.is_empty(),
        "{} of {count} seeds failed:\n{}",
        failed.len(),
        seeds.join("\n")
    );
}

/// The same with the engine killed inside its steps (`killed`).
#[test]
fn one_device_killed_ends_as_the_person_left_it() {
    let first = number("ONE_DEVICE_FIRST", 1);
    let count = number("ONE_DEVICE_COUNT", 300);
    let mut kinds: BTreeMap<&str, Vec<(u64, String)>> = BTreeMap::new();
    for seed in first..first + count {
        if let Some(why) = outcome(seed, &killed(seed)) {
            kinds.entry(kind_of(&why)).or_default().push((seed, why));
        }
    }
    println!("KNOWN {KNOWN:?} came back as written down");
    for (kind, failed) in &kinds {
        println!("KIND {kind}: {} of {count}", failed.len());
        let mut short: Vec<(usize, u64, Case)> = failed
            .iter()
            .take(40)
            .map(|(seed, _)| (*seed, shorten(*seed, killed(*seed))))
            .map(|(seed, c)| (format!("{:?}", c.acts).len(), seed, c))
            .collect();
        short.sort_by_key(|(len, seed, _)| (*len, *seed));
        for (i, (_, seed, c)) in short.iter().enumerate() {
            println!(
                "SEED {seed} (batches {}, large {}, full scan confirms {}): {:?}\n  {}",
                c.batches,
                c.large,
                c.full_scan_confirms,
                c.acts,
                outcome(*seed, c).unwrap_or_default()
            );
            if i < 2 {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    println!("  END {seed}: {:?}", run_told(*seed, c, true));
                }));
            }
        }
    }
    let failed: usize = kinds.values().map(Vec::len).sum();
    assert_eq!(failed, 0, "of {count} seeds, by kind: {:?}", kinds.keys());
}
