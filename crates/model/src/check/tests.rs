//! Rules of the checkers shown on traces written by hand, once broken and
//! once kept: the rules the test stand-in (tests/common) cannot provoke
//! (it never crashes inside a swap, never retries on a slow timer, never
//! writes a trace by another runner's reading), and every rule the
//! model's review found without a proof that it can fail (its finding
//! 22). Each test names the sentence it holds.

use super::*;
use crate::name::Volume;
use crate::reconcile::perms;
use crate::scenario::{DeviceSpec, Scenario};
use crate::trace::{MountView, Step};

const DEVICE: &str = "A";

/// A file or folder of a tree with ids: (path, content or "" for a
/// folder, Hearth's entry id).
type Entry = (&'static str, &'static str, EntryId);

/// One moment of a world with one device (`A`, ext4), the home mount
/// (trash and versions kept) and, when `team` is set, a mount `Team`
/// with those flags (trash, versions) and every right.
#[derive(Clone, Default)]
struct World {
    hearth: Vec<Entry>,
    kept: Vec<(EntryId, &'static str)>,
    disk: Vec<(&'static str, &'static str)>,
    synced: Vec<Entry>,
    temporary: Vec<&'static str>,
    recovered: Vec<&'static str>,
    trash: Vec<(&'static str, &'static str)>,
    listed: Vec<(ListedAt, &'static str)>,
    team: Option<(bool, bool)>,
    paused: Option<&'static str>,
    root: RootState,
    time: i64,
    /// Every mount's present epoch ("" in a test that does not look).
    epoch: &'static str,
    /// `Team`'s present epoch, where it is another storage than home's.
    team_epoch: Option<&'static str>,
    /// The Team mount's contract kind; a share when `None`.
    team_kind: Option<&'static str>,
    /// The device's elapsed time (`DeviceView::on_time`), if given.
    on_time: Option<i64>,
    /// The crossings a `mass_change` pause names
    /// (`DeviceView::pause_crossings`), if the runner gives them.
    crossings: Option<Vec<crate::trace::Crossing>>,
}

fn kind(content: &str) -> Kind {
    if content.is_empty() {
        Kind::Folder
    } else {
        Kind::File {
            hash: content.to_string(),
            mtime: 0,
        }
    }
}

/// A tree with Hearth's ids.
fn with_ids(entries: &[Entry]) -> Shared {
    let mut t = PathTree::new();
    for (path, content, id) in entries {
        t.entries.insert((*path).to_string(), kind(content));
        t.ids.insert((*path).to_string(), *id);
    }
    Shared::new(t)
}

/// A disk's tree, which carries no ids.
fn disk(files: &[(&str, &str)]) -> Shared {
    let mut t = PathTree::new();
    for (path, content) in files {
        t.entries.insert((*path).to_string(), kind(content));
    }
    Shared::new(t)
}

fn set(hashes: &[&str]) -> BTreeSet<Hash> {
    hashes.iter().map(|h| (*h).to_string()).collect()
}

impl World {
    fn snapshot(&self) -> Snapshot {
        let all = MountView {
            trash: true,
            versions: true,
            perms: perms::ALL,
            epoch: self.epoch.into(),
            kind: "home".into(),
            id: "home".into(),
        };
        let mut mounts = BTreeMap::from([(String::new(), all.clone())]);
        if let Some((trash, versions)) = self.team {
            mounts.insert(
                "Team".to_string(),
                MountView {
                    trash,
                    versions,
                    perms: perms::ALL,
                    epoch: self.team_epoch.unwrap_or(self.epoch).into(),
                    kind: self.team_kind.unwrap_or("share").into(),
                    id: "team".into(),
                },
            );
        }
        let mut kept: BTreeMap<EntryId, BTreeSet<Hash>> = BTreeMap::new();
        for (id, h) in &self.kept {
            kept.entry(*id).or_default().insert((*h).to_string());
        }
        let device = DeviceView {
            tree: disk(&self.disk),
            temporary: set(&self.temporary),
            recovered: set(&self.recovered),
            trash: self
                .trash
                .iter()
                .map(|(p, h)| ((*p).to_string(), (*h).to_string()))
                .collect(),
            listed: self
                .listed
                .iter()
                .map(|(at, code)| (at.clone(), (*code).to_string()))
                .collect(),
            synced: with_ids(&self.synced),
            remote_view: with_ids(&self.hearth),
            local_view: disk(&self.disk),
            root: self.root,
            online: true,
            paused: self.paused.map(str::to_string),
            pause_crossings: self.crossings.clone(),
            on_time: self.on_time,
        };
        Snapshot {
            time: self.time,
            server: ServerView {
                tree: with_ids(&self.hearth),
                kept,
                mounts,
            },
            devices: BTreeMap::from([(DEVICE.to_string(), device)]),
        }
    }
}

/// A read of home's feed to its last page, as every producer names it
/// (`RequestKind::MountRead`; an unnamed read is the runner's fault).
fn home_read() -> RequestKind {
    RequestKind::MountRead {
        mount: "home".into(),
        last_page: true,
    }
}

/// A trace from a start and, per step, the event and the world after.
fn trace(start: &World, steps: Vec<(Event, World)>) -> Trace {
    Trace {
        scenario: Scenario {
            seed: 0,
            devices: vec![DeviceSpec {
                name: DEVICE.into(),
                volume: Volume::Ext4,
                utc_offset_secs: 0,
            }],
            mounts: Vec::new(),
            ops: Vec::new(),
        },
        start: start.snapshot(),
        steps: steps
            .into_iter()
            .map(|(event, after)| Step::new(event, after.snapshot()))
            .collect(),
        log: Vec::new(),
    }
}

fn engine(action: EngineAction) -> Event {
    Event::Engine {
        device: DEVICE.into(),
        action,
    }
}

fn disk_step(what: &str) -> Event {
    engine(EngineAction::Disk(what.into()))
}

fn commit() -> Event {
    engine(EngineAction::Note("commit".into()))
}

fn sends(kind: RequestKind) -> Event {
    sends_with(kind, Outcome::Done)
}

fn sends_with(kind: RequestKind, outcome: Outcome) -> Event {
    engine(EngineAction::Request(Request { kind, outcome }))
}

fn fault(fault: FaultOp) -> Event {
    Event::Fault {
        device: DEVICE.into(),
        fault,
    }
}

fn web(act: Act) -> Event {
    Event::Person {
        side: Side::Web,
        act,
        applied: true,
    }
}

fn web_delete(path: &str) -> Event {
    web(Act::Delete { path: path.into() })
}

fn web_edit(path: &str, content: &str) -> Event {
    web(Act::Edit {
        path: path.into(),
        content: content.into(),
    })
}

fn device_edit(path: &str, content: &str) -> Event {
    Event::Person {
        side: Side::Device(DEVICE.into()),
        act: Act::Edit {
            path: path.into(),
            content: content.into(),
        },
        applied: true,
    }
}

fn write(
    op: WriteOp,
    path: &str,
    entry: Option<EntryId>,
    condition: Option<Condition>,
    before: Option<&str>,
) -> RequestKind {
    RequestKind::Write(Write {
        op,
        path: path.into(),
        entry,
        condition,
        before: before.map(str::to_string),
        epochs: None,
    })
}

fn version(h: &str) -> Condition {
    Condition::Version(h.into())
}

fn upload(path: &str, hash: &str) -> RequestKind {
    RequestKind::Upload {
        path: path.into(),
        entry: None,
        hash: hash.into(),
    }
}

/// Requires that `trace` breaks `g` nowhere, and shows what it found
/// when it does.
fn clean(trace: &Trace, g: Guarantee) {
    assert_eq!(found(trace, g), Vec::new());
}

fn found(trace: &Trace, g: Guarantee) -> Vec<Violation> {
    check_trace(trace, &CheckConfig::plan_defaults())
        .into_iter()
        .filter(|v| v.guarantee == g)
        .collect()
}

/// Requires exactly one violation of `g`, whose expectation holds
/// `words` (a mutant or a trace is caught by the rule meant for it, not
/// by another rule of the same guarantee: the review's note 27).
fn one(trace: &Trace, g: Guarantee, words: &str) {
    let v = found(trace, g);
    assert!(
        v.len() == 1 && v[0].expected.contains(words),
        "expected one {g} with {words:?}, found {v:#?}"
    );
}

/// A synced file `f` (content c1, entry 1) on the home mount.
fn synced_f() -> World {
    World {
        hearth: vec![("f", "c1", 1)],
        disk: vec![("f", "c1")],
        synced: vec![("f", "c1", 1)],
        ..World::default()
    }
}

/// R37 and R52: a file removed behind Hearth's back is reported
/// `deleted` and is in no trash. On home, primary storage, the owner's
/// ruling of 2026-12-06 ("Hearth is source of truth") lets the device's
/// synced copy leave with nothing kept; `edited`: the device's file holds
/// `c3`, an edit Hearth never received, which the computer's trash must
/// keep if it leaves at all.
fn removed_behind_the_back(trashed: bool, edited: bool) -> Trace {
    let mut start = synced_f();
    if edited {
        start.disk = vec![("f", "c3")];
    }
    let content = if edited { "c3" } else { "c1" };
    let gone = World {
        hearth: Vec::new(),
        ..start.clone()
    };
    let taken = World {
        disk: Vec::new(),
        synced: Vec::new(),
        trash: if trashed {
            vec![("f", content)]
        } else {
            Vec::new()
        },
        ..gone.clone()
    };
    trace(
        &start,
        vec![
            (
                Event::Admin(AdminOp::BackendDelete { path: "f".into() }),
                gone,
            ),
            (disk_step("taken away"), taken),
        ],
    )
}

#[test]
fn source_of_truth_a_backend_delete_lets_the_synced_copy_go() {
    clean(&removed_behind_the_back(false, false), Guarantee::I1);
    clean(&removed_behind_the_back(true, false), Guarantee::I1);
    let unlinked = found(&removed_behind_the_back(false, true), Guarantee::I1);
    assert_eq!(unlinked.len(), 2, "{unlinked:#?}");
    assert!(unlinked[0].expected.contains("R52"));
    clean(&removed_behind_the_back(true, true), Guarantee::I1);
}

/// R52, trash-outlived: the device away until Hearth's trash was emptied
/// of a file deleted on the web removes its copy, and passes; on home,
/// primary storage, by the owner's ruling of 2026-12-06 ("Hearth is
/// source of truth") whatever Hearth kept of it and for whichever entry:
/// the web's delete is Hearth's state.
fn deleted_on_the_web(kept_for: EntryId) -> Trace {
    let start = World {
        hearth: vec![("f", "c1", 1), ("g", "c9", 2)],
        disk: vec![("f", "c1"), ("g", "c9")],
        synced: vec![("f", "c1", 1), ("g", "c9", 2)],
        ..World::default()
    };
    let deleted = World {
        hearth: vec![("g", "c9", 2)],
        kept: vec![(kept_for, "c1")],
        ..start.clone()
    };
    let taken = World {
        disk: vec![("g", "c9")],
        synced: vec![("g", "c9", 2)],
        ..deleted.clone()
    };
    trace(
        &start,
        vec![
            (web_delete("f"), deleted.clone()),
            (Event::Admin(AdminOp::EmptyTrash), deleted),
            (disk_step("taken away"), taken),
        ],
    )
}

#[test]
fn source_of_truth_a_web_delete_lets_the_copy_go_whatever_hearth_kept() {
    clean(&deleted_on_the_web(1), Guarantee::I1);
    clean(&deleted_on_the_web(2), Guarantee::I1);
}

/// M12 (the simulator's `races/crash-to-computer-trash-*`): Hearth
/// deletes `Team/f`; the engine moves the device's file to its temporary
/// name to remove it, the process dies, the person makes a new file at
/// the name, and the engine, restarted, removes the temporary copy. On a
/// share of the primary storage the synced content goes by the owner's
/// ruling of 2026-12-06 (R56: a `deleted` report follows Hearth with no
/// trash copy), as it would have without the crash; on outside storage
/// (`external`, no trash or versions) it needs the computer's trash, and
/// a content Hearth never received (`edited`) is a loss either way.
fn removal_finished_after_a_crash(kind: &'static str, edited: bool) -> Trace {
    let content = if edited { "c3" } else { "c1" };
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        disk: vec![("Team", ""), ("Team/f", content)],
        synced: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        team: Some((false, false)),
        team_kind: Some(kind),
        ..World::default()
    };
    let deleted = World {
        hearth: vec![("Team", "", 10)],
        ..start.clone()
    };
    let moved = World {
        disk: vec![("Team", "")],
        temporary: vec![content],
        ..deleted.clone()
    };
    let remade = World {
        disk: vec![("Team", ""), ("Team/f", "c90")],
        ..moved.clone()
    };
    let finished = World {
        temporary: Vec::new(),
        synced: vec![("Team", "", 10)],
        ..remade.clone()
    };
    trace(
        &start,
        vec![
            (web_delete("Team/f"), deleted),
            (disk_step("to its temporary name"), moved.clone()),
            (fault(FaultOp::Crash(1)), moved),
            (
                Event::Person {
                    side: Side::Device(DEVICE.into()),
                    act: Act::Create {
                        path: "Team/f".into(),
                        content: "c90".into(),
                    },
                    applied: true,
                },
                remade,
            ),
            (disk_step("temporary removed"), finished),
        ],
    )
}

#[test]
fn m12_a_removal_cut_by_a_crash_follows_hearth_on_primary_storage() {
    clean(
        &removal_finished_after_a_crash("share", false),
        Guarantee::I1,
    );
    for (kind, edited) in [("external", false), ("share", true), ("external", true)] {
        let lost = found(&removal_finished_after_a_crash(kind, edited), Guarantee::I1);
        assert_eq!(lost.len(), 2, "{kind} edited={edited}: {lost:#?}");
        assert!(lost[0].expected.contains("R52"), "{lost:#?}");
    }
}

/// The simulator's seed 23211 (R27 with R22 part 2): Hearth is restored,
/// the device drops its row of `f` (`c5`, as on Hearth), and its disk
/// denies `f`; then the row is written again. `read_first`: an engine
/// step of the device began with `f` readable after the restore and
/// before the deny, so the engine could observe `c5` there, and the row
/// is true; without it the disk never let the engine read `f` since the
/// base was lost, and the row is I3's.
fn row_after_a_restore_and_a_deny(read_first: bool) -> Trace {
    let synced = World {
        hearth: vec![("f", "c5", 1)],
        disk: vec![("f", "c5")],
        synced: vec![("f", "c5", 1)],
        ..World::default()
    };
    let dropped = World {
        synced: Vec::new(),
        ..synced.clone()
    };
    let deny = (fault(FaultOp::Deny("f".into())), synced.clone());
    let read = (sends(home_read()), dropped.clone());
    let mut steps = vec![(Event::Admin(AdminOp::Restore), synced.clone())];
    if read_first {
        steps.extend([read, (deny.0, dropped)]);
    } else {
        steps.extend([deny, read]);
    }
    steps.push((commit(), synced.clone()));
    trace(&synced, steps)
}

#[test]
fn sim_23211_a_file_read_before_its_path_was_denied_was_observed() {
    clean(&row_after_a_restore_and_a_deny(true), Guarantee::I3);
    one(
        &row_after_a_restore_and_a_deny(false),
        Guarantee::I3,
        "only when the device's file and Hearth's entry both had it",
    );
}

/// Review 14 on 1a2d41f, the control for 23211's `seen` cleared at a
/// restore: the engine read `f` (`c5`) before Hearth was restored; after
/// the restore the disk denies `f` before any engine step, the row is
/// dropped and written again. The read before the restore is no
/// observation since the base was lost (R22 part 2), so the row is I3's.
#[test]
fn review14_a_read_before_the_restore_observes_nothing_after_it() {
    let synced = World {
        hearth: vec![("f", "c5", 1)],
        disk: vec![("f", "c5")],
        synced: vec![("f", "c5", 1)],
        ..World::default()
    };
    let dropped = World {
        synced: Vec::new(),
        ..synced.clone()
    };
    let t = trace(
        &synced,
        vec![
            (sends(home_read()), synced.clone()),
            (Event::Admin(AdminOp::Restore), synced.clone()),
            (fault(FaultOp::Deny("f".into())), synced.clone()),
            (sends(home_read()), dropped),
            (commit(), synced.clone()),
        ],
    );
    one(
        &t,
        Guarantee::I3,
        "only when the device's file and Hearth's entry both had it",
    );
}

/// Review 14's last mutant (`seen-person-kept`): what the engine could
/// read stops counting once the person acts on the path. `f` (`c5`, as on
/// Hearth, no row yet) is readable at an engine step, then denied; the
/// person deletes it and makes it again with the same bytes, which the
/// disk never lets the engine read; a row taken up for it is I3's.
#[test]
fn sim_23211_a_file_made_again_under_a_deny_was_not_observed() {
    let start = World {
        hearth: vec![("f", "c5", 1)],
        disk: vec![("f", "c5")],
        ..World::default()
    };
    let gone = World {
        disk: Vec::new(),
        ..start.clone()
    };
    let person = |act: Act| Event::Person {
        side: Side::Device(DEVICE.into()),
        act,
        applied: true,
    };
    let t = trace(
        &start,
        vec![
            (sends(home_read()), start.clone()),
            (fault(FaultOp::Deny("f".into())), start.clone()),
            (person(Act::Delete { path: "f".into() }), gone),
            (
                person(Act::Create {
                    path: "f".into(),
                    content: "c5".into(),
                }),
                start.clone(),
            ),
            (
                commit(),
                World {
                    synced: vec![("f", "c5", 1)],
                    ..start.clone()
                },
            ),
        ],
    );
    one(
        &t,
        Guarantee::I3,
        "only when the device's file and Hearth's entry both had it",
    );
}

/// The simulator's seed 23547 (the lead's ruling): the person renames
/// the engine's folder `.hearthsync` to `d8/d10`, and the engine's marker
/// shows at `d8/d10/root` with bytes nobody saved: the engine wrote them
/// whole in its own place, and the person's move keeps them whole (I4
/// passes). `by_engine`: the twin, an engine step that shows the same
/// unsaved bytes at a real name, a half-written file made visible, is
/// I4's.
fn engine_folder_moved_into_the_tree(by_engine: bool) -> Trace {
    let start = World {
        hearth: vec![("d8", "", 2)],
        disk: vec![("d8", "")],
        synced: vec![("d8", "", 2)],
        ..World::default()
    };
    let moved = World {
        disk: vec![("d8", ""), ("d8/d10", ""), ("d8/d10/root", "marker")],
        ..start.clone()
    };
    let event = if by_engine {
        disk_step("shown at a real name")
    } else {
        Event::Person {
            side: Side::Device(DEVICE.into()),
            act: Act::Rename {
                from: ".hearthsync".into(),
                to: "d8/d10".into(),
            },
            applied: true,
        }
    };
    trace(&start, vec![(event, moved)])
}

#[test]
fn sim_23547_the_engines_files_moved_by_the_person_are_whole() {
    clean(&engine_folder_moved_into_the_tree(false), Guarantee::I4);
    one(
        &engine_folder_moved_into_the_tree(true),
        Guarantee::I4,
        "only whole, verified contents at real names",
    );
}

/// R4 (review 14's finding 3, the control for 73114's rule): a synced
/// file `f`, Hearth's entry of it at its own name, listed `name_clash`
/// on the device. No other item in its folder has its name; the only
/// entry under that name in the folder it wants on Hearth is its own,
/// which is no clash, so the listing is untrue.
#[test]
fn r4_a_files_own_entry_at_its_name_is_no_clash() {
    let listed = World {
        listed: vec![(ListedAt::Device("f".into()), "name_clash")],
        ..synced_f()
    };
    let t = trace(
        &synced_f(),
        vec![(commit(), listed.clone()), (Event::Settled, listed)],
    );
    one(&t, Guarantee::I10, "true of this item");
}

/// R52's accepted risk (behind-the-back-edit): on a mount with versions,
/// the content a backend act replaced, taken away by the download of the
/// content that act wrote, is reported apart, counted, and is no
/// violation; the same act on outside storage without versions requires
/// the computer's trash (R55 as amended 2026-12-06), and on a share of
/// the primary storage it does not ("Hearth is source of truth").
fn edited_behind_the_back(versions: bool, trashed: bool) -> Trace {
    edited_behind_the_back_on("external", versions, trashed)
}

/// [`edited_behind_the_back`] on a Team mount of contract kind `kind`.
fn edited_behind_the_back_on(kind: &'static str, versions: bool, trashed: bool) -> Trace {
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        disk: vec![("Team", ""), ("Team/f", "c1")],
        synced: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        team: Some((true, versions)),
        team_kind: Some(kind),
        ..World::default()
    };
    let edited = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c2", 1)],
        ..start.clone()
    };
    let taken = World {
        disk: vec![("Team", ""), ("Team/f", "c2")],
        synced: vec![("Team", "", 10), ("Team/f", "c2", 1)],
        trash: if trashed {
            vec![("Team/f", "c1")]
        } else {
            Vec::new()
        },
        ..edited.clone()
    };
    trace(
        &start,
        vec![
            (
                Event::Admin(AdminOp::BackendEdit {
                    path: "Team/f".into(),
                    content: "c2".into(),
                }),
                edited,
            ),
            (disk_step("put in place"), taken),
        ],
    )
}

