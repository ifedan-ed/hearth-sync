//! E146: writes given up, or sent on, at the edges of E98 and E102 (a
//! reading of both after E102 was joined to main).
//!
//! E98 drops what is journalled for a share whose folder the person
//! removed, E102 holds what stands in a folder no longer the share's. A
//! write that reached Hearth with its answer lost must be settled as the
//! device's own whichever of the two meets it, and neither may be passed
//! by an item the person carried on.

use super::e102_folder_no_longer_the_mounts::{
    go_on, rest, scene, sent_since, until_journalled, until_lost,
};
use super::*;
use crate::engine::Event;
use crate::ids::{NodeId, OpId, RemoteId};
use crate::names::LocalPath;
use crate::store::Store;
use crate::tree::{OpKind, ProblemKind};

const LATER: &[u8] = b"edited after it was sent";

/// `scene` with an engine that sends every file in pieces.
fn sending_in_pieces(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, e) = scene(seed, VolumeRules::LINUX);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 4;
    cfg.chunk_size = 4;
    let mut e = Engine::new(e.into_store(), cfg).expect("valid settings");
    settle(&mut w, &mut e);
    (w, e)
}

/// The person's file in the share whose write Hearth did with its answer
/// lost: a new file or an edit, whole or in pieces. Its entry, and the
/// operation in the journal.
fn answer_lost(new: bool, pieces: bool) -> (World, Engine<MemStore>, RemoteId, OpId) {
    let (mut w, mut e) = if pieces {
        sending_in_pieces(146_001)
    } else {
        scene(146_001, VolumeRules::LINUX)
    };
    w.fs.write(&["Team", file(new)], b"sent by this device");
    e.notify(Event::WatcherOverflow);
    let request = match (pieces, new) {
        (true, _) => "upload_finish",
        (false, true) => "create_file",
        (false, false) => "replace_content",
    };
    until_lost(&mut w, &mut e, request);
    let id = w.remote.id_at(&["Team", file(new)]).expect("made");
    let ops = e.store().ops().expect("readable");
    let op = ops
        .iter()
        .find(|o| matches!(o.kind, OpKind::Upload | OpKind::UploadNew))
        .expect("the write stays in the journal");
    (w, e, id, op.id)
}

fn file(new: bool) -> &'static str {
    if new { "new.txt" } else { "theirs.txt" }
}

