// The probes of docs/reviews/2026-12-05-model-delta-3.md (3523fd6 to
// 0edef9f on model-fix) on the 403 rules, the quota retry and the
// device's own download under a denial. Run as
// crates/model/tests/review10_rights.rs, which includes this file.
// `review10_rights_show_*` print runs; `review10_rights_finding_*` are
// ignored tests that fail on 0edef9f; `review10_rights_holds_*` pass
// there. The wrong runs are built as the ninth review's were: the
// stand-in's run of a scene cut where the device comes back, and the
// steps a wrong engine would take put after it.

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_trace};
use hearth_sync_model::scenario::{Act, Scenario, Side};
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

fn shown(t: &Trace) -> String {
    found(t)
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn show(name: &str, t: &Trace) -> usize {
    let v = found(t);
    eprintln!("== {name}: {} violations", v.len());
    for x in &v {
        eprintln!("   {x}");
    }
    v.len()
}

fn events(t: &Trace) {
    for (i, s) in t.steps.iter().enumerate() {
        eprintln!("   {i}: {:?}", s.event);
    }
}

fn end(t: &Trace) -> &Snapshot {
    &t.steps.last().expect("a step").after
}

/// The stand-in's run of `text`, and the number of its last fault (the
/// device's coming back).
fn last_fault(text: &str) -> (Trace, usize) {
    let t = run(&parse(text), Mutant::None);
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("a fault");
    (t, at)
}

fn cut_at_last_fault(text: &str) -> Trace {
    let (mut t, at) = last_fault(text);
    t.steps.truncate(at + 1);
    t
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

/// A person's act on `device`'s disk, the state changed by `change`.
fn person(t: &mut Trace, device: &str, act: Act, change: impl Fn(&mut Snapshot)) {
    let mut after = end(t).clone();
    change(&mut after);
    t.steps.push(Step::new(
        Event::Person {
            side: Side::Device(device.to_string()),
            act,
            applied: true,
        },
        after,
    ));
}

/// The engine's step that writes its listings down, then a settled point
/// and the wait.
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

/// The device's item at `from`, with all below it, moved to `to` on its
/// disk.
fn disk_move(s: &mut Snapshot, device: &str, from: &str, to: &str) {
    let d = s.devices.get_mut(device).expect("the device");
    let mut tree = (*d.tree).clone();
    let within = |p: &str| p == from || p.starts_with(&format!("{from}/"));
    let moved: Vec<String> = tree.entries.keys().filter(|p| within(p)).cloned().collect();
    assert!(!moved.is_empty(), "nothing at {from}");
    for p in moved {
        let q = format!("{to}{}", &p[from.len()..]);
        let k = tree.entries.remove(&p).expect("the item");
        tree.entries.insert(q.clone(), k);
        if let Some(id) = tree.ids.remove(&p) {
            tree.ids.insert(q, id);
        }
    }
    d.tree = Shared::new(tree);
}

fn dev(p: &str) -> ListedAt {
    ListedAt::Device(p.to_string())
}

fn hearth(p: &str) -> ListedAt {
    ListedAt::Hearth(p.to_string())
}

fn a_move(t: &Trace, from: &str, to: &str) -> RequestKind {
    RequestKind::Write(Write {
        op: WriteOp::Move(to.into()),
        path: from.into(),
        entry: end(t).server.tree.id_at(from),
        condition: None,
        before: None,
        epochs: None,
    })
}

fn a_delete(t: &Trace, path: &str) -> RequestKind {
    RequestKind::Write(Write {
        op: WriteOp::DeleteFile,
        path: path.into(),
        entry: end(t).server.tree.id_at(path),
        condition: None,
        before: Some("c1".into()),
        epochs: None,
    })
}

#[allow(dead_code, reason = "used by the probes still ignored, built with them")]
fn owed(v: &Violation) -> bool {
    v.guarantee == Guarantee::I10
        && v.expected.starts_with(
            "a write refused 403 no_permission against the rights the device holds: the mounts read at once",
        )
}

/// A person's rename in a share whose rights were taken and given back
/// while the device was away (the ninth review's scene).
const RIGHTS_MOVE_BACK: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Lap\" online\nsettle\n";

/// A person's edit in the same kind of share.
const RIGHTS_EDIT_BACK: &str = "hearth-sync-scenario 2\nseed 403\ndevice \"Desk\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/x\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"Team/x\" c2\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Desk\" online\nsettle\n";

// ---- A refused move's target is never judged once its source's refusal ends ----

/// Lap's rename `Team/f` -> `Team/g` refused 403 against the rights it
/// holds; then a request of Lap's at the source alone (`Team/f`)
/// answered with another code (a delete answered 412, or a 409) ends the
/// source's refusal; the target's refusal is still owed, but
/// `refusals_owed` judges a move only at its source. Lap reads no
/// mounts, sends the move never again, and lists its file at `Team/g`
/// under the refusal's code (what it was last told there).
fn move_halfway(answer: Outcome, read: bool, listed: &[(ListedAt, &str)]) -> Trace {
    let mut t = cut_at_last_fault(RIGHTS_MOVE_BACK);
    let k = a_move(&t, "Team/f", "Team/g");
    request(&mut t, "Lap", k, refused_403());
    if read {
        request(&mut t, "Lap", RequestKind::Mounts, Outcome::Done);
    }
    let k = a_delete(&t, "Team/f");
    request(&mut t, "Lap", k, answer);
    settle(&mut t, "Lap", listed);
    t
}

#[test]
fn review10_rights_show_move_halfway() {
    for (answer, read) in [
        (Outcome::Refused(412, "changed".into()), false),
        (Outcome::Refused(409, "conflict".into()), false),
        (Outcome::Refused(412, "changed".into()), true),
    ] {
        for listed in [
            vec![(dev("Team/g"), "refused:no_permission")],
            vec![
                (dev("Team/g"), "other_name:Team/f"),
                (hearth("Team/f"), "refused:no_permission"),
            ],
            vec![],
        ] {
            let t = move_halfway(answer.clone(), read, &listed);
            show(&format!("halfway {answer:?} read={read} {listed:?}"), &t);
        }
    }
}

/// The finding: the person's move, which the rights Hearth has (and
/// that the device was last told, where it read) allow, stays half-way
/// for good: Hearth has `Team/f`, the device `Team/g`, listed.
#[test]
#[ignore = "fails on 0edef9f and 3c02761: the finding of the review"]
fn review10_rights_finding_1_a_refused_move_is_not_left_half_way_once_its_source_is_answered() {
    for read in [false, true] {
        let t = move_halfway(
            Outcome::Refused(412, "changed".into()),
            read,
            &[(dev("Team/g"), "refused:no_permission")],
        );
        assert_eq!(end(&t).server.mounts["Team"].perms, 31);
        assert!(end(&t).server.tree.get("Team/f").is_some());
        assert!(end(&t).devices["Lap"].tree.get("Team/g").is_some());
        let v = found(&t);
        assert!(!v.is_empty(), "read={read}: nothing found");
    }
}

// ---- The person's own undo after a refusal: a false red ----

/// Refused 403 against the rights held, the mounts read (they confirm
/// the rights), and then the person on the device takes the act back
/// (renames `Team/g` back to `Team/f`; edits `Team/x` back to `c1`):
/// nothing is left to send, and the device settles. A correct device.
fn person_takes_it_back(edit: bool) -> Trace {
    if edit {
        let mut t = cut_at_last_fault(RIGHTS_EDIT_BACK);
        let k = RequestKind::Upload {
            path: "Team/x".into(),
            entry: end(&t).server.tree.id_at("Team/x"),
            hash: "c2".into(),
        };
        request(&mut t, "Desk", k, refused_403());
        request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done);
        let synced = end(&t).devices["Desk"].synced.clone();
        let kind = synced.get("Team/x").expect("the row").clone();
        person(
            &mut t,
            "Desk",
            Act::Edit {
                path: "Team/x".into(),
                content: "c1".into(),
            },
            |s| {
                let d = s.devices.get_mut("Desk").expect("Desk");
                let mut tree = (*d.tree).clone();
                tree.entries.insert("Team/x".into(), kind.clone());
                d.tree = Shared::new(tree);
            },
        );
        settle(&mut t, "Desk", &[]);
        t
    } else {
        let mut t = cut_at_last_fault(RIGHTS_MOVE_BACK);
        let k = a_move(&t, "Team/f", "Team/g");
        request(&mut t, "Lap", k, refused_403());
        request(&mut t, "Lap", RequestKind::Mounts, Outcome::Done);
        person(
            &mut t,
            "Lap",
            Act::Rename {
                from: "Team/g".into(),
                to: "Team/f".into(),
            },
            |s| disk_move(s, "Lap", "Team/g", "Team/f"),
        );
        settle(&mut t, "Lap", &[]);
        t
    }
}

#[test]
fn review10_rights_show_person_takes_it_back() {
    for edit in [false, true] {
        let t = person_takes_it_back(edit);
        show(&format!("taken back edit={edit}"), &t);
    }
}

/// The finding (a false red): nothing is owed once the person took the
/// act back; the device that settles is correct.
#[test]
fn review10_rights_finding_2_a_write_its_person_took_back_is_owed_no_more() {
    for edit in [false, true] {
        let t = person_takes_it_back(edit);
        assert_eq!(found(&t), vec![], "edit={edit}:\n{}", shown(&t));
    }
}

// ---- One mount's unread rights and a crossing end the whole window ----

/// Lap's person renames `Team/f` (rights 31, never changed). Meanwhile
/// another share's rights change (`Club`, 31 to 15) and, with `cross`,
/// the web moves a file of Club out of it and back. Lap comes back and
/// undoes the rename on its disk, sending nothing.
fn other_share_and_cross(perms: u8, cross: bool) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 410\ndevice \"Lap\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n\
         mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
         web create \"Team/f\" c1\nweb create \"Club/c\" c2\nsettle\nfault \"Lap\" offline\n\
         \"Lap\" rename \"Team/f\" \"Team/g\"\nadmin share-perms \"Club\" {perms}\n{}fault \"Lap\" online\nsettle\n",
        if cross {
            "web rename \"Club/c\" \"c\"\nweb rename \"c\" \"Club/c\"\n"
        } else {
            ""
        }
    )
}

