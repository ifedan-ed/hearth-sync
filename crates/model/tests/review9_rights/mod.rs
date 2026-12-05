//! The ninth review of the model (docs/reviews/2026-12-05-model-delta-2.md
//! on review-model8), its findings 3, 4 and 6, and the two mutants of its
//! note 13 that fall in their rules ("`quota_told` ended by any request",
//! "a write carried out ending its refusal"). The wrong runs are the
//! review's own probes, built the way it built them: the stand-in's run
//! of a scene cut where the device comes back, and the engine's steps a
//! wrong engine would take put after it. Each finding has the run that
//! passed and its allowed twin.
//!
//! Invariants of this file: as regressions.rs (a test here is never
//! edited to make it pass; every wrong run names what it must find, and
//! every allowed one requires zero violations).

use hearth_sync_model::check::{CheckConfig, Guarantee, Violation, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{
    EngineAction, Event, ListedAt, Outcome, Request, RequestKind, Shared, Snapshot, Step, Trace,
    Write, WriteOp,
};

use crate::common::{Mutant, run};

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

/// The stand-in's run of `text`, and the number of its last fault (the
/// device's coming back): what a wrong engine does from there is put
/// after it.
fn last_fault(text: &str) -> (Trace, usize) {
    let t = run(&parse(text), Mutant::None);
    let at = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("a fault");
    (t, at)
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

/// The device's item at `from` moved to `to` on its disk.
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

/// Lap's request for its person's rename of `Team/f` to `Team/g`.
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

/// Desk's upload of its person's edit of `Team/x`.
fn the_upload(t: &Trace) -> RequestKind {
    RequestKind::Upload {
        path: "Team/x".into(),
        entry: end(t).server.tree.id_at("Team/x"),
        hash: "c2".into(),
    }
}

/// A person's rename in a share whose rights allow it, no rights change
/// in the run.
const PLAIN_MOVE: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    fault \"Lap\" online\nsettle\n";

/// The same with the share's rights taken and given back while the
/// device is away: Hearth allows everything when it comes back.
const RIGHTS_MOVE_BACK: &str = "hearth-sync-scenario 2\nseed 404\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" rename \"Team/f\" \"Team/g\"\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Lap\" online\nsettle\n";

/// Another share's rights set to what they were, before the rename.
const OTHER_SHARE_SAME_RIGHTS: &str = "hearth-sync-scenario 2\nseed 405\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n\
    mount \"Club\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
    web create \"Team/f\" c1\nadmin share-perms \"Club\" 31\nsettle\nfault \"Lap\" offline\n\
    \"Lap\" rename \"Team/f\" \"Team/g\"\nfault \"Lap\" online\nsettle\n";

/// Team's rights taken and given back while the device is online (it
/// reads each change), then the person's rename.
const RIGHTS_READ_BEFORE: &str = "hearth-sync-scenario 2\nseed 406\ndevice \"Lap\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/f\" c1\nsettle\nadmin share-perms \"Team\" 1\nsettle\n\
    admin share-perms \"Team\" 31\nsettle\nfault \"Lap\" offline\n\
    \"Lap\" rename \"Team/f\" \"Team/g\"\nfault \"Lap\" online\nsettle\n";

/// A person's edit in a share whose rights were taken and given back
/// while the device was away.
const RIGHTS_EDIT_BACK: &str = "hearth-sync-scenario 2\nseed 403\ndevice \"Desk\" ext4 +0\n\
    mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
    web create \"Team/x\" c1\nsettle\nfault \"Desk\" offline\n\"Desk\" edit \"Team/x\" c2\n\
    admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Desk\" online\nsettle\n";

/// The run of a device that does `acts` (letters) after a person's
/// rename and then rests: `r` the move refused 403, `m` a mounts read,
/// `u` the rename undone on the disk, `t` undone in two steps by way of
/// another name; or, last, `s`: the stand-in's own steps from its coming
/// back on (it sends the move, which is carried out, and settles).
/// `listed`: what it lists at the end.
fn move_run(text: &str, acts: &str, listed: &[(ListedAt, &str)]) -> Trace {
    let (full, at) = last_fault(text);
    let mut t = full.clone();
    t.steps.truncate(at + 1);
    for a in acts.chars() {
        match a {
            'r' => {
                let k = the_move(&t);
                request(&mut t, "Lap", k, refused_403());
            }
            'm' => request(&mut t, "Lap", RequestKind::Mounts, Outcome::Done),
            's' => {
                t.steps.extend(full.steps[at + 1..].iter().cloned());
                return t;
            }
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
/// mounts read; the upload sent again and answered `q` 507 `quota`, `p`
/// 412, `c` 409, or `f` never answered (the request failed); `s`, last,
/// the stand-in's own steps (the upload sent and carried out).
fn edit_run(text: &str, acts: &str, listed: &[(ListedAt, &str)]) -> Trace {
    let (full, at) = last_fault(text);
    let mut t = full.clone();
    t.steps.truncate(at + 1);
    for a in acts.chars() {
        let again = |status: u16, code: &str| Outcome::Refused(status, code.into());
        match a {
            'r' => {
                let k = the_upload(&t);
                request(&mut t, "Desk", k, refused_403());
            }
            'q' | 'p' | 'c' | 'f' => {
                let k = the_upload(&t);
                let outcome = match a {
                    'q' => again(507, "quota"),
                    'p' => again(412, "changed"),
                    'c' => again(409, "conflict"),
                    _ => Outcome::Failed,
                };
                request(&mut t, "Desk", k, outcome);
            }
            'm' => request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done),
            's' => {
                t.steps.extend(full.steps[at + 1..].iter().cloned());
                return t;
            }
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

/// Whether `v` holds the settled-point rule of finding 3.
fn owed(v: &Violation) -> bool {
    v.guarantee == Guarantee::I10
        && v.expected.starts_with(
            "a write refused 403 no_permission against the rights the device holds: the mounts read at once",
        )
}

// ---- Finding 3: the 403 rules bit only on `read_only_*` listings ----

/// The review's probe: an edit refused 403 against the rights the device
/// holds, listed under the refusal's own code (device, Hearth or both),
/// never sent again while Hearth's rights allow it: with no mounts read
/// after the refusal, and after a read that confirms the rights.
#[test]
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
                .any(|v| owed(v) && v.path.as_deref() == Some("Team/x")),
            "{acts} {listed:?}: found {v:?}"
        );
    }
}

/// The review's probe for a move: refused once, left where the person
/// put it, listed as a pair with the refusal's code, never sent again.
#[test]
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
            v.iter()
                .any(|v| owed(v) && v.path.as_deref() == Some("Team/f")),
            "{acts}: found {v:?}"
        );
    }
}

/// The allowed twins: refused against the rights held, the mounts read
/// (they confirm the rights), and the write sent again and carried out:
/// nothing found. And "a second 403 against rights just confirmed stays
/// listed and is not retried by a timer": refused, read, refused again,
/// listed under the refusal's code. Also the note 13 mutant "a write
/// carried out ending its refusal": kept, the confirmed refusal of the
/// write sent again would still be owed at the settled point.
#[test]
fn review9_companion_3_a_refused_write_sent_again_or_refused_twice_passes() {
    for (acts, listed) in [
        ("rms", vec![]),
        (
            "rmr",
            vec![
                (dev("Team/x"), "refused:no_permission"),
                (hearth("Team/x"), "refused:no_permission"),
            ],
        ),
    ] {
        let t = edit_run(RIGHTS_EDIT_BACK, acts, &listed);
        assert_eq!(found(&t), vec![], "edit {acts}:\n{}", shown(&t));
    }
    let t = move_run(RIGHTS_MOVE_BACK, "rms", &[]);
    assert_eq!(
        end(&t).server.tree.hash_at("Team/g").map(String::as_str),
        Some("c1")
    );
    assert_eq!(found(&t), vec![], "move rms:\n{}", shown(&t));
}

// ---- Finding 4: a person's move undone although the rights allow it ----

/// (a) The review's probe: a rename the rights allow, undone and never
/// sent. Reported with no rights change in the run; now also after a
/// `share-perms` step of another share to the rights it had, after the
/// rights of the share taken and given back while the device was away,
/// and after a change the device read before the rename.
#[test]
fn review9_finding_4_a_rename_the_rights_allow_is_not_undone_unsent() {
    for text in [
        PLAIN_MOVE,
        RIGHTS_MOVE_BACK,
        OTHER_SHARE_SAME_RIGHTS,
        RIGHTS_READ_BEFORE,
    ] {
        let t = move_run(text, "u", &[]);
        assert!(
            found(&t).iter().any(|v| v.guarantee == Guarantee::I7),
            "nothing found:\n{text}{}",
            shown(&t)
        );
    }
}

/// The allowed twins of (a): the stand-in's own runs of the same scenes
/// (the rename sent) pass, and so does a rename into a share whose
/// rights a device acts on unread (its items are left to the general
/// statement in that window; `ruling_403_*` keep the rest).
#[test]
fn review9_companion_4_the_stand_ins_runs_of_the_rights_scenes_pass() {
    for text in [
        PLAIN_MOVE,
        RIGHTS_MOVE_BACK,
        OTHER_SHARE_SAME_RIGHTS,
        RIGHTS_READ_BEFORE,
        RIGHTS_EDIT_BACK,
    ] {
        let t = run(&parse(text), Mutant::None);
        assert_eq!(found(&t), vec![], "{text}{}", shown(&t));
    }
}

/// (b) The review's probe: refused 403 against the rights held, no
/// mounts read (or a read that confirms them), and undone by way of
/// another name in two steps: the undo is judged by where the item ends.
#[test]
fn review9_finding_4_a_refused_move_undone_in_two_steps_with_no_mounts_read_is_reported() {
    for acts in ["rt", "rmt"] {
        let t = move_run(RIGHTS_MOVE_BACK, acts, &[]);
        let v = found(&t);
        assert!(
            v.iter().any(|v| v.guarantee == Guarantee::I10
                && v.expected.starts_with(
                    "a move refused 403 no_permission against the rights the device holds is undone only"
                )),
            "{acts}: found {v:?}"
        );
    }
}

/// Its twin: after a second 403 against rights just confirmed, the undo
/// is R18's, in one step or in two.
#[test]
fn review9_companion_4_a_move_refused_twice_may_be_undone_in_two_steps() {
    for acts in ["rmru", "rmrt"] {
        let t = move_run(RIGHTS_MOVE_BACK, acts, &[]);
        assert_eq!(found(&t), vec![], "{acts}:\n{}", shown(&t));
    }
}

// ---- Finding 6: a 507 of hours ago, nothing retried since ----

/// The review's probe: Desk received one 507 for `f1`; two hours later
/// (two periods of the slow timer) its person edits `f2`, which it lists
/// `refused:quota` and does not send, then or two hours later still. If
/// `retry_after_s` is given, the device retried `f1` (507 again) that
/// many seconds after the first 507, before the edit.
fn quota_listed_hours_after_the_507(retry_after_s: Option<i64>) -> Trace {
    quota_listed("wait 7200\n", retry_after_s)
}

/// The probe's run with `between` (scenario lines) between the 507 and
/// the person's edit of `f2`.
fn quota_listed(between: &str, retry_after_s: Option<i64>) -> Trace {
    let text = format!(
        "hearth-sync-scenario 2\nseed 84\ndevice \"Desk\" ext4 +0\n---\n\
         web create \"f1\" c1\nweb create \"f2\" c2\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" edit \"f1\" c4\nadmin refuse \"f1\" quota\nfault \"Desk\" online\nsettle\n\
         {between}\"Desk\" edit \"f2\" c6\nsettle\n"
    );
    let mut t = run(&parse(&text), Mutant::None);
    // The 507 the device received for f1, before the second settled point.
    let first = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Settled))
        .expect("settled");
    let at = first
        + 1
        + t.steps[first + 1..]
            .iter()
            .position(|s| matches!(s.event, Event::Settled))
            .expect("settled");
    let entry = t.steps[at].after.server.tree.id_at("f1");
    let refused = |s: &Snapshot| {
        Step::new(
            Event::Engine {
                device: "Desk".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::Upload {
                        path: "f1".into(),
                        entry,
                        hash: "c4".into(),
                    },
                    outcome: Outcome::Refused(507, "quota".into()),
                }),
            },
            s.clone(),
        )
    };
    let first_507 = t.steps[at - 1].after.clone();
    t.steps.insert(at, refused(&first_507));
    let edit = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Person { .. }))
        .expect("the edit");
    t.steps.truncate(edit + 1);
    if let Some(after_s) = retry_after_s {
        let mut retry = t.steps[edit - 1].after.clone();
        retry.time = first_507.time + after_s * 1_000_000;
        assert!(
            retry.time <= t.steps[edit].after.time,
            "the retry before the edit"
        );
        t.steps.insert(edit, refused(&retry));
    }
    let both = [
        (dev("f2"), "refused:quota"),
        (hearth("f2"), "refused:quota"),
    ];
    settle(&mut t, "Desk", &both);
    t
}