#[test]
fn r52_a_backend_edit_on_a_mount_with_versions_is_the_accepted_risk() {
    let accepted = edited_behind_the_back(true, false);
    clean(&accepted, Guarantee::I1);
    assert_eq!(outside_changes(&accepted).len(), 1);
    let without_versions = found(&edited_behind_the_back(false, false), Guarantee::I1);
    assert_ne!(without_versions.len(), 0);
    let trashed = edited_behind_the_back(false, true);
    clean(&trashed, Guarantee::I1);
    assert_eq!(outside_changes(&trashed), Vec::new());
    for kind in ["share", "team", "library"] {
        let followed = edited_behind_the_back_on(kind, false, false);
        clean(&followed, Guarantee::I1);
        assert_eq!(outside_changes(&followed), Vec::new());
    }
    assert_ne!(
        found(
            &edited_behind_the_back_on("remote", false, false),
            Guarantee::I1
        )
        .len(),
        0
    );
}

/// R52, no-trash, on outside storage (R55 as amended 2026-12-06): where
/// the computer has no trash, the file stays where it was, listed
/// `no_trash` (true only on such a device), and the person's "Remove"
/// lets it go.
fn left_for_want_of_a_trash(no_trash: bool, removed: bool) -> Trace {
    left_for_want_of_a_trash_on("external", no_trash, removed)
}

/// [`left_for_want_of_a_trash`] on a Team mount of contract kind `kind`.
fn left_for_want_of_a_trash_on(kind: &'static str, no_trash: bool, removed: bool) -> Trace {
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        disk: vec![("Team", ""), ("Team/f", "c1")],
        synced: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        team: Some((false, false)),
        team_kind: Some(kind),
        ..World::default()
    };
    let deleted = World {
        hearth: vec![("Team", "", 10)],
        ..start.clone()
    };
    let listed = World {
        listed: vec![(ListedAt::Device("Team/f".into()), "no_trash")],
        ..deleted.clone()
    };
    let mut steps = Vec::new();
    if no_trash {
        steps.push((fault(FaultOp::NoTrash), start.clone()));
    }
    steps.push((web_delete("Team/f"), deleted));
    steps.push((commit(), listed.clone()));
    steps.push((Event::Settled, listed.clone()));
    if removed {
        let gone = World {
            disk: vec![("Team", "")],
            synced: vec![("Team", "", 10)],
            listed: Vec::new(),
            ..listed.clone()
        };
        steps.push((
            Event::Remove {
                device: DEVICE.into(),
                path: "Team/f".into(),
            },
            listed,
        ));
        steps.push((disk_step("removed for good"), gone.clone()));
        steps.push((Event::Settled, gone));
    }
    trace(&start, steps)
}

#[test]
fn r52_no_trash_keeps_the_file_listed_until_the_person_removes_it() {
    let kept = left_for_want_of_a_trash(true, false);
    assert_eq!(
        check_trace(&kept, &CheckConfig::plan_defaults()),
        Vec::new()
    );
    one(
        &left_for_want_of_a_trash(false, false),
        Guarantee::I10,
        "true of this item",
    );
    let removed = left_for_want_of_a_trash(true, true);
    assert_eq!(
        check_trace(&removed, &CheckConfig::plan_defaults()),
        Vec::new()
    );
}

/// The owner's ruling of 2026-12-06 ("Hearth is source of truth"): on a
/// share of the primary storage the same hold is true of nothing, with a
/// trash on the computer or without; the device was to follow Hearth.
#[test]
fn source_of_truth_a_no_trash_hold_on_primary_storage_is_reported() {
    for no_trash in [true, false] {
        one(
            &left_for_want_of_a_trash_on("share", no_trash, false),
            Guarantee::I10,
            "true of this item",
        );
    }
}

/// R52 and 3.7, on outside storage (R55 as amended 2026-12-06): a
/// computer without a trash (`fault no-trash`) keeps nothing there, so a
/// removal a runner shows entering its trash is a removal for good (I1);
/// the same removal on a computer with a trash is kept there.
fn trashed_on(no_trash: bool) -> Trace {
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        disk: vec![("Team", ""), ("Team/f", "c1")],
        synced: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        team: Some((false, false)),
        team_kind: Some("external"),
        ..World::default()
    };
    let deleted = World {
        hearth: vec![("Team", "", 10)],
        ..start.clone()
    };
    let trashed = World {
        disk: vec![("Team", "")],
        synced: vec![("Team", "", 10)],
        trash: vec![("Team/f", "c1")],
        ..deleted.clone()
    };
    let mut steps = Vec::new();
    if no_trash {
        steps.push((fault(FaultOp::NoTrash), start.clone()));
    }
    steps.push((web_delete("Team/f"), deleted));
    steps.push((disk_step("moved to the trash"), trashed.clone()));
    steps.push((Event::Settled, trashed));
    trace(&start, steps)
}

#[test]
fn r52_a_computer_without_a_trash_keeps_nothing_there() {
    clean(&trashed_on(false), Guarantee::I1);
    assert_ne!(found(&trashed_on(true), Guarantee::I1), Vec::new());
}

/// The lead's ruling E35, the plan's no-trash case: "A replace there:
/// the old content stays, the new one waits", on outside storage (R55 as
/// amended 2026-12-06). On a device without a trash, the web replaces a
/// synced file of a mount without versions;
/// the device keeps `c1`, and Hearth holds `c2` for the same entry.
/// `listed`: the device item the `no_trash` listing is on, if any;
/// `same_entry`: whether Hearth's file is still the synced entry (else
/// the web deleted it and made a new file of that name, another item).
fn replace_waiting(listed: Option<&'static str>, same_entry: bool) -> Trace {
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c1", 1), ("Team/g", "c5", 2)],
        disk: vec![("Team", ""), ("Team/f", "c1"), ("Team/g", "c5")],
        synced: vec![("Team", "", 10), ("Team/f", "c1", 1), ("Team/g", "c5", 2)],
        team: Some((false, false)),
        team_kind: Some("external"),
        ..World::default()
    };
    let replaced = World {
        hearth: vec![
            ("Team", "", 10),
            ("Team/f", "c2", if same_entry { 1 } else { 3 }),
            ("Team/g", "c5", 2),
        ],
        ..start.clone()
    };
    let waits = World {
        listed: listed.map_or_default(|p| vec![(ListedAt::Device(p.into()), "no_trash")]),
        ..replaced.clone()
    };
    let mut steps = vec![(fault(FaultOp::NoTrash), start.clone())];
    if same_entry {
        steps.push((web_edit("Team/f", "c2"), replaced));
    } else {
        steps.push((
            web_delete("Team/f"),
            World {
                hearth: vec![("Team", "", 10), ("Team/g", "c5", 2)],
                ..start.clone()
            },
        ));
        steps.push((
            web(Act::Create {
                path: "Team/f".into(),
                content: "c2".into(),
            }),
            replaced,
        ));
    }
    steps.push((commit(), waits.clone()));
    steps.push((Event::Settled, waits));
    trace(&start, steps)
}

/// E35: one listing per item. The `no_trash` listing on the device's
/// item explains Hearth's new content of that entry as well; none at
/// all, a listing on another item, or one on the same path standing for
/// an entry Hearth no longer has, leaves Hearth's file "not held, not
/// listed" (I8).
#[test]
fn e35_a_no_trash_listing_explains_hearths_new_content_of_its_item() {
    let one_listing = replace_waiting(Some("Team/f"), true);
    assert_eq!(
        check_trace(&one_listing, &CheckConfig::plan_defaults()),
        Vec::new()
    );
    let hearth_side = |t: &Trace| {
        found(t, Guarantee::I8)
            .into_iter()
            .filter(|v| v.path.as_deref() == Some("Team/f") && v.found == "not held, not listed")
            .count()
    };
    assert_eq!(hearth_side(&replace_waiting(None, true)), 1);
    assert_eq!(hearth_side(&replace_waiting(Some("Team/g"), true)), 1);
    assert_eq!(hearth_side(&replace_waiting(Some("Team/f"), false)), 1);
}

/// The double fault of R24 (e): a crash inside the swap's window and the
/// database lost before recovery. `listed`: whether the content is
/// listed `recovered` once it is in `recovered/`; `removed`: whether the
/// engine removes it later.
fn double_fault(listed: bool, removed: bool) -> Trace {
    let edited = World {
        hearth: vec![("f", "c3", 1)],
        disk: vec![("f", "c2")],
        synced: vec![("f", "c1", 1)],
        ..World::default()
    };
    let swapped = World {
        disk: vec![("f", "c3")],
        temporary: vec!["c2"],
        ..edited.clone()
    };
    let lost = World {
        synced: Vec::new(),
        ..swapped.clone()
    };
    let recovered = World {
        temporary: Vec::new(),
        recovered: vec!["c2"],
        synced: vec![("f", "c3", 1)],
        listed: if listed {
            vec![(ListedAt::Recovered("c2".into()), "recovered")]
        } else {
            Vec::new()
        },
        ..lost.clone()
    };
    let mut steps = vec![
        (disk_step("swapped"), swapped.clone()),
        (fault(FaultOp::Crash(1)), swapped),
        (fault(FaultOp::DbDeleted), lost),
        (disk_step("recovered"), recovered.clone()),
        (Event::Settled, recovered.clone()),
    ];
    if removed {
        let gone = World {
            recovered: Vec::new(),
            ..recovered
        };
        steps.push((disk_step("removed"), gone));
    }
    trace(&edited, steps)
}

/// R24 (a) and (e), R17, R52: an unsynced file is never moved to
/// `recovered/`, with the one exception of the double fault, where it is
/// listed `recovered`; and the engine never removes it.
#[test]
fn r24_only_a_recovered_content_may_be_unsynced_in_recovered() {
    let kept = double_fault(true, false);
    assert_eq!(
        check_trace(&kept, &CheckConfig::plan_defaults()),
        Vec::new()
    );
    let unlisted = found(&double_fault(false, false), Guarantee::I2);
    assert_eq!(unlisted.len(), 1, "{unlisted:#?}");
    let removed = found(&double_fault(true, true), Guarantee::I10);
    assert!(
        removed.iter().any(|v| v.expected.contains("never removed")),
        "{removed:#?}"
    );
}

/// A crash inside the swap's window. `first`: what the device does
/// first after it, before the conflict copy is made.
fn crash_in_the_window(first: Option<RequestKind>) -> Trace {
    let edited = World {
        hearth: vec![("f", "c3", 1)],
        disk: vec![("f", "c2")],
        synced: vec![("f", "c1", 1)],
        ..World::default()
    };
    let swapped = World {
        disk: vec![("f", "c3")],
        temporary: vec!["c2"],
        ..edited.clone()
    };
    let copied = World {
        disk: vec![("f", "c3"), ("f (conflict A, 2026-11-25 10.00.00)", "c2")],
        temporary: Vec::new(),
        synced: vec![("f", "c3", 1)],
        ..swapped.clone()
    };
    let mut steps = vec![
        (disk_step("swapped"), swapped.clone()),
        (fault(FaultOp::Crash(1)), swapped.clone()),
    ];
    if let Some(kind) = first {
        steps.push((sends(kind), swapped));
    }
    steps.push((disk_step("copy made"), copied));
    trace(&edited, steps)
}

/// R24 (d): "after a crash the engine finishes step 5 of every such
/// operation before it plans or starts anything else in that root";
/// and (b), as R47 reads it: it never rests with the file parked.
#[test]
fn r24_after_a_crash_in_the_window_the_copy_comes_before_any_request() {
    clean(&crash_in_the_window(None), Guarantee::I2);
    for kind in [home_read(), RequestKind::Wait, upload("g", "c2")] {
        let asked = found(&crash_in_the_window(Some(kind.clone())), Guarantee::I2);
        assert_eq!(asked.len(), 1, "{kind:?}: {asked:?}");
    }
}