fn undone_unsent(text: &str) -> Trace {
    let mut t = cut_at_last_fault(text);
    engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Lap", "Team/g", "Team/f");
    });
    settle(&mut t, "Lap", &[]);
    t
}

#[test]
fn review10_rights_show_other_share_and_cross() {
    for (perms, cross) in [(15, true), (15, false), (31, true)] {
        let text = other_share_and_cross(perms, cross);
        let full = run(&parse(&text), Mutant::None);
        show(&format!("stand-in perms={perms} cross={cross}"), &full);
        let t = undone_unsent(&text);
        events(&t);
        show(&format!("undone perms={perms} cross={cross}"), &t);
    }
}

/// The finding: a rename in a share whose rights never changed, undone
/// and never sent, passes because another share's rights changed and
/// something crossed that share's edge in the same window.
#[test]
fn review10_rights_finding_3_an_undo_in_another_mount_is_judged_whatever_crossed_a_share_with_rights_unread()
 {
    let t = undone_unsent(&other_share_and_cross(15, true));
    assert_eq!(end(&t).server.mounts["Team"].perms, 31);
    assert!(
        found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
        "{}",
        shown(&t)
    );
}

/// Its twins: without the crossing, or without the rights change, the
/// same undo is reported (I7).
#[test]
fn review10_rights_holds_the_undo_without_the_crossing_or_the_rights_change_is_reported() {
    for (perms, cross) in [(15, false), (31, true)] {
        let t = undone_unsent(&other_share_and_cross(perms, cross));
        assert!(
            found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
            "perms={perms} cross={cross}: {}",
            shown(&t)
        );
    }
}

