//! Scenes of the sixth review (docs/reviews/2026-12-05-core-fixes-6.md),
//! run as `crates/core/src/tests/rc12_probes.rs` (with `mod rc12_probes;`
//! in `tests.rs`) at 4166c7e. Each asserts the end the plan and the
//! rulings give, and prints what it found (`RC12 ...`, run with
//! `--nocapture --test-threads=1`). A scene that fails is a finding of
//! the review; the review's text says which fail at that head.

use super::e54_e61::{many_in_d, run_to_question};
use super::*;
use crate::engine::{Event, PauseReason, StepOutcome};
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

const HOUR: i64 = 3_600_000_000_000;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn sent(w: &World, from: usize, name: &str) -> usize {
    w.remote.log[from..].iter().filter(|r| *r == name).count()
}

fn refuse(w: &mut World, request: &str) {
    w.remote.faults.push_back(Fault::RefuseRequest(
        request.into(),
        403,
        "no_permission".into(),
    ));
}

fn changed(e: &mut Engine<MemStore>, folder: &str) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(&[folder])));
    e.notify(Event::FolderChanged(LocalPath::root()));
}

/// Hours pass, the engine settling at each (the slow timer reads).
fn hours(w: &mut World, e: &mut Engine<MemStore>, n: usize) {
    for _ in 0..n {
        w.clock.advance(HOUR);
        settle(w, e);
    }
}

/// The engine is stopped and started on the same store.
fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("ok")
}

/// Steps until idle or paused without moving the clock.
fn idle_here(w: &mut World, e: &mut Engine<MemStore>) -> Option<PauseReason> {
    for _ in 0..BOUND {
        match e.step(&mut w.env()).expect("no store failure") {
            StepOutcome::Worked => {}
            StepOutcome::Paused(p) => return Some(p),
            StepOutcome::Idle { .. } => {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                match e.step(&mut w.env()).expect("no store failure") {
                    StepOutcome::Worked => {}
                    StepOutcome::Paused(p) => return Some(p),
                    StepOutcome::Idle { .. } => return None,
                }
            }
        }
    }
    panic!("not idle");
}

fn in_folder(w: &World, folder: &str) -> usize {
    let prefix = format!("{folder}/");
    w.fs.user_files()
        .keys()
        .filter(|p| p.starts_with(&prefix))
        .count()
}

// ----- A: the mass-change count (R1; 73796b2, 08746a3) -----

/// An approval whose change went away. The web removes 60 of 80 files;
/// the device asks; the web puts the 60 back (from the trash: the same
/// entries) before the person answers; the person answers; nothing is
/// removed, and the device is at rest with all 80. Three days later the
/// web removes the same 60 again. That is a mass change of today: 60 of
/// 80, more than 50 and more than a quarter, and the last confirmation
/// was for a removal that never happened, three days ago: R1 asks.
#[test]
fn rc12_a1_an_approval_whose_change_went_away_does_not_carry_a_removal_days_later() {
    let mut bad = Vec::new();
    for case in ["restored before the answer", "restored after the answer"] {
        let (mut w, mut e, names) = many_in_d(54_000, 80);
        let ids: Vec<_> = names[..60]
            .iter()
            .map(|nm| w.remote.id_at(&["d", nm.as_str()]).expect("there"))
            .collect();
        for nm in &names[..60] {
            w.remote.client_delete(&["d", nm.as_str()]);
        }
        e.notify(Event::RemoteHint);
        let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
        if case == "restored after the answer" {
            e.approve_mass_change(v.token);
        }
        for id in &ids {
            w.remote.client_restore(id);
        }
        e.notify(Event::RemoteHint);
        if case == "restored before the answer" {
            e.approve_mass_change(v.token);
        }
        settle(&mut w, &mut e);
        let kept = in_folder(&w, "d");
        assert_converged(&w, &e);
        hours(&mut w, &mut e, 72);
        for nm in &names[..60] {
            w.remote.client_delete(&["d", nm.as_str()]);
        }
        e.notify(Event::RemoteHint);
        let asked = run_to_question(&mut w, &mut e);
        println!(
            "RC12 A1 {case}: files kept after the answer {kept}; three days later the same sixty removed on the web: asked {}; files on the disk {}",
            asked.is_some(),
            in_folder(&w, "d")
        );
        if asked.is_none() {
            bad.push(format!(
                "{case}: {} of 80 files removed with no question",
                80 - in_folder(&w, "d")
            ));
        }
    }
    assert!(bad.is_empty(), "R1: {bad:?}");
}

/// The same with a new entry: the web removes 60, the device asks, the
/// 60 are uploaded again by the web under the same names with the same
/// content (new entries), the person answers; days later the web
/// removes them again.
#[test]
fn rc12_a1b_the_same_with_the_files_made_again_as_new_entries() {
    let (mut w, mut e, names) = many_in_d(54_005, 80);
    for nm in &names[..60] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
    for nm in &names[..60] {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
    }
    e.notify(Event::RemoteHint);
    e.approve_mass_change(v.token);
    let first = run_to_question(&mut w, &mut e);
    if let Some(v) = &first {
        e.approve_mass_change(v.token);
        settle(&mut w, &mut e);
    }
    let kept = in_folder(&w, "d");
    assert_converged(&w, &e);
    hours(&mut w, &mut e, 72);
    for nm in &names[..60] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC12 A1b asked again at the answer {}; files kept {kept}; three days later the same sixty removed on the web: asked {}; files on the disk {}",
        first.is_some(),
        asked.is_some(),
        in_folder(&w, "d")
    );
    assert!(
        asked.is_some(),
        "R1: {} of 80 files removed with no question",
        80 - in_folder(&w, "d")
    );
}

