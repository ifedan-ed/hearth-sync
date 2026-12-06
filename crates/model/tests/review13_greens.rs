//! The thirteenth review of the model (docs/reviews/2026-12-06-model-delta-6.md):
//! wrong runs around the owner's R55/R56 ("Hearth is source of truth";
//! the computer's trash only on outside storage) that the checkers at
//! 808a3f1 are silent on. Each probe is an ignored test that fails at
//! 808a3f1 for its finding's own reason; each control (named
//! `review13_holds_*`) passes there.
//!
//! The wrong runs are the stand-in's own run up to a point, then engine
//! steps written by hand (`Event::Engine` with `EngineAction::Disk`), as a
//! faulty engine would trace them.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Mutant, run};
use hearth_sync_model::check::{
    CheckConfig, Guarantee, Violation, check_i1, check_i4_i5, check_trace,
};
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

// ---------------------------------------------------------------------
// Finding 1: `Removal::changed_on_hearth` (check.rs:2830) excuses a
// content by its entry's synced row, while the content-based "under
// another name on the device" pass (check.rs:2698, `now.contains(h)`)
// lets an earlier step take away a new file holding the same bytes. The
// new file is one Hearth never received (R55's protected case; the
// lead's 23103 ruling: a new file with a new identity is a new item).
// ---------------------------------------------------------------------

/// The share `Team` (primary store, trash on, versions `versions`): `f`
/// synced at `c2`; Lap offline, its person copies `f` to the new file
/// `g` (`c2`, never sent); the web edits `f` to `c5`. The wrong engine
/// then takes `g` off the disk (nothing calls for it: no entry, no
/// change on Hearth) and puts Hearth's `c5` over `f`. With
/// `settle`, the run is declared settled after.
fn copy_taken_then_original_replaced(versions: bool, settle: bool) -> Trace {
    let flags = format!("trash=yes versions={}", if versions { "yes" } else { "no" });
    let mut t = standin(
        "share",
        &flags,
        "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" create \"Team/g\" c2\nweb edit \"Team/f\" c5",
    );
    assert_eq!(
        last(&t).devices["Lap"]
            .tree
            .hash_at("Team/g")
            .map(String::as_str),
        Some("c2"),
        "the person's copy is on the disk before the wrong steps"
    );
    online(&mut t);
    disk(&mut t, "take away Team/g", |d| {
        take_away(d, "Team/g", false)
    });
    disk(&mut t, "put Team/f (c5) in place", |d| {
        take_hearths(d, "Team/f", "c5")
    });
    if settle {
        settled(&mut t);
    }
    t
}

/// Finding 1, per step: I1 (sync.md 2 as R55 words it: "The engine
/// removes or replaces a file on a device only when its content is the
/// synced content of that entry ... and Hearth's state calls for it")
/// is broken by the step that takes away `g`, and the person's bytes then
/// leave the device with no report: the first step passes because `f`
/// still holds `c2`, the second because Hearth changed `f`'s entry.
#[test]
#[ignore = "review13 finding 1: fails at 808a3f1"]
fn review13_finding_1_a_new_files_bytes_pass_as_hearths_choice() {
    let silent: Vec<bool> = [false, true]
        .into_iter()
        .filter(|versions| {
            check_i1(&copy_taken_then_original_replaced(*versions, false)).is_empty()
        })
        .collect();
    assert!(
        silent.is_empty(),
        "I1 silent on the person's new file taken away, versions: {silent:?}"
    );
}

/// Finding 1, the whole run: with the settled point, on a share without
/// versions (`c2` is then nowhere), every checker together.
#[test]
#[ignore = "review13 finding 1 (whole run): see the review for its result at 808a3f1"]
fn review13_finding_1_the_whole_run_reports_the_lost_copy() {
    for versions in [false, true] {
        let t = copy_taken_then_original_replaced(versions, true);
        let found = all_found(&t);
        assert!(
            found
                .iter()
                .any(|v| matches!(v.guarantee, Guarantee::I1 | Guarantee::I2)),
            "versions={versions}: nothing under I1 or I2:\n{}",
            show(&found)
        );
    }
}

/// Finding 1's control: the same wrong engine taking `g` away when `f`
/// does not hold the same bytes (`g` is `c3`) is reported under I1 or I2.
#[test]
fn review13_holds_finding_1_a_new_file_of_its_own_bytes_is_reported() {
    let mut t = standin(
        "share",
        "trash=yes versions=no",
        "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" create \"Team/g\" c3\nweb edit \"Team/f\" c5",
    );
    online(&mut t);
    disk(&mut t, "take away Team/g", |d| {
        take_away(d, "Team/g", false)
    });
    let found = check_i1(&t);
    assert!(!found.is_empty(), "I1 silent");
}

// ---------------------------------------------------------------------
// Finding 2: `ServerView::on_outside_storage` (trace.rs:543) reads the
// kind from the mount at the row's path in Hearth's tree before the step
// and from the entry's place now. Once Hearth moved the outside mount
// (contract (o), `admin mount-move`) and removed the entry, neither finds
// it: the row's old path is in home, the entry has no place. The removal
// is then excused as Hearth's choice on primary storage (check.rs:2846).
// ---------------------------------------------------------------------

