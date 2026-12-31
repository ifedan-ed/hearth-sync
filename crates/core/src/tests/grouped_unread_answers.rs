//! Regression tests of the review of fast-first-sync
//! (docs/reviews/2026-12-10-fast-first-sync.md), finding B1: an answer
//! the group left unread after Hearth did the write left the upload at
//! `Planned` with `attempt` 0, so nothing settled it as the device's own
//! write (E84, 8.5) when the file changed or went before its next step.
//! The scenes are the reviewer's; the fix is `record_unread_writes`
//! (engine/exec/group.rs).
//!
//! How the scene is made: a new file comes down to `Verified`; its
//! landing is refused once as "in use" (so it waits for its retry at
//! `Verified`); the device's files are written and planned; the clock is
//! put past the download's retry, so that the next step takes the
//! landing and the uploads together; in that step the folder flush of the
//! landing is refused. The landing stays at `Swapping` (R24's window),
//! `group_passes` stops at it, and the uploads after it in id order are
//! not read although Hearth did them.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock as _;
use crate::fs::FsError;
use crate::remote::BatchLimits;
use crate::store::Store;
use crate::testkit::{FakeFs, Fault};
use crate::tree::{OpKind, OpRow, OpState, ProblemKind};

fn offer_batches(w: &mut World, files: usize) {
    w.remote.limits.batch = Some(BatchLimits {
        files_max: files,
        bytes_max: 1 << 20,
    });
}

/// Steps once; on idle asks Hearth's feed, as `run_to_idle` does.
fn step_wait(w: &mut World, e: &mut Engine<MemStore>) {
    if let StepOutcome::Idle { .. } = step_or_wake(w, e) {
        e.wait_remote(&mut w.env(), 0).expect("wait");
    }
}

fn ops_of(e: &Engine<MemStore>) -> Vec<OpRow> {
    e.store().ops().expect("ops")
}

/// Brings Hearth's new file `a.txt` down to `Verified` and has its
/// landing refused once as in use, so that it waits at `Verified` for
/// its retry.
fn hold_a_landing(w: &mut World, e: &mut Engine<MemStore>) {
    w.remote
        .client_write_new_files(&[(vec!["a.txt".to_owned()], b"new from the web".to_vec())]);
    for _ in 0..BOUND {
        let verified = ops_of(e)
            .iter()
            .any(|o| o.kind == OpKind::Download && o.state == OpState::Verified);
        if verified {
            w.fs.fail_call = Some(("rename_noreplace", FsError::InUse));
            let _ = e.step(&mut w.env()).expect("no store failure");
            w.fs.fail_call = None;
            let held = ops_of(e).iter().any(|o| {
                o.kind == OpKind::Download
                    && o.state == OpState::Verified
                    && o.next_try_ns.is_some()
            });
            assert!(held, "the landing was not held: {:?}", ops_of(e));
            return;
        }
        step_wait(w, e);
    }
    panic!("the download never came to Verified");
}