/// The line while an approved removal is under way. 1,000 files; the
/// web removes 500; the person confirms; twenty are gone when the web
/// removes 240 of the 500 the person is keeping. 240 of those 500 is
/// nearly half; of the files still on the disk at that moment (the
/// approved ones not yet removed among them) it is under a quarter.
#[test]
fn rc12_a2_the_line_while_an_approved_removal_is_under_way() {
    let (mut w, mut e, names) = many_in_d(54_010, 1000);
    for nm in &names[..500] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let v = run_to_question(&mut w, &mut e).expect("five hundred of a thousand ask");
    e.approve_mass_change(v.token);
    for _ in 0..BOUND {
        if in_folder(&w, "d") <= 980 {
            break;
        }
        let _ = e.step(&mut w.env()).expect("ok");
    }
    let at = in_folder(&w, "d");
    for nm in &names[500..740] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC12 A2 files on the disk when the second removal came {at}; asked {:?}; files on the disk at rest or at the question {}",
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "d")
    );
    assert!(
        asked.is_some(),
        "240 of the 500 files the person kept went with no question (judged against the files an approval was still removing)"
    );
}

/// The line is a quarter of the mount's files "when the plan is made"
/// (R1). A count's denominator is taken at its first crossing of 50
/// and kept. 1,000 files; the web removes 51 (no question; the count
/// takes the thousand). The person then removes 700 on the device, in
/// one go, is asked, and confirms (their own removal, the other side's
/// count). 249 files are left. Then the web removes 199 of the 249:
/// four fifths of the mount. R1 asks.
#[test]
fn rc12_a3_the_line_after_the_mount_shrank_by_what_this_count_did_not_count() {
    let (mut w, mut e, names) = many_in_d(54_020, 1000);
    for nm in &names[..51] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(in_folder(&w, "d"), 949);
    for nm in &names[51..751] {
        w.fs.remove(&["d", nm.as_str()]);
    }
    changed(&mut e, "d");
    let v = run_to_question(&mut w, &mut e).expect("the person's seven hundred ask");
    println!(
        "RC12 A3 the person's own removal asked: {:?}",
        v.items
            .iter()
            .map(|i| (i.side, i.count, i.total))
            .collect::<Vec<_>>()
    );
    e.approve_mass_change(v.token);
    settle(&mut w, &mut e);
    assert_eq!(w.remote.files().len(), 249);
    assert_converged(&w, &e);
    for nm in &names[751..950] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC12 A3 the web removes 199 of the 249 left: asked {:?}; files on the disk {}; counts {:?}",
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "d"),
        e.store()
            .mass_counts()
            .expect("readable")
            .iter()
            .map(|c| (c.side, c.count))
            .collect::<Vec<_>>()
    );
    assert!(
        asked.is_some(),
        "R1: 199 of the mount's 249 files removed from the device with no question"
    );
}