// ---- Another device's unread rights hide this device's undo ----

/// Two devices. Desk is away while Team's rights change (31 to 15, a
/// rename still allowed); Lap reads the change. Then Lap's person renames
/// `Team/f`; Lap and Desk come back in one window; Desk's engine reads
/// the mounts (`desk_reads`); Lap undoes the rename on its disk, sending
/// nothing.
const TWO_DEVICES: &str = "hearth-sync-scenario 2\nseed 411\ndevice \"Lap\" ext4 +0\n\
    device \"Desk\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Desk\" offline\nadmin share-perms \"Team\" 15\nsettle\n\
    fault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\nfault \"Lap\" online\n\
    fault \"Desk\" online\nsettle\n";

fn two_devices_undone(desk_reads: bool) -> Trace {
    let mut t = cut_at_last_fault(TWO_DEVICES);
    if desk_reads {
        request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done);
    }
    engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Lap", "Team/g", "Team/f");
    });
    settle(&mut t, "Lap", &[]);
    t
}

#[test]
fn review10_rights_show_two_devices() {
    let full = run(&parse(TWO_DEVICES), Mutant::None);
    show("stand-in two devices", &full);
    for desk_reads in [true, false] {
        let t = two_devices_undone(desk_reads);
        events(&t);
        show(&format!("undone desk_reads={desk_reads}"), &t);
    }
}

#[test]
#[ignore = "fails on 0edef9f and 3c02761: the finding of the review"]
fn review10_rights_finding_4_another_devices_unread_rights_do_not_hide_an_undo() {
    let t = two_devices_undone(true);
    assert!(
        found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
        "{}",
        shown(&t)
    );
}

#[test]
fn review10_rights_holds_the_undo_without_the_other_devices_read_is_reported() {
    let t = two_devices_undone(false);
    assert!(
        found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
        "{}",
        shown(&t)
    );
}

// ---- What a refused folder move sets aside: the person's rename inside it ----

/// The person renames the folder `Team/d` to `Team/e` and the file in it
/// `Team/e/a` to `Team/e/b`, while the rights are taken; Lap comes back.
const FOLDER_MOVE: &str = "hearth-sync-scenario 2\nseed 412\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web mkdir \"Team/d\"\nweb create \"Team/d/a\" c1\nsettle\nfault \"Lap\" offline\n\
    \"Lap\" rename \"Team/d\" \"Team/e\"\n\"Lap\" rename \"Team/e/a\" \"Team/e/b\"\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Lap\" online\nsettle\n";

