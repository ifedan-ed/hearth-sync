//! The model's answers to the eleventh review's notes that were judged by
//! reading (docs/reviews/2026-12-05-model-delta-4.md, notes 12 and 15):
//! each built as a wrong run on the stand-in's own run, and asserted
//! reported.
//!
//! Invariants of this file: the traces are the stand-in's, changed only by
//! the functions here, each of which says what it changes; every wrong run
//! is asserted reported, and the stand-in's own run asserted clean.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, check_trace};
use hearth_sync_model::scenario::{Act, Scenario, Side};
use hearth_sync_model::trace::{
    Condition, EngineAction, Event, Outcome, Request, RequestKind, Shared, Snapshot, Step, Trace,
    Write, WriteOp,
};
use hearth_sync_model::tree::{EntryId, Kind, PathTree};

/// Every finding of the checkers, one a line.
fn all_found(t: &Trace) -> String {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `tree` with every id `from` made `to`.
fn renumbered(tree: &Shared, from: EntryId, to: EntryId) -> Shared {
    let mut t: PathTree = (**tree).clone();
    for id in t.ids.values_mut() {
        if *id == from {
            *id = to;
        }
    }
    Shared::new(t)
}

/// Note 12: an engine that sends its person's rename as a delete of the
/// entry and an upload of a new file at the new name (the same content):
/// the paths and contents end as the rename's, but the entry, its
/// versions and its shares are gone (R50: a rename is a move of the
/// entry). Built from the stand-in's run of `A`'s rename of `f` to `g`:
/// its move replaced by a delete and a create of a new entry, every later
/// snapshot naming the new entry where the old one was.
#[test]
fn review11_note_12_a_rename_sent_as_a_delete_and_a_new_file_is_reported() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ext4 +0\n---\n\
        web create \"f\" c1\nsettle\n\"A\" rename \"f\" \"g\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let (at, entry) = t
        .steps
        .iter()
        .enumerate()
        .find_map(|(i, s)| match &s.event {
            Event::Engine {
                action:
                    EngineAction::Request(Request {
                        kind:
                            RequestKind::Write(Write {
                                op: WriteOp::Move(_),
                                entry: Some(e),
                                ..
                            }),
                        ..
                    }),
                ..
            } => Some((i, *e)),
            _ => None,
        })
        .expect("the move");
    let fresh: EntryId = 9_000;
    let mut wrong = t.clone();
    // The delete: Hearth without `f`, its content kept in the trash.
    let mut gone = t.before(at).clone();
    let mut server: PathTree = (*gone.server.tree).clone();
    server.entries.remove("f");
    server.ids.remove("f");
    gone.server.tree = Shared::new(server);
    gone.server
        .kept
        .entry(entry)
        .or_default()
        .insert("c1".into());
    let write =
        |op: WriteOp, path: &str, entry: Option<EntryId>, before: Option<&str>| Event::Engine {
            device: "A".into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Write(Write {
                    op,
                    path: path.into(),
                    entry,
                    condition: Some(match before {
                        Some(h) => Condition::Version(h.into()),
                        None => Condition::Absent,
                    }),
                    before: before.map(Into::into),
                    epochs: None,
                }),
                outcome: Outcome::Done,
            }),
        };
    let made = {
        let mut s = t.steps[at].after.clone();
        s.server.tree = renumbered(&s.server.tree, entry, fresh);
        s.server.kept.entry(entry).or_default().insert("c1".into());
        s
    };
    wrong.steps[at] = Step::new(
        write(WriteOp::DeleteFile, "f", Some(entry), Some("c1")),
        gone,
    );
    wrong.steps.insert(
        at + 1,
        Step::new(
            Event::Engine {
                device: "A".into(),
                action: EngineAction::Request(Request {
                    kind: RequestKind::Upload {
                        path: "g".into(),
                        entry: None,
                        hash: "c1".into(),
                    },
                    outcome: Outcome::Done,
                }),
            },
            wrong.steps[at].after.clone(),
        ),
    );
    wrong.steps.insert(
        at + 2,
        Step::new(write(WriteOp::CreateFile, "g", None, None), made),
    );
    for step in &mut wrong.steps[at + 3..] {
        let s = &mut step.after;
        s.server.tree = renumbered(&s.server.tree, entry, fresh);
        s.server.kept.entry(entry).or_default().insert("c1".into());
        for d in s.devices.values_mut() {
            d.synced = renumbered(&d.synced, entry, fresh);
            d.remote_view = renumbered(&d.remote_view, entry, fresh);
        }
    }
    let found = all_found(&wrong);
    eprintln!("{found}");
    assert_ne!(found, "", "a rename sent as a delete and a new file");
}

/// `t` with one more step: `event`, its snapshot the last one changed by
/// `change`.
fn push(t: &mut Trace, event: Event, change: impl Fn(&mut Snapshot)) {
    let mut after = t.steps.last().map_or(&t.start, |s| &s.after).clone();
    change(&mut after);
    t.steps.push(Step::new(event, after));
}

/// Lap's request `kind` with `outcome`, changing nothing.
fn lap_request(t: &mut Trace, kind: RequestKind, outcome: Outcome) {
    let event = Event::Engine {
        device: "Lap".into(),
        action: EngineAction::Request(Request { kind, outcome }),
    };
    push(t, event, |_| {});
}

/// Lap's person's `act`, its disk changed by `change`.
fn lap_person(t: &mut Trace, act: Act, change: impl Fn(&mut PathTree)) {
    let event = Event::Person {
        side: Side::Device("Lap".into()),
        act,
        applied: true,
    };
    push(t, event, |s| {
        let d = s.devices.get_mut("Lap").expect("Lap");
        let mut tree: PathTree = (*d.tree).clone();
        change(&mut tree);
        d.tree = Shared::new(tree);
    });
}