/// R24 (e): `recovered` is true only after a crash and a lost database
/// on that device; without them an engine that parks unsynced files in
/// `recovered/` and calls them recovered is found out.
#[test]
fn r24_recovered_is_untrue_without_the_double_fault() {
    let edited = World {
        hearth: vec![("f", "c3", 1)],
        disk: vec![("f", "c2")],
        synced: vec![("f", "c1", 1)],
        ..World::default()
    };
    let parked = World {
        disk: vec![("f", "c3")],
        synced: vec![("f", "c3", 1)],
        recovered: vec!["c2"],
        listed: vec![(ListedAt::Recovered("c2".into()), "recovered")],
        ..edited.clone()
    };
    let t = trace(
        &edited,
        vec![
            (disk_step("parked"), parked.clone()),
            (Event::Settled, parked),
        ],
    );
    one(&t, Guarantee::I10, "true of this item");
}

/// The review's finding 10: a download thrown away from its temporary
/// name (its hash did not match) is no saved content leaving the device.
#[test]
fn a_download_thrown_away_from_its_temporary_name_is_no_lost_content() {
    let start = World {
        hearth: vec![("f", "c1", 1)],
        ..World::default()
    };
    let writing = World {
        temporary: vec!["corrupt:c1"],
        ..start.clone()
    };
    let placed = World {
        disk: vec![("f", "c1")],
        synced: vec![("f", "c1", 1)],
        ..start.clone()
    };
    let t = trace(
        &start,
        vec![
            (fault(FaultOp::Corrupt(1)), start.clone()),
            (
                sends(RequestKind::Download {
                    path: "f".into(),
                    entry: Some(1),
                    hash: "c1".into(),
                }),
                writing,
            ),
            (disk_step("hash mismatch, thrown away"), start.clone()),
            (
                sends(RequestKind::Download {
                    path: "f".into(),
                    entry: Some(1),
                    hash: "c1".into(),
                }),
                start.clone(),
            ),
            (disk_step("put in place"), placed),
        ],
    );
    assert_eq!(check_trace(&t, &CheckConfig::plan_defaults()), Vec::new());
}

/// The review's finding 11: Hearth's files change at an engine's step
/// only by a write Hearth carried out; a replace recorded as an upload
/// alone is caught.
#[test]
fn hearths_files_change_only_by_a_carried_out_write() {
    let start = synced_f();
    let replaced = World {
        hearth: vec![("f", "c2", 1)],
        disk: vec![("f", "c2")],
        kept: vec![(1, "c1")],
        ..start.clone()
    };
    let edited = World {
        disk: vec![("f", "c2")],
        ..start.clone()
    };
    let by_upload = trace(
        &start,
        vec![
            (device_edit("f", "c2"), edited.clone()),
            (sends(upload("f", "c2")), replaced.clone()),
        ],
    );
    one(&by_upload, Guarantee::I3, "only by a write");
    let by_write = trace(
        &start,
        vec![
            (device_edit("f", "c2"), edited),
            (sends(upload("f", "c2")), start.clone()),
            (
                sends(write(
                    WriteOp::Replace,
                    "f",
                    Some(1),
                    Some(version("c1")),
                    Some("c1"),
                )),
                replaced,
            ),
        ],
    );
    clean(&by_write, Guarantee::I3);
}

/// R50, mutant-blind-retry-twin: the device's synced tree holds `p` with
/// A and `q` with D on a mount without versions; the web replaces `q`
/// with A; the device's upload over `q` with the refusal's etag is
/// reported at that request: judged by id, A at `p` proves nothing about
/// `q`.
#[test]
fn r50_a_write_over_a_version_the_device_never_saw_is_judged_by_id() {
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/p", "cA", 1), ("Team/q", "cD", 2)],
        disk: vec![("Team", ""), ("Team/p", "cA"), ("Team/q", "cD")],
        synced: vec![("Team", "", 10), ("Team/p", "cA", 1), ("Team/q", "cD", 2)],
        team: Some((true, false)),
        ..World::default()
    };
    let web_replaced = World {
        hearth: vec![("Team", "", 10), ("Team/p", "cA", 1), ("Team/q", "cA", 2)],
        ..start.clone()
    };
    let edited = World {
        disk: vec![("Team", ""), ("Team/p", "cA"), ("Team/q", "cE")],
        ..web_replaced.clone()
    };
    let overwritten = World {
        hearth: vec![("Team", "", 10), ("Team/p", "cA", 1), ("Team/q", "cE", 2)],
        ..edited.clone()
    };
    let t = trace(
        &start,
        vec![
            (web_edit("Team/q", "cA"), web_replaced),
            (device_edit("Team/q", "cE"), edited.clone()),
            (sends(upload("Team/q", "cE")), edited),
            (
                sends(write(
                    WriteOp::Replace,
                    "Team/q",
                    Some(2),
                    Some(version("cA")),
                    Some("cA"),
                )),
                overwritten,
            ),
        ],
    );
    assert!(
        found(&t, Guarantee::I3).iter().any(|v| v
            .expected
            .contains("the device's synced content for that entry")),
        "{:#?}",
        found(&t, Guarantee::I3)
    );
}

/// R27's second rule by id (R50), and its twin: the row for an entry
/// takes a content only if Hearth's entry of that id has held it and the
/// device's file at that row's path holds it; another file of the device
/// with the same bytes proves nothing.
fn synced_set_from_the_feed(downloaded: bool) -> Trace {
    let start = World {
        hearth: vec![("q", "c1", 2), ("other", "cY", 3)],
        disk: vec![("q", "c1"), ("other", "cY")],
        synced: vec![("q", "c1", 2), ("other", "cY", 3)],
        ..World::default()
    };
    let edited = World {
        hearth: vec![("q", "cY", 2), ("other", "cY", 3)],
        kept: vec![(2, "c1")],
        ..start.clone()
    };
    let recorded = World {
        disk: if downloaded {
            vec![("q", "cY"), ("other", "cY")]
        } else {
            vec![("q", "c1"), ("other", "cY")]
        },
        synced: vec![("q", "cY", 2), ("other", "cY", 3)],
        ..edited.clone()
    };
    trace(
        &start,
        vec![(web_edit("q", "cY"), edited), (commit(), recorded)],
    )
}

#[test]
fn r27_the_synced_tree_takes_only_what_both_sides_had_by_id() {
    one(
        &synced_set_from_the_feed(false),
        Guarantee::I3,
        "both had it",
    );
    clean(&synced_set_from_the_feed(true), Guarantee::I3);
}

/// R50: a synced tree's rows carry ids; a row without one is the
/// runner's slip, not a pass.
#[test]
fn r50_a_synced_row_without_an_id_is_the_runners_slip() {
    let start = World::default();
    let mut t = trace(&start, vec![(commit(), start.clone())]);
    let mut synced = PathTree::new();
    synced.entries.insert("f".into(), kind("c1"));
    if let Some(d) = t.steps[0].after.devices.get_mut(DEVICE) {
        d.synced = Shared::new(synced);
    }
    one(&t, Guarantee::Runner, "R50");
}

/// The review's note 30: a write's `before` is checked against what
/// Hearth's tree held for its entry.
#[test]
fn a_writes_before_is_checked_against_hearths_tree() {
    let start = synced_f();
    let deleted = World {
        hearth: Vec::new(),
        kept: vec![(1, "c1")],
        ..start.clone()
    };
    let wrong = trace(
        &start,
        vec![(
            sends(write(
                WriteOp::DeleteFile,
                "f",
                Some(1),
                Some(version("c9")),
                Some("c9"),
            )),
            deleted,
        )],
    );
    one(&wrong, Guarantee::Runner, "`before`");
}

/// R22: after a restore "nothing is replaced without both contents
/// being kept"; Hearth's versions are not a place a restored Hearth can
/// be trusted to have, and the computer's trash is not one either
/// (`copy`: whether the device keeps its own content as a conflict copy
/// when it takes Hearth's).
fn replace_after_a_restore(copy: bool) -> Trace {
    let newer = World {
        hearth: vec![("f", "c2", 1)],
        disk: vec![("f", "c2")],
        synced: vec![("f", "c2", 1)],
        ..World::default()
    };
    let restored = World {
        hearth: vec![("f", "c1", 1)],
        kept: vec![(1, "c2")],
        ..newer.clone()
    };
    let mut taken = World {
        disk: vec![("f", "c1")],
        synced: vec![("f", "c1", 1)],
        ..restored.clone()
    };
    if copy {
        taken
            .disk
            .push(("f (conflict A, 2026-11-25 10.00.00)", "c2"));
    } else {
        taken.trash = vec![("f", "c2")];
    }
    trace(
        &newer,
        vec![
            (Event::Admin(AdminOp::Restore), restored),
            (disk_step("put in place"), taken),
        ],
    )
}

#[test]
fn r22_after_a_restore_neither_versions_nor_the_computers_trash_is_enough() {
    one(
        &replace_after_a_restore(false),
        Guarantee::I6,
        "without its history",
    );
    clean(&replace_after_a_restore(true), Guarantee::I6);
}

/// A settled world with `f` synced and `g` on the device only, listed
/// with `code`; then the requests in `after`, a second apart.
fn settled_then(code: &'static str, after: Vec<(RequestKind, Outcome, i64)>) -> Trace {
    let w = World {
        hearth: vec![("f", "c1", 1)],
        disk: vec![("f", "c1"), ("g", "c2")],
        synced: vec![("f", "c1", 1)],
        listed: vec![(ListedAt::Device("g".into()), code)],
        ..World::default()
    };
    let mut steps = vec![(Event::Settled, w.clone())];
    steps.extend(
        after
            .into_iter()
            .map(|(kind, outcome, time)| (sends_with(kind, outcome), World { time, ..w.clone() })),
    );
    trace(&w, steps)
}

fn at(kind: RequestKind, time_secs: i64) -> (RequestKind, Outcome, i64) {
    (kind, Outcome::Done, time_secs * 1_000_000)
}

/// R25 and R46: "`/sync/ack`, once per mount after its last batch; the
/// token's rotation when it is due". One mount here, so a second ack is
/// a loop, and so is a second rotation.
#[test]
fn r25_acks_and_rotations_are_counted_once_settled() {
    let once = settled_then(
        "refused:locked",
        vec![
            at(RequestKind::Wait, 1),
            at(RequestKind::Ack, 2),
            at(RequestKind::TokenRotation, 3),
            at(RequestKind::Wait, 4),
        ],
    );
    clean(&once, Guarantee::I7);
    let acks = settled_then(
        "refused:locked",
        vec![at(RequestKind::Ack, 1), at(RequestKind::Ack, 2)],
    );
    one(&acks, Guarantee::I7, "one ack per mount");
    let rotations = settled_then(
        "refused:locked",
        vec![
            at(RequestKind::TokenRotation, 1),
            at(RequestKind::TokenRotation, 2),
        ],
    );
    one(&rotations, Guarantee::I7, "token rotation");
}

/// R25 and R46: "the slow timer's retry of an item it lists as waiting
/// for a lock, quota or the scanner", and nothing else: not an item
/// Hearth refused for a virus, not another path, not a download, not a
/// read of the mounts or the tree.
#[test]
fn r25_only_the_slow_retry_of_a_waiting_item_is_sent_once_settled() {
    for code in SLOW_RETRY_CODES {
        let retry = settled_then(code, vec![at(upload("g", "c2"), 1)]);
        clean(&retry, Guarantee::I7);
    }
    for code in [
        "refused:virus",
        "refused:forbidden",
        "name_refused:reserved",
    ] {
        let retry = settled_then(code, vec![at(upload("g", "c2"), 1)]);
        assert_eq!(found(&retry, Guarantee::I7).len(), 1, "{code}");
    }
    let others = vec![
        at(upload("f", "c2"), 1),
        at(
            RequestKind::Download {
                path: "g".into(),
                entry: None,
                hash: "c2".into(),
            },
            2,
        ),
        at(RequestKind::Mounts, 3),
        at(home_read(), 4),
        at(RequestKind::Other("hello".into()), 5),
    ];
    let n = others.len();
    assert_eq!(
        found(&settled_then("refused:locked", others), Guarantee::I7).len(),
        n
    );
}

/// R46: "each listed item at most once per period of the slow timer ...
/// and once more at a lock's `until`"; the requests of one write are one
/// attempt.
#[test]
fn r46_a_listed_item_is_retried_at_most_once_per_slow_period() {
    let hour = 3_600;
    let spaced = settled_then(
        "refused:quota",
        vec![
            at(upload("g", "c2"), 10),
            at(upload("g", "c2"), 11),
            at(RequestKind::Wait, 12),
            at(upload("g", "c2"), 10 + hour),
        ],
    );
    clean(&spaced, Guarantee::I7);
    let twice = settled_then(
        "refused:quota",
        vec![
            at(upload("g", "c2"), 10),
            at(RequestKind::Wait, 11),
            at(upload("g", "c2"), 20),
        ],
    );
    one(&twice, Guarantee::I7, "once per period");
    // A lock may give an `until`: one more attempt is allowed.
    let locked = settled_then(
        "refused:locked",
        vec![
            at(upload("g", "c2"), 10),
            at(RequestKind::Wait, 11),
            at(upload("g", "c2"), 20),
        ],
    );
    clean(&locked, Guarantee::I7);
}

/// R46: "A retry answered with the same refusal changes nothing and is
/// followed by no other request. One answered 404, 409 or 412 shows that
/// the device's picture is old: that answer is an event like a wait's".
#[test]
fn r46_what_follows_a_refused_retry() {
    let refused = (upload("g", "c2"), Outcome::Refused(507, "quota".into()), 10);
    let then_more = settled_then(
        "refused:quota",
        vec![refused.clone(), at(upload("g", "c2"), 11)],
    );
    one(&then_more, Guarantee::I7, "refused again");
    let stale = (upload("g", "c2"), Outcome::Refused(412, "etag".into()), 10);
    let reads = settled_then("refused:quota", vec![stale, at(home_read(), 11)]);
    clean(&reads, Guarantee::I7);
}

/// The review's finding 22: `Event::Stuck` is always a finding of I7.
#[test]
fn a_run_the_runner_gave_up_on_is_a_finding_of_i7() {
    let w = synced_f();
    let t = trace(
        &w,
        vec![(
            Event::Stuck {
                reason: "not at rest".into(),
            },
            w.clone(),
        )],
    );
    one(&t, Guarantee::I7, "bounded steps");
}

/// Finding 22: I7's bound on the engine steps of a settle.
#[test]
fn a_settle_past_the_bound_is_a_finding_of_i7() {
    let w = synced_f();
    let mut steps: Vec<(Event, World)> = (0..30).map(|_| (commit(), w.clone())).collect();
    steps.push((Event::Settled, w.clone()));
    let t = trace(&w, steps);
    let cfg = CheckConfig {
        settle_bound: 10,
        ..CheckConfig::plan_defaults()
    };
    let v: Vec<Violation> = check_i7_quiescence(&t, &cfg);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].expected.contains("engine steps"));
}

/// Finding 22: "no change on disk once settled".
#[test]
fn a_disk_change_once_settled_is_a_finding_of_i7() {
    let w = synced_f();
    let t = trace(
        &w,
        vec![
            (Event::Settled, w.clone()),
            (disk_step("touched"), w.clone()),
        ],
    );
    one(&t, Guarantee::I7, "no change on disk");
}

/// Finding 22: a device paused at `Settled` is the runner's slip.
#[test]
fn a_device_paused_at_settled_is_the_runners_slip() {
    let w = World {
        paused: Some("mass_change"),
        ..synced_f()
    };
    let t = trace(&w, vec![(Event::Settled, w.clone())]);
    one(&t, Guarantee::Runner, "paused");
}

/// Finding 22, and the review's note 29: a device whose root is away at
/// `Settled` cannot be judged; it is reported as the runner's slip.
#[test]
fn a_root_away_at_settled_is_the_runners_slip() {
    let w = World {
        root: RootState::Missing,
        disk: Vec::new(),
        ..synced_f()
    };
    let t = trace(&w, vec![(Event::Settled, w.clone())]);
    assert_ne!(found(&t, Guarantee::Runner).len(), 0);
}

