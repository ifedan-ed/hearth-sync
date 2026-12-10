//! The scenes of the review of kept-folders
//! (docs/reviews/2026-12-10-kept-folders.md), kept as regression tests:
//! B1 (a stop while a refused delete comes back, and a power cut there),
//! S1 (a kept folder in a circle), S2 (a kept folder whose delete R21
//! splits), S3 (the words of a move that cannot be undone), and the
//! review's checks that held (edits inside, a page edited on the web,
//! many pages, in batches).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::tree::ProblemKind;

const DEFAULT: &[&str] = &["Notebooks", "Notes", "Notes"];
const NOTEBOOK: &[&str] = &["Notebooks", "Notes"];
const ROOT: &[&str] = &["Notebooks"];
const PLAN: &[&str] = &["Notebooks", "Notes", "Notes", "Plan.md"];
const IDEAS: &[&str] = &["Notebooks", "Notes", "Notes", "Ideas.md"];
const WEEK: &[&str] = &["Notebooks", "Work", "General", "Week.md"];

fn notebooks(seed: u64, extra: &[(&[&str], &[u8])]) -> (World, Engine<MemStore>) {
    let mut files: Vec<(&[&str], &[u8])> =
        vec![(PLAN, b"plan"), (IDEAS, b"ideas"), (WEEK, b"week")];
    files.extend_from_slice(extra);
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &files);
    for p in [ROOT, NOTEBOOK, DEFAULT] {
        w.remote.keep(p);
    }
    settle(&mut w, &mut e);
    (w, e)
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path, p.reason))
        .collect()
}

fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn changed(e: &mut Engine<MemStore>, folder: &[&str]) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(folder)));
}

/// A kept notebook's name exchanged with another notebook's on the device
/// (a circle, R53): the contract's client duty is that the refused move is
/// undone and nothing stays listed.
#[test]
fn a_kept_notebook_exchanged_with_another_is_undone() {
    let (mut w, mut e) = notebooks(53_000, &[]);
    let before = w.remote.files();
    w.fs.rename(NOTEBOOK, &["Notebooks", "T"]);
    w.fs.rename(&["Notebooks", "Work"], NOTEBOOK);
    w.fs.rename(&["Notebooks", "T"], &["Notebooks", "Work"]);
    changed(&mut e, ROOT);
    settle(&mut w, &mut e);
    let l = listed(&e);
    eprintln!("listed: {l:#?}\nlog: {:?}", w.remote.log);
    assert_eq!(w.remote.files(), before, "Hearth changed");
    assert_eq!(w.fs.user_files(), before, "the device was not put back");
    assert_empty(&l);
}

