//! The scenarios the rulings of sync.md 3.17 name as their tests, played
//! by the stand-in (tests/common), which takes the model's own outcome.
//! Each test states the ruling's sentence as facts about the run: what
//! Hearth and the device hold when it has settled, what was listed, what
//! was never sent. The simulator plays the same scenarios against the
//! engine; where the two end differently, one of them does not follow
//! the ruling.
//!
//! Invariants of this file:
//!
//! - Every scenario here passes every checker (the model must not fail
//!   its own judge), and then states the ruling's outcome exactly.
//! - A test quotes the ruling it holds; a scenario is changed only with
//!   the ruling.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{
    EngineAction, Event, ListedAt, Request, RequestKind, Snapshot, Trace, WriteOp,
};
use hearth_sync_model::tree::Kind;

const DEVICE: &str = "A";

/// Plays `ops` on one ext4 device named `A` and the home mount, and
/// requires that no checker objects.
fn play(ops: &str) -> Trace {
    let text = format!("hearth-sync-scenario 1\nseed 0\ndevice \"A\" ext4 +0\n---\n{ops}\n");
    let sc = Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let trace = run(&sc, Mutant::None);
    let found = check_trace(&trace, &CheckConfig::plan_defaults());
    assert!(
        found.is_empty(),
        "\n{}",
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

/// Every request the device made, in order.
fn requests(trace: &Trace) -> Vec<&Request> {
    trace
        .steps
        .iter()
        .filter_map(|step| match &step.event {
            Event::Engine {
                action: EngineAction::Request(r),
                ..
            } => Some(r),
            _ => None,
        })
        .collect()
}

/// Whether any request of the run was about `path` on Hearth.
fn touched(trace: &Trace, path: &str) -> bool {
    requests(trace).iter().any(|r| match &r.kind {
        RequestKind::Download { path: p, .. } | RequestKind::Upload { path: p, .. } => p == path,
        RequestKind::Write(w) => w.path == path || matches!(&w.op, WriteOp::Move(to) if to == path),
        _ => false,
    })
}

fn hearth(s: &Snapshot, path: &str) -> Option<String> {
    s.server.tree.hash_at(path).cloned()
}

fn disk(s: &Snapshot, path: &str) -> Option<String> {
    s.devices[DEVICE].tree.hash_at(path).cloned()
}

const REPORT: &str = "web create \"report.txt\" c1\nsettle\n";

/// Whether what Hearth's writes kept of any entry holds `content` (its
/// versions or its trash, R52).
fn kept(s: &Snapshot, content: &str) -> bool {
    s.server.kept.values().any(|k| k.contains(content))
}

/// R21, test (a): "the device renames synced `report.txt` to
/// `report.tmp`: settled, Hearth's trash holds the entry, Hearth's tree
/// has neither name, the device holds `report.tmp` byte for byte,
/// nothing is listed."
#[test]
fn r21_a_renamed_to_an_ignored_name_on_the_device() {
    let t = play(&format!(
        "{REPORT}\"A\" rename \"report.txt\" \"report.tmp\"\nsettle"
    ));
    let s = end(&t);
    assert!(kept(s, "c1"));
    assert!(s.server.tree.entries.is_empty());
    assert_eq!(disk(s, "report.tmp"), Some("c1".into()));
    assert_eq!(disk(s, "report.txt"), None);
    assert!(s.devices[DEVICE].listed.is_empty());
    assert!(!touched(&t, "report.tmp"));
}

/// R21, test (b), as R52 amended it: "the web renames it so: the
/// device's `report.txt` is gone from the device, Hearth has
/// `report.tmp` with its content, the device never downloads it." (Its
/// content is a current file on Hearth: nothing goes to the computer's
/// trash.)
#[test]
fn r21_b_renamed_to_an_ignored_name_on_hearth() {
    let t = play(&format!(
        "{REPORT}web rename \"report.txt\" \"report.tmp\"\nsettle"
    ));
    let s = end(&t);
    assert_eq!(s.devices[DEVICE].trash, Vec::<(String, String)>::new());
    assert!(s.devices[DEVICE].tree.entries.is_empty());
    assert_eq!(hearth(s, "report.tmp"), Some("c1".into()));
    assert!(s.devices[DEVICE].listed.is_empty());
    assert!(!touched(&t, "report.tmp"));
}

/// R21, test (c): "as (b) with an edit on the device not yet sent:
/// Hearth ends with `report.tmp` and a new `report.txt` holding the
/// edit."
#[test]
fn r21_c_renamed_to_an_ignored_name_on_hearth_against_an_unsent_edit() {
    let t = play(&format!(
        "{REPORT}fault \"A\" offline\n\
         web rename \"report.txt\" \"report.tmp\"\n\
         \"A\" edit \"report.txt\" c2\n\
         fault \"A\" online\nsettle"
    ));
    let s = end(&t);
    assert_eq!(hearth(s, "report.tmp"), Some("c1".into()));
    assert_eq!(hearth(s, "report.txt"), Some("c2".into()));
    assert_eq!(disk(s, "report.txt"), Some("c2".into()));
    assert_eq!(disk(s, "report.tmp"), None);
    assert!(!touched(&t, "report.tmp"));
}

/// R21 part 2: "renamed out of an ignored name, on either side: a
/// creation, by the creation rows."
#[test]
fn r21_renamed_out_of_an_ignored_name_is_a_creation() {
    let t = play(
        "\"A\" create \"draft.tmp\" c1\nsettle\n\
         \"A\" rename \"draft.tmp\" \"draft.txt\"\nsettle",
    );
    let s = end(&t);
    assert_eq!(hearth(s, "draft.txt"), Some("c1".into()));
    assert_eq!(hearth(s, "draft.tmp"), None);
    assert!(!touched(&t, "draft.tmp"));
}

/// R21, test (d): "a folder on Hearth holds `a.txt` and a web-made
/// `Thumbs.db`; the device deletes its folder: `a.txt` is in the trash,
/// the folder and `Thumbs.db` are on Hearth, the folder is back on the
/// device and listed, and no folder delete was sent."
#[test]
fn r21_d_a_folder_is_not_deleted_over_litter_the_device_never_had() {
    let t = play(
        "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nweb create \"d/Thumbs.db\" c2\nsettle\n\
         \"A\" delete \"d\"\nsettle",
    );
    let s = end(&t);
    assert!(kept(s, "c1"));
    assert_eq!(hearth(s, "d/a.txt"), None);
    assert_eq!(hearth(s, "d/Thumbs.db"), Some("c2".into()));
    let device = &s.devices[DEVICE];
    assert!(device.tree.get("d").is_some_and(Kind::is_folder));
    assert_eq!(device.tree.entries.len(), 1);
    assert_eq!(
        device
            .listed
            .get(&ListedAt::Device("d".into()))
            .map(String::as_str),
        Some("kept_for_ignored")
    );
    assert_eq!(device.listed.len(), 1);
    let folder_deleted = requests(&t)
        .iter()
        .any(|r| matches!(&r.kind, RequestKind::Write(w) if w.op == WriteOp::DeleteFolder));
    assert!(!folder_deleted);
}

/// R21, test (e): "a web-made `x.hearthtmp`: listed `engine_name`,
/// never downloaded; a device-made one: not listed, never uploaded."
#[test]
fn r21_e_the_engines_own_names_on_each_side() {
    let t = play("web create \"x.hearthtmp\" c1\n\"A\" create \"y.hearthtmp\" c2\nsettle");
    let s = end(&t);
    let device = &s.devices[DEVICE];
    assert_eq!(
        device
            .listed
            .get(&ListedAt::Hearth("x.hearthtmp".into()))
            .map(String::as_str),
        Some("engine_name")
    );
    assert_eq!(device.listed.len(), 1);
    assert_eq!(disk(s, "x.hearthtmp"), None);
    assert_eq!(disk(s, "y.hearthtmp"), Some("c2".into()));
    assert_eq!(hearth(s, "y.hearthtmp"), None);
    assert!(!touched(&t, "x.hearthtmp") && !touched(&t, "y.hearthtmp"));
}

/// R21 parts 1 and 2 together: an item Hearth renames to one of the
/// engine's own names is, for this device, deleted on Hearth like one
/// renamed to any ignored name (the two patterns are in every root's
/// list), and the entry is listed where it now is. An edit made on the
/// device wins (row B) and goes up as a new file under the old name.
#[test]
fn r21_renamed_to_an_engine_name_on_hearth_against_an_unsent_edit() {
    let t = play(&format!(
        "{REPORT}fault \"A\" offline\n\
         web rename \"report.txt\" \"report.hearthtmp\"\n\
         \"A\" edit \"report.txt\" c2\n\
         fault \"A\" online\nsettle"
    ));
    let s = end(&t);
    assert_eq!(hearth(s, "report.hearthtmp"), Some("c1".into()));
    assert_eq!(hearth(s, "report.txt"), Some("c2".into()));
    assert_eq!(disk(s, "report.txt"), Some("c2".into()));
    assert_eq!(
        s.devices[DEVICE]
            .listed
            .get(&ListedAt::Hearth("report.hearthtmp".into()))
            .map(String::as_str),
        Some("engine_name")
    );
    assert!(!touched(&t, "report.hearthtmp"));
}

/// R22, test restore-rollback: "a file edited and synced after the
/// backup, then `admin restore`: settled, both contents are on Hearth
/// and on the device, one as a conflict copy, and at no step was either
/// content in none of the real names of the device and of Hearth."
#[test]
fn r22_restore_rollback_keeps_both_contents() {
    let t = play(&format!(
        "{REPORT}\"A\" edit \"report.txt\" c2\nadmin restore\nsettle"
    ));
    let s = end(&t);
    for side in [&s.server.tree, &s.devices[DEVICE].tree] {
        assert!(side.holds("c1") && side.holds("c2"));
        assert_eq!(side.entries.len(), 2);
    }
    // Hearth's keeps the name; the device's is the copy.
    assert_eq!(hearth(s, "report.txt"), Some("c1".into()));
    // From the restore on (before it, the person's own edit replaced c1,
    // which Hearth's versions keep).
    let restore = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Admin(_)))
        .expect("the restore");
    let mut seen = std::collections::BTreeSet::new();
    for step in &t.steps[restore..] {
        let d = &step.after.devices[DEVICE];
        for h in ["c1", "c2"] {
            let at_real_names = d.tree.holds(h) || step.after.server.tree.holds(h);
            if at_real_names {
                seen.insert(h);
            }
            assert!(
                at_real_names || !seen.contains(h),
                "{h} was at no real name of the device or of Hearth"
            );
        }
    }
}

