//! The judges, shown to see what they are for: the world is broken on
//! purpose (`run::Sabotage`) and the run must end with the finding, at
//! the step, that the breach deserves. Each test also runs the same
//! scenario unbroken, which must pass: so the finding is the judge's
//! answer to the breach and to nothing else.
//!
//! Findings 8 and 9 of the review: the step a process dies in and the
//! first step after a deleted database are judged; an unsynced file
//! put in the computer's trash is found.

use std::fmt::Write as _;

use hearth_sync_sim::record::NoRecorder;
use hearth_sync_sim::run::{Judge, RunConfig, RunReport, Sabotage, run};
use hearth_sync_sim::scenario::Scenario;

fn scenario(ops: &str) -> Scenario {
    Scenario::parse(&format!(
        "hearth-sync-scenario 1\nseed 3\ndevice \"Lap\" ext4 +0\n---\n{ops}"
    ))
    .expect("the test's scenario parses")
}

fn play(sc: &Scenario, sabotage: Option<Sabotage>) -> RunReport {
    let cfg = RunConfig {
        sabotage,
        ..RunConfig::named()
    };
    run(sc, &cfg, &mut NoRecorder)
}

/// A file made while offline is on this device only. A process then dies
/// at a disk call.
const DIES: &str = "settle\nfault \"Lap\" offline\n\"Lap\" create \"a\" c1\nrun 30\n\
                    fault \"Lap\" crash 1\nrun 10\nsettle\n";

#[test]
fn the_step_a_process_dies_in_is_judged() {
    let sc = scenario(DIES);
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    assert_eq!(clean.deaths.len(), 1, "the process dies once");
    let broken = play(&sc, Some(Sabotage::RemoveAtDeath("a".into())));
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("I1", Judge::World)
    );
    assert_eq!(first.path.as_deref(), Some("a"));
    assert_eq!(
        Some(&first.tick),
        broken.deaths.first(),
        "found in the very step the process died in"
    );
    // The same breach is also an overwrite of unsynced content.
    assert!(
        broken
            .findings
            .iter()
            .any(|f| f.guarantee == "I2" && f.judge == Judge::World)
    );
}

#[test]
fn the_step_the_power_is_cut_in_is_judged() {
    let sc = scenario(&DIES.replace("crash 1", "power-cut 1"));
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(&sc, Some(Sabotage::RemoveAtDeath("a".into())));
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("I1", Judge::World)
    );
    assert_eq!(Some(&first.tick), broken.deaths.first());
}

#[test]
fn the_first_step_after_a_deleted_database_is_judged() {
    let sc = scenario(
        "settle\nfault \"Lap\" offline\n\"Lap\" create \"a\" c1\nrun 30\n\
         fault \"Lap\" db-deleted\nrun 10\nsettle\n",
    );
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(&sc, Some(Sabotage::RemoveAfterLostDatabase("a".into())));
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("I1", Judge::World)
    );
    assert_eq!(first.path.as_deref(), Some("a"));
}

/// I2 since R52: an unsynced file is never left only in the computer's
/// trash. An engine that trashes it unexamined, with no conflict copy, is
/// found at that step.
#[test]
fn an_unsynced_file_put_in_the_computers_trash_is_found() {
    let sc = scenario("settle\nfault \"Lap\" offline\n\"Lap\" create \"a\" c1\nrun 20\nsettle\n");
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(&sc, Some(Sabotage::TrashAfter(0, "a".into())));
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("I2", Judge::World)
    );
    assert_eq!(first.path.as_deref(), Some("a"));
}

/// The lead's ruling MQ5: a person's own file at an engine name is
/// outside sync, and an engine that removes it is found (I1), as is one
/// that moves it anywhere but `recovered/` (I10). The same file left
/// alone passes: never sent, never listed, still on the device.
#[test]
fn a_persons_own_file_at_an_engine_name_is_never_removed() {
    let sc = scenario(
        "\"Lap\" create \"n1.hearthtmp\" c1\nsettle\nrun 4\nexpect device \"Lap\" \"n1.hearthtmp\" file c1\nexpect hearth \"n1.hearthtmp\" absent\nexpect lists-nothing \"Lap\"\nsettle\n",
    );
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    for (sabotage, guarantee) in [
        (Sabotage::RemoveAfter(0, "n1.hearthtmp".into()), "I1"),
        (Sabotage::TrashAfter(0, "n1.hearthtmp".into()), "I10"),
    ] {
        let broken = play(&sc, Some(sabotage));
        let first = broken.findings.first().expect("the breach is found");
        assert_eq!(
            (first.guarantee.as_str(), first.judge, first.path.as_deref()),
            (guarantee, Judge::World, Some("n1.hearthtmp")),
            "{}",
            broken.summary(5)
        );
    }
}

