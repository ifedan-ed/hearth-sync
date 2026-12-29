//! E139, the simulator's seed 228233: on a volume that holds `report.pdf` and
//! `Report.pdf` as one name, Hearth renames `f4.txt` to `Report.pdf` beside a
//! `report.pdf`, and a new `f4.txt` is made on Hearth. Two items are listed
//! `name_clash` on the device, at one path. They are not listed each for the
//! other: the new file waits for the old one, the old one for `report.pdf`,
//! and `report.pdf` is listed for nothing. It is R42's case and 3.8's in a
//! row: the old item keeps the name it has here and syncs on by identity, the
//! new one waits on Hearth, and both listings end with the clash.
//!
//! These scenes hold the engine to that. They found no fault in it.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

const OLD: &[u8] = b"the old item";
const FIRST: &[u8] = b"the first to hold the name";
const NEW: &[u8] = b"the new item";

fn look_at_both(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    let cfg = e.config().clone();
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

/// The reasons listed, sorted. Every listing is a `name_clash`.
fn clashes(e: &Engine<MemStore>) -> Vec<String> {
    let problems = e.observe().expect("observable").problems;
    assert!(
        problems.iter().all(|p| p.kind == ProblemKind::NameClash),
        "{problems:?}"
    );
    let mut reasons: Vec<String> = problems.into_iter().map(|p| p.reason).collect();
    reasons.sort();
    reasons
}

/// Where the content of the item `name` in `d1` is: the item itself, or a
/// file in it where the items are folders.
fn content_of(folders: bool, name: &'static str) -> Vec<&'static str> {
    if folders {
        vec!["d1", name, "x.txt"]
    } else {
        vec!["d1", name]
    }
}

/// What `files` gives when `d1` holds these items.
fn tree(folders: bool, items: &[(&'static str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    items
        .iter()
        .map(|&(name, body)| (content_of(folders, name).join("/"), body.to_vec()))
        .collect()
}

/// The seed's order as the receiving device sees it. `apart`: it follows the
/// rename before the new item is made on Hearth.
fn both_wait(seed: u64, folders: bool, apart: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = synced(
        seed,
        VolumeRules::WINDOWS,
        &[
            (&content_of(folders, "f4.txt"), OLD),
            (&content_of(folders, "report.pdf"), FIRST),
        ],
    );
    w.remote
        .client_move(&["d1", "f4.txt"], &["d1", "Report.pdf"]);
    if apart {
        look_at_both(&mut w, &mut e);
    }
    w.remote.client_write(&content_of(folders, "f4.txt"), NEW);
    look_at_both(&mut w, &mut e);
    (w, e)
}

/// The disk is untouched, Hearth has all three, and the listings are a chain
/// that ends at `report.pdf`, which is listed for nothing.
fn assert_both_wait(w: &World, e: &Engine<MemStore>, folders: bool, what: &str) {
    assert_eq!(
        w.fs.user_files(),
        tree(folders, &[("f4.txt", OLD), ("report.pdf", FIRST)]),
        "{what}: the disk"
    );
    assert_eq!(
        w.remote.files(),
        tree(
            folders,
            &[("Report.pdf", OLD), ("f4.txt", NEW), ("report.pdf", FIRST)]
        ),
        "{what}: Hearth"
    );
    let reasons = clashes(e);
    assert_eq!(reasons.len(), 2, "{what}: {reasons:?}");
    assert!(
        reasons[0].contains("a name \"report.pdf\" holds"),
        "{what}: {reasons:?}"
    );
    assert!(
        reasons[1].contains("held on this device by \"f4.txt\""),
        "{what}: {reasons:?}"
    );
}

/// The seed's order, for files and folders, seen in one look or in two, with
/// and without a stop; and nothing more is done once it stands.
#[test]
fn e139_the_old_item_keeps_its_name_and_the_new_one_waits() {
    for case in 0..8_u64 {
        let (folders, apart, stop) = (case & 1 != 0, case & 2 != 0, case & 4 != 0);
        let what = format!("folders {folders}, apart {apart}, stopped {stop}");
        let (mut w, mut e) = both_wait(16_000 + case, folders, apart);
        assert_both_wait(&w, &e, folders, &what);
        if stop {
            e = restarted(e);
        }
        look_at_both(&mut w, &mut e);
        assert_both_wait(&w, &e, folders, &what);
    }
}

/// Who ends the clash, and how.
#[derive(Clone, Copy, Debug)]
enum End {
    HearthDeletesTheHolder,
    HearthRenamesTheHolder,
    PersonDeletesTheHolder,
    PersonRenamesTheHolder,
    HearthDeletesTheOld,
    HearthRenamesTheOld,
    PersonDeletesTheOld,
}

/// Either of the first two items goes or gets a free name, on either side:
/// everything arrives under Hearth's names and nothing stays listed.
#[test]
fn e139_both_listings_end_with_the_clash() {
    let holder = ["d1", "report.pdf"];
    let other = ["d1", "other.pdf"];
    let ends = [
        End::HearthDeletesTheHolder,
        End::HearthRenamesTheHolder,
        End::PersonDeletesTheHolder,
        End::PersonRenamesTheHolder,
        End::HearthDeletesTheOld,
        End::HearthRenamesTheOld,
        End::PersonDeletesTheOld,
    ];
    let mut seed = 16_100;
    for end in ends {
        for (folders, stop) in [(false, false), (false, true), (true, false), (true, true)] {
            let what = format!("{end:?}, folders {folders}, stopped {stop}");
            seed += 1;
            let (mut w, mut e) = both_wait(seed, folders, true);
            assert_both_wait(&w, &e, folders, &what);
            let left: &[(&'static str, &[u8])] = match end {
                End::HearthDeletesTheHolder => {
                    w.remote.client_delete(&holder);
                    &[("Report.pdf", OLD), ("f4.txt", NEW)]
                }
                End::PersonDeletesTheHolder => {
                    w.fs.remove(&holder);
                    &[("Report.pdf", OLD), ("f4.txt", NEW)]
                }
                End::HearthRenamesTheHolder => {
                    w.remote.client_move(&holder, &other);
                    &[("Report.pdf", OLD), ("f4.txt", NEW), ("other.pdf", FIRST)]
                }
                End::PersonRenamesTheHolder => {
                    w.fs.rename(&holder, &other);
                    &[("Report.pdf", OLD), ("f4.txt", NEW), ("other.pdf", FIRST)]
                }
                End::HearthDeletesTheOld => {
                    w.remote.client_delete(&["d1", "Report.pdf"]);
                    &[("report.pdf", FIRST), ("f4.txt", NEW)]
                }
                End::PersonDeletesTheOld => {
                    w.fs.remove(&["d1", "f4.txt"]);
                    &[("report.pdf", FIRST), ("f4.txt", NEW)]
                }
                End::HearthRenamesTheOld => {
                    w.remote.client_move(&["d1", "Report.pdf"], &other);
                    &[("report.pdf", FIRST), ("f4.txt", NEW), ("other.pdf", OLD)]
                }
            };
            if stop {
                e = restarted(e);
            }
            look_at_both(&mut w, &mut e);
            assert_eq!(w.remote.files(), tree(folders, left), "{what}: Hearth");
            assert_eq!(w.fs.user_files(), tree(folders, left), "{what}: the disk");
            let listed = clashes(&e);
            assert!(listed.is_empty(), "{what}: {listed:?}");
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[OLD, FIRST, NEW]);
        }
    }
}

/// While both wait, an edit of the old item on the device goes to its own
/// entry, never to the new file that has its name on Hearth; and an edit of
/// the new file on Hearth never reaches the old one on the disk.
#[test]
fn e139_edits_meanwhile_reach_their_own_item() {
    let (mut w, mut e) = both_wait(16_200, false, true);
    w.fs.write(&["d1", "f4.txt"], b"edited here");
    look_at_both(&mut w, &mut e);
    w.remote
        .client_write(&["d1", "f4.txt"], b"edited on Hearth");
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.remote.files(),
        tree(
            false,
            &[
                ("Report.pdf", b"edited here"),
                ("f4.txt", b"edited on Hearth"),
                ("report.pdf", FIRST),
            ]
        )
    );
    assert_eq!(
        w.fs.user_files(),
        tree(false, &[("f4.txt", b"edited here"), ("report.pdf", FIRST)])
    );
    assert_eq!(clashes(&e).len(), 2);
}

/// The new file goes from Hearth again: the clash of the other two is real
/// without it, and stays listed; nothing is overwritten.
#[test]
fn e139_the_first_clash_stays_listed_without_the_new_file() {
    let (mut w, mut e) = both_wait(16_300, false, true);
    w.remote.client_delete(&["d1", "f4.txt"]);
    look_at_both(&mut w, &mut e);
    assert_eq!(
        w.fs.user_files(),
        tree(false, &[("f4.txt", OLD), ("report.pdf", FIRST)])
    );
    assert_eq!(
        w.remote.files(),
        tree(false, &[("Report.pdf", OLD), ("report.pdf", FIRST)])
    );
    let reasons = clashes(&e);
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(
        reasons[0].contains("a name \"report.pdf\" holds"),
        "{reasons:?}"
    );
}

/// The other side: two items that do want each other's names, as this volume
/// compares them, hold nothing against each other. Hearth's swap is followed
/// and nothing is listed.
#[test]
fn e139_a_swap_on_hearth_in_another_case_is_followed() {
    for (seed, folders) in [(16_400, false), (16_401, true)] {
        let (mut w, mut e) = synced(
            seed,
            VolumeRules::WINDOWS,
            &[
                (&content_of(folders, "f4.txt"), OLD),
                (&content_of(folders, "report.pdf"), FIRST),
            ],
        );
        w.remote.client_move(&["d1", "f4.txt"], &["d1", "t"]);
        w.remote
            .client_move(&["d1", "report.pdf"], &["d1", "f4.txt"]);
        w.remote.client_move(&["d1", "t"], &["d1", "Report.pdf"]);
        look_at_both(&mut w, &mut e);
        let listed = clashes(&e);
        assert!(listed.is_empty(), "folders {folders}: {listed:?}");
        assert_eq!(
            w.fs.user_files(),
            tree(folders, &[("Report.pdf", OLD), ("f4.txt", FIRST)]),
            "folders {folders}"
        );
        assert_converged(&w, &e);
    }
}