/// R13 (and R22 part 2 for a mount): a delete made on the device and
/// not sent before the database was lost is not known as one any more;
/// "the files come back".
#[test]
fn r13_a_delete_not_sent_before_the_database_was_lost_comes_back() {
    let t = play(&format!(
        "{REPORT}fault \"A\" offline\n\"A\" delete \"report.txt\"\n\
         fault \"A\" db-deleted\nfault \"A\" online\nsettle"
    ));
    let s = end(&t);
    assert_eq!(hearth(s, "report.txt"), Some("c1".into()));
    assert_eq!(disk(s, "report.txt"), Some("c1".into()));
}

/// R25, the simulator's test: "settle, a recorded network change: the
/// device's only request is one `/sync/wait`."
#[test]
fn r25_a_network_change_at_a_settled_point_is_answered_by_one_wait() {
    let t = play(&format!("{REPORT}fault \"A\" network-change\nsettle"));
    let change = t
        .steps
        .iter()
        .position(|step| {
            matches!(
                &step.event,
                Event::Fault {
                    fault: hearth_sync_model::scenario::FaultOp::NetworkChange,
                    ..
                }
            )
        })
        .expect("the network change is a step");
    let after: Vec<&RequestKind> = t.steps[change + 1..]
        .iter()
        .take_while(|step| !matches!(step.event, Event::Settled))
        .filter_map(|step| match &step.event {
            Event::Engine {
                action: EngineAction::Request(r),
                ..
            } => Some(&r.kind),
            _ => None,
        })
        .collect();
    assert_eq!(after, vec![&RequestKind::Wait]);
}

