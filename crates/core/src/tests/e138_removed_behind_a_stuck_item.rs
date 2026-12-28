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
/// After `cut` steps `h` stays (0), is renamed and then removed (1), or is
/// removed (2), and `two` is closed: `r` is missing and not confirmed again,
/// what was in it is confirmed gone. `denied`: a file in `r` is edited first,
/// and could not be read, so it was listed for that when it went.
fn removed_in_two_looks(seed: u64, cut: u64, how: u64, denied: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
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
    if denied {
        w.fs.write(&["top", "p", "h", "r", "a", "b", "g.txt"], b"edited here");
        w.fs.refuse_calls
            .push(("read", crate::fs::FsError::PermissionDenied));
        look(&mut w, &mut e);
        w.fs.refuse_calls.clear();
    }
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
    (w, e)
}

/// `p` goes then, with a file moved out of it or not, before or after `two`
/// can be read again.
#[test]
fn e138_a_removed_folder_with_stuck_items_below_it_is_not_made_again() {
    let mut wrong = Vec::new();
    let mut seen_stuck = 0;
    for case in 0..960_u64 {
        let (cut, how) = (case / 24, case % 3);
        let (early, out) = (case / 6 % 2 != 0, case / 3 % 2 == 0);
        let denied = case / 12 % 2 != 0;
        let (mut w, mut e) = removed_in_two_looks(14_000 + case, cut, how, denied);
        let was_stuck = stuck(&e);
        seen_stuck += u32::from(was_stuck);
        if early {
            w.fs.denied.clear();
        }
        if out {
            w.fs.rename(&["top", "p", "q", "n.txt"], &["top", "n.txt"]);
        }
        w.fs.remove(&["top", "p"]);
        look(&mut w, &mut e);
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
            wrong.push(((cut, how, early, out, denied), was_stuck, there, left.len()));
        }
    }
    assert!(
        wrong.is_empty(),
        "{seen_stuck} stuck, {} wrong ({} after a refused read): {:?}",
        wrong.len(),
        wrong.iter().filter(|w| w.0.4).count(),
        &wrong[..wrong.len().min(8)]
    );
    assert!(seen_stuck > 0, "no case had a stuck item");
}

/// The other side: a file comes on Hearth into one of the removed folders
/// that are listed `Stuck`, before `p` goes or as it goes. It stays there and
/// arrives on the device.
#[test]
fn e138_a_new_file_below_a_stuck_item_stays() {
    let mut wrong = Vec::new();
    let mut tried = 0;
    for case in 0..480_u64 {
        let (cut, how, seen) = (case / 12, case % 3, case / 3 % 2 != 0);
        let out = case / 6 % 2 != 0;
        let (mut w, mut e) = removed_in_two_looks(15_000 + case, cut, how, false);
        let Some(h) = ["h", "i"]
            .into_iter()
            .find(|h| stuck(&e) && w.remote.id_at(&["top", "p", h, "r", "a"]).is_some())
        else {
            continue;
        };
        tried += 1;
        let new = ["top", "p", h, "r", "a", "new.txt"];
        w.remote.client_write(&new, b"written on Hearth");
        if seen {
            look(&mut w, &mut e);
        }
        if out && w.fs.exists(&["top", "p", "q", "n.txt"]) {
            w.fs.rename(&["top", "p", "q", "n.txt"], &["top", "n.txt"]);
        }
        w.fs.denied.clear();
        w.fs.remove(&["top", "p"]);
        look(&mut w, &mut e);
        let there: Vec<String> = w.remote.files().into_keys().collect();
        let on_hearth = w.remote.read_path(&new).is_some();
        // Arrived before `p` went, it is one more file the person removed.
        if (!on_hearth && !seen)
            || on_hearth != w.fs.exists(&new)
            || !e.observe().expect("observable").problems.is_empty()
        {
            wrong.push((cut, how, seen, out, there));
        }
    }
    assert!(
        wrong.is_empty(),
        "{tried} tried, {} wrong: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(8)]
    );
    assert!(tried > 0, "no case had a stuck item on Hearth");
}
