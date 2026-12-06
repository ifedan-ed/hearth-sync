//! The owner's ruling of 2026-12-06, "Hearth is source of truth", played
//! by the stand-in (tests/common) and judged by every checker.
//!
//! When a change came from Hearth (an edit, replace, move or delete made
//! on the web, by another device or behind Hearth's back), the device
//! takes Hearth's state. The device's synced content that such a change
//! replaced or removed is no loss, whatever the mount keeps: it is not put
//! in the computer's trash, and it is not held `no_trash` where the
//! computer has none. What stays protected is what Hearth never received:
//! a local edit keeps its conflict copy (I2), as before.
//!
//! Invariants of this file:
//!
//! - Every scenario here passes every checker, and then states the
//!   outcome the ruling names: Hearth's content on the device, nothing in
//!   the computer's trash, nothing listed; or, for a local edit, its
//!   conflict copy beside Hearth's content.
//! - Each companion with the old behaviour (a copy kept against Hearth's
//!   change) is a judged trace, not a stand-in mode: see check/tests.rs.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::name::parse_conflict_name;
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{Snapshot, Trace};
use hearth_sync_model::tree::base_name;

/// Plays `ops` on the ext4 device `Lap` with the share `Team` (the mount
/// line's settings are `team`), with `no_trash` making Lap's computer one
/// without a trash from the start, and requires that no checker objects.
fn play(team: &str, no_trash: bool, ops: &str) -> Trace {
    play_on("share", team, no_trash, ops)
}