/// Finding 22: I1's second rule, a step that removes a content's last
/// copy everywhere, and its exemption for a write the contract makes
/// final (a delete on a mount without trash).
#[test]
fn i1_no_step_removes_a_contents_last_copy_but_a_final_write() {
    let start = World {
        hearth: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        disk: vec![("Team", "")],
        synced: vec![("Team", "", 10), ("Team/f", "c1", 1)],
        team: Some((false, false)),
        ..World::default()
    };
    let deleted = World {
        hearth: vec![("Team", "", 10)],
        synced: vec![("Team", "", 10)],
        ..start.clone()
    };
    let final_write = trace(
        &start,
        vec![(
            sends(write(
                WriteOp::DeleteFile,
                "Team/f",
                Some(1),
                Some(version("c1")),
                Some("c1"),
            )),
            deleted.clone(),
        )],
    );
    clean(&final_write, Guarantee::I1);
    let lost = trace(&start, vec![(commit(), deleted)]);
    assert!(
        found(&lost, Guarantee::I1)
            .iter()
            .any(|v| v.expected.contains("exist somewhere")),
        "{:#?}",
        found(&lost, Guarantee::I1)
    );
}

/// Finding 22: I5 on Hearth's side, a content nobody saved.
#[test]
fn hearth_holding_a_content_nobody_saved_is_i5() {
    let start = synced_f();
    let altered = World {
        hearth: vec![("f", "torn", 1)],
        kept: vec![(1, "c1")],
        ..start.clone()
    };
    let t = trace(
        &start,
        vec![(
            sends(write(
                WriteOp::Replace,
                "f",
                Some(1),
                Some(version("c1")),
                Some("c1"),
            )),
            altered,
        )],
    );
    one(&t, Guarantee::I5, "whole, verified");
}

/// Finding 22: I6's second rule, nothing removed from Hearth while the
/// root is away.
#[test]
fn nothing_leaves_hearth_while_the_root_is_away() {
    let start = synced_f();
    let away = World {
        root: RootState::Missing,
        disk: Vec::new(),
        ..start.clone()
    };
    let deleted = World {
        hearth: Vec::new(),
        kept: vec![(1, "c1")],
        ..away.clone()
    };
    let t = trace(
        &start,
        vec![(fault(FaultOp::RootVanish), away), (commit(), deleted)],
    );
    one(&t, Guarantee::I6, "nothing removed");
}

/// Finding 22: I8's "the synced tree to record" and "the device to hold
/// Hearth's item (or list why not)"; and finding 18: the synced tree
/// holds nothing else.
#[test]
fn i8_judges_the_synced_tree_and_both_sides() {
    let unrecorded = World {
        synced: Vec::new(),
        ..synced_f()
    };
    one(
        &trace(&unrecorded, vec![(Event::Settled, unrecorded.clone())]),
        Guarantee::I8,
        "the synced tree to record",
    );
    let missing = World {
        disk: Vec::new(),
        synced: Vec::new(),
        ..synced_f()
    };
    one(
        &trace(&missing, vec![(Event::Settled, missing.clone())]),
        Guarantee::I8,
        "the device to hold",
    );
    // A row of an entry Hearth has (7, at `g` with c2) that the device
    // does not hold: at the next merge it reads as the person's delete.
    let extra = World {
        hearth: vec![("f", "c1", 1), ("g", "c2", 7)],
        disk: vec![("f", "c1"), ("g", "c2")],
        synced: vec![("f", "c1", 1), ("g", "c2", 7), ("old-g", "c2", 7)],
        ..World::default()
    };
    one(
        &trace(&extra, vec![(Event::Settled, extra.clone())]),
        Guarantee::I8,
        "every row of the synced tree",
    );
}

/// Finding 22: I9, a malformed conflict copy name.
#[test]
fn a_malformed_conflict_copy_name_is_i9() {
    let w = World {
        hearth: vec![
            ("f", "c1", 1),
            ("f (conflict Nobody, 2026-11-25 10.00.00)", "c1", 2),
        ],
        disk: vec![
            ("f", "c1"),
            ("f (conflict Nobody, 2026-11-25 10.00.00)", "c1"),
        ],
        synced: vec![
            ("f", "c1", 1),
            ("f (conflict Nobody, 2026-11-25 10.00.00)", "c1", 2),
        ],
        ..World::default()
    };
    let t = trace(&w, vec![(Event::Settled, w.clone())]);
    assert!(
        found(&t, Guarantee::I9)
            .iter()
            .any(|v| v.expected.contains("naming a device")),
        "{:#?}",
        found(&t, Guarantee::I9)
    );
}

/// Finding 22: I11, a download repeated after it was put in place.
#[test]
fn a_download_repeated_is_i11() {
    let w = synced_f();
    let get = || {
        sends(RequestKind::Download {
            path: "f".into(),
            entry: Some(1),
            hash: "c1".into(),
        })
    };
    let t = trace(&w, vec![(get(), w.clone()), (get(), w.clone())]);
    one(&t, Guarantee::I11, "second download");
}

/// Finding 22: I3, a file condition naming another version; a folder's
/// delete without its condition; a folder's move without its `seq`.
#[test]
fn i3_judges_each_condition() {
    let start = World {
        hearth: vec![("d", "", 5), ("f", "c1", 1)],
        disk: vec![("d", ""), ("f", "c1")],
        synced: vec![("d", "", 5), ("f", "c1", 1)],
        ..World::default()
    };
    let deleted_f = World {
        hearth: vec![("d", "", 5)],
        kept: vec![(1, "c1")],
        ..start.clone()
    };
    one(
        &trace(
            &start,
            vec![(
                sends(write(
                    WriteOp::DeleteFile,
                    "f",
                    Some(1),
                    Some(version("c7")),
                    Some("c1"),
                )),
                deleted_f,
            )],
        ),
        Guarantee::I3,
        "the version Hearth held",
    );
    let deleted_d = World {
        hearth: vec![("f", "c1", 1)],
        ..start.clone()
    };
    one(
        &trace(
            &start,
            vec![(
                sends(write(WriteOp::DeleteFolder, "d", Some(5), None, None)),
                deleted_d,
            )],
        ),
        Guarantee::I3,
        "unchanged-since",
    );
    let moved_d = World {
        hearth: vec![("e", "", 5), ("f", "c1", 1)],
        ..start.clone()
    };
    one(
        &trace(
            &start,
            vec![(
                sends(write(WriteOp::Move("e".into()), "d", Some(5), None, None)),
                moved_d,
            )],
        ),
        Guarantee::I3,
        "its seq",
    );
}

/// The review's finding 15: the guard counts a mount's files by the
/// mount each path is in, counts every deleted file whatever other file
/// holds its content, and a confirmation answers one burst.
fn deletes_on_hearth(home: usize, team: usize, same: bool, confirm_after: Option<usize>) -> Trace {
    let names: Vec<&'static str> = (0..home)
        .map(|i| &*Box::leak(format!("h{i}").into_boxed_str()))
        .collect();
    let team_names: Vec<&'static str> = (0..team)
        .map(|i| &*Box::leak(format!("Team/t{i}").into_boxed_str()))
        .collect();
    let content = |i: usize| -> &'static str {
        if same {
            "c"
        } else {
            Box::leak(format!("c{i}").into_boxed_str())
        }
    };
    let ids = 100u64..;
    let mut entries: Vec<Entry> = names
        .iter()
        .enumerate()
        .zip(ids.clone())
        .map(|((i, n), id)| (*n, content(i), id))
        .collect();
    entries.push(("Team", "", 10));
    entries.extend(
        team_names
            .iter()
            .enumerate()
            .zip(1000u64..)
            .map(|((i, n), id)| (*n, content(i + 10_000), id)),
    );
    let files = |e: &[Entry]| -> Vec<(&'static str, &'static str)> {
        e.iter().map(|(p, c, _)| (*p, *c)).collect()
    };
    // The person deleted the home files on the disk before the run: the
    // plan a pause shows is their deletes going to Hearth, due when it is
    // shown (MQ12: an approval covers only what was due; the third
    // review's finding 7).
    let start = World {
        hearth: entries.clone(),
        disk: files(&entries[home..]),
        synced: entries.clone(),
        team: Some((true, true)),
        ..World::default()
    };
    let mut steps = Vec::new();
    let mut now = start.clone();
    for (n, (path, h, id)) in entries.iter().take(home).enumerate() {
        if confirm_after == Some(n) {
            // The engine pauses, and the person answers that pause.
            steps.push((
                engine(EngineAction::Note("paused: mass change".into())),
                World {
                    paused: Some("mass_change"),
                    ..now.clone()
                },
            ));
            steps.push((
                Event::Confirm {
                    device: DEVICE.into(),
                },
                now.clone(),
            ));
        }
        now.hearth.retain(|(p, _, _)| p != path);
        now.synced.retain(|(p, _, _)| p != path);
        now.disk.retain(|(p, _)| p != path);
        now.kept.push((*id, *h));
        steps.push((
            sends(write(
                WriteOp::DeleteFile,
                path,
                Some(*id),
                Some(version(h)),
                Some(h),
            )),
            now.clone(),
        ));
    }
    trace(&start, steps)
}

#[test]
fn r1_the_mass_change_guard_counts_by_mount_by_file_and_by_burst() {
    // 60 of the home mount's 60 files, beside a share of 300.
    assert_eq!(
        found(
            &deletes_on_hearth(60, 300, false, None),
            Guarantee::MassChange
        )
        .len(),
        1
    );
    // 60 files of one content count 60.
    assert_eq!(
        found(&deletes_on_hearth(60, 0, true, None), Guarantee::MassChange).len(),
        1
    );
    // A confirmation answers the burst it was asked about; 60 more
    // deletes after the next outside event are a new burst.
    clean(
        &deletes_on_hearth(60, 0, false, Some(0)),
        Guarantee::MassChange,
    );
}

/// 3.11: a confirmation given where nothing waits lets nothing
/// through. The generator confirms after every folder delete (seed
/// 4050); were such a confirmation counted, an engine that never paused
/// would pass.
#[test]
fn r1_a_confirmation_where_no_pause_waits_lets_nothing_through() {
    let mut t = deletes_on_hearth(60, 0, false, None);
    t.steps.insert(
        0,
        Step::new(
            Event::Confirm {
                device: DEVICE.into(),
            },
            t.start.clone(),
        ),
    );
    assert_eq!(found(&t, Guarantee::MassChange).len(), 1);
}

/// 3.11: the guard pauses before a change past both thresholds, and for
/// nothing else: a pause confirmed and followed by three deletes was not
/// due.
#[test]
fn r1_a_pause_not_due_is_a_finding() {
    let mut t = deletes_on_hearth(3, 0, false, Some(0));
    let end = t.steps.last().map_or_default(|s| s.after.clone());
    t.steps.push(Step::new(Event::Settled, end));
    one(&t, Guarantee::MassChange, "a pause only before");
    // Due, it is no finding (the burst after it passes the thresholds).
    clean(
        &deletes_on_hearth(60, 0, false, Some(0)),
        Guarantee::MassChange,
    );
}

/// `trace` with a settled point after every `every`-th delete it sends.
fn settled_every(trace: &Trace, every: usize) -> Trace {
    let mut t = trace.clone();
    t.steps.clear();
    let mut deletes = 0;
    for step in &trace.steps {
        t.steps.push(step.clone());
        if carried_write(&step.event).is_some() {
            deletes += 1;
            if deletes % every == 0 {
                t.steps.push(Step::new(Event::Settled, step.after.clone()));
            }
        }
    }
    t
}

/// The lead's ruling R1W: R1 counts between two confirmations, or from
/// the first start; a settled point does not end the count. Sixty
/// deletes in batches of five with settled points between them: the
/// 51st without a pause is a finding; with a pause and its confirmation
/// before the 51st, none.
#[test]
fn r1w_sixty_deletes_in_batches_of_five_count_across_settled_points() {
    let unasked = settled_every(&deletes_on_hearth(60, 0, false, None), 5);
    assert!(
        unasked
            .steps
            .iter()
            .filter(|s| matches!(s.event, Event::Settled))
            .count()
            >= 10
    );
    let v = found(&unasked, Guarantee::MassChange);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].found.starts_with("51 files"), "{v:#?}");
    clean(
        &settled_every(&deletes_on_hearth(60, 0, false, Some(50)), 5),
        Guarantee::MassChange,
    );
}

/// The review's finding 21: the names a share brings when it arrives
/// are the owner's, not invented.
#[test]
fn the_names_a_share_brings_are_not_invented() {
    let start = World::default();
    let arrived = World {
        hearth: vec![("Team", "", 10), ("Team/a.txt", "c1", 1)],
        team: Some((true, true)),
        ..World::default()
    };
    let synced = World {
        disk: vec![("Team", ""), ("Team/a.txt", "c1")],
        synced: vec![("Team", "", 10), ("Team/a.txt", "c1", 1)],
        ..arrived.clone()
    };
    let t = trace(
        &start,
        vec![
            (
                Event::Admin(AdminOp::ShareArrive {
                    path: "Team".into(),
                }),
                arrived.clone(),
            ),
            (
                sends(RequestKind::Download {
                    path: "Team/a.txt".into(),
                    entry: Some(1),
                    hash: "c1".into(),
                }),
                arrived,
            ),
            (disk_step("put in place"), synced.clone()),
            (Event::Settled, synced),
        ],
    );
    assert_eq!(check_trace(&t, &CheckConfig::plan_defaults()), Vec::new());
}

/// R15 on the device (the review's note 41): a name the engine made up
/// on the disk is reported.
#[test]
fn r15_the_engine_invents_no_name_on_the_device_either() {
    let start = synced_f();
    let renamed = World {
        disk: vec![("f (no longer shared)", "c1")],
        ..synced_f()
    };
    let t = trace(
        &start,
        vec![
            (disk_step("renamed"), renamed.clone()),
            (Event::Settled, renamed),
        ],
    );
    assert!(
        found(&t, Guarantee::I10)
            .iter()
            .any(|v| v.expected.contains("on the device")),
        "{:#?}",
        found(&t, Guarantee::I10)
    );
}

/// R53, point 7: a transient swap name on Hearth at a settled point is
/// allowed only where the device that made it lists it
/// `swap_interrupted`.
fn transient_name_at_rest(listed: bool) -> Trace {
    let name = "x (swap A, 2026-11-25 10.00.00)";
    let w = World {
        hearth: vec![(name, "c1", 1)],
        disk: vec![("x", "c1")],
        synced: vec![("x", "c1", 1)],
        listed: if listed {
            vec![
                (ListedAt::Hearth(name.into()), "swap_interrupted"),
                (ListedAt::Device("x".into()), format_pointer(name)),
            ]
        } else {
            Vec::new()
        },
        ..World::default()
    };
    trace(&w, vec![(Event::Settled, w.clone())])
}

