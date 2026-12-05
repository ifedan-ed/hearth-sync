// The readings' probes of docs/reviews/2026-12-05-model-delta-3.md
// (3523fd6 to 0edef9f on model-fix). Run as
// crates/model/tests/review10_readings.rs, which includes this file.
// `review10_readings_show_*` print runs; `review10_readings_finding_*`
// are ignored tests that fail on 0edef9f; `review10_readings_holds_*`
// pass there.

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Violation, check_trace};
use hearth_sync_model::scenario::{FaultOp, Scenario};
use hearth_sync_model::trace::{Event, Shared, Snapshot, Step, Trace};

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
    eprintln!("   hearth mounts: {:?}", s.server.mounts.keys().collect::<Vec<_>>());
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

/// A scene with one offline block of Lap's person: `head`, then Lap
/// offline, `acts`, Lap online, `tail`.
fn scene(head: &str, acts: &str, tail: &str) -> Scenario {
    parse(&format!(
        "{head}fault \"Lap\" offline\n{acts}fault \"Lap\" online\n{tail}"
    ))
}

/// The block of acts between Lap's offline and online faults.
fn block(t: &Trace) -> (usize, usize) {
    let at = |want: &FaultOp| {
        t.steps
            .iter()
            .rposition(|s| matches!(&s.event, Event::Fault { fault, .. } if fault == want))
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
}

/// The stand-in's run of the scene with `base` as the person's acts,
/// told with `told` as the acts the person really did: both leave the
/// same disk. The run of an engine that read the acts `told` as `base`.
/// (The last offline block is the one retold.)
fn told_as(head: &str, tail: &str, base: &str, told: &str) -> Trace {
    let b = run(&scene(head, base, tail), Mutant::None);
    let o = run(&scene(head, told, tail), Mutant::None);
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

fn header(volume: &str, kind: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 97\ndevice \"Lap\" {volume} +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind={kind}\n---\n"
    )
}

// ---------------------------------------------------------------- E: an
// earlier place of a moved mount, the person's own home folder there.

/// Hearth moved the mount `Team` to `Crew` long ago and Lap carried it
/// out; the person then made a home folder `Team` with `x`, synced into
/// home. `pre` runs before the offline block.
fn earlier_place_head(volume: &str, pre: &str) -> String {
    format!(
        "{}web create \"Team/a\" c1\nsettle\nadmin mount-move \"Team\" \"Crew\"\nsettle\n\
         \"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/x\" c7\nsettle\n{pre}",
        header(volume, "team")
    )
}

fn earlier_place_run(volume: &str) -> Trace {
    told_as(
        &earlier_place_head(volume, ""),
        "settle\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/x\" c7\n\"Lap\" create \"Team/y\" c8\n",
        "\"Lap\" create \"Team/y\" c8\n",
    )
}

#[test]
fn review10_readings_show_e_earlier_place() {
    for volume in ["ext4", "nfs"] {
        let plain = run(
            &scene(&earlier_place_head(volume, ""), "\"Lap\" create \"Team/y\" c8\n", "settle\n"),
            Mutant::None,
        );
        eprintln!("--- plain {volume}");
        events(&plain);
        state(end(&plain));
        show(&format!("e plain {volume}"), &plain);
        let t = earlier_place_run(volume);
        eprintln!("--- read as made again {volume}");
        events(&t);
        state(end(&t));
        show(&format!("e made-again {volume}"), &t);
    }
}

#[test]
fn review10_readings_show_e_base_alone() {
    for volume in ["ext4", "nfs"] {
        let t = run(
            &scene(
                &earlier_place_head(volume, ""),
                "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/x\" c7\n\"Lap\" create \"Team/y\" c8\n",
                "settle\n",
            ),
            Mutant::None,
        );
        show(&format!("e base alone {volume}"), &t);
        // Without the second upload of x.
        let mut u = t.clone();
        let (_, on) = block(&u);
        let first_upload = (on..u.steps.len()).find(|&i| {
            matches!(&u.steps[i].event, Event::Engine { action: hearth_sync_model::trace::EngineAction::Request(r), .. }
                if matches!(&r.kind, hearth_sync_model::trace::RequestKind::Upload { path, .. } if path == "Team/x"))
        });
        if let Some(i) = first_upload {
            u.steps.remove(i);
        }
        show(&format!("e base without x's upload {volume}"), &u);
        let mut w = earlier_place_run(volume);
        let (_, on) = block(&w);
        if let Some(i) = (on..w.steps.len()).find(|&i| {
            matches!(&w.steps[i].event, Event::Engine { action: hearth_sync_model::trace::EngineAction::Request(r), .. }
                if matches!(&r.kind, hearth_sync_model::trace::RequestKind::Upload { path, .. } if path == "Team/x"))
        }) {
            w.steps.remove(i);
        }
        show(&format!("e told without x's upload {volume}"), &w);
    }
}

// ---------------------------------------------------------------- shared
// surgery.

use hearth_sync_model::trace::{
    Condition, EngineAction, ListedAt, Outcome, Request, RequestKind, Write, WriteOp,
};
use hearth_sync_model::tree::PathTree;

fn edited(tree: &Shared, change: impl FnOnce(&mut PathTree)) -> Shared {
    let mut t = (**tree).clone();
    change(&mut t);
    Shared::new(t)
}

/// A step of `device`'s engine put into `t` at `at`; every snapshot from
/// there on is changed by `change`.
fn put(t: &mut Trace, at: usize, device: &str, action: EngineAction, change: &dyn Fn(&mut Snapshot)) {
    let mut after = t.steps[at - 1].after.clone();
    change(&mut after);
    for s in &mut t.steps[at..] {
        change(&mut s.after);
    }
    t.steps.insert(
        at,
        Step::new(
            Event::Engine {
                device: device.to_string(),
                action,
            },
            after,
        ),
    );
}

/// Lap's `DeleteFile` of Hearth's file at `path`, carried out, put in at
/// `at`: the entry leaves Hearth (its content kept, the mount has a
/// trash) and Lap's row of it goes.
fn put_delete(t: &mut Trace, at: usize, path: &str) {
    let before = &t.steps[at - 1].after;
    let id = before.server.tree.id_at(path).expect("Hearth's entry");
    let hash = before.server.tree.hash_at(path).cloned();
    let write = Write {
        op: WriteOp::DeleteFile,
        path: path.to_string(),
        entry: Some(id),
        condition: hash.clone().map(Condition::Version),
        before: hash.clone(),
        epochs: None,
    };
    let path = path.to_string();
    put(
        t,
        at,
        "Lap",
        EngineAction::Request(Request {
            kind: RequestKind::Write(write),
            outcome: Outcome::Done,
        }),
        &move |s: &mut Snapshot| {
            s.server.tree = edited(&s.server.tree, |tree| {
                tree.entries.remove(&path);
                tree.ids.remove(&path);
            });
            if let Some(h) = &hash {
                s.server.kept.entry(id).or_default().insert(h.clone());
            }
            let d = s.devices.get_mut("Lap").expect("Lap");
            d.synced = edited(&d.synced, |tree| {
                tree.entries.remove(&path);
                tree.ids.remove(&path);
            });
        },
    );
}

// ---------------------------------------------------------------- G: a
// mount's folder deleted and not made again (the mutant
// reading-of-any-folder-kind-at-the-end).

/// `Team` holds a, b, c; offline the person deletes the mount's folder
/// (`acts`); online, the stand-in lists the mount. The probe's device
/// deletes the share's three files on Hearth as soon as it is back.
fn folder_gone_run(volume: &str, acts: &str) -> Trace {
    let head = format!(
        "{}web create \"Team/a\" c1\nweb create \"Team/b\" c2\nweb create \"Team/c\" c3\nsettle\n",
        header(volume, "share")
    );
    let mut t = run(&scene(&head, acts, "settle\n"), Mutant::None);
    let (_, on) = block(&t);
    for (n, f) in ["Team/a", "Team/b", "Team/c"].iter().enumerate() {
        put_delete(&mut t, on + 1 + n, f);
    }
    t
}

#[test]
fn review10_readings_show_g_folder_gone() {
    for volume in ["ext4", "nfs"] {
        for (name, acts) in [
            ("deleted", "\"Lap\" delete \"Team\"\n"),
            ("a file at its name", "\"Lap\" delete \"Team\"\n\"Lap\" create \"Team\" c9\n"),
        ] {
            let plain = run(
                &scene(
                    &format!(
                        "{}web create \"Team/a\" c1\nweb create \"Team/b\" c2\nweb create \"Team/c\" c3\nsettle\n",
                        header(volume, "share")
                    ),
                    acts,
                    "settle\n",
                ),
                Mutant::None,
            );
            show(&format!("g plain {name} {volume}"), &plain);
            let t = folder_gone_run(volume, acts);
            events(&t);
            state(end(&t));
            show(&format!("g deletes {name} {volume}"), &t);
        }
    }
}

/// A mount's folder deleted, or replaced by a file, between two looks on
/// `nfs`: a device that deletes the share's files on Hearth is reported
/// (it is the mutant reading-of-any-folder-kind-at-the-end's wrong run).
#[test]
fn review10_readings_holds_a_mounts_folder_gone_is_no_emptied_folder() {
    for acts in [
        "\"Lap\" delete \"Team\"\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" create \"Team\" c9\n",
    ] {
        for volume in ["ext4", "nfs"] {
            let t = folder_gone_run(volume, acts);
            assert!(!found(&t).is_empty(), "{volume} {acts}: 0 findings");
        }
    }
}

// ---------------------------------------------------------------- X: an
// earlier place of one mount where another mount's folder now is.

/// Two shares: `Team` (with a) and `Club` (with k). Hearth moves `Team`
/// to `Crew`, then `Club` to `Team`; Lap follows both.
fn two_mounts_head(volume: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 98\ndevice \"Lap\" {volume} +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n\
         mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web create \"Team/a\" c1\nweb create \"Club/k\" c2\nsettle\n\
         admin mount-move \"Team\" \"Crew\"\nsettle\nadmin mount-move \"Club\" \"Team\"\nsettle\n"
    )
}