/// As [`play`], with `Team` of contract kind `kind`.
fn play_on(kind: &str, team: &str, no_trash: bool, ops: &str) -> Trace {
    let fault = if no_trash {
        "fault \"Lap\" no-trash\n"
    } else {
        ""
    };
    let text = format!(
        "hearth-sync-scenario 2\nseed 0\ndevice \"Lap\" ext4 +0\nmount \"Team\" {team} perms=31 at-start=yes kind={kind}\n---\n{fault}{ops}\n"
    );
    let sc = Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let trace = run(&sc, Mutant::None);
    let found = check_trace(&trace, &CheckConfig::plan_defaults());
    assert!(
        found.is_empty(),
        "{text}\n{}",
        found
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
    trace
}

/// The state when the run ended.
fn end(trace: &Trace) -> &Snapshot {
    &trace.steps.last().expect("a run has steps").after
}

/// Asserts that Lap took Hearth's state with nothing kept: `path` holds
/// `content` on both sides, the computer's trash received nothing, and
/// nothing is listed.
fn took_hearths_state(t: &Trace, path: &str, content: &str) {
    let e = end(t);
    let lap = &e.devices["Lap"];
    assert_eq!(
        e.server.tree.hash_at(path).map(String::as_str),
        Some(content)
    );
    assert_eq!(lap.tree.hash_at(path).map(String::as_str), Some(content));
    assert_eq!(lap.trash, Vec::new(), "no copy in the computer's trash");
    assert!(lap.listed.is_empty(), "nothing listed: {:?}", lap.listed);
}

/// The engine's E85: a file synced with `c2` in a share that keeps no
/// versions; the web edits it to `c5` and moves it home. Lap follows the
/// move and takes `c5`; `c2` goes nowhere (before the ruling it went to
/// the computer's trash, or was held `no_trash`). On a computer with a
/// trash and on one without.
#[test]
fn e85_a_replace_in_a_share_without_versions_then_moved_home_takes_hearths_content() {
    for no_trash in [false, true] {
        let t = play(
            "trash=yes versions=no",
            no_trash,
            "web create \"Team/f\" c2\nsettle\nweb edit \"Team/f\" c5\nweb rename \"Team/f\" \"f\"\nsettle",
        );
        took_hearths_state(&t, "f", "c5");
        assert!(end(&t).devices["Lap"].tree.hash_at("Team/f").is_none());
    }
}

/// E85's sibling: the edit in the share, then the file's folder moved
/// home. The same: Hearth's content taken, no copy.
#[test]
fn e85_the_folder_moved_home_after_the_edit_takes_hearths_content() {
    for no_trash in [false, true] {
        let t = play(
            "trash=yes versions=no",
            no_trash,
            "web mkdir \"Team/d\"\nweb create \"Team/d/f\" c2\nsettle\nweb edit \"Team/d/f\" c5\nweb rename \"Team/d\" \"d\"\nsettle",
        );
        took_hearths_state(&t, "d/f", "c5");
    }
}

/// A delete on a share that keeps no trash, and a replace on one that
/// keeps no versions, while Lap is offline: Lap takes Hearth's state,
/// and the synced content leaves with nothing kept.
#[test]
fn a_delete_or_replace_on_hearth_where_nothing_is_kept_leaves_no_copy() {
    for no_trash in [false, true] {
        let deleted = play(
            "trash=no versions=no",
            no_trash,
            "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\nweb delete \"Team/f\"\nfault \"Lap\" online\nsettle",
        );
        let e = end(&deleted);
        assert!(e.devices["Lap"].tree.hash_at("Team/f").is_none());
        assert_eq!(e.devices["Lap"].trash, Vec::new());
        assert!(e.devices["Lap"].listed.is_empty());
        let replaced = play(
            "trash=no versions=no",
            no_trash,
            "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\nweb edit \"Team/f\" c5\nfault \"Lap\" online\nsettle",
        );
        took_hearths_state(&replaced, "Team/f", "c5");
    }
}

/// A backend edit (behind Hearth's back) on a share without versions:
/// Hearth's new content is Hearth's state too, and the device takes it.
#[test]
fn a_backend_edit_without_versions_is_taken_with_no_copy() {
    let t = play(
        "trash=yes versions=no",
        false,
        "web create \"Team/f\" c2\nsettle\nadmin backend-edit \"Team/f\" c5\nsettle",
    );
    took_hearths_state(&t, "Team/f", "c5");
}

/// What stays protected: Lap's person edited the file (`c7`, never sent)
/// before the web replaced it in a share without versions. The local
/// content is no synced content: it is kept as a conflict copy beside
/// Hearth's `c5`, on both sides, with or without a trash.
#[test]
fn a_local_edit_before_hearths_replace_keeps_its_conflict_copy() {
    for no_trash in [false, true] {
        let t = play(
            "trash=yes versions=no",
            no_trash,
            "web create \"Team/f\" c2\nsettle\nfault \"Lap\" offline\n\"Lap\" edit \"Team/f\" c7\nweb edit \"Team/f\" c5\nweb rename \"Team/f\" \"f\"\nfault \"Lap\" online\nsettle",
        );
        let e = end(&t);
        let lap = &e.devices["Lap"];
        assert_eq!(e.server.tree.hash_at("f").map(String::as_str), Some("c5"));
        assert_eq!(lap.tree.hash_at("f").map(String::as_str), Some("c5"));
        let copies = |tree: &hearth_sync_model::tree::PathTree| {
            tree.entries
                .iter()
                .filter(|(p, k)| {
                    k.hash().is_some_and(|h| h == "c7")
                        && parse_conflict_name(base_name(p)).is_some()
                })
                .count()
        };
        assert_eq!(copies(&lap.tree), 1, "{:?}", lap.tree.entries);
        assert_eq!(copies(&e.server.tree), 1, "{:?}", e.server.tree.entries);
    }
}

/// Seed 68361 (span 68000), as the run shrank it: a share that keeps a
/// trash and no versions; Lap offline, its computer without a trash; the
/// web renames the synced `Team/n2` (`c4`) to `Team/n3` and edits it to
/// `c16`. Before the ruling the stand-in held `c4` at `Team/n2`, listed
/// `no_trash`, and the settled outcome (Lap with `c16` at `Team/n3`) was
/// not reached: I7. Now Lap follows the rename and takes `c16`.
#[test]
fn seed_68361_hearths_rename_and_edit_are_taken_without_a_trash() {
    let text = "hearth-sync-scenario 2\nseed 68361\ndevice \"Lap\" ext4 +19800\nmount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\nweb create \"Team/n2\" c4\nfault \"Lap\" offline\nfault \"Lap\" no-trash\nweb rename \"Team/n2\" \"Team/n3\"\nweb edit \"Team/n3\" c16\nsettle\n";
    let sc = Scenario::parse(text).expect("the scenario");
    let t = run(&sc, Mutant::None);
    assert_eq!(
        check_trace(&t, &CheckConfig::plan_defaults())
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        Vec::<String>::new()
    );
    took_hearths_state(&t, "Team/n3", "c16");
}

/// R55 as amended: on outside storage (`external`, `remote`) a delete
/// where the storage keeps no trash, and a replace where it keeps no
/// versions, put the device's synced content in the computer's trash; a
/// computer without a trash keeps it at its name, listed `no_trash`.
#[test]
fn outside_storage_keeps_the_computers_trash() {
    for kind in ["external", "remote"] {
        let t = play_on(
            kind,
            "trash=no versions=no",
            false,
            "web create \"Team/a\" c1\nweb create \"Team/b\" c2\nsettle\nweb delete \"Team/a\"\nweb edit \"Team/b\" c3\nsettle",
        );
        let lap = &end(&t).devices["Lap"];
        assert!(
            lap.trash.contains(&("Team/a".into(), "c1".into())),
            "{kind}: {:?}",
            lap.trash
        );
        assert!(
            lap.trash.contains(&("Team/b".into(), "c2".into())),
            "{kind}: {:?}",
            lap.trash
        );
        assert_eq!(lap.tree.hash_at("Team/b").map(String::as_str), Some("c3"));
        let held = play_on(
            kind,
            "trash=no versions=no",
            true,
            "web create \"Team/a\" c1\nsettle\nweb delete \"Team/a\"\nsettle",
        );
        let lap = &end(&held).devices["Lap"];
        assert_eq!(lap.tree.hash_at("Team/a").map(String::as_str), Some("c1"));
        assert_eq!(
            lap.listed
                .get(&hearth_sync_model::trace::ListedAt::Device("Team/a".into()))
                .map(String::as_str),
            Some("no_trash")
        );
    }
}