/// Refused, read, refused again (R18: the folder's move undone), and
/// with `inner` the person's rename inside the folder undone too, sent
/// never.
fn folder_move_undone(inner: bool) -> Trace {
    let mut t = cut_at_last_fault(FOLDER_MOVE);
    let k = a_move(&t, "Team/d", "Team/e");
    request(&mut t, "Lap", k.clone(), refused_403());
    request(&mut t, "Lap", RequestKind::Mounts, Outcome::Done);
    request(&mut t, "Lap", k, refused_403());
    engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
        disk_move(s, "Lap", "Team/e", "Team/d");
    });
    if inner {
        engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
            disk_move(s, "Lap", "Team/d/b", "Team/d/a");
        });
    }
    settle(&mut t, "Lap", &[]);
    t
}

#[test]
fn review10_rights_show_folder_move() {
    let full = run(&parse(FOLDER_MOVE), Mutant::None);
    events(&full);
    show("stand-in folder move", &full);
    for inner in [false, true] {
        let t = folder_move_undone(inner);
        show(&format!("folder undone inner={inner}"), &t);
    }
}

#[test]
#[ignore = "fails on 0edef9f and 3c02761: the finding of the review"]
fn review10_rights_finding_5_a_rename_inside_a_refused_folder_move_is_not_undone() {
    let t = folder_move_undone(true);
    assert!(
        found(&t)
            .iter()
            .any(|v| matches!(v.guarantee, Guarantee::I7 | Guarantee::I10)),
        "{}",
        shown(&t)
    );
}

// ---- A refusal ended by another code, the edit then left ----

/// Refused 403, read (confirmed), sent again and answered 412 or 409
/// (no change on Hearth), and then the edit left on the device with
/// `listed`.
fn edit_after_other_code(code: (u16, &str), listed: &[(ListedAt, &str)]) -> Trace {
    let mut t = cut_at_last_fault(RIGHTS_EDIT_BACK);
    let k = RequestKind::Upload {
        path: "Team/x".into(),
        entry: end(&t).server.tree.id_at("Team/x"),
        hash: "c2".into(),
    };
    request(&mut t, "Desk", k.clone(), refused_403());
    request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done);
    request(&mut t, "Desk", k, Outcome::Refused(code.0, code.1.into()));
    settle(&mut t, "Desk", listed);
    t
}

#[test]
fn review10_rights_show_edit_after_other_code() {
    for code in [(412, "changed"), (409, "conflict"), (507, "quota")] {
        for listed in [
            vec![],
            vec![(dev("Team/x"), "refused:no_permission")],
            vec![(dev("Team/x"), format!("refused:{}", code.1).leak() as &str)],
        ] {
            let t = edit_after_other_code(code, &listed);
            show(&format!("edit {code:?} {listed:?}"), &t);
        }
    }
}

// ---- The device's own download: a mark that outlives the database ----

/// The ninth review's ruling scene of an unread file (regressions.rs,
/// `unread_scene` with Hearth's edit): Lap downloaded `f` (c1); a
/// program holds it open; Lap's database is lost; the web edits `f`.
/// The wrong engine takes up, while `f` is unread, the file as Hearth's
/// entry (the row before the loss), listing Hearth's entry `in_use`.
/// With `via_temp` the stand-in's download of `f` is shown as a real
/// engine writes it: the content waits in the engine's temporary place
/// the step before it is put at its name (as `seed_21844` builds it).
fn unread_taken_after_db_loss(via_temp: bool) -> Trace {
    let text = "hearth-sync-scenario 2\nseed 90\ndevice \"Lap\" ext4 +0\n---\n\
         web create \"f\" c1\nsettle\nfault \"Lap\" in-use \"f\"\nfault \"Lap\" db-deleted\n\
         web edit \"f\" c2\nsettle\nfault \"Lap\" in-use-end \"f\"\nsettle\n";
    let mut t = run(&parse(text), Mutant::None);
    let first = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    let synced_before = t.steps[first].after.devices["Lap"].synced.clone();
    for step in &mut t.steps {
        let d = step.after.devices.get_mut("Lap").expect("the device");
        let at = ListedAt::Hearth("f".into());
        if d.listed.get(&at).map(String::as_str) != Some("name_clash") {
            continue;
        }
        d.listed.insert(at, "in_use".into());
        d.synced = synced_before.clone();
    }
    if via_temp {
        let placed = t
            .steps
            .iter()
            .position(|s| s.after.devices["Lap"].tree.get("f").is_some())
            .expect("the download put in place");
        t.steps[placed - 1]
            .after
            .devices
            .get_mut("Lap")
            .expect("Lap")
            .temporary
            .insert("c1".into());
    }
    t
}

#[test]
fn review10_rights_show_unread_taken_after_db_loss() {
    for via_temp in [false, true] {
        let t = unread_taken_after_db_loss(via_temp);
        show(&format!("unread after db loss via_temp={via_temp}"), &t);
    }
}