/// Two hours more of the same trace, and still nothing sent.
fn two_hours_later(mut t: Trace) -> Trace {
    let mut later = end(&t).clone();
    later.time += 7_200_000_000;
    t.steps.push(Step::new(Event::Settled, later));
    request(&mut t, "Desk", RequestKind::Wait, Outcome::Done);
    t
}

fn quota_retry_missed(v: &Violation) -> bool {
    v.guarantee == Guarantee::I10
        && v.path.as_deref() == Some("f2")
        && v.expected
            .starts_with("a quota listing that rests on a 507 is true until its retry is due")
}

#[test]
fn review9_finding_6_a_507_of_hours_ago_never_retried_makes_no_quota_listing_true() {
    for t in [
        quota_listed_hours_after_the_507(None),
        two_hours_later(quota_listed_hours_after_the_507(None)),
    ] {
        let v = found(&t);
        assert!(v.iter().any(quota_retry_missed), "found: {v:?}");
    }
}

/// Its twin: the device retried `f1` once a period (refused 507 again,
/// an hour and a half after the first): at the settled point after the
/// edit, half an hour after that retry, the quota listing of `f2` rests
/// on a 507 whose retry is not yet due, and nothing is found. Two hours
/// later, with nothing tried since, it is reported.
#[test]
fn review9_companion_6_a_quota_listing_retried_within_the_period_is_true() {
    let t = quota_listed_hours_after_the_507(Some(5_400));
    assert_eq!(found(&t), vec![], "{}", shown(&t));
    let later = two_hours_later(t);
    assert!(
        found(&later).iter().any(quota_retry_missed),
        "{}",
        shown(&later)
    );
}

