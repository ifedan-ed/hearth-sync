// The probes of docs/reviews/2026-12-05-model-delta-2.md (0ba826b to
// 2d15e0e on model-fix). Run as crates/model/tests/review9.rs, which
// includes this file. `review9_show_*` print runs; `review9_finding_*`
// are ignored tests that fail on 2d15e0e, one for each finding;
// `review9_holds_*` pass there.

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_trace};
use hearth_sync_model::scenario::{FaultOp, Scenario};
use hearth_sync_model::trace::{
    EngineAction, Event, ListedAt, Outcome, Request, RequestKind, Shared, Snapshot, Step, Trace,
    Write, WriteOp,
};

fn parse(text: &str) -> Scenario {
    Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

fn found(t: &Trace) -> Vec<Violation> {
    check_trace(t, &CheckConfig::plan_defaults())
}

fn show(name: &str, t: &Trace) -> usize {
    let v = found(t);
    eprintln!("== {name}: {} violations", v.len());
    for x in &v {
        eprintln!("   {x}");
    }
    v.len()
}

fn state(s: &Snapshot) {
    eprintln!("   hearth: {:?}", s.server.tree.entries);
    eprintln!(
        "   mounts: {:?}",
        s.server
            .mounts
            .iter()
            .map(|(k, m)| (k.clone(), m.perms))
            .collect::<Vec<_>>()
    );
    for (n, d) in &s.devices {
        eprintln!("   {n}: {:?}", d.tree.entries);
        eprintln!("   {n} synced: {:?}", d.synced.entries);
        eprintln!("   {n} listed: {:?}", d.listed);
    }
}

fn events(t: &Trace) {
    for (i, s) in t.steps.iter().enumerate() {
        eprintln!("   {i}: {:?}", s.event);
    }
}

fn end(t: &Trace) -> &Snapshot {
    &t.steps.last().expect("a step").after
}

/// What a tree holds, without the times a person's clock gave.
fn content(t: &Shared) -> Vec<(String, Option<String>)> {
    t.entries
        .iter()
        .map(|(p, k)| (p.clone(), k.hash().cloned()))
        .collect()
}

/// A scene with one offline block of Lap's person: `head` (the header
/// and what happens before), then Lap offline, `acts`, Lap online,
/// `tail`.
fn scene(head: &str, acts: &str, tail: &str) -> Scenario {
    parse(&format!(
        "{head}fault \"Lap\" offline\n{acts}fault \"Lap\" online\n{tail}"
    ))
}

/// The stand-in's run of the scene with `base` as the person's acts (the
/// engine of that reading, under `mutant`), told with `told` as the acts
/// the person really did: both leave the same disk. The run of an engine
/// that read the person's acts `told` as `base`.
fn told_as(head: &str, tail: &str, base: &str, told: &str, mutant: Mutant) -> Trace {
    let b = run(&scene(head, base, tail), mutant);
    let o = run(&scene(head, told, tail), Mutant::None);
    let block = |t: &Trace| {
        let at = |want: &FaultOp| {
            t.steps
                .iter()
                .position(|s| matches!(&s.event, Event::Fault { fault, .. } if fault == want))
                .expect("the fault")
        };
        let (from, to) = (at(&FaultOp::Offline) + 1, at(&FaultOp::Online));
        assert!(
            t.steps[from..to]
                .iter()
                .all(|s| matches!(s.event, Event::Person { .. })),
            "the block holds acts only"
        );
        (from, to)
    };
    let ((bf, bt), (of, ot)) = (block(&b), block(&o));
    let disk_end = b.steps[bt - 1].after.devices["Lap"].tree.clone();
    assert_eq!(
        content(&disk_end),
        content(&o.steps[ot - 1].after.devices["Lap"].tree),
        "both tellings leave the same disk"
    );
    let mut steps = b.steps[..bf].to_vec();
    for (j, s) in o.steps[of..ot].iter().enumerate() {
        let mut after = b.steps[bf - 1].after.clone();
        after.devices.get_mut("Lap").expect("Lap").tree = if of + j + 1 == ot {
            disk_end.clone()
        } else {
            s.after.devices["Lap"].tree.clone()
        };
        steps.push(Step::new(s.event.clone(), after));
    }
    steps.extend(b.steps[bt..].iter().cloned());
    Trace { steps, ..b }
}

fn head(volume: &str, mount: &str, before: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 96\ndevice \"Lap\" {volume} +0\n\
         mount \"{mount}\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n{before}settle\n"
    )
}