/// The same with no question at all on the way: the files leave the
/// mount by a move the guard does not count (the web moves 800 of them
/// into a share), and then the web removes 140 of home's 149.
#[test]
fn rc12_a3b_the_line_after_files_were_moved_out_of_the_mount() {
    let (mut w, mut e) = setup(54_030, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    let names: Vec<String> = (0..1000).map(|i| format!("f{i:03}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
    }
    w.remote.client_write(&["Team", "t.txt"], b"t");
    settle(&mut w, &mut e);
    for nm in &names[..51] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    for nm in &names[51..851] {
        w.remote
            .client_move(&["d", nm.as_str()], &["Team", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let moved = run_to_question(&mut w, &mut e);
    println!(
        "RC12 A3b the move into the share asked {}; in d {} in Team {}",
        moved.is_some(),
        in_folder(&w, "d"),
        in_folder(&w, "Team")
    );
    if let Some(v) = moved {
        e.approve_mass_change(v.token);
        settle(&mut w, &mut e);
    }
    assert_eq!(in_folder(&w, "d"), 149);
    for nm in &names[851..991] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    println!(
        "RC12 A3b the web removes 140 of home's 149: asked {:?}; in d {}; counts {:?}",
        asked.as_ref().map(|v| v
            .items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()),
        in_folder(&w, "d"),
        e.store()
            .mass_counts()
            .expect("readable")
            .iter()
            .map(|c| (c.mount.as_str().to_owned(), c.side, c.count))
            .collect::<Vec<_>>()
    );
    assert!(
        asked.is_some(),
        "R1: 140 of home's 149 files removed from the device with no question"
    );
}

/// MQ12 where Hearth does not know a file's hash: sixty replaces of
/// files whose hash Hearth has not computed are approved; before they
/// are carried out the web replaces the sixty again, and Hearth has no
/// hash of the new content either. The content changed after the
/// confirmation: the device asks before it replaces them.
#[test]
fn rc12_a4_an_approved_replace_whose_content_changed_again_with_no_hash_on_hearth() {
    let (mut w, mut e, names) = many_in_d(54_040, 80);
    for nm in &names[..60] {
        w.remote.client_write(&["d", nm.as_str()], b"replaced");
        w.remote.client_set_hash(&["d", nm.as_str()], false, false);
    }
    e.notify(Event::RemoteHint);
    let Some(v) = run_to_question(&mut w, &mut e) else {
        let n =
            w.fs.user_files()
                .values()
                .filter(|b| b.as_slice() == b"replaced")
                .count();
        panic!("sixty replaces with no hash on Hearth: no question; {n} replaced");
    };
    e.approve_mass_change(v.token);
    let _ = e.step(&mut w.env()).expect("ok");
    for nm in &names[..60] {
        w.remote
            .client_write(&["d", nm.as_str()], b"another content");
        w.remote.client_set_hash(&["d", nm.as_str()], false, false);
    }
    e.notify(Event::RemoteHint);
    let asked = run_to_question(&mut w, &mut e);
    let other =
        w.fs.user_files()
            .values()
            .filter(|b| b.as_slice() == b"another content")
            .count();
    println!(
        "RC12 A4 asked again {}; files holding the content never shown {other}",
        asked.is_some()
    );
    assert!(
        asked.is_some() || other <= 50,
        "MQ12: {other} files replaced with a content the question did not show"
    );
}

/// R1 from outside, over many rounds: between two confirmations the
/// device never removes more than 50 files and a quarter of the files
/// the mount had at the last confirmation. Batches of removals on the
/// web of changing sizes, every question answered at once.
#[test]
fn rc12_a5_between_two_confirmations_never_more_than_the_line_over_many_rounds() {
    for seed in 0..6u64 {
        let (mut w, mut e, names) = many_in_d(54_050 + seed, 1500);
        let mut next = 0usize;
        let mut at_confirmation = 1500usize;
        let mut x = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(seed + 1);
        let mut asks = 0;
        while next < names.len() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let size = 1 + usize::try_from(x % 130).expect("small");
            let end = (next + size).min(names.len());
            for nm in &names[next..end] {
                w.remote.client_delete(&["d", nm.as_str()]);
            }
            next = end;
            e.notify(Event::RemoteHint);
            // Sometimes only part of the batch is carried out before
            // the next one comes.
            if x.is_multiple_of(3) {
                for _ in 0..(x % 40) {
                    let _ = e.step(&mut w.env()).expect("ok");
                }
                continue;
            }
            loop {
                match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
                    Settled::Idle { .. } => break,
                    Settled::Paused(PauseReason::MassChange(v)) => {
                        let removed = at_confirmation - in_folder(&w, "d");
                        let line = 50.max(at_confirmation / 4);
                        assert!(
                            removed <= line,
                            "seed {seed}: {removed} removed since the last confirmation, of {at_confirmation} files then (line {line})"
                        );
                        asks += 1;
                        assert!(asks < 200, "asked without end");
                        // The answer lets the shown ones go: they are
                        // not of the next round.
                        e.approve_mass_change(v.token);
                        // Carry the approved removal out, then take the
                        // files then as the confirmation's.
                        match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
                            Settled::Idle { .. } => {
                                at_confirmation = in_folder(&w, "d");
                                break;
                            }
                            Settled::Paused(PauseReason::MassChange(v2)) => {
                                // A further question at once: answered
                                // in the next turn of the loop.
                                at_confirmation = in_folder(&w, "d");
                                let _ = v2;
                            }
                            other => panic!("{other:?}"),
                        }
                    }
                    other => panic!("{other:?}"),
                }
            }
            let removed = at_confirmation.saturating_sub(in_folder(&w, "d"));
            let line = 50.max(at_confirmation / 4);
            assert!(
                removed <= line,
                "seed {seed}: at rest, {removed} removed since the last confirmation, of {at_confirmation} files then (line {line})"
            );
        }
        println!(
            "RC12 A5 seed {seed}: questions {asks}; files left {}",
            in_folder(&w, "d")
        );
    }
}

/// The count that ran out, with a stop between the question and the
/// answer, and with removals of the ended count carried out before the
/// question: one question (after the stop, one more, the same), one
/// answer taken, and the next crossing judged by the files then.
#[test]
fn rc12_a6_a_count_that_ran_out_a_stop_and_the_next_line() {
    let (mut w, mut e, names) = many_in_d(54_060, 400);
    // Sixty removed under the line (60 of 400), carried out.
    for nm in &names[..60] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert_eq!(in_folder(&w, "d"), 340);
    // A day and a half of quiet, read by the timer every hour but the
    // last half hour.
    hours(&mut w, &mut e, 23);
    w.clock.advance(HOUR + HOUR / 2);
    // 86 more: of a count from zero, 86 of 340 (25.3 %): asked.
    for nm in &names[60..146] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let v = match idle_here(&mut w, &mut e) {
        Some(PauseReason::MassChange(v)) => v,
        other => panic!(
            "86 of 340 after a quiet day: {other:?}; files {}; counts {:?}",
            in_folder(&w, "d"),
            e.store().mass_counts()
        ),
    };
    println!(
        "RC12 A6 first question {:?}",
        v.items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>()
    );
    let mut e = restart(e);
    let v2 = match idle_here(&mut w, &mut e) {
        Some(PauseReason::MassChange(v)) => v,
        other => panic!("a stop before the answer asks again: {other:?}"),
    };
    println!(
        "RC12 A6 after a stop {:?}; removed meanwhile {}",
        v2.items
            .iter()
            .map(|i| (i.count, i.total))
            .collect::<Vec<_>>(),
        340 - in_folder(&w, "d")
    );
    assert_eq!(in_folder(&w, "d"), 340, "nothing removed before an answer");
    e.approve_mass_change(v2.token);
    let mut more = 0;
    for _ in 0..5 {
        match idle_here(&mut w, &mut e) {
            Some(PauseReason::MassChange(v)) => {
                more += 1;
                e.approve_mass_change(v.token);
            }
            Some(other) => panic!("{other:?}"),
            None => break,
        }
    }
    assert_eq!(more, 0, "the answer was taken");
    assert_eq!(in_folder(&w, "d"), 254);
    // 64 more: 25.2 % of the 254 files now, asked.
    for nm in &names[146..210] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let asked = idle_here(&mut w, &mut e);
    println!(
        "RC12 A6 64 of 254 after the answer: asked {}; files {}; counts {:?}",
        asked.is_some(),
        in_folder(&w, "d"),
        e.store()
            .mass_counts()
            .expect("readable")
            .iter()
            .map(|c| (c.side, c.count))
            .collect::<Vec<_>>()
    );
    assert!(asked.is_some(), "R1: 64 of 254 with no question");
}

// ----- B: the notes of a refused change (4c6c17c) -----

/// A device that synced the share `Team` (every right) with `f.txt`.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "f.txt"], b"c1");
    w.remote.client_write(&["home.txt"], b"h");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// A Hearth that refuses a change for rights every time, though the
/// mounts give every right (a server that contradicts itself). The
/// ruling: one read of the mounts, sent once more, then no further
/// request. Three days of it: the requests are counted. For an edit, a
/// rename, a rename to a name not in NFC on the disk, a move into a
/// folder, and a rename with an edit.
#[test]
// The review's scene as written: its short names are the requests it
// counts at each rest (moves, reads, replaces).
#[allow(clippy::many_single_char_names)]
fn rc12_b1_a_change_refused_every_time_is_not_sent_again_and_again() {
    let mut bad = Vec::new();
    for case in [
        "edit",
        "rename",
        "rename, name not NFC",
        "move into a folder",
        "rename and edit",
    ] {
        let (mut w, mut e) = share(54_100);
        w.remote.client_mkdir(&["Team", "sub"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        match case {
            "edit" => w.fs.write(&["Team", "f.txt"], b"edit"),
            "rename" => w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]),
            "rename, name not NFC" => {
                w.fs.rename(&["Team", "f.txt"], &["Team", "Cafe\u{301}.txt"]);
            }
            "move into a folder" => w.fs.rename(&["Team", "f.txt"], &["Team", "sub", "f.txt"]),
            _ => {
                w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
                w.fs.write(&["Team", "g.txt"], b"edit");
            }
        }
        // The faults are a queue, and the first waits for its request:
        // the request each case sends first is refused 400 times; the
        // rename with an edit has its moves refused, and then (the
        // rename undone) its edit as often.
        for _ in 0..400 {
            refuse(
                &mut w,
                if case == "edit" {
                    "replace_content"
                } else {
                    "move"
                },
            );
        }
        let from = w.remote.log.len();
        changed(&mut e, "Team");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "sub"])));
        let first = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
        let (m1, r1, q1) = (
            sent(&w, from, "move"),
            sent(&w, from, "replace_content"),
            sent(&w, from, "mounts"),
        );
        let mut rested = matches!(first, Settled::Idle { .. });
        for _ in 0..72 {
            w.clock.advance(HOUR);
            rested &= matches!(
                run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
                Settled::Idle { .. }
            );
        }
        let (m, r, q) = (
            sent(&w, from, "move"),
            sent(&w, from, "replace_content"),
            sent(&w, from, "mounts"),
        );
        println!(
            "RC12 B1 {case}: at first rest: move {m1} replace_content {r1} mounts {q1}; after three days: move {m} replace_content {r} mounts {q}; at rest {rested}; disk {:?}; listed {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            listed(&e)
        );
        // Each refused step: sent, the mounts read, sent once more.
        if !rested || m > 2 || r > 2 || q > 2 {
            bad.push(format!(
                "{case}: move {m} replace_content {r} mounts {q} at rest {rested}"
            ));
        }
        // Hearth took nothing that was refused (the edit of the last
        // case goes up at the old name once the rename is undone: R18).
        let want: &[u8] = if case == "rename and edit" {
            b"edit"
        } else {
            b"c1"
        };
        assert_eq!(
            w.remote.read_path(&["Team", "f.txt"]).as_deref(),
            Some(want),
            "{case}"
        );
    }
    assert!(bad.is_empty(), "requests without end: {bad:?}");
}