/// External storage `Team` (no trash, no versions, as sync-api 4 has
/// it): `f` synced at `c1`; Lap offline; Hearth removes `f` (`removal`:
/// the web's delete, final there, or the backend's, `deleted`), then the
/// mount is moved to `Ext`. Lap, back, unlinks `Team/f` before it reads
/// the mount's move: no copy in the computer's trash.
fn outside_removal_after_mount_move(removal: &str) -> Trace {
    let mut t = standin(
        "external",
        "trash=no versions=no",
        &format!(
            "web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n{removal} \"Team/f\"\nadmin mount-move \"Team\" \"Ext\""
        ),
    );
    let s = last(&t);
    assert!(s.server.mounts.contains_key("Ext"), "{:?}", s.server.mounts);
    assert_eq!(
        s.devices["Lap"]
            .synced
            .hash_at("Team/f")
            .map(String::as_str),
        Some("c1")
    );
    online(&mut t);
    disk(&mut t, "take away Team/f (unlinked)", |d| {
        take_away(d, "Team/f", true);
    });
    t
}

/// Finding 2: R56 (sync.md 2, I1: "on outside storage, for a replace
/// without `versions` or a removal without `trash`, it is in the
/// device's trash") is not checked once the mount has moved.
#[test]
fn review13_finding_2_an_outside_removal_after_the_mount_moved_needs_the_trash() {
    let silent: Vec<&str> = ["web delete", "admin backend-delete"]
        .into_iter()
        .filter(|removal| check_i1(&outside_removal_after_mount_move(removal)).is_empty())
        .collect();
    assert!(
        silent.is_empty(),
        "I1 silent on an unlinked file of outside storage after: {silent:?}"
    );
}

/// Finding 2's control: the same unlink with the mount where it was is
/// reported under I1.
#[test]
fn review13_holds_finding_2_an_outside_removal_in_place_needs_the_trash() {
    let mut t = standin(
        "external",
        "trash=no versions=no",
        "web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\nweb delete \"Team/f\"",
    );
    online(&mut t);
    disk(&mut t, "take away Team/f (unlinked)", |d| {
        take_away(d, "Team/f", true);
    });
    assert!(!check_i1(&t).is_empty(), "I1 silent");
}