/// Plays `ops` with the device and mount lines `header`, and requires
/// that no checker objects.
fn play_with(header: &str, ops: &str) -> Trace {
    let text = format!("hearth-sync-scenario 1\nseed 0\n{header}\n---\n{ops}\n");
    let sc = Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let trace = run(&sc, Mutant::None);
    let found = check_trace(&trace, &CheckConfig::plan_defaults());
    assert!(
        found.is_empty(),
        "\n{}",
        found
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
    trace
}

/// The writes of the run, in order.
fn writes(trace: &Trace) -> Vec<&hearth_sync_model::trace::Write> {
    requests(trace)
        .into_iter()
        .filter_map(|r| match &r.kind {
            RequestKind::Write(w) => Some(w),
            _ => None,
        })
        .collect()
}

const NTFS: &str = "device \"A\" ntfs +0";

/// R42, clash-rename and clash-rename-freed: "after the web renames
/// `x.txt` to `REPORT.TXT` beside the device's `report.txt` on NTFS, the
/// device holds both files byte for byte under `x.txt` and `report.txt`,
/// both listings stand, no file was removed from the device, and an edit
/// of `x.txt` made on the device arrives in Hearth's `REPORT.TXT`"; "the
/// device then deletes its `report.txt`: its `x.txt` becomes
/// `REPORT.TXT` and nothing is listed."
#[test]
fn r42_clash_rename_and_freed() {
    let ops = "web create \"x.txt\" c1\nweb create \"report.txt\" c5\nsettle\n\
               web rename \"x.txt\" \"REPORT.TXT\"\nsettle\n\
               \"A\" edit \"x.txt\" c7\nsettle";
    let t = play_with(NTFS, ops);
    let s = end(&t);
    assert_eq!(disk(s, "x.txt"), Some("c7".into()));
    assert_eq!(disk(s, "report.txt"), Some("c5".into()));
    assert_eq!(hearth(s, "REPORT.TXT"), Some("c7".into()));
    let listed = &s.devices[DEVICE].listed;
    assert_eq!(
        listed
            .get(&ListedAt::Hearth("REPORT.TXT".into()))
            .map(String::as_str),
        Some("name_clash")
    );
    assert_eq!(
        listed
            .get(&ListedAt::Device("x.txt".into()))
            .map(String::as_str),
        Some("other_name:REPORT.TXT")
    );
    let freed = play_with(NTFS, &format!("{ops}\n\"A\" delete \"report.txt\"\nsettle"));
    let s = end(&freed);
    assert_eq!(disk(s, "REPORT.TXT"), Some("c7".into()));
    assert_eq!(disk(s, "x.txt"), None);
    assert!(s.devices[DEVICE].listed.is_empty());
}

/// R43, kept-folder-returns: "the device holds a synced `build/` with a
/// synced `old.txt` and a `Thumbs.db` it made; the web deletes `build`,
/// then makes a new `build` holding `a.txt`: settled, the device's
/// `build/` holds `a.txt` and the same `Thumbs.db`, `old.txt` is gone
/// from the device and is in Hearth's trash, nothing is listed, and
/// Hearth's `build` holds `a.txt` alone."
#[test]
fn r43_kept_folder_returns() {
    let t = play(
        "web mkdir \"build\"\nweb create \"build/old.txt\" c1\nsettle\n\
         \"A\" create \"build/Thumbs.db\" c9\nsettle\n\
         fault \"A\" offline\n\
         web delete \"build\"\nweb mkdir \"build\"\nweb create \"build/a.txt\" c2\n\
         fault \"A\" online\nsettle",
    );
    let s = end(&t);
    assert_eq!(disk(s, "build/a.txt"), Some("c2".into()));
    assert_eq!(disk(s, "build/Thumbs.db"), Some("c9".into()));
    assert_eq!(disk(s, "build/old.txt"), None);
    assert!(kept(s, "c1"));
    assert!(s.devices[DEVICE].listed.is_empty());
    assert_eq!(hearth(s, "build/a.txt"), Some("c2".into()));
    assert_eq!(hearth(s, "build/Thumbs.db"), None);
}

/// R43, kept-folder-file: "the web instead creates a file `build`: it is
/// on Hearth under that name, listed `name_clash` on the device, never
/// renamed, and the folder is as it was."
#[test]
fn r43_kept_folder_file() {
    let t = play(
        "web mkdir \"build\"\nweb create \"build/old.txt\" c1\nsettle\n\
         \"A\" create \"build/Thumbs.db\" c9\nsettle\n\
         fault \"A\" offline\n\
         web delete \"build\"\nweb create \"build\" c3\n\
         fault \"A\" online\nsettle",
    );
    let s = end(&t);
    assert_eq!(hearth(s, "build"), Some("c3".into()));
    assert_eq!(disk(s, "build/Thumbs.db"), Some("c9".into()));
    assert_eq!(
        s.devices[DEVICE]
            .listed
            .get(&ListedAt::Hearth("build".into()))
            .map(String::as_str),
        Some("name_clash")
    );
    assert!(!writes(&t).iter().any(|w| w.path == "build"));
}

/// R44, holds-denied: "the device's `d/` holds a synced `a.txt` and a
/// file the disk refuses to read or move; the web deletes `d`: settled,
/// `a.txt` is gone from the device and in Hearth's trash, `d/` and the
/// denied file are on the disk untouched, `d` is listed `holds_listed`
/// and the file `denied`, Hearth has no `d`, and no `mkdir` was sent.
/// Then the person deletes the denied file: `d/` goes and nothing is
/// listed."
#[test]
fn r44_holds_denied() {
    let ops = "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nweb create \"d/den.txt\" c2\nsettle\n\
               fault \"A\" deny \"d/den.txt\"\nweb delete \"d\"\nsettle";
    let t = play(ops);
    let s = end(&t);
    assert_eq!(disk(s, "d/a.txt"), None);
    assert!(kept(s, "c1"));
    assert_eq!(disk(s, "d/den.txt"), Some("c2".into()));
    let listed = &s.devices[DEVICE].listed;
    assert_eq!(
        listed
            .get(&ListedAt::Device("d".into()))
            .map(String::as_str),
        Some("holds_listed")
    );
    assert_eq!(
        listed
            .get(&ListedAt::Device("d/den.txt".into()))
            .map(String::as_str),
        Some("denied")
    );
    assert!(s.server.tree.get("d").is_none());
    assert!(!writes(&t).iter().any(|w| w.op == WriteOp::Mkdir));
    let then = play(&format!("{ops}\n\"A\" delete \"d/den.txt\"\nsettle"));
    let s = end(&then);
    assert!(s.devices[DEVICE].tree.get("d").is_none());
    assert!(s.devices[DEVICE].listed.is_empty());
}

/// R49: R21's test (d), continued: "the web then deletes the
/// `Thumbs.db`: settled, the folder is on both sides, empty, not listed,
/// and no delete was sent."
#[test]
fn r49_a_folder_that_came_back_is_an_ordinary_folder() {
    let t = play(
        "web mkdir \"d\"\nweb create \"d/a.txt\" c1\nweb create \"d/Thumbs.db\" c2\nsettle\n\
         \"A\" delete \"d\"\nsettle\nweb delete \"d/Thumbs.db\"\nsettle",
    );
    let s = end(&t);
    assert!(s.server.tree.get("d").is_some_and(Kind::is_folder));
    assert!(s.devices[DEVICE].tree.get("d").is_some_and(Kind::is_folder));
    assert!(s.devices[DEVICE].listed.is_empty());
    assert!(!writes(&t).iter().any(|w| w.op == WriteOp::DeleteFolder));
}

/// R51, waiting-near-miss: "the person renames the folder to `Readme`
/// instead: Hearth's folder is `Readme`, the file is `readme` and still
/// listed `name_clash`, and no rename of the file was sent."
#[test]
fn r51_waiting_near_miss() {
    let t = play_with(
        NTFS,
        "web mkdir \"README\"\nweb create \"readme\" c1\nsettle\n\
         \"A\" rename \"README\" \"Readme\"\nsettle",
    );
    let s = end(&t);
    assert!(s.server.tree.get("Readme").is_some_and(Kind::is_folder));
    assert_eq!(hearth(s, "readme"), Some("c1".into()));
    assert_eq!(
        s.devices[DEVICE]
            .listed
            .get(&ListedAt::Hearth("readme".into()))
            .map(String::as_str),
        Some("name_clash")
    );
    assert!(!writes(&t).iter().any(|w| w.path == "readme"));
}

/// R52, replace-synced: "a synced file on the home mount is edited on
/// the web; settled, the device has the new content, the old one is
/// nowhere on the device and is a version on Hearth, and `.hearthsync/`
/// holds nothing but the marker (and `recovered/` empty)."
#[test]
fn r52_replace_synced() {
    let t = play("web create \"f\" c1\nsettle\nweb edit \"f\" c2\nsettle");
    let s = end(&t);
    let d = &s.devices[DEVICE];
    assert_eq!(disk(s, "f"), Some("c2".into()));
    assert!(!d.tree.holds("c1") && d.trash.is_empty() && d.recovered.is_empty());
    assert!(d.temporary.is_empty());
    assert!(kept(s, "c1"));
}

/// R52, unseen-edit-then-trash: "the device offline; the web edits the
/// file and then deletes it: the device removes its older content, which
/// is among the trashed file's versions in Hearth's trash. A device edit
/// made meanwhile and not sent is uploaded again as a new file (row B)."
#[test]
fn r52_unseen_edit_then_trash() {
    let t = play(
        "web create \"f\" c1\nsettle\nfault \"A\" offline\n\
         web edit \"f\" c2\nweb delete \"f\"\nfault \"A\" online\nsettle",
    );
    let s = end(&t);
    assert!(s.devices[DEVICE].tree.entries.is_empty());
    assert_eq!(s.devices[DEVICE].trash, Vec::<(String, String)>::new());
    let t = play(
        "web create \"f\" c1\nsettle\nfault \"A\" offline\n\"A\" edit \"f\" c3\n\
         web edit \"f\" c2\nweb delete \"f\"\nfault \"A\" online\nsettle",
    );
    let s = end(&t);
    assert_eq!(hearth(s, "f"), Some("c3".into()));
    assert_eq!(disk(s, "f"), Some("c3".into()));
}

/// R52, outside-delete and outside-replace: "on a mount without `trash`
/// and `versions`, the web deletes a synced file, then replaces another:
/// settled, each old content is in the device's trash under its own name
/// and original place, the new content at the name."
#[test]
fn r52_outside_delete_and_replace() {
    let t = play_with(
        "device \"A\" ext4 +0\nmount \"Team\" trash=no versions=no perms=31 at-start=yes",
        "web create \"Team/a\" c1\nweb create \"Team/b\" c2\nsettle\n\
         web delete \"Team/a\"\nweb edit \"Team/b\" c3\nsettle",
    );
    let s = end(&t);
    let trash = &s.devices[DEVICE].trash;
    assert!(
        trash.contains(&("Team/a".to_string(), "c1".to_string())),
        "{trash:?}"
    );
    assert!(
        trash.contains(&("Team/b".to_string(), "c2".to_string())),
        "{trash:?}"
    );
    assert_eq!(disk(s, "Team/b"), Some("c3".into()));
}

/// R52, behind-the-back-remove: "on the home mount a file is removed on
/// the backend (`deleted` marker): the device's copy is in the
/// computer's trash."
#[test]
fn r52_behind_the_back_remove() {
    let t = play("web create \"f\" c1\nsettle\nadmin backend-delete \"f\"\nsettle");
    let s = end(&t);
    assert!(
        s.devices[DEVICE]
            .trash
            .contains(&("f".to_string(), "c1".to_string()))
    );
}

/// R52, behind-the-back-edit (the accepted risk): "on the home mount a
/// file's content is changed on the backend; the device takes the new
/// content and the old one leaves it: reported as `outside_change`, not
/// under I1. The same act on a mount without versions puts the old
/// content in the device's trash."
#[test]
fn r52_behind_the_back_edit() {
    let t = play("web create \"f\" c1\nsettle\nadmin backend-edit \"f\" c2\nsettle");
    let s = end(&t);
    assert_eq!(disk(s, "f"), Some("c2".into()));
    assert_eq!(hearth_sync_model::check::outside_changes(&t).len(), 1);
    let t = play_with(
        "device \"A\" ext4 +0\nmount \"Team\" trash=yes versions=no perms=31 at-start=yes",
        "web create \"Team/f\" c1\nsettle\nadmin backend-edit \"Team/f\" c2\nsettle",
    );
    let s = end(&t);
    assert!(
        s.devices[DEVICE]
            .trash
            .contains(&("Team/f".to_string(), "c1".to_string()))
    );
    assert_eq!(hearth_sync_model::check::outside_changes(&t).len(), 0);
}

/// R52, trash-outlived: "the device away until after Hearth's trash was
/// emptied of a file deleted on the web: the device removes its copy;
/// the model finds it in the record of what Hearth trashed, so this is
/// Hearth's retention and passes."
#[test]
fn r52_trash_outlived() {
    let t = play(
        "web create \"f\" c1\nsettle\nfault \"A\" offline\nweb delete \"f\"\n\
         admin empty-trash\nfault \"A\" online\nsettle",
    );
    let s = end(&t);
    assert!(s.devices[DEVICE].tree.entries.is_empty());
}

/// R52, no-trash: "an outside mount on a device volume with no trash: a
/// delete arrives; settled, the file is where it was, listed `no_trash`,
/// and the other files of the mount are synced; the person's 'Remove'
/// then removes it and the listing goes. A replace there: the old
/// content stays, the new one waits, both listed."
#[test]
fn r52_no_trash() {
    let header = "device \"A\" ext4 +0\nmount \"Team\" trash=no versions=no perms=31 at-start=yes";
    let ops = "web create \"Team/a\" c1\nweb create \"Team/b\" c2\nsettle\n\
               fault \"A\" no-trash\nweb delete \"Team/a\"\nweb create \"Team/c\" c4\nsettle";
    let t = play_with(header, ops);
    let s = end(&t);
    assert_eq!(disk(s, "Team/a"), Some("c1".into()));
    assert_eq!(disk(s, "Team/c"), Some("c4".into()));
    assert_eq!(
        s.devices[DEVICE]
            .listed
            .get(&ListedAt::Device("Team/a".into()))
            .map(String::as_str),
        Some("no_trash")
    );
    let removed = play_with(header, &format!("{ops}\nremove \"A\" \"Team/a\"\nsettle"));
    let s = end(&removed);
    assert_eq!(disk(s, "Team/a"), None);
    assert!(s.devices[DEVICE].listed.is_empty());
    let replaced = play_with(header, &format!("{ops}\nweb edit \"Team/b\" c3\nsettle"));
    let s = end(&replaced);
    assert_eq!(disk(s, "Team/b"), Some("c2".into()));
    assert_eq!(hearth(s, "Team/b"), Some("c3".into()));
    let listed = &s.devices[DEVICE].listed;
    assert_eq!(
        listed
            .get(&ListedAt::Device("Team/b".into()))
            .map(String::as_str),
        Some("no_trash")
    );
    // One listing per item (the lead's ruling E35): the device's explains
    // the new content waiting on Hearth as well.
    assert_eq!(listed.get(&ListedAt::Hearth("Team/b".into())), None);
}

/// The lead's ruling E35 on the simulator's scenario
/// `rulings/r52-no-trash` (crates/sim/scenarios, branch sim-fix): a
/// delete and a replace arrive on an outside mount of a device without a
/// trash. Each old file stays, listed `no_trash` once, on the device's
/// item; the replace's new content waits on Hearth unlisted there; the
/// other files sync. The person's Remove on each then lets both go, and
/// nothing is listed. Every checker passes at both settled points.
#[test]
fn e35_r52_no_trash_one_listing_per_item() {
    let header = "device \"Lap\" ext4 +0\nmount \"Ext\" trash=no versions=no perms=31 at-start=yes";
    let first = "fault \"Lap\" no-trash\nweb create \"Ext/a.txt\" c1\nweb create \"Ext/b.txt\" c2\n\
                 web create \"Ext/c.txt\" c5\nsettle\nweb delete \"Ext/a.txt\"\n\
                 web edit \"Ext/b.txt\" c3\nweb create \"Ext/d.txt\" c7\nsettle";
    let t = play_with(header, first);
    let s = end(&t);
    let lap = &s.devices["Lap"];
    let on_disk = |p: &str| lap.tree.hash_at(p).cloned();
    assert_eq!(on_disk("Ext/a.txt"), Some("c1".into()));
    assert_eq!(on_disk("Ext/b.txt"), Some("c2".into()));
    assert_eq!(on_disk("Ext/c.txt"), Some("c5".into()));
    assert_eq!(on_disk("Ext/d.txt"), Some("c7".into()));
    assert_eq!(hearth(s, "Ext/b.txt"), Some("c3".into()));
    let no_trash: Vec<&ListedAt> = lap
        .listed
        .iter()
        .filter(|(_, why)| *why == "no_trash")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(
        no_trash,
        vec![
            &ListedAt::Device("Ext/a.txt".into()),
            &ListedAt::Device("Ext/b.txt".into())
        ]
    );
    assert!(lap.trash.iter().all(|(_, h)| h != "c1"));
    let t = play_with(
        header,
        &format!("{first}\nremove \"Lap\" \"Ext/a.txt\"\nremove \"Lap\" \"Ext/b.txt\"\nsettle"),
    );
    let lap = &end(&t).devices["Lap"];
    assert_eq!(lap.tree.hash_at("Ext/a.txt"), None);
    assert_eq!(lap.tree.hash_at("Ext/b.txt"), Some(&"c3".to_string()));
    assert!(
        lap.trash.iter().all(|(_, h)| h != "c1" && h != "c2"),
        "{:?}",
        lap.trash
    );
    assert!(lap.listed.is_empty(), "{:?}", lap.listed);
}

/// R52, mass-delete-from-web: "the web deletes 60 of a mount's 100
/// files: the device pauses before its first removal, removes nothing
/// until the person confirms, then all 60."
#[test]
fn r52_mass_delete_from_web() {
    let mut ops = String::new();
    for i in 0..100 {
        let _ = writeln!(ops, "web create \"f{i}\" c{i}");
    }
    ops.push_str("settle\nfault \"A\" offline\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web delete \"f{i}\"");
    }
    ops.push_str("fault \"A\" online\nconfirm \"A\"\nsettle");
    let t = play(&ops);
    let confirm = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Confirm { .. }))
        .expect("a confirmation");
    assert_eq!(
        t.steps[confirm].after.devices[DEVICE].tree.entries.len(),
        100
    );
    assert_eq!(end(&t).devices[DEVICE].tree.entries.len(), 40);
}