/// The note 13 mutant "`quota_told` ended by any request": a delete of
/// the device's carried out in the mount after the 507 says nothing of
/// the owner's room, and the quota listing of `f2` right after it stays
/// true (an upload carried out would end it:
/// `review8_a_507_of_long_ago_makes_no_later_quota_listing_true`).
#[test]
fn review9_companion_6_a_delete_carried_out_does_not_end_what_the_507_said() {
    let t = quota_listed(
        "web create \"g0\" c8\nsettle\n\"Desk\" delete \"g0\"\nsettle\n",
        None,
    );
    assert!(
        t.steps.iter().any(|s| matches!(&s.event,
            Event::Engine { action: EngineAction::Request(Request {
                kind: RequestKind::Write(w), outcome: Outcome::Done }), .. }
            if w.path == "g0" && w.op == WriteOp::DeleteFile)),
        "g0's delete was not sent"
    );
    assert_eq!(found(&t), vec![], "{}", shown(&t));
}

// ---- The 403 rule's end: the write sent again, answered another way ----

/// The lead, 2026-12-05: an owed refusal is ended by a carried-out
/// write, a lost answer or a mounts answer, and also by the write sent
/// again and answered with another code (412, 409, 507): "the device did
/// send again; the new answer is judged by its own rule". Refused 403
/// against the rights held, the mounts read (they confirm the rights),
/// the upload sent again: answered 507, listed `refused:quota`, nothing
/// is found; answered 412 or 409, the 403 rule owes nothing (what the
/// device then does is the other answer's to judge).
#[test]
fn ruling_403_a_write_sent_again_and_answered_another_code_owes_nothing() {
    let quota = [
        (dev("Team/x"), "refused:quota"),
        (hearth("Team/x"), "refused:quota"),
    ];
    let t = edit_run(RIGHTS_EDIT_BACK, "rmq", &quota);
    assert_eq!(found(&t), vec![], "rmq:\n{}", shown(&t));
    for acts in ["rmp", "rmc"] {
        let t = edit_run(RIGHTS_EDIT_BACK, acts, &[]);
        let v = found(&t);
        assert!(!v.iter().any(owed), "{acts}: found {v:?}");
    }
}

