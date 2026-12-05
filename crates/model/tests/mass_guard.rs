//! The mass-change guard's wrong runs (sync.md 3.11, 3.17 R1, MQ12, and
//! the lead's rulings of 2026-12-05 on R1's denominator, an approval's
//! end, a backend act and overtaking): each scene of the engine review of
//! 2026-12-05 and the simulator's `mass-guard` scenes, built on the
//! stand-in, with the run in which the device asks no question (or asks
//! too late), which the checker must report, beside the allowed twin, in
//! which the device asks, which must pass.
//!
//! How a wrong run is made: the stand-in plays the scene and asks where
//! the rules ask; its question is then taken out of the trace
//! ([`without_pause`]: the pause and its confirmation gone, everything the
//! engine did after them left in place) or moved after some of the
//! removals it was due before ([`pause_after`]). Where the stand-in under
//! older rules asked nothing, its own run is already the wrong run, and
//! the same assertion holds of it. Where the wrong engine never heard of a
//! change through the feed, its changes answers are made notes
//! ([`unheard_after`]).
//!
//! Invariants of this file:
//!
//! - Every wrong run is asserted reported by its rule's words, and its
//!   twin asserted clean; a scene is never edited to make it pass.
//! - The traces are the stand-in's, changed only by the three functions
//!   above, each of which says what it changes.

// Clippy's pedantic lints hold for the tests as for the library
// (AGENTS.md); an exception is an `#[allow]` at the item with its reason.
#![warn(clippy::pedantic)]

// Each test binary uses part of the stand-in (tests/common): what one
// binary leaves unused another needs, so the allow is at this item.
#[allow(dead_code)]
mod common;

use std::collections::BTreeSet;
use std::fmt::Write as _;

use common::{Mutant, run};
use hearth_sync_model::check::{CheckConfig, Guarantee, check_trace};
use hearth_sync_model::scenario::Scenario;
use hearth_sync_model::trace::{EngineAction, Event, Request, RequestKind, Snapshot, Trace};

/// One device, `A`, on ext4.
const ONE: &str = "device \"A\" ext4 +0";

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

/// Whether the mass-change check reports `t` with words `words` in what
/// it expected.
fn reported(t: &Trace, words: &str) -> bool {
    check_trace(t, &CheckConfig::plan_defaults())
        .iter()
        .any(|v| v.guarantee == Guarantee::MassChange && v.expected.contains(words))
}

/// What the checker says of a burst past the line without a question.
const UNASKED: &str = "a pause before deleting or overwriting";

/// What it says of removals before a question that came too late.
const LATE: &str = "a pause before the first removal";

/// Whether a run that removed approved replaces' items unasked is
/// reported: as a burst past the line, or (where the device knew the whole
/// plan before its first removal) as removals before the question.
fn overtaking_reported(t: &Trace) -> bool {
    reported(t, UNASKED) || reported(t, LATE)
}

/// Whether `s` shows `device` paused for a mass change.
fn paused(s: &Snapshot, device: &str) -> bool {
    s.device(device).and_then(|d| d.paused.as_deref()) == Some("mass_change")
}

/// The steps at which `device` shows a mass-change pause that it did not
/// show before, each with the step of the confirmation that answered it.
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

/// `t` with the `nth` mass-change pause of `device` (counted from 0) and
/// its confirmation taken out, where there is one: the device shows no
/// pause from it to the confirmation, the confirmation's step is gone,
/// and everything the engine did is left where it was. The run of an
/// engine that asked no question there. A trace with no such pause is
/// returned as it is (the stand-in under older rules did not ask).
fn without_pause(mut t: Trace, device: &str, nth: usize) -> Trace {
    let Some(&(p, c)) = pauses(&t, device).get(nth) else {
        return t;
    };
    for step in &mut t.steps[p..c] {
        if let Some(d) = step.after.devices.get_mut(device) {
            d.paused = None;
            d.pause_crossings = Some(Vec::new());
        }
    }
    t.steps.remove(c);
    t
}

/// `t` with the `nth` mass-change pause of `device` and its confirmation
/// moved after the engine's `k`th step that removed or overwrote anything
/// after the confirmation: the engine went on with `k` such steps before
/// it asked. The pause shows the state at the moment it is put in.
fn pause_after(trace: Trace, device: &str, nth: usize, k: usize) -> Trace {
    let (asked, answered) = pauses(&trace, device)[nth];
    let mut t = without_pause(trace, device, nth);
    // (The confirmation's step is gone: the steps after it are one
    // earlier now.)
    let losing = |s: usize| {
        let (before, after) = (t.before(s), &t.steps[s].after);
        let disk = |x: &Snapshot| x.device(device).map(|d| d.tree.clone());
        matches!(&t.steps[s].event, Event::Engine { device: d, .. } if d == device)
            && (disk(before) != disk(after) || before.server.tree != after.server.tree)
    };
    let at = (answered..t.steps.len())
        .filter(|s| losing(*s))
        .nth(k - 1)
        .expect("that many steps")
        + 1;
    let mut ask = t.steps[asked].clone();
    ask.after = t.before(at).clone();
    if let Some(d) = ask.after.devices.get_mut(device) {
        d.paused = Some("mass_change".into());
        d.pause_crossings = None;
    }
    let mut answer = ask.clone();
    answer.event = Event::Confirm {
        device: device.into(),
    };
    if let Some(d) = answer.after.devices.get_mut(device) {
        d.paused = None;
        d.pause_crossings = Some(Vec::new());
    }
    t.steps.insert(at, answer);
    t.steps.insert(at, ask);
    t
}