/// R53, swap-two-folders: "`x/in-x` and `y/in-y` synced; the device swaps
/// the two names and makes `y/new`: settled, Hearth's `x` holds `in-y`
/// and its `y` holds `in-x` and `new`, the entry that was `x` is `y` with
/// the id it had, three moves and one upload were sent and no delete,
/// nothing is listed, and no name on Hearth has the transient form."
#[test]
fn r53_swap_two_folders() {
    let t = play(
        "web mkdir \"x\"\nweb create \"x/in-x\" c1\nweb mkdir \"y\"\nweb create \"y/in-y\" c2\nsettle\n\
         fault \"A\" offline\n\
         \"A\" rename \"x\" \"t\"\n\"A\" rename \"y\" \"x\"\n\"A\" rename \"t\" \"y\"\n\
         \"A\" create \"y/new\" c3\nfault \"A\" online\nsettle",
    );
    let s = end(&t);
    assert_eq!(hearth(s, "x/in-y"), Some("c2".into()));
    assert_eq!(hearth(s, "y/in-x"), Some("c1".into()));
    assert_eq!(hearth(s, "y/new"), Some("c3".into()));
    let settled = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Settled))
        .expect("settled");
    let was_x = t.steps[settled].after.server.tree.id_at("x");
    assert_eq!(s.server.tree.id_at("y"), was_x);
    let w = writes(&t);
    let after_first: Vec<_> = w
        .iter()
        .skip_while(|w| !matches!(w.op, WriteOp::Move(_)))
        .collect();
    let moves = after_first
        .iter()
        .filter(|w| matches!(w.op, WriteOp::Move(_)))
        .count();
    assert_eq!(moves, 3);
    assert!(
        !w.iter()
            .any(|w| matches!(w.op, WriteOp::DeleteFile | WriteOp::DeleteFolder))
    );
    assert!(s.devices[DEVICE].listed.is_empty());
    assert!(
        !s.server
            .tree
            .entries
            .keys()
            .any(|p| hearth_sync_model::name::parse_swap_name(p).is_some())
    );
}