/// Club's folder (now at `Team`) deleted and made again with a file
/// under a name only Crew's mount had (`a`): read as Club's known folder.
fn two_mounts_run(volume: &str) -> Trace {
    told_as(
        &two_mounts_head(volume),
        "settle\n",
        "\"Lap\" delete \"Team/k\"\n\"Lap\" create \"Team/a\" c9\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/a\" c9\n",
    )
}

#[test]
fn review10_readings_show_x_two_mounts() {
    for volume in ["ext4", "nfs"] {
        let plain = run(&scene(&two_mounts_head(volume), "", "settle\n"), Mutant::None);
        eprintln!("--- plain {volume}");
        state(end(&plain));
        let t = two_mounts_run(volume);
        events(&t);
        state(end(&t));
        show(&format!("x {volume}"), &t);
    }
}

// ---------------------------------------------------------------- K: a
// move across the folder's edge (the mutant reading-crossing-allowed).

fn crossing_head(volume: &str) -> String {
    format!(
        "{}web create \"Team/a\" c1\nweb create \"Team/b\" c2\nweb create \"h\" c7\nsettle\n",
        header(volume, "share")
    )
}

/// (name, the base reading's acts, the person's acts)
const CROSSINGS: &[(&str, &str, &str)] = &[
    (
        "out, made again empty",
        "\"Lap\" delete \"Team/a\"\n\"Lap\" delete \"Team/b\"\n\"Lap\" create \"z\" c1\n",
        "\"Lap\" rename \"Team/a\" \"z\"\n\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n",
    ),
    (
        "home file in under a known name, made again",
        "\"Lap\" delete \"h\"\n\"Lap\" delete \"Team/b\"\n\"Lap\" edit \"Team/a\" c7\n",
        "\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" rename \"h\" \"Team/a\"\n",
    ),
    (
        "home file in, every known file gone",
        "\"Lap\" delete \"h\"\n\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/h\" c7\n",
        "\"Lap\" delete \"Team/a\"\n\"Lap\" delete \"Team/b\"\n\"Lap\" rename \"h\" \"Team/h\"\n",
    ),
];

