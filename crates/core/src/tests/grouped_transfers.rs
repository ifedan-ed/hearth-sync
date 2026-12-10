//! Transfers advanced together (`engine::exec::group`): many small files
//! in few steps, batches where Hearth offers them, several requests at
//! once, the flushes of many downloads together; and what must not
//! change for any of it: the order of what has an order, each file done
//! or refused alone, a stop in the middle resumed file by file.
//!
//! The kit's Hearth takes each file of a batch as a request of its own
//! (`testkit::watch`, which also notes the batches), so every fault of
//! the kit falls on one file of a batch as it would on one request.

use super::*;
use crate::engine::Event;
use crate::remote::BatchLimits;
use crate::testkit::Fault;

/// Hearth offers batches of at most `files` files.
fn offer_batches(w: &mut World, files: usize) {
    w.remote.limits.batch = Some(BatchLimits {
        files_max: files,
        bytes_max: 1 << 20,
    });
}

/// `n` small files in folders of ten, each with its own content.
fn small_files(n: usize) -> Vec<(Vec<String>, Vec<u8>)> {
    (0..n)
        .map(|i| {
            (
                vec![format!("d{}", i / 10), format!("f{i}.txt")],
                format!("content of file {i}").into_bytes(),
            )
        })
        .collect()
}

/// Writes the files into the kit's disk as a person's programs would.
fn write_local(w: &mut World, files: &[(Vec<String>, Vec<u8>)]) {
    for (path, body) in files {
        let parts: Vec<&str> = path.iter().map(String::as_str).collect();
        w.fs.mkdir_all(&parts[..parts.len() - 1]);
        w.fs.write(&parts, body);
    }
}

/// How often the kit's disk was asked for `call` since `from`.
fn disk_calls(w: &World, from: usize, call: &str) -> usize {
    w.fs.calls[from..].iter().filter(|c| **c == call).count()
}

/// How often the kit's Hearth was asked for `request` since `from`.
fn requests(w: &World, from: usize, request: &str) -> usize {
    w.remote.log[from..]
        .iter()
        .filter(|r| r.as_str() == request)
        .count()
}

/// A first sync down of many small files takes a few steps and a few
/// flushes of the journal for all of them, not several for each: the
/// files step together, and every file is still read, checked and put in
/// place as alone (the kit's witness holds the durability boundary at
/// every call).
#[test]
fn many_small_files_come_down_in_few_steps() {
    let (mut w, mut e) = setup(1, VolumeRules::LINUX);
    let files = small_files(120);
    w.remote.client_write_new_files(&files);
    let flushes = e.flushes();
    let steps = match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
        Settled::Idle { steps } => steps,
        other => panic!("did not settle: {other:?}"),
    };
    assert_converged(&w, &e);
    assert_eq!(w.fs.user_files().len(), 120);
    // Alone, each download is four steps and one flush at least.
    assert!(steps < 120, "{steps} steps for 120 files");
    assert!(
        e.flushes() - flushes < 60,
        "{} flushes of the journal for 120 files",
        e.flushes() - flushes
    );
    assert_empty(&e.observe().expect("observable").problems);
}

/// Where Hearth offers batches, small files travel in them, both ways,
/// within its limits; every file arrives whole and is recorded as synced
/// on its own answer.
#[test]
fn small_files_travel_in_batches_within_hearths_limits() {
    let (mut w, mut e) = setup(2, VolumeRules::LINUX);
    offer_batches(&mut w, 8);
    settle(&mut w, &mut e);
    let files = small_files(30);
    write_local(&mut w, &files);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 30);
    let up: Vec<usize> = w
        .remote
        .grouped
        .iter()
        .filter(|(what, _)| *what == "upload")
        .map(|(_, n)| *n)
        .collect();
    assert!(!up.is_empty(), "no batch was sent");
    assert!(up.iter().all(|n| (2..=8).contains(n)), "{up:?}");
    assert!(
        up.iter().sum::<usize>() >= 20,
        "most files go in batches: {up:?}"
    );

    // And down, to a second device's engine: the same files in batches.
    let (mut w2, mut e2) = setup(3, VolumeRules::LINUX);
    offer_batches(&mut w2, 8);
    w2.remote.client_write_new_files(&files);
    settle(&mut w2, &mut e2);
    assert_converged(&w2, &e2);
    let down: Vec<usize> = w2
        .remote
        .grouped
        .iter()
        .filter(|(what, _)| *what == "read")
        .map(|(_, n)| *n)
        .collect();
    assert!(!down.is_empty(), "no batch was read");
    assert!(down.iter().all(|n| (2..=8).contains(n)), "{down:?}");
}