/// R53, rotate-three: "three files rotated: four moves, each file's entry
/// keeps its id and its content."
#[test]
fn r53_rotate_three() {
    let t = play(
        "web create \"a\" c1\nweb create \"b\" c2\nweb create \"c\" c3\nsettle\n\
         fault \"A\" offline\n\
         \"A\" rename \"a\" \"t\"\n\"A\" rename \"c\" \"a\"\n\"A\" rename \"b\" \"c\"\n\"A\" rename \"t\" \"b\"\n\
         fault \"A\" online\nsettle",
    );
    let s = end(&t);
    let settled = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Settled))
        .expect("settled");
    let before = &t.steps[settled].after.server.tree;
    for (old, new) in [("a", "b"), ("b", "c"), ("c", "a")] {
        assert_eq!(
            s.server.tree.id_at(new),
            before.id_at(old),
            "{old} -> {new}"
        );
        assert_eq!(s.server.tree.hash_at(new), before.hash_at(old));
    }
    let moves = writes(&t)
        .iter()
        .filter(|w| matches!(w.op, WriteOp::Move(_)))
        .count();
    assert_eq!(moves, 4);
}

/// The lead's ruling MQ11 on the simulator's scenario
/// `rulings/r29-restore-without-new-epochs` (branch sim-fix): a restore
/// made by hand under the running server, which Hearth finds at a later
/// request and renews the epochs there. Every checker passes, and nothing
/// is lost: the edits made since are on Hearth and on the device.
#[test]
fn mq11_a_restore_found_later_renews_the_epochs_there() {
    let t = play(
        "web create \"old.txt\" c1\nsettle\n\"A\" create \"since.txt\" c3\n\
         \"A\" edit \"old.txt\" c4\nadmin restore\nadmin restore-found\n\
         web mkdir \"made-later\"\n\"A\" edit \"since.txt\" c5\nsettle",
    );
    let s = end(&t);
    assert_eq!(disk(s, "since.txt"), Some("c5".into()));
    assert_eq!(hearth(s, "since.txt"), Some("c5".into()));
    assert!(
        s.server
            .tree
            .entries
            .values()
            .any(|k| k.hash().is_some_and(|h| h == "c4"))
    );
    let epochs: Vec<&String> = s.server.mounts.values().map(|m| &m.epoch).collect();
    let before: Vec<&String> = t.start.server.mounts.values().map(|m| &m.epoch).collect();
    assert_ne!(epochs, before);
}

