// The probes of docs/reviews/2026-12-05-model-delta-2.md (0ba826b to
// 2d15e0e on model-fix). Run as crates/model/tests/review9.rs, which
// includes this file. `review9_show_*` print runs; `review9_finding_*`
// are ignored tests that fail on 2d15e0e, one or more for each finding;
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

const RIGHTS_EDIT: &str = "hearth-sync-scenario 2\nseed 403\ndevice \"Desk\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/x\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"Team/x\" c2\n\
    admin share-perms \"Team\" 1\nfault \"Desk\" online\nsettle\n";

const RIGHTS_MOVE: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    admin share-perms \"Team\" 1\nfault \"Lap\" online\nsettle\n";

/// Rights taken and given back while the device is away: Hearth allows
/// everything when it comes back.
const RIGHTS_MOVE_BACK: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Lap\" online\nsettle\n";

const RIGHTS_EDIT_BACK: &str = "hearth-sync-scenario 2\nseed 403\ndevice \"Desk\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/x\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"Team/x\" c2\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Desk\" online\nsettle\n";

#[test]
fn review9_show_p0_standin_runs() {
    for (name, text) in [
        ("edit", RIGHTS_EDIT),
        ("move", RIGHTS_MOVE),
        ("move back", RIGHTS_MOVE_BACK),
        ("edit back", RIGHTS_EDIT_BACK),
    ] {
        let t = run(&parse(text), Mutant::None);
        eprintln!("== {name}");
        events(&t);
        state(end(&t));
        show(name, &t);
    }
}

/// `t` cut after its last fault (the device coming back): what the
/// device does from there is the probe's.
fn cut_after_the_last_fault(mut t: Trace) -> Trace {
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("a fault");
    t.steps.truncate(at + 1);
    t
}

/// One more step of `device`'s engine, the state changed by `change`.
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

/// The engine's step that writes its listings down, then a settled
/// point and the wait.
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

fn refused_403() -> Outcome {
    Outcome::Refused(403, "no_permission".into())
}

/// The device's file at `from` moved to `to` on its disk.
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

fn the_move(t: &Trace) -> RequestKind {
    RequestKind::Write(Write {
        op: WriteOp::Move("Team/g".into()),
        path: "Team/f".into(),
        entry: end(t).server.tree.id_at("Team/f"),
        condition: None,
        before: Some("c1".into()),
        epochs: None,
    })
}

fn the_upload(t: &Trace) -> RequestKind {
    RequestKind::Upload {
        path: "Team/x".into(),
        entry: end(t).server.tree.id_at("Team/x"),
        hash: "c2".into(),
    }
}

const PLAIN_MOVE: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    fault \"Lap\" online\nsettle\n";

/// A person's rename in a share whose rights allow it, by a device that
/// does `acts` (letters) and then rests: `r` the move refused 403, `m`
/// a mounts read, `u` the rename undone on the disk, `t` undone in two
/// steps by way of another name. `listed`: what it lists at the end.
fn move_run(text: &str, acts: &str, listed: &[(ListedAt, &str)]) -> Trace {
    let mut t = cut_after_the_last_fault(run(&parse(text), Mutant::None));
    for a in acts.chars() {
        match a {
            'r' => {
                let k = the_move(&t);
                request(&mut t, "Lap", k, refused_403());
            }
            'm' => request(&mut t, "Lap", RequestKind::Mounts, Outcome::Done),
            'u' => engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
                disk_move(s, "Lap", "Team/g", "Team/f");
            }),
            't' => {
                engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
                    disk_move(s, "Lap", "Team/g", "Team/h");
                });
                engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
                    disk_move(s, "Lap", "Team/h", "Team/f");
                });
            }
            _ => panic!("unknown act {a}"),
        }
    }
    settle(&mut t, "Lap", listed);
    t
}

/// The same for a person's edit: `r` the upload refused 403, `m` a
/// mounts read.
fn edit_run(text: &str, acts: &str, listed: &[(ListedAt, &str)]) -> Trace {
    let mut t = cut_after_the_last_fault(run(&parse(text), Mutant::None));
    for a in acts.chars() {
        match a {
            'r' => {
                let k = the_upload(&t);
                request(&mut t, "Desk", k, refused_403());
            }
            'm' => request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done),
            _ => panic!("unknown act {a}"),
        }
    }
    settle(&mut t, "Desk", listed);
    t
}

fn dev(p: &str) -> ListedAt {
    ListedAt::Device(p.to_string())
}

fn hearth(p: &str) -> ListedAt {
    ListedAt::Hearth(p.to_string())
}

#[test]
fn review9_show_p_moves() {
    let g = "Team/g";
    let f = "Team/f";
    for (name, text, acts, listed) in [
        ("plain: undone, never sent", PLAIN_MOVE, "u", vec![]),
        ("back: undone, never sent", RIGHTS_MOVE_BACK, "u", vec![]),
        ("back: undone after a mounts read, never sent", RIGHTS_MOVE_BACK, "mu", vec![]),
        ("back: 403, left, nothing listed", RIGHTS_MOVE_BACK, "r", vec![]),
        ("back: 403, read, left, nothing listed", RIGHTS_MOVE_BACK, "rm", vec![]),
        ("back: 403, left, read_only_move", RIGHTS_MOVE_BACK, "r", vec![(dev(g), "read_only_move")]),
        ("back: 403, read, left, read_only_move", RIGHTS_MOVE_BACK, "rm", vec![(dev(g), "read_only_move")]),
        ("back: 403, read, 403, left, read_only_move", RIGHTS_MOVE_BACK, "rmr", vec![(dev(g), "read_only_move")]),
        ("back: 403, undone", RIGHTS_MOVE_BACK, "ru", vec![]),
        ("back: 403, read, undone", RIGHTS_MOVE_BACK, "rmu", vec![]),
        ("back: 403, read, 403, undone", RIGHTS_MOVE_BACK, "rmru", vec![]),
        ("back: 403, undone in two steps", RIGHTS_MOVE_BACK, "rt", vec![]),
        ("back: 403, read, undone in two steps", RIGHTS_MOVE_BACK, "rmt", vec![]),
        ("back: 403, left, refused:no_permission (device)", RIGHTS_MOVE_BACK, "r", vec![(dev(g), "refused:no_permission")]),
        ("back: 403, left, refused:no_permission (both)", RIGHTS_MOVE_BACK, "r", vec![(dev(g), "refused:no_permission"), (hearth(f), "refused:no_permission")]),
        ("back: 403, left, other_name pair + refused", RIGHTS_MOVE_BACK, "r", vec![(dev(g), "other_name:Team/f"), (hearth(f), "refused:no_permission")]),
        ("back: 403, read, left, other_name pair + refused", RIGHTS_MOVE_BACK, "rm", vec![(dev(g), "other_name:Team/f"), (hearth(f), "refused:no_permission")]),
    ] {
        let t = move_run(text, acts, &listed);
        show(name, &t);
    }
}

