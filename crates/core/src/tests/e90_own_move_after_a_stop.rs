//! E90 (the simulator's seed 93806): the engine's own rename of a folder,
//! cut off from its record, is finished from the journal.
//!
//! Hearth moves a folder; the engine renames it on the disk, and a stop
//! or a failed call falls between the rename and the batch that records
//! it. The operation's row is still in the journal and names both places.
//! Before, the next read of the disk was left to tell what had happened,
//! by the folder's identity alone: on a volume without birth times an
//! empty folder is never read as moved (E36), so the old name read as the
//! person's delete and the folder at the target as a new one, and the
//! folder Hearth had just moved was deleted on Hearth by this device,
//! which no person had asked.
//!
//! What every scene here asserts: no delete is sent, Hearth holds the
//! item where it moved it, the device holds it there too, and nothing
//! is listed. The scenes differ in the volume (with and without birth
//! times), in what moves (a folder, empty or not; a file; a share's own
//! folder), in where the move goes (inside home, into a share) and in
//! what follows the cut (`After`): a start, the watcher's news of
//! everything, no news at all before the step's own retry, news of the
//! folder entered alone, news of the folder left and then of the one
//! entered.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;

/// What comes after the cut, before the failed step is tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    /// A new engine is started on the store: every folder is read first.
    Start,
    /// The watcher tells of everything: every folder is read first.
    AllNews,
    /// Nothing: the watcher lost the engine's own rename, or tells it
    /// late. The failed step's own retry comes before any read, so the
    /// step itself must know its rename (the review of E90, finding 1).
    NoNews,
    /// News of the folder the item went into, and of no other.
    TargetOnly,
    /// News of the folder the item left, read to rest, then of the one
    /// it went into (inotify tells one folder at a time; finding 5).
    OldThenTarget,
}

/// Every way on after the cut.
const AFTERS: [After; 5] = [
    After::Start,
    After::AllNews,
    After::NoNews,
    After::TargetOnly,
    After::OldThenTarget,
];