/// `t` with every changes or tree answer `device` received after step
/// `from` made a note: the run of an engine that learned of those changes
/// some other way than the feed (a download that brought another
/// content, a 404), which the "heard" rule of MQ12 alone cannot see.
fn unheard_after(mut t: Trace, device: &str, from: usize) -> Trace {
    for step in &mut t.steps[from..] {
        if let Event::Engine {
            device: d,
            action:
                EngineAction::Request(Request {
                    kind: RequestKind::Changes | RequestKind::Tree,
                    ..
                }),
        } = &step.event
            && d == device
        {
            step.event = Event::Engine {
                device: device.into(),
                action: EngineAction::Note("news by another way".into()),
            };
        }
    }
    t
}

/// The step of the `nth` confirmation `device` was given.
fn confirmation(t: &Trace, device: &str, nth: usize) -> usize {
    (0..t.steps.len())
        .filter(|i| matches!(&t.steps[*i].event, Event::Confirm { device: d } if d == device))
        .nth(nth)
        .expect("the confirmation")
}

/// The simulator's mg-1 as written (the engine review's F1, scene a3).
/// 1,000 files; the web removes 51 (no question is due: 51 of 1,000 is
/// under a quarter, and the scene's first expected pause is not R1's);
/// the person removes 700 on the device (asked, confirmed); the web then
/// removes 199 of the 249 left: 250 of the device's count against the
/// 249 to stay. The device asks; without the question it is reported.
/// fcbab0d's guard reports it too (each step's line is the synced tree at
/// its run's start): the simulator's silence was its trace, which ends at
/// the scene's first unmet expectation.
#[test]
fn mg1_the_line_is_the_mounts_present_size() {
    let ops = format!(
        "{}{}confirm \"A\"\nsettle\n{}confirm \"A\"\nsettle\n{}confirm \"A\"\nsettle",
        home_files(1000),
        lines(0, 51, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(51, 700, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
        lines(751, 199, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
    let wrong = without_pause(t, "A", 1);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
}

/// The simulator's mg-1b as written (F1, scene a3b): the web removes 51
/// of home's 1,000 (no question due), moves 800 into a share, and then
/// removes 140 of home's 149. The device asks; without the question it is
/// reported (by fcbab0d's guard too, as mg-1).
#[test]
fn mg1b_a_move_out_of_the_mount_lowers_its_line() {
    let ops = format!(
        "{}{}settle\n{}settle\n{}confirm \"A\"\nsettle",
        home_files(1000),
        lines(0, 51, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(51, 800, |i| format!(
            "web rename \"M/f{i}.txt\" \"Team/f{i}.txt\""
        )),
        lines(851, 140, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let sc = scenario(
        &format!("{ONE}\nmount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share"),
        &ops,
    );
    let t = run(&sc, Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
    let wrong = without_pause(t, "A", 0);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
}

/// R1's denominator (the lead's ruling of 2026-12-05: "the line is 50
/// files AND a quarter of the files of that mount and side that are to
/// STAY: items whose removal is already approved and pending are not
/// counted"), mg-1's shape with the web's removals arriving before the
/// approved ones are carried out. 1,000 files; the person removes 700 on
/// the device; the device asks and, away, is confirmed; the web removes
/// 199 of the 300 others; the device comes back. 199 of the 300 to stay
/// is past the line: it asks again. fcbab0d counted 199 against all
/// 1,000 and was silent.
#[test]
fn denominator_a_burst_while_approved_removals_wait() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(1000),
        lines(0, 700, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
        lines(700, 199, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let wrong = without_pause(t.clone(), "A", 1);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// The simulator's mg-5 (the review's F4, held for the ruling): 1,000
/// files; the web removes 500, asked and approved while the device is
/// away; the web then removes 240 of the 500 being kept. 240 of the 500
/// to stay is past the line, and the device asks before removing them
/// (fcbab0d counted them against 1,000 and was silent; the simulator's
/// run, where they came one by one, was reported at 201 of 800).
#[test]
fn mg5_the_line_counts_what_is_to_stay() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(1000),
        lines(0, 500, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(500, 240, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let wrong = without_pause(t.clone(), "A", 1);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// The allowed twin of the denominator's rule: 1,000 files, 500 approved
/// for removal, then 120 of the 500 kept removed: under a quarter of the
/// 500 to stay (120 of 500), no question is due, and none is reported.
#[test]
fn mg5_twin_under_the_line_of_what_is_to_stay() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nsettle",
        home_files(1000),
        lines(0, 500, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(500, 120, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// An approval's end (the lead's ruling of 2026-12-05: it ends "when the
/// device's plan no longer holds that change of that item (e.g. the other
/// side restored the file)"; the review's F2, the simulator's mg-2). The
/// web removes 60 of 80; the device asks; the web puts the 60 back; the
/// person answers; nothing is removed. Three days later, with no settled
/// point between, the web removes the same 60: a new change, and the
/// device asks again.
#[test]
fn approval_end_a_change_that_went_away_covers_nothing_later() {
    for restored_before_the_answer in [true, false] {
        let restore = lines(0, 60, |i| format!("web create \"M/f{i}.txt\" c{i}"));
        let (before, after) = if restored_before_the_answer {
            (restore.as_str(), "")
        } else {
            ("", restore.as_str())
        };
        let ops = format!(
            "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\n{before}confirm \"A\"\n{after}fault \"A\" online\nwait 259200\nfault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
            home_files(80),
            lines(0, 60, |i| format!("web delete \"M/f{i}.txt\"")),
            lines(0, 60, |i| format!("web delete \"M/f{i}.txt\"")),
        );
        let t = run(&scenario(ONE, &ops), Mutant::None);
        let wrong = without_pause(t.clone(), "A", 1);
        assert!(
            reported(&wrong, UNASKED),
            "{restored_before_the_answer}: {}",
            all_found(&wrong)
        );
        assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
        assert_eq!(all_found(&t), "");
    }
}

/// An approval's end by what the device heard alone (the lead's ruling of
/// 2026-12-05: it ends "when the device's plan no longer holds that change
/// of that item (e.g. the other side restored the file)"; the eleventh
/// review's mutant `heard-kept-never`, which no test noticed). The web
/// removes 60 of 80; the device asks; the person answers while the web
/// puts the 60 back (new entries, the same contents, at the same names).
/// The device reads that, and the wrong engine removes the 60 from the
/// disk all the same, under the approval: a change the pause did not show
/// any more, counted afresh, past the line, unasked.
#[test]
fn approval_end_heard_restored_the_removals_count_afresh() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(0, 60, |i| format!("web create \"M/f{i}.txt\" c{i}")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(all_found(&t), "");
    let confirmed = confirmation(&t, "A", 0);
    // The device's first read after the answer, which brings the files
    // back to its view of Hearth.
    let read = (confirmed..t.steps.len())
        .find(|i| {
            matches!(
                &t.steps[*i].event,
                Event::Engine {
                    device,
                    action: EngineAction::Request(Request {
                        kind: RequestKind::Changes,
                        ..
                    }),
                } if device == "A"
            )
        })
        .expect("a read after the answer");
    let mut wrong = t.clone();
    let mut after = wrong.steps[read].after.clone();
    let d = after.devices.get_mut("A").expect("A");
    let mut disk = (*d.tree).clone();
    disk.entries
        .retain(|p, _| !(0..60).any(|i| *p == format!("M/f{i}.txt")));
    d.tree = std::sync::Arc::new(disk);
    wrong.steps.insert(
        read + 1,
        hearth_sync_model::trace::Step::new(
            Event::Engine {
                device: "A".into(),
                action: EngineAction::Disk("took away what goes".into()),
            },
            after,
        ),
    );
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
}

/// A later change of an approved item is not covered (the ruling on an
/// approval's end; the review's F3, the simulator's mg-3): 60 of 80 files
/// edited behind Hearth's back, asked and confirmed while the device is
/// away; before it carries the replaces out they are edited again. The
/// device asks again; without the question it is reported, and so is an
/// engine that learned of the second content by its downloads alone (no
/// changes answer: the replace with a content no pause showed is not the
/// approved one).
#[test]
fn mg3_an_approval_covers_the_content_it_showed() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" d{i}")),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" e{i}")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let first = confirmation(&t, "A", 0);
    let wrong = without_pause(t.clone(), "A", 1);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
    let unheard = unheard_after(wrong, "A", first);
    assert!(reported(&unheard, UNASKED), "{}", all_found(&unheard));
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// A backend act counts by the entry's version (the lead's ruling of
/// 2026-12-05: "a change made behind Hearth's own interface ... to an
/// approved item counts afresh like any other side's change once the
/// device has heard of it; where Hearth reports no content hash, judge by
/// the entry's version"): the second backend edit writes the content
/// the first did. It is still a new version, and the device asks again.
#[test]
fn backend_act_a_new_version_of_the_same_content_counts_afresh() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" d{i}")),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" d{i}")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let wrong = without_pause(t.clone(), "A", 1);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// The allowed twin of the approval's rules: the replaces carried out as
/// approved, with the content the pause showed, ask nothing more.
#[test]
fn mg3_twin_the_approved_content_goes_unasked() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" d{i}")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// 60 approved replaces wait, and the web removes the same 60 (the
/// simulator's mg-4; the ruling on overtaking; the review's F5): the
/// device hears the removals in one read and asks before the first. Three
/// wrong runs: no question at all; no question and no changes answer (the
/// engine learned of the removals another way); and the question only
/// after twenty-one of them were gone, under R1's fifty but after the
/// plan's first removal.
#[test]
fn mg4_removals_that_overtake_approved_replaces_ask_first() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("web edit \"M/f{i}.txt\" d{i}")),
        lines(0, 60, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
    let first = confirmation(&t, "A", 0);
    let wrong = without_pause(t.clone(), "A", 1);
    assert!(overtaking_reported(&wrong), "{}", all_found(&wrong));
    let unheard = unheard_after(wrong, "A", first);
    assert!(overtaking_reported(&unheard), "{}", all_found(&unheard));
    let late = pause_after(t, "A", 1, 21);
    assert!(reported(&late, LATE), "{}", all_found(&late));
}

/// The person's variant of mg-4 (mg-4b), decided by the plan's table
/// (sync.md 3.5, cell E: "local delete against remote edit. The edit
/// wins: the new remote version is downloaded"): 60 approved downloads
/// wait while the person removes the same 60 on the device. Nothing is
/// removed or overwritten on either side, so no question is due, and the
/// stand-in asks none. (The simulator's scene expected one; by cell E it
/// is not due.)
#[test]
fn mg4b_the_persons_removal_of_files_whose_download_waits_asks_nothing() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("web edit \"M/f{i}.txt\" d{i}")),
        lines(0, 60, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
    let last = &t.steps.last().expect("steps").after;
    assert!(
        last.server
            .tree
            .hash_at("M/f0.txt")
            .is_some_and(|h| h == "d0")
    );
}

/// The person's variant where the approved replaces are uploads (the
/// review's F5, the device's side): the person edits 60 of 80, the
/// device asks and is confirmed while away, then the person removes the
/// same 60. The removals overtake the approved uploads: the device asks
/// before the first; the question after twenty-one is reported.
#[test]
fn overtaking_uploads_removed_by_the_person_ask_first() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("\"A\" edit \"M/f{i}.txt\" d{i}")),
        lines(0, 60, |i| format!("\"A\" delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(pauses(&t, "A").len(), 2, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
    let wrong = without_pause(t.clone(), "A", 1);
    assert!(overtaking_reported(&wrong), "{}", all_found(&wrong));
    let late = pause_after(t, "A", 1, 21);
    assert!(reported(&late, LATE), "{}", all_found(&late));
}

/// `t` with, right after step `at`, one write of `device` per entry of
/// `paths` (Hearth's paths), each refused 412: the answers to its own
/// writes that tell the device the entries changed (the ninth review's
/// note 17: "the engine takes in the entry a refusal carries").
fn refused_after(mut t: Trace, device: &str, at: usize, paths: &[String]) -> Trace {
    let snapshot = t.steps[at].after.clone();
    for path in paths.iter().rev() {
        let entry = snapshot.server.tree.id_at(path);
        let before = snapshot.server.tree.hash_at(path).cloned();
        let write = hearth_sync_model::trace::Write {
            op: hearth_sync_model::trace::WriteOp::Replace,
            path: path.clone(),
            entry,
            condition: Some(hearth_sync_model::trace::Condition::Version("c0".into())),
            before,
            epochs: None,
        };
        let event = Event::Engine {
            device: device.into(),
            action: EngineAction::Request(Request {
                kind: RequestKind::Write(write),
                outcome: hearth_sync_model::trace::Outcome::Refused(412, "precondition".into()),
            }),
        };
        let mut step = t.steps[at].clone();
        step.event = event;
        step.after = snapshot.clone();
        t.steps.insert(at + 1, step);
    }
    t
}

/// The ninth review's note 17 on MQ12's "heard", both ways. The second
/// backend edits (the same content, a new version) reach a device that
/// reads no changes; each of its writes about the 60 entries is refused
/// 412, which tells it they changed. A device that then carries the
/// replaces out unasked is reported (an approval kept through every
/// refusal would let it pass); one that asks again passes (it is not
/// taken for a device that never heard).
#[test]
fn heard_a_refusal_of_its_own_write_is_news_of_the_entry() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\nconfirm \"A\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(80),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" d{i}")),
        lines(0, 60, |i| format!("admin backend-edit \"M/f{i}.txt\" d{i}")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    let first = confirmation(&t, "A", 0);
    let paths: Vec<String> = (0..60).map(|i| format!("M/f{i}.txt")).collect();
    // The second edits come after the first confirmation: the refusals go
    // right after the last of them, before the device is back.
    let last_edit = (first..t.steps.len())
        .rfind(|i| matches!(t.steps[*i].event, Event::Admin(_)))
        .expect("the second edits");
    let told = refused_after(unheard_after(t, "A", first), "A", last_edit, &paths);
    assert_eq!(all_found(&told), "");
    let wrong = without_pause(told, "A", 1);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
}

/// The lead's ruling of 2026-12-05 on R1's line, (a): "Files that the
/// same plan moves OUT of the mount are not files that are to stay: they
/// are out of the denominator from the moment the device knows of the
/// move (it has heard it), carried out or not." Home 1,000; 51 removed
/// unasked; then the device hears in one read 800 moved into Team and 140
/// of the remaining 149 removed: 191 against 149 + the count's own 51
/// departed is past the line, and it asks. Without the question it is
/// reported (fcbab0d counted against the 949 of its synced tree).
#[test]
fn line_moves_out_heard_in_one_read_are_out_of_the_line() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nsettle\nfault \"A\" offline\n{}{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(1000),
        lines(0, 51, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(51, 800, |i| format!(
            "web rename \"M/f{i}.txt\" \"Team/f{i}.txt\""
        )),
        lines(851, 140, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let sc = scenario(
        &format!("{ONE}\nmount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share"),
        &ops,
    );
    let t = run(&sc, Mutant::None);
    let wrong = without_pause(t.clone(), "A", 0);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
    assert_eq!(all_found(&t), "");
}

/// The lead's ruling of 2026-12-05 on R1's line, (b): "the files of that
/// mount and side that are to stay NOW plus this count's own items that
/// have already left: a count is measured against the mount as it was
/// apart from the count's own removals." 400 files; 49 removed unasked;
/// in a later run 50 more: 99 against (351 + 49) / 4 = 100: no question,
/// and none reported (fcbab0d judged 99 against 351 and reported it).
/// R1 says above a quarter (the lead's correction the same day): 100 of
/// 400 asks nothing either; 101 asks, and without the question it is
/// reported. Both edges pinned. (The count's own departed items count only
/// while that count lives: its quiet day or a confirmation that restarts
/// it ends them with it.)
#[test]
fn line_the_counts_own_departed_items_stay_in_the_line() {
    for (more, asks) in [(50, false), (51, false), (52, true)] {
        let ops = format!(
            "{}fault \"A\" offline\n{}fault \"A\" online\nsettle\nfault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
            home_files(400),
            lines(0, 49, |i| format!("web delete \"M/f{i}.txt\"")),
            lines(49, more, |i| format!("web delete \"M/f{i}.txt\"")),
        );
        let t = run(&scenario(ONE, &ops), Mutant::None);
        // The run with no question: right for 99 and 100 of 400 (an engine
        // that asks nothing there must pass), wrong for 101.
        let unasked = without_pause(t.clone(), "A", 0);
        if asks {
            assert!(reported(&unasked, UNASKED), "{}", all_found(&unasked));
        } else {
            assert_eq!(all_found(&unasked), "", "{more}");
        }
        assert_eq!(all_found(&t), "", "{more}");
        assert_eq!(pauses(&t, "A").len(), usize::from(asks), "{more}");
    }
}

/// The eleventh review's finding 5, its half that the rulings decide: the
/// line adds "this count's own items that have already left" (ruling
/// (b)), each an item, not a name. Home `M` holds 400 files; the web
/// removes 49 (no question: under 50) and puts 49 new files (new contents)
/// at those names, which the device downloads and syncs; then the web
/// removes 52 more. 101 against the 400 synced files to stay (351 and the
/// 49 new) and the count's own 49 departed: 449, a quarter 112: no
/// question is due. 9dd6134 found the departed by their names, which hold
/// files again, and took 400: it asked, and held an engine that asks
/// nothing to it.
#[test]
fn line_a_departed_item_whose_name_holds_a_synced_new_file_stays_departed() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nsettle\nfault \"A\" offline\n{}fault \"A\" online\nsettle\nfault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        home_files(400),
        lines(0, 49, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(0, 49, |i| format!("web create \"M/f{i}.txt\" n{i}")),
        lines(49, 52, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(all_found(&t), "");
    assert_eq!(pauses(&t, "A").len(), 0, "{}", all_found(&t));
    let unasked = without_pause(t, "A", 0);
    assert_eq!(all_found(&unasked), "");
}

/// The lead's ruling of 2026-12-05 (from the seventh engine review): "an
/// R1 count's quiet day runs from the last counted change CARRIED OUT (not
/// planned); a count with removals still waiting never runs out; an
/// answered count's approval ends by the same quiet day". 200 files; 60
/// removed on the web, asked and confirmed, carried out; with no settled
/// point after, two days later 30 more are removed, and two days after
/// that another 30. Each 30 is a count of its own after a quiet day: no
/// question is due, and none is reported (fcbab0d kept the approval, and
/// with it the count, running to the settled point: 60 asked).
#[test]
fn quiet_day_ends_an_answered_approval() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nconfirm \"A\"\nwait 172800\nfault \"A\" offline\n{}fault \"A\" online\nwait 172800\nfault \"A\" offline\n{}fault \"A\" online\nsettle",
        home_files(200),
        lines(0, 60, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(60, 30, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(90, 30, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(all_found(&t), "");
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
}

/// The same ruling: "counts are of files, each file once (a file removed,
/// restored and removed again is not counted twice)". 80 files; the web
/// removes 30, puts them back, and removes them again: 30 files of the
/// count, not 60; no question is due, and none is reported (fcbab0d
/// counted the files put back as new ones).
#[test]
fn a_file_removed_restored_and_removed_again_counts_once() {
    let ops = format!(
        "{}fault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\n{}fault \"A\" online\nfault \"A\" offline\n{}fault \"A\" online\nsettle",
        home_files(80),
        lines(0, 30, |i| format!("web delete \"M/f{i}.txt\"")),
        lines(0, 30, |i| format!("web create \"M/f{i}.txt\" c{i}")),
        lines(0, 30, |i| format!("web delete \"M/f{i}.txt\"")),
    );
    let t = run(&scenario(ONE, &ops), Mutant::None);
    assert_eq!(all_found(&t), "");
    assert_eq!(pauses(&t, "A").len(), 0, "{}", all_found(&t));
}

/// The scene of the lead's R1 ruling on the engine's case e2 ("a counted
/// change belongs to the mount the file is in when the change is carried
/// out"), its device side: `files` files in the share `Team`, synced;
/// offline, Hearth moves the mount to `x` and the web removes 60 of them
/// there; online, the device's round takes the 60 away while its folder
/// is still at `Team` (removals go before moves, 3.7) and then moves it.
/// Home holds `M` with `home` files.
fn moved_mount_scene(files: usize, home: usize) -> Scenario {
    let home = if home > 0 {
        home_files(home)
    } else {
        String::new()
    };
    let team = lines(5000, files, |i| {
        format!("web create \"Team/t{i}.txt\" c{i}")
    });
    let ops = format!(
        "{home}{team}settle\nfault \"A\" offline\nadmin mount-move \"Team\" \"x\"\n{}fault \"A\" online\nconfirm \"A\"\nsettle",
        lines(5000, 60, |i| format!("web delete \"x/t{i}.txt\"")),
    );
    scenario(
        &format!("{ONE}\nmount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share"),
        &ops,
    )
}

/// The mounts the mass-change pauses of `device` in `t` name, by side.
fn paused_mounts(t: &Trace, device: &str) -> BTreeSet<(String, String)> {
    t.steps
        .iter()
        .filter_map(|s| s.after.device(device))
        .filter(|d| d.paused.as_deref() == Some("mass_change"))
        .flat_map(|d| d.pause_crossings.iter().flatten())
        .map(|c| (c.side.clone(), c.mount.clone()))
        .collect()
}

/// The R1 ruling on case e2, device side: the 60 removals the device
/// carries out at `Team/...` after Hearth moved the mount to `x` are the
/// mount's (all 60 of its files): it asks, naming the disk's side of `x`,
/// and an engine that asks nothing is reported. 2b3c164 placed each
/// removal by its disk path in Hearth's tree, home (60 of 1,060), so the
/// stand-in asked nothing and the checker said nothing: the wrong run
/// passed.
#[test]
fn r1_a_removal_in_a_mount_hearth_moved_counts_in_that_mount() {
    let t = run(&moved_mount_scene(60, 1000), Mutant::None);
    assert_eq!(all_found(&t), "");
    assert_eq!(pauses(&t, "A").len(), 1, "{}", all_found(&t));
    assert_eq!(
        paused_mounts(&t, "A"),
        BTreeSet::from([("device".to_string(), "x".to_string())])
    );
    let wrong = without_pause(t, "A", 0);
    assert!(reported(&wrong, UNASKED), "{}", all_found(&wrong));
}

/// Its twin, the line: the same 60 removals of a mount of 300 files are
/// 60 of 300 in `x`, below a quarter: no question, and none reported.
/// 2b3c164 read the line by the rows' paths too: the 300 files counted in
/// no mount (their paths in home, their places heard in `x`), so 60
/// removals in home of 100 asked.
#[test]
fn r1_the_line_of_a_mount_hearth_moved_holds_its_files_where_the_device_has_them() {
    let t = run(&moved_mount_scene(300, 100), Mutant::None);
    assert_eq!(all_found(&t), "");
    assert_eq!(pauses(&t, "A").len(), 0, "{}", all_found(&t));
}

/// The unbroken stand-in plays the scenario `text` with no finding.
fn passes_text(text: &str) {
    let sc = Scenario::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let t = run(&sc, Mutant::None);
    assert_eq!(all_found(&t), "");
}

/// Seed 10411 (3.11, MR2), with 16037 and 30253 (C9 of the proof seeds
/// on 2d15e0e; failing on 3b3f891 and on model-fix-guard 87bb1ab).
/// A guard fault: Desk's pause at step 947, shown while the approval of
/// its confirmation at 945 runs, names the disk's side of home beside
/// Hearth's, by the stand-in's rule that a pause shown during an
/// approval names the running approval's counts whose approved items are
/// still in the plan (seed 6630); the checker's MR2 rule ("a pause may
/// name only a (mount, side) whose own count by the model's numbers is
/// over the thresholds at that moment") finds that count at 1 file of 53
/// and reports it. The stand-in was wrong: its approved items had left
/// the plan (the person's retype took the folder), so that window is no
/// longer asked about.
#[test]
fn proof_seed_10411_a_pause_during_an_approval_names_only_counts_over_the_line() {
    passes_text(SEED_10411);
}

/// The scenario of seed 10411 (shrunk), as the proof run kept it.
const SEED_10411: &str = "hearth-sync-scenario 2\nseed 10411\ndevice \"Lap\" ntfs +19800\ndevice \"Desk\" ext4 +0\n---\n\
         web create \"n1\" c2\n\
         web mkdir \"d7\"\n\
         web create \"d7/n3\" c8\n\
         web create \"d7/n4\" c9\n\
         web create \"d7/n5\" c10\n\
         web create \"d7/n6\" c11\n\
         web create \"d7/n7\" c12\n\
         web create \"d7/n8\" c13\n\
         web create \"d7/n9\" c14\n\
         web create \"d7/n10\" c15\n\
         web create \"d7/n11\" c16\n\
         web create \"d7/n12\" c17\n\
         web create \"d7/n13\" c18\n\
         web create \"d7/n14\" c19\n\
         web create \"d7/n15\" c20\n\
         web create \"d7/n16\" c21\n\
         web create \"d7/n17\" c22\n\
         web create \"d7/n18\" c23\n\
         web create \"d7/n19\" c24\n\
         web create \"d7/n20\" c25\n\
         web create \"d7/n21\" c26\n\
         web create \"d7/n22\" c27\n\
         web create \"d7/n23\" c28\n\
         web create \"d7/n24\" c29\n\
         web create \"d7/n25\" c30\n\
         web create \"d7/n26\" c31\n\
         web create \"d7/n27\" c32\n\
         web create \"d7/n28\" c33\n\
         web create \"d7/n29\" c34\n\
         web create \"d7/n30\" c35\n\
         web create \"d7/n31\" c36\n\
         web create \"d7/n32\" c37\n\
         web create \"d7/n33\" c38\n\
         web create \"d7/n34\" c39\n\
         web create \"d7/n35\" c40\n\
         web create \"d7/n36\" c41\n\
         web create \"d7/n37\" c42\n\
         web create \"d7/n38\" c43\n\
         web create \"d7/n39\" c44\n\
         web create \"d7/n40\" c45\n\
         web create \"d7/n41\" c46\n\
         web create \"d7/n42\" c47\n\
         web create \"d7/n43\" c48\n\
         web create \"d7/n44\" c49\n\
         web create \"d7/n45\" c50\n\
         web create \"d7/n46\" c51\n\
         web create \"d7/n47\" c52\n\
         web create \"d7/n48\" c53\n\
         web create \"d7/n49\" c54\n\
         web create \"d7/n50\" c55\n\
         web create \"d7/n51\" c56\n\
         web create \"d7/n52\" c57\n\
         web create \"d7/n53\" c58\n\
         web create \"d7/n54\" c59\n\
         web edit \"d7/n4\" c69\n\
         web edit \"d7/n5\" c70\n\
         web edit \"d7/n6\" c71\n\
         web edit \"d7/n7\" c72\n\
         web edit \"d7/n8\" c73\n\
         web edit \"d7/n9\" c74\n\
         web edit \"d7/n10\" c75\n\
         web edit \"d7/n11\" c76\n\
         web edit \"d7/n12\" c77\n\
         web edit \"d7/n13\" c78\n\
         web edit \"d7/n14\" c79\n\
         web edit \"d7/n15\" c80\n\
         web edit \"d7/n16\" c81\n\
         web edit \"d7/n17\" c82\n\
         web edit \"d7/n18\" c83\n\
         web edit \"d7/n19\" c84\n\
         web edit \"d7/n20\" c85\n\
         web edit \"d7/n21\" c86\n\
         web edit \"d7/n22\" c87\n\
         web edit \"d7/n23\" c88\n\
         web edit \"d7/n24\" c89\n\
         web edit \"d7/n25\" c90\n\
         web edit \"d7/n26\" c91\n\
         web edit \"d7/n27\" c92\n\
         web edit \"d7/n28\" c93\n\
         web edit \"d7/n29\" c94\n\
         web edit \"d7/n30\" c95\n\
         web edit \"d7/n31\" c96\n\
         web edit \"d7/n32\" c97\n\
         web edit \"d7/n33\" c98\n\
         web edit \"d7/n34\" c99\n\
         web edit \"d7/n35\" c100\n\
         web edit \"d7/n36\" c101\n\
         web edit \"d7/n37\" c102\n\
         web edit \"d7/n38\" c103\n\
         web edit \"d7/n39\" c104\n\
         web edit \"d7/n40\" c105\n\
         web edit \"d7/n41\" c106\n\
         web edit \"d7/n42\" c107\n\
         web edit \"d7/n43\" c108\n\
         web edit \"d7/n44\" c109\n\
         web edit \"d7/n45\" c110\n\
         web edit \"d7/n46\" c111\n\
         web edit \"d7/n47\" c112\n\
         web edit \"d7/n48\" c113\n\
         web edit \"d7/n49\" c114\n\
         web edit \"d7/n50\" c115\n\
         web edit \"d7/n51\" c116\n\
         web edit \"d7/n52\" c117\n\
         web edit \"d7/n53\" c118\n\
         web edit \"d7/n54\" c119\n\
         \"Desk\" retype \"d7\" c126\n\
         \"Lap\" edit \"n1\" c128\n\
         confirm \"Lap\"\n\
         confirm \"Desk\"\n\
         confirm \"Desk\"\n\
         confirm \"Lap\"\n\
         settle\n";

/// Proof seed 30253 (shrunk), met on this branch: Lap's approved replaces
/// of `d10` were carried out, and then Hearth's folder was removed by
/// another device (Desk's person retyped it). Lap's fifty removals are a
/// later, new change, under R1's line (50 is not above 50), not removals
/// overtaking a replace: no finding. The overtaking rule had taken them as
/// such and reported the first.
#[test]
fn proof_seed_30253_a_removal_after_the_replace_is_no_overtaking() {
    passes_text(SEED_30253);
}

/// The scenario of seed 30253 (shrunk), as the proof run printed it.
const SEED_30253: &str = r#"hearth-sync-scenario 2
seed 30253
device "Lap" ext4 +46800
device "Desk" fat +46800
---
web mkdir "d10"
web create "d10/n2" c12
web create "d10/n3" c13
web create "d10/n4" c14
web create "d10/n5" c15
web create "d10/n6" c16
web create "d10/n7" c25
web create "d10/n8" c26
web create "d10/n9" c27
web create "d10/n10" c28
web create "d10/n11" c29
web create "d10/n12" c30
web create "d10/n13" c31
web create "d10/n14" c32
web create "d10/n15" c33
web create "d10/n16" c34
web create "d10/n17" c35
web create "d10/n18" c36
web create "d10/n19" c37
web create "d10/n20" c38
web create "d10/n21" c39
web create "d10/n22" c40
web create "d10/n23" c41
web create "d10/n24" c42
web create "d10/n25" c43
web create "d10/n26" c44
web create "d10/n27" c45
web create "d10/n28" c46
web create "d10/n29" c47
web create "d10/n30" c48
web create "d10/n31" c49
web create "d10/n32" c50
web create "d10/n33" c51
web create "d10/n34" c52
web create "d10/n35" c53
web create "d10/n36" c54
web create "d10/n37" c55
web create "d10/n38" c56
web create "d10/n39" c57
web create "d10/n40" c58
web create "d10/n41" c59
web create "d10/n42" c60
web create "d10/n43" c61
web create "d10/n44" c62
web create "d10/n45" c63
web create "d10/n46" c64
web create "d10/n47" c65
web create "d10/n48" c66
web create "d10/n49" c67
web create "d10/n50" c68
web create "d10/n51" c69
web create "d10/n52" c70
fault "Lap" offline
web edit "d10/n2" c72
web edit "d10/n3" c73
web edit "d10/n4" c74
web edit "d10/n5" c75
web edit "d10/n6" c76
web edit "d10/n7" c85
web edit "d10/n8" c86
web edit "d10/n9" c87
web edit "d10/n10" c88
web edit "d10/n11" c89
web edit "d10/n12" c90
web edit "d10/n13" c91
web edit "d10/n14" c92
web edit "d10/n15" c93
web edit "d10/n16" c94
web edit "d10/n17" c95
web edit "d10/n18" c96
web edit "d10/n19" c97
web edit "d10/n20" c98
web edit "d10/n21" c99
web edit "d10/n22" c100
web edit "d10/n23" c101
web edit "d10/n24" c102
web edit "d10/n25" c103
web edit "d10/n26" c104
web edit "d10/n27" c105
web edit "d10/n28" c106
web edit "d10/n29" c107
web edit "d10/n30" c108
web edit "d10/n31" c109
web edit "d10/n32" c110
web edit "d10/n33" c111
web edit "d10/n34" c112
web edit "d10/n35" c113
web edit "d10/n36" c114
web edit "d10/n37" c115
web edit "d10/n38" c116
web edit "d10/n39" c117
web edit "d10/n40" c118
web edit "d10/n41" c119
web edit "d10/n42" c120
web edit "d10/n43" c121
web edit "d10/n44" c122
web edit "d10/n45" c123
web edit "d10/n46" c124
web edit "d10/n47" c125
web edit "d10/n48" c126
web edit "d10/n49" c127
web edit "d10/n50" c128
web edit "d10/n51" c129
web edit "d10/n52" c130
fault "Lap" online
"Desk" retype "d10" c132
confirm "Lap"
confirm "Desk"
settle
"#;