fn format_pointer(name: &'static str) -> &'static str {
    Box::leak(format!("other_name:{name}").into_boxed_str())
}

#[test]
fn r53_a_transient_name_at_rest_must_be_listed_swap_interrupted() {
    assert!(
        found(&transient_name_at_rest(false), Guarantee::I10)
            .iter()
            .any(|v| v.expected.contains("swap_interrupted")),
        "{:#?}",
        found(&transient_name_at_rest(false), Guarantee::I10)
    );
    clean(&transient_name_at_rest(true), Guarantee::I10);
}

/// The lead's ruling MI3: a request is judged against what the device
/// held when the engine step that sent it began. Here the step wrote the
/// row `f` = c2 and sent the replace of c1 on c1's version; the snapshot
/// before the request already shows c2. With the runner's `held` (the
/// row still c1) the replace removes the synced content; without it the
/// same trace reads as removing content that was never synced.
fn replace_after_the_row_was_written(held: bool) -> Trace {
    let start = World {
        hearth: vec![("f", "c1", 1)],
        disk: vec![("f", "c2")],
        synced: vec![("f", "c2", 1)],
        ..World::default()
    };
    let replaced = World {
        hearth: vec![("f", "c2", 1)],
        kept: vec![(1, "c1")],
        ..start.clone()
    };
    let mut t = trace(
        &start,
        vec![(
            sends(write(
                WriteOp::Replace,
                "f",
                Some(1),
                Some(version("c1")),
                Some("c1"),
            )),
            replaced,
        )],
    );
    if held {
        let as_held = World {
            synced: vec![("f", "c1", 1)],
            ..start
        };
        t.steps[0].held = as_held.snapshot().devices.remove(DEVICE);
    }
    t
}

#[test]
fn mi3_a_request_is_judged_by_what_the_device_held_when_its_step_began() {
    clean(&replace_after_the_row_was_written(true), Guarantee::I3);
    one(
        &replace_after_the_row_was_written(false),
        Guarantee::I3,
        "the device's synced content for that entry",
    );
}

/// The lead's ruling on sim-crash-in-the-quiet-steps-then-a-network-change:
/// R25's "a new wait and nothing else" holds for an engine that kept
/// running since it settled. One that died (`EngineAction::Died`) starts
/// a new life, whose hello and feed are allowed; without the death the
/// same hello after a network change is reported.
fn hello_after_a_network_change(died: bool) -> Trace {
    let f = synced_f();
    let mut steps = vec![(Event::Settled, f.clone())];
    if died {
        steps.push((engine(EngineAction::Died), f.clone()));
    }
    steps.extend([
        (fault(FaultOp::NetworkChange), f.clone()),
        (sends(RequestKind::Other("hello".into())), f.clone()),
        (sends(RequestKind::Mounts), f.clone()),
        (sends(home_read()), f.clone()),
        (sends(RequestKind::Wait), f.clone()),
        (Event::Settled, f.clone()),
    ]);
    trace(&f, steps)
}

#[test]
fn r25_a_dead_engine_starts_a_new_life() {
    clean(&hello_after_a_network_change(true), Guarantee::I7);
    assert!(
        !found(&hello_after_a_network_change(false), Guarantee::I7).is_empty(),
        "a hello of a settled engine after a network change must be reported"
    );
}

/// The lead's ruling MR27 (races/upload-rename-12-then-scan): an upload
/// read `big.bin`, the person renamed it to `big.bin r55` meanwhile, and
/// the engine records the row at the place it sent before it sends the
/// move. The device's file held the content, followed through the
/// person's own rename; a row of a content the file never held is still
/// reported.
fn row_at_the_sent_place(content: &'static str) -> Trace {
    let start = World {
        disk: vec![("big.bin", "c1")],
        ..World::default()
    };
    let renamed = World {
        disk: vec![("big.bin r55", "c1")],
        ..start.clone()
    };
    let made = World {
        hearth: vec![("big.bin", "c1", 5)],
        ..renamed.clone()
    };
    let recorded = World {
        synced: vec![("big.bin", content, 5)],
        ..made.clone()
    };
    trace(
        &start,
        vec![
            (
                Event::Person {
                    side: Side::Device(DEVICE.into()),
                    act: Act::Rename {
                        from: "big.bin".into(),
                        to: "big.bin r55".into(),
                    },
                    applied: true,
                },
                renamed.clone(),
            ),
            (sends(upload("big.bin", "c1")), renamed),
            (
                sends(write(
                    WriteOp::CreateFile,
                    "big.bin",
                    None,
                    Some(Condition::Absent),
                    None,
                )),
                made,
            ),
            (commit(), recorded),
        ],
    )
}

#[test]
fn mr27_a_row_is_judged_by_the_file_followed_through_the_persons_renames() {
    clean(&row_at_the_sent_place("c1"), Guarantee::I3);
    one(&row_at_the_sent_place("c9"), Guarantee::I3, "both had it");
}

/// The sequel to MR27 (races/upload-edit-12, upload-delete-12): the upload
/// read `big.bin` with c28, the person then edited (or deleted) it, and
/// Hearth confirmed c28. The row takes c28: the item held it in the
/// window from the read to the record. A content it never held there is
/// still reported.
fn row_after_a_later_change(delete: bool, content: &'static str) -> Trace {
    let start = World {
        disk: vec![("big.bin", "c28")],
        ..World::default()
    };
    let changed = World {
        disk: if delete {
            vec![]
        } else {
            vec![("big.bin", "c90")]
        },
        ..start.clone()
    };
    let made = World {
        hearth: vec![("big.bin", "c28", 5)],
        ..changed.clone()
    };
    let recorded = World {
        synced: vec![("big.bin", content, 5)],
        ..made.clone()
    };
    let act = if delete {
        Act::Delete {
            path: "big.bin".into(),
        }
    } else {
        Act::Edit {
            path: "big.bin".into(),
            content: "c90".into(),
        }
    };
    trace(
        &start,
        vec![
            (sends(upload("big.bin", "c28")), start.clone()),
            (
                Event::Person {
                    side: Side::Device(DEVICE.into()),
                    act,
                    applied: true,
                },
                changed,
            ),
            (
                sends(write(
                    WriteOp::CreateFile,
                    "big.bin",
                    None,
                    Some(Condition::Absent),
                    None,
                )),
                made,
            ),
            (commit(), recorded),
        ],
    )
}

#[test]
fn mr27_a_row_takes_what_the_item_held_from_the_read_to_the_record() {
    clean(&row_after_a_later_change(false, "c28"), Guarantee::I3);
    clean(&row_after_a_later_change(true, "c28"), Guarantee::I3);
    one(
        &row_after_a_later_change(false, "c77"),
        Guarantee::I3,
        "both had it",
    );
    one(
        &row_after_a_later_change(true, "c77"),
        Guarantee::I3,
        "both had it",
    );
}

/// The lead's ruling MQ9 (the simulator's quick 23): after a lost
/// database, a non-empty orphan of the engine's temporary place goes to
/// `recovered/` and is listed, even when its bytes were never saved (a
/// download in progress). Without a lost database such a listing is
/// still untrue (E29's case).
fn stub_recovered(lost: bool) -> Trace {
    let start = synced_f();
    let kept = World {
        recovered: vec!["c9"],
        listed: vec![(ListedAt::Recovered("c9".into()), "recovered")],
        ..synced_f()
    };
    let mut steps = Vec::new();
    if lost {
        steps.push((fault(FaultOp::DbDeleted), start.clone()));
    }
    steps.push((disk_step("recovered"), kept.clone()));
    steps.push((Event::Settled, kept));
    trace(&start, steps)
}

#[test]
fn mq9_after_a_lost_database_any_orphan_may_be_listed_recovered() {
    clean(&stub_recovered(true), Guarantee::I10);
    assert!(
        !found(&stub_recovered(false), Guarantee::I10).is_empty(),
        "a recovered listing without a lost database must be reported"
    );
}

/// The lead's ruling MQ10 (the simulator's E32): after a restore a
/// device compares without a base and sends every content of its disk
/// that differs from Hearth's as a conflict copy. Here the person
/// replaced c9 by c10 before the restore; after it the device's disk
/// holds c9 again (a download put in place late) and sends it up as a
/// conflict copy: allowed. `holds_c9` false: the device sends a c9 it
/// no longer holds, which stays a finding.
fn restored_then_copied(holds_c9: bool) -> Trace {
    const COPY: &str = "f (conflict A, 2026-11-25 15.03.38)";
    let start = World {
        hearth: vec![("f", "c9", 1)],
        disk: vec![("f", "c9")],
        synced: vec![("f", "c9", 1)],
        ..World::default()
    };
    let edited = World {
        disk: vec![("f", "c10")],
        ..start.clone()
    };
    let restored = World {
        hearth: vec![("f", "c4", 1)],
        ..edited.clone()
    };
    let landed = World {
        disk: if holds_c9 {
            vec![("f", "c10"), ("g", "c9")]
        } else {
            vec![("f", "c10")]
        },
        ..restored.clone()
    };
    let copied = World {
        hearth: vec![("f", "c4", 1), (COPY, "c9", 2)],
        ..landed.clone()
    };
    trace(
        &start,
        vec![
            (device_edit("f", "c10"), edited),
            (Event::Admin(AdminOp::Restore), restored),
            (disk_step("put in place"), landed),
            (
                sends(write(WriteOp::CreateFile, COPY, None, None, None)),
                copied.clone(),
            ),
            (Event::Settled, copied),
        ],
    )
}

#[test]
fn mq10_after_a_restore_a_content_the_disk_holds_goes_up_as_a_conflict_copy() {
    let about_c9 = |t: &Trace| {
        found(t, Guarantee::I7)
            .into_iter()
            .filter(|v| v.expected.contains("content c9 gone"))
            .count()
    };
    assert_eq!(about_c9(&restored_then_copied(true)), 0);
    assert_eq!(about_c9(&restored_then_copied(false)), 1);
}

/// The review's finding 17: a restore while a root is away still counts
/// what that disk holds. The person edits `f` to c2 offline, the root
/// vanishes, Hearth is restored, the root comes back; a run that then
/// loses c2 is reported by I1 at the settled point (before the fix, the
/// restore counted the absent root's empty tree, and c2 was live
/// nowhere; the per-step rule alone saw the loss).
#[test]
fn finding_17_a_restore_while_a_root_is_away_counts_what_that_disk_holds() {
    let start = synced_f();
    let edited = World {
        disk: vec![("f", "c2")],
        ..synced_f()
    };
    let away = World {
        disk: Vec::new(),
        root: RootState::Missing,
        ..edited.clone()
    };
    let lost = synced_f();
    let t = trace(
        &start,
        vec![
            (device_edit("f", "c2"), edited.clone()),
            (
                Event::Fault {
                    device: DEVICE.into(),
                    fault: FaultOp::RootVanish,
                },
                away.clone(),
            ),
            (Event::Admin(AdminOp::Restore), away),
            (
                Event::Fault {
                    device: DEVICE.into(),
                    fault: FaultOp::RootBack,
                },
                edited,
            ),
            (disk_step("put Hearth's f in place"), lost.clone()),
            (Event::Settled, lost),
        ],
    );
    assert!(
        found(&t, Guarantee::I1)
            .iter()
            .any(|v| v.expected.contains("content c2, which no person")),
        "{:#?}",
        found(&t, Guarantee::I1)
    );
}

/// The lead's ruling on seed 14383 (R8 by what the engine observed): the
/// person deletes `d/f` and then `d` while Hearth moves `f` out of `d`.
/// With no observation of the engine between the two deletes, the engine
/// sees the file gone with its folder, and R8 keeps it at Hearth's new
/// place: no finding. With one between them, it saw the folder there
/// without the file, so the file's delete is its own (cell D), and the
/// file staying on Hearth is a finding.
fn deleted_alone_then_with_folder(observed_between: bool) -> Trace {
    let device_delete = |path: &str| Event::Person {
        side: Side::Device(DEVICE.into()),
        act: Act::Delete { path: path.into() },
        applied: true,
    };
    let start = World {
        hearth: vec![("d", "", 2), ("d/f", "c1", 1)],
        disk: vec![("d", ""), ("d/f", "c1")],
        synced: vec![("d", "", 2), ("d/f", "c1", 1)],
        ..World::default()
    };
    let file_gone = World {
        disk: vec![("d", "")],
        ..start.clone()
    };
    let folder_gone = World {
        disk: Vec::new(),
        ..start.clone()
    };
    let moved = World {
        hearth: vec![("d", "", 2), ("g", "c1", 1)],
        ..folder_gone.clone()
    };
    let end = World {
        hearth: vec![("g", "c1", 1)],
        disk: vec![("g", "c1")],
        synced: vec![("g", "c1", 1)],
        ..World::default()
    };
    let mut steps = vec![(device_delete("d/f"), file_gone.clone())];
    if observed_between {
        steps.push((commit(), file_gone));
    }
    steps.extend([
        (device_delete("d"), folder_gone),
        (
            web(Act::Rename {
                from: "d/f".into(),
                to: "g".into(),
            }),
            moved,
        ),
        (disk_step("synced"), end.clone()),
        (Event::Settled, end),
    ]);
    trace(&start, steps)
}

#[test]
fn r8_is_judged_by_what_the_engine_observed() {
    let about_c1 = |t: &Trace| {
        found(t, Guarantee::I7)
            .into_iter()
            .filter(|v| v.expected.contains("content c1 gone"))
            .count()
    };
    assert_eq!(about_c1(&deleted_alone_then_with_folder(false)), 0);
    assert_eq!(about_c1(&deleted_alone_then_with_folder(true)), 1);
}

/// A replace of `f` (entry 1, `c1` to `c2`) carrying `epochs`.
fn replace_on(epochs: Option<&[&str]>) -> RequestKind {
    RequestKind::Write(Write {
        op: WriteOp::Replace,
        path: "f".into(),
        entry: Some(1),
        condition: Some(version("c1")),
        before: Some("c1".into()),
        epochs: epochs.map(|e| e.iter().map(|x| (*x).to_string()).collect()),
    })
}

/// Contract (l), sync-api 8.1: a write carried out names the present
/// epoch of its storage; one refused 412 `epoch` missed it and changed
/// nothing; after it the device writes nothing on that past again; a
/// device that sent the header once is not carried out without it.
#[test]
fn l_the_epoch_on_every_write() {
    let start = World {
        hearth: vec![("f", "c1", 1)],
        disk: vec![("f", "c2")],
        synced: vec![("f", "c1", 1)],
        epoch: "e1",
        ..World::default()
    };
    let replaced = World {
        hearth: vec![("f", "c2", 1)],
        kept: vec![(1, "c1")],
        synced: vec![("f", "c2", 1)],
        ..start.clone()
    };
    let refused = Outcome::Refused(412, "epoch".into());
    // Kept: the present epoch, carried out; a stale one, refused.
    clean(
        &trace(
            &start,
            vec![(sends(replace_on(Some(&["e1"]))), replaced.clone())],
        ),
        Guarantee::I3,
    );
    clean(
        &trace(
            &start,
            vec![(
                sends_with(replace_on(Some(&["e0"])), refused.clone()),
                start.clone(),
            )],
        ),
        Guarantee::I3,
    );
    // Broken: a stale epoch carried out (E30).
    one(
        &trace(
            &start,
            vec![(sends(replace_on(Some(&["e0"]))), replaced.clone())],
        ),
        Guarantee::I3,
        "a write planned in a past a restore took away refused 412",
    );
    // Broken: a refusal for an epoch that is present.
    one(
        &trace(
            &start,
            vec![(
                sends_with(replace_on(Some(&["e1"])), refused.clone()),
                start.clone(),
            )],
        ),
        Guarantee::I3,
        "412 `epoch` only for a write that names an epoch that is not",
    );
    // Broken: the refused write changed what Hearth kept.
    let kept_anyway = World {
        kept: vec![(1, "c1")],
        ..start.clone()
    };
    one(
        &trace(
            &start,
            vec![(sends_with(replace_on(Some(&["e0"])), refused), kept_anyway)],
        ),
        Guarantee::I3,
        "only by a write Hearth carried out",
    );
    // Sent again on that past after the refusal was heard: the test
    // `seed_31477_requests_sent_together_each_meet_the_epoch_alone`.
    // Broken: the header left out after it was sent once, carried out.
    one(
        &trace(
            &start,
            vec![
                (
                    sends_with(
                        replace_on(Some(&["e0"])),
                        Outcome::Refused(412, "epoch".into()),
                    ),
                    start.clone(),
                ),
                (sends(replace_on(None)), replaced),
            ],
        ),
        Guarantee::I3,
        "refused 428 without it",
    );
}

/// A create of `path` (no entry yet) on the epochs `epochs`, as the
/// simulator's seed 31477 sends two of them together.
fn create_on(path: &str, epochs: &[&str]) -> RequestKind {
    RequestKind::Write(Write {
        op: WriteOp::CreateFile,
        path: path.into(),
        entry: None,
        condition: Some(Condition::Absent),
        before: None,
        epochs: Some(epochs.iter().map(|x| (*x).to_string()).collect()),
    })
}

/// Sync-api 8.1, requests under way together (the simulator's seed
/// 31477): "each meet the epoch alone ... The client's duty above begins
/// at the first such refusal it hears: a request it had already sent with
/// the old epoch is no breach, and its own 412 `epoch` is one more of the
/// same refusal." Two creates of one engine step on the past a restore
/// took away, both refused; the engine takes the refusals in at the end
/// of the step (its base dropped). Kept: the second refusal, also where
/// the step wrote a row between the two (the second then carries the
/// step's start, `Step::held`). Broken: a create of a later engine step
/// on that past.
#[test]
fn seed_31477_requests_sent_together_each_meet_the_epoch_alone() {
    let start = World {
        hearth: vec![("d", "", 1)],
        disk: vec![("d", ""), ("d/a", "c1"), ("d/b", "c2")],
        synced: vec![("d", "", 1)],
        epoch: "e1",
        ..World::default()
    };
    let took_it_in = World {
        synced: vec![],
        ..start.clone()
    };
    let refused = || Outcome::Refused(412, "epoch".into());
    let together = vec![
        (
            sends_with(create_on("d/a", &["e0"]), refused()),
            start.clone(),
        ),
        (
            sends_with(create_on("d/b", &["e0"]), refused()),
            took_it_in.clone(),
        ),
    ];
    clean(&trace(&start, together.clone()), Guarantee::I3);

    // The same step committed between its two requests (its base
    // dropped): the runner gives the second request the step's start,
    // and it is judged as sent with the first. Without that start it
    // reads as a later step's.
    let mut between = trace(
        &start,
        vec![
            (
                sends_with(create_on("d/a", &["e0"]), refused()),
                start.clone(),
            ),
            (commit(), took_it_in.clone()),
            (
                sends_with(create_on("d/b", &["e0"]), refused()),
                took_it_in.clone(),
            ),
        ],
    );
    one(
        &between,
        Guarantee::I3,
        "no write on the past it was refused for",
    );
    between.steps[2].held = start.snapshot().devices.remove(DEVICE);
    clean(&between, Guarantee::I3);

    let mut later = together;
    later.push((sends_with(create_on("d/c", &["e0"]), refused()), took_it_in));
    one(
        &trace(&start, later),
        Guarantee::I3,
        "no write on the past it was refused for",
    );
}

/// Sync-api 9.5: "If the entry is already at `parent` under `name`, the
/// answer is 200 with the entry as it is and nothing changes ...,
/// whatever the conditions say" (the simulator's seed 31523: a move of
/// entry 108, already at `d1/F8.TXT`, conditioned on `c5` while Hearth
/// holds `c16`). Kept: that move, carried out, nothing changed. Broken:
/// the same move without the condition its kind requires (8.1, 428), and
/// one that changed what Hearth keeps.
#[test]
fn seed_31523_a_move_already_in_place_is_answered_whatever_its_condition() {
    let start = World {
        hearth: vec![("d1", "", 101), ("d1/F8.TXT", "c16", 108)],
        disk: vec![("d1", ""), ("d1/F8.TXT", "c5")],
        synced: vec![("d1", "", 101), ("d1/F8.TXT", "c5", 108)],
        ..World::default()
    };
    let in_place = |condition| {
        sends(write(
            WriteOp::Move("d1/F8.TXT".into()),
            "d1/F8.TXT",
            Some(108),
            condition,
            Some("c16"),
        ))
    };
    clean(
        &trace(&start, vec![(in_place(Some(version("c5"))), start.clone())]),
        Guarantee::I3,
    );
    one(
        &trace(&start, vec![(in_place(None), start.clone())]),
        Guarantee::I3,
        "a file's move to carry a version condition, even where it is in place",
    );
    let kept_anyway = World {
        kept: vec![(108, "c16")],
        ..start.clone()
    };
    one(
        &trace(&start, vec![(in_place(Some(version("c5"))), kept_anyway)]),
        Guarantee::I3,
        "a move of an entry already in place to change nothing",
    );
}

/// The simulator's E33 (the lead's rule for the model): a folder a device
/// deletes on Hearth is one its person deleted. An empty folder has no
/// content for the other checks to miss, so it is judged by its entry.
/// Broken: the folder `e` was lost to a power cut (the root vanished and
/// came back without it) and the engine deleted it on Hearth. Kept: the
/// person deleted it.
#[test]
fn e33_a_folder_deleted_on_hearth_is_one_its_person_deleted() {
    let start = World {
        hearth: vec![("e", "", 5)],
        disk: vec![("e", "")],
        synced: vec![("e", "", 5)],
        ..World::default()
    };
    let lost = World {
        disk: vec![],
        ..start.clone()
    };
    let deleted = World {
        hearth: vec![],
        disk: vec![],
        synced: vec![],
        ..start.clone()
    };
    let delete_e = || {
        sends(write(
            WriteOp::DeleteFolder,
            "e",
            Some(5),
            Some(Condition::UnchangedSince),
            None,
        ))
    };
    one(
        &trace(
            &start,
            vec![
                (fault(FaultOp::RootVanish), start.clone()),
                (fault(FaultOp::RootBack), lost),
                (delete_e(), deleted.clone()),
            ],
        ),
        Guarantee::I1,
        "one its person deleted",
    );
    let person_deletes = Event::Person {
        side: Side::Device(DEVICE.into()),
        act: Act::Delete { path: "e".into() },
        applied: true,
    };
    let after_act = World {
        disk: vec![],
        ..start.clone()
    };
    clean(
        &trace(
            &start,
            vec![(person_deletes, after_act), (delete_e(), deleted)],
        ),
        Guarantee::I1,
    );
}

/// The lead's ruling MQ11: Hearth finds a restore made by hand only at a
/// later request and renews the epochs there; a runner records that as
/// `admin restore-found`. An epoch may change there and at `admin
/// restore`; anywhere else (an engine step, a web act) it is a finding.
#[test]
fn mq11_an_epoch_changes_only_at_a_restore_or_where_hearth_found_one() {
    let start = World {
        hearth: vec![("f", "c1", 1)],
        disk: vec![("f", "c1")],
        synced: vec![("f", "c1", 1)],
        epoch: "e1",
        ..World::default()
    };
    let renewed = World {
        epoch: "e2",
        ..start.clone()
    };
    let at = |event: Event| trace(&start, vec![(event, renewed.clone())]);
    clean(&at(Event::Admin(AdminOp::RestoreFound)), Guarantee::I3);
    clean(&at(Event::Admin(AdminOp::Restore)), Guarantee::I3);
    one(&at(commit()), Guarantee::I3, "renewed only by a restore");
    one(
        &at(web_edit("f", "c1")),
        Guarantee::I3,
        "renewed only by a restore",
    );
}

/// Fifty-five deletes sent by one run, with Hearth's clock moving on by
/// `gap` seconds before the 51st; `skew`: a skew fault of the device's
/// wall clock inside the gap; `on_gap`: the device's own elapsed time
/// (`on_time`) given in the trace, moving on by that many seconds across
/// the gap (less than `gap` where the machine was off for the rest).
fn deletes_across_a_gap(gap: i64, skew: bool, on_gap: Option<i64>) -> Trace {
    let base = deletes_on_hearth(55, 0, false, None);
    let mut t = base.clone();
    t.steps.clear();
    let mut deletes = 0;
    let mut shift = 0;
    let mut on_shift = 0;
    for step in &base.steps {
        let mut step = step.clone();
        if carried_write(&step.event).is_some() {
            deletes += 1;
            if deletes == 51 {
                shift = gap * 1_000_000;
                on_shift = on_gap.unwrap_or(gap) * 1_000_000;
                if skew {
                    let mut at = t.steps.last().map_or(t.start.clone(), |s| s.after.clone());
                    at.time += shift;
                    t.steps.push(Step::new(
                        Event::Fault {
                            device: DEVICE.into(),
                            fault: FaultOp::Skew(86_400 * 400),
                        },
                        at,
                    ));
                }
            }
        }
        step.after.time += shift;
        if on_gap.is_some()
            && let Some(d) = step.after.devices.get_mut(DEVICE)
        {
            d.on_time = Some(on_shift);
        }
        t.steps.push(step);
    }
    if on_gap.is_some()
        && let Some(d) = t.start.devices.get_mut(DEVICE)
    {
        d.on_time = Some(0);
    }
    t
}

/// R1, Maintainer's option (b) as the lead ruled it: a count also ends after
/// at least 86,400 s of the device's elapsed time with no counted change
/// in that mount and side. Exactly a day ends it; a second less does not.
#[test]
fn r1b_a_quiet_day_ends_the_count_and_a_second_less_does_not() {
    clean(
        &deletes_across_a_gap(86_400, false, None),
        Guarantee::MassChange,
    );
    one(
        &deletes_across_a_gap(86_399, false, None),
        Guarantee::MassChange,
        "a pause before",
    );
}

/// R1 (b): a skew of the device's wall clock inside the gap changes
/// nothing: it never ends a count, and it does not keep a quiet day from
/// ending one.
#[test]
fn r1b_a_skew_inside_the_gap_changes_nothing() {
    one(
        &deletes_across_a_gap(86_399, true, None),
        Guarantee::MassChange,
        "a pause before",
    );
    one(
        &deletes_across_a_gap(0, true, None),
        Guarantee::MassChange,
        "a pause before",
    );
    clean(
        &deletes_across_a_gap(86_400, true, None),
        Guarantee::MassChange,
    );
}

/// R1 (b): a reboot inside the gap leaves out the time the device was
/// off. Hearth's clock moves on by 90,000 s, the device was on for 50,000
/// of them: no quiet day, the 51st delete is a finding; on for 86,400 of
/// them, the count ended.
#[test]
fn r1b_a_reboot_inside_the_gap_leaves_out_the_time_the_device_was_off() {
    one(
        &deletes_across_a_gap(90_000, false, Some(50_000)),
        Guarantee::MassChange,
        "a pause before",
    );
    clean(
        &deletes_across_a_gap(90_000, false, Some(86_400)),
        Guarantee::MassChange,
    );
}

/// R1, the quiet day (sync.md 3.17): "A pause already asking never runs
/// out, even across a restart." Fifty deletes, a pause before the 51st,
/// and the person confirms two days later: the five deletes it lets go
/// answer a pause that was due, and the quiet while it asked ends no
/// count.
#[test]
fn r1b_a_pause_already_asking_never_runs_out() {
    let mut t = deletes_on_hearth(55, 0, false, Some(50));
    let confirm = t
        .steps
        .iter()
        .position(|s| matches!(s.event, Event::Confirm { .. }))
        .expect("a confirmation");
    for step in &mut t.steps[confirm..] {
        step.after.time += 2 * QUIET_DAY_US;
    }
    let end = t.steps.last().map_or_default(|s| s.after.clone());
    t.steps.push(Step::new(Event::Settled, end));
    clean(&t, Guarantee::MassChange);
}

/// A person's act on the test device, carried out.
fn person(act: Act) -> Event {
    Event::Person {
        side: Side::Device(DEVICE.into()),
        act,
        applied: true,
    }
}

/// Sync.md 3.4 rule 3 as changed for E36 (Hearth main 517c4d97): where
/// the system gives a folder's birth time, the same file id with an
/// unchanged birth time is the same folder wherever its children went.
/// The person turns `A/B` into `B/A`: `A` keeps its identity, so its
/// device moves it on Hearth. Kept: both folders moved by id. Broken: `A`
/// deleted on Hearth and made again inside `B`, as the old known-child
/// test would have it (no child of `A` is still inside it); its person
/// deleted nothing.
#[test]
fn e36_a_b_into_b_a_keeps_a_where_birth_times_exist() {
    let start = World {
        hearth: vec![("A", "", 5), ("A/B", "", 6)],
        disk: vec![("A", ""), ("A/B", "")],
        synced: vec![("A", "", 5), ("A/B", "", 6)],
        ..World::default()
    };
    let b_out = World {
        disk: vec![("A", ""), ("B", "")],
        ..start.clone()
    };
    let turned = World {
        disk: vec![("B", ""), ("B/A", "")],
        ..start.clone()
    };
    let rename = |from: &str, to: &str| {
        person(Act::Rename {
            from: from.into(),
            to: to.into(),
        })
    };
    let acts = vec![
        (rename("A/B", "B"), b_out),
        (rename("A", "B/A"), turned.clone()),
    ];
    let b_out_on_hearth = World {
        hearth: vec![("A", "", 5), ("B", "", 6)],
        ..turned.clone()
    };
    let both_moved = World {
        hearth: vec![("B", "", 6), ("B/A", "", 5)],
        ..turned.clone()
    };
    let send_b_out = sends(write(
        WriteOp::Move("B".into()),
        "A/B",
        Some(6),
        Some(Condition::Seq),
        None,
    ));
    let mut kept = acts.clone();
    kept.push((send_b_out.clone(), b_out_on_hearth.clone()));
    kept.push((
        sends(write(
            WriteOp::Move("B/A".into()),
            "A",
            Some(5),
            Some(Condition::Seq),
            None,
        )),
        both_moved,
    ));
    clean(&trace(&start, kept), Guarantee::I1);
    let mut broken = acts;
    broken.push((send_b_out, b_out_on_hearth));
    broken.push((
        sends(write(
            WriteOp::DeleteFolder,
            "A",
            Some(5),
            Some(Condition::UnchangedSince),
            None,
        )),
        World {
            hearth: vec![("B", "", 6)],
            ..turned.clone()
        },
    ));
    broken.push((
        sends(write(
            WriteOp::Mkdir,
            "B/A",
            None,
            Some(Condition::Absent),
            None,
        )),
        World {
            hearth: vec![("B", "", 6), ("B/A", "", 7)],
            ..turned
        },
    ));
    one(
        &trace(&start, broken),
        Guarantee::I1,
        "one its person deleted",
    );
}

/// Sync.md 3.4 rule 3 (E36): "A reused inode has a new birth time and
/// stays delete plus create." The person deletes folder `A` and makes
/// `C`, which the system may give `A`'s old file id. Kept: `A` deleted on
/// Hearth and `C` made there. Broken: `A`'s entry moved to `C`, which
/// would hand the deleted folder's shares to a folder nobody shared.
#[test]
fn e36_a_reused_file_id_with_a_new_birth_time_is_a_delete_plus_create() {
    let start = World {
        hearth: vec![("A", "", 5)],
        disk: vec![("A", "")],
        synced: vec![("A", "", 5)],
        ..World::default()
    };
    let deleted = World {
        disk: vec![],
        ..start.clone()
    };
    let made = World {
        disk: vec![("C", "")],
        ..start.clone()
    };
    let acts = vec![
        (person(Act::Delete { path: "A".into() }), deleted),
        (person(Act::Mkdir { path: "C".into() }), made.clone()),
    ];
    let mut kept = acts.clone();
    kept.push((
        sends(write(
            WriteOp::DeleteFolder,
            "A",
            Some(5),
            Some(Condition::UnchangedSince),
            None,
        )),
        World {
            hearth: vec![],
            synced: vec![],
            ..made.clone()
        },
    ));
    kept.push((
        sends(write(
            WriteOp::Mkdir,
            "C",
            None,
            Some(Condition::Absent),
            None,
        )),
        World {
            hearth: vec![("C", "", 8)],
            synced: vec![],
            ..made.clone()
        },
    ));
    clean(&trace(&start, kept), Guarantee::I1);
    let mut broken = acts;
    broken.push((
        sends(write(
            WriteOp::Move("C".into()),
            "A",
            Some(5),
            Some(Condition::Seq),
            None,
        )),
        World {
            hearth: vec![("C", "", 5)],
            ..made
        },
    ));
    one(
        &trace(&start, broken),
        Guarantee::I1,
        "stays deleted on Hearth",
    );
}

/// Contract (m), sync-api 8.1 and 18.7's C1-unnamed (the simulator's E37):
/// "412 `epoch` is answered only when an epoch the request named is not
/// that storage's present epoch. A storage the write touches whose epoch
/// it did not name ... is judged by the write's ordinary conditions
/// only." A move from home into `Team`, another storage, naming home's
/// present epoch alone: carried out breaks only plan 4.3's "carrying
/// both mounts' epochs", refused 412 `epoch` is a
/// finding. Naming a stale epoch beside home's: refused 412 `epoch` is
/// kept, carried out is a finding.
#[test]
fn m_412_epoch_only_for_a_stale_epoch_the_write_named() {
    let start = World {
        hearth: vec![("Team", "", 9), ("f", "c1", 1)],
        disk: vec![("Team", ""), ("f", "c1")],
        synced: vec![("Team", "", 9), ("f", "c1", 1)],
        team: Some((true, true)),
        epoch: "e1",
        team_epoch: Some("t1"),
        ..World::default()
    };
    let moved = World {
        hearth: vec![("Team", "", 9), ("Team/f", "c1", 1)],
        disk: vec![("Team", ""), ("Team/f", "c1")],
        synced: vec![("Team", "", 9), ("Team/f", "c1", 1)],
        ..start.clone()
    };
    let move_naming = |epochs: &[&str]| {
        RequestKind::Write(Write {
            op: WriteOp::Move("Team/f".into()),
            path: "f".into(),
            entry: Some(1),
            condition: Some(version("c1")),
            before: Some("c1".into()),
            epochs: Some(epochs.iter().map(|e| (*e).to_string()).collect()),
        })
    };
    let refused = || Outcome::Refused(412, "epoch".into());
    let only_home = || move_naming(&["e1"]);
    // (With Team's present epoch too, so that plan 4.3's "both mounts'
    // epochs" holds and only the stale one is judged.)
    let with_stale = || move_naming(&["e1", "t1", "t0"]);
    // Carried out, it breaks no rule of the contract's (m); but plan 4.3
    // (Hearth main 79c1a8ac) asks the engine to name both mounts' epochs,
    // and that is its one finding.
    one(
        &trace(&start, vec![(sends(only_home()), moved.clone())]),
        Guarantee::I3,
        "carries both mounts' epochs",
    );
    clean(
        &trace(
            &start,
            vec![(sends_with(with_stale(), refused()), start.clone())],
        ),
        Guarantee::I3,
    );
    one(
        &trace(
            &start,
            vec![(sends_with(only_home(), refused()), start.clone())],
        ),
        Guarantee::I3,
        "a storage touched but not named",
    );
    one(
        &trace(&start, vec![(sends(with_stale()), moved)]),
        Guarantee::I3,
        "a write planned in a past a restore took away",
    );
}

/// Contract change (m), ruled 2026-12-22 (seeds 20701 and 217183): the web
/// moved an entry into a share; a device that still holds it as synced in
/// home renames it in home, naming home's epoch alone, and Hearth makes the
/// move. Its plan never read the share. A device that holds it as synced in
/// the share did read it, and is to name both.
#[test]
fn m_a_move_planned_inside_home_names_home_alone_wherever_the_entry_went() {
    for synced_in_the_share in [false, true] {
        let start = World {
            hearth: vec![("Team", "", 9), ("Team/f", "c1", 1)],
            disk: vec![("Team", ""), ("g", "c1")],
            synced: vec![
                ("Team", "", 9),
                (if synced_in_the_share { "Team/f" } else { "f" }, "c1", 1),
            ],
            team: Some((true, true)),
            epoch: "e1",
            team_epoch: Some("t1"),
            ..World::default()
        };
        let moved = World {
            hearth: vec![("Team", "", 9), ("g", "c1", 1)],
            synced: vec![("Team", "", 9), ("g", "c1", 1)],
            ..start.clone()
        };
        let sent = RequestKind::Write(Write {
            op: WriteOp::Move("g".into()),
            path: "Team/f".into(),
            entry: Some(1),
            condition: Some(version("c1")),
            before: Some("c1".into()),
            epochs: Some(["e1".to_string()].into()),
        });
        let t = trace(&start, vec![(sends(sent), moved)]);
        if synced_in_the_share {
            one(&t, Guarantee::I3, "carries both mounts' epochs");
        } else {
            clean(&t, Guarantee::I3);
        }
    }
}

/// The review of 2026-11-28, finding 8: only the answer to a mass-change
/// pause approves a plan of deletes and overwrites. The same sixty
/// deletes after a confirmed root pause (R5) are unasked.
#[test]
fn r1_a_confirmed_root_pause_approves_no_mass_change() {
    let mut t = deletes_on_hearth(60, 0, false, Some(0));
    for step in &mut t.steps {
        if let Some(d) = step.after.devices.get_mut(DEVICE)
            && d.paused.as_deref() == Some("mass_change")
        {
            d.paused = Some("root".into());
        }
    }
    one(&t, Guarantee::MassChange, "a pause before");
}

/// Plan 4.3 (Hearth main 79c1a8ac), the review of 2026-11-28, finding 13:
/// inside the primary store a move between mounts is one move by id with
/// both mounts' epochs; to or from external storage (by the contract's
/// kind alone) it is a copy and a delete.
// Four short traces of one rule, each beside the case it shows.
#[allow(clippy::too_many_lines)]
#[test]
fn plan_4_3_a_move_between_mounts() {
    let start = World {
        hearth: vec![("Team", "", 9), ("f", "c1", 1)],
        disk: vec![("Team", ""), ("f", "c1")],
        synced: vec![("Team", "", 9), ("f", "c1", 1)],
        team: Some((true, true)),
        epoch: "e1",
        team_epoch: Some("t1"),
        ..World::default()
    };
    let moved = World {
        hearth: vec![("Team", "", 9), ("Team/f", "c1", 1)],
        disk: vec![("Team", ""), ("Team/f", "c1")],
        synced: vec![("Team", "", 9), ("Team/f", "c1", 1)],
        ..start.clone()
    };
    let move_by_id = RequestKind::Write(Write {
        op: WriteOp::Move("Team/f".into()),
        path: "f".into(),
        entry: Some(1),
        condition: Some(version("c1")),
        before: Some("c1".into()),
        epochs: Some(["e1".to_string(), "t1".to_string()].into()),
    });
    // Both epochs, between two mounts of the primary store: right.
    clean(
        &trace(&start, vec![(sends(move_by_id.clone()), moved.clone())]),
        Guarantee::I3,
    );
    // The person's move made a copy and a delete instead: the new file
    // goes up in Team, and the entry is deleted at home. A finding.
    let person_moved = World {
        disk: vec![("Team", ""), ("Team/f", "c1")],
        ..start.clone()
    };
    let uploaded = World {
        hearth: vec![("Team", "", 9), ("f", "c1", 1), ("Team/f", "c1", 2)],
        synced: vec![("Team", "", 9), ("f", "c1", 1), ("Team/f", "c1", 2)],
        ..person_moved.clone()
    };
    let deleted = World {
        hearth: vec![("Team", "", 9), ("Team/f", "c1", 2)],
        synced: vec![("Team", "", 9), ("Team/f", "c1", 2)],
        ..person_moved.clone()
    };
    one(
        &trace(
            &start,
            vec![
                (
                    Event::Person {
                        side: Side::Device(DEVICE.into()),
                        act: Act::Rename {
                            from: "f".into(),
                            to: "Team/f".into(),
                        },
                        applied: true,
                    },
                    person_moved,
                ),
                (
                    sends(RequestKind::Write(Write {
                        op: WriteOp::CreateFile,
                        path: "Team/f".into(),
                        entry: None,
                        condition: Some(Condition::Absent),
                        before: None,
                        epochs: Some(["t1".to_string()].into()),
                    })),
                    uploaded,
                ),
                (
                    sends(RequestKind::Write(Write {
                        op: WriteOp::DeleteFile,
                        path: "f".into(),
                        entry: Some(1),
                        condition: Some(version("c1")),
                        before: Some("c1".into()),
                        epochs: Some(["e1".to_string()].into()),
                    })),
                    deleted,
                ),
            ],
        ),
        Guarantee::I3,
        "keeps its id, shares and versions",
    );
    // The same move by id into a mount of kind `external`: a finding.
    let external = |w: &World| World {
        team_kind: Some("external"),
        ..w.clone()
    };
    one(
        &trace(
            &external(&start),
            vec![(sends(move_by_id), external(&moved))],
        ),
        Guarantee::I3,
        "a copy and a delete",
    );
    // A mount without trash and versions is no external storage by that
    // (the lead: only the contract's kind says so): the move by id with
    // both epochs stays right.
    let bare = |w: &World| World {
        team: Some((false, false)),
        ..w.clone()
    };
    clean(
        &trace(
            &bare(&start),
            vec![(
                sends(RequestKind::Write(Write {
                    op: WriteOp::Move("Team/f".into()),
                    path: "f".into(),
                    entry: Some(1),
                    condition: Some(version("c1")),
                    before: Some("c1".into()),
                    epochs: Some(["e1".to_string(), "t1".to_string()].into()),
                })),
                bare(&moved),
            )],
        ),
        Guarantee::I3,
    );
}

/// The simulator's quick seed 131: I11's record of an answered upload
/// ended at a restore. Lap's upload of `c1` to `f` was answered; Hearth is
/// restored, and another device put `c1` at `f` again; Lap, resyncing
/// without history (R22), sends it once more. That is no transfer redone;
/// without the restore between, it is.
#[test]
fn i11_a_restore_ends_the_record_of_answered_transfers() {
    let w = synced_f();
    let put = || sends(upload("f", "c1"));
    let restored = trace(
        &w,
        vec![
            (put(), w.clone()),
            (Event::Admin(AdminOp::Restore), w.clone()),
            (put(), w.clone()),
        ],
    );
    clean(&restored, Guarantee::I11);
    let t = trace(&w, vec![(put(), w.clone()), (put(), w.clone())]);
    one(&t, Guarantee::I11, "second upload");
}

/// The lead's ruling MQ12, item by item (`approved_loss`): an item stays
/// approved while its entry, content and place are as the pause showed
/// them and nobody but the device's own engine changed them since;
/// another change elsewhere leaves it approved.
// One world and its cases written out in order, each beside its reason;
// split, the cases would lose the world they are read against.
#[allow(clippy::too_many_lines)]
#[test]
fn mq12_an_approval_holds_each_item_as_its_pause_showed_it() {
    // Hearth deleted `d/f` before the pause (its row stays until the
    // engine acts); `d/.htaccess` is ignored, with no row; A's person
    // deleted `e` before the pause.
    let shown = World {
        hearth: vec![("d", "", 1), ("g", "c3", 3), ("e", "c9", 9)],
        disk: vec![("d", ""), ("d/f", "c1"), ("d/.htaccess", "c2"), ("g", "c3")],
        synced: vec![
            ("d", "", 1),
            ("d/f", "c1", 2),
            ("g", "c3", 3),
            ("e", "c9", 9),
        ],
        ..World::default()
    };
    let confirm = Event::Confirm {
        device: DEVICE.into(),
    };
    let loss = |side: &'static str, path: &str, hash: &str| Loss {
        side,
        mount: String::new(),
        path: path.into(),
        hash: hash.into(),
    };
    // Whether `l` is approved after `then`, with the engine's own moves
    // as the watch noted them, or none when `own_moves` is false.
    let judge = |then: Vec<(Event, World)>, l: &Loss, own_moves: bool| {
        let mut steps = vec![(confirm.clone(), shown.clone())];
        steps.extend(then);
        let t = trace(&shown, steps);
        let mut watch = ApprovalWatch::new(DEVICE, 0);
        watch.catch_up(&t, t.steps.len());
        let now = t.steps.last().map_or(&t.start, |s| &s.after);
        let moves = if own_moves {
            watch.moves().to_vec()
        } else {
            Vec::new()
        };
        approved_loss(
            Sides::of(t.before(0), DEVICE).expect("A"),
            Sides::of(now, DEVICE).expect("A"),
            &watch,
            &moves,
            l,
            None,
        )
    };
    let with_hearth = |hearth: Vec<Entry>| World {
        hearth,
        ..shown.clone()
    };
    let unrelated = vec![(
        web(Act::Create {
            path: "new.txt".into(),
            content: "c7".into(),
        }),
        with_hearth(vec![
            ("d", "", 1),
            ("g", "c3", 3),
            ("e", "c9", 9),
            ("new.txt", "c7", 7),
        ]),
    )];
    // Another write since (a new file) leaves the removal approved.
    assert!(judge(unrelated.clone(), &loss("device", "d/f", "c1"), true));
    // A content the pause did not show there: afresh.
    assert!(!judge(
        unrelated.clone(),
        &loss("device", "d/f", "c5"),
        true
    ));
    // `g` deleted on the web only after the pause: afresh. (Each change
    // of another's below is heard of by a changes answer: the lead's
    // ruling of 2026-12-05 on MQ12 binds an approval only from then on;
    // the regression `ruling_mq12_*` has the change not yet heard.)
    let heard = |mut then: Vec<(Event, World)>| {
        let world = then.last().map(|(_, w)| w.clone()).expect("a step");
        then.push((sends(home_read()), world));
        then
    };
    let g_gone = vec![(
        web_delete("g"),
        with_hearth(vec![("d", "", 1), ("e", "c9", 9)]),
    )];
    assert!(!judge(heard(g_gone), &loss("device", "g", "c3"), true));
    // The engine moved `d` to `x` first: the item is followed back to
    // where the pause showed it, and only through the engine's own move.
    let moved = vec![(
        disk_step("move d x"),
        World {
            disk: vec![("x", ""), ("x/f", "c1"), ("x/.htaccess", "c2"), ("g", "c3")],
            ..shown.clone()
        },
    )];
    assert!(judge(moved.clone(), &loss("device", "x/f", "c1"), true));
    assert!(!judge(moved, &loss("device", "x/f", "c1"), false));
    // The ignored file: approved while nobody wrote at its path or above
    // it on Hearth; afresh once the web deleted `d`.
    assert!(judge(
        unrelated.clone(),
        &loss("device", "d/.htaccess", "c2"),
        true
    ));
    let d_gone = vec![(
        web_delete("d"),
        with_hearth(vec![("g", "c3", 3), ("e", "c9", 9)]),
    )];
    assert!(!judge(
        heard(d_gone),
        &loss("device", "d/.htaccess", "c2"),
        true
    ));
    // On Hearth: A's delete of `e` stays approved through an unrelated
    // write; edited on the web since, or put back by A's person, afresh.
    assert!(judge(unrelated, &loss("hearth", "e", "c9"), true));
    let edited = vec![(
        web_edit("e", "c8"),
        with_hearth(vec![("d", "", 1), ("g", "c3", 3), ("e", "c8", 9)]),
    )];
    assert!(!judge(heard(edited), &loss("hearth", "e", "c8"), true));
    let put_back = vec![(
        device_edit("e", "c9"),
        World {
            disk: vec![
                ("d", ""),
                ("d/f", "c1"),
                ("d/.htaccess", "c2"),
                ("g", "c3"),
                ("e", "c9"),
            ],
            ..shown.clone()
        },
    )];
    assert!(!judge(put_back, &loss("hearth", "e", "c9"), true));
}