/// A device with the share `team` and, in home, the folder `n1` (holding
/// `f.txt` when `full`) and the file `top.txt`, all synced.
fn scene(seed: u64, birth_times: bool, full: bool) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = birth_times;
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    w.remote.client_mkdir(&["team", "n4"]);
    w.remote.client_mkdir(&["home-dir"]);
    w.remote.client_mkdir(&["n1"]);
    w.remote.client_write(&["top.txt"], b"a file at the top");
    if full {
        w.remote.client_write(&["n1", "f.txt"], b"kept");
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Hearth's change `change` is made, and the engine follows until it
/// rests or the armed fault is met.
fn hearth_changes(w: &mut World, e: &mut Engine<MemStore>, change: fn(&mut World)) {
    change(w);
    e.notify(Event::RemoteHint);
    if w.fs.fail_at.is_none() {
        settle(w, e);
        return;
    }
    for _ in 0..BOUND {
        if w.fs.fail_at.is_none() {
            return;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    panic!("the cut was never met: {:?}", w.fs.calls);
}

/// The scene, cut right after the engine's rename that follows `change`
/// (which moves `from` to `to`): the call after the rename (the first of
/// its record's) fails, so the step ends with the item at its new name
/// and the store picturing it at the old one. The index of the rename
/// among the disk's calls is read from a run of the same scene that is
/// not cut. With the world and the engine, the number of requests sent
/// so far.
fn cut_after_the_rename(
    seed: u64,
    birth_times: bool,
    full: bool,
    change: fn(&mut World),
    from: &[&str],
    to: &[&str],
) -> (World, Engine<MemStore>, usize) {
    let rename = {
        let (mut w, mut e) = scene(seed, birth_times, full);
        let before = w.fs.calls.len();
        hearth_changes(&mut w, &mut e, change);
        assert!(w.fs.exists(to), "uncut, the move is followed");
        (before..w.fs.calls.len())
            .rfind(|i| w.fs.calls[*i] == "rename_noreplace")
            .expect("a rename was made")
    };
    let (mut w, mut e) = scene(seed, birth_times, full);
    w.fs.fail_at = Some((rename + 1, crate::fs::FsError::Io("cut".into())));
    hearth_changes(&mut w, &mut e, change);
    assert!(w.fs.exists(to), "the rename was made");
    assert!(!w.fs.exists(from), "the old name is empty");
    let sent = w.remote.log.len();
    (w, e, sent)
}

/// Goes on after the cut as `after` says, lets the failed step's retry
/// come, and ends with a look at everything.
fn go_on(
    w: &mut World,
    e: Engine<MemStore>,
    after: After,
    left: &[&str],
    entered: &[&str],
) -> Engine<MemStore> {
    let folder = |parts: &[&str]| Event::FolderChanged(LocalPath::from_strs(parts));
    let mut e = e;
    match after {
        After::Start => {
            e = Engine::new(e.into_store(), World::config(VolumeRules::LINUX))
                .expect("valid settings");
        }
        After::AllNews => e.notify(Event::WatcherOverflow),
        After::NoNews => {}
        After::TargetOnly => e.notify(folder(entered)),
        After::OldThenTarget => {
            e.notify(folder(left));
            settle(w, &mut e);
            e.notify(folder(entered));
        }
    }
    settle(w, &mut e);
    // The failed step's own next try, and a last look.
    w.clock.advance(3_600_000_000_000);
    settle(w, &mut e);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, &mut e);
    e
}

/// The end every scene must reach.
fn assert_moved_not_deleted(w: &World, e: &Engine<MemStore>, from: usize, to: &[&str], what: &str) {
    let sent = &w.remote.log[from..];
    assert!(
        !sent.iter().any(|r| r.starts_with("delete")),
        "{what}: a delete was sent to Hearth: {sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|r| r.starts_with("make_folder") || r.starts_with("create")),
        "{what}: the item was made again on Hearth: {sent:?}"
    );
    assert!(
        w.remote.id_at(to).is_some(),
        "{what}: Hearth holds the item where it was moved"
    );
    assert!(w.fs.exists(to), "{what}: the device holds it there");
    assert!(
        e.observe().expect("observable").problems.is_empty(),
        "{what}: nothing is listed: {:#?}",
        e.observe().expect("observable").problems
    );
    assert_converged(w, e);
}

/// The folder's scenes: every volume, content and destination, with
/// every way on after the cut.
#[test]
fn e90_a_folder_the_engine_moved_is_not_deleted_on_hearth_after_a_cut_before_the_record() {
    let into_share: (fn(&mut World), &[&str], &[&str]) = (
        |w| w.remote.client_move(&["n1"], &["team", "n4", "n7"]),
        &["team", "n4", "n7"],
        &["team", "n4"],
    );
    let inside_home: (fn(&mut World), &[&str], &[&str]) = (
        |w| w.remote.client_move(&["n1"], &["home-dir", "n7"]),
        &["home-dir", "n7"],
        &["home-dir"],
    );
    let mut seed = 93_806;
    for birth_times in [false, true] {
        for full in [false, true] {
            for (change, to, entered) in [into_share, inside_home] {
                for after in AFTERS {
                    seed += 1;
                    let what = format!(
                        "birth times {birth_times}, full {full}, to {to:?}, then {after:?}"
                    );
                    let (mut w, e, from) =
                        cut_after_the_rename(seed, birth_times, full, change, &["n1"], to);
                    let e = go_on(&mut w, e, after, &[], entered);
                    assert_moved_not_deleted(&w, &e, from, to, &what);
                    if full {
                        let mut at: Vec<&str> = to.to_vec();
                        at.push("f.txt");
                        assert_eq!(
                            w.fs.read_file(&at).as_deref(),
                            Some(&b"kept"[..]),
                            "{what}: the file came with its folder"
                        );
                    }
                }
            }
        }
    }
}

/// A file's scenes. The engine's rename leaves a file's size and time,
/// which a read knows it by, so only the step's own half is new for it:
/// with no news before the retry, the step finishes the record.
#[test]
fn e90_a_file_the_engine_moved_is_not_deleted_on_hearth_after_a_cut_before_the_record() {
    let mut seed = 93_906;
    for birth_times in [false, true] {
        for after in AFTERS {
            seed += 1;
            let what = format!("birth times {birth_times}, then {after:?}");
            let to: &[&str] = &["home-dir", "moved.txt"];
            let (mut w, e, from) = cut_after_the_rename(
                seed,
                birth_times,
                false,
                |w| {
                    w.remote
                        .client_move(&["top.txt"], &["home-dir", "moved.txt"]);
                },
                &["top.txt"],
                to,
            );
            let e = go_on(&mut w, e, after, &[], &["home-dir"]);
            assert_moved_not_deleted(&w, &e, from, to, &what);
        }
    }
}

/// Steps the engine, the clock standing still, until it rests; panics
/// when it has not rested within `bound` steps.
fn rests_within(w: &mut World, e: &mut Engine<MemStore>, bound: usize, what: &str) {
    for _ in 0..bound {
        match e.step(&mut w.env()).expect("no store failure") {
            crate::engine::StepOutcome::Worked => {}
            crate::engine::StepOutcome::Idle { .. } => return,
            crate::engine::StepOutcome::Paused(p) => panic!("{what}: paused: {p:?}"),
        }
    }
    panic!(
        "{what}: no rest in {bound} steps, {} listings asked",
        w.fs.calls.iter().filter(|c| **c == "list_dir").count()
    );
}

/// The second reading's finding 6: the file's scene, the cut, news of
/// the folder left alone, and then the folder entered cannot be listed
/// (`chmod u-r`, search left: a look at the file by its name still
/// answers). The item is held from the quiet period's confirmation while
/// it stands at the target; the hold asked for the target folder's read
/// at every settle, the read failed every time, and the engine never
/// rested (10,007 listings in 20,000 steps), syncing nothing else. Now
/// the read is asked once, the folder waits listed for its slow timer,
/// the engine rests, another file's change goes through meanwhile, no
/// delete is sent for the engine's own rename, and when the folder can
/// be listed again the record is finished.
#[test]
fn e90_an_item_held_at_a_target_that_cannot_be_listed_is_neither_spun_on_nor_deleted() {
    let mut seed = 93_950;
    for birth_times in [false, true] {
        seed += 1;
        let what = format!("birth times {birth_times}");
        let to: &[&str] = &["home-dir", "moved.txt"];
        let (mut w, mut e, from) = cut_after_the_rename(
            seed,
            birth_times,
            false,
            |w| {
                w.remote
                    .client_move(&["top.txt"], &["home-dir", "moved.txt"]);
            },
            &["top.txt"],
            to,
        );
        // News of the folder left: its read finds the file missing.
        e.notify(Event::FolderChanged(LocalPath::root()));
        w.fs.unlistable.push(LocalPath::from_strs(&["home-dir"]));
        rests_within(&mut w, &mut e, 200, &what);
        // Past the quiet period: the hold asks for the target's read,
        // which the disk refuses, and the engine must rest again.
        w.clock.advance(11_000_000_000);
        rests_within(&mut w, &mut e, 200, &what);
        w.clock.advance(11_000_000_000);
        rests_within(&mut w, &mut e, 200, &what);
        let sent = &w.remote.log[from..];
        assert!(
            !sent.iter().any(|r| r.starts_with("delete")),
            "{what}: a delete was sent while the file stands at the target: {sent:?}"
        );
        assert!(w.fs.exists(to), "{what}: the file stands at the target");
        // Nothing else is blocked (I10): a new file elsewhere goes up.
        w.fs.write(&["n1", "other.txt"], b"another change");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["n1"])));
        w.clock.advance(11_000_000_000);
        rests_within(&mut w, &mut e, 2_000, &what);
        assert_eq!(
            w.remote.read_path(&["n1", "other.txt"]).as_deref(),
            Some(&b"another change"[..]),
            "{what}: the other change went up meanwhile"
        );
        let sent = &w.remote.log[from..];
        assert!(
            !sent.iter().any(|r| r.starts_with("delete")),
            "{what}: {sent:?}"
        );
        // The folder can be listed again: its slow timer's read finds
        // the file, and the record is finished.
        w.fs.unlistable.clear();
        let e = go_on(&mut w, e, After::NoNews, &[], &["home-dir"]);
        let sent = &w.remote.log[from..];
        assert!(
            !sent.iter().any(|r| r.starts_with("delete")),
            "{what}: a delete was sent to Hearth: {sent:?}"
        );
        assert!(w.remote.id_at(to).is_some(), "{what}: Hearth holds it");
        assert!(w.fs.exists(to), "{what}: the device holds it");
        assert!(
            e.observe().expect("observable").problems.is_empty(),
            "{what}: nothing is listed: {:#?}",
            e.observe().expect("observable").problems
        );
        assert_converged(&w, &e);
    }
}

