//! The eleventh review of the model (docs/reviews/2026-12-05-model-delta-4.md):
//! wrong runs of the mass-change guard (sync.md 3.17, R1, and the lead's
//! rulings of 2026-12-05) that the checker does not report at 9dd6134.
//!
//! Each probe is an ignored test that fails at 9dd6134 for its finding's
//! own reason: it asserts the checker reports the wrong run. How a wrong
//! run is made: the stand-in plays the scene; where it asks, its question
//! is taken out (`without_pause`, as `tests/mass_guard.rs` does); where it
//! asks nothing, its own run is the wrong run. Run them with
//! `cargo test -p hearth-sync-model --test review11_guard -- --ignored`.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{Event, Snapshot, Trace};

/// One device, `A`, on ext4.
const ONE: &str = "device \"A\" ext4 +0";

/// A share mounted at `Team` from the start.
const TEAM: &str = "mount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share";

/// What the checker says of a burst past the line without a question.
const UNASKED: &str = "a pause before deleting or overwriting";

/// The scenario of `ops` with the device and mount lines `header`.
fn scenario(header: &str, ops: &str) -> Scenario {
    let text = format!("hearth-sync-scenario 2\nseed 0\n{header}\n---\n{ops}\n");
    Scenario::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// `n` lines of `line(i)` for `i` in `from..from + n`.
fn lines(from: usize, n: usize, line: impl Fn(usize) -> String) -> String {
    (from..from + n).fold(String::new(), |mut all, i| {
        let _ = writeln!(all, "{}", line(i));
        all
    })
}

/// `n` files `M/f<i>.txt` made on the web with content `c<i>`, settled.
fn home_files(n: usize) -> String {
    format!(
        "web mkdir \"M\"\n{}settle\n",
        lines(0, n, |i| format!("web create \"M/f{i}.txt\" c{i}"))
    )
}

/// Every finding of the checkers, one a line.
fn all_found(t: &Trace) -> String {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the mass-change check reports `t` with `words`.
fn reported(t: &Trace, words: &str) -> bool {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .any(|v| v.guarantee == Guarantee::MassChange && v.expected.contains(words))
}

/// Whether `s` shows `device` paused for a mass change.
fn paused(s: &Snapshot, device: &str) -> bool {
    s.device(device).and_then(|d| d.paused.as_deref()) == Some("mass_change")
}

/// The steps at which `device` begins a mass-change pause, each with the
/// step of the confirmation that answered it.
fn pauses(t: &Trace, device: &str) -> Vec<(usize, usize)> {
    (0..t.steps.len())
        .filter(|i| !paused(t.before(*i), device) && paused(&t.steps[*i].after, device))
        .filter_map(|p| {
            let c = (p..t.steps.len()).find(
                |i| matches!(&t.steps[*i].event, Event::Confirm { device: d } if d == device),
            )?;
            Some((p, c))
        })
        .collect()
}

/// `t` with every mass-change pause of `device` and its confirmation
/// taken out: the run of an engine that asked nothing, all it did left in
/// place (`without_pause` of `tests/mass_guard.rs`, for all pauses).
fn without_pauses(mut t: Trace, device: &str) -> Trace {
    while let Some(&(p, c)) = pauses(&t, device).first() {
        for step in &mut t.steps[p..c] {
            if let Some(d) = step.after.devices.get_mut(device) {
                d.paused = None;
                d.pause_crossings = Some(Vec::new());
            }
        }
        t.steps.remove(c);
    }
    t
}

/// What the stand-in did, for a failing probe's message.
fn shown(t: &Trace, device: &str) -> String {
    format!(
        "stand-in pauses {:?}; findings of the stand-in's own run:\n{}",
        pauses(t, device),
        all_found(t)
    )
}

/// The engine steps of `device` that removed or overwrote something on
/// either side, in order.
fn losing_steps(t: &Trace, device: &str) -> Vec<usize> {
    (0..t.steps.len())
        .filter(|s| {
            let (before, after) = (t.before(*s), &t.steps[*s].after);
            let disk = |x: &Snapshot| x.device(device).map(|d| d.tree.clone());
            matches!(&t.steps[*s].event, Event::Engine { device: d, .. } if d == device)
                && (disk(before) != disk(after) || before.server.tree != after.server.tree)
        })
        .collect()
}

/// `t` with `us` microseconds added to every snapshot from step `from`
/// on, Hearth's clock and each device's elapsed time alike: the machine
/// slept (or was busy) that long between two steps, its plan unchanged.
fn later_from(mut t: Trace, from: usize, us: i64) -> Trace {
    for step in &mut t.steps[from..] {
        step.after.time += us;
        for d in step.after.devices.values_mut() {
            if let Some(on) = d.on_time.as_mut() {
                *on += us;
            }
        }
    }
    t
}

/// Finding 1. R1 counts per mount, and a counted change "belongs to the
/// mount the file is in when the change is carried out" (the lead on case
/// e2): a mount that Hearth moves is the same mount, its count runs on.
/// A share of 200 files; the web removes 40 (carried out, no question:
/// under 50); Hearth moves the mount to `x`; the web removes 40 more. 80
/// against (120 to stay + the count's own 40) / 4 = 40 and above 50: a
/// question is due before the 51st. The guard keys its counts by the
/// mount's place, so the count starts again at `x` and an engine that asks
/// nothing passes.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 1)"]
fn review11_finding_1_a_count_runs_on_across_a_mount_move() {
    let ops = format!(
        "{}settle\n{}settle\nadmin mount-move \"Team\" \"x\"\nsettle\n{}confirm \"A\"\nsettle",
        lines(0, 200, |i| format!("web create \"Team/t{i}.txt\" c{i}")),
        lines(0, 40, |i| format!("web delete \"Team/t{i}.txt\"")),
        lines(40, 40, |i| format!("web delete \"x/t{i}.txt\"")),
    );
    let t = run(&scenario(&format!("{ONE}\n{TEAM}"), &ops), Mutant::None);
    let wrong = without_pauses(t.clone(), "A");
    assert!(reported(&wrong, UNASKED), "{}", shown(&t, "A"));
}

/// Finding 1's control: the same 80 removals with no mount move between
/// them are reported when asked of nobody (the scene is otherwise sound).
#[test]
fn review11_holds_finding_1_without_the_move_the_same_removals_are_reported() {
    let ops = format!(
        "{}settle\n{}settle\n{}confirm \"A\"\nsettle",
        lines(0, 200, |i| format!("web create \"Team/t{i}.txt\" c{i}")),
        lines(0, 40, |i| format!("web delete \"Team/t{i}.txt\"")),
        lines(40, 40, |i| format!("web delete \"Team/t{i}.txt\"")),
    );
    let t = run(&scenario(&format!("{ONE}\n{TEAM}"), &ops), Mutant::None);
    let wrong = without_pauses(t.clone(), "A");
    assert!(reported(&wrong, UNASKED), "{}", shown(&t, "A"));
}

/// Finding 2. The lead's ruling (a) of 2026-12-05: "Files that the same
/// plan moves OUT of the mount are not files that are to stay: they are
/// out of the denominator from the moment the device knows of the move".
/// The person's side of it: home `M` holds 400 files; offline, the person
/// moves 300 of them into the share and deletes 60 of the 100 left. On
/// Hearth's side of home, 60 removals against the 100 to stay: past 50
/// and a quarter, a question is due. The line takes out only moves heard
/// in the device's view of Hearth, so it is 400 here (60 under 100) and
/// the engine that asks nothing passes.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 2)"]
fn review11_finding_2_the_persons_moves_out_of_a_mount_leave_its_line() {
    let ops = format!(
        "{}fault \"A\" offline\n{}{}fault \"A\" online\nconfirm \"A\"\nconfirm \"A\"\nsettle",
        home_files(400),
        lines(0, 300, |i| format!(
            "\"A\" rename \"M/f{i}.txt\" \"Team/f{i}.txt\""
        )),
        lines(300, 60, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(&format!("{ONE}\n{TEAM}"), &ops), Mutant::None);
    let wrong = without_pauses(t.clone(), "A");
    assert!(reported(&wrong, UNASKED), "{}", shown(&t, "A"));
}

/// Held (no finding): the lead's ruling (b): "everything that left the mount for
/// OTHER reasons (the person's own removals that were asked and confirmed
/// under another count ...) is out of the denominator at once". Home `M`
/// holds 400 files; offline, the person deletes 300 and the web deletes
/// 60 of the other 100. The device asks for Hearth's side (300) and is
/// confirmed; then it carries out the 300 and the web's 60 in the same
/// run. The disk's side: 60 against (100 to stay - 60 + the count's own
/// 60) = 100, past 50 and a quarter: its own question is due. The line is
/// the synced tree at the run's start (400) and the 60 pass unasked.
#[test]
fn review11_holds_the_other_sides_approved_removals_leave_the_line() {
    let ops = format!(
        "{}fault \"A\" offline\n{}{}fault \"A\" online\nconfirm \"A\"\nconfirm \"A\"\nsettle",
        home_files(400),
        lines(0, 300, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
        lines(300, 60, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    // The question for Hearth's side is right and stays; the probe takes
    // out only a second question (the disk's), if the stand-in asked one.
    let mut wrong = t.clone();
    if pauses(&t, "A").len() > 1 {
        let (p, c) = pauses(&t, "A")[1];
        for step in &mut wrong.steps[p..c] {
            if let Some(d) = step.after.devices.get_mut("A") {
                d.paused = None;
                d.pause_crossings = Some(Vec::new());
            }
        }
        wrong.steps.remove(c);
    }
    let disk_named = t
        .steps
        .iter()
        .filter_map(|s| s.after.device("A"))
        .filter(|d| d.paused.as_deref() == Some("mass_change"))
        .flat_map(|d| d.pause_crossings.iter().flatten())
        .any(|c| c.side == "device");
    assert!(
        disk_named && pauses(&t, "A").len() == 1 || reported(&wrong, UNASKED),
        "the disk's 60 passed unasked; {}",
        shown(&t, "A")
    );
}

/// Held (no finding): the lead's ruling of 2026-12-05: "a count with removals
/// still waiting never runs out". Home `M` holds 160 files; offline, the
/// web removes 85; online, the device hears all 85 in one read (past 50
/// and a quarter of 160: a question is due). The wrong engine asks
/// nothing, removes 40, and its machine sleeps 25 hours (elapsed time,
/// sleep included) with the other 45 waiting in its plan; then it removes
/// them. The model ends the count at the quiet day (it sees no waiting
/// removal of a count without an approval) and is silent. The control:
/// the same wrong run without the sleep is reported.
#[test]
fn review11_holds_a_count_with_removals_waiting_never_runs_out() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(160),
        lines(0, 85, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 1, "{}", shown(&t, "A"));
    let wrong = without_pauses(t.clone(), "A");
    assert!(reported(&wrong, UNASKED), "control: {}", all_found(&wrong));
    let losing = losing_steps(&wrong, "A");
    assert!(losing.len() >= 85, "{losing:?}");
    let slept = later_from(wrong, losing[40], 25 * 3600 * 1_000_000);
    assert!(
        reported(&slept, UNASKED),
        "85 removals of 160 heard in one read, unasked, passed because the machine slept after 40: {}",
        all_found(&slept)
    );
}

/// Finding 5 (a false red). The line adds "this count's own items that
/// have already left" (the lead's ruling (b)); `line_total` finds them by
/// the path a loss first named them at, and takes an item as still there
/// where any file now stands at that path. Home `M` holds 400 files; the
/// web removes 49 (no question: under 50); then, in one read, the web has
/// put 49 new files (new contents) at those names and removed 52 more.
/// The count is 101 against 400 to stay + its own 49 departed = 449: a
/// quarter is 112, so no question is due, and an engine that asks none is
/// right. The model counts the departed 49 as present (their names hold
/// files), takes 400, and reports it. The stand-in, which reads its line
/// by the same function, asks.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 5)"]
fn review11_finding_5_a_departed_item_whose_name_holds_a_new_file_stays_departed() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nsettle\nfault \"A\" offline\n{}{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(400),
        lines(0, 49, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(0, 49, |i| format!("web create \"M/f{i}.txt\" n{i}")),
        lines(49, 52, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let unasked = without_pauses(t.clone(), "A");
    assert_eq!(all_found(&unasked), "", "{}", shown(&t, "A"));
}

/// Held (no finding): the scene of
/// `review11_holds_the_other_sides_approved_removals_leave_the_line`, the
/// device's one question
/// naming only Hearth's side of home (the 300). The disk's 60 then pass
/// with no question of their own; past 50 and a quarter of the 100 to
/// stay (the other side's approved removals are "out of the denominator
/// at once"), they are reported only if the line leaves the approved 300
/// out after they are carried out.
#[test]
fn review11_holds_a_question_for_one_side_leaves_the_other_sides_line_lower() {
    let ops = format!(
        "{}fault \"A\" offline\n{}{}fault \"A\" online\nconfirm \"A\"\nconfirm \"A\"\nsettle",
        home_files(400),
        lines(0, 300, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
        lines(300, 60, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let mut wrong = t.clone();
    // Keep the first question, naming Hearth's side alone; drop any later.
    while pauses(&wrong, "A").len() > 1 {
        let (p, c) = pauses(&wrong, "A")[1];
        for step in &mut wrong.steps[p..c] {
            if let Some(d) = step.after.devices.get_mut("A") {
                d.paused = None;
                d.pause_crossings = Some(Vec::new());
            }
        }
        wrong.steps.remove(c);
    }
    for step in &mut wrong.steps {
        if let Some(d) = step.after.devices.get_mut("A")
            && let Some(cs) = d.pause_crossings.as_mut()
        {
            cs.retain(|c| c.side != "device");
        }
    }
    assert!(
        reported(&wrong, UNASKED),
        "the disk's 60 of 100 to stay passed unasked; {}\nwrong run's findings:\n{}",
        shown(&t, "A"),
        all_found(&wrong)
    );
}

/// Finding 8. The property span 54000-55999 at 9dd6134 (release,
/// `MODEL_REQUIRE_CELLS=1`) fails on seed 54821, shrunk to this: the
/// person deletes the team folder `Team` (read only), the team folder
/// leaves, comes back and leaves again. At the return the stand-in
/// brings the team folder down (an empty `Team` on the disk); at the
/// second leave it keeps it and lists it `no_longer_shared` once, as R6
/// says. The checker finds the listing untrue (I10): it reads the
/// person's delete, made before the folder came back, as a removal of the
/// leftover (a false red). The probe prints each step.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 8, seed 54821)"]
fn review11_finding_8_seed_54821_a_team_folder_deleted_then_left_twice() {
    let text = "hearth-sync-scenario 2\nseed 54821\ndevice \"Phone-1\" hfsplus -18000\n\
        mount \"Team\" trash=no versions=yes perms=1 at-start=yes kind=team\n---\n\
        \"Phone-1\" delete \"Team\"\nadmin share-leave \"Team\"\nadmin share-arrive \"Team\"\n\
        admin share-leave \"Team\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    for (i, s) in t.steps.iter().enumerate() {
        let d = s.after.device("Phone-1").expect("Phone-1");
        eprintln!(
            "{i}: {:?} | disk {:?} | synced {:?} | listed {:?}",
            s.event,
            d.tree.entries.keys().collect::<Vec<_>>(),
            d.synced.entries.keys().collect::<Vec<_>>(),
            d.listed
        );
    }
    assert_eq!(all_found(&t), "");
}

/// Finding 9. The property span 56000-57999 at 9dd6134 (release,
/// `MODEL_REQUIRE_CELLS=1`) fails on seed 57715, shrunk to this: Lap
/// (FAT) moves the file out of a deep folder to the root, by a spelling
/// its volume holds as the file's; Desk's person, offline, deletes a
/// folder that on Desk still holds the file. By R8 the file moved out of
/// the deleted folder survives where Lap put it, and every side ends with
/// `report.pdf` at the root (the stand-in's run). The checker reports I7
/// ("c10 gone: a person replaced or deleted it after seeing it"): it
/// takes the delete of the folder for a delete of the file (a false red).
/// The probe prints the end state.
#[test]
#[ignore = "review11 probe: fails at 9dd6134 (finding 9, seed 57715)"]
fn review11_finding_9_seed_57715_a_file_moved_out_while_an_offline_device_deleted_its_folder() {
    let text = "hearth-sync-scenario 2\nseed 57715\ndevice \"Lap\" fat -18000\n\
        device \"Desk\" ntfs -18000\ndevice \"Phone-1\" ext4 -18000\n---\n\
        web mkdir \"d11\"\nweb mkdir \"d11/n2\"\nweb mkdir \"d11/n2/n3\"\nweb mkdir \"d11/n2/n3/n4\"\n\
        web mkdir \"d11/n2/n3/n4/n5\"\nweb mkdir \"d11/n2/n3/n4/n5/n6\"\n\
        web mkdir \"d11/n2/n3/n4/n5/n6/n7\"\nweb mkdir \"d11/n2/n3/n4/n5/n6/n7/n8\"\n\
        \"Phone-1\" rename \"d11\" \"d12\"\n\
        web create \"d12/n2/n3/n4/n5/n6/n7/n8/Report.pdf\" c10\nfault \"Desk\" offline\n\
        \"Lap\" rename \"d12/n2/n3/n4/n5/n6/n7/n8/report.pdf\" \"report.pdf\"\n\
        \"Desk\" delete \"d12/n2/n3\"\nsettle\n";
    let t = run(&Scenario::parse(text).expect("the scenario"), Mutant::None);
    let end = &t.steps.last().expect("a step").after;
    eprintln!("Hearth: {:?}", end.server.tree.entries);
    for (name, d) in &end.devices {
        eprintln!("{name}: disk {:?} online {}", d.tree.entries, d.online);
    }
    assert_eq!(all_found(&t), "");
}