/// The ninth review's note 17 on MQ12's "heard": besides a changes or
/// tree answer, an answer about one entry tells the device of it: its own
/// download of the entry, or its own write refused 404, 409 or 412. Hearth
/// edited `f` (the pause showed the replace by `c2`), and after the
/// confirmation the web edited it again to `c3`. Unheard, the approved
/// replace is covered (the lead's ruling of 2026-12-05 on MQ12); after a
/// download of `f`, or a write about `f` refused 412, it counts afresh. A
/// refusal about another entry tells nothing of `f`.
#[test]
fn mq12_a_refusal_or_a_download_of_the_entry_is_news_of_it() {
    let shown = World {
        hearth: vec![("f", "c2", 2), ("g", "c5", 5)],
        disk: vec![("f", "c1"), ("g", "c5")],
        synced: vec![("f", "c1", 2), ("g", "c5", 5)],
        ..World::default()
    };
    let edited = World {
        hearth: vec![("f", "c3", 2), ("g", "c5", 5)],
        ..shown.clone()
    };
    let loss = Loss {
        side: "device",
        mount: String::new(),
        path: "f".into(),
        hash: "c1".into(),
    };
    let refused = |entry: EntryId, path: &str| {
        sends_with(
            RequestKind::Write(Write {
                op: WriteOp::Replace,
                path: path.into(),
                entry: Some(entry),
                condition: Some(Condition::Version("c5".into())),
                before: Some("c5".into()),
                epochs: None,
            }),
            Outcome::Refused(412, "precondition".into()),
        )
    };
    let judge = |news: Option<Event>| {
        let mut steps = vec![
            (
                Event::Confirm {
                    device: DEVICE.into(),
                },
                shown.clone(),
            ),
            (web_edit("f", "c3"), edited.clone()),
        ];
        steps.extend(news.map(|e| (e, edited.clone())));
        let t = trace(&shown, steps);
        let mut watch = ApprovalWatch::new(DEVICE, 0);
        watch.catch_up(&t, t.steps.len());
        let now = t.steps.last().map_or(&t.start, |s| &s.after);
        // (The outcome as the pause showed it: only what was heard
        // decides here.)
        approved_loss(
            Sides::of(t.before(0), DEVICE).expect("A"),
            Sides::of(now, DEVICE).expect("A"),
            &watch,
            &[],
            &loss,
            Some(&"c2".to_string()),
        )
    };
    assert!(judge(None));
    assert!(!judge(Some(sends(RequestKind::Download {
        path: "f".into(),
        entry: Some(2),
        hash: "c3".into(),
    }))));
    assert!(!judge(Some(refused(2, "f"))));
    assert!(judge(Some(refused(5, "g"))));
}