/// After two refusals against the rights held an edit is listed
/// `read_only` "and left to a change of the item or of the mounts".
/// Days later the person saves the file again, and Hearth refuses
/// nothing any more: that is a change of the item, and the edit goes.
#[test]
fn rc12_b2_an_edit_listed_after_two_refusals_goes_when_the_person_saves_again() {
    let (mut w, mut e) = share(54_110);
    w.fs.write(&["Team", "f.txt"], b"edit one");
    refuse(&mut w, "replace_content");
    refuse(&mut w, "replace_content");
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    println!(
        "RC12 B2 after two refusals: replace_content {} mounts {}; listed {:?}",
        sent(&w, from, "replace_content"),
        sent(&w, from, "mounts"),
        listed(&e)
    );
    assert_eq!(sent(&w, from, "replace_content"), 2);
    hours(&mut w, &mut e, 48);
    assert_eq!(sent(&w, from, "replace_content"), 2, "no timer sends it");
    w.clock.advance(HOUR);
    w.fs.write(&["Team", "f.txt"], b"edit two");
    let from2 = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    hours(&mut w, &mut e, 3);
    let on_hearth = w.remote.read_path(&["Team", "f.txt"]);
    println!(
        "RC12 B2 saved again two days later, nothing refused: replace_content {} mounts {}; on Hearth {:?}; listed {:?}",
        sent(&w, from2, "replace_content"),
        sent(&w, from2, "mounts"),
        on_hearth.as_deref().map(String::from_utf8_lossy),
        listed(&e)
    );
    assert_eq!(
        on_hearth.as_deref(),
        Some(&b"edit two"[..]),
        "a new save of a file listed for a refusal of the past is never sent"
    );
    assert_empty(&listed(&e));
}