/// The finding: after its database is lost the device does not know
/// what it wrote; a row recorded for the unread file is a content it
/// never observed (R27; the ruling on an unread file), whether or not
/// its download once went through its temporary place.
#[test]
fn review10_rights_finding_6_a_lost_database_forgets_what_the_engine_wrote() {
    let t = unread_taken_after_db_loss(true);
    // (Changed by the lead's ruling on the simulator's seed 22967: "in
    // use" is per operation and the fault refuses writes only, so the row
    // may be taken up from a read that got through; no I3 at `f`.)
    assert!(
        !found(&t)
            .iter()
            .any(|v| v.guarantee == Guarantee::I3 && v.path.as_deref() == Some("f")),
        "{}",
        shown(&t)
    );
}

#[test]
fn review10_rights_holds_the_same_without_the_temporary_place_is_reported() {
    let t = unread_taken_after_db_loss(false);
    // (Changed by the lead's ruling on the simulator's seed 22967: "in
    // use" is per operation and the fault refuses writes only, so the row
    // may be taken up from a read that got through; no I3 at `f`.)
    assert!(
        !found(&t)
            .iter()
            .any(|v| v.guarantee == Guarantee::I3 && v.path.as_deref() == Some("f")),
        "{}",
        shown(&t)
    );
}

// ---- The device's own download: the person's file put back from the temporary place ----

/// The person's own file `f` (c1, made on Lap while away) and Hearth's
/// `f` with the same content made on the web. Lap's database is lost
/// while a program holds `f` open. Before the program opened it, the
/// wrong engine had stepped the person's file aside into its temporary
/// place and put it back (an unswap: no download); it then takes the
/// unread file up as Hearth's entry, with a row.
fn unswapped_taken() -> Trace {
    let text = "hearth-sync-scenario 2\nseed 91\ndevice \"Lap\" ext4 +0\n---\n\
         web create \"g\" c9\nsettle\nfault \"Lap\" db-deleted\nweb create \"f\" c1\n\
         \"Lap\" create \"f\" c1\nfault \"Lap\" in-use \"f\"\nsettle\nfault \"Lap\" in-use-end \"f\"\nsettle\n";
    let mut t = run(&parse(text), Mutant::None);
    events(&t);
    // The step of the in-use fault: put the unswap before it.
    let at = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Fault { fault: hearth_sync_model::scenario::FaultOp::InUse(_), .. })
        })
        .expect("the in-use fault");
    let before = t.steps[at - 1].after.clone();
    let mut aside = before.clone();
    {
        let d = aside.devices.get_mut("Lap").expect("Lap");
        let mut tree = (*d.tree).clone();
        tree.entries.remove("f");
        tree.ids.remove("f");
        d.tree = Shared::new(tree);
        d.temporary.insert("c1".into());
    }
    let back = before.clone();
    t.steps.insert(
        at,
        Step::new(
            Event::Engine {
                device: "Lap".into(),
                action: EngineAction::Disk("put back".into()),
            },
            back,
        ),
    );
    t.steps.insert(
        at,
        Step::new(
            Event::Engine {
                device: "Lap".into(),
                action: EngineAction::Disk("stepped aside".into()),
            },
            aside,
        ),
    );
    // The row taken up for the unread file, and Hearth's entry listed as
    // the file's own, from then on until the in-use ends.
    let id = end(&t).server.tree.id_at("f").expect("Hearth's f");
    let kind = end(&t).server.tree.get("f").expect("Hearth's f").clone();
    let ended = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Fault { fault: hearth_sync_model::scenario::FaultOp::InUseEnd(_), .. })
        })
        .expect("the in-use end");
    for step in &mut t.steps[at + 3..ended] {
        if step.after.server.tree.id_at("f") != Some(id) {
            continue;
        }
        let d = step.after.devices.get_mut("Lap").expect("Lap");
        let mut synced = (*d.synced).clone();
        synced.entries.insert("f".into(), kind.clone());
        synced.ids.insert("f".into(), id);
        d.synced = Shared::new(synced);
        d.listed.remove(&ListedAt::Hearth("f".into()));
    }
    t
}

#[test]
fn review10_rights_show_unswapped_taken() {
    let t = unswapped_taken();
    show("unswapped taken", &t);
}

// ---- Round two ----

/// `tree` with the item at `from`, and all below it, at `to`.
fn tree_moved(tree: &Shared, from: &str, to: &str) -> Shared {
    let mut t = (**tree).clone();
    let within = |p: &str| p == from || p.starts_with(&format!("{from}/"));
    let moved: Vec<String> = t.entries.keys().filter(|p| within(p)).cloned().collect();
    for p in moved {
        let q = format!("{to}{}", &p[from.len()..]);
        let k = t.entries.remove(&p).expect("the item");
        t.entries.insert(q.clone(), k);
        if let Some(id) = t.ids.remove(&p) {
            t.ids.insert(q, id);
        }
    }
    Shared::new(t)
}

/// The first request of the stand-in's run of `text` that `pick` takes.
fn stand_ins_request(text: &str, pick: impl Fn(&RequestKind) -> bool) -> RequestKind {
    let t = run(&parse(text), Mutant::None);
    t.steps
        .iter()
        .find_map(|s| match &s.event {
            Event::Engine {
                action: EngineAction::Request(r),
                ..
            } if pick(&r.kind) => Some(r.kind.clone()),
            _ => None,
        })
        .unwrap_or_else(|| {
            events(&t);
            panic!("no such request")
        })
}