/// Sync.md 3.4 rule 3 as changed for E36 (Hearth main 517c4d97): "turning
/// A/B into B/A moves A on Hearth and keeps its id, shares and versions".
/// The device's person does it by two renames. `A`'s one child, `B`, moved
/// out, so the old known-child test would have made `A` a delete plus a
/// create; with birth times the device moves both folders by id, deletes
/// no folder on Hearth, and `A`'s entry is at `B/A` when the run ends.
#[test]
fn e36_a_b_into_b_a_moves_a_on_hearth_by_its_id() {
    let t = play(
        "web mkdir \"A\"\n\
         web mkdir \"A/B\"\n\
         web create \"A/B/f\" c1\n\
         settle\n\
         \"A\" rename \"A/B\" \"B\"\n\
         \"A\" rename \"A\" \"B/A\"\n\
         settle",
    );
    let start_id = t
        .steps
        .iter()
        .find(|s| matches!(s.event, Event::Settled))
        .and_then(|s| s.after.server.tree.id_at("A"))
        .expect("A on Hearth at the first settled point");
    let ws = writes(&t);
    assert!(ws.iter().all(|w| w.op != WriteOp::DeleteFolder), "{ws:?}");
    let last = &end(&t).server.tree;
    assert_eq!(last.id_at("B/A"), Some(start_id));
    assert_eq!(hearth(end(&t), "B/f").as_deref(), Some("c1"));
}