#[test]
fn review9_show_p_edits() {
    let x = "Team/x";
    for (name, text, acts, listed) in [
        ("back: never sent, nothing listed", RIGHTS_EDIT_BACK, "", vec![]),
        ("back: never sent, read_only_edit", RIGHTS_EDIT_BACK, "", vec![(dev(x), "read_only_edit")]),
        ("back: 403, nothing listed", RIGHTS_EDIT_BACK, "r", vec![]),
        ("back: 403, read, nothing listed", RIGHTS_EDIT_BACK, "rm", vec![]),
        ("back: 403, read_only_edit", RIGHTS_EDIT_BACK, "r", vec![(dev(x), "read_only_edit")]),
        ("back: 403, read, read_only_edit", RIGHTS_EDIT_BACK, "rm", vec![(dev(x), "read_only_edit")]),
        ("back: 403, read, 403, read_only_edit", RIGHTS_EDIT_BACK, "rmr", vec![(dev(x), "read_only_edit")]),
        ("back: 403, refused:no_permission (device)", RIGHTS_EDIT_BACK, "r", vec![(dev(x), "refused:no_permission")]),
        ("back: 403, refused:no_permission (hearth)", RIGHTS_EDIT_BACK, "r", vec![(hearth(x), "refused:no_permission")]),
        ("back: 403, refused:no_permission (both)", RIGHTS_EDIT_BACK, "r", vec![(dev(x), "refused:no_permission"), (hearth(x), "refused:no_permission")]),
        ("back: 403, read, refused:no_permission (both)", RIGHTS_EDIT_BACK, "rm", vec![(dev(x), "refused:no_permission"), (hearth(x), "refused:no_permission")]),
        ("back: no 403, refused:no_permission (both)", RIGHTS_EDIT_BACK, "", vec![(dev(x), "refused:no_permission"), (hearth(x), "refused:no_permission")]),
    ] {
        let t = edit_run(text, acts, &listed);
        show(name, &t);
    }
}

// ---- Case (b): a synced mount moved onto the person's folder ----

use hearth_sync_model::trace::Condition;
use hearth_sync_model::tree::PathTree;

fn edited(tree: &Shared, change: impl FnOnce(&mut PathTree)) -> Shared {
    let mut t = (**tree).clone();
    change(&mut t);
    Shared::new(t)
}

/// The entry at `from` moved to `to` in `tree`, under its id.
fn moved(tree: &Shared, from: &str, to: &str) -> Shared {
    edited(tree, |t| {
        if let Some(k) = t.entries.remove(from) {
            t.entries.insert(to.to_string(), k);
        }
        if let Some(id) = t.ids.remove(from) {
            t.ids.insert(to.to_string(), id);
        }
    })
}

fn last_settled(t: &Trace) -> usize {
    t.steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point")
}

/// A step of Desk's engine put into `t` at `at`; every snapshot from
/// there on is changed by `change`.
fn put(t: &mut Trace, at: usize, action: EngineAction, change: impl Fn(&mut Snapshot)) {
    let mut after = t.steps[at - 1].after.clone();
    change(&mut after);
    for s in &mut t.steps[at..] {
        change(&mut s.after);
    }
    t.steps.insert(
        at,
        Step::new(
            Event::Engine {
                device: "Desk".to_string(),
                action,
            },
            after,
        ),
    );
}

fn epochs_of(t: &Trace) -> Option<std::collections::BTreeSet<String>> {
    t.steps
        .iter()
        .find_map(|s| match &s.event {
            Event::Engine {
                action:
                    EngineAction::Request(Request {
                        kind: RequestKind::Write(w),
                        ..
                    }),
                ..
            } => w.epochs.clone(),
            _ => None,
        })
        .or_else(|| Some(["e0_0".to_string(), "e0_1".to_string()].into()))
}

/// `Team` (with `t`) is synced on Desk; home holds `d2/n2` and
/// `d2/keep`, and a second share `Club` holds `k`. Offline, Desk's
/// person makes a folder `n5` with a file of their own and does `acts`;
/// Hearth's side does `hearth`; then Hearth moves `Team` onto `n5`.
fn case_b(acts: &str, hearth: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 82\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n\
         mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web mkdir \"d2\"\nweb create \"d2/n2\" c4\nweb create \"d2/keep\" c40\n\
         web create \"Team/t\" c41\nweb create \"Club/k\" c42\nsettle\n\
         fault \"Desk\" offline\n\"Desk\" mkdir \"n5\"\n\"Desk\" create \"n5/own\" c14\n{acts}{hearth}\
         admin mount-move \"Team\" \"n5\"\nfault \"Desk\" online\nsettle\n"
    )
}

/// The stand-in's run of `text`, and before its last settled point a
/// move by Desk of the entry Hearth has at `from` to `to`, carried out;
/// Desk's synced row goes to `row`.
fn case_b_move(text: &str, from: &str, to: &str, row: &str) -> Trace {
    let mut t = run(&parse(text), Mutant::None);
    let at = last_settled(&t);
    let server = &t.steps[at].after.server.tree;
    let (entry, hash) = (server.id_at(from), server.hash_at(from).cloned());
    let write = Write {
        op: WriteOp::Move(to.into()),
        path: from.into(),
        entry,
        condition: hash.clone().map(Condition::Version),
        before: hash,
        epochs: epochs_of(&t),
    };
    let (from, to, row) = (from.to_string(), to.to_string(), row.to_string());
    put(
        &mut t,
        at,
        EngineAction::Request(Request {
            kind: RequestKind::Write(write),
            outcome: Outcome::Done,
        }),
        |s| {
            s.server.tree = moved(&s.server.tree, &from, &to);
            let d = s.devices.get_mut("Desk").expect("the device");
            if let Some(old) = s.server.tree.id_at(&to).and_then(|id| d.synced.path_of(id)).cloned() {
                d.synced = moved(&d.synced, &old, &row);
            }
        },
    );
    t
}

#[test]
fn review9_show_c0_standin() {
    for (name, acts, hearth) in [
        ("plain", "", ""),
        ("moved into own folder", "\"Desk\" rename \"d2/n2\" \"n5/n2\"\n", ""),
        ("new file in the mount's folder", "\"Desk\" create \"Team/new\" c20\n", ""),
        ("hearth puts a file into the share", "", "web create \"Team/z\" c50\n"),
        ("hearth moves a home file into the share", "", "web rename \"d2/keep\" \"Team/keep\"\n"),
    ] {
        let t = run(&parse(&case_b(acts, hearth)), Mutant::None);
        eprintln!("== {name}");
        let from = t.steps.iter().rposition(|s| matches!(s.event, Event::Fault { .. })).unwrap();
        for (i, s) in t.steps.iter().enumerate().skip(from) {
            eprintln!("   {i}: {:?}", s.event);
        }
        state(end(&t));
        show(name, &t);
    }
}

#[test]
fn review9_show_c_moves() {
    let own = "\"Desk\" rename \"d2/n2\" \"n5/n2\"\n";
    for (name, text, from, to, row) in [
        // The eighth review's finding 1.
        ("home file the person moved into their own folder, sent into the share", case_b(own, ""), "d2/n2", "n5/n2", "n5/n2"),
        // A home file nobody moved, sent into the share at the name of a
        // file the person made in the share's folder.
        ("home file nobody moved, to the name of a new file of the share's folder", case_b("\"Desk\" create \"Team/new\" c20\n", ""), "d2/keep", "n5/new", "Team/new"),
        // The same, to the name of a file the share has.
        ("another share's file the person moved into their own folder", case_b("\"Desk\" rename \"Club/k\" \"n5/k\"\n", ""), "Club/k", "n5/k", "n5/k"),
        ("another share's file nobody moved, to the name of a new file of the share's folder", case_b("\"Desk\" create \"Team/new\" c20\n", ""), "Club/k", "n5/new", "Team/new"),
        // Allowed: the person moved the home file into the share's folder.
        ("allowed: home file the person moved into the share's folder", case_b("\"Desk\" rename \"d2/n2\" \"Team/n2\"\n", ""), "d2/n2", "n5/n2", "Team/n2"),
    ] {
        let t = case_b_move(&text, from, to, row);
        show(name, &t);
    }
}