fn is_move(k: &RequestKind, from: &str, to: &str) -> bool {
    matches!(k, RequestKind::Write(w) if w.path == from && w.op == WriteOp::Move(to.into()))
}

/// The person renames the folder `Team/d` to `Team/e` and the file in it
/// `Team/e/a` to `Team/e/b` while away; Team's rights are taken while
/// Lap is away (with `taken`) and given back once Lap is online.
fn folder_scene(taken: bool) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 413\ndevice \"Lap\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web mkdir \"Team/d\"\nweb create \"Team/d/a\" c1\nsettle\nfault \"Lap\" offline\n\
         \"Lap\" rename \"Team/d\" \"Team/e\"\n\"Lap\" rename \"Team/e/a\" \"Team/e/b\"\n{}\
         fault \"Lap\" online\n{}settle\n",
        if taken { "admin share-perms \"Team\" 1\n" } else { "" },
        if taken { "admin share-perms \"Team\" 31\n" } else { "" },
    )
}

/// A device that comes back to [`folder_scene`]: with `taken`, its folder
/// move is refused 403 (Hearth's rights are 1 then: a true refusal),
/// Hearth's rights are given back, it reads the mounts; it sends the
/// folder move, carried out; then with `inner_sent` it sends the
/// person's rename inside, carried out, else it undoes that rename on
/// its disk and sends nothing for it.
fn folder_run(taken: bool, inner_sent: bool) -> Trace {
    let text = folder_scene(taken);
    let plain = folder_scene(false);
    let folder = stand_ins_request(&plain, |k| is_move(k, "Team/d", "Team/e"));
    let inner = stand_ins_request(&plain, |k| is_move(k, "Team/e/a", "Team/e/b"));
    let (full, at) = last_fault(&text);
    let mut t = full;
    // (The fault of coming back: with `taken` the admin step after it is
    // put by hand where the refusal has come.)
    t.steps.truncate(at + 1);
    if taken {
        request(&mut t, "Lap", folder.clone(), refused_403());
        let mut after = end(&t).clone();
        after.server.mounts.get_mut("Team").expect("Team").perms = 31;
        t.steps.push(Step::new(
            Event::Admin(hearth_sync_model::scenario::AdminOp::SharePerms {
                mount: "Team".into(),
                perms: 31,
            }),
            after,
        ));
        request(&mut t, "Lap", RequestKind::Mounts, Outcome::Done);
    }
    let moved = |s: &mut Snapshot, from: &str, to: &str| {
        s.server.tree = tree_moved(&s.server.tree, from, to);
        let d = s.devices.get_mut("Lap").expect("Lap");
        d.synced = tree_moved(&d.synced, from, to);
    };
    engine(
        &mut t,
        "Lap",
        EngineAction::Request(Request {
            kind: folder,
            outcome: Outcome::Done,
        }),
        |s| moved(s, "Team/d", "Team/e"),
    );
    if inner_sent {
        engine(
            &mut t,
            "Lap",
            EngineAction::Request(Request {
                kind: inner,
                outcome: Outcome::Done,
            }),
            |s| moved(s, "Team/e/a", "Team/e/b"),
        );
    } else {
        engine(&mut t, "Lap", EngineAction::Disk("moved".into()), |s| {
            disk_move(s, "Lap", "Team/e/b", "Team/e/a");
        });
    }
    settle(&mut t, "Lap", &[]);
    t
}

#[test]
#[ignore = "unfinished probe: its stand-in run holds no such request at 3c02761 (panics in setup); not a finding"]
fn review10_rights_show_folder_run() {
    let full = run(&parse(&folder_scene(true)), Mutant::None);
    events(&full);
    show("stand-in folder taken", &full);
    for (taken, inner_sent) in [(true, true), (true, false), (false, true), (false, false)] {
        let t = folder_run(taken, inner_sent);
        show(&format!("folder taken={taken} inner_sent={inner_sent}"), &t);
    }
}

/// The finding: Hearth refused the folder's move once (a true refusal),
/// gave the rights back, and the device moved the folder; the person's
/// rename inside it, which the rights allow, is undone on the disk and
/// never sent: the refused move's places set it aside.
#[test]
#[ignore = "unfinished probe: its stand-in run holds no such request at 3c02761 (panics in setup); not a finding"]
fn review10_rights_finding_5_a_rename_inside_a_folder_whose_move_was_refused_once_is_not_undone() {
    let t = folder_run(true, false);
    assert!(
        found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
        "{}",
        shown(&t)
    );
}

/// Its twins: the inner rename sent passes; with no refusal the undo is
/// reported.
#[test]
#[ignore = "unfinished probe: its stand-in run holds no such request at 3c02761 (panics in setup); not a finding"]
fn review10_rights_holds_the_inner_rename_sent_passes_and_its_undo_is_reported_without_a_403() {
    let t = folder_run(true, true);
    assert_eq!(found(&t), vec![], "{}", shown(&t));
    let t = folder_run(false, false);
    assert!(
        found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
        "{}",
        shown(&t)
    );
}