/// Without the feature nothing is batched: every file has a request of
/// its own (an older Hearth), and the files still step together.
#[test]
fn an_older_hearth_gets_one_request_a_file() {
    let (mut w, mut e) = setup(4, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    let files = small_files(25);
    write_local(&mut w, &files);
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&w.remote.grouped);
    assert_eq!(requests(&w, from, "create_file"), 25);
}

/// With one transfer at a time and one operation a step (the settings a
/// person or a test may give), the same files sync the same way: the
/// grouped calls with one file each are the single requests.
#[test]
fn one_at_a_time_is_the_same_path_with_groups_of_one() {
    let mut world = World::new(5, VolumeRules::LINUX);
    let mut store = MemStore::new();
    watch_durability(&mut world, &mut store);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.parallel_transfers = 1;
    cfg.group_ops = 1;
    let mut e = Engine::new(store, cfg).expect("valid settings");
    offer_batches(&mut world, 8);
    let files = small_files(12);
    world.remote.client_write_new_files(&files[..6]);
    settle(&mut world, &mut e);
    write_local(&mut world, &files[6..]);
    e.notify(Event::WatcherOverflow);
    settle(&mut world, &mut e);
    assert_converged(&world, &e);
    assert_eq!(world.fs.user_files().len(), 12);
    assert_empty(&world.remote.grouped);
}

/// A file of a batch whose answer is lost is that file's lost answer and
/// nobody else's: the others are recorded on their own answers, and the
/// one is settled from Hearth's side (8.5), never created twice.
#[test]
fn a_lost_answer_in_a_batch_is_one_files_lost_answer() {
    let (mut w, mut e) = setup(6, VolumeRules::LINUX);
    offer_batches(&mut w, 16);
    settle(&mut w, &mut e);
    let files = small_files(10);
    write_local(&mut w, &files);
    e.notify(Event::WatcherOverflow);
    // The answers to the third creation and to one more are lost after
    // Hearth did them.
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("create_file".into()));
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 10);
    assert_empty(&conflict_copies(&w));
    assert_empty(&e.observe().expect("observable").problems);
    // Ten files, ten creations that Hearth did: the lost one was found,
    // not made again under another name.
    assert!(requests(&w, from, "create_file") <= 11);
}