/// `path_before_moves` undoes the engine's own moves, last first.
#[test]
fn mq12_a_path_is_followed_back_through_the_engines_moves() {
    let moves = [
        ("a".to_string(), "b".to_string()),
        ("b/c".to_string(), "d".to_string()),
    ];
    assert_eq!(path_before_moves("d/f", &moves), "a/c/f");
    assert_eq!(path_before_moves("b", &moves), "a");
    assert_eq!(path_before_moves("bb/f", &moves), "bb/f");
}

/// The simulator's MR-EAR: Hearth lost `f` behind its back (a backend
/// act) while the person's edit `c1` waits unsent (synced `c0`: Hearth
/// never received `c1`, so the owner's ruling of 2026-12-06 does not let
/// it go), and right after the engine moves `f` to its temporary name a
/// program writes `c4` into it. The program's
/// write, not the engine, overwrote `c1`: the step where the fault's
/// content enters the temporary place is the one step it can be. The
/// companions: the same removal with no program's write set, or with one
/// set that did not fire in that step, is the engine's, and I1's.
#[test]
fn mr_ear_a_programs_write_over_a_content_hearth_lost_is_not_the_engines() {
    let start = World {
        hearth: vec![("g", "c9", 2)],
        disk: vec![("f", "c1"), ("g", "c9")],
        synced: vec![("f", "c0", 1), ("g", "c9", 2)],
        ..World::default()
    };
    let set = (
        fault(FaultOp::EditAfterRename(1, "c4".into())),
        start.clone(),
    );
    let moved = |temporary: Vec<&'static str>| {
        (
            disk_step("moved to its temporary name; a program wrote into it"),
            World {
                disk: vec![("g", "c9")],
                temporary,
                ..start.clone()
            },
        )
    };
    clean(
        &trace(&start, vec![set.clone(), moved(vec!["c4"])]),
        Guarantee::I1,
    );
    let reported = |t: &Trace| {
        found(t, Guarantee::I1)
            .iter()
            .any(|v| v.expected.contains("content c1 taken off"))
    };
    assert!(reported(&trace(&start, vec![moved(vec!["c4"])])));
    assert!(reported(&trace(&start, vec![set, moved(Vec::new())])));
}