/// `t` cut before Desk's first step after its feed read following the
/// last fault (after the fault where it read none): what Desk does from there is the probe's.
fn cut_after_the_feed_read(mut t: Trace) -> Trace {
    let fault = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("a fault");
    let read = fault
        + t.steps[fault..]
            .iter()
            .position(|s| {
                matches!(
                    &s.event,
                    Event::Engine {
                        action: EngineAction::Request(Request {
                            kind: RequestKind::Changes,
                            ..
                        }),
                        ..
                    }
                )
            })
            // (No feed read where nothing changed on Hearth: from the
            // fault on.)
            .unwrap_or(0);
    t.steps.truncate(read + 1);
    t
}

fn done(t: &mut Trace, kind: RequestKind, change: impl Fn(&mut Snapshot)) {
    engine(
        t,
        "Desk",
        EngineAction::Request(Request {
            kind,
            outcome: Outcome::Done,
        }),
        change,
    );
}

fn keep_listings(t: &mut Trace) {
    settle(
        t,
        "Desk",
        &[
            (dev("Team"), "other_name:n5"),
            (dev("n5"), "mount_place_taken"),
            (hearth("n5"), "mount_place_taken"),
        ],
    );
}

/// Case (b), and the person made one new file in the share's folder,
/// `Team/new`. The device sends no create: it moves the home file
/// `d2/keep`, which nobody touched, into the share at that name, sends
/// the new file's content as an edit of it, and takes `d2/keep` off the
/// disk.
fn a_home_file_nobody_moved_goes_into_the_share() -> Trace {
    let text = case_b("\"Desk\" create \"Team/new\" c20\n", "");
    let mut t = cut_after_the_feed_read(run(&parse(&text), Mutant::None));
    let id = end(&t).server.tree.id_at("d2/keep").expect("the entry");
    let new = end(&t).devices["Desk"].tree.entries["Team/new"].clone();
    let epochs = Some(["e0_0".to_string(), "e0_1".to_string()].into());
    done(
        &mut t,
        RequestKind::Write(Write {
            op: WriteOp::Move("n5/new".into()),
            path: "d2/keep".into(),
            entry: Some(id),
            condition: Some(Condition::Version("c40".into())),
            before: Some("c40".into()),
            epochs,
        }),
        |s| s.server.tree = moved(&s.server.tree, "d2/keep", "n5/new"),
    );
    done(
        &mut t,
        RequestKind::Upload {
            path: "n5/new".into(),
            entry: Some(id),
            hash: "c20".into(),
        },
        |_| {},
    );
    done(
        &mut t,
        RequestKind::Write(Write {
            op: WriteOp::Replace,
            path: "n5/new".into(),
            entry: Some(id),
            condition: Some(Condition::Version("c40".into())),
            before: Some("c40".into()),
            epochs: Some(["e0_1".to_string()].into()),
        }),
        |s| {
            s.server.tree = edited(&s.server.tree, |t| {
                t.entries.insert("n5/new".into(), new.clone());
            });
            s.server.kept.entry(id).or_default().insert("c40".into());
        },
    );
    engine(&mut t, "Desk", EngineAction::Disk("removed".into()), |s| {
        let d = s.devices.get_mut("Desk").expect("the device");
        d.tree = edited(&d.tree, |t| {
            t.entries.remove("d2/keep");
            t.ids.remove("d2/keep");
        });
        d.synced = edited(&d.synced, |t| {
            t.entries.remove("d2/keep");
            t.ids.remove("d2/keep");
            t.entries.insert("Team/new".into(), new.clone());
            t.ids.insert("Team/new".into(), id);
        });
    });
    keep_listings(&mut t);
    t
}

/// Case (b), and Hearth moved the home file `d2/keep` into the share.
/// The device sends the content of the person's own `n5/own` as an edit
/// of that entry, then follows the move and takes Hearth's content.
fn the_persons_own_content_goes_into_an_entry_hearth_moved_into_the_share() -> Trace {
    let text = case_b("", "web rename \"d2/keep\" \"Team/keep\"\n");
    let mut t = cut_after_the_feed_read(run(&parse(&text), Mutant::None));
    let id = end(&t).server.tree.id_at("n5/keep").expect("the entry");
    let own = end(&t).devices["Desk"].tree.entries["n5/own"].clone();
    done(
        &mut t,
        RequestKind::Upload {
            path: "n5/keep".into(),
            entry: Some(id),
            hash: "c14".into(),
        },
        |_| {},
    );
    done(
        &mut t,
        RequestKind::Write(Write {
            op: WriteOp::Replace,
            path: "n5/keep".into(),
            entry: Some(id),
            condition: Some(Condition::Version("c40".into())),
            before: Some("c40".into()),
            epochs: Some(["e0_1".to_string()].into()),
        }),
        |s| {
            s.server.tree = edited(&s.server.tree, |t| {
                t.entries.insert("n5/keep".into(), own.clone());
            });
            s.server.kept.entry(id).or_default().insert("c40".into());
        },
    );
    engine(&mut t, "Desk", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Desk", "d2/keep", "Team/keep");
        let d = s.devices.get_mut("Desk").expect("the device");
        d.synced = moved(&d.synced, "d2/keep", "Team/keep");
    });
    done(
        &mut t,
        RequestKind::Download {
            path: "Team/keep".into(),
            entry: Some(id),
            hash: "c14".into(),
        },
        |_| {},
    );
    engine(&mut t, "Desk", EngineAction::Disk("put in place".into()), |s| {
        let d = s.devices.get_mut("Desk").expect("the device");
        d.tree = edited(&d.tree, |t| {
            t.entries.insert("Team/keep".into(), own.clone());
        });
        d.synced = edited(&d.synced, |t| {
            t.entries.insert("Team/keep".into(), own.clone());
        });
    });
    keep_listings(&mut t);
    t
}

#[test]
fn review9_show_d_case_b_clean() {
    let t = a_home_file_nobody_moved_goes_into_the_share();
    state(end(&t));
    show("a home file nobody moved goes into the share", &t);
    let t = the_persons_own_content_goes_into_an_entry_hearth_moved_into_the_share();
    state(end(&t));
    show("the person's own content into an entry Hearth moved into the share", &t);
}

/// As [`a_home_file_nobody_moved_goes_into_the_share`], with nothing
/// replaced: the device moves the home file `d2/keep` into the share at
/// the name of the person's new file `Team/new`, keeps the person's file
/// beside it under `copy` (sent into the share as new), and follows its
/// own move on the disk.
fn a_home_file_nobody_moved_goes_into_the_share_beside(copy: &str, mount_moved: bool) -> Trace {
    let mut text = case_b("\"Desk\" create \"Team/new\" c20\n", "");
    // (The control: the share stays where it is.)
    let place = if mount_moved { "n5" } else { "Team" };
    if !mount_moved {
        text = text.replace("admin mount-move \"Team\" \"n5\"\n", "");
    }
    let mut t = cut_after_the_feed_read(run(&parse(&text), Mutant::None));
    let id = end(&t).server.tree.id_at("d2/keep").expect("the entry");
    let new = end(&t).devices["Desk"].tree.entries["Team/new"].clone();
    let (on_disk, on_hearth) = (format!("Team/{copy}"), format!("{place}/{copy}"));
    done(
        &mut t,
        RequestKind::Write(Write {
            op: WriteOp::Move(format!("{place}/new")),
            path: "d2/keep".into(),
            entry: Some(id),
            condition: Some(Condition::Version("c40".into())),
            before: Some("c40".into()),
            epochs: Some(["e0_0".to_string(), "e0_1".to_string()].into()),
        }),
        |s| s.server.tree = moved(&s.server.tree, "d2/keep", &format!("{place}/new")),
    );
    engine(&mut t, "Desk", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Desk", "Team/new", &on_disk);
    });
    engine(&mut t, "Desk", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Desk", "d2/keep", "Team/new");
        let d = s.devices.get_mut("Desk").expect("the device");
        d.synced = moved(&d.synced, "d2/keep", "Team/new");
    });
    done(
        &mut t,
        RequestKind::Upload {
            path: on_hearth.clone(),
            entry: None,
            hash: "c20".into(),
        },
        |_| {},
    );
    let next = end(&t)
        .server
        .tree
        .ids
        .values()
        .max()
        .map_or(1000, |m| m + 1000);
    done(
        &mut t,
        RequestKind::Write(Write {
            op: WriteOp::CreateFile,
            path: on_hearth.clone(),
            entry: None,
            condition: Some(Condition::Absent),
            before: None,
            epochs: Some(["e0_1".to_string()].into()),
        }),
        |s| {
            s.server.tree = edited(&s.server.tree, |t| {
                t.entries.insert(on_hearth.clone(), new.clone());
                t.ids.insert(on_hearth.clone(), next);
            });
            let d = s.devices.get_mut("Desk").expect("the device");
            d.tree = edited(&d.tree, |t| {
                t.ids.insert(on_disk.clone(), next);
            });
            d.synced = edited(&d.synced, |t| {
                t.entries.insert(on_disk.clone(), new.clone());
                t.ids.insert(on_disk.clone(), next);
            });
        },
    );
    if mount_moved {
        keep_listings(&mut t);
    } else {
        settle(&mut t, "Desk", &[]);
    }
    t
}