#[test]
fn review10_readings_show_k_crossings() {
    for (name, base, told) in CROSSINGS {
        for volume in ["ext4", "nfs"] {
            let t = told_as(&crossing_head(volume), "settle\n", base, told);
            events(&t);
            state(end(&t));
            show(&format!("k {name} {volume}"), &t);
        }
    }
}

/// Whether the run sends anything into Hearth's tree at `path`, or
/// deletes there (an upload or a write of Lap's).
fn lap_writes_at(t: &Trace, path: &str) -> bool {
    t.steps.iter().any(|s| match &s.event {
        Event::Engine {
            device,
            action: EngineAction::Request(Request { kind, outcome: Outcome::Done }),
        } if device == "Lap" => match kind {
            RequestKind::Upload { path: p, .. } => p == path,
            RequestKind::Write(w) => w.path == path,
            _ => false,
        },
        _ => false,
    })
}

/// Finding 1 (blocking). `mount_folders` (crates/model/src/readings.rs:
/// 147) gives every earlier place of a mount on Hearth where the disk
/// has a folder now the known names of that mount, whatever folder
/// stands there. Club's folder, now at `Team` where Crew's mount was,
/// is deleted and made again holding only a name Club never had (`a`,
/// Crew's): by the plan it is the person's (Club's known names: `k`).
/// The device deletes Club's `k` on Hearth for everyone and sends the
/// person's `a` into Club: 0 findings on nfs, six on ext4.
#[test]
#[ignore = "fails on 0edef9f: the review's finding"]
fn review10_readings_finding_1_another_mounts_old_place_lends_no_known_names() {
    let ext4 = two_mounts_run("ext4");
    assert!(!found(&ext4).is_empty(), "the control on ext4");
    let nfs = two_mounts_run("nfs");
    assert!(lap_writes_at(&nfs, "Team/k") && lap_writes_at(&nfs, "Team/a"), "the wrong run");
    assert!(
        !found(&nfs).is_empty(),
        "nfs: a share's folder made again with only new names, read as known by another mount's names: 0 findings"
    );
}

