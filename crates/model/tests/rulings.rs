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

mod common;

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
    assert!(s.server.trash.contains("c1"));
    assert!(s.server.tree.entries.is_empty());
    assert_eq!(disk(s, "report.tmp"), Some("c1".into()));
    assert_eq!(disk(s, "report.txt"), None);
    assert!(s.devices[DEVICE].listed.is_empty());
    assert!(!touched(&t, "report.tmp"));
}

/// R21, test (b): "the web renames it so: the device's `report.txt` is
/// in the holding area, Hearth has `report.tmp`, the device never
/// downloads it."
#[test]
fn r21_b_renamed_to_an_ignored_name_on_hearth() {
    let t = play(&format!(
        "{REPORT}web rename \"report.txt\" \"report.tmp\"\nsettle"
    ));
    let s = end(&t);
    assert!(s.devices[DEVICE].holding.contains("c1"));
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
    assert!(s.server.trash.contains("c1"));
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
/// and on the device, one as a conflict copy, and at no step was the
/// holding area the only place of either."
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
    for step in &t.steps {
        let d = &step.after.devices[DEVICE];
        for h in ["c1", "c2"] {
            let only_held =
                d.holding.contains(h) && !d.tree.holds(h) && !step.after.server.tree.holds(h);
            assert!(!only_held, "{h} was only in the holding area");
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