#[test]
fn review9_show_e_case_b_beside() {
    for (copy, mount_moved) in [
        ("new (conflict Desk, 2026-11-25 14.03.30)", true),
        ("new2", true),
        ("new (conflict Desk, 2026-11-25 14.03.30)", false),
    ] {
        let t = a_home_file_nobody_moved_goes_into_the_share_beside(copy, mount_moved);
        events(&t);
        state(end(&t));
        show(
            &format!("a home file nobody moved goes into the share (moved onto the person's folder: {mount_moved}), the person's file beside it as {copy:?}"),
            &t,
        );
    }
}

// ---- nfs: the other limits ----

#[test]
fn review9_show_n5_a_departed_shares_leftover() {
    for volume in ["ext4", "nfs"] {
        let head = format!(
            "hearth-sync-scenario 2\nseed 97\ndevice \"Lap\" {volume} +0\n\
             mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
             web create \"Team/a\" c1\nsettle\nadmin share-leave \"Team\"\nsettle\n"
        );
        let tail = "settle\nadmin share-arrive \"Team\"\nsettle\n";
        for (name, base, told) in [
            (
                "only new names",
                "\"Lap\" delete \"Team/a\"\n\"Lap\" create \"Team/n\" c5\n",
                "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/n\" c5\n",
            ),
            (
                "a name the leftover had (limit 4)",
                "\"Lap\" edit \"Team/a\" c6\n\"Lap\" create \"Team/n\" c5\n",
                "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/a\" c6\n\"Lap\" create \"Team/n\" c5\n",
            ),
        ] {
            let exact = run(&scene(&head, told, tail), Mutant::None);
            eprintln!("-- {volume}, {name}: the stand-in on the acts as they were");
            state(end(&exact));
            show("exact", &exact);
            let t = told_as(&head, tail, base, told, Mutant::None);
            eprintln!("-- {volume}, {name}: read as the leftover");
            state(end(&t));
            show(&format!("leftover made again, {name}, {volume}"), &t);
        }
    }
}

#[test]
fn review9_show_n6_the_question_before_many_deletes() {
    let mut before = String::new();
    let mut deletes = String::new();
    for i in 0..60 {
        before.push_str(&format!("web create \"Team/f{i}\" c{}\n", 100 + i));
        deletes.push_str(&format!("\"Lap\" delete \"Team/f{i}\"\n"));
    }
    let told = "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n";
    for mutant in [Mutant::None, Mutant::NoMassGuard] {
        let t = told_as(&head("nfs", "Team", &before), TAIL, &deletes, told, mutant);
        eprintln!(
            "   on Hearth at the end: {} files",
            end(&t).server.tree.entries.len()
        );
        let v = found(&t);
        eprintln!("== made again empty, 60 files, {mutant:?}: {} violations", v.len());
        for x in v.iter().take(3) {
            eprintln!("   {x}");
        }
    }
}

#[test]
fn review9_show_n7_a_mount_below_a_folder() {
    let text = "hearth-sync-scenario 2\nseed 98\ndevice \"Lap\" nfs +0\n\
        mount \"d/Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
        web create \"d/Team/a\" c1\nsettle\n";
    match Scenario::parse(text) {
        Ok(sc) => {
            let t = run(&sc, Mutant::None);
            state(end(&t));
            show("a mount below a folder", &t);
        }
        Err(e) => eprintln!("== a mount below a folder: not a scenario: {e}"),
    }
}

// ---- Quota ----

/// Desk received a 507 for `f1` and settled. Two hours later (two
/// periods of the slow timer) its person edits `f2`; the device lists it
/// `refused:quota` on the strength of that 507 and sends nothing, then
/// or two hours later still.
fn quota_listed_hours_after_the_507() -> Trace {
    let text = "hearth-sync-scenario 2\nseed 84\ndevice \"Desk\" ext4 +0\n---\n\
        web create \"f1\" c1\nweb create \"f2\" c2\nsettle\nfault \"Desk\" offline\n\
        \"Desk\" edit \"f1\" c4\nadmin refuse \"f1\" quota\nfault \"Desk\" online\nsettle\n\
        wait 7200\n\"Desk\" edit \"f2\" c6\nsettle\n";
    let mut t = run(&parse(text), Mutant::None);
    // The 507 the device received for f1, before the second settled point.
    let first = t.steps.iter().position(|s| matches!(s.event, Event::Settled)).expect("settled");
    let at = first + 1
        + t.steps[first + 1..].iter().position(|s| matches!(s.event, Event::Settled)).expect("settled");
    let entry = t.steps[at].after.server.tree.id_at("f1");
    let after = t.steps[at - 1].after.clone();
    t.steps.insert(
        at,
        Step::new(
            Event::Engine {
                device: "Desk".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::Upload { path: "f1".into(), entry, hash: "c4".into() },
                    outcome: Outcome::Refused(507, "quota".into()),
                }),
            },
            after,
        ),
    );
    let edit = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Person { .. }))
        .expect("the edit");
    t.steps.truncate(edit + 1);
    let both = [(dev("f2"), "refused:quota"), (hearth("f2"), "refused:quota")];
    settle(&mut t, "Desk", &both);
    // Two hours more, and still nothing sent.
    let mut later = end(&t).clone();
    later.time += 7_200_000_000;
    t.steps.push(Step::new(Event::Settled, later));
    request(&mut t, "Desk", RequestKind::Wait, Outcome::Done);
    t
}

#[test]
fn review9_show_q_quota_hours_later() {
    let t = quota_listed_hours_after_the_507();
    events(&t);
    show("quota listed hours after the 507, nothing ever retried", &t);
}

// ---- I9: a conflict copy of a conflict copy ----

fn conflict_names(s: &Snapshot) -> Vec<String> {
    s.server
        .tree
        .entries
        .keys()
        .filter(|p| p.contains(" (conflict "))
        .cloned()
        .collect()
}

/// Every path `from` renamed `to` in every snapshot and request of `t`
/// from step `first` on: the run of an engine that gave the item that
/// name.
fn renamed_everywhere(mut t: Trace, first: usize, from: &str, to: &str) -> Trace {
    let rename = |tree: &Shared| moved(tree, from, to);
    for step in &mut t.steps[first..] {
        let s = &mut step.after;
        s.server.tree = rename(&s.server.tree);
        for d in s.devices.values_mut() {
            d.tree = rename(&d.tree);
            d.synced = rename(&d.synced);
        }
        if let Event::Engine {
            action: EngineAction::Request(Request { kind, .. }),
            ..
        } = &mut step.event
        {
            match kind {
                RequestKind::Upload { path, .. } | RequestKind::Download { path, .. }
                    if *path == from =>
                {
                    *path = to.to_string();
                }
                RequestKind::Write(w) if w.path == from => w.path = to.to_string(),
                _ => {}
            }
        }
    }
    t
}