/// The first refusal's note when its change is overtaken, not put back:
/// (a) the person deletes the file; (b) the person renames it (the
/// edit is still to go, with another step first); (c) the web edits
/// the file too (a conflict). Days later an edit of a file in the same
/// place is refused once: a first refusal, one read of the mounts, sent
/// again, taken.
#[test]
fn rc12_b3_a_first_refusals_note_when_its_change_is_overtaken() {
    let mut bad = Vec::new();
    for case in ["deleted", "renamed", "edited on the web too"] {
        let (mut w, mut e) = share(54_120);
        w.fs.write(&["Team", "f.txt"], b"edit one");
        refuse(&mut w, "replace_content");
        let from = w.remote.log.len();
        changed(&mut e, "Team");
        for _ in 0..BOUND {
            if sent(&w, from, "mounts") > 0 {
                break;
            }
            let _ = step_or_wake(&mut w, &mut e);
        }
        assert_eq!(sent(&w, from, "replace_content"), 1, "{case}");
        let name = match case {
            "deleted" => {
                w.fs.remove(&["Team", "f.txt"]);
                changed(&mut e, "Team");
                settle(&mut w, &mut e);
                w.fs.write(&["Team", "f.txt"], b"c2");
                "f.txt"
            }
            "renamed" => {
                w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
                "g.txt"
            }
            _ => {
                w.remote.client_write(&["Team", "f.txt"], b"web edit");
                e.notify(Event::RemoteHint);
                "f.txt"
            }
        };
        changed(&mut e, "Team");
        settle(&mut w, &mut e);
        let first_round = (
            sent(&w, from, "replace_content"),
            sent(&w, from, "move"),
            sent(&w, from, "mounts"),
        );
        assert_converged(&w, &e);
        hours(&mut w, &mut e, 48);
        w.clock.advance(HOUR);
        w.fs.write(&["Team", name], b"edit two");
        refuse(&mut w, "replace_content");
        let from2 = w.remote.log.len();
        changed(&mut e, "Team");
        settle(&mut w, &mut e);
        hours(&mut w, &mut e, 3);
        let on_hearth = w.remote.read_path(&["Team", name]).as_deref() == Some(&b"edit two"[..]);
        println!(
            "RC12 B3 {case}: first round (replace_content, move, mounts) {first_round:?}; days later: replace_content {} mounts {}; on Hearth {on_hearth}; listed {:?}",
            sent(&w, from2, "replace_content"),
            sent(&w, from2, "mounts"),
            listed(&e)
        );
        if !(on_hearth && listed(&e).is_empty() && sent(&w, from2, "mounts") == 1) {
            bad.push(format!(
                "{case}: on Hearth {on_hearth}, mounts {}, listed {:?}",
                sent(&w, from2, "mounts"),
                listed(&e)
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "a first refusal judged by an old note: {bad:?}"
    );
}

/// A rename refused twice and undone (R18); days later the person makes
/// the very same rename again, and Hearth refuses once (rights taken
/// and given back): a first refusal, one read, sent again, taken. And
/// the same rename refused every time when the person has made a new
/// file at the old name: both contents are kept, and three days bring
/// no request without end (what the engine does there is printed).
#[test]
fn rc12_b4_the_same_rename_again_after_an_undo() {
    let (mut w, mut e) = share(54_130);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    println!(
        "RC12 B4 refused twice: move {} mounts {}; disk {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(w.fs.exists(&["Team", "f.txt"]), "undone (R18)");
    hours(&mut w, &mut e, 48);
    w.clock.advance(HOUR);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    let from2 = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    hours(&mut w, &mut e, 3);
    println!(
        "RC12 B4 the same rename two days later, refused once: move {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
        sent(&w, from2, "move"),
        sent(&w, from2, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        w.remote.read_path(&["Team", "g.txt"]).is_some(),
        "a first refusal of a new rename judged by the old one"
    );
    assert_eq!(sent(&w, from2, "mounts"), 1);
    assert_empty(&listed(&e));

    // The undo that cannot be made.
    let (mut w, mut e) = share(54_131);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    w.fs.write(&["Team", "f.txt"], b"new at the old name");
    for _ in 0..400 {
        refuse(&mut w, "move");
    }
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    let mut last = String::new();
    for step in 0..400 {
        let out = e.step(&mut w.env()).expect("ok");
        let now = format!(
            "disk {:?}; hearth {:?}; listed {:?}; requests {:?}",
            w.fs.user_files().keys().collect::<Vec<_>>(),
            w.remote.files().keys().collect::<Vec<_>>(),
            listed(&e),
            &w.remote.log[from..]
        );
        if now != last {
            println!("RC12 B4 step {step}: {now}");
            last = now;
        }
        if !matches!(out, StepOutcome::Worked) {
            break;
        }
    }
    let r = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let mut rested = matches!(r, Settled::Idle { .. });
    for _ in 0..72 {
        w.clock.advance(HOUR);
        rested &= matches!(
            run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
            Settled::Idle { .. }
        );
    }
    println!(
        "RC12 B4 undo not possible, three days: move {} mounts {} at rest {rested}; disk {:?}; hearth {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(rested && sent(&w, from, "move") <= 2, "moves without end");
    let all: Vec<Vec<u8>> = w.fs.user_files().values().cloned().collect();
    assert!(
        all.iter().any(|b| b.as_slice() == b"c1")
            && all.iter().any(|b| b.as_slice() == b"new at the old name"),
        "both contents kept"
    );
}

/// A rights change of another mount ends no note it should keep: a
/// rename in a share that Hearth refuses every time (the mounts give
/// every right), while another share's rights change again and again.
/// Each such change lets the engine judge afresh (one more read is not
/// needed: it just had one); the requests stay bounded by the changes.
#[test]
fn rc12_b5_rights_changing_elsewhere_do_not_make_a_storm() {
    let (mut w, mut e) = share(54_140);
    w.remote
        .add_mount("other:1", "share", "other:1", "Other", "bob");
    w.remote.client_write(&["Other", "o.txt"], b"o");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    for _ in 0..400 {
        refuse(&mut w, "move");
    }
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    settle(&mut w, &mut e);
    let before = (sent(&w, from, "move"), sent(&w, from, "mounts"));
    let mut flips = 0;
    for i in 0..10 {
        let perms = w.remote.mount_mut("other:1").perms;
        w.remote.mount_mut("other:1").perms = if i % 2 == 0 { 1 } else { perms | 31 };
        flips += 1;
        e.notify(Event::RemoteHint);
        w.clock.advance(HOUR);
        let _ = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    }
    println!(
        "RC12 B5 before the flips (move, mounts) {before:?}; after {flips} flips of another share's rights: move {} mounts {}; disk {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        sent(&w, from, "move") <= before.0 + 2 * flips,
        "more than two moves per change of rights"
    );
}

/// A circle refused for rights (R53 point 4, R18): two files of a share
/// swap names on the device, and Hearth refuses every move 403 though
/// the mounts give every right. As for a single move: sent, the mounts
/// read, sent once more, then the moves are undone on the device and
/// nothing more is asked. Three days of it, the requests counted.
#[test]
fn rc12_b6_a_circle_refused_every_time_is_undone_and_not_sent_again_and_again() {
    a_circle_refused(400);
}

/// The same circle refused once (rights taken and given back before
/// the device read the mounts): what the engine does is printed. The
/// lead's ruling of 2026-12-05 for a single move is one read of the
/// mounts and the move sent once more; whether a circle is to do the
/// same is put to the lead in the review (the scene asserts only that
/// both contents are kept and the device rests).
#[test]
fn rc12_b6b_a_circle_refused_once() {
    a_circle_refused(1);
}

fn a_circle_refused(times: usize) {
    let (mut w, mut e) = share(54_150);
    w.remote.client_write(&["Team", "x.txt"], b"X");
    w.remote.client_write(&["Team", "y.txt"], b"Y");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "x.txt"], &["Team", "t"]);
    w.fs.rename(&["Team", "y.txt"], &["Team", "x.txt"]);
    w.fs.rename(&["Team", "t"], &["Team", "y.txt"]);
    for _ in 0..times {
        refuse(&mut w, "move");
    }
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    let first = run_to_idle(&mut e, &mut w, BOUND).expect("no store failure");
    let at_first = (sent(&w, from, "move"), sent(&w, from, "mounts"));
    let mut rested = matches!(first, Settled::Idle { .. });
    for _ in 0..72 {
        w.clock.advance(HOUR);
        rested &= matches!(
            run_to_idle(&mut e, &mut w, BOUND).expect("no store failure"),
            Settled::Idle { .. }
        );
    }
    let files = w.fs.user_files();
    println!(
        "RC12 B6 refused {times} time(s): at first rest (move, mounts) {at_first:?}; after three days: move {} mounts {} at rest {rested}; disk x={:?} y={:?}; hearth x={:?} y={:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        files
            .get("Team/x.txt")
            .map(|b| String::from_utf8_lossy(b).into_owned()),
        files
            .get("Team/y.txt")
            .map(|b| String::from_utf8_lossy(b).into_owned()),
        w.remote
            .read_path(&["Team", "x.txt"])
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        w.remote
            .read_path(&["Team", "y.txt"])
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        listed(&e)
    );
    assert!(rested, "at rest");
    assert!(
        sent(&w, from, "move") <= 8,
        "moves without end: {}",
        sent(&w, from, "move")
    );
    let all: Vec<&[u8]> = files.values().map(Vec::as_slice).collect();
    assert!(
        all.contains(&&b"X"[..]) && all.contains(&&b"Y"[..]),
        "both kept"
    );
    // R18: undone, or listed where it cannot be; never left apart and
    // unlisted.
    let undone = files.get("Team/x.txt").map(Vec::as_slice) == Some(b"X")
        && files.get("Team/y.txt").map(Vec::as_slice) == Some(b"Y");
    let taken = w.remote.read_path(&["Team", "x.txt"]).as_deref() == Some(&b"Y"[..]);
    assert!(
        undone || taken || !listed(&e).is_empty(),
        "the swap is neither taken, undone nor listed"
    );
}

/// A refused move's note ends when the item leaves the place the person
/// gave it, also for another folder under the same name: a rename is
/// refused twice (to be undone); before the engine's step the person
/// moves the file on into a folder, keeping the new name. That is
/// another move, and Hearth takes it.
#[test]
fn rc12_b7_a_refused_rename_moved_on_into_a_folder_under_the_same_name() {
    let (mut w, mut e) = share(54_160);
    w.remote.client_mkdir(&["Team", "sub"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["Team", "f.txt"], &["Team", "g.txt"]);
    refuse(&mut w, "move");
    refuse(&mut w, "move");
    let from = w.remote.log.len();
    changed(&mut e, "Team");
    for _ in 0..BOUND {
        if sent(&w, from, "move") == 2 {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert_eq!(sent(&w, from, "move"), 2);
    assert!(
        w.fs.exists(&["Team", "g.txt"]),
        "the scene's premise: not yet undone"
    );
    w.fs.rename(&["Team", "g.txt"], &["Team", "sub", "g.txt"]);
    changed(&mut e, "Team");
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team", "sub"])));
    settle(&mut w, &mut e);
    hours(&mut w, &mut e, 3);
    println!(
        "RC12 B7 move {} mounts {}; disk {:?}; hearth {:?}; listed {:?}",
        sent(&w, from, "move"),
        sent(&w, from, "mounts"),
        w.fs.user_files().keys().collect::<Vec<_>>(),
        w.remote.files().keys().collect::<Vec<_>>(),
        listed(&e)
    );
    assert!(
        w.fs.exists(&["Team", "sub", "g.txt"]),
        "the person's second move was put back with no request"
    );
    assert!(w.remote.read_path(&["Team", "sub", "g.txt"]).is_some());
    assert_empty(&listed(&e));
}

// ----- C: what the device has heard (the lead's ruling on MQ12) -----

/// A change of an approved item that the device has not heard of. The
/// web replaces the sixty approved files again (or removes them) after
/// the answer, and the device is told nothing: no hint, no read of the
/// feed asked for. Its steps are conditional on the entry it knows, so
/// none of them puts the unseen content on the disk under the old
/// answer: at most the line's 50 files hold it before a question.
#[test]
fn rc12_c1_an_unheard_change_of_an_approved_item_is_not_carried_out_under_the_answer() {
    for case in ["replaced again", "removed"] {
        let (mut w, mut e, names) = many_in_d(54_200, 80);
        for nm in &names[..60] {
            w.remote.client_write(&["d", nm.as_str()], b"replaced");
        }
        e.notify(Event::RemoteHint);
        let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
        e.approve_mass_change(v.token);
        // The answer's pass, and the first steps of its downloads.
        for _ in 0..3 {
            let _ = e.step(&mut w.env()).expect("ok");
        }
        let before =
            w.fs.user_files()
                .values()
                .filter(|b| b.as_slice() == b"replaced")
                .count();
        for nm in &names[..60] {
            if case == "replaced again" {
                w.remote
                    .client_write(&["d", nm.as_str()], b"another content");
            } else {
                w.remote.client_delete(&["d", nm.as_str()]);
            }
        }
        let from = w.remote.log.len();
        // No hint: the engine's own steps, until it rests or asks.
        let mut asked = None;
        let mut feed_read_at = None;
        for step in 0..BOUND {
            if feed_read_at.is_none() && sent(&w, from, "changes") > 0 {
                feed_read_at = Some(step);
            }
            match e.step(&mut w.env()).expect("ok") {
                StepOutcome::Worked => {}
                StepOutcome::Paused(PauseReason::MassChange(v)) => {
                    asked = Some(v);
                    break;
                }
                StepOutcome::Paused(p) => panic!("{p:?}"),
                StepOutcome::Idle { .. } => break,
            }
        }
        let files = w.fs.user_files();
        let other = files
            .values()
            .filter(|b| b.as_slice() == b"another content")
            .count();
        let replaced = files
            .values()
            .filter(|b| b.as_slice() == b"replaced")
            .count();
        println!(
            "RC12 C1 {case}: replaced before the web's second change {before}; then, with no hint: asked {:?}; the feed first read at step {feed_read_at:?}; files with the first content {replaced}, with the content never shown {other}, files in d {}; requests {:?}",
            asked.as_ref().map(|v| v
                .items
                .iter()
                .map(|i| (i.count, i.total))
                .collect::<Vec<_>>()),
            in_folder(&w, "d"),
            {
                let mut kinds: std::collections::BTreeMap<&str, usize> =
                    std::collections::BTreeMap::new();
                for r in &w.remote.log[from..] {
                    *kinds.entry(r.as_str()).or_default() += 1;
                }
                kinds
            }
        );
        assert!(
            other <= 50,
            "{case}: {other} files hold a content no question showed"
        );
        assert!(
            in_folder(&w, "d") >= 80 - 50 || asked.is_some(),
            "{case}: removed with no question"
        );
        // Then the news, and every question answered: the two sides equal.
        e.notify(Event::RemoteHint);
        if let Some(v) = asked {
            e.approve_mass_change(v.token);
        }
        let mut more = 0;
        loop {
            match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
                Settled::Idle { .. } => break,
                Settled::Paused(PauseReason::MassChange(v)) => {
                    more += 1;
                    assert!(more < 4, "{case}: asked without end");
                    e.approve_mass_change(v.token);
                }
                other => panic!("{other:?}"),
            }
        }
        println!(
            "RC12 C1 {case}: after the news, {more} more question(s); files in d {}",
            in_folder(&w, "d")
        );
        assert_converged(&w, &e);
    }
}

/// One question for two counts, one of which had run out: home's count
/// of ten is a day and ten minutes old when 51 more are removed in
/// home and 60 in a share. One question naming both, one answer, and
/// everything asked about goes.
#[test]
fn rc12_c2_one_answer_for_two_counts_one_of_which_ran_out() {
    let (mut w, mut e) = setup(54_210, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    let names: Vec<String> = (0..200).map(|i| format!("f{i:03}.txt")).collect();
    for nm in &names {
        w.remote.client_write(&["d", nm.as_str()], nm.as_bytes());
        w.remote.client_write(&["Team", nm.as_str()], nm.as_bytes());
    }
    settle(&mut w, &mut e);
    w.clock.advance(HOUR + HOUR / 2);
    assert!(idle_here(&mut w, &mut e).is_none());
    w.clock.advance(HOUR / 3);
    for nm in &names[..10] {
        w.remote.client_delete(&["d", nm.as_str()]);
        w.remote.client_delete(&["Team", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    assert!(idle_here(&mut w, &mut e).is_none(), "ten ask nothing");
    w.clock.advance(HOUR - HOUR / 3);
    assert!(idle_here(&mut w, &mut e).is_none());
    // The share's count stays alive (one more removal an hour before
    // the end); home's runs out.
    for _ in 0..22 {
        w.clock.advance(HOUR);
        assert!(idle_here(&mut w, &mut e).is_none());
    }
    w.remote.client_delete(&["Team", names[10].as_str()]);
    e.notify(Event::RemoteHint);
    assert!(idle_here(&mut w, &mut e).is_none());
    w.clock.advance(HOUR);
    assert!(idle_here(&mut w, &mut e).is_none());
    w.clock.advance(HOUR / 2);
    for nm in &names[11..62] {
        w.remote.client_delete(&["d", nm.as_str()]);
    }
    for nm in &names[11..71] {
        w.remote.client_delete(&["Team", nm.as_str()]);
    }
    e.notify(Event::RemoteHint);
    let mut asked = Vec::new();
    for _ in 0..6 {
        match idle_here(&mut w, &mut e) {
            Some(PauseReason::MassChange(v)) => {
                asked.push(
                    v.items
                        .iter()
                        .map(|i| (i.mount.as_str().to_owned(), i.count, i.total))
                        .collect::<Vec<_>>(),
                );
                e.approve_mass_change(v.token);
            }
            Some(other) => panic!("{other:?}"),
            None => break,
        }
    }
    println!(
        "RC12 C2 questions {asked:?}; in d {} in Team {}",
        in_folder(&w, "d"),
        in_folder(&w, "Team")
    );
    assert_eq!(asked.len(), 1, "one question, answered once: {asked:?}");
    assert_eq!(in_folder(&w, "d"), 200 - 10 - 51);
    assert_eq!(in_folder(&w, "Team"), 200 - 11 - 60);
}

/// The pause comes before the first removal of the plan (3.11, R52).
/// Sixty replaces are approved and their operations are in the journal
/// when the same sixty files are removed (on the web, and the device
/// hears of all sixty in one read of the feed; or by the person on the
/// device, whose replaces were uploads). Sixty removals of eighty files
/// are one plan over the line: the device asks before the first.
#[test]
fn rc12_c3_removals_that_overtake_approved_replaces_in_the_journal_ask_before_the_first() {
    let mut bad = Vec::new();
    for side in ["web", "device"] {
        // Every count of steps up to 24 between the answer and the
        // removals (at 539b9ac eight and nine failed on the device side).
        for steps in 0usize..24 {
            let (mut w, mut e, names) = many_in_d(54_220, 80);
            for nm in &names[..60] {
                if side == "web" {
                    w.remote.client_write(&["d", nm.as_str()], b"replaced");
                } else {
                    w.fs.write(&["d", nm.as_str()], b"replaced here");
                }
            }
            changed(&mut e, "d");
            e.notify(Event::RemoteHint);
            let v = run_to_question(&mut w, &mut e).expect("sixty of eighty ask");
            e.approve_mass_change(v.token);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("ok");
            }
            let in_journal = e.observe().expect("observable").ops.len();
            let (disk0, hearth0) = (in_folder(&w, "d"), w.remote.files().len());
            for nm in &names[..60] {
                if side == "web" {
                    w.remote.client_delete(&["d", nm.as_str()]);
                } else {
                    w.fs.remove(&["d", nm.as_str()]);
                }
            }
            let hearth1 = w.remote.files().len();
            changed(&mut e, "d");
            e.notify(Event::RemoteHint);
            let asked = run_to_question(&mut w, &mut e);
            // What the device itself removed before it asked: on its
            // disk (the web's removals), or on Hearth (the person's).
            let removed = if side == "web" {
                disk0 - in_folder(&w, "d")
            } else {
                hearth1 - w.remote.files().len()
            };
            println!(
                "RC12 C3 {side}, {steps} step(s) after the answer ({in_journal} operations in the journal; {disk0} on the disk, {hearth0} on Hearth): asked {:?}; removed by the device before the question {removed}",
                asked.as_ref().map(|v| v
                    .items
                    .iter()
                    .map(|i| (i.side, i.count, i.total))
                    .collect::<Vec<_>>())
            );
            if asked.is_none() || removed > 0 {
                bad.push(format!(
                    "{side}, {steps} step(s): asked {}, {removed} removed first",
                    asked.is_some()
                ));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "removals of a plan over the line carried out before its question: {bad:?}"
    );
}