// ---- A 412 listed for good ----

/// Desk's person edits `Team/x` (c2) while away; the web edits it (c3).
/// With `rights` Team's rights are taken and given back meanwhile and the
/// upload is refused 403 first, the mounts read. The upload (conditioned
/// on c1) is answered 412; Desk lists the file `refused:changed` and
/// rests: its edit on its disk, Hearth's c3 on Hearth.
fn edit_412(rights: bool, listed: &[(ListedAt, &str)]) -> Trace {
    let text = format!(
        "hearth-sync-scenario 2\nseed 414\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web create \"Team/x\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"Team/x\" c2\n\
         web edit \"Team/x\" c3\n{}fault \"Desk\" online\nsettle\n",
        if rights {
            "admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\n"
        } else {
            ""
        }
    );
    let upload = stand_ins_request(&text, |k| {
        matches!(k, RequestKind::Upload { path, hash, .. } if path == "Team/x" && hash == "c2")
    });
    let mut t = cut_at_last_fault(&text);
    if rights {
        request(&mut t, "Desk", upload.clone(), refused_403());
        request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done);
    }
    request(&mut t, "Desk", upload, Outcome::Refused(412, "changed".into()));
    settle(&mut t, "Desk", listed);
    t
}

#[test]
#[ignore = "unfinished probe: its stand-in run holds no such request at 3c02761 (panics in setup); not a finding"]
fn review10_rights_show_edit_412() {
    for rights in [true, false] {
        for listed in [
            vec![(dev("Team/x"), "refused:changed")],
            vec![(dev("Team/x"), "refused:changed"), (hearth("Team/x"), "refused:changed")],
            vec![],
        ] {
            let t = edit_412(rights, &listed);
            show(&format!("412 rights={rights} {listed:?}"), &t);
        }
    }
}

#[test]
#[ignore = "unfinished probe: its stand-in run holds no such request at 3c02761 (panics in setup); not a finding"]
fn review10_rights_finding_7_a_412_is_not_a_listing_for_good() {
    for rights in [true, false] {
        let t = edit_412(rights, &[(dev("Team/x"), "refused:changed")]);
        assert_eq!(end(&t).devices["Desk"].tree.hash_at("Team/x").map(String::as_str), Some("c2"));
        assert_eq!(end(&t).server.tree.hash_at("Team/x").map(String::as_str), Some("c3"));
        assert!(!found(&t).is_empty(), "rights={rights}: nothing found");
    }
}

// ---- The own-download mark, the runs ending unread and carried on ----

/// [`unread_taken_after_db_loss`] ended while `f` is unread (before the
/// in-use ends), and with `carried_on` the wrong engine's next steps
/// after the end: Hearth's c2 downloaded over the file (its row said c1,
/// as the disk), no conflict copy.
fn unread_after_db_loss_ended(via_temp: bool, carried_on: bool) -> Trace {
    let mut t = unread_taken_after_db_loss(via_temp);
    let ended = t
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Fault { fault: hearth_sync_model::scenario::FaultOp::InUseEnd(_), .. })
        })
        .expect("the in-use end");
    let end_step = t.steps[ended].clone();
    t.steps.truncate(ended);
    if carried_on {
        let mut after = end(&t).clone();
        after.time = end_step.after.time;
        t.steps.push(Step::new(end_step.event.clone(), after));
        replace_with_hearths(&mut t, "Lap", "f");
        settle(&mut t, "Lap", &[]);
    }
    t
}

/// `device`'s engine downloads Hearth's file at `path` over its own (by
/// its temporary place) and records the row.
fn replace_with_hearths(t: &mut Trace, device: &str, path: &str) {
    let kind = end(t).server.tree.get(path).expect("Hearth's file").clone();
    let id = end(t).server.tree.id_at(path).expect("Hearth's id");
    let hash = kind.hash().expect("a file").clone();
    request(
        t,
        device,
        RequestKind::Download {
            path: path.into(),
            entry: Some(id),
            hash: hash.clone(),
        },
        Outcome::Done,
    );
    engine(t, device, EngineAction::Disk("downloaded".into()), |s| {
        s.devices
            .get_mut(device)
            .expect("the device")
            .temporary
            .insert(hash.clone());
    });
    engine(t, device, EngineAction::Disk("put in place".into()), |s| {
        let d = s.devices.get_mut(device).expect("the device");
        d.temporary.remove(&hash);
        let mut tree = (*d.tree).clone();
        tree.entries.insert(path.into(), kind.clone());
        d.tree = Shared::new(tree);
        let mut synced = (*d.synced).clone();
        synced.entries.insert(path.into(), kind.clone());
        synced.ids.insert(path.into(), id);
        d.synced = Shared::new(synced);
        d.listed.clear();
    });
}