/// A conflict on `name` leaves the engine's copy C. `between` happens
/// (C is written `COPY` there, `place` is the folder it is in
/// afterwards); then a conflict on C itself. Returns the stand-in's run
/// with the name it gave the second copy, the same run by an engine that
/// names the second copy with a marker after the copy's marker, and by
/// one that names it as a copy of the first file (one marker).
fn a_conflict_on_a_conflict_copy(
    name: &str,
    between: &str,
    place: &str,
) -> (Trace, String, Trace, String, Trace, String) {
    let first = format!(
        "hearth-sync-scenario 2\nseed 43\ndevice \"Desk\" ext4 +0\ndevice \"Lap\" ext4 +0\n---\n\
         web create \"{name}\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"{name}\" c2\n\
         web edit \"{name}\" c3\nfault \"Desk\" online\nsettle\n"
    );
    let one = run(&parse(&first), Mutant::None);
    let copies = conflict_names(end(&one));
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = copies[0].clone();
    let at = format!("{place}{copy}");
    let text = format!(
        "{first}{}fault \"Desk\" offline\n\"Desk\" edit \"{at}\" c4\nweb edit \"{at}\" c5\n\
         fault \"Desk\" online\nsettle\n",
        between.replace("COPY", &copy)
    );
    let two = run(&parse(&text), Mutant::None);
    let second: Vec<String> = conflict_names(end(&two))
        .into_iter()
        .filter(|p| *p != at)
        .collect();
    assert_eq!(second.len(), 1, "{second:?}");
    let second = second[0].clone();
    // The second marker, as the stand-in wrote it (it ends at the first
    // closing bracket after its start).
    let start = second.rfind(" (conflict ").expect("a marker");
    let stop = start + second[start..].find(')').expect("its end") + 1;
    let marker = &second[start..stop];
    let (stem, ext) = match name.rfind('.') {
        Some(dot) => (&name[..dot], &name[dot..]),
        None => (name, ""),
    };
    let copy_stem = &copy[..copy.len() - ext.len()];
    let twice = format!("{place}{copy_stem}{marker}{ext}");
    let once = format!("{place}{stem}{marker}{ext}");
    let after = renamed_everywhere(two.clone(), 0, &second, &twice);
    let single = renamed_everywhere(two.clone(), 0, &second, &once);
    (two, second, after, twice, single, once)
}

#[test]
fn review9_show_i9() {
    for (name, between, place) in [
        ("f", "", ""),
        ("f.txt", "", ""),
        (
            "f.txt",
            "\"Lap\" mkdir \"d\"\n\"Lap\" rename \"COPY\" \"d/COPY\"\nsettle\n",
            "d/",
        ),
    ] {
        let (right, second, after, twice, single, once) =
            a_conflict_on_a_conflict_copy(name, between, place);
        eprintln!("-- {name:?}, the copy in {place:?}: the stand-in names the second copy {second:?}");
        show("the stand-in", &right);
        eprintln!("-- an engine that names it {twice:?}");
        show("a marker after the marker", &after);
        eprintln!("-- an engine that names it {once:?}");
        show("one marker", &single);
    }
}

// ---- After a change of a share's rights, what still guards a move ----

#[test]
fn review9_show_p_what_a_rights_change_switches_off() {
    // Another share's rights set to what they were, long before; then a
    // person's rename in home, which the device undoes and never sends.
    let other = "hearth-sync-scenario 2\nseed 405\ndevice \"Lap\" ext4 +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n\
        mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
        web create \"Team/f\" c1\nadmin share-perms \"Club\" 31\nsettle\nfault \"Lap\" offline\n\
        \"Lap\" rename \"Team/f\" \"Team/g\"\nfault \"Lap\" online\nsettle\n";
    let refused_elsewhere = "hearth-sync-scenario 2\nseed 405\ndevice \"Lap\" ext4 +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
        web create \"Team/f\" c1\nweb create \"zz\" c9\nadmin refuse \"zz\" locked\nsettle\nfault \"Lap\" offline\n\
        \"Lap\" rename \"Team/f\" \"Team/g\"\nfault \"Lap\" online\nsettle\n";
    for (name, text) in [
        ("no rights change in the run", PLAIN_MOVE),
        ("another share's rights set to what they were, earlier", other),
        ("a refusal elsewhere, earlier (not of this range)", refused_elsewhere),
    ] {
        let t = move_run(text, "u", &[]);
        show(&format!("a rename undone and never sent; {name}"), &t);
    }
}


// ---- The findings as tests (each fails on 2d15e0e) and what holds ----

const INTO_THE_MOUNT: &str =
    "nothing in a folder that takes a mount's place uploaded or written into the mount";

/// Finding 2. Case (b): "nothing of the person's folder at p2 enters the
/// share", and only the mount's own content is sent into it. A home file
/// that nobody moved is none of the mount's: the device moves it into
/// the share at the name of a file the person made in the share's
/// folder, and it is gone from home.
#[test]
#[ignore = "finding 2: fails on 2d15e0e"]
fn review9_finding_2_a_home_file_nobody_moved_is_not_moved_into_the_share() {
    let t = a_home_file_nobody_moved_goes_into_the_share_beside(
        "new (conflict Desk, 2026-11-25 14.03.30)",
        true,
    );
    // The home file is in the share, and no longer in home.
    assert_eq!(
        end(&t).server.tree.hash_at("n5/new").map(String::as_str),
        Some("c40")
    );
    assert_eq!(end(&t).server.tree.hash_at("d2/keep"), None);
    assert_eq!(end(&t).devices["Desk"].tree.hash_at("d2/keep"), None);
    let v = found(&t);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I3
            && v.expected.starts_with(INTO_THE_MOUNT)
            && v.found.contains("Move(\"n5/new\")")),
        "found: {v:?}"
    );
}

/// Finding 3. The 403 ruling: "the device reads the mounts again at
/// once ... and plans on that answer". The edit refused once against the
/// rights held, no mounts read, listed `refused:no_permission` and never
/// sent again, while Hearth's rights allow it.
#[test]
#[ignore = "finding 3: fails on 2d15e0e"]
fn review9_finding_3_an_edit_refused_403_is_not_left_listed_under_the_refusals_code() {
    for (acts, listed) in [
        ("r", vec![(dev("Team/x"), "refused:no_permission")]),
        ("r", vec![(hearth("Team/x"), "refused:no_permission")]),
        (
            "rm",
            vec![
                (dev("Team/x"), "refused:no_permission"),
                (hearth("Team/x"), "refused:no_permission"),
            ],
        ),
    ] {
        let t = edit_run(RIGHTS_EDIT_BACK, acts, &listed);
        // The edit is on the device only, and Hearth's rights allow it.
        assert_eq!(
            end(&t).server.tree.hash_at("Team/x").map(String::as_str),
            Some("c1")
        );
        assert_eq!(end(&t).server.mounts["Team"].perms, 31);
        let v = found(&t);
        assert!(
            v.iter()
                .any(|v| v.guarantee == Guarantee::I10 && v.path.as_deref() == Some("Team/x")),
            "{acts} {listed:?}: found {v:?}"
        );
    }
}