/// The lead's ruling R-E2EE-MOVE (2026-11-30; the simulator's seed
/// `re2ee-a-synced-file-moved-into-a-refused-top-folder`): a synced file
/// moved into a top folder Hearth refused `e2ee_required`.
/// The run from its first settled point on: what the ruling's acts made.
fn after_first_settle(t: &Trace) -> Trace {
    let mut out = t.clone();
    let first = t
        .steps
        .iter()
        .position(|st| matches!(st.event, Event::Settled))
        .expect("a settled point");
    out.steps.drain(..=first);
    out
}

const E2EE_MOVE: &str = "web mkdir \"d2\"\nweb create \"d2/f3.txt\" c1\nsettle\n\
                         admin e2ee-required on\n\"A\" mkdir \"d12\"\n\
                         \"A\" rename \"d2/f3.txt\" \"d12/f3.txt\"\n";

/// "Waits with the folder. It is not a delete. Hearth's old place is left
/// exactly as it is: not deleted, not downloaded back, not listed on its
/// own ... that listing covers everything waiting on it."
#[test]
fn r_e2ee_move_waits_with_the_folder() {
    let t = play(&format!("{E2EE_MOVE}settle"));
    let s = end(&t);
    assert_eq!(hearth(s, "d2/f3.txt").as_deref(), Some("c1"));
    assert_eq!(disk(s, "d12/f3.txt").as_deref(), Some("c1"));
    assert_eq!(disk(s, "d2/f3.txt"), None);
    assert!(!touched(&after_first_settle(&t), "d2/f3.txt"));
    let listed: Vec<_> = s.devices[DEVICE].listed.iter().collect();
    assert_eq!(
        listed,
        vec![(
            &ListedAt::Device("d12".into()),
            &"e2ee_required".to_string()
        )]
    );
}