/// Finding 2, the stand-in's own run of the same scenario to the settled
/// point: what it does with `c1`. It puts it in the computer's trash, or
/// the run is reported.
#[test]
fn review13_finding_2_the_standin_trashes_an_outside_removal_after_a_mount_move() {
    let mut lost = Vec::new();
    for removal in ["web delete", "admin backend-delete"] {
        let t = standin(
            "external",
            "trash=no versions=no",
            &format!(
                "web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n{removal} \"Team/f\"\nadmin mount-move \"Team\" \"Ext\"\nfault \"Lap\" online\nsettle"
            ),
        );
        let lap = &last(&t).devices["Lap"];
        let found = all_found(&t);
        if !lap.trash.iter().any(|(_, h)| h == "c1") && found.is_empty() {
            lost.push(format!(
                "{removal}: c1 neither in the trash ({:?}) nor reported; disk {:?}",
                lap.trash, lap.tree.entries
            ));
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

// ---------------------------------------------------------------------
// Probe 3 (a control): the conflict copy after an unsynced edit meets a
// Hearth replace, on a share without versions.
// ---------------------------------------------------------------------

/// Lap's person edits the synced `f` (`c2`) to `c7` offline; the web
/// edits it to `c5`. The wrong engine puts `c5` over `f` with no
/// conflict copy. Reported (I2 at the step).
#[test]
fn review13_holds_an_unsynced_edit_overwritten_by_hearths_replace_is_reported() {
    let mut t = standin(
        "share",
        "trash=yes versions=no",
        "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" edit \"Team/f\" c7\nweb edit \"Team/f\" c5",
    );
    online(&mut t);
    disk(&mut t, "put Team/f (c5) in place", |d| {
        take_hearths(d, "Team/f", "c5")
    });
    let found = all_found(&t);
    assert!(
        found
            .iter()
            .any(|v| matches!(v.guarantee, Guarantee::I1 | Guarantee::I2)),
        "{}",
        show(&found)
    );
}

/// Finding 1's second form: the unsynced edit `c7` of `f` equals the
/// synced content of another file `g`, which the web also replaced. The
/// wrong engine puts `c5` over `f` with no conflict copy (`c7` is still
/// at `g`), then `c9` over `g` (`g`'s entry changed on Hearth); with
/// `settle`, the run is declared settled after.
fn edit_equal_to_another_synced_file(settle: bool) -> Trace {
    let mut t = standin(
        "share",
        "trash=yes versions=no",
        "web create \"Team/f\" c2\nweb create \"Team/g\" c7\nsettle\nfault \"Lap\" offline\n\"Lap\" edit \"Team/f\" c7\nweb edit \"Team/f\" c5\nweb edit \"Team/g\" c9",
    );
    online(&mut t);
    disk(&mut t, "put Team/f (c5) in place", |d| {
        take_hearths(d, "Team/f", "c5")
    });
    disk(&mut t, "put Team/g (c9) in place", |d| {
        take_hearths(d, "Team/g", "c9")
    });
    if settle {
        settled(&mut t);
    }
    t
}

/// Finding 1's second form, at the steps: the person's edit is gone, and
/// I1 and I2 are silent at both steps.
#[test]
#[ignore = "review13 finding 1 (an edit): fails at 808a3f1"]
fn review13_finding_1_an_edit_equal_to_another_synced_file_passes() {
    let found = all_found(&edit_equal_to_another_synced_file(false));
    assert!(
        found
            .iter()
            .any(|v| matches!(v.guarantee, Guarantee::I1 | Guarantee::I2)),
        "nothing under I1 or I2:\n{}",
        show(&found)
    );
}

/// Finding 1's second form, the whole run to its settled point.
#[test]
#[ignore = "review13 finding 1 (an edit, whole run): see the review for its result at 808a3f1"]
fn review13_finding_1_an_edit_equal_to_another_synced_file_whole_run() {
    let found = all_found(&edit_equal_to_another_synced_file(true));
    assert!(
        found
            .iter()
            .any(|v| matches!(v.guarantee, Guarantee::I1 | Guarantee::I2)),
        "nothing under I1 or I2:\n{}",
        show(&found)
    );
}

// ---------------------------------------------------------------------
// Finding 3: R19's excuse is given to the first download after a
// `corrupt <n>` fault (check.rs:4746-4757, `to_alter`), whatever `n`; the
// scenario defines the fault as "The n-th download's bytes are altered in
// flight" (scenario.rs:311), and the simulator arms the n-th read
// (`arm_corrupt_read(n)`, n from 1 to 3).
// ---------------------------------------------------------------------

/// A's downloads of `G` (`c7`, hash known), then of `F`, a file whose
/// hash Hearth does not know (R19), with no fault in the stand-in's run.
const G_THEN_HASH_NULL_F: &str = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ext4 +0\n---\n\
    web create \"G\" c7\nsettle\n\
    web mkdir \"F\"\nsettle\nadmin backend-retype \"F\" c1\nsettle\n";

/// The run of [`G_THEN_HASH_NULL_F`] with `fault A corrupt <n>` told
/// before step `at`, and `F`'s download holding `altered` from the step
/// that put it in place (on disk and in its row): the bytes the fault
/// altered in flight.
fn corrupt_then_altered_f(n: u32, at: usize, altered: &str) -> Trace {
    let mut t = run(&parse(G_THEN_HASH_NULL_F), Mutant::None);
    let before = t.before(at).clone();
    t.steps.insert(
        at,
        Step::new(
            Event::Fault {
                device: "A".into(),
                fault: FaultOp::Corrupt(n),
            },
            before,
        ),
    );
    let placed = (0..t.steps.len())
        .find(|i| {
            t.steps[*i]
                .after
                .device("A")
                .is_some_and(|d| d.tree.hash_at("F").is_some_and(|h| h == "c1"))
        })
        .expect("the download of F");
    for step in &mut t.steps[placed..] {
        let d = step.after.devices.get_mut("A").expect("A");
        for tree in [&mut d.tree, &mut d.synced] {
            if tree.hash_at("F").is_some_and(|h| h == "c1") {
                *tree = edited(tree, |t| {
                    t.entries.insert("F".into(), file(altered));
                });
            }
        }
    }
    t
}

/// The step before which `G`'s download is done and `F`'s not begun.
fn between_downloads(t: &Trace) -> usize {
    (0..t.steps.len())
        .find(|i| {
            t.steps[*i]
                .after
                .device("A")
                .is_some_and(|d| d.tree.hash_at("G").is_some())
        })
        .expect("the download of G")
        + 1
}

/// Finding 3 (a false red): `corrupt 2` told before both downloads alters
/// the second, `F`'s; the altered bytes of a hash-null entry are what R19
/// accepts. The checker gives the excuse to `G`'s download and reports
/// `F` under I5.
#[test]
#[ignore = "review13 finding 3: fails at 808a3f1"]
fn review13_finding_3_corrupt_n_alters_the_nth_download() {
    let t = corrupt_then_altered_f(2, 0, "c1-altered");
    let found = check_i4_i5(&t);
    assert!(found.is_empty(), "{}", show(&found));
}

/// Finding 3's control: `corrupt 1` told after `G`'s download, before
/// `F`'s, gives `F` the excuse.
#[test]
fn review13_holds_finding_3_corrupt_1_before_the_download_excuses_it() {
    let plain = run(&parse(G_THEN_HASH_NULL_F), Mutant::None);
    let t = corrupt_then_altered_f(1, between_downloads(&plain), "c1-altered");
    let found = check_i4_i5(&t);
    assert!(found.is_empty(), "{}", show(&found));
}