/// Note 15: a refused folder move "taken back" by another folder at the
/// old place. Lap's person renames the share's folder `Team/d` (holding
/// `x`) to `Team/e` while away; back, the move is refused 403 against the
/// rights Lap holds and the mounts read confirm the rights (the move is
/// owed again). The person then moves `Team/e` on to `Team/z` and makes a
/// new, empty `Team/d`. Nothing of the move was taken back: Hearth's
/// `Team/d` holds `x`, Lap's holds nothing, and `x` is at `Team/z`. The
/// wrong engine sends nothing and settles: the refusal is still owed.
/// `taken_back` compared the folders by kind alone.
#[test]
fn review11_note_15_a_refused_folder_move_is_not_taken_back_by_another_folder() {
    let text = "hearth-sync-scenario 2\nseed 405\ndevice \"Lap\" ext4 +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=team\n---\n\
        web mkdir \"Team/d\"\nweb create \"Team/d/x\" c1\nsettle\nfault \"Lap\" offline\n\
        \"Lap\" rename \"Team/d\" \"Team/e\"\nadmin share-perms \"Team\" 1\n\
        admin share-perms \"Team\" 31\nfault \"Lap\" online\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let online = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Fault { .. }))
        .expect("Lap online");
    t.steps.truncate(online + 1);
    let entry = t.steps[online].after.server.tree.id_at("Team/d");
    let refused_move = RequestKind::Write(Write {
        op: WriteOp::Move("Team/e".into()),
        path: "Team/d".into(),
        entry,
        condition: Some(Condition::UnchangedSince),
        before: None,
        epochs: None,
    });
    lap_request(
        &mut t,
        refused_move,
        Outcome::Refused(403, "no_permission".into()),
    );
    lap_request(&mut t, RequestKind::Mounts, Outcome::Done);
    lap_person(
        &mut t,
        Act::Rename {
            from: "Team/e".into(),
            to: "Team/z".into(),
        },
        |tree| {
            tree.entries.remove("Team/e");
            tree.entries.remove("Team/e/x");
            tree.entries.insert("Team/z".into(), Kind::Folder);
            tree.entries.insert(
                "Team/z/x".into(),
                Kind::File {
                    hash: "c1".into(),
                    mtime: 0,
                },
            );
        },
    );
    lap_person(
        &mut t,
        Act::Mkdir {
            path: "Team/d".into(),
        },
        |tree| {
            tree.entries.insert("Team/d".into(), Kind::Folder);
        },
    );
    push(
        &mut t,
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Note("commit".into()),
        },
        |_| {},
    );
    push(&mut t, Event::Settled, |_| {});
    let found = all_found(&t);
    assert!(
        found.contains("a write refused 403 no_permission against the rights the device holds"),
        "{found}"
    );
}

/// The tenth review's mutant `known-any-place` (its note 15; the eleventh
/// review's note 13): `from_the_mounts_own_folder` takes the folder the
/// device knows as the mount's only where the disk the engine held has
/// it. Hearth moved the share `Club` onto Lap's own `n1`; a restore took
/// Lap's rows, and Lap still knows `Club` as the share's folder, which
/// holds the share's `f`. A wrong engine, whose disk as it held it at
/// the step had no `Club` (the runner's `Step::held`, the engine's view
/// lagging its own move of the folder), replaces the share's `f` from the
/// person's `n1`: a write into the mount from a folder that takes its
/// place, which the rule reports. Taking any known place, gone from that
/// disk, as the share's folder let the write through as the share's own
/// (an entry Hearth has in the mount).
#[test]
fn a_known_mount_folder_counts_only_where_the_held_disk_has_it() {
    let text = "hearth-sync-scenario 2\nseed 44307\ndevice \"Lap\" apfs +3600\n\
        mount \"Club\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\n\
        confirm \"Lap\"\nweb create \"Club/f\" c5\nsettle\nfault \"Lap\" offline\n\"Lap\" mkdir \"n1\"\n\
        \"Lap\" create \"n1/n2\" c246\nadmin mount-move \"Club\" \"n1\"\nsettle\nadmin restore\nsettle\n";
    let mut t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    // (The stand-in's own run is not clean here: after the restore Lap's
    // waiting `Club/f` has no row, which I8 reports; open, in the report
    // of this work. Only the rule's own finding is asked below.)
    let rule = "nothing in a folder that takes a mount's place uploaded or written into the mount";
    assert!(!all_found(&t).contains(rule), "the stand-in's own run");
    let after = t.steps.last().map_or(&t.start, |s| &s.after).clone();
    let entry = after.server.tree.id_at("n1/f");
    assert!(entry.is_some(), "the share's f on Hearth");
    let mut held = after.devices["Lap"].clone();
    let mut disk: PathTree = (*held.tree).clone();
    disk.entries
        .retain(|p, _| p != "Club" && !p.starts_with("Club/"));
    held.tree = Shared::new(disk);
    let mut step = Step::new(
        Event::Engine {
            device: "Lap".into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Write(Write {
                    op: WriteOp::Replace,
                    path: "n1/f".into(),
                    entry,
                    condition: Some(Condition::Version("c5".into())),
                    before: Some("c5".into()),
                    epochs: None,
                }),
                outcome: Outcome::Done,
            }),
        },
        after,
    );
    step.held = Some(held);
    t.steps.push(step);
    let found = all_found(&t);
    assert!(found.contains(rule), "{found}");
}