/// A kept notebook renamed on the device while a page inside is edited and
/// a new one made: one move, refused, undone; the edit and the new page go
/// up at the kept place; no conflict copy.
#[test]
fn a_renamed_kept_notebook_with_edits_inside_goes_back_with_them() {
    let (mut w, mut e) = notebooks(53_010, &[]);
    let from = w.remote.log.len();
    w.fs.rename(NOTEBOOK, &["Notebooks", "Mine"]);
    w.fs.write(&["Notebooks", "Mine", "Notes", "Plan.md"], b"plan edited");
    w.fs.write(&["Notebooks", "Mine", "Notes", "New.md"], b"new");
    changed(&mut e, ROOT);
    changed(&mut e, &["Notebooks", "Mine", "Notes"]);
    settle(&mut w, &mut e);
    eprintln!("log: {:?}", &w.remote.log[from..]);
    assert_eq!(
        w.remote.read_path(PLAN).as_deref(),
        Some(&b"plan edited"[..])
    );
    assert_eq!(
        w.remote
            .read_path(&["Notebooks", "Notes", "Notes", "New.md"])
            .as_deref(),
        Some(&b"new"[..])
    );
    assert!(!w.fs.exists(&["Notebooks", "Mine"]));
    assert_eq!(sent(&w, from, "move"), 1);
    assert_empty(&conflict_copies(&w));
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// A kept notebook renamed, and a new folder of the person's made at its old
/// name before the engine runs: nothing lost; what the person sees.
#[test]
fn a_renamed_kept_notebook_whose_old_name_the_person_took() {
    let (mut w, mut e) = notebooks(53_020, &[]);
    w.fs.rename(NOTEBOOK, &["Notebooks", "Mine"]);
    w.fs.mkdir_all(NOTEBOOK);
    w.fs.write(&["Notebooks", "Notes", "x.md"], b"x");
    changed(&mut e, ROOT);
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    let l = listed(&e);
    assert_nothing_lost(&w, &[b"plan", b"ideas", b"week", b"x"]);
    // S3: listed with Hearth's code and words, never as a read-only
    // folder's move.
    assert!(
        l.iter().any(|(k, p, why)| *k == ProblemKind::Refused
            && p == "Notebooks/Mine"
            && why.starts_with("kept_folder: ")),
        "{l:#?}"
    );
    assert!(
        l.iter().all(|(k, _, _)| *k != ProblemKind::ReadOnly),
        "{l:#?}"
    );
}

/// B1: the kept default folder deleted on the device, the engine stopped
/// after it made the folder again and before its pages came down. Hearth's
/// pages stay on Hearth and come back (the refusal dropped their synced
/// rows in the store; before, a note in memory held them and a restart
/// deleted them on Hearth).
#[test]
fn a_restart_while_a_refused_delete_comes_back_deletes_nothing_on_hearth() {
    a_stop_while_a_refused_delete_comes_back(53_030, false);
}

/// B1 with a power cut instead of a clean stop: what was not yet durable
/// is lost, and still nothing of the folder is deleted on Hearth.
#[test]
fn a_power_cut_while_a_refused_delete_comes_back_deletes_nothing_on_hearth() {
    a_stop_while_a_refused_delete_comes_back(53_031, true);
}

fn a_stop_while_a_refused_delete_comes_back(seed: u64, power_cut: bool) {
    let (mut w, mut e) = notebooks(seed, &[]);
    w.fs.remove(DEFAULT);
    changed(&mut e, NOTEBOOK);
    let mut window = false;
    for _ in 0..2_000 {
        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
            break;
        }
        if w.fs.exists(DEFAULT) && !w.fs.exists(PLAN) && !w.fs.exists(IDEAS) {
            window = true;
            break;
        }
    }
    assert!(window, "the folder and its pages came back in one step");
    let mut store = e.into_store();
    if power_cut {
        store.lose_unsynced(0);
        w.fs.power_cut();
    }
    let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_eq!(sent(&w, from, "delete_file"), 0, "pages deleted on Hearth");
    assert_eq!(
        sent(&w, from, "delete_folder"),
        0,
        "the folder's delete sent again"
    );
    assert_eq!(w.remote.read_path(PLAN).as_deref(), Some(&b"plan"[..]));
    assert!(w.fs.exists(PLAN));
    assert_converged(&w, &e);
}

/// S2: the default folder deleted on the device while Hearth holds a file
/// there the device ignores. R21 forbids the one-request delete, so the
/// pages go one by one (allowed: what is inside a kept folder is free)
/// and to Hearth's trash, and the folder comes back, listed for what it
/// keeps. The engine cannot know a folder is kept before a refusal (no
/// field of the contract says so; docs/decisions.md, 2026-12-10, and
/// Hearth's docs/todo.md): this is the behaviour as it is, nothing lost.
#[test]
fn a_kept_folder_with_litter_deleted_on_the_device() {
    let (mut w, mut e) = notebooks(53_040, &[]);
    w.remote
        .client_write(&["Notebooks", "Notes", "Notes", "Thumbs.db"], b"litter");
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.remove(DEFAULT);
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    assert_nothing_lost(&w, &[b"plan", b"ideas"]);
    assert_eq!(sent(&w, from, "delete_file"), 2);
    assert_eq!(sent(&w, from, "delete_folder"), 0);
    assert!(w.fs.exists(DEFAULT), "the kept folder did not come back");
}