/// The review's finding 3: after the cut, and before anything is read,
/// the person deletes the moved file and makes another at the target,
/// which the volume gives the freed number. It is not the moved file (its
/// size differs), so the step does not take it for its own rename: the
/// person's delete is a delete on Hearth, and their file goes up as a new
/// one, never as a new version of the file Hearth moved.
#[test]
fn e90_a_file_made_at_the_target_under_the_freed_number_is_not_the_moved_file() {
    let to: &[&str] = &["home-dir", "moved.txt"];
    let (mut w, e, _) = cut_after_the_rename(
        93_990,
        false,
        false,
        |w| {
            w.remote
                .client_move(&["top.txt"], &["home-dir", "moved.txt"]);
        },
        &["top.txt"],
        to,
    );
    let moved_entry = w.remote.id_at(to).expect("Hearth moved the file there");
    let number = w.fs.file_id_at(to).expect("the file is at the target");
    w.fs.remove(to);
    w.fs.write_reusing_id(to, number, b"the person's own new file, of another size");
    assert_eq!(w.fs.file_id_at(to), Some(number), "the number was reused");
    let e = go_on(&mut w, e, After::NoNews, &[], &["home-dir"]);
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(to).as_deref(),
        Some(&b"the person's own new file, of another size"[..]),
        "the person's file is on Hearth"
    );
    assert_ne!(
        w.remote.id_at(to),
        Some(moved_entry),
        "the person's file is a new entry, not a version of the moved one"
    );
}