/// Steps until the operation has left the journal.
fn until_gone(w: &mut World, e: &mut Engine<MemStore>, op: OpId, what: &str) {
    let mut steps = 0;
    while e.store().op(op).expect("readable").is_some() {
        steps += 1;
        assert!(steps < 2_000, "{what}: never left the journal");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// The file is edited, everything is as it was, and the edit goes up as the
/// next version of the entry the lost write made or changed.
fn edited_and_sent_once(w: &mut World, e: &mut Engine<MemStore>, new: bool, id: &RemoteId) -> bool {
    w.fs.write(&["Team", file(new)], LATER);
    e.notify(Event::WatcherOverflow);
    go_on(w, e);
    conflict_copies(w).is_empty()
        && w.remote.files() == w.fs.user_files()
        && w.remote.id_at(&["Team", file(new)]).as_ref() == Some(id)
        && w.remote.read_path(&["Team", file(new)]).as_deref() == Some(LATER)
}

fn how_it_ended(w: &World, e: &Engine<MemStore>, what: &str) -> String {
    let listed = e.observe().expect("observable").problems;
    let listed: Vec<_> = listed.iter().map(|p| (p.kind, &p.path)).collect();
    let (here, there) = (w.fs.user_files(), w.remote.files());
    format!(
        "{what}: here {:?}, on Hearth {:?}, {listed:?}",
        here.keys(),
        there.keys()
    )
}

/// Point 1: the share's folder is away, the scan has noted that when the
/// write's next try comes, and then it is back.
#[test]
fn e146_a_lost_answer_is_settled_also_once_a_scan_noted_the_shares_folder_gone() {
    let mut wrong = Vec::new();
    for new in [false, true] {
        for pieces in [false, true] {
            for rests in [false, true] {
                let what = format!("new {new}, in pieces {pieces}, rests {rests}");
                let (mut w, mut e, id, op) = answer_lost(new, pieces);
                w.fs.rename(&["Team"], &["Team.tmp"]);
                e.notify(Event::WatcherOverflow);
                until_gone(&mut w, &mut e, op, &what);
                if rests {
                    rest(&mut w, &mut e);
                }
                w.fs.rename(&["Team.tmp"], &["Team"]);
                if !edited_and_sent_once(&mut w, &mut e, new, &id) {
                    wrong.push(how_it_ended(&w, &e, &what));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Point 5: the system refuses the look at the share's folder.
#[test]
fn e146_a_lost_answer_is_settled_also_when_the_look_at_the_shares_folder_is_refused() {
    let mut wrong = Vec::new();
    for new in [false, true] {
        for pieces in [false, true] {
            for rests in [false, true] {
                let what = format!("new {new}, in pieces {pieces}, rests {rests}");
                let (mut w, mut e, id, op) = answer_lost(new, pieces);
                w.fs.denied.push(LocalPath::from_strs(&["Team"]));
                until_gone(&mut w, &mut e, op, &what);
                if rests {
                    rest(&mut w, &mut e);
                }
                w.fs.denied.clear();
                if !edited_and_sent_once(&mut w, &mut e, new, &id) {
                    wrong.push(how_it_ended(&w, &e, &what));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Where the item with this entry stands on the device, by the pictures.
fn pictured_at(e: &Engine<MemStore>, id: &RemoteId) -> Option<LocalPath> {
    let n = e.store().node_by_remote(id).expect("readable")?;
    crate::view::local_path(e.store(), n).expect("readable")
}

fn stopped(e: &Engine<MemStore>) -> bool {
    let listed = e.observe().expect("observable").problems;
    listed.iter().any(|p| {
        p.path == "Team"
            && matches!(
                p.kind,
                ProblemKind::MountPlaceTaken | ProblemKind::MountRootMissing
            )
    })
}

/// Steps until `done`, or not within a bound.
fn until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    done: impl Fn(&World, &Engine<MemStore>) -> bool,
) -> bool {
    for _ in 0..3_000 {
        if done(w, e) {
            return true;
        }
        let _ = step_or_wake(w, e);
    }
    false
}

/// Point 2: an edit in the share is partly sent; the person carries the
/// file home, removes the share's folder and, with `own`, makes their own
/// at its place and carries the file into it. Once the share is known to
/// be stopped here, nothing more of the edit goes to it.
#[test]
fn e146_an_edit_partly_sent_is_not_finished_into_a_share_whose_folder_was_removed() {
    let before = b"the share's big file";
    let edit: Vec<u8> = (0..2_000u32).map(|i| (i % 251) as u8).collect();
    let mut wrong = Vec::new();
    for own in [false, true] {
        let mut met = 0;
        for steps in 0..12 {
            let what = format!("own {own}, {steps} steps on");
            let (mut w, mut e) = sending_in_pieces(146_002);
            w.remote.client_write(&["Team", "big"], before);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            let id = w.remote.id_at(&["Team", "big"]).expect("there");
            w.fs.write(&["Team", "big"], &edit);
            e.notify(Event::WatcherOverflow);
            assert!(
                until(&mut w, &mut e, |w, _| !w.remote.open_uploads().is_empty()),
                "{what}: never begun"
            );
            for _ in 0..steps {
                let _ = step_or_wake(&mut w, &mut e);
            }
            w.fs.rename(&["Team", "big"], &["big"]);
            e.notify(Event::WatcherOverflow);
            let home = Some(LocalPath::from_strs(&["big"]));
            assert!(
                until(&mut w, &mut e, |_, e| pictured_at(e, &id) == home),
                "{what}: never seen in home"
            );
            w.fs.remove(&["Team", "theirs.txt"]);
            w.fs.remove(&["Team"]);
            if own {
                w.fs.mkdir_all(&["Team"]);
                w.fs.rename(&["big"], &["Team", "big"]);
            }
            e.notify(Event::WatcherOverflow);
            assert!(until(&mut w, &mut e, |_, e| stopped(e)), "{what}: not seen");
            let partly = w.remote.read_path(&["Team", "big"]).as_deref() == Some(&before[..])
                && !w.remote.open_uploads().is_empty();
            met += usize::from(partly);
            go_on(&mut w, &mut e);
            let there = w.remote.read_path(&["Team", "big"]);
            if partly && there.as_deref() != Some(&before[..]) {
                wrong.push(format!("{what}: {:?} bytes", there.map(|b| b.len())));
            }
            assert!(w.remote.open_uploads().is_empty(), "{what}: a session left");
            assert_nothing_lost(&w, &[&edit]);
        }
        assert!(met > 0, "own {own}: always whole before the share stopped");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Point 3: a new folder in the share is carried home before it was made
/// on Hearth, and a scan sees it there.
#[test]
fn e146_a_new_folder_carried_home_is_not_made_in_the_share() {
    let mut wrong = Vec::new();
    for told in ["all", "old first", "new first"] {
        for steps in 0..12 {
            let (mut w, mut e) = scene(146_003, VolumeRules::LINUX);
            w.fs.mkdir_all(&["Team", "sub"]);
            e.notify(Event::WatcherOverflow);
            until_journalled(&mut w, &mut e, OpKind::MkdirRemote);
            w.fs.rename(&["Team", "sub"], &["sub"]);
            let old = LocalPath::from_strs(&["Team"]);
            match told {
                "all" => e.notify(Event::WatcherOverflow),
                "old first" => e.notify(Event::FolderChanged(old)),
                _ => e.notify(Event::FolderChanged(LocalPath::root())),
            }
            let mut made = false;
            for _ in 0..steps {
                let _ = step_or_wake(&mut w, &mut e);
                made |= w.remote.id_at(&["Team", "sub"]).is_some();
            }
            e.notify(Event::WatcherOverflow);
            for _ in 0..300 {
                let _ = step_or_wake(&mut w, &mut e);
                made |= w.remote.id_at(&["Team", "sub"]).is_some();
            }
            if made {
                wrong.push(format!("{told}, {steps} steps"));
            }
            go_on(&mut w, &mut e);
            assert_converged(&w, &e);
        }
    }
    assert!(wrong.is_empty(), "made in the share: {wrong:?}");
}

/// Home's `x.txt` and the share's changed places on the device.
fn crossed(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = scene(seed, VolumeRules::LINUX);
    w.remote.client_write(&["x.txt"], b"home's own");
    w.remote
        .client_write(&["Team", "x.txt"], b"the share's own");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.fs.rename(&["x.txt"], &["x.tmp"]);
    w.fs.rename(&["Team", "x.txt"], &["x.txt"]);
    w.fs.rename(&["x.tmp"], &["Team", "x.txt"]);
    e.notify(Event::WatcherOverflow);
    (w, e)
}

fn planned(e: &Engine<MemStore>, kind: OpKind) -> bool {
    let ops = e.store().ops().expect("readable");
    ops.iter().any(|o| o.kind == kind)
}

/// Point 3, the question: a circle of names between home and a share is
/// carried through as one operation.
#[test]
fn e146_a_circle_of_names_across_a_share_is_one_operation() {
    let (mut w, mut e) = crossed(146_004);
    assert!(
        until(&mut w, &mut e, |_, e| planned(e, OpKind::SwapRemote)),
        "no circle was planned: {:?}",
        w.remote.log
    );
    go_on(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "x.txt"]).as_deref(),
        Some(&b"home's own"[..])
    );
    assert_converged(&w, &e);
}

/// Point 3: that circle is in the journal, and the share's folder is
/// replaced by the person's own with the file in it. Home's file does not
/// go into the share.
#[test]
fn e146_a_circle_is_not_sent_from_the_persons_own_folder_at_the_shares_place() {
    let mut wrong = Vec::new();
    for steps in 0..6 {
        let (mut w, mut e) = crossed(146_005);
        if !until(&mut w, &mut e, |_, e| planned(e, OpKind::SwapRemote)) {
            return;
        }
        for _ in 0..steps {
            let _ = step_or_wake(&mut w, &mut e);
        }
        let there = |w: &World| {
            w.remote.read_path(&["Team", "x.txt"]).as_deref() == Some(&b"home's own"[..])
        };
        if there(&w) {
            break;
        }
        w.fs.rename(&["Team", "x.txt"], &["x.tmp"]);
        w.fs.remove(&["Team", "theirs.txt"]);
        w.fs.remove(&["Team"]);
        w.fs.mkdir_all(&["Team"]);
        w.fs.rename(&["x.tmp"], &["Team", "x.txt"]);
        let from = w.remote.log.len();
        go_on(&mut w, &mut e);
        if there(&w) {
            wrong.push(format!("{steps} steps: {:?}", sent_since(&w, from)));
        }
        // Nor does an item stay under the transient name.
        if w.remote.read_path(&["Team", "x.txt"]).as_deref() != Some(b"the share's own") {
            wrong.push(format!("{steps} steps: {:?}", w.remote.files().keys()));
        }
        assert_nothing_lost(&w, &[b"home's own", b"the share's own"]);
    }
    assert!(wrong.is_empty(), "sent into the share: {wrong:#?}");
}

/// `crossed` with the circle in the journal, not begun, and its first item:
/// home's file, or the share's when `shares_first`.
fn crossed_in_the_journal(shares_first: bool) -> (World, Engine<MemStore>, NodeId) {
    let (mut w, mut e) = scene(146_010, VolumeRules::LINUX);
    let own = (&["x.txt"][..], &b"home's own"[..]);
    let theirs = (&["Team", "x.txt"][..], &b"the share's own"[..]);
    let order = if shares_first {
        [theirs, own]
    } else {
        [own, theirs]
    };
    for (at, body) in order {
        w.remote.client_write(at, body);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
    }
    w.fs.rename(&["x.txt"], &["x.tmp"]);
    w.fs.rename(&["Team", "x.txt"], &["x.txt"]);
    w.fs.rename(&["x.tmp"], &["Team", "x.txt"]);
    e.notify(Event::WatcherOverflow);
    assert!(until(&mut w, &mut e, |_, e| planned(e, OpKind::SwapRemote)));
    let ops = e.store().ops().expect("readable");
    let circle = ops.iter().find(|o| o.kind == OpKind::SwapRemote);
    let first = circle.expect("planned").node;
    (w, e, first)
}

/// The review of E146, 2: the share's folder is away for the circle's first
/// step, and then the person gives the first item another name: there is
/// no circle any more, and the other item's move still goes.
#[test]
fn e146_a_circle_turned_back_leaves_no_item_unsent() {
    let mut firsts = Vec::new();
    for shares_first in [false, true] {
        let (mut w, mut e, first) = crossed_in_the_journal(shares_first);
        w.fs.rename(&["Team"], &["Team.tmp"]);
        while planned(&e, OpKind::SwapRemote) {
            let _ = step_or_wake(&mut w, &mut e);
        }
        w.fs.rename(&["Team.tmp"], &["Team"]);
        let at = crate::view::local_path(e.store(), first).expect("readable");
        let in_home = at == Some(LocalPath::from_strs(&["x.txt"]));
        firsts.push(in_home);
        if in_home {
            w.fs.rename(&["x.txt"], &["z.txt"]);
        } else {
            w.fs.rename(&["Team", "x.txt"], &["Team", "z.txt"]);
        }
        e.notify(Event::WatcherOverflow);
        go_on(&mut w, &mut e);
        assert_eq!(
            w.remote.files(),
            w.fs.user_files(),
            "in home {in_home}: {:?}",
            e.observe().expect("observable").problems
        );
        assert_converged(&w, &e);
    }
    assert_ne!(firsts[0], firsts[1], "each item was the first once");
}

/// The same with the look refused: no item is left unsent and unlisted,
/// and the circle goes once the folder may be read.
#[test]
fn e146_a_circle_whose_look_is_refused_is_listed_whole() {
    for shares_first in [false, true] {
        let (mut w, mut e, _) = crossed_in_the_journal(shares_first);
        w.fs.denied.push(LocalPath::from_strs(&["Team"]));
        go_on(&mut w, &mut e);
        let listed = e.observe().expect("observable").problems;
        for at in ["x.txt", "Team/x.txt"] {
            assert!(
                listed.iter().any(|p| p.path == at),
                "shares first {shares_first}: {at} not in {listed:?}"
            );
        }
        w.fs.denied.clear();
        go_on(&mut w, &mut e);
        assert_eq!(w.remote.files(), w.fs.user_files());
        assert_converged(&w, &e);
    }
}

fn interrupted(e: &Engine<MemStore>) -> bool {
    let listed = e.observe().expect("observable").problems;
    listed
        .iter()
        .any(|p| p.kind == ProblemKind::SwapInterrupted)
}

fn moves(w: &World) -> usize {
    w.remote.log.iter().filter(|r| *r == "move").count()
}

/// Steps until the circle's first item is held under the transient name:
/// the second move, the way back and the other's own move meet a lock.
fn until_interrupted(w: &mut World, e: &mut Engine<MemStore>) {
    let from = moves(w);
    assert!(until(w, e, |w, _| moves(w) > from), "never begun");
    for _ in 0..3 {
        let locked = crate::testkit::Fault::RefuseRequest("move".into(), 423, "locked".into());
        w.remote.faults.push_back(locked);
    }
    assert!(until(w, e, |_, e| interrupted(e)), "never interrupted");
}

/// Steps until the other item has left the interrupted one's place.
fn until_its_place_is_free(w: &mut World, e: &mut Engine<MemStore>) {
    let mut turns = 0;
    while w.remote.id_at(&["Team", "x.txt"]).is_some() {
        turns += 1;
        assert!(turns < 5_000, "the other item never left");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            w.clock.advance(60_000_000_000);
        }
    }
    assert!(interrupted(e), "still under the transient name");
}

/// The second review: the looks at the share's folder are answered "in
/// use" for a while. The circle waits, not begun, begun or interrupted, and
/// goes on after.
#[test]
fn e146_a_circle_whose_looks_are_in_use_waits() {
    let mut wrong = Vec::new();
    for stage in ["not begun", "begun", "interrupted"] {
        let (mut w, mut e, _) = crossed_in_the_journal(false);
        match stage {
            "not begun" => {}
            "begun" => {
                let from = moves(&w);
                assert!(until(&mut w, &mut e, |w, _| moves(w) > from));
            }
            _ => {
                until_interrupted(&mut w, &mut e);
                until_its_place_is_free(&mut w, &mut e);
            }
        }
        w.fs.refuse_calls
            .push(("stat", crate::fs::FsError::InUse));
        let from = w.fs.calls.len();
        for _ in 0..60 {
            let _ = step_or_wake(&mut w, &mut e);
        }
        let looks = w.fs.calls[from..].iter().filter(|c| **c == "stat").count();
        assert!(looks > 2, "{stage}: {looks} looks");
        if !planned(&e, OpKind::SwapRemote) {
            wrong.push(format!("{stage}: dropped"));
        }
        w.fs.refuse_calls.clear();
        go_on(&mut w, &mut e);
        if w.remote.read_path(&["Team", "x.txt"]).as_deref() != Some(b"home's own")
            || w.remote.files() != w.fs.user_files()
        {
            wrong.push(how_it_ended(&w, &e, stage));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The review of E146, 3: home's file waits under the transient name, the
/// other item has left its place, and the person's own folder stands at
/// the share's place with the file in it: it does not go into the share.
#[test]
fn e146_an_interrupted_item_is_not_sent_from_the_persons_own_folder() {
    let (mut w, mut e, _) = crossed_in_the_journal(false);
    until_interrupted(&mut w, &mut e);
    until_its_place_is_free(&mut w, &mut e);
    w.fs.rename(&["Team", "x.txt"], &["x.tmp"]);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team"]);
    w.fs.rename(&["x.tmp"], &["Team", "x.txt"]);
    go_on(&mut w, &mut e);
    assert!(
        w.remote.read_path(&["Team", "x.txt"]).is_none(),
        "sent into the share"
    );
    assert_nothing_lost(&w, &[b"home's own", b"the share's own"]);
}

/// The same item deleted by the person while it waits: it does not stay on
/// Hearth under the transient name.
#[test]
fn e146_an_interrupted_item_the_person_deleted_leaves_no_transient_name() {
    let (mut w, mut e, _) = crossed_in_the_journal(false);
    until_interrupted(&mut w, &mut e);
    w.fs.remove(&["Team", "x.txt"]);
    e.notify(Event::WatcherOverflow);
    go_on(&mut w, &mut e);
    let names: Vec<_> = w.remote.files().into_keys().collect();
    let expected = ["Team/theirs.txt", "h.txt", "keep.txt", "x.txt"];
    assert_eq!(names, expected, "here {:?}", w.fs.user_files().keys());
}

/// Point 3: a file of the share steps aside on Hearth for the person's
/// folder of its name; not when that folder stands in their own `Team`.
#[test]
fn e146_a_step_aside_is_not_asked_for_the_persons_own_folder_at_the_shares_place() {
    let (mut w, mut e) = scene(146_006, VolumeRules::LINUX);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.mkdir_all(&["Team", "theirs.txt"]);
    w.remote
        .client_write(&["Team", "theirs.txt"], b"edited on Hearth");
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    until_journalled(&mut w, &mut e, OpKind::ConflictAsideRemote);
    w.fs.remove(&["Team", "theirs.txt"]);
    w.fs.remove(&["Team"]);
    w.fs.mkdir_all(&["Team", "theirs.txt"]);
    let from = w.remote.log.len();
    go_on(&mut w, &mut e);
    assert_eq!(
        w.remote.read_path(&["Team", "theirs.txt"]).as_deref(),
        Some(&b"edited on Hearth"[..]),
        "{:?}",
        sent_since(&w, from)
    );
    assert_empty(&sent_since(&w, from));
}

/// Point 4: the folder above cannot be read, so no scan ever tells of the
/// person's own folder. The write waits; it is not planned again without
/// end.
#[test]
fn e146_a_write_held_below_a_folder_that_cannot_be_listed_waits() {
    use crate::env::Clock as _;
    for birth_times in [true, false] {
        let (mut w, mut e) = scene(146_007, VolumeRules::LINUX);
        w.fs.birth_times = birth_times;
        w.fs.write(&["Team", "new.txt"], b"made in the share");
        e.notify(Event::WatcherOverflow);
        until_journalled(&mut w, &mut e, OpKind::UploadNew);
        w.fs.rename(&["Team"], &["Team.tmp"]);
        w.fs.mkdir_all(&["Team"]);
        w.fs.rename(&["Team.tmp", "new.txt"], &["Team", "new.txt"]);
        w.fs.unlistable.push(LocalPath::root());
        let from = w.remote.log.len();
        let end = w.clock.now_ns() + 3_600_000_000_000;
        let mut steps = 0;
        while w.clock.now_ns() < end && steps < 5_000 {
            steps += 1;
            if let crate::engine::StepOutcome::Idle { wake_at: None } = step_or_wake(&mut w, &mut e)
            {
                break;
            }
        }
        assert!(steps < 1_000, "birth times {birth_times}: {steps} steps");
        assert_empty(&sent_since(&w, from));
        w.fs.unlistable.clear();
        go_on(&mut w, &mut e);
        assert!(stopped(&e), "birth times {birth_times}: the person is told");
        assert_empty(&sent_since(&w, from));
    }
}
