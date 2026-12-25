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

struct Case {
    batches: bool,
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
        full_scan_confirms: pick(&mut r, 2) == 0,
        acts,
    }
}

fn one_step(w: &mut World, e: &mut Engine<MemStore>) {
    if let StepOutcome::Idle { wake_at } = e.step(&mut w.env()).expect("no store failure") {
        e.wait_remote(&mut w.env(), 0).expect("wait");
        if let Some(at) = wake_at
            && at > w.clock.now_ns()
            && at - w.clock.now_ns() < 600_000_000_000
        {
            w.clock.set(at);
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
    let (mut w, mut e) = setup(seed, rules);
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
                    one_step(&mut w, &mut e);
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
            Act::Hint => e.notify(Event::RemoteHint),
            Act::Restart => {
                e = Engine::new(e.into_store(), World::config(rules)).expect("valid settings");
                if c.full_scan_confirms {
                    e.notify(Event::OnlyAFullScanConfirms);
                }
            }
        }
    }
    for _ in 0..2 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        if trace {
            for _ in 0..120 {
                one_step(&mut w, &mut e);
                say("rest", &w, &e);
            }
        }
        match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
            Settled::Idle { .. } => {}
            other => return Some(format!("did not settle: {other:?}")),
        }
    }
    differences(&w, &t)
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