/// Finding 28 of the review: a numbered fault that never happens is a
/// finding of a named scenario, and is only counted in a generated one.
#[test]
fn a_fault_that_never_happens_is_found_in_a_named_scenario() {
    let sc = scenario("settle\nfault \"Lap\" power-cut 5000\nsettle\n");
    let named = play(&sc, None);
    let first = named.findings.first().expect("the unmet fault is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("scenario", Judge::Run)
    );
    assert_eq!((named.faults_armed, named.faults_fired), (1, 0));
    let generated = run(&sc, &RunConfig::generated(), &mut NoRecorder);
    assert!(!generated.failed());
    assert_eq!((generated.faults_armed, generated.faults_fired), (1, 0));
}

/// Finding 28 again: a fault armed on the line before `settle` is met
/// while settling, not cleared.
#[test]
fn a_fault_armed_before_settle_happens_while_settling() {
    let sc = scenario(
        "\"Lap\" create \"big\" c8\nfault \"Lap\" power-cut 9\nfault \"Lap\" drop 2\nsettle\n",
    );
    let r = play(&sc, None);
    assert!(!r.failed(), "{}", r.summary(5));
    assert_eq!((r.faults_armed, r.faults_fired), (2, 2));
    assert_eq!(r.deaths.len(), 1);
}

/// Finding 17c of the review: a `confirm` written before the engine has
/// paused answers the pause when it comes.
#[test]
fn a_confirmation_given_early_answers_the_pause_when_it_comes() {
    let mut ops = String::from("web mkdir \"d\"\n");
    for i in 0..60 {
        let _ = writeln!(ops, "web create \"d/m{i}.txt\" c{}", i + 1);
    }
    ops.push_str("settle\n\"Lap\" delete \"d\"\nconfirm \"Lap\"\nsettle\n");
    let r = play(&scenario(&ops), None);
    assert!(!r.failed(), "{}", r.summary(5));
    // Without the confirmation the pause stands, and that is the
    // scenario's defect, not the engine's.
    let unconfirmed = play(&scenario(&ops.replace("confirm \"Lap\"\n", "")), None);
    let first = unconfirmed.findings.first().expect("the pause is reported");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("scenario", Judge::Run)
    );
}

// ----- review N37: each judge, called by the runner, sees its breach -------

/// A file synced both ways, then a second settle.
const SYNCED: &str = "web create \"f.txt\" c1\nsettle\nweb edit \"f.txt\" c2\nsettle\n";

#[test]
fn an_untrue_listing_is_found_by_i10_at_a_settled_point() {
    let sc = scenario(SYNCED);
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(&sc, Some(Sabotage::FalseListing("f.txt".into())));
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge),
        ("I10", Judge::World)
    );
}

#[test]
fn one_losing_version_copied_twice_is_found_by_i9() {
    let sc = scenario(SYNCED);
    let broken = play(&sc, Some(Sabotage::CopyTwiceAfter(5, "f.txt".into())));
    assert!(
        broken
            .findings
            .iter()
            .any(|f| f.guarantee == "I9" && f.judge == Judge::World),
        "{}",
        broken.summary(5)
    );
}

#[test]
fn a_synced_file_whose_bytes_changed_unseen_is_found_by_i5() {
    let sc = scenario(SYNCED);
    let broken = play(&sc, Some(Sabotage::FlipAfter(1, "f.txt".into())));
    assert!(
        broken
            .findings
            .iter()
            .any(|f| f.guarantee == "I5" && f.judge == Judge::World),
        "{}",
        broken.summary(5)
    );
}

/// The world's rule that a person's move is not undone (the end-to-end
/// kill stage's class, races/rename-before-finish-answer-lost): the
/// person renames a synced file, and at the settled point it is back at
/// its old name on the device and on Hearth alike, so the trees agree.
/// Only that rule sees it.
#[test]
fn a_persons_move_put_back_is_found() {
    let sc =
        scenario("web create \"a.txt\" c1\nsettle\n\"Lap\" rename \"a.txt\" \"b.txt\"\nsettle\n");
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(
        &sc,
        Some(Sabotage::UndoMove("a.txt".into(), "b.txt".into())),
    );
    assert!(
        broken.findings.iter().any(|f| f.guarantee == "I8"
            && f.judge == Judge::World
            && f.detail.contains("a person's move undone")),
        "{}",
        broken.summary(5)
    );
}