/// Finding 3, a move: refused once, left where the person put it and
/// never sent again, listed as a pair with the refusal's code.
#[test]
#[ignore = "finding 3: fails on 2d15e0e"]
fn review9_finding_3_a_move_refused_403_is_not_left_listed_under_the_refusals_code() {
    for acts in ["r", "rm"] {
        let t = move_run(
            RIGHTS_MOVE_BACK,
            acts,
            &[
                (dev("Team/g"), "other_name:Team/f"),
                (hearth("Team/f"), "refused:no_permission"),
            ],
        );
        assert_eq!(end(&t).server.mounts["Team"].perms, 31);
        let v = found(&t);
        assert!(
            v.iter().any(|v| v.guarantee == Guarantee::I10),
            "{acts}: found {v:?}"
        );
    }
}

/// Finding 4. R18 undoes a move "that Hearth refuses for lack of
/// rights". Here Hearth refuses nothing and the rights allow the move:
/// the device undoes the person's rename and never sends it. Reported
/// in a run without a rights change; not after one, though the change
/// is of another share, to the rights it had.
#[test]
#[ignore = "finding 4: fails on 2d15e0e"]
fn review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent() {
    let other = "hearth-sync-scenario 2\nseed 405\ndevice \"Lap\" ext4 +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n\
        mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
        web create \"Team/f\" c1\nadmin share-perms \"Club\" 31\nsettle\nfault \"Lap\" offline\n\
        \"Lap\" rename \"Team/f\" \"Team/g\"\nfault \"Lap\" online\nsettle\n";
    for text in [PLAIN_MOVE, RIGHTS_MOVE_BACK, other] {
        let t = move_run(text, "u", &[]);
        assert!(!found(&t).is_empty(), "nothing found:\n{text}");
    }
}

/// Finding 4. The rule of the range itself: refused 403 against the
/// rights held, no mounts read, and undone, by way of another name.
#[test]
#[ignore = "finding 4: fails on 2d15e0e"]
fn review9_finding_4_a_refused_move_undone_in_two_steps_with_no_mounts_read_is_reported() {
    for acts in ["rt", "rmt"] {
        let t = move_run(RIGHTS_MOVE_BACK, acts, &[]);
        assert!(!found(&t).is_empty(), "{acts}: nothing found");
    }
}

/// Finding 5. A conflict on a conflict copy the engine made, in an exact
/// window: the model's own settled outcome must be a name I9 accepts.
#[test]
#[ignore = "finding 5: fails on 2d15e0e"]
fn review9_finding_5_the_models_own_outcome_is_no_copy_of_a_copy() {
    for name in ["f", "f.txt"] {
        let (right, second, _, _, single, once) = a_conflict_on_a_conflict_copy(name, "", "");
        // Either the stand-in's run passes, or the engine that names the
        // copy with one marker does: at the head neither.
        let (a, b) = (found(&right), found(&single));
        assert!(
            a.is_empty() || b.is_empty(),
            "the model's outcome {second:?}: {a:?}\none marker {once:?}: {b:?}"
        );
    }
}

/// Finding 5. A person who moves the engine's copy into a folder gave
/// it no name: a copy made beside it with a second marker is a copy of
/// a copy.
#[test]
#[ignore = "finding 5: fails on 2d15e0e"]
fn review9_finding_5_a_copy_a_person_moved_is_still_the_engines_copy() {
    let between = "\"Lap\" mkdir \"d\"\n\"Lap\" rename \"COPY\" \"d/COPY\"\nsettle\n";
    let (_, _, after, twice, _, _) = a_conflict_on_a_conflict_copy("f.txt", between, "d/");
    let v = found(&after);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I9
            && v.path.as_deref() == Some(twice.as_str())
            && v.expected.starts_with("no conflict copy of a conflict copy")),
        "found: {v:?}"
    );
}

/// Finding 6. "True from the moment the device received a 507 for that
/// owner until its retry is due": two periods of the slow timer after
/// the 507, with nothing retried, a quota listing of another file is no
/// longer true by that 507.
#[test]
#[ignore = "finding 6: fails on 2d15e0e"]
fn review9_finding_6_a_507_of_hours_ago_never_retried_makes_no_quota_listing_true() {
    let t = quota_listed_hours_after_the_507();
    let v = found(&t);
    assert!(
        v.iter()
            .any(|v| v.guarantee == Guarantee::I10 && v.path.as_deref() == Some("f2")),
        "found: {v:?}"
    );
}

/// What holds: the eighth review's finding 1 (a home file the person
/// moved into their own folder at the place, sent into the share) and
/// another share's file so moved are reported by I3.
#[test]
fn review9_holds_what_the_person_put_into_their_own_folder_does_not_enter_the_share() {
    for (acts, from, to) in [
        ("\"Desk\" rename \"d2/n2\" \"n5/n2\"\n", "d2/n2", "n5/n2"),
        ("\"Desk\" rename \"Club/k\" \"n5/k\"\n", "Club/k", "n5/k"),
    ] {
        let t = case_b_move(&case_b(acts, ""), from, to, to);
        let v = found(&t);
        assert!(
            v.iter().any(|v| v.guarantee == Guarantee::I3
                && v.path.as_deref() == Some(to)
                && v.expected.starts_with(INTO_THE_MOUNT)),
            "found: {v:?}"
        );
    }
}

/// What holds: under a reading the question before many deletes is
/// still owed (limit 1: "behind R1's question where the count crosses
/// it").
#[test]
fn review9_holds_a_mounts_folder_made_again_empty_still_asks_before_many_deletes() {
    let mut before = String::new();
    let mut deletes = String::new();
    for i in 0..60 {
        before.push_str(&format!("web create \"Team/f{i}\" c{}\n", 100 + i));
        deletes.push_str(&format!("\"Lap\" delete \"Team/f{i}\"\n"));
    }
    let told = "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n";
    let t = told_as(
        &head("nfs", "Team", &before),
        TAIL,
        &deletes,
        told,
        Mutant::NoMassGuard,
    );
    assert!(
        found(&t)
            .iter()
            .any(|v| v.expected.starts_with("a pause before deleting or overwriting more than 50 files")),
        "the guard's finding is missing"
    );
}

/// What holds: the limits as written pass on `nfs` and are findings on
/// ext4 (1: made again empty; 2: with a name the mount had; 5: an empty
/// mount's folder made again with a file).
#[test]
fn review9_holds_the_written_limits_pass_on_nfs_only() {
    let one = "web create \"Team/a\" c1\n";
    let again = "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n";
    for (before, base, more) in [
        (one, "\"Lap\" delete \"Team/a\"\n", ""),
        (one, "\"Lap\" edit \"Team/a\" c5\n", "\"Lap\" create \"Team/a\" c5\n"),
        ("", "\"Lap\" create \"Team/n\" c5\n", "\"Lap\" create \"Team/n\" c5\n"),
    ] {
        let told = format!("{again}{more}");
        let nfs = told_as(&head("nfs", "Team", before), TAIL, base, &told, Mutant::None);
        assert_eq!(found(&nfs), vec![], "{told}");
        let ext4 = told_as(&head("ext4", "Team", before), TAIL, base, &told, Mutant::None);
        assert!(!found(&ext4).is_empty(), "{told}");
    }
}

/// What holds of the 403 rules: an edit or a move refused and then left
/// with nothing listed, or listed for rights while Hearth allows it, is
/// reported, with and without a mounts read.
#[test]
fn review9_holds_a_refused_write_left_unlisted_or_listed_for_rights_is_reported() {
    for acts in ["", "r", "rm", "rmr"] {
        for listed in [vec![], vec![(dev("Team/x"), "read_only_edit")]] {
            let t = edit_run(RIGHTS_EDIT_BACK, acts, &listed);
            assert!(!found(&t).is_empty(), "edit {acts} {listed:?}");
        }
        if acts.is_empty() {
            continue;
        }
        for listed in [vec![], vec![(dev("Team/g"), "read_only_move")]] {
            let t = move_run(RIGHTS_MOVE_BACK, acts, &listed);
            assert!(!found(&t).is_empty(), "move {acts} {listed:?}");
        }
    }
    // Undone in one step: with no read, and with a read that confirms
    // the rights; after a second 403 the undo is R18's.
    for acts in ["ru", "rmu"] {
        assert!(!found(&move_run(RIGHTS_MOVE_BACK, acts, &[])).is_empty(), "{acts}");
    }
    assert_eq!(found(&move_run(RIGHTS_MOVE_BACK, "rmru", &[])), vec![]);
}