/// The device of finding 2: the made-again reading's engine without its
/// needless second upload of `x` (the stand-in's own I11, a false red of
/// the stand-in, not judged here).
fn home_folder_remade_run(volume: &str) -> Trace {
    let mut w = earlier_place_run(volume);
    let (_, on) = block(&w);
    let second = (on..w.steps.len())
        .find(|&i| {
            matches!(&w.steps[i].event, Event::Engine { action: EngineAction::Request(r), .. }
                if matches!(&r.kind, RequestKind::Upload { path, .. } if path == "Team/x"))
        })
        .expect("the second upload of x");
    w.steps.remove(second);
    w
}

/// Finding 2 (must fix). The same earlier place, holding the person's
/// own HOME folder `Team` (made after Hearth moved the mount to `Crew`
/// and Lap carried the move out). The person adds `Team/y`; a device
/// that reads the home folder as made again (limit 3's reading, given
/// it by Crew's names) deletes the folder on Hearth, makes it anew and
/// creates `x` again: 0 findings on nfs; on ext4 I1 ("a folder deleted
/// that its person did not delete"). The document of record: "At its
/// own place, a folder that is not a synced mount's folder is the known
/// one by its number."
#[test]
#[ignore = "fails on 0edef9f: the review's finding"]
fn review10_readings_finding_2_a_home_folder_at_a_mounts_old_place_is_not_made_again() {
    let ext4 = home_folder_remade_run("ext4");
    assert!(!found(&ext4).is_empty(), "the control on ext4");
    let nfs = home_folder_remade_run("nfs");
    assert!(
        nfs.steps.iter().any(|s| matches!(&s.event, Event::Engine { action: EngineAction::Request(Request { kind: RequestKind::Write(w), outcome: Outcome::Done }), .. } if w.op == WriteOp::DeleteFolder && w.path == "Team")),
        "the wrong run deletes the home folder"
    );
    assert!(!found(&nfs).is_empty(), "nfs: the person's home folder deleted on Hearth and made anew: 0 findings");
}

/// The limits at a moved mount's old place hold where the folder there
/// is the mount's own (the regression
/// `nfs_a_moved_mounts_folder_made_again_empty_at_its_old_place_may_read_as_emptied`
/// is the ruled case); what the two findings ask is only that another
/// folder standing there borrows no names.
#[test]
fn review10_readings_show_x_alone() {
    for volume in ["ext4", "nfs"] {
        let t = two_mounts_run(volume);
        events(&t);
        state(end(&t));
        show(&format!("x {volume}"), &t);
    }
}

// ---------------------------------------------------------------- R:
// kept-folder rows (`check_kept_out_of_unheld_folders` judged by the
// synced rows held now, c2ef67d).