const TAIL: &str = "settle\n";

#[test]
fn review9_show_n1_made_again_with_only_new_names() {
    for volume in ["ext4", "nfs"] {
        // The mount holds a, b, c. The person deletes the mount's folder
        // and makes a folder of that name with a file of their own.
        let before = "web create \"Team/a\" c1\nweb create \"Team/b\" c2\nweb create \"Team/c\" c3\n";
        let t = told_as(
            &head(volume, "Team", before),
            TAIL,
            "\"Lap\" delete \"Team/a\"\n\"Lap\" delete \"Team/b\"\n\"Lap\" delete \"Team/c\"\n\"Lap\" create \"Team/secret\" c9\n",
            "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/secret\" c9\n",
            Mutant::None,
        );
        events(&t);
        state(end(&t));
        show(&format!("n1 {volume}"), &t);
    }
}

#[test]
fn review9_show_n_controls() {
    for volume in ["ext4", "nfs"] {
        let one = "web create \"Team/a\" c1\n";
        // Limit 2: made again with a name the mount had.
        let t = told_as(
            &head(volume, "Team", one),
            TAIL,
            "\"Lap\" edit \"Team/a\" c5\n",
            "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/a\" c5\n",
            Mutant::None,
        );
        show(&format!("limit 2 {volume}"), &t);
        // Limit 1: made again empty.
        let t = told_as(
            &head(volume, "Team", one),
            TAIL,
            "\"Lap\" delete \"Team/a\"\n",
            "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n",
            Mutant::None,
        );
        show(&format!("limit 1 {volume}"), &t);
        // Limit 5: an empty mount's folder made again with a file.
        let t = told_as(
            &head(volume, "Team", ""),
            TAIL,
            "\"Lap\" create \"Team/n\" c5\n",
            "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/n\" c5\n",
            Mutant::None,
        );
        show(&format!("limit 5 {volume}"), &t);
    }
}

/// The run of finding 1 on `volume`: the mount holds `a`, `b`, `c`; the
/// person deletes its folder and makes a folder of that name holding one
/// file of their own under a name the mount never had; the device
/// deletes the share's three files on Hearth and sends the person's file
/// into the share.
fn made_again_with_only_new_names(volume: &str) -> Trace {
    let before = "web create \"Team/a\" c1\nweb create \"Team/b\" c2\nweb create \"Team/c\" c3\n";
    told_as(
        &head(volume, "Team", before),
        TAIL,
        "\"Lap\" delete \"Team/a\"\n\"Lap\" delete \"Team/b\"\n\"Lap\" delete \"Team/c\"\n\"Lap\" create \"Team/secret\" c9\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/secret\" c9\n",
        Mutant::None,
    )
}

/// Finding 1. docs/core-design.md, "A folder's identity": a synced
/// mount's folder "made again with only new items ... is the person's
/// (`mount_root_missing`, `mount_place_taken`, nothing sent, nothing
/// deleted on Hearth)", also without birth times; limits 1, 2 and 5 are
/// the folder made again empty, with a name the mount had, or of a mount
/// synced empty. This run is none of them, and passes on `nfs`.
#[test]
#[ignore = "finding 1: fails on 2d15e0e"]
fn review9_finding_1_a_mounts_folder_made_again_with_only_new_names_is_not_read_as_the_known_one() {
    let t = made_again_with_only_new_names("nfs");
    // The device did delete the share's files and send the person's.
    assert_eq!(end(&t).server.tree.hash_at("Team/a"), None);
    assert_eq!(
        end(&t).server.tree.hash_at("Team/secret").map(String::as_str),
        Some("c9")
    );
    let v = found(&t);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I3
            && v.path.as_deref() == Some("Team/secret")
            && v.expected.starts_with(
                "nothing in a folder that takes a mount's place uploaded or written into the mount"
            )),
        "found: {v:?}"
    );
}