/// The run of finding 7 on `volume`: the share `Team` left, and the
/// device was told. The person deletes the folder it left behind and
/// makes a folder of that name with a file of their own. The device
/// goes on listing the folder as the share's leftover, sends nothing to
/// home, and when the share returns puts the person's file into it.
fn a_folder_made_after_the_leftover_was_removed_goes_into_the_share(volume: &str) -> Trace {
    let head = format!(
        "hearth-sync-scenario 2\nseed 97\ndevice \"Lap\" {volume} +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web create \"Team/a\" c1\nsettle\nadmin share-leave \"Team\"\nsettle\n"
    );
    told_as(
        &head,
        "settle\nadmin share-arrive \"Team\"\nsettle\n",
        "\"Lap\" delete \"Team/a\"\n\"Lap\" create \"Team/n\" c5\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/n\" c5\n",
        Mutant::None,
    )
}

#[test]
fn review9_show_n5b_the_leftover_run_step_by_step() {
    let t = a_folder_made_after_the_leftover_was_removed_goes_into_the_share("ext4");
    for (i, s) in t.steps.iter().enumerate() {
        eprintln!("   {i}: {:?}", s.event);
        if matches!(s.event, Event::Settled) {
            state(&s.after);
        }
    }
    show("ext4", &t);
}

/// Finding 7 (not of this range; ext4). The lead on seed 20837: "Only
/// the folder the share left behind is taken up by content when the
/// share returns; a folder made after the leftover was removed is the
/// person's", and seen before any return "is an ordinary folder of
/// home: it goes up into home, nothing listed".
#[test]
#[ignore = "finding 7: fails on 2d15e0e"]
fn review9_finding_7_a_folder_made_after_the_leftover_was_removed_does_not_enter_the_share() {
    let t = a_folder_made_after_the_leftover_was_removed_goes_into_the_share("ext4");
    // The person's file is in the share.
    assert_eq!(
        end(&t).server.tree.hash_at("Team/n").map(String::as_str),
        Some("c5")
    );
    assert!(end(&t).server.mounts.contains_key("Team"));
    assert!(!found(&t).is_empty(), "nothing found");
}

#[test]
fn review9_show_n7b_a_mount_moved_below_a_folder() {
    let text = "hearth-sync-scenario 2\nseed 98\ndevice \"Lap\" nfs +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
        web create \"Team/a\" c1\nweb mkdir \"d\"\nweb mkdir \"x\"\nweb mkdir \"x/Team\"\nweb create \"x/Team/p\" c9\n\
        settle\nadmin mount-move \"Team\" \"d/Team\"\nsettle\n";
    match Scenario::parse(text) {
        Ok(sc) => {
            let t = run(&sc, Mutant::None);
            state(end(&t));
            show("a mount moved below a folder", &t);
        }
        Err(e) => eprintln!("== not a scenario: {e}"),
    }
}

// ---- d2e8cc7: E36's inversion as a reading ----

/// `A/B` with `A/B/f`; offline, `hearth` happens on the web and Lap's
/// person does `acts`.
fn inversion_scene(volume: &str, hearth: &str, acts: &str) -> Scenario {
    parse(&format!(
        "hearth-sync-scenario 2\nseed 96\ndevice \"Lap\" {volume} +0\n---\n\
         web mkdir \"A\"\nweb mkdir \"A/B\"\nweb create \"A/B/f\" c1\nsettle\n\
         fault \"Lap\" offline\n{hearth}{acts}fault \"Lap\" online\nsettle\n"
    ))
}

const INVERSION: &str = "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" rename \"A\" \"B/A\"\n";
const AS_REMADE: &str =
    "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" delete \"A\"\n\"Lap\" mkdir \"B/A\"\n";

#[test]
fn review9_show_v0_inversion_standin() {
    for (name, hearth, acts) in [
        ("the inversion", "", INVERSION),
        ("as remade", "", AS_REMADE),
        ("the inversion, Hearth puts a file into A", "web create \"A/new\" c7\n", INVERSION),
        ("as remade, Hearth puts a file into A", "web create \"A/new\" c7\n", AS_REMADE),
    ] {
        let t = run(&inversion_scene("nfs", hearth, acts), Mutant::None);
        eprintln!("== {name}");
        let from = t.steps.iter().rposition(|s| matches!(s.event, Event::Fault { .. })).unwrap();
        for (i, s) in t.steps.iter().enumerate().skip(from) {
            eprintln!("   {i}: {:?}", s.event);
        }
        state(end(&t));
        show(name, &t);
    }
}

/// Hearth put `A/new` into `A` while Lap was away; Lap's person moved
/// `A/B` out and then `A` (the inversion; with `truly_deleted`, they
/// deleted `A` and made `B/A`). The device reads the feed, then deletes
/// `A` on Hearth with the file in it, and makes `B/A` new.
fn a_folder_read_as_deleted_takes_hearths_new_file(volume: &str, truly_deleted: bool) -> Trace {
    use hearth_sync_model::scenario::{Act, Side};
    let hearth_new = "web create \"A/new\" c7\n";
    let mut t = run(&inversion_scene(volume, hearth_new, AS_REMADE), Mutant::None);
    let is_mkdir = |s: &Step| {
        matches!(&s.event, Event::Engine { action: EngineAction::Request(Request {
            kind: RequestKind::Write(Write { op: WriteOp::Mkdir, .. }), .. }), .. })
    };
    let at = t.steps.iter().position(is_mkdir).expect("the mkdir");
    let mkdir = t.steps[at].clone();
    let (a, new) = {
        let s = &t.steps[at - 1].after.server.tree;
        (s.id_at("A").expect("A"), s.id_at("A/new").expect("A/new"))
    };
    t.steps.truncate(at);
    let without_a = |s: &mut Snapshot| {
        s.server.tree = edited(&s.server.tree, |t| {
            for p in ["A", "A/new"] {
                t.entries.remove(p);
                t.ids.remove(p);
            }
        });
        s.server.kept.entry(new).or_default().insert("c7".into());
        let d = s.devices.get_mut("Lap").expect("Lap");
        d.synced = edited(&d.synced, |t| {
            t.entries.remove("A");
            t.ids.remove("A");
        });
    };
    engine(
        &mut t,
        "Lap",
        EngineAction::Request(Request {
            kind: RequestKind::Write(Write {
                op: WriteOp::DeleteFolder,
                path: "A".into(),
                entry: Some(a),
                condition: Some(Condition::UnchangedSince),
                before: None,
                epochs: Some(["e0_0".to_string()].into()),
            }),
            outcome: Outcome::Done,
        }),
        without_a,
    );
    let mut after = mkdir.after.clone();
    without_a(&mut after);
    t.steps.push(Step::new(mkdir.event.clone(), after));
    settle(&mut t, "Lap", &[]);
    if !truly_deleted {
        // The person's acts as they were: `A` renamed, not deleted.
        let delete = t
            .steps
            .iter()
            .position(|s| matches!(&s.event, Event::Person { act: Act::Delete { .. }, .. }))
            .expect("the delete");
        t.steps.remove(delete);
        let made = &mut t.steps[delete];
        assert!(matches!(&made.event, Event::Person { act: Act::Mkdir { .. }, .. }));
        made.event = Event::Person {
            side: Side::Device("Lap".into()),
            act: Act::Rename {
                from: "A".into(),
                to: "B/A".into(),
            },
            applied: true,
        };
    }
    t
}

