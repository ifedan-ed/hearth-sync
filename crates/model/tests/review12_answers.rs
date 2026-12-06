//! The model's answers to the twelfth review's mutants and notes
//! (docs/reviews/2026-12-05-model-delta-5.md, notes 6 and 7, and the
//! lead's addendum): each a wrong run built on the stand-in's own run of an
//! R42 scene, asserted reported.
//!
//! Invariants of this file: the traces are the stand-in's, changed only by
//! the functions here, each of which says what it changes; every wrong run
//! is asserted reported, and the stand-in's own run asserted clean.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::scenario::{Act, FaultOp, Scenario, Side};
use hearth_sync_model::trace::{EngineAction, Event, ListedAt, Shared, Snapshot, Step, Trace};
use hearth_sync_model::tree::PathTree;

/// R42's scene: on NTFS `A` holds its own `x`; the web renames `d1` (with
/// `f`) to `X`, a name `x` holds there. `A` keeps `d1`, listed
/// `other_name:X`, and Hearth's `X` waits, listed `name_clash`.
const R42: &str = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ntfs +0\n---\n\
    web mkdir \"d1\"\nweb create \"d1/f\" c1\n\"A\" mkdir \"x\"\nsettle\n\
    web rename \"d1\" \"X\"\nsettle\n";

