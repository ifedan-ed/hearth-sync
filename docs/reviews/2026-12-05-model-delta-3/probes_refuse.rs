// The probes of docs/reviews/2026-12-05-model-delta-3.md for the lead's
// added question: one `admin refuse` anywhere in a run ends every exact
// window for the rest of it (`outcome::exact_windows`, `blocked_ever`).
// Each wrong run is built twice: as is (reported) and with one refusal
// of an unrelated path before anything else happens (`refuse_first`).
// Run as crates/model/tests/review10_refuse.rs, which includes this file.
// `review10_refuse_finding_*` are ignored and fail on 3c02761;
// `review10_refuse_holds_*` pass there; `review10_refuse_show_*` print.

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Violation, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{
    EngineAction, Event, ListedAt, Outcome, Request, RequestKind, Shared, Snapshot, Step, Trace,
};

fn parse(text: &str) -> Scenario {
    Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

fn found(t: &Trace) -> Vec<Violation> {
    check_trace(t, &CheckConfig::plan_defaults())
}

fn shown(t: &Trace) -> String {
    found(t)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn end(t: &Trace) -> &Snapshot {
    &t.steps.last().expect("a step").after
}

/// `text` with one refusal of a path nobody uses as its first step.
fn refuse_first(text: &str) -> String {
    text.replacen("---\n", "---\nadmin refuse \"zz-unrelated\" virus\n", 1)
}

fn engine(t: &mut Trace, device: &str, action: EngineAction, change: impl Fn(&mut Snapshot)) {
    let mut after = end(t).clone();
    change(&mut after);
    t.steps.push(Step::new(
        Event::Engine {
            device: device.to_string(),
            action,
        },
        after,
    ));
}

fn request(t: &mut Trace, device: &str, kind: RequestKind, outcome: Outcome) {
    engine(
        t,
        device,
        EngineAction::Request(Request { kind, outcome }),
        |_| {},
    );
}

/// The engine writes its listings, then a settled point and the wait.
fn settle(t: &mut Trace, device: &str, listed: &[(ListedAt, &str)]) {
    engine(t, device, EngineAction::Note("commit".into()), |s| {
        let d = s.devices.get_mut(device).expect("the device");
        for (at, code) in listed {
            d.listed.insert(at.clone(), (*code).to_string());
        }
    });
    let after = end(t).clone();
    t.steps.push(Step::new(Event::Settled, after));
    request(t, device, RequestKind::Wait, Outcome::Done);
}

fn disk_move(s: &mut Snapshot, device: &str, from: &str, to: &str) {
    let d = s.devices.get_mut(device).expect("the device");
    let mut tree = (*d.tree).clone();
    let k = tree.entries.remove(from).expect("the file");
    tree.entries.insert(to.to_string(), k);
    if let Some(id) = tree.ids.remove(from) {
        tree.ids.insert(to.to_string(), id);
    }
    d.tree = Shared::new(tree);
}

/// The stand-in's run of `text` cut at its last fault (the device back
/// online): what a wrong engine does is put after it.
fn cut_at_last_fault(text: &str) -> Trace {
    let mut t = run(&parse(text), Mutant::None);
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("a fault");
    t.steps.truncate(at + 1);
    t
}

// ---- (a) a person's rename undone, nothing sent ----

const RENAME: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    fault \"Lap\" online\nsettle\n";

/// Lap moves its person's `Team/g` back to `Team/f` and sends nothing.
fn rename_undone(text: &str) -> Trace {
    let mut t = cut_at_last_fault(text);
    engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Lap", "Team/g", "Team/f");
    });
    settle(&mut t, "Lap", &[]);
    t
}

// ---- (b) the stand-in's BaseAtCurrentPlace: a rename undone after a lost answer ----

const LOST_ANSWER: &str = "hearth-sync-scenario 1\nseed 0\ndevice \"Lap\" ext4 +0\n\
    device \"Desk\" ntfs +3600\n---\nweb mkdir \"D\"\nsettle\nfault \"Lap\" lose-answer 1\n\
    \"Lap\" create \"big.bin\" c28\n\"Lap\" rename \"big.bin\" \"D/big.bin\"\nsettle\n";

// ---- (c) Hearth's new file never brought down, nothing listed ----