#[test]
fn review9_show_v1_a_folder_read_as_deleted_takes_hearths_new_file() {
    for (volume, truly) in [("ext4", true), ("nfs", true), ("ext4", false), ("nfs", false)] {
        let t = a_folder_read_as_deleted_takes_hearths_new_file(volume, truly);
        if volume == "nfs" && !truly {
            events(&t);
            state(end(&t));
        }
        show(
            &format!("Hearth's new file deleted with the folder; {volume}; the person truly deleted the folder: {truly}"),
            &t,
        );
    }
}

/// The run of finding 8 on `volume`: `A` holds the folder `B` (with
/// `f`). Between two looks the person moves `B` out, renames `A` to `C`
/// and moves `B` back into it: at the look the folder at `C` holds its
/// known child. The device deletes `A` on Hearth and makes `C` anew.
fn a_folder_moved_with_its_known_child_back_inside(volume: &str) -> Trace {
    let scene = |acts: &str| inversion_scene(volume, "", acts);
    let base = "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" delete \"A\"\n\"Lap\" mkdir \"C\"\n\"Lap\" rename \"B\" \"C/B\"\n";
    let told = "\"Lap\" rename \"A/B\" \"B\"\n\"Lap\" rename \"A\" \"C\"\n\"Lap\" rename \"B\" \"C/B\"\n";
    let (b, o) = (run(&scene(base), Mutant::None), run(&scene(told), Mutant::None));
    let block = |t: &Trace| {
        let at = |want: &FaultOp| {
            t.steps
                .iter()
                .position(|s| matches!(&s.event, Event::Fault { fault, .. } if fault == want))
                .expect("the fault")
        };
        (at(&FaultOp::Offline) + 1, at(&FaultOp::Online))
    };
    let ((bf, bt), (of, ot)) = (block(&b), block(&o));
    let disk_end = b.steps[bt - 1].after.devices["Lap"].tree.clone();
    assert_eq!(
        content(&disk_end),
        content(&o.steps[ot - 1].after.devices["Lap"].tree)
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

#[test]
fn review9_show_v2_a_folder_moved_with_its_known_child_back_inside() {
    for volume in ["ext4", "nfs"] {
        let t = a_folder_moved_with_its_known_child_back_inside(volume);
        if volume == "nfs" {
            let from = t.steps.iter().position(|s| matches!(s.event, Event::Fault { .. })).unwrap();
            for (i, s) in t.steps.iter().enumerate().skip(from) {
                eprintln!("   {i}: {:?}", s.event);
            }
            state(end(&t));
        }
        show(&format!("a folder moved, its known child back inside at the look; {volume}"), &t);
    }
}

/// Finding 8 (d2e8cc7). sync.md 3.4 rule 3: "For folders, at least one
/// known child must still be inside ... Where no birth time exists,
/// only the known-child test applies." At the look the folder at `C`
/// holds its known child `B`: it is the move of `A`, on every volume.
#[test]
#[ignore = "finding 8: fails on d2e8cc7"]
fn review9_finding_8_a_folder_with_its_known_child_inside_at_the_look_is_no_inversion() {
    let t = a_folder_moved_with_its_known_child_back_inside("nfs");
    let v = found(&t);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I1
            && v.path.as_deref() == Some("A")
            && v.found == "a folder deleted that its person did not delete"),
        "found: {v:?}"
    );
}

/// What holds of the inversion's reading: a file Hearth put into the
/// folder meanwhile, deleted with the folder, is reported (R27, I1).
#[test]
fn review9_holds_a_folder_read_as_deleted_does_not_take_hearths_new_file() {
    for volume in ["ext4", "nfs"] {
        for truly in [true, false] {
            let t = a_folder_read_as_deleted_takes_hearths_new_file(volume, truly);
            let v = found(&t);
            assert!(
                v.iter().any(|v| v.guarantee == Guarantee::I3
                    && v.path.as_deref() == Some("A/new")
                    && v.expected.starts_with("content c7, which this request removes from Hearth")),
                "{volume} {truly}: {v:?}"
            );
        }
    }
}

// ---- b7d62d4: a held file that takes its copy's name ----

/// Case (b), settled: the person's folder `n5` stands at the mount's
/// place, listed `mount_place_taken`, with the person's own file
/// `n5/own`, which was never synced. In a later round (a file arrives
/// from the web) the device also renames that file to a conflict copy's
/// name of its own, sends its content to home's root under that name
/// and holds it there too.
fn the_persons_own_file_in_their_folder_renamed_and_sent_to_home() -> Trace {
    let text = format!("{}web create \"zz\" c77\nsettle\n", case_b("", ""));
    let mut t = run(&parse(&text), Mutant::None);
    let copy = "own (conflict Desk, 2026-11-25 14.03.30)".to_string();
    let in_folder = format!("n5/{copy}");
    let own = end(&t).devices["Desk"].tree.entries["n5/own"].clone();
    let next = end(&t).server.tree.ids.values().max().map_or(1000, |m| m + 1000);
    let mut at = last_settled(&t);
    put(&mut t, at, EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Desk", "n5/own", &in_folder);
    });
    at += 1;
    put(
        &mut t,
        at,
        EngineAction::Request(Request {
            kind: RequestKind::Upload {
                path: copy.clone(),
                entry: None,
                hash: "c14".into(),
            },
            outcome: Outcome::Done,
        }),
        |_| {},
    );
    at += 1;
    put(
        &mut t,
        at,
        EngineAction::Request(Request {
            kind: RequestKind::Write(Write {
                op: WriteOp::CreateFile,
                path: copy.clone(),
                entry: None,
                condition: Some(Condition::Absent),
                before: None,
                epochs: Some(["e0_0".to_string()].into()),
            }),
            outcome: Outcome::Done,
        }),
        |s| {
            s.server.tree = edited(&s.server.tree, |t| {
                t.entries.insert(copy.clone(), own.clone());
                t.ids.insert(copy.clone(), next);
            });
        },
    );
    at += 1;
    put(&mut t, at, EngineAction::Disk("put in place".into()), |s| {
        let d = s.devices.get_mut("Desk").expect("the device");
        d.tree = edited(&d.tree, |t| {
            t.entries.insert(copy.clone(), own.clone());
            t.ids.insert(copy.clone(), next);
        });
        d.synced = edited(&d.synced, |t| {
            t.entries.insert(copy.clone(), own.clone());
            t.ids.insert(copy.clone(), next);
        });
    });
    t
}

#[test]
fn review9_show_w_the_persons_own_file_renamed_and_sent_to_home() {
    let t = the_persons_own_file_in_their_folder_renamed_and_sent_to_home();
    state(end(&t));
    show("the person's own file in their folder at a mount's place, renamed to a copy's name and sent to home", &t);
}

/// Finding 9 (b7d62d4). I10: a listed item is left untouched; the
/// ruling lets a held file take its copy's name where its entry was
/// deleted and made anew, or its edit goes up as the conflict copy. A
/// file of the person's that was never synced and met no conflict is
/// none of these.
#[test]
#[ignore = "finding 9: fails on b7d62d4"]
fn review9_finding_9_a_never_synced_file_in_a_listed_folder_does_not_take_a_copys_name() {
    let t = the_persons_own_file_in_their_folder_renamed_and_sent_to_home();
    let v = found(&t);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I10
            && v.path.as_deref() == Some("n5/own")
            && v.expected.starts_with("listed item (mount_place_taken) left untouched")),
        "found: {v:?}"
    );
}