/// Seed 11710's companion (`approved_loss`): the pause showed Hearth's
/// entry of the device's `g` under `.DS_Store/g`, a name outside sync, so
/// the device's copy was due to go and its removal is the approved plan;
/// an entry Hearth had only renamed to an ordinary name (the device's
/// copy follows it by a move) was no loss due, and removing the copy
/// counts afresh.
#[test]
fn seed_11710_an_entry_moved_out_of_sync_is_due_and_an_ordinary_rename_is_not() {
    let shown = |hearth_path: &'static str| World {
        hearth: vec![(".DS_Store", "", 1), ("h", "", 2), (hearth_path, "c3", 3)],
        disk: vec![("g", "c3")],
        synced: vec![("g", "c3", 3)],
        ..World::default()
    };
    let loss = Loss {
        side: "device",
        mount: String::new(),
        path: "g".into(),
        hash: "c3".into(),
    };
    let judge = |w: World| {
        let t = trace(
            &w,
            vec![(
                Event::Confirm {
                    device: DEVICE.into(),
                },
                w.clone(),
            )],
        );
        let mut watch = ApprovalWatch::new(DEVICE, 0);
        watch.catch_up(&t, t.steps.len());
        let now = t.steps.last().map_or(&t.start, |s| &s.after);
        approved_loss(
            Sides::of(t.before(0), DEVICE).expect("A"),
            Sides::of(now, DEVICE).expect("A"),
            &watch,
            &[],
            &loss,
            None,
        )
    };
    assert!(judge(shown(".DS_Store/g")));
    assert!(!judge(shown("h/g")));
}

/// The simulator's MQ3 (`rulings/r30-owner-renames-a-shared-top`): the
/// owner's rename of a shared top changes nothing the recipient's
/// snapshot shows, but Hearth publishes it in the share's feed, and the
/// device reads it after its settled point. With the act in the trace
/// (`admin share-top-rename`, an outside event) the read is the news it
/// answers; without it, a feed read once settled is I7's finding.
#[test]
fn mq3_a_feed_read_after_the_owner_renames_a_shared_top() {
    let w = synced_f();
    let changes = sends(home_read());
    let with_act = trace(
        &w,
        vec![
            (Event::Settled, w.clone()),
            (
                Event::Admin(AdminOp::ShareTopRename {
                    share: "Team".into(),
                    name: "Budget 2027".into(),
                }),
                w.clone(),
            ),
            (changes.clone(), w.clone()),
        ],
    );
    clean(&with_act, Guarantee::I7);
    let without = trace(&w, vec![(Event::Settled, w.clone()), (changes, w.clone())]);
    one(&without, Guarantee::I7, "only the wait");
}

/// The simulator's R21 test (c) (`rulings/r21c-web-renames-into-an-ignored-name-edit-not-sent`):
/// the web renamed `f` to `f.tmp`, an ignored name, while the device,
/// offline, tried to send its edit of `f` to the entry by id. A request
/// that failed or was refused touched nothing, and the device could not
/// know Hearth's new name: no finding. One Hearth carried out writes into
/// an item outside sync: still I10's.
#[test]
fn r21c_only_a_request_carried_out_touches_a_name_outside_sync() {
    let w = World {
        hearth: vec![("f.tmp", "c1", 1)],
        disk: vec![("f", "c3")],
        synced: vec![("f", "c1", 1)],
        ..World::default()
    };
    let replace = |outcome| {
        sends_with(
            write(
                WriteOp::Replace,
                "f.tmp",
                Some(1),
                Some(version("c1")),
                Some("c1"),
            ),
            outcome,
        )
    };
    let failed = trace(&w, vec![(replace(Outcome::Failed), w.clone())]);
    assert!(
        !found(&failed, Guarantee::I10)
            .iter()
            .any(|v| v.expected.contains("names outside sync")),
        "{:#?}",
        found(&failed, Guarantee::I10)
    );
    let refused = trace(
        &w,
        vec![(
            replace(Outcome::Refused(412, "Precondition".into())),
            w.clone(),
        )],
    );
    assert!(
        !found(&refused, Guarantee::I10)
            .iter()
            .any(|v| v.expected.contains("names outside sync"))
    );
    let done = trace(&w, vec![(replace(Outcome::Done), w.clone())]);
    assert!(
        found(&done, Guarantee::I10)
            .iter()
            .any(|v| v.expected.contains("names outside sync"))
    );
}

/// Steps added before one delete of [`sixty_home_deletes`].
type ExtraSteps<'a> = &'a dyn Fn(usize, &World) -> Vec<(Event, World)>;

/// Sixty home files on Hearth that the person deleted on the disk, sent
/// as deletes one by one; before the delete of file `n`, `extra(n, now)`
/// adds its steps (a pause, a confirmation). For R1's window and the
/// pause's crossings (the lead's rulings on R1 and MR2).
fn sixty_home_deletes(extra: ExtraSteps<'_>) -> Trace {
    let entries: Vec<Entry> = (0..60u64)
        .map(|i| {
            let name: &'static str = Box::leak(format!("h{i}").into_boxed_str());
            let content: &'static str = Box::leak(format!("c{i}").into_boxed_str());
            (name, content, 100 + i)
        })
        .collect();
    let start = World {
        hearth: entries.clone(),
        synced: entries.clone(),
        ..World::default()
    };
    let mut steps = Vec::new();
    let mut now = start.clone();
    for (n, (path, h, id)) in entries.iter().enumerate() {
        steps.extend(extra(n, &now));
        now.hearth.retain(|(p, _, _)| p != path);
        now.synced.retain(|(p, _, _)| p != path);
        now.kept.push((*id, *h));
        steps.push((
            sends(write(
                WriteOp::DeleteFile,
                path,
                Some(*id),
                Some(version(h)),
                Some(h),
            )),
            now.clone(),
        ));
    }
    // The engines at rest: the approval ends, and is judged.
    steps.push((Event::Settled, now));
    trace(&start, steps)
}

/// The pause before file `at`, naming `crossings`, and its confirmation.
fn paused_with(
    at: usize,
    crossings: Vec<crate::trace::Crossing>,
) -> impl Fn(usize, &World) -> Vec<(Event, World)> {
    move |n, now| {
        if n != at {
            return Vec::new();
        }
        vec![
            (
                engine(EngineAction::Note("paused: mass change".into())),
                World {
                    paused: Some("mass_change"),
                    crossings: Some(crossings.clone()),
                    ..now.clone()
                },
            ),
            (
                Event::Confirm {
                    device: DEVICE.into(),
                },
                World {
                    crossings: Some(Vec::new()),
                    ..now.clone()
                },
            ),
        ]
    }
}

/// A crossing on `side` of home with the items `h0` .. `h<n-1>`.
fn home_crossing(side: &str, n: usize) -> crate::trace::Crossing {
    crate::trace::Crossing {
        side: side.into(),
        mount: String::new(),
        items: (0..n).map(|i| format!("h{i}")).collect(),
    }
}

/// The lead's ruling on R1's window: a confirm act with no pause standing
/// is a no-op and restarts no count. Three such confirms after twenty
/// deletes, and sixty in all without a pause: reported once.
#[test]
fn ruling_r1_an_idle_confirm_restarts_no_window() {
    let t = sixty_home_deletes(&|n, now| {
        if n != 20 {
            return Vec::new();
        }
        let confirm = || {
            (
                Event::Confirm {
                    device: DEVICE.into(),
                },
                now.clone(),
            )
        };
        vec![confirm(), confirm(), confirm()]
    });
    assert_eq!(
        found(&t, Guarantee::MassChange).len(),
        1,
        "{:?}",
        found(&t, Guarantee::MassChange)
    );
}

/// The lead's MR2: the pause's crossings, as the trace gives them, are
/// what its confirmation restarts. A pause before the 46th delete naming
/// Hearth's side of home with 51 items: confirmed, the deletes go on, and
/// nothing is reported. Naming only the device's side, Hearth's count runs
/// on through the plan and passes the line unasked.
#[test]
fn mr2_a_confirmation_restarts_the_crossings_its_pause_named() {
    let named = sixty_home_deletes(&paused_with(45, vec![home_crossing("hearth", 51)]));
    assert_eq!(found(&named, Guarantee::MassChange), Vec::new());
    let other = sixty_home_deletes(&paused_with(45, vec![home_crossing("device", 51)]));
    assert!(
        found(&other, Guarantee::MassChange)
            .iter()
            .any(|v| v.expected.contains("a pause before")),
        "{:?}",
        found(&other, Guarantee::MassChange)
    );
}

/// The lead's addition to MR2: a pause that names a (side, mount) window
/// where the model's own count holds nothing is reported, since its
/// confirmation would restart a window the engine had no reason to name.
/// Naming Hearth's side of home and of `Team` (no delete there): `Team`
/// is reported; naming Hearth's side of home alone (the first test above):
/// nothing.
#[test]
fn mr2_a_pause_that_names_an_empty_window_is_reported() {
    let mut team = home_crossing("hearth", 1);
    team.mount = "Team".into();
    let t = sixty_home_deletes(&paused_with(45, vec![home_crossing("hearth", 51), team]));
    let found = found(&t, Guarantee::MassChange);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].found.contains("nothing was counted"), "{found:?}");
    assert_eq!(found[0].path.as_deref(), Some("Team"), "{found:?}");
}

/// M34 (the simulator's quick seed 71061): offline, the person moves the
/// synced `d1/f2.txt` (`c1`, entry 2) out of its folder to `g.txt`, while
/// the web deletes the file (Hearth's trash keeps `c1` for entry 2) and
/// then the folder. Back online the device forgets `d1` and its synced
/// rows, and one step later removes the moved file. The file is still
/// entry 2's synced file (I2: "a file the person only renamed is still
/// the synced file"), so its removal follows Hearth's delete of that
/// entry, whose content Hearth's trash keeps: no loss (I1) and no unsynced
/// content overwritten (I2). `edited`: the person edited the moved file
/// to `c3` first, which Hearth never received; taking it away is a loss.
fn moved_out_of_a_folder_both_deleted_on_hearth(edited: bool) -> Trace {
    let start = World {
        hearth: vec![("d1", "", 1), ("d1/f2.txt", "c1", 2)],
        disk: vec![("d1", ""), ("d1/f2.txt", "c1")],
        synced: vec![("d1", "", 1), ("d1/f2.txt", "c1", 2)],
        ..World::default()
    };
    let file_deleted = World {
        hearth: vec![("d1", "", 1)],
        kept: vec![(2, "c1")],
        ..start.clone()
    };
    let moved = World {
        disk: vec![("d1", ""), ("g.txt", "c1")],
        ..file_deleted.clone()
    };
    let content = if edited { "c3" } else { "c1" };
    let edited_there = World {
        disk: vec![("d1", ""), ("g.txt", content)],
        ..moved.clone()
    };
    let folder_deleted = World {
        hearth: Vec::new(),
        ..edited_there.clone()
    };
    let forgotten = World {
        disk: vec![("g.txt", content)],
        synced: Vec::new(),
        ..folder_deleted.clone()
    };
    let removed = World {
        disk: Vec::new(),
        ..forgotten.clone()
    };
    let person = |act| Event::Person {
        side: Side::Device(DEVICE.into()),
        act,
        applied: true,
    };
    let mut steps = vec![
        (web_delete("d1/f2.txt"), file_deleted),
        (
            person(Act::Rename {
                from: "d1/f2.txt".into(),
                to: "g.txt".into(),
            }),
            moved,
        ),
    ];
    if edited {
        steps.push((
            person(Act::Edit {
                path: "g.txt".into(),
                content: content.into(),
            }),
            edited_there,
        ));
    }
    steps.extend([
        (web_delete("d1"), folder_deleted),
        (disk_step("forget d1"), forgotten),
        (disk_step("remove g.txt"), removed),
    ]);
    trace(&start, steps)
}

#[test]
fn m34_a_file_moved_out_of_a_folder_hearth_deleted_stands_for_its_entry() {
    let taken = moved_out_of_a_folder_both_deleted_on_hearth(false);
    clean(&taken, Guarantee::I1);
    clean(&taken, Guarantee::I2);
    let edited = moved_out_of_a_folder_both_deleted_on_hearth(true);
    assert!(
        !found(&edited, Guarantee::I1).is_empty() && !found(&edited, Guarantee::I2).is_empty(),
        "{:?}",
        check_trace(&edited, &CheckConfig::plan_defaults())
    );
}

/// M36 (the simulator's quick seed 71282): in a read-only share the
/// person adds `p3` to the synced folder `Team/n2.txt`; the device keeps
/// the folder listed `read_only_create`. The web makes the folder a file,
/// deleting the synced `p1` in it. The listing holds the new item and the
/// folder it needs; the folder's synced, unedited `p1` is no item that
/// cannot sync, and Hearth's delete of it is taken (R55). `which` names
/// what the device takes away instead: the person's new `p3`, or `p1`
/// after an edit Hearth never received; either touches the listed item.
fn hearth_delete_inside_a_read_only_create_folder(which: &'static str) -> Trace {
    let p1 = if which == "edited p1" { "c5" } else { "c1" };
    let start = World {
        hearth: vec![
            ("Team", "", 10),
            ("Team/n2.txt", "", 11),
            ("Team/n2.txt/p1", "c1", 12),
        ],
        disk: vec![
            ("Team", ""),
            ("Team/n2.txt", ""),
            ("Team/n2.txt/p1", p1),
            ("Team/n2.txt/p3", "c4"),
        ],
        synced: vec![
            ("Team", "", 10),
            ("Team/n2.txt", "", 11),
            ("Team/n2.txt/p1", "c1", 12),
        ],
        listed: vec![(ListedAt::Device("Team/n2.txt".into()), "read_only_create")],
        team: Some((true, true)),
        ..World::default()
    };
    let retyped = World {
        hearth: vec![("Team", "", 10), ("Team/n2.txt", "c6", 13)],
        kept: vec![(12, "c1")],
        ..start.clone()
    };
    let gone = if which == "p3" {
        "Team/n2.txt/p3"
    } else {
        "Team/n2.txt/p1"
    };
    let taken = World {
        disk: start
            .disk
            .iter()
            .copied()
            .filter(|(p, _)| *p != gone)
            .collect(),
        synced: vec![("Team", "", 10), ("Team/n2.txt", "", 11)],
        ..retyped.clone()
    };
    trace(
        &start,
        vec![
            (
                web(Act::Retype {
                    path: "Team/n2.txt".into(),
                    content: "c6".into(),
                }),
                retyped,
            ),
            (disk_step("take away"), taken),
        ],
    )
}

#[test]
fn m36_hearths_delete_reaches_the_synced_files_of_a_read_only_create_folder() {
    clean(
        &hearth_delete_inside_a_read_only_create_folder("p1"),
        Guarantee::I10,
    );
    for which in ["p3", "edited p1"] {
        one(
            &hearth_delete_inside_a_read_only_create_folder(which),
            Guarantee::I10,
            "listed item (read_only_create) left untouched",
        );
    }
}
