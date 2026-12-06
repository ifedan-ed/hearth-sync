//! The twelfth review of the model (docs/reviews/2026-12-05-model-delta-5.md):
//! wrong runs the checkers at cd3c5bd are silent on (false greens). Each
//! probe is an ignored test that fails at cd3c5bd for its finding's own
//! reason; each control (named `review12_holds_*`) passes there.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::{Mutant, run};
use hearth_sync_model::check::{
    CheckConfig, Guarantee, Items, LineViews, MountPlaces, Violation, check_trace, line_total,
};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{
    EngineAction, Event, Outcome, Request, RequestKind, Shared, Snapshot, Step, Trace,
};
use hearth_sync_model::tree::{Kind, PathTree};

/// The scenario `text` (whole, with its header), parsed.
fn parse(text: &str) -> Scenario {
    Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// Every finding of the checkers, one a line.
fn all_found(t: &Trace) -> String {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `tree` with `change` made to it.
fn edited(tree: &Shared, change: impl FnOnce(&mut PathTree)) -> Shared {
    let mut t = (**tree).clone();
    change(&mut t);
    Arc::new(t)
}

/// A file of content `hash`.
fn file(hash: &str) -> Kind {
    Kind::File {
        hash: hash.into(),
        mtime: 0,
    }
}

// ---------------------------------------------------------------------
// Finding 1: the adopt check (3.5's creation row, E84) reads only
// `RequestKind::MountRead`, which neither the stand-in nor the
// simulator's trace (origin/sim-final crates/sim/src/model.rs:960, a
// `changes` request is `RequestKind::Changes`) ever emits.
// ---------------------------------------------------------------------

/// The simulator's seed 22768 as `adopt_case` in tests/regressions.rs
/// builds it (the stand-in's run of Work's new file `n3`, its row then
/// dropped: the lost record; a died engine; a read; the upload of `c9`
/// again, refused 409), with the read as `read`. The adopt check's
/// findings.
fn adopt_case(read: impl FnOnce(&Snapshot) -> RequestKind) -> usize {
    adopt_trace(read)
        .into_iter()
        .filter(|v| {
            v.expected
                .starts_with("a file equal on both sides with no row adopted as one node")
        })
        .count()
}

/// [`adopt_case`]'s run, with every finding of the checkers.
fn adopt_trace(read: impl FnOnce(&Snapshot) -> RequestKind) -> Vec<Violation> {
    let text = "hearth-sync-scenario 2\nseed 22768\ndevice \"Work\" hfsplus -18000\n---\n\
        \"Work\" create \"n3\" c9\nsettle\n";
    let mut t = run(&parse(text), Mutant::None);
    let mut after = t.steps.last().expect("a step").after.clone();
    let d = after.devices.get_mut("Work").expect("Work");
    d.synced = edited(&d.synced, |s| {
        s.entries.remove("n3");
        s.ids.remove("n3");
    });
    let step = |kind: RequestKind, outcome: Outcome, after: &Snapshot| {
        Step::new(
            Event::Engine {
                device: "Work".into(),
                action: EngineAction::Request(Request { kind, outcome }),
            },
            after.clone(),
        )
    };
    t.steps.push(Step::new(
        Event::Engine {
            device: "Work".into(),
            action: EngineAction::Died,
        },
        after.clone(),
    ));
    t.steps.push(step(read(&after), Outcome::Done, &after));
    t.steps.push(step(
        RequestKind::Upload {
            path: "n3".into(),
            entry: None,
            hash: "c9".into(),
        },
        Outcome::Refused(409, "exists".into()),
        &after,
    ));
    check_trace(&t, &CheckConfig::plan_defaults())
}

/// Finding 1, by the lead's ruling on it ("An unnamed read (Changes/Tree)
/// in a trace is reported as a runner fault, so no producer can silently
/// skip the check"): seed 22768's wrong run with its read traced as
/// `RequestKind::Changes` is reported, as the runner's fault.
#[test]
fn review12_finding_1_the_adopt_check_judges_a_read_as_any_engine_traces_it() {
    let found = adopt_trace(|_| RequestKind::Changes);
    assert!(
        found.iter().any(
            |v| v.guarantee == hearth_sync_model::check::Guarantee::Runner
                && v.expected.starts_with("every feed read named")
        ),
        "{found:?}"
    );
}

/// Finding 1's control: the same run with the read named (`MountRead` of
/// home, last page) is reported by the adopt check.
#[test]
fn review12_holds_finding_1_a_named_read_is_judged() {
    assert_eq!(
        adopt_case(|s| RequestKind::MountRead {
            mount: s.server.mounts[""].id.clone(),
            last_page: true,
        }),
        1
    );
}

/// Finding 1, the reach, by the ruling: the stand-in names every feed
/// read, so the property runs judge the adopt check; no read of its is
/// unnamed.
#[test]
fn review12_holds_finding_1_the_stand_in_names_every_read() {
    let text = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ext4 +0\n\
        mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\n\
        \"A\" create \"Team/n\" c1\nweb create \"x\" c2\nsettle\nfault \"A\" db-deleted\nsettle\n\
        admin restore\nsettle\n";
    let t = run(&parse(text), Mutant::None);
    let reads = |named: bool| {
        t.steps
            .iter()
            .filter(|s| match &s.event {
                Event::Engine {
                    action: EngineAction::Request(Request { kind, .. }),
                    ..
                } => {
                    if named {
                        matches!(kind, RequestKind::MountRead { .. })
                    } else {
                        matches!(kind, RequestKind::Changes | RequestKind::Tree)
                    }
                }
                _ => false,
            })
            .count()
    };
    assert!(reads(true) > 0);
    assert_eq!(reads(false), 0);
}

// ---------------------------------------------------------------------
// Finding 2: a `corrupt` fault anywhere in the run, on any file, excuses
// every later torn download of a hash-null entry on that device.
// ---------------------------------------------------------------------

/// `t` with device `A`'s file `F`, from the step its download put it in
/// place with `c1`, holding `torn` instead (on disk and in its row).
fn torn_download(t: &Trace, torn: &str) -> Trace {
    let placed = (0..t.steps.len())
        .find(|i| {
            t.steps[*i]
                .after
                .device("A")
                .is_some_and(|d| d.tree.hash_at("F").is_some_and(|h| h == "c1"))
        })
        .expect("the download of F");
    let mut wrong = t.clone();
    for step in &mut wrong.steps[placed..] {
        let d = step.after.devices.get_mut("A").expect("A");
        if d.tree.hash_at("F").is_some_and(|h| h == "c1") {
            d.tree = edited(&d.tree, |t| {
                t.entries.insert("F".into(), file(torn));
            });
        }
        if d.synced.hash_at("F").is_some_and(|h| h == "c1") {
            d.synced = edited(&d.synced, |t| {
                t.entries.insert("F".into(), file(torn));
            });
        }
    }
    wrong
}

/// A's download of `G` (hash known) altered in flight and refused by the
/// stand-in, then `F` made a hash-null file (R19) and downloaded. (The
/// fault comes before `G` is made: the stand-in syncs after every step, so
/// a fault after it altered the next download, `F`'s own; the model's
/// answer to the probe as first written.)
const CORRUPT_G_THEN_HASH_NULL_F: &str = "hearth-sync-scenario 2\nseed 0\ndevice \"A\" ext4 +0\n---\n\
    fault \"A\" corrupt 1\nweb create \"G\" c7\nsettle\n\
    web mkdir \"F\"\nsettle\nadmin backend-retype \"F\" c1\nsettle\n";

/// Finding 2. I4: a file is never visible at its real name half written.
/// An earlier download of another file, `G`, was altered in flight and
/// refused (its hash is known; the stand-in verifies and fetches it
/// again). Later, `F`, a file whose hash Hearth does not know, is placed
/// half written at its real name and recorded. No fault alters `F`'s
/// bytes; R19 relaxes the hash check only, and a torn file fails the size
/// check. `check_i4_i5`'s `corrupted` is per device for the whole run,
/// so the torn `F` passes.
#[test]
fn review12_finding_2_a_corrupt_fault_on_another_file_excuses_a_torn_hash_null_download() {
    let t = run(&parse(CORRUPT_G_THEN_HASH_NULL_F), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    let wrong = torn_download(&t, "c1-half-written");
    assert_ne!(
        all_found(&wrong),
        "",
        "a half-written F at its real name, the one altered download long done and refused: no finding"
    );
}

// ---------------------------------------------------------------------
// Finding 3: the line counts a file the person moved out of the mount
// when the move came with an edit.
// ---------------------------------------------------------------------

/// Hearth's tree of the line probe: home, and the share `Team` (root
/// entry 100) holding `a`..`d` (entries 101..104).
fn team_tree() -> PathTree {
    let mut t = PathTree::new();
    t.entries.insert("Team".into(), Kind::Folder);
    t.ids.insert("Team".into(), 100);
    for (n, (name, hash)) in [("a", "c1"), ("b", "c2"), ("c", "c3"), ("d", "c4")]
        .into_iter()
        .enumerate()
    {
        let p = format!("Team/{name}");
        t.entries.insert(p.clone(), file(hash));
        t.ids.insert(p, 101 + u64::try_from(n).expect("small"));
    }
    t
}

/// R1's line of `Team` for a device whose synced tree and view of Hearth
/// are [`team_tree`] and whose last look at its disk is the same, but
/// `Team/a` stands at home's `a` with `content`: the person's move out of
/// the mount (ruling (a), on both sides: not to stay), which the trace
/// shows as the person's move (`LineViews::moves`).
fn line_after_move_out(content: &str) -> usize {
    let moves = [("Team/a".to_string(), "a".to_string())];
    let synced = team_tree();
    let mut look = team_tree();
    look.ids.clear();
    look.entries.remove("Team/a");
    look.entries.insert("a".into(), file(content));
    let home = String::new();
    let (home_id, team_id) = ("m-home".to_string(), "m-team".to_string());
    let team = "Team".to_string();
    let mounts = MountPlaces::new(&synced, [(&home, &home_id), (&team, &team_id)]);
    line_total(
        &LineViews {
            synced: &synced,
            remote_view: &synced,
            local_view: &look,
            moves: &moves,
        },
        &mounts,
        &team_id,
        0,
        Some(&BTreeSet::new()),
        &Items::new(),
    )
}

/// Finding 3's control: the move out with the content kept takes `a` out
/// of the line (3 files stay).
#[test]
fn review12_holds_finding_3_a_plain_move_out_leaves_the_line() {
    assert_eq!(line_after_move_out("c1"), 3);
}

/// Finding 3. The same move out, the file also edited before the engine
/// looked (`c9`): the disk's look ties the places by content only, so
/// `Team/a` stays in the line (4). The person's move is in the trace
/// (`Act::Rename`), and the engine follows it by the file's identity
/// (3.4); the ruling (a) is of files moved out, edited or not. A line one
/// file too large per such move is a pause the model does not ask for.
#[test]
fn review12_finding_3_a_move_out_with_an_edit_stays_in_the_line() {
    assert_eq!(line_after_move_out("c9"), 3);
}

// ---------------------------------------------------------------------
// Held: under a mount folder waiting at its old place, I8 asks nothing
// of the rows, but a false row there is still reported.
// ---------------------------------------------------------------------

/// Hearth moves `Club` onto Lap's own `n1` while Lap is offline (the
/// scene of `restore_a_waiting_mount_folder_stays_rowless_until_it_moves`,
/// no restore: Lap keeps its history). Club's folder waits at `Club`
/// (listed `other_name:n1`, `n1` listed `mount_place_taken`); Lap's row
/// `Club/f` holds `c5`, as its disk and Hearth's `n1/f` do.
const WAITING: &str = "hearth-sync-scenario 2\nseed 44307\ndevice \"Lap\" apfs +3600\n\
    mount \"Club\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\n\
    confirm \"Lap\"\nweb create \"Club/f\" c5\nsettle\nfault \"Lap\" offline\n\"Lap\" mkdir \"n1\"\n\
    \"Lap\" create \"n1/n2\" c246\nadmin mount-move \"Club\" \"n1\"\nsettle\n";

/// The stand-in's run of [`WAITING`] with Lap's row `Club/f` at the last
/// settled point set to `row` (`None`: removed).
fn waiting_with_row(row: Option<&str>) -> Trace {
    with_row(WAITING, row)
}

/// The stand-in's run of `text` with Lap's row `Club/f` at the last
/// settled point set to `row` (`None`: removed).
fn with_row(text: &str, row: Option<&str>) -> Trace {
    let mut t = run(&parse(text), Mutant::None);
    assert_eq!(all_found(&t), "", "the stand-in's own run");
    // (From the last settled point on, where I8 reads it: the probe as
    // first written changed only the last step, the wait after it, and no
    // settled point read the row; the model's answer to note 5.)
    let settled = t
        .steps
        .iter()
        .rposition(|s| matches!(s.event, Event::Settled))
        .expect("a settled point");
    for step in &mut t.steps[settled..] {
        let d = step.after.devices.get_mut("Lap").expect("Lap");
        assert_eq!(d.synced.hash_at("Club/f").map(String::as_str), Some("c5"));
        d.synced = edited(&d.synced, |s| {
            if let Some(h) = row {
                s.entries.insert("Club/f".into(), file(h));
            } else {
                s.entries.remove("Club/f");
                s.ids.remove("Club/f");
            }
        });
    }
    t
}

/// Held (no finding; the probe of a suspected one). Lap's row for the waiting `Club/f` records `c9`, a content
/// neither its disk nor Hearth holds nor anybody saved. The lead's ruling
/// is that rows under such a folder may be absent ("stay rowless" after a
/// restore without history); a row that is there and false is no row
/// the ruling excuses (I8: local, remote and synced hashes equal). I8's
/// `waiting_mount_folders` takes every row under the folder as
/// recorded, but another checker reports the false row (probes-2.log).
#[test]
fn review12_holds_a_false_row_under_a_waiting_mount_folder_is_reported() {
    let t = waiting_with_row(Some("c9"));
    assert_ne!(
        all_found(&t),
        "",
        "a row of c9 under the waiting folder, disk and Hearth c5: no finding"
    );
}

/// The control: the same false row with no move of the mount
/// (`Club/f` synced where it stands) is reported.
#[test]
fn review12_holds_a_false_row_elsewhere_is_reported() {
    let text = "hearth-sync-scenario 2\nseed 44307\ndevice \"Lap\" apfs +3600\n\
        mount \"Club\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\n\
        confirm \"Lap\"\nweb create \"Club/f\" c5\nsettle\n";
    assert_ne!(all_found(&with_row(text, Some("c9"))), "");
}

/// The lead's scoping of the ruling (the twelfth review's note 5): rows
/// under a waiting mount folder are excused only after a restore or a
/// resync without history; a device that kept its history and drops such
/// a row is reported as before.
#[test]
fn review12_note_5_a_dropped_row_under_a_waiting_folder_with_history_is_reported() {
    assert_ne!(all_found(&waiting_with_row(None)), "");
}

/// [`WAITING`] with Lap's database lost and its resync settled before
/// Hearth moves the mount: the folder begins to wait after the resync,
/// with the history the resync rebuilt.
const WAITING_AFTER_A_RESYNC: &str = "hearth-sync-scenario 2\nseed 44307\ndevice \"Lap\" apfs +3600\n\
    mount \"Club\" trash=yes versions=no perms=31 at-start=yes kind=team\n---\n\
    confirm \"Lap\"\nweb create \"Club/f\" c5\nsettle\nfault \"Lap\" db-deleted\nconfirm \"Lap\"\nsettle\n\
    fault \"Lap\" offline\n\"Lap\" mkdir \"n1\"\n\"Lap\" create \"n1/n2\" c246\n\
    admin mount-move \"Club\" \"n1\"\nsettle\n";

/// Note 5's scoping by time, pinned (the thirteenth review's mutant
/// `waiting-rows-any-time`: rows excused after any resync without
/// history, also one before the folder began to wait, and
/// `review12_note_5_*` passed with it, the dropped row being reported by
/// another checker too): a resync before the wait excuses nothing, and
/// I8's own rule reports the dropped row.
#[test]
fn review13_a_resync_before_the_wait_excuses_no_dropped_row() {
    let t = with_row(WAITING_AFTER_A_RESYNC, None);
    let found = check_trace(&t, &CheckConfig::plan_defaults());
    assert!(
        found.iter().any(|v| v.guarantee == Guarantee::I8
            && v.path.as_deref() == Some("Club/f")
            && v.expected.starts_with("the synced tree to record")),
        "{}",
        all_found(&t)
    );
}