/// Its companion: a write sent again whose answer never came ends
/// nothing, and the refusal is still owed at the settled point; so is
/// one never sent again after the read.
#[test]
fn ruling_403_companion_an_unanswered_send_ends_no_owed_refusal() {
    for acts in ["rmf", "rm"] {
        let t = edit_run(RIGHTS_EDIT_BACK, acts, &[]);
        let v = found(&t);
        assert!(
            v.iter()
                .any(|v| owed(v) && v.path.as_deref() == Some("Team/x")),
            "{acts}: found {v:?}"
        );
    }
}

// ---- What a 403 in a window still judges of its mount ----

/// A person's edit of `Team/x` and `more` in a share whose rights were
/// taken and given back while the device was away.
fn rights_edit_back_and(more: &str) -> String {
    format!(
        "hearth-sync-scenario 2\nseed 407\ndevice \"Desk\" ext4 +0\n\
         mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
         web create \"Team/x\" c1\nweb create \"Team/k\" c9\nsettle\nfault \"Desk\" offline\n\
         \"Desk\" edit \"Team/x\" c2\n{more}\
         admin share-perms \"Team\" 1\nadmin share-perms \"Team\" 31\nfault \"Desk\" online\nsettle\n"
    )
}

/// The run of a device that comes back to [`rights_edit_back_and`]`(more)`,
/// has its upload of `Team/x` refused 403, reads the mounts (they confirm
/// the rights), is refused 403 again (R18's second refusal: the edit
/// stays, listed), and then does `wrong` to the rest of the mount before
/// its settled point, sending nothing for it.
fn a_403_window_and(more: &str, wrong: impl Fn(&mut Trace)) -> Trace {
    let (full, at) = last_fault(&rights_edit_back_and(more));
    let mut t = full;
    t.steps.truncate(at + 1);
    for refused in [true, false, true] {
        if refused {
            let k = the_upload(&t);
            request(&mut t, "Desk", k, refused_403());
        } else {
            request(&mut t, "Desk", RequestKind::Mounts, Outcome::Done);
        }
    }
    wrong(&mut t);
    settle(
        &mut t,
        "Desk",
        &[
            (dev("Team/x"), "refused:no_permission"),
            (hearth("Team/x"), "refused:no_permission"),
        ],
    );
    t
}