/// Review 2026-12-01 P7: the same rule for a move made in the web app
/// (N33's own case). The person renames a synced file on the web, and at
/// the settled point the device and Hearth both have it back at its old
/// name, so the trees agree. Only the rule on web moves, by Hearth's
/// entry, sees it.
#[test]
fn a_web_move_put_back_is_found() {
    let sc = scenario("web create \"a.txt\" c1\nsettle\nweb rename \"a.txt\" \"b.txt\"\nsettle\n");
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(
        &sc,
        Some(Sabotage::UndoMove("a.txt".into(), "b.txt".into())),
    );
    assert!(
        broken.findings.iter().any(|f| f.guarantee == "I8"
            && f.judge == Judge::World
            && f.detail.contains("in the web app")),
        "{}",
        broken.summary(5)
    );
}

/// R52 for storage outside the primary store (`outside_removals_trashed`):
/// a synced file of an external mount taken off the disk without going to
/// the computer's trash is found, though Hearth holds the same bytes in
/// home (so I1, which a copy anywhere satisfies, says nothing).
#[test]
fn an_outside_file_removed_without_the_trash_is_found() {
    let sc = Scenario::parse(
        "hearth-sync-scenario 2\nseed 3\ndevice \"Lap\" ext4 +0\n\
         mount \"Ext\" kind=external trash=no versions=no perms=31 at-start=yes\n---\n\
         web create \"Ext/a.txt\" c1\nweb create \"b.txt\" c1\nsettle\n\
         \"Lap\" allow-mount \"Ext\"\nsettle\nrun 30\nweb create \"c.txt\" c2\nsettle\n",
    )
    .expect("the test's scenario parses");
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    // Late in the run: the file has long been downloaded and synced.
    let at = clean.steps - 12;
    let broken = play(&sc, Some(Sabotage::RemoveAfter(at, "Ext/a.txt".into())));
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge, first.path.as_deref()),
        ("R52", Judge::World, Some("Ext/a.txt")),
        "{}",
        broken.summary(5)
    );
}

/// The judge `edge` (`copy_before_delete_across_the_edge`): a file the
/// person moves from home into an external mount is a copy there and a
/// delete here (plan 4.3, contract 9.5). A delete of the home half sent
/// before Hearth holds the content in the external mount is found, though
/// home's trash keeps the bytes (so I1 says nothing): an engine that
/// deletes first leaves the person's file on one device alone, and the
/// reverse move's delete, on the outside storage, is final.
#[test]
fn a_delete_across_the_edge_before_the_copy_is_found() {
    let sc = Scenario::parse(
        "hearth-sync-scenario 2\nseed 3\ndevice \"Lap\" ext4 +0\n\
         mount \"Ext\" kind=external trash=no versions=no perms=31 at-start=yes\n---\n\
         web create \"a.txt\" c1\nweb create \"Ext/e.txt\" c2\nsettle\n\
         \"Lap\" allow-mount \"Ext\"\nsettle\n\
         \"Lap\" rename \"a.txt\" \"Ext/a.txt\"\nsettle\n\
         expect hearth \"Ext/a.txt\" file c1\nexpect hearth \"a.txt\" absent\n",
    )
    .expect("the test's scenario parses");
    let clean = play(&sc, None);
    assert!(!clean.failed(), "{}", clean.summary(5));
    let broken = play(
        &sc,
        Some(Sabotage::DeleteBeforeCopy(
            "a.txt".into(),
            "Ext/a.txt".into(),
        )),
    );
    let first = broken.findings.first().expect("the breach is found");
    assert_eq!(
        (first.guarantee.as_str(), first.judge, first.path.as_deref()),
        ("edge", Judge::World, Some("a.txt")),
        "{}",
        broken.summary(5)
    );
}

/// The twin of `regressions/sim-the-engines-folder-the-person-moved-is-theirs`
/// (the lead's ruling on quick 23547): only what a person's act brings to
/// a real name counts as saved. Bytes the engine itself made visible,
/// never whole (a synced file's byte changed as a download put in place
/// unverified would leave it), are still I4's (the engine's I4 function,
/// given the world's saved contents).
#[test]
fn bytes_the_engine_made_visible_never_whole_are_still_i4() {
    let sc = scenario(SYNCED);
    let broken = play(&sc, Some(Sabotage::FlipAfter(1, "f.txt".into())));
    assert!(
        broken.findings.iter().any(|f| f.guarantee == "I4"),
        "{}",
        broken.summary(5)
    );
}