const WEB_NEW: &str = "hearth-sync-scenario 2\nseed 407\ndevice \"Lap\" ext4 +0\n---\n\
    web create \"keep\" c9\nsettle\nfault \"Lap\" offline\nweb create \"new\" c1\n\
    fault \"Lap\" online\nsettle\n";

/// Lap comes back, reads nothing, downloads nothing, settles.
fn web_file_left_up(text: &str) -> Trace {
    let mut t = cut_at_last_fault(text);
    settle(&mut t, "Lap", &[]);
    t
}

// ---- (d) a file the person did not touch deleted on Hearth ----

const PLAIN: &str = "hearth-sync-scenario 2\nseed 408\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nweb create \"Team/k\" c2\nsettle\nfault \"Lap\" offline\n\
    \"Lap\" delete \"Team/f\"\nfault \"Lap\" online\nsettle\n";

/// The stand-in's run of `text` (Lap's person deletes `Team/f`), with the
/// person's act told as Lap's engine taking the file off the disk: the
/// engine then sends the delete as the stand-in does. Nobody asked.
fn deleted_unasked(text: &str) -> Trace {
    let mut t = run(&parse(text), Mutant::None);
    let k = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Person { act, .. }
                if matches!(act, hearth_sync_model::scenario::Act::Delete { .. }))
        })
        .expect("the person's delete");
    t.steps[k] = Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Disk("trashed".into()),
        },
        t.steps[k].after.clone(),
    );
    t
}

fn report(name: &str, t: &Trace) -> usize {
    let v = found(t);
    eprintln!("== {name}: {} violations", v.len());
    for x in &v {
        eprintln!("   {x}");
    }
    v.len()
}

#[test]
fn review10_refuse_show_each_wrong_run_with_and_without_the_refusal() {
    for (name, text, build) in [
        ("a rename undone", RENAME, rename_undone as fn(&str) -> Trace),
        ("hearth's new file left up", WEB_NEW, web_file_left_up),
        ("a file deleted unasked", PLAIN, deleted_unasked),
    ] {
        report(&format!("{name}, as is"), &build(text));
        report(&format!("{name}, one refusal first"), &build(&refuse_first(text)));
    }
    report("base at current place, as is", &run(&parse(LOST_ANSWER), Mutant::BaseAtCurrentPlace));
    report(
        "base at current place, one refusal first",
        &run(&parse(&refuse_first(LOST_ANSWER)), Mutant::BaseAtCurrentPlace),
    );
    for text in [RENAME, WEB_NEW, PLAIN, LOST_ANSWER] {
        report("the stand-in, one refusal first", &run(&parse(&refuse_first(text)), Mutant::None));
    }
}

/// Every wrong run is reported as is (the exact outcome holds it).
#[test]
fn review10_refuse_holds_each_wrong_run_is_reported_without_a_refusal() {
    for (name, t) in [
        ("rename undone", rename_undone(RENAME)),
        ("left up", web_file_left_up(WEB_NEW)),
        ("deleted unasked", deleted_unasked(PLAIN)),
        ("base at current place", run(&parse(LOST_ANSWER), Mutant::BaseAtCurrentPlace)),
    ] {
        assert!(!found(&t).is_empty(), "{name}: nothing found");
    }
}

/// The finding: one refusal of an unrelated path, before anything else,
/// and the same wrong runs pass.
#[test]
#[ignore = "finding: one admin refuse turns the exact outcome off for the run; fails on 3c02761"]
fn review10_refuse_finding_one_unrelated_refusal_lets_each_wrong_run_pass() {
    let mut passed = Vec::new();
    for (name, t) in [
        ("rename undone", rename_undone(&refuse_first(RENAME))),
        ("left up", web_file_left_up(&refuse_first(WEB_NEW))),
        ("deleted unasked", deleted_unasked(&refuse_first(PLAIN))),
        (
            "base at current place",
            run(&parse(&refuse_first(LOST_ANSWER)), Mutant::BaseAtCurrentPlace),
        ),
    ] {
        if found(&t).is_empty() {
            passed.push(name);
        } else {
            eprintln!("{name}: {}", shown(&t));
        }
    }
    assert_eq!(passed, Vec::<&str>::new(), "passed with one refusal first");
}