/// Every finding of the checkers, one a line.
fn all_found(t: &Trace) -> String {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The stand-in's run of [`R42`], clean, its listings as the scene says.
fn r42() -> Trace {
    let t = run(&Scenario::parse(R42).expect("the scenario"), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let end = &t.steps.last().expect("steps").after;
    assert_eq!(
        end.devices["A"]
            .listed
            .get(&ListedAt::Device("d1".into()))
            .map(String::as_str),
        Some("other_name:X")
    );
    t
}

/// `t` with one more step, `event`, its snapshot the last one changed by
/// `change`.
fn push(t: &mut Trace, event: Event, change: impl Fn(&mut Snapshot)) {
    let mut after = t.steps.last().map_or(&t.start, |s| &s.after).clone();
    change(&mut after);
    t.steps.push(Step::new(event, after));
}

/// `A`'s disk with its `d1` (and all in it) moved to `d9`.
fn moved_d1(s: &mut Snapshot) {
    let d = s.devices.get_mut("A").expect("A");
    let mut tree: PathTree = (*d.tree).clone();
    let moved: Vec<String> = tree
        .entries
        .keys()
        .filter(|p| *p == "d1" || p.starts_with("d1/"))
        .cloned()
        .collect();
    for p in moved {
        let k = tree.entries.remove(&p).expect("the item");
        tree.entries.insert(format!("d9{}", &p[2..]), k);
    }
    d.tree = Shared::new(tree);
}

/// An engine step of `A` that moves its listed `d1` to `d9`.
fn engine_moves_d1(t: &mut Trace, drop_hearth_listing: bool) {
    push(
        t,
        Event::Engine {
            device: "A".into(),
            action: EngineAction::Disk("moved".into()),
        },
        |s| {
            moved_d1(s);
            if drop_hearth_listing {
                s.devices
                    .get_mut("A")
                    .expect("A")
                    .listed
                    .remove(&ListedAt::Hearth("X".into()));
            }
        },
    );
}

/// The words of I10's untouched rule for `A`'s listed `d1`.
const UNTOUCHED: &str = "listed item (other_name:X) left untouched";

/// An item whose pair stands (both listings through the run) is held
/// untouched, also where Hearth has since deleted the entry the device
/// has not yet heard of. The web deletes `X`; the wrong engine moves
/// `A`'s `d1` with both listings standing: reported. (In R42's scene the
/// device's `d1` is the end listed `other_name:X` and Hearth's `X` waits
/// `name_clash`: no Hearth listing points back at `d1`, so `pair_ended`
/// is never asked here. The twelfth review's mutant `pair-ended-any` is
/// pinned by [`a_refused_name_whose_pair_stands_is_held_untouched`].)
#[test]
fn an_item_whose_pair_stands_is_held_untouched() {
    let mut t = r42();
    push(
        &mut t,
        Event::Person {
            side: Side::Web,
            act: Act::Delete { path: "X".into() },
            applied: true,
        },
        |s| {
            let mut tree: PathTree = (*s.server.tree).clone();
            tree.entries.retain(|p, _| p != "X" && !p.starts_with("X/"));
            tree.ids.retain(|p, _| p != "X" && !p.starts_with("X/"));
            s.server.tree = Shared::new(tree);
        },
    );
    engine_moves_d1(&mut t, false);
    let found = all_found(&t);
    assert!(found.contains(UNTOUCHED), "{found}");
}

/// The twelfth review's note 7 and the lead's addendum: a pair that ended
/// because the engine dropped its Hearth listing, while Hearth still holds
/// the entry (nobody deleted it), lets the device item go nowhere: the
/// wrong engine moves `d1` and drops `X`'s listing: reported (cd3c5bd took
/// any ended listing for Hearth's delete, and was silent).
#[test]
fn a_pair_the_engine_dropped_is_no_delete_of_hearths_entry() {
    let mut t = r42();
    engine_moves_d1(&mut t, true);
    let found = all_found(&t);
    assert!(found.contains(UNTOUCHED), "{found}");
}

/// The twelfth review's mutant `waiting-any-listing`: I8 excuses rows only
/// under a mount's folder waiting at its old place (after a resync without
/// history), not under any folder with an `other_name` pair. `A` loses its
/// database; at the next settled point its row of `d1/f` is gone while
/// `d1` is still listed `other_name:X` (not a mount's place): reported.
#[test]
fn rows_under_an_other_name_folder_are_asked_after_a_resync() {
    let mut t = r42();
    push(
        &mut t,
        Event::Fault {
            device: "A".into(),
            fault: FaultOp::DbDeleted,
        },
        |_| {},
    );
    push(&mut t, Event::Settled, |s| {
        let d = s.devices.get_mut("A").expect("A");
        let mut synced: PathTree = (*d.synced).clone();
        synced.entries.remove("d1/f");
        synced.ids.remove("d1/f");
        d.synced = Shared::new(synced);
    });
    let found = all_found(&t);
    assert!(found.contains("the synced tree to record"), "{found}");
}

/// The file a fault `in-use` names is the one of the fault's own spelling
/// where the disk holds both names of one NFC path (NTFS keeps
/// `\u{c5}` and `\u{212b}` apart), never the first of them by sort (the
/// twelfth review's mutant `in-use-first-spelling`; every judge reads
/// the same function, so only it can tell).
#[test]
fn the_file_in_use_is_the_one_the_fault_spells() {
    let mut disk = PathTree::new();
    for name in ["d1/\u{c5}ngstr\u{f6}m", "d1/\u{212b}ngstr\u{f6}m"] {
        disk.entries.insert(
            name.into(),
            hearth_sync_model::tree::Kind::File {
                hash: "c1".into(),
                mtime: 0,
            },
        );
    }
    for name in ["d1/\u{c5}ngstr\u{f6}m", "d1/\u{212b}ngstr\u{f6}m"] {
        assert_eq!(
            hearth_sync_model::listing::file_in_use_spelled(&disk, name).as_deref(),
            Some(name)
        );
    }
}

/// A rename to a name Hearth refuses (a tab): the device keeps `d1/n3`
/// at its new name, listed `name_refused:control`, and Hearth's entry
/// stays at `d1/n3`, listed `other_name:` the device's path: a pair whose
/// Hearth end points back at the device's item, the shape `pair_ended`
/// reads (seed 58489).
const REFUSED: &str = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ext4 +0\n---\n\
    web mkdir \"d1\"\nweb create \"d1/n3\" c1\nsettle\n\
    \"A\" rename \"d1/n3\" \"d1/tab\\u{9}name\"\nsettle\n";

/// The device's end of [`REFUSED`]'s pair.
const KEPT: &str = "d1/tab\u{9}name";

/// The twelfth review's mutant `pair-ended-any` (every device item with an
/// `other_name` pair skipped by I10's untouched rule once its entry is
/// gone from Hearth, whether or not its pair ended): the web deletes
/// Hearth's end, and the wrong engine of `A`, which has not heard of it
/// (both listings stand through the run), moves the kept file: reported.
/// Only a pair that ended in the run lets the item go (seed 58489).
#[test]
fn a_refused_name_whose_pair_stands_is_held_untouched() {
    let mut t = run(
        &Scenario::parse(REFUSED).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let listed = &t.steps.last().expect("steps").after.devices["A"].listed;
    assert_eq!(
        listed
            .get(&ListedAt::Device(KEPT.into()))
            .map(String::as_str),
        Some("name_refused:control")
    );
    assert_eq!(
        listed.get(&ListedAt::Hearth("d1/n3".into())).cloned(),
        Some(format!("other_name:{KEPT}"))
    );
    push(
        &mut t,
        Event::Person {
            side: Side::Web,
            act: Act::Delete {
                path: "d1/n3".into(),
            },
            applied: true,
        },
        |s| {
            let mut tree: PathTree = (*s.server.tree).clone();
            tree.entries.remove("d1/n3");
            tree.ids.remove("d1/n3");
            s.server.tree = Shared::new(tree);
        },
    );
    push(
        &mut t,
        Event::Engine {
            device: "A".into(),
            action: EngineAction::Disk("moved".into()),
        },
        kept_file_moved,
    );
    let found = all_found(&t);
    assert!(
        found.contains("listed item (name_refused:control) left untouched"),
        "{found}"
    );
}

/// `A`'s disk with its kept file ([`KEPT`]) moved to `d1/moved`.
fn kept_file_moved(s: &mut Snapshot) {
    let d = s.devices.get_mut("A").expect("A");
    let mut tree: PathTree = (*d.tree).clone();
    let k = tree.entries.remove(KEPT).expect("the kept file");
    tree.entries.insert("d1/moved".into(), k);
    d.tree = Shared::new(tree);
}

/// The thirteenth review's mutant `pair-ended-entry-any` (a pair counted
/// ended once Hearth's `other_name` listing is gone, whether or not
/// Hearth deleted the entry): the wrong engine of `A` drops the listing
/// of Hearth's `d1/n3`, which stays on Hearth, and moves the kept file in
/// the same step. A pair that ended otherwise than by Hearth's delete
/// holds the item as before (the twelfth review's note 7): reported.
#[test]
fn a_refused_name_whose_hearth_listing_is_dropped_is_held_untouched() {
    let mut t = run(
        &Scenario::parse(REFUSED).expect("the scenario"),
        Mutant::None,
    );
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    push(
        &mut t,
        Event::Engine {
            device: "A".into(),
            action: EngineAction::Disk("moved".into()),
        },
        |s| {
            kept_file_moved(s);
            s.devices
                .get_mut("A")
                .expect("A")
                .listed
                .remove(&ListedAt::Hearth("d1/n3".into()));
        },
    );
    assert!(
        t.steps
            .last()
            .expect("steps")
            .after
            .server
            .tree
            .get("d1/n3")
            .is_some(),
        "the entry stays on Hearth"
    );
    let found = all_found(&t);
    assert!(
        found.contains("listed item (name_refused:control) left untouched"),
        "{found}"
    );
}