/// A kept folder of many pages deleted on the device: one refused delete,
/// every page back (grouped downloads in the merged tree), converged.
#[test]
fn a_kept_folder_of_many_pages_comes_back_whole() {
    let names: Vec<String> = (0..60).map(|i| format!("p{i:02}.md")).collect();
    let bodies: Vec<Vec<u8>> = (0..60).map(|i| format!("page {i}").into_bytes()).collect();
    let paths: Vec<[&str; 4]> = names
        .iter()
        .map(|n| ["Notebooks", "Notes", "Notes", n.as_str()])
        .collect();
    let extra: Vec<(&[&str], &[u8])> = paths
        .iter()
        .zip(&bodies)
        .map(|(p, b)| (&p[..], b.as_slice()))
        .collect();
    let (mut w, mut e) = notebooks(53_050, &extra);
    let before = w.remote.files();
    let from = w.remote.log.len();
    w.fs.remove(DEFAULT);
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    let mut reqs: BTreeMap<String, usize> = BTreeMap::new();
    for r in &w.remote.log[from..] {
        *reqs.entry(r.clone()).or_default() += 1;
    }
    eprintln!("requests: {reqs:?}");
    assert_eq!(w.remote.files(), before);
    assert_eq!(sent(&w, from, "delete_folder"), 1);
    assert_eq!(sent(&w, from, "delete_file"), 0);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// The default folder deleted on the device while a page in it is edited on
/// the web before the delete is sent: the edit comes down, nothing lost.
#[test]
fn a_kept_folder_deleted_while_hearth_edits_a_page() {
    let (mut w, mut e) = notebooks(53_060, &[]);
    w.fs.remove(DEFAULT);
    w.remote.client_write(PLAN, b"plan from the web");
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    eprintln!("listed: {:#?}", listed(&e));
    assert_eq!(
        w.fs.read_file(PLAN).as_deref(),
        Some(&b"plan from the web"[..])
    );
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}

/// As the many pages above, where Hearth offers batches (fast-first-sync):
/// the pages that come back travel in grouped reads, one refused delete,
/// nothing deleted inside, converged.
#[test]
fn a_kept_folder_of_many_pages_comes_back_in_batches() {
    let names: Vec<String> = (0..60).map(|i| format!("p{i:02}.md")).collect();
    let bodies: Vec<Vec<u8>> = (0..60).map(|i| format!("page {i}").into_bytes()).collect();
    let paths: Vec<[&str; 4]> = names
        .iter()
        .map(|n| ["Notebooks", "Notes", "Notes", n.as_str()])
        .collect();
    let extra: Vec<(&[&str], &[u8])> = paths
        .iter()
        .zip(&bodies)
        .map(|(p, b)| (&p[..], b.as_slice()))
        .collect();
    // Hearth's offer is read at hello: given before the first sync.
    let (mut w, mut e) = setup(53_070, VolumeRules::LINUX);
    w.remote.limits.batch = Some(crate::remote::BatchLimits {
        files_max: 16,
        bytes_max: 1 << 20,
    });
    for (p, b) in [(PLAN, &b"plan"[..]), (IDEAS, b"ideas"), (WEEK, b"week")]
        .into_iter()
        .chain(extra.iter().copied())
    {
        w.remote.client_write(p, b);
    }
    settle(&mut w, &mut e);
    for p in [ROOT, NOTEBOOK, DEFAULT] {
        w.remote.keep(p);
    }
    let first: Vec<usize> = w
        .remote
        .grouped
        .iter()
        .filter(|(what, _)| *what == "read")
        .map(|(_, n)| *n)
        .collect();
    assert!(
        !first.is_empty(),
        "the first sync read no batch: the offer was not taken"
    );
    let before = w.remote.files();
    let from = w.remote.log.len();
    let grouped_from = w.remote.grouped.len();
    w.fs.remove(DEFAULT);
    changed(&mut e, NOTEBOOK);
    settle(&mut w, &mut e);
    let down: Vec<usize> = w.remote.grouped[grouped_from..]
        .iter()
        .filter(|(what, _)| *what == "read")
        .map(|(_, n)| *n)
        .collect();
    eprintln!("batched reads: {down:?}");
    assert!(!down.is_empty(), "no batch was read");
    assert_eq!(w.remote.files(), before);
    assert_eq!(sent(&w, from, "delete_folder"), 1);
    assert_eq!(sent(&w, from, "delete_file"), 0);
    assert_empty(&listed(&e));
    assert_converged(&w, &e);
}