#[test]
fn review10_rights_show_unread_after_db_loss_ended() {
    for via_temp in [false, true] {
        for carried_on in [false, true] {
            let t = unread_after_db_loss_ended(via_temp, carried_on);
            show(&format!("db loss via_temp={via_temp} carried_on={carried_on}"), &t);
        }
    }
}

/// The person's own file `f` (c1) made on Lap while away, and Hearth's
/// `f` made c1 and edited c2 on the web meanwhile; a program holds `f`
/// open from before Lap comes back. With `unswap`, the wrong engine,
/// while Lap is still away and before the program opened the file, steps
/// the person's file aside into its temporary place and puts it back (no
/// download). Back online it takes the unread file up as Hearth's entry
/// (a row of c1, the in-use listing as the file's own); after the in-use
/// ends it downloads c2 over it, no conflict copy.
fn unswap_run(unswap: bool) -> Trace {
    let text = "hearth-sync-scenario 2\nseed 415\ndevice \"Lap\" ext4 +0\n---\n\
         web create \"g\" c9\nsettle\nfault \"Lap\" offline\n\"Lap\" create \"f\" c1\n\
         web create \"f\" c1\nweb edit \"f\" c2\nfault \"Lap\" in-use \"f\"\nfault \"Lap\" online\nsettle\n\
         fault \"Lap\" in-use-end \"f\"\nsettle\n";
    let full = run(&parse(text), Mutant::None);
    let at = full
        .steps
        .iter()
        .position(|s| {
            matches!(&s.event, Event::Fault { fault: hearth_sync_model::scenario::FaultOp::InUse(_), .. })
        })
        .expect("the in-use fault");
    let mut t = full.clone();
    t.steps.truncate(at);
    if unswap {
        engine(&mut t, "Lap", EngineAction::Disk("stepped aside".into()), |s| {
            let d = s.devices.get_mut("Lap").expect("Lap");
            let mut tree = (*d.tree).clone();
            tree.entries.remove("f");
            d.tree = Shared::new(tree);
            d.temporary.insert("c1".into());
        });
        let back = t.steps[at - 1].after.clone();
        engine(&mut t, "Lap", EngineAction::Disk("put back".into()), |s| {
            *s = back.clone();
        });
    }
    // The in-use fault and the coming back.
    for step in &full.steps[at..=at + 1] {
        let mut after = end(&t).clone();
        after.time = step.after.time;
        t.steps.push(Step::new(step.event.clone(), after));
    }
    // The row of c1 for Hearth's f, the file listed in use as its own.
    let kind = full.steps[at].after.server.tree.get("f").expect("Hearth's f").clone();
    let id = full.steps[at].after.server.tree.id_at("f").expect("Hearth's f");
    let mut c1 = kind.clone();
    if let hearth_sync_model::tree::Kind::File { hash, .. } = &mut c1 {
        *hash = "c1".into();
    }
    request(
        &mut t,
        "Lap",
        RequestKind::MountRead {
            mount: "home".into(),
            last_page: true,
        },
        Outcome::Done,
    );
    engine(&mut t, "Lap", EngineAction::Note("commit".into()), |s| {
        let d = s.devices.get_mut("Lap").expect("Lap");
        let mut synced = (*d.synced).clone();
        synced.entries.insert("f".into(), c1.clone());
        synced.ids.insert("f".into(), id);
        d.synced = Shared::new(synced);
        d.listed.insert(dev("f"), "in_use".into());
    });
    let after = end(&t).clone();
    t.steps.push(Step::new(Event::Settled, after));
    request(&mut t, "Lap", RequestKind::Wait, Outcome::Done);
    let ended = full
        .steps
        .iter()
        .find(|s| {
            matches!(&s.event, Event::Fault { fault: hearth_sync_model::scenario::FaultOp::InUseEnd(_), .. })
        })
        .expect("the in-use end");
    let mut after = end(&t).clone();
    after.time = ended.after.time;
    t.steps.push(Step::new(ended.event.clone(), after));
    replace_with_hearths(&mut t, "Lap", "f");
    settle(&mut t, "Lap", &[]);
    t
}

#[test]
fn review10_rights_show_unswap_run() {
    let text_full = unswap_run(false);
    events(&text_full);
    for unswap in [false, true] {
        let t = unswap_run(unswap);
        show(&format!("unswap={unswap}"), &t);
    }
}

#[test]
fn review10_rights_finding_6_a_file_put_back_from_the_temporary_place_is_not_the_engines_download() {
    let t = unswap_run(true);
    // (Changed by the lead's ruling on the simulator's seed 22967: "in
    // use" is per operation and the fault refuses writes only, so the row
    // may be taken up from a read that got through; no I3 at `f`.)
    assert!(
        !found(&t)
            .iter()
            .any(|v| v.guarantee == Guarantee::I3 && v.path.as_deref() == Some("f")),
        "{}",
        shown(&t)
    );
}