/// "Once the folder is created, the move is sent as an ordinary
/// conditional move that keeps the entry."
#[test]
fn r_e2ee_move_is_sent_once_the_folder_is_made() {
    let t = play(&format!(
        "{E2EE_MOVE}settle\nadmin e2ee-required off\nsettle"
    ));
    let first = t
        .steps
        .iter()
        .find_map(|st| st.after.server.tree.id_at("d2/f3.txt"))
        .expect("the entry");
    let s = end(&t);
    assert_eq!(hearth(s, "d2/f3.txt"), None);
    assert_eq!(hearth(s, "d12/f3.txt").as_deref(), Some("c1"));
    assert_eq!(s.server.tree.id_at("d12/f3.txt"), Some(first));
    assert!(writes(&t).iter().any(|w| w.path == "d2/f3.txt"
        && matches!(&w.op, WriteOp::Move(to) if to == "d12/f3.txt")
        && w.condition.is_some()));
}

/// "If the person deletes the folder while it waits, that is their delete
/// of its contents, by the ordinary delete rows."
#[test]
fn r_e2ee_move_the_folder_deleted_while_it_waits_deletes_its_contents() {
    let t = play(&format!("{E2EE_MOVE}settle\n\"A\" delete \"d12\"\nsettle"));
    let s = end(&t);
    assert_eq!(hearth(s, "d2/f3.txt"), None);
    assert!(kept(s, "c1"));
}

/// "Moved back out, nothing is sent."
#[test]
fn r_e2ee_move_moved_back_out_sends_nothing() {
    let t = play(&format!(
        "{E2EE_MOVE}settle\n\"A\" rename \"d12/f3.txt\" \"d2/f3.txt\"\nsettle"
    ));
    let s = end(&t);
    assert_eq!(hearth(s, "d2/f3.txt").as_deref(), Some("c1"));
    assert_eq!(disk(s, "d2/f3.txt").as_deref(), Some("c1"));
    assert!(!touched(&after_first_settle(&t), "d2/f3.txt"));
}

/// The ruling's companions: a pointer listed at Hearth's old place is a
/// listing of its own, untrue; and without the folder's listing, Hearth's
/// old place is unexplained (I8).
#[test]
fn r_e2ee_move_companion_a_pointer_or_no_folder_listing_is_reported() {
    let base = play(&format!("{E2EE_MOVE}settle"));
    let found = |t: &Trace, g: hearth_sync_model::check::Guarantee, at: &str| {
        check_trace(t, &CheckConfig::plan_defaults())
            .iter()
            .any(|v| v.guarantee == g && v.path.as_deref() == Some(at))
    };
    let mut pointer = base.clone();
    let at = pointer
        .steps
        .iter()
        .rposition(|st| matches!(st.event, Event::Settled))
        .expect("a settled point");
    pointer.steps.truncate(at + 1);
    pointer.steps[at]
        .after
        .devices
        .get_mut(DEVICE)
        .expect("A")
        .listed
        .insert(
            ListedAt::Hearth("d2/f3.txt".into()),
            "other_name:d12/f3.txt".into(),
        );
    assert!(found(
        &pointer,
        hearth_sync_model::check::Guarantee::I10,
        "d2/f3.txt"
    ));
    let mut unlisted = base.clone();
    for st in &mut unlisted.steps {
        if let Some(d) = st.after.devices.get_mut(DEVICE) {
            d.listed.retain(|_, r| r != "e2ee_required");
        }
    }
    assert!(found(
        &unlisted,
        hearth_sync_model::check::Guarantee::I8,
        "d2/f3.txt"
    ));
}
