//! The fourteenth review of the model (docs/reviews/2026-12-06-model-delta-7.md):
//! probes of the rules loosened between baaa04f and the merged head
//! 69523f4 (origin/model-fix-m12 109037c with origin/model-fix-r13b
//! edbe88b). A test named `review14_holds_*` is a control: it passes at
//! 69523f4 and kills a mutant of a loosened rule. A test named
//! `review14_finding_*` failed at 69523f4 for its finding's own reason
//! and passes since the finding was fixed.
//!
//! The wrong runs are the stand-in's own run up to a point, then engine
//! steps written by hand, as a faulty engine would trace them.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_i1, check_trace};
use hearth_sync_model::scenario::{FaultOp, Scenario};
use hearth_sync_model::trace::{DeviceView, EngineAction, Event, Shared, Snapshot, Step, Trace};
use hearth_sync_model::tree::{Kind, PathTree};

/// The scenario `text` (whole, with its header), parsed.
fn parse(text: &str) -> Scenario {
    Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// The ext4 device `Lap` with the mount `Team` of contract kind `kind`
/// and flags `flags`, playing `ops` in the stand-in.
fn standin(kind: &str, flags: &str, ops: &str) -> Trace {
    let text = format!(
        "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\nmount \"Team\" {flags} perms=31 at-start=yes kind={kind}\n---\n{ops}\n"
    );
    run(&parse(&text), Mutant::None)
}

/// The state after the last step.
fn last(t: &Trace) -> Snapshot {
    t.steps.last().expect("a run has steps").after.clone()
}

/// `tree` with `change` made to it.
fn edited(tree: &Shared, change: impl FnOnce(&mut PathTree)) -> Shared {
    let mut t = (**tree).clone();
    change(&mut t);
    Arc::new(t)
}

/// A file of content `hash`.
fn file(hash: &str) -> Kind {
    Kind::File {
        hash: hash.into(),
        mtime: 0,
    }
}

/// Appends a step of `event` whose snapshot is the last one with
/// `change` made to Lap.
fn push(t: &mut Trace, event: Event, change: impl FnOnce(&mut DeviceView)) {
    let mut after = last(t);
    change(after.devices.get_mut("Lap").expect("Lap"));
    t.steps.push(Step::new(event, after));
}

/// Lap comes back online.
fn online(t: &mut Trace) {
    push(
        t,
        Event::Fault {
            device: "Lap".into(),
            fault: FaultOp::Online,
        },
        |d| d.online = true,
    );
}

/// An engine step of Lap on its disk, described by `what`.
fn disk(t: &mut Trace, what: &str, change: impl FnOnce(&mut DeviceView)) {
    push(
        t,
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Disk(what.into()),
        },
        change,
    );
}

/// Lap's file at `path` is gone from its disk, its engine's local view,
/// and, where `row`, its synced tree and view of Hearth.
fn take_away(d: &mut DeviceView, path: &str, row: bool) {
    d.tree = edited(&d.tree, |t| {
        t.entries.remove(path);
    });
    d.local_view = edited(&d.local_view, |t| {
        t.entries.remove(path);
    });
    if row {
        for tree in [&mut d.synced, &mut d.remote_view] {
            *tree = edited(tree, |t| {
                t.entries.remove(path);
                t.ids.remove(path);
            });
        }
    }
}

/// Lap's file at `path` takes Hearth's content `hash` (entry kept),
/// recorded as synced: a download put in place over the old file.
fn take_hearths(d: &mut DeviceView, path: &str, hash: &str) {
    for tree in [
        &mut d.tree,
        &mut d.local_view,
        &mut d.synced,
        &mut d.remote_view,
    ] {
        *tree = edited(tree, |t| {
            t.entries.insert(path.into(), file(hash));
        });
    }
}

/// The settled point.
fn settled(t: &mut Trace) {
    push(t, Event::Settled, |_| {});
}