/// The review's finding 4: a share's folder, empty, that Hearth moves
/// into another folder. A read of the folder it left may come before the
/// read of the folder it entered, and notes the share's folder gone; the
/// folder found at the row's target afterwards is still the share's (the
/// engine moved it), never "a folder made after the share's was seen
/// missing": the share is not stopped over the engine's own rename.
#[test]
fn e90_an_empty_shares_folder_the_engine_moved_is_not_taken_for_the_persons() {
    for after in AFTERS {
        let what = format!("then {after:?}");
        let rename = |cut: Option<usize>| {
            let (mut w, mut e) = setup(93_950, VolumeRules::LINUX);
            w.fs.reuse_freed_ids();
            w.fs.birth_times = false;
            w.remote
                .add_mount("team:1", "share", "team:1", "team", "ada");
            w.remote.client_mkdir(&["home-dir"]);
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            let before = w.fs.calls.len();
            if let Some(at) = cut {
                w.fs.fail_at = Some((at + 1, crate::fs::FsError::Io("cut".into())));
            }
            hearth_changes(&mut w, &mut e, |w| {
                w.remote.mount_mut("team:1").path = "home-dir/team".into();
            });
            let at = (before..w.fs.calls.len())
                .rfind(|i| w.fs.calls[*i] == "rename_noreplace")
                .expect("a rename was made");
            (w, e, at)
        };
        let (_, _, at) = rename(None);
        let (mut w, e, _) = rename(Some(at));
        assert!(
            w.fs.exists(&["home-dir", "team"]),
            "{what}: the rename was made"
        );
        let from = w.remote.log.len();
        let e = go_on(&mut w, e, after, &[], &["home-dir"]);
        let sent = &w.remote.log[from..];
        assert!(
            !sent
                .iter()
                .any(|r| r.starts_with("delete") || r.starts_with("make_folder")),
            "{what}: {sent:?}"
        );
        assert!(
            e.observe().expect("observable").problems.is_empty(),
            "{what}: the share is not stopped: {:#?}",
            e.observe().expect("observable").problems
        );
        assert!(w.fs.exists(&["home-dir", "team"]), "{what}");
        assert_converged(&w, &e);
    }
}