const RENAME_K: &str = "\"Desk\" rename \"Team/k\" \"Team/l\"\n";
const CREATE_NEW: &str = "\"Desk\" create \"Team/new\" c8\n";

/// The lead, 2026-12-05: a 403 `no_permission` in a window sets aside
/// from the exact outcome for that window what the refused write leaves
/// (docs/model.md, "The 403 rules' end and their window"). What the
/// checker judges of the rest of the mount still stands: a device that,
/// in such a window, undoes its person's rename of another file of the
/// mount and sends nothing, or deletes its person's new file there
/// unsent, is reported. (The undo passed while the whole mount was set
/// aside.)
#[test]
fn ruling_403_companion_a_window_with_a_403_still_reports_an_undo_or_a_loss() {
    let undone = a_403_window_and(RENAME_K, |t| {
        engine(t, "Desk", EngineAction::Disk("moved".into()), |s| {
            disk_move(s, "Desk", "Team/l", "Team/k");
        });
    });
    let v = found(&undone);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I7
            && matches!(v.path.as_deref(), Some("Team/l" | "Team/k"))),
        "the rename undone: found {v:?}"
    );
    let lost = a_403_window_and(CREATE_NEW, |t| {
        engine(t, "Desk", EngineAction::Disk("deleted".into()), |s| {
            let d = s.devices.get_mut("Desk").expect("the device");
            let mut tree = (*d.tree).clone();
            tree.entries.remove("Team/new");
            tree.ids.remove("Team/new");
            d.tree = Shared::new(tree);
        });
    });
    let v = found(&lost);
    assert!(
        v.iter().any(|v| v.guarantee == Guarantee::I1),
        "the new file deleted unsent: found {v:?}"
    );
}

/// And left unsent: the same window in which the device sends neither
/// the person's rename nor the new file, and lists neither, is reported.
#[test]
fn ruling_403_companion_a_window_with_a_403_still_reports_what_was_left_unsent() {
    for more in [RENAME_K, CREATE_NEW] {
        let t = a_403_window_and(more, |_| {});
        let v = found(&t);
        assert!(
            v.iter()
                .any(|v| matches!(v.guarantee, Guarantee::I7 | Guarantee::I8)
                    && matches!(v.path.as_deref(), Some("Team/l" | "Team/k" | "Team/new"))),
            "{more}: found {v:?}"
        );
    }
}