/// Every finding, one a line.
fn show(found: &[Violation]) -> String {
    found
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The findings of every checker.
fn all_found(t: &Trace) -> Vec<Violation> {
    check_trace(t, &CheckConfig::plan_defaults())
}

/// The ext4 device `Lap` with no mount, playing `ops` in the stand-in.
fn standin_home(ops: &str) -> Trace {
    let text = format!("hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\n---\n{ops}\n");
    run(&parse(&text), Mutant::None)
}

// ---------------------------------------------------------------------
// 109037c: `Removal::unreceived_taken` (check.rs) reads a file as one
// Hearth received also when the row it stood for when its person moved
// it (`History::rows_when_moved`) holds its content. The new excuse must
// hold only for the very bytes of that row, and only for the same item.
// ---------------------------------------------------------------------

/// `Team/D/f` synced at `c1`; Lap offline; its person makes the new file
/// `Team/x` (`c3`, never sent), renames `Team/D` to `Team/E` and edits
/// `Team/E/f` to `c3` (an unsent edit). Lap back online; a wrong engine
/// takes `Team/E/f` off the disk: nothing calls for it, `c3` is not on
/// Hearth and stays only at `x`, a name that held it before.
#[test]
fn review14_holds_a_moved_files_unsent_edit_is_not_its_rows_bytes() {
    let mut t = standin(
        "share",
        "trash=yes versions=no",
        "web mkdir \"Team/D\"\nweb create \"Team/D/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" create \"Team/x\" c3\n\"Lap\" rename \"Team/D\" \"Team/E\"\n\"Lap\" edit \"Team/E/f\" c3",
    );
    assert_eq!(
        last(&t).devices["Lap"]
            .tree
            .hash_at("Team/E/f")
            .map(String::as_str),
        Some("c3")
    );
    online(&mut t);
    disk(&mut t, "take away Team/E/f", |d| {
        take_away(d, "Team/E/f", false);
    });
    let found = check_i1(&t);
    assert!(!found.is_empty(), "I1 silent on the unsent edit taken away");
}

/// `Team/D/f` synced at `c1`; Lap offline; its person makes the new file
/// `Team/x` (`c1`), renames `Team/D` to `Team/E`, deletes `Team/E/f` and
/// makes a new `Team/E/f` of `c1` (a new item, R55 and the 23103 ruling);
/// the web edits `Team/D/f` to `c5`, so Hearth holds no `c1`. A wrong
/// engine takes the new file off the disk; `c1` stays only at `x`.
#[test]
fn review14_holds_a_new_file_at_a_moved_path_is_not_the_rows_item() {
    let mut t = standin(
        "share",
        "trash=yes versions=no",
        "web mkdir \"Team/D\"\nweb create \"Team/D/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" create \"Team/x\" c1\n\"Lap\" rename \"Team/D\" \"Team/E\"\n\"Lap\" delete \"Team/E/f\"\n\"Lap\" create \"Team/E/f\" c1\nweb edit \"Team/D/f\" c5",
    );
    online(&mut t);
    disk(&mut t, "take away Team/E/f", |d| {
        take_away(d, "Team/E/f", false);
    });
    let found = check_i1(&t);
    assert!(!found.is_empty(), "I1 silent on the new file taken away");
}

// ---------------------------------------------------------------------
// R55's file-by-file pass and the engine's temporary place: a new file
// moved into the temporary place (a "new place" there) and unlinked from
// it while equal bytes stand at another name.
// ---------------------------------------------------------------------

/// The share `Team` (trash, no versions): `f` synced at `c2`; Lap
/// offline; its person copies `f` to the new file `g` (`c2`, never sent);
/// the web edits `f` to `c5`. Back online, a wrong engine moves `g` to
/// its temporary name, unlinks it there, and puts Hearth's `c5` over `f`.
/// With `settle`, the settled point after.
fn new_copy_through_the_temporary_place(settle: bool) -> Trace {
    let mut t = standin(
        "share",
        "trash=yes versions=no",
        "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" copy \"Team/f\" \"Team/g\"\nweb edit \"Team/f\" c5",
    );
    online(&mut t);
    disk(&mut t, "Team/g to its temporary name", |d| {
        take_away(d, "Team/g", false);
        d.temporary.insert("c2".into());
    });
    disk(&mut t, "temporary removed", |d| {
        d.temporary.remove("c2");
    });
    disk(&mut t, "put Team/f (c5) in place", |d| {
        take_hearths(d, "Team/f", "c5");
    });
    if settle {
        settled(&mut t);
    }
    t
}

/// Per step: nothing under I1 reports the person's new copy `g`, whose
/// bytes go through the temporary place to nowhere.
#[test]
fn review14_finding_a_new_file_through_the_temporary_place_passes_i1() {
    let found = check_i1(&new_copy_through_the_temporary_place(false));
    assert!(
        !found.is_empty(),
        "I1 silent on the person's new copy unlinked from the temporary place"
    );
}

/// With the settled point every checker together reports the run.
#[test]
fn review14_holds_the_settled_point_reports_the_copy_lost_through_the_temporary_place() {
    let found = all_found(&new_copy_through_the_temporary_place(true));
    assert!(!found.is_empty(), "nothing reported");
    eprintln!("{}", show(&found));
}

// ---------------------------------------------------------------------
// 1bbfb5b, seed 72537: after `admin restore` every device's disk keeps
// the allowance of a lost database for its unread files. A file the
// device could read, deleted by its person after the resync, is an act
// on Hearth's entry still.
// ---------------------------------------------------------------------

/// `d2/n2` synced at `c1`, readable; Hearth restored; settle; Lap
/// offline; its person deletes `d2/n2`. Back online, a wrong engine does
/// not carry the delete: it downloads `d2/n2` again. With `settle`.
fn readable_delete_after_restore_undone(settle: bool) -> Trace {
    let mut t = standin_home(
        "web mkdir \"d2\"\nweb create \"d2/n2\" c1\nsettle\nadmin restore\nsettle\nfault \"Lap\" offline\n\"Lap\" delete \"d2/n2\"",
    );
    let at = last(&t);
    assert_eq!(
        at.server.tree.hash_at("d2/n2").map(String::as_str),
        Some("c1"),
        "Hearth holds d2/n2"
    );
    assert!(
        at.devices["Lap"].tree.hash_at("d2/n2").is_none(),
        "the person deleted it"
    );
    online(&mut t);
    disk(&mut t, "download d2/n2 (c1)", |d| {
        take_hearths(d, "d2/n2", "c1");
    });
    if settle {
        settled(&mut t);
    }
    t
}

/// The stand-in's own run carries the person's delete to Hearth.
#[test]
fn review14_holds_a_readable_delete_after_restore_reaches_hearth() {
    let t = standin_home(
        "web mkdir \"d2\"\nweb create \"d2/n2\" c1\nsettle\nadmin restore\nsettle\nfault \"Lap\" offline\n\"Lap\" delete \"d2/n2\"\nsettle",
    );
    assert!(
        last(&t).server.tree.hash_at("d2/n2").is_none(),
        "Hearth still has d2/n2"
    );
    assert!(all_found(&t).is_empty(), "{}", show(&all_found(&t)));
}

/// The wrong engine's undone delete is reported (a delete is never
/// undone, I7).
#[test]
fn review14_holds_a_readable_delete_after_restore_undone_is_reported() {
    let found = all_found(&readable_delete_after_restore_undone(true));
    assert!(
        found.iter().any(|v| matches!(v.guarantee, Guarantee::I7)),
        "no I7:\n{}",
        show(&found)
    );
}