/// A file of a batch that Hearth refuses is refused alone: one creation
/// is answered 503, and the other files of its batch are synced in that
/// same step; the one is sent again after its backoff, alone or with
/// others, and nothing stays listed.
#[test]
fn a_refused_file_of_a_batch_is_refused_alone() {
    let (mut w, mut e) = setup(7, VolumeRules::LINUX);
    offer_batches(&mut w, 16);
    w.remote.client_mkdir(&["d0"]);
    settle(&mut w, &mut e);
    let files = small_files(10);
    write_local(&mut w, &files);
    e.notify(Event::WatcherOverflow);
    w.remote.faults.push_back(Fault::RefuseRequest(
        "create_file".into(),
        503,
        "unavailable".into(),
    ));
    // Until the batch has gone: nine files are on Hearth, the refused one
    // is not, and nothing else was held back by it.
    for _ in 0..BOUND {
        if w.remote.files().len() >= 9 {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    assert_eq!(w.remote.files().len(), 9, "the batch's other files went");
    assert!(
        w.remote
            .grouped
            .iter()
            .any(|(what, n)| *what == "upload" && *n >= 2),
        "the files went in batches: {:?}",
        w.remote.grouped
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_eq!(w.remote.files().len(), 10);
    assert_empty(&conflict_copies(&w));
    assert_empty(&e.observe().expect("observable").problems);
}

/// A stop in the middle of a group (the process killed after any number
/// of steps, every batch of the store kept or the unflushed ones lost)
/// resumes file by file: what was done is found done, what was not is
/// done, nothing is transferred into a wrong place and nothing is left
/// listed or copied.
#[test]
fn a_stop_in_the_middle_of_a_group_resumes_file_by_file() {
    for lose in [false, true] {
        for stop_after in [1usize, 2, 3, 4, 5, 7, 9, 12] {
            let (mut w, mut e) = setup(8, VolumeRules::LINUX);
            offer_batches(&mut w, 8);
            settle(&mut w, &mut e);
            let down = small_files(20);
            w.remote.client_write_new_files(&down);
            let up: Vec<(Vec<String>, Vec<u8>)> = (0..20)
                .map(|i| {
                    (
                        vec!["mine".to_owned(), format!("m{i}.txt")],
                        format!("my file {i}").into_bytes(),
                    )
                })
                .collect();
            write_local(&mut w, &up);
            e.notify(Event::WatcherOverflow);
            // Into the transfers, then the stop.
            for _ in 0..BOUND {
                if !w.remote.grouped.is_empty() {
                    break;
                }
                let _ = step_or_wake(&mut w, &mut e);
            }
            for _ in 0..stop_after {
                let _ = step_or_wake(&mut w, &mut e);
            }
            let mut store = e.into_store();
            if lose {
                store.lose_unsynced(0);
                w.fs.power_cut();
            }
            let mut e = Engine::new(store, World::config(VolumeRules::LINUX)).expect("ok");
            settle(&mut w, &mut e);
            let case = format!("lose {lose}, stop after {stop_after}");
            assert_eq!(w.fs.user_files(), w.remote.files(), "{case}");
            assert_eq!(w.remote.files().len(), 40, "{case}");
            assert_empty(&conflict_copies(&w));
            let obs = e.observe().expect("observable");
            // A killed process leaves nothing listed and no temp file the
            // journal does not name. (A power cut may: a temp file whose
            // row was lost with bytes in it is kept and listed, by R17.)
            if !lose {
                assert!(obs.problems.is_empty(), "{case}: {:#?}", obs.problems);
                assert!(obs.recovered.is_empty(), "{case}: {:#?}", obs.recovered);
            }
        }
    }
}

/// The flushes of many downloads wait together: one grouped flush for
/// the temp files of a step and one for the folders its landings
/// changed, each path once, in place of a flush of the file and two of
/// folders for every download.
#[test]
fn downloads_flush_together() {
    let (mut w, mut e) = setup(9, VolumeRules::LINUX);
    w.remote.client_mkdir(&["d0"]);
    settle(&mut w, &mut e);
    let files: Vec<(Vec<String>, Vec<u8>)> = (0..40)
        .map(|i| {
            (
                vec!["d0".to_owned(), format!("g{i}.txt")],
                format!("g {i}").into_bytes(),
            )
        })
        .collect();
    w.remote.client_write_new_files(&files);
    let from = w.fs.calls.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    // Every temp file is flushed, once; the two folders a landing changes
    // (d0 and the engine's temporary folder) are flushed a few times for
    // the forty files, not twice for each.
    assert_eq!(disk_calls(&w, from, "sync_file"), 40);
    let dirs = disk_calls(&w, from, "sync_dir");
    assert!(
        dirs < 40,
        "{dirs} folder flushes for 40 landings in one folder"
    );
}

/// What has an order keeps it: a folder is made before the files in it
/// are sent, on Hearth and on the disk, whatever steps together; and a
/// file that replaces another is swapped and its replaced content
/// examined in its own step (R24), while new files beside it land
/// together.
#[test]
fn folders_come_first_and_a_replaced_file_keeps_its_window() {
    let (mut w, mut e) = synced(
        10,
        VolumeRules::LINUX,
        &[(&["keep", "old.txt"], b"first content")],
    );
    // Hearth: the old file changes, and new files arrive beside it and in
    // a new folder two levels down.
    w.remote
        .client_write(&["keep", "old.txt"], b"second content");
    let mut files = Vec::new();
    for i in 0..12 {
        files.push((
            vec!["keep".to_owned(), format!("n{i}.txt")],
            format!("new {i}").into_bytes(),
        ));
        files.push((
            vec!["a".to_owned(), "b".to_owned(), format!("deep{i}.txt")],
            format!("deep {i}").into_bytes(),
        ));
    }
    w.remote.client_write_new_files(&files);
    // The device: new files in a new folder of its own.
    let mine: Vec<(Vec<String>, Vec<u8>)> = (0..12)
        .map(|i| {
            (
                vec!["x".to_owned(), "y".to_owned(), format!("up{i}.txt")],
                format!("up {i}").into_bytes(),
            )
        })
        .collect();
    write_local(&mut w, &mine);
    e.notify(Event::WatcherOverflow);
    let from = w.remote.log.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert_empty(&conflict_copies(&w));
    assert_empty(&e.observe().expect("observable").problems);
    assert_eq!(
        w.fs.user_files().get("keep/old.txt").map(Vec::as_slice),
        Some(&b"second content"[..])
    );
    // Both folders were made on Hearth before the first file was sent.
    let log = &w.remote.log[from..];
    let first_file = log
        .iter()
        .position(|r| r == "create_file")
        .expect("files sent");
    let folders: Vec<usize> = log
        .iter()
        .enumerate()
        .filter(|(_, r)| r.as_str() == "make_folder")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(folders.len(), 2, "{log:?}");
    assert!(folders.iter().all(|i| *i < first_file), "{log:?}");
}

/// A first scan hashes its files without a flush of the journal for each:
/// a file's read at rest goes ahead of the rows other files' hashes
/// wrote, and waits only for its own (`durable`'s rule; the kit's witness
/// holds every call to it).
#[test]
fn a_first_scan_does_not_flush_for_every_file_it_hashes() {
    let (mut w, mut e) = setup(11, VolumeRules::LINUX);
    settle(&mut w, &mut e);
    let files: Vec<(Vec<String>, Vec<u8>)> = (0..200)
        .map(|i| {
            (
                vec![format!("d{}", i / 50), format!("h{i}.txt")],
                format!("hashed {i}").into_bytes(),
            )
        })
        .collect();
    write_local(&mut w, &files);
    e.notify(Event::WatcherOverflow);
    let flushes = e.flushes();
    // Until every file is hashed: the first request that sends one.
    let from = w.remote.log.len();
    for _ in 0..BOUND {
        if requests(&w, from, "create_file") > 0 {
            break;
        }
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    assert!(
        requests(&w, from, "create_file") > 0,
        "the files were hashed and planned"
    );
    let scan = e.flushes() - flushes;
    assert!(
        scan < 60,
        "{scan} flushes to scan and hash 200 files in 4 folders"
    );
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
}

/// A step's small files are spread over the requests that go at once:
/// forty files with four transfers at a time travel as four batches of
/// ten, not one of forty, and a batch never passes Hearth's limits.
#[test]
fn a_steps_small_files_are_spread_over_the_requests_at_once() {
    let (mut w, mut e) = setup(12, VolumeRules::LINUX);
    offer_batches(&mut w, 64);
    w.remote.client_mkdir(&["d"]);
    settle(&mut w, &mut e);
    let files: Vec<(Vec<String>, Vec<u8>)> = (0..40)
        .map(|i| {
            (
                vec!["d".to_owned(), format!("s{i}.txt")],
                format!("spread {i}").into_bytes(),
            )
        })
        .collect();
    write_local(&mut w, &files);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let up: Vec<usize> = w
        .remote
        .grouped
        .iter()
        .filter(|(what, _)| *what == "upload")
        .map(|(_, n)| *n)
        .collect();
    assert_eq!(up, vec![10, 10, 10, 10]);
}