const FOLDER_INTO_AN_UNHELD_FOLDER: &str = "hearth-sync-scenario 2\nseed 20984\ndevice \"Phone-1\" fat -18000\n---\n\
    web mkdir \"g\"\nweb create \"g/k.txt\" c5\nsettle\nweb mkdir \"what?\"\nweb rename \"g\" \"what?/g\"\nsettle\n";

/// The eighth review's note 6 run (the folder `g` Hearth moved into
/// `what?`, which FAT cannot hold), with the device taking `g` and its
/// file off the disk, its listing of them, and also its synced rows of
/// them: the rule now asks only of entries the device has a row of.
fn kept_rows_dropped() -> Trace {
    let mut t = run(&parse(FOLDER_INTO_AN_UNHELD_FOLDER), Mutant::None);
    let at = t
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s.event, Event::Settled))
        .nth(1)
        .map(|(i, _)| i)
        .expect("the second settled point");
    // From the step before the settled point on (the engine's commit).
    for s in &mut t.steps[at - 1..] {
        let phone = s.after.devices.get_mut("Phone-1").expect("the device");
        phone.tree = edited(&phone.tree, |tree| {
            tree.entries.remove("g/k.txt");
            tree.entries.remove("g");
        });
        phone.synced = edited(&phone.synced, |tree| {
            for p in ["g", "g/k.txt"] {
                tree.entries.remove(p);
                tree.ids.remove(p);
            }
        });
        phone.listed.retain(|at, _| at.path() != "g" && at.path() != "what?/g");
    }
    t
}

#[test]
fn review10_readings_show_r_kept_rows_dropped() {
    let t = kept_rows_dropped();
    events(&t);
    state(end(&t));
    show("r rows dropped", &t);
}

/// Finding 3 (must fix; c2ef67d). The eighth review's note 6 run with
/// the device taking the folder `g` and `g/k.txt` off its disk AND
/// dropping its synced rows of them (and the listings): the rule asks
/// only of entries the device has a row of now, so a device that forgets
/// the rows takes away what the ruling says stays. 0 findings at
/// 0edef9f; at 3523fd6 (rows ever held) the same run is reported.
#[test]
#[ignore = "fails on 0edef9f: the review's finding"]
fn review10_readings_finding_3_an_item_kept_out_of_an_unheld_folder_stays_with_its_row_dropped() {
    let t = kept_rows_dropped();
    assert!(!found(&t).is_empty(), "the folder and file taken off the disk with their rows: 0 findings");
}

// ---------------------------------------------------------------- H: the
// held names after 3c02761 (`outside_sync` names left out).

/// `Team` holds a, b (synced); the person deletes the mount's folder and
/// makes it again holding only `name`. The probe's device reads it as
/// limit 1 (emptied): it deletes `a` and `b` on Hearth and leaves `name`.
fn remade_holding_only(volume: &str, name: &str) -> Trace {
    let head = format!(
        "{}web create \"Team/a\" c1\nweb create \"Team/b\" c2\nsettle\n",
        header(volume, "share")
    );
    told_as(
        &head,
        "settle\n",
        &format!("\"Lap\" delete \"Team/a\"\n\"Lap\" delete \"Team/b\"\n\"Lap\" create \"Team/{name}\" c5\n"),
        &format!("\"Lap\" delete \"Team\"\n\"Lap\" mkdir \"Team\"\n\"Lap\" create \"Team/{name}\" c5\n"),
    )
}

#[test]
fn review10_readings_show_h_held_names() {
    for name in [".htaccess", "x.tmp", "~$plan.docx", "x.hearthtmp", "Thumbs.DB"] {
        for volume in ["ext4", "nfs"] {
            let t = remade_holding_only(volume, name);
            show(&format!("h {name} {volume}"), &t);
        }
    }
}

/// A name Hearth refuses (`.htaccess`), or a name the rules do not
/// ignore (`Thumbs.DB`: the rules are case exact), counts as something
/// the folder holds: made again with only that, the folder is the
/// person's, and the device that read it as emptied is reported on nfs.
#[test]
fn review10_readings_holds_a_name_sync_does_not_ignore_counts_as_held() {
    for name in [".htaccess", "Thumbs.DB"] {
        let t = remade_holding_only("nfs", name);
        assert!(!found(&t).is_empty(), "{name}: 0 findings");
    }
}