/// After the device's files were written: steps without moving the
/// clock until the uploads are planned, then puts the clock past the
/// held landing's retry and takes one step with folder flushes refused.
/// Returns the indexes of `sent` whose upload Hearth did while the
/// engine still holds the upload at `Planned`, `attempt` 0.
fn step_landing_with_uploads(
    w: &mut World,
    e: &mut Engine<MemStore>,
    names: &[String],
    sent: &[Vec<u8>],
) -> Vec<usize> {
    for _ in 0..BOUND {
        let ops = ops_of(e);
        if ops
            .iter()
            .any(|o| matches!(o.kind, OpKind::Upload | OpKind::UploadNew))
        {
            let retry = ops
                .iter()
                .filter(|o| o.kind == OpKind::Download)
                .filter_map(|o| o.next_try_ns)
                .max()
                .expect("the landing waits for its retry");
            if retry > w.clock.now_ns() {
                w.clock.set(retry + 1);
            }
            w.fs.refuse_calls
                .push(("sync_dir", FsError::Io("the disk refuses a flush".into())));
            let _ = e.step(&mut w.env()).expect("no store failure");
            w.fs.refuse_calls.clear();
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    let ops = ops_of(e);
    eprintln!(
        "after the step: {:?}",
        ops.iter()
            .map(|o| format!("{}:{:?}/{:?}/a{}", o.id.0, o.kind, o.state, o.attempt))
            .collect::<Vec<_>>()
    );
    let remote = w.remote.files();
    (0..names.len())
        .filter(|i| {
            remote.get(&names[*i]) == Some(&sent[*i])
                && ops.iter().any(|o| {
                    matches!(o.kind, OpKind::Upload | OpKind::UploadNew)
                        && o.state == OpState::Planned
                        && o.expect_hash == Some(Hash::of(&sent[*i]))
                })
        })
        .collect()
}

/// B1, an edit: the device's edit went up in a batch and Hearth wrote it;
/// the group's step ended at a landing's refused flush before the answer
/// was read. The person edits the file again. Expected: Hearth ends with
/// the last edit and no conflict copy (what Hearth held was this
/// device's own write, 8.5).
#[test]
fn b1_an_unread_answer_then_an_edit_makes_no_conflict_copy() {
    let names: Vec<String> = (0..6).map(|i| format!("z{i}.txt")).collect();
    let start: Vec<(&[&str], &[u8])> = Vec::new();
    let (mut w, mut e) = synced(41, VolumeRules::LINUX, &start);
    for (i, n) in names.iter().enumerate() {
        w.remote
            .client_write(&[n.as_str()], format!("old {i}").as_bytes());
    }
    offer_batches(&mut w, 16);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    hold_a_landing(&mut w, &mut e);
    let mine: Vec<Vec<u8>> = (0..6).map(|i| format!("mine {i}").into_bytes()).collect();
    for (n, b) in names.iter().zip(&mine) {
        w.fs.write(&[n.as_str()], b);
    }
    e.notify(Event::WatcherOverflow);
    let dropped = step_landing_with_uploads(&mut w, &mut e, &names, &mine);
    assert!(!dropped.is_empty(), "no answer was dropped");
    let later: Vec<Vec<u8>> = (0..6).map(|i| format!("later {i}").into_bytes()).collect();
    for i in &dropped {
        w.fs.write(&[names[*i].as_str()], &later[*i]);
    }
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let remote = w.remote.files();
    eprintln!(
        "conflict copies: {:?}",
        conflict_copies(&w).keys().collect::<Vec<_>>()
    );
    for i in &dropped {
        eprintln!(
            "{}: hearth {:?}",
            names[*i],
            remote
                .get(&names[*i])
                .map(|b| String::from_utf8_lossy(b).into_owned())
        );
    }
    assert_empty(&conflict_copies(&w));
    for i in &dropped {
        assert_eq!(remote.get(&names[*i]), Some(&later[*i]), "{}", names[*i]);
    }
    assert_converged(&w, &e);
}

/// B1, a removal: a new file of the device went up in a batch and Hearth
/// made it; its answer was left unread as above. The person removes the
/// file. Expected: it does not come back (E84's own words, exec.rs: "a
/// file the person removed meanwhile would come back as somebody else's
/// new file").
#[test]
fn b1_an_unread_creation_then_a_removal_does_not_come_back() {
    let start: Vec<(&[&str], &[u8])> = Vec::new();
    let (mut w, mut e) = synced(42, VolumeRules::LINUX, &start);
    offer_batches(&mut w, 16);
    hold_a_landing(&mut w, &mut e);
    let names: Vec<String> = (0..6).map(|i| format!("m{i}.txt")).collect();
    let mine: Vec<Vec<u8>> = (0..6).map(|i| format!("my new {i}").into_bytes()).collect();
    for (n, b) in names.iter().zip(&mine) {
        w.fs.write(&[n.as_str()], b);
    }
    e.notify(Event::WatcherOverflow);
    let dropped = step_landing_with_uploads(&mut w, &mut e, &names, &mine);
    assert!(!dropped.is_empty(), "no answer was dropped");
    for i in &dropped {
        w.fs.remove(&[names[*i].as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    let local = w.fs.user_files();
    for i in &dropped {
        eprintln!(
            "{}: on the disk {}, on Hearth {}",
            names[*i],
            local.contains_key(&names[*i]),
            w.remote.files().contains_key(&names[*i])
        );
    }
    for i in &dropped {
        assert!(!local.contains_key(&names[*i]), "{} came back", names[*i]);
    }
    assert_converged(&w, &e);
}

// ----- the share's folder replaced while its uploads are on their way -----
//
// E102 at a group's step: the uploads of several files of a share are sent
// together, and each file's step runs again with its answer. The person
// replaces the share's folder just before any one of the disk's calls of
// that step (`FakeFs::person_acts_at`), and right after its last one. The
// second halves, which take in Hearth's answers, ask the disk nothing, so
// that last moment is also the one between the answers and them. (A second
// half that looked at the folder again had calls there, and dropped the
// answer.) What Hearth did is taken in, and nothing goes out after.

/// The files the device sends into the share.
const OURS: [&str; 3] = ["f0.txt", "f1.txt", "f2.txt"];

/// What the device sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    /// Edits of files the share has.
    Edits,
    /// New files.
    NewFiles,
}

/// How Hearth takes the first of the writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answered {
    /// As any other.
    Well,
    /// Done, and the answer is lost.
    Lost,
    /// Refused 403.
    Forbidden,
}

/// The share's folder is out of the way, under a name sync leaves alone,
/// and a folder of the person's own stands at its place.
fn taken_away(fs: &mut FakeFs) {
    fs.rename(&["Team"], &["Team.tmp"]);
    fs.mkdir_all(&["Team"]);
}

/// The share's own folder is back.
fn put_back(fs: &mut FakeFs) {
    fs.remove(&["Team"]);
    fs.rename(&["Team.tmp"], &["Team"]);
}

/// The share's folder is gone for good, and the person's own at its place
/// holds the files they had made or edited.
fn replaced(fs: &mut FakeFs) {
    taken_away(fs);
    for f in OURS {
        fs.rename(&["Team.tmp", f], &["Team", f]);
    }
    fs.remove(&["Team.tmp"]);
}

fn mine(i: usize) -> Vec<u8> {
    format!("mine {i}").into_bytes()
}

fn later(i: usize) -> Vec<u8> {
    format!("later, {i}").into_bytes()
}

/// The requests that change Hearth's files, among those of the log from
/// `from` on.
fn writes_since(w: &World, from: usize) -> Vec<String> {
    const WRITES: [&str; 8] = [
        "create_file",
        "replace_content",
        "make_folder",
        "move",
        "copy",
        "delete_file",
        "delete_folder",
        "upload_start",
    ];
    w.remote.log[from..]
        .iter()
        .filter(|r| WRITES.contains(&r.as_str()))
        .cloned()
        .collect()
}

/// A synced share `Team` in which the person just wrote `OURS`, the
/// watcher having told it.
fn written(sent: Sent, batches: bool, answered: Answered) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(102_100, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote
        .client_write(&["Team", "theirs.txt"], b"the share's file");
    if sent == Sent::Edits {
        for f in OURS {
            w.remote.client_write(&["Team", f], b"before");
        }
    }
    if batches {
        offer_batches(&mut w, 16);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for (i, f) in OURS.iter().enumerate() {
        w.fs.write(&["Team", f], &mine(i));
    }
    let request = match sent {
        Sent::Edits => "replace_content",
        Sent::NewFiles => "create_file",
    };
    match answered {
        Answered::Well => {}
        Answered::Lost => w
            .remote
            .faults
            .push_back(Fault::LoseAnswerTo(request.into())),
        Answered::Forbidden => w.remote.faults.push_back(Fault::RefuseRequest(
            request.into(),
            403,
            "no_permission".into(),
        )),
    }
    e.notify(Event::WatcherOverflow);
    (w, e)
}

/// `written`, run until its next step is the one that sends the uploads,
/// and the numbers of the disk's calls of that step (from a first run of
/// the same world, that takes the step).
fn about_to_send(
    sent: Sent,
    batches: bool,
    answered: Answered,
) -> (World, Engine<MemStore>, std::ops::Range<usize>) {
    let (mut w, mut e) = written(sent, batches, answered);
    let from = w.remote.log.len();
    let mut before = 0;
    let calls = loop {
        let first = w.fs.calls.len();
        let _ = step_or_wake(&mut w, &mut e);
        let n = writes_since(&w, from).len();
        if n > 0 {
            assert_eq!(n, OURS.len(), "one step sends them all");
            break first..w.fs.calls.len();
        }
        before += 1;
        assert!(before < BOUND, "nothing was sent");
    };
    let (mut w, mut e) = written(sent, batches, answered);
    for _ in 0..before {
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert_eq!(w.fs.calls.len(), calls.start, "the same run");
    (w, e, calls)
}

/// Which of `OURS` Hearth has as the device sent them, with their ids.
fn on_hearth(w: &World) -> Vec<Option<crate::ids::RemoteId>> {
    OURS.iter()
        .enumerate()
        .map(|(i, f)| {
            (w.remote.read_path(&["Team", f]) == Some(mine(i)))
                .then(|| w.remote.id_at(&["Team", f]))
                .flatten()
        })
        .collect()
}

/// The person's act falls just before the disk's call `at` of the sending
/// step, whose calls are `calls`, or after its last one. Returns what Hearth
/// had after the step, and the length of the log then.
fn swapped_at(
    w: &mut World,
    e: &mut Engine<MemStore>,
    calls: &std::ops::Range<usize>,
    at: usize,
    act: fn(&mut FakeFs),
) -> (Vec<Option<crate::ids::RemoteId>>, usize) {
    if at < calls.end {
        w.fs.person_acts_at = Some((at, act));
    }
    let _ = step_or_wake(w, e);
    assert!(w.fs.person_acts_at.is_none(), "the call {at} was made");
    if at == calls.end {
        act(&mut w.fs);
    }
    w.remote.faults.clear();
    (on_hearth(w), w.remote.log.len())
}

fn edit_all(w: &mut World) {
    for (i, f) in OURS.iter().enumerate() {
        w.fs.write(&["Team", f], &later(i));
    }
}

/// The person's folder stays at the share's place.
fn a_folder_of_ones_own_stays(sent: Sent, batches: bool, answered: Answered) {
    let (_, _, calls) = about_to_send(sent, batches, answered);
    for at in calls.start..=calls.end {
        let what = format!("{sent:?}, batches {batches}, {answered:?}, call {at} of {calls:?}");
        let (mut w, mut e, _) = about_to_send(sent, batches, answered);
        let (had, from) = swapped_at(&mut w, &mut e, &calls, at, replaced);
        let made = had.iter().flatten().count();
        if at == calls.start {
            assert_eq!(made, 0, "{what}: replaced before the first look");
        }
        if at == calls.end {
            let expected = OURS.len() - usize::from(answered == Answered::Forbidden);
            assert_eq!(made, expected, "{what}: replaced after the answers");
        }
        edit_all(&mut w);
        for _ in 0..2 {
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            w.clock.advance(3_600_000_000_000);
        }
        assert_empty(&writes_since(&w, from));
        assert_eq!(on_hearth(&w), had, "{what}: the same entries");
        for (i, f) in OURS.iter().enumerate() {
            assert_eq!(w.fs.read_file(&["Team", f]), Some(later(i)), "{what}: {f}");
            if had[i].is_none() {
                let before = (sent == Sent::Edits).then(|| b"before".to_vec());
                assert_eq!(w.remote.read_path(&["Team", f]), before, "{what}: {f}");
            }
        }
        assert!(
            e.observe()
                .expect("observable")
                .problems
                .iter()
                .any(|p| p.kind == ProblemKind::MountPlaceTaken && p.path == "Team"),
            "{what}: the person is told"
        );
    }
}

/// The share's folder comes back before anything was read: every file has
/// one entry, the one the sent write made or changed, and the later edit
/// goes up once, with no conflict copy.
fn the_shares_folder_comes_back(sent: Sent, batches: bool, answered: Answered) {
    let (_, _, calls) = about_to_send(sent, batches, answered);
    for at in calls.start..=calls.end {
        let what = format!("{sent:?}, batches {batches}, {answered:?}, call {at} of {calls:?}");
        let (mut w, mut e, _) = about_to_send(sent, batches, answered);
        let (had, from) = swapped_at(&mut w, &mut e, &calls, at, taken_away);
        put_back(&mut w.fs);
        edit_all(&mut w);
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert_edited_once(&w, &e, &had, from, &what);
    }
}

fn assert_edited_once(
    w: &World,
    e: &Engine<MemStore>,
    had: &[Option<crate::ids::RemoteId>],
    from: usize,
    what: &str,
) {
    assert!(
        conflict_copies(w).is_empty(),
        "{what}: {:?}",
        conflict_copies(w)
    );
    for (i, f) in OURS.iter().enumerate() {
        assert_eq!(
            w.remote.read_path(&["Team", f]),
            Some(later(i)),
            "{what}: {f}"
        );
        if had[i].is_some() {
            assert_eq!(w.remote.id_at(&["Team", f]), had[i], "{what}: {f}");
        }
    }
    let writes = writes_since(w, from);
    assert_eq!(writes.len(), OURS.len(), "{what}: {writes:?}");
    assert_converged(w, e);
}

/// Every scene of `run`: edits and new files, alone and in batches.
fn every(answered: Answered, run: fn(Sent, bool, Answered)) {
    for sent in [Sent::Edits, Sent::NewFiles] {
        for batches in [false, true] {
            run(sent, batches, answered);
        }
    }
}

#[test]
fn e102_uploads_of_one_step_with_the_shares_folder_replaced_at_every_call() {
    every(Answered::Well, a_folder_of_ones_own_stays);
}

#[test]
fn e102_the_same_with_one_answer_lost() {
    every(Answered::Lost, a_folder_of_ones_own_stays);
}

#[test]
fn e102_the_same_with_one_write_refused() {
    every(Answered::Forbidden, a_folder_of_ones_own_stays);
}

#[test]
fn e102_an_answer_received_is_taken_in_when_the_shares_folder_was_away_for_a_moment() {
    every(Answered::Well, the_shares_folder_comes_back);
}

#[test]
fn e102_the_same_moment_with_one_answer_lost() {
    every(Answered::Lost, the_shares_folder_comes_back);
}

#[test]
fn e102_the_same_moment_with_one_write_refused() {
    every(Answered::Forbidden, the_shares_folder_comes_back);
}

/// The answer to one write is lost, and that write's next try comes while
/// the share's folder is away: nothing is sent, and the write is not
/// forgotten either.
#[test]
fn e102_a_write_with_its_answer_lost_is_kept_while_the_shares_folder_is_away() {
    for sent in [Sent::Edits, Sent::NewFiles] {
        for batches in [false, true] {
            let what = format!("{sent:?}, batches {batches}");
            let (mut w, mut e, calls) = about_to_send(sent, batches, Answered::Lost);
            let (had, from) = swapped_at(&mut w, &mut e, &calls, calls.end, taken_away);
            assert_eq!(had.iter().flatten().count(), OURS.len(), "{what}");
            let tried = ops_of(&e)
                .into_iter()
                .find(|o| matches!(o.kind, OpKind::Upload | OpKind::UploadNew))
                .expect("the write whose answer was lost stays");
            let mut steps = 0;
            while e.store().op(tried.id).expect("readable").as_ref() == Some(&tried) {
                steps += 1;
                assert!(steps < 500, "{what}: never tried again");
                step_wait(&mut w, &mut e);
            }
            assert_empty(&writes_since(&w, from));
            put_back(&mut w.fs);
            edit_all(&mut w);
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            assert_edited_once(&w, &e, &had, from, &what);
        }
    }
}
