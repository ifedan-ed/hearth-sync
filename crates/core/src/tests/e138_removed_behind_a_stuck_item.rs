//! E138, the soak's trial of 2026-12-28 (the second): folders removed while
//! another folder could not be read were listed `Stuck` (they waited for a
//! folder above them, removed as well and not confirmed gone). The person
//! then removed `p`, which held them, after moving a file out of it. Once all
//! could be read again, `p` was decided by those listings, "a listed item
//! stays on Hearth", and was made again, empty, on every device.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;

fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::OnlyAFullScanConfirms);
    e.notify(Event::WatcherOverflow);
    settle(w, e);
}

fn stuck(e: &Engine<MemStore>) -> bool {
    let problems = e.observe().expect("observable").problems;
    problems.iter().any(|p| p.kind == ProblemKind::Stuck)
}

/// The soak's order. `r`, in `p/h`, is removed after a file was moved out of
/// it, so its items go from Hearth one by one, once `one` can be read again.
/// After each number of steps `h` is renamed or not, and `two` is closed: `r`
/// is missing and not confirmed again, what was in it is confirmed gone.
/// Then `h` goes, or stays, and then `p`, with a file moved out of it too.
#[test]
fn e138_a_removed_folder_with_stuck_items_below_it_is_not_made_again() {
    let mut wrong = Vec::new();
    let mut seen_stuck = Vec::new();
    for case in 0..480_u64 {
        let cut = case / 12;
        let (how, early, out) = (case % 3, case / 6 % 2 != 0, case / 3 % 2 == 0);
        let what = (cut, how, early, out);
        let (mut w, mut e) = synced(
            14_000 + case,
            VolumeRules::LINUX,
            &[
                (&["top", "p", "h", "r", "x.txt"], b"x"),
                (&["top", "p", "h", "r", "a", "f.txt"], b"f"),
                (&["top", "p", "h", "r", "a", "b", "g.txt"], b"g"),
                (&["top", "p", "h", "r", "a", "b", "c", "m.txt"], b"m"),
                (&["top", "p", "q", "n.txt"], b"n"),
                (&["one", "k.txt"], b"k"),
                (&["two", "k.txt"], b"k"),
            ],
        );
        w.fs.denied.push(LocalPath::from_strs(&["one"]));
        look(&mut w, &mut e);
        w.fs.rename(
            &["top", "p", "h", "r", "a", "b", "c", "m.txt"],
            &["top", "m.txt"],
        );
        w.fs.remove(&["top", "p", "h", "r"]);
        look(&mut w, &mut e);
        w.fs.denied.clear();
        e.notify(Event::OnlyAFullScanConfirms);
        e.notify(Event::WatcherOverflow);
        for _ in 0..cut {
            step_or_wake(&mut w, &mut e);
        }
        w.fs.denied.push(LocalPath::from_strs(&["two"]));
        match how {
            0 => {}
            1 => w.fs.rename(&["top", "p", "h"], &["top", "p", "i"]),
            _ => w.fs.remove(&["top", "p", "h"]),
        }
        look(&mut w, &mut e);
        if how == 1 {
            w.fs.remove(&["top", "p", "i"]);
            look(&mut w, &mut e);
        }
        let mut was_stuck = stuck(&e);
        if early {
            w.fs.denied.clear();
        }
        if out {
            w.fs.rename(&["top", "p", "q", "n.txt"], &["top", "n.txt"]);
        }
        w.fs.remove(&["top", "p"]);
        look(&mut w, &mut e);
        was_stuck |= stuck(&e);
        if was_stuck {
            seen_stuck.push(what);
        }
        w.fs.denied.clear();
        look(&mut w, &mut e);
        let there: Vec<String> = w.remote.files().into_keys().collect();
        let mut files = vec!["one/k.txt", "top/m.txt"];
        if out {
            files.push("top/n.txt");
        }
        files.push("two/k.txt");
        let left = e.observe().expect("observable").problems;
        if there != files
            || w.remote.id_at(&["top", "p"]).is_some()
            || w.fs.exists(&["top", "p"])
            || !left.is_empty()
        {
            wrong.push((what, was_stuck, there, left.len()));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} stuck, {} wrong: {:?}",
        seen_stuck.len(),
        wrong.len(),
        &wrong[..wrong.len().min(8)]
    );
    assert!(!seen_stuck.is_empty(), "no case had a stuck item");
}
