//! Reports of lost, overwritten, wrongly deleted and returning files from
//! the issue trackers of two other desktop sync clients (nextcloud/desktop
//! and opencloud-eu/desktop, 2025-12 to 2026-12), as scenes of this engine.
//! Only the order of events is taken from a report, never code. Each scene
//! names its report by number and asserts what docs/sync.md says of that
//! order: no content is lost, nothing leaves Hearth that the person did not
//! delete, and both sides are equal at the end. Where the fault there was a
//! race, the second event comes after every number of steps in a range, and
//! with a stop of the engine between.
//!
//! docs/others-reports.md has the table of all reports read, those that
//! older scenes cover among them.

use super::*;
use crate::engine::{Event, PauseReason};
use crate::names::LocalPath;
use crate::testkit::Fault;
use crate::tree::ProblemKind;

/// Paths and contents as text.
type Files = BTreeMap<String, String>;

fn text(files: BTreeMap<String, Vec<u8>>) -> Files {
    let mut out = Files::new();
    for (path, body) in files {
        out.insert(path, String::from_utf8_lossy(&body).into_owned());
    }
    out
}

fn disk(w: &World) -> Files {
    text(w.fs.user_files())
}

fn hearth(w: &World) -> Files {
    text(w.remote.files())
}

fn expected(files: &[(&str, &str)]) -> Files {
    let mut out = Files::new();
    for (path, body) in files {
        out.insert((*path).to_owned(), (*body).to_owned());
    }
    out
}

fn holds(files: &Files, body: &str) -> bool {
    files.values().any(|b| b == body)
}

/// The watcher names a folder.
fn read(e: &mut Engine<MemStore>, folder: &[&str]) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(folder)));
}

fn steps_on(w: &mut World, e: &mut Engine<MemStore>, steps: usize) {
    for _ in 0..steps {
        let _ = step_or_wake(w, e);
    }
}

/// Both sides are read whole, and the engine comes to rest.
fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// The slow timer's period passes, and both sides are read again.
fn an_hour_later(w: &mut World, e: &mut Engine<MemStore>) {
    settle(w, e);
    w.clock.advance(3_601_000_000_000);
    look(w, e);
}

/// The client is stopped and started again.
fn restarted(e: Engine<MemStore>) -> Engine<MemStore> {
    let cfg = e.config().clone();
    Engine::new(e.into_store(), cfg).expect("valid settings")
}

/// The removals sent to Hearth since `from`.
fn deletes(w: &World, from: usize) -> Vec<String> {
    let sent = w.remote.log[from..].iter();
    sent.filter(|r| r.starts_with("delete")).cloned().collect()
}

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    let problems = e.observe().expect("observable").problems;
    problems.into_iter().map(|p| (p.kind, p.path)).collect()
}

fn nothing_deleted(w: &World, from: usize, what: &str) {
    let sent = deletes(w, from);
    assert!(sent.is_empty(), "{what}: {sent:?}");
}

fn nothing_listed(e: &Engine<MemStore>, what: &str) {
    let problems = listed(e);
    assert!(problems.is_empty(), "{what}: {problems:?}");
}

/// `assert_converged`, for a disk that holds files the ignore rules leave
/// out: those whose path contains `ignored`.
fn assert_same_but(w: &World, e: &Engine<MemStore>, ignored: &str, what: &str) {
    let mut here = disk(w);
    here.retain(|path, _| !path.contains(ignored));
    assert_eq!(here, hearth(w), "{what}");
    let wrong = guarantees::i8_converged(&e.observe().expect("observable"));
    assert!(wrong.is_empty(), "{what}: {wrong:#?}");
}

// ----- renames and moves -----

/// Six files get new names, or go into a folder beside them; `back` undoes
/// it, as the file manager's undo does.
fn rename_six(w: &mut World, into: bool, back: bool) {
    for i in 0..6 {
        let old = format!("f{i}.txt");
        let new = format!("n{i}.txt");
        let was = ["p", old.as_str()];
        let renamed = ["p", new.as_str()];
        let moved = ["p", "in", old.as_str()];
        let is: &[&str] = if into { &moved } else { &renamed };
        if back {
            w.fs.rename(is, &was);
        } else {
            w.fs.rename(&was, is);
        }
    }
}

/// nextcloud/desktop 10868: files renamed (or moved into a folder), and the
/// renames undone before they were synced: the files were gone on both
/// sides.
#[test]
fn nextcloud_10868_renames_undone_at_once_lose_nothing() {
    for case in 0..8 {
        let (into, told, stop) = (case & 1 != 0, case & 2 != 0, case & 4 != 0);
        for cut in 0..40 {
            let what = format!("into {into}, told {told}, stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_001,
                VolumeRules::LINUX,
                &[
                    (&["p", "f0.txt"], b"0"),
                    (&["p", "f1.txt"], b"1"),
                    (&["p", "f2.txt"], b"2"),
                    (&["p", "f3.txt"], b"3"),
                    (&["p", "f4.txt"], b"4"),
                    (&["p", "f5.txt"], b"5"),
                ],
            );
            if told {
                e.notify(Event::OnlyAFullScanConfirms);
                settle(&mut w, &mut e);
            }
            let before = disk(&w);
            let from = w.remote.log.len();
            w.fs.mkdir_all(&["p", "in"]);
            rename_six(&mut w, into, false);
            read(&mut e, &["p"]);
            read(&mut e, &["p", "in"]);
            steps_on(&mut w, &mut e, cut);
            if stop {
                e = restarted(e);
                if told {
                    e.notify(Event::OnlyAFullScanConfirms);
                }
            }
            rename_six(&mut w, into, true);
            read(&mut e, &["p"]);
            read(&mut e, &["p", "in"]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            assert_eq!(disk(&w), before, "{what}");
            assert_eq!(hearth(&w), before, "{what}");
            nothing_deleted(&w, from, &what);
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 11153: a new folder is renamed right after it was
/// made, and filled under its new name: it was deleted on the server, and
/// what was put into it on the device.
#[test]
fn nextcloud_11153_a_new_folder_renamed_at_once_keeps_what_goes_into_it() {
    for case in 0..4 {
        let (told, stop) = (case & 1 != 0, case & 2 != 0);
        for cut in 0..40 {
            let what = format!("told {told}, stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(16_002, VolumeRules::WINDOWS, &[(&["k.txt"], b"k")]);
            if told {
                e.notify(Event::OnlyAFullScanConfirms);
                settle(&mut w, &mut e);
            }
            w.fs.mkdir_all(&["New folder"]);
            read(&mut e, &[]);
            steps_on(&mut w, &mut e, cut);
            if stop {
                e = restarted(e);
            }
            w.fs.rename(&["New folder"], &["Drama"]);
            w.fs.write(&["Drama", "1.txt"], b"one");
            w.fs.write(&["Drama", "in", "2.txt"], b"two");
            read(&mut e, &[]);
            read(&mut e, &["Drama"]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let want = [
                ("Drama/1.txt", "one"),
                ("Drama/in/2.txt", "two"),
                ("k.txt", "k"),
            ];
            assert_eq!(disk(&w), expected(&want), "{what}");
            let folders: Vec<String> = w.remote.folders().into_iter().collect();
            assert_eq!(folders, ["Drama", "Drama/in"], "{what}");
            assert_eq!(w.fs.user_folders(), w.remote.folders(), "{what}");
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 10137 (its overview of possible data loss): a folder is
/// renamed on another device while a program goes on saving into it under
/// the old path. What it saves stays, at whichever of the two places it was
/// written, and so does everything else in the folder.
#[test]
fn nextcloud_10137_saves_into_a_folder_another_device_renames_stay() {
    for stop in [false, true] {
        for cut in 0..40 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_003,
                VolumeRules::LINUX,
                &[
                    (&["d", "x.txt"], b"x"),
                    (&["d", "y.txt"], b"y"),
                    (&["d", "sub", "z.txt"], b"z"),
                ],
            );
            let from = w.remote.log.len();
            w.remote.client_move(&["d"], &["d2"]);
            e.notify(Event::RemoteHint);
            steps_on(&mut w, &mut e, cut);
            w.fs.write(&["d", "x.txt"], b"saved by the program");
            w.fs.write(&["d", "new.txt"], b"new by the program");
            if stop {
                e = restarted(e);
            }
            read(&mut e, &[]);
            read(&mut e, &["d"]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let there = hearth(&w);
            assert_eq!(disk(&w), there, "{what}");
            assert!(holds(&there, "saved by the program"), "{what}: {there:?}");
            assert!(holds(&there, "new by the program"), "{what}: {there:?}");
            assert_eq!(there.get("d2/y.txt").map(String::as_str), Some("y"));
            assert_eq!(there.get("d2/sub/z.txt").map(String::as_str), Some("z"));
            nothing_deleted(&w, from, &what);
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"x", b"y", b"z"]);
        }
    }
}

/// nextcloud/desktop 9318: a file of a folder could not be fetched (404,
/// though it is there), the person made a copy of the folder, and the
/// original was deleted on the device.
#[test]
fn nextcloud_9318_a_folder_copied_beside_one_that_fails_to_download_stays() {
    for refused in 0..4 {
        for cut in 0..12 {
            let what = format!("refused {refused} times, {cut} steps");
            let (mut w, mut e) = synced(16_004, VolumeRules::MACOS, &[(&["d", "a.txt"], b"a")]);
            let from = w.remote.log.len();
            w.remote.client_write(&["d", "x.pdf"], b"the document");
            for _ in 0..refused {
                w.remote.faults.push_back(Fault::RefuseRequest(
                    "read".into(),
                    404,
                    "not_found".into(),
                ));
            }
            e.notify(Event::RemoteHint);
            steps_on(&mut w, &mut e, cut);
            w.fs.write(&["d copy", "a.txt"], b"a");
            read(&mut e, &[]);
            an_hour_later(&mut w, &mut e);
            let want = [
                ("d copy/a.txt", "a"),
                ("d/a.txt", "a"),
                ("d/x.pdf", "the document"),
            ];
            assert_eq!(disk(&w), expected(&want), "{what}");
            nothing_deleted(&w, from, &what);
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 10087: a name whose letters come composed from one side
/// and decomposed from the other was taken for another item, and the file
/// was deleted on the server. Here the device's names change form, and
/// nothing is sent.
#[test]
fn nextcloud_10087_the_other_unicode_form_of_a_name_is_the_same_name() {
    let (folder, file) = ("pr\u{ea}t", "\u{e9}t\u{e9}.pdf");
    let (folder_nfd, file_nfd) = ("pre\u{302}t", "e\u{301}te\u{301}.pdf");
    for rules in [VolumeRules::MACOS, VolumeRules::LINUX, VolumeRules::WINDOWS] {
        for cut in 0..12 {
            let what = format!("{rules:?}, {cut} steps");
            let (mut w, mut e) = synced(16_005, rules, &[(&[folder, file], b"card")]);
            let id = w.remote.id_at(&[folder, file]);
            assert!(id.is_some(), "{what}");
            let there = hearth(&w);
            let from = w.remote.log.len();
            w.fs.rename(&[folder, file], &[folder, file_nfd]);
            read(&mut e, &[folder]);
            steps_on(&mut w, &mut e, cut);
            w.fs.rename(&[folder], &[folder_nfd]);
            read(&mut e, &[]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            assert_eq!(hearth(&w), there, "{what}");
            assert_eq!(w.remote.id_at(&[folder, file]), id, "{what}");
            nothing_deleted(&w, from, &what);
            let here: Vec<String> = disk(&w).into_values().collect();
            assert_eq!(here, ["card"], "{what}");
        }
    }
}

// ----- deleted on Hearth, or gone from its answers -----

/// opencloud-eu/desktop 1375: a folder on the device loses its execute
/// right: its names can be read and nothing in it can be looked at. Its
/// files were deleted on the server. (The real disk layer refuses the whole
/// listing then: `list_dir` in crates/fs/src/linux/mod.rs.)
#[test]
fn opencloud_1375_a_folder_that_cannot_be_entered_deletes_nothing() {
    for stop in [false, true] {
        for cut in 0..12 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_010,
                VolumeRules::LINUX,
                &[
                    (&["docs", "a.txt"], b"a"),
                    (&["docs", "b.txt"], b"b"),
                    (&["other", "c.txt"], b"c"),
                ],
            );
            let from = w.remote.log.len();
            w.fs.write(&["other", "c.txt"], b"edited");
            read(&mut e, &["other"]);
            steps_on(&mut w, &mut e, cut);
            w.fs.unlistable.push(LocalPath::from_strs(&["docs"]));
            for name in ["a.txt", "b.txt"] {
                w.fs.denied.push(LocalPath::from_strs(&["docs", name]));
            }
            if stop {
                e = restarted(e);
            }
            e.notify(Event::OnlyAFullScanConfirms);
            look(&mut w, &mut e);
            an_hour_later(&mut w, &mut e);
            let want = [
                ("docs/a.txt", "a"),
                ("docs/b.txt", "b"),
                ("other/c.txt", "edited"),
            ];
            assert_eq!(hearth(&w), expected(&want), "{what}");
            nothing_deleted(&w, from, &what);
            let problems = listed(&e);
            let denied = problems.iter().any(|p| p.0 == ProblemKind::Denied);
            assert!(denied, "{what}: not told: {problems:?}");
            w.fs.unlistable.clear();
            w.fs.denied.clear();
            an_hour_later(&mut w, &mut e);
            assert_eq!(disk(&w), expected(&want), "{what}");
            nothing_listed(&e, &what);
            nothing_deleted(&w, from, &what);
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 11114 and 9464 (and opencloud-eu/desktop 1373, which
/// asks for the opposite): a team folder leaves the server's answers, its
/// app switched off or the share ended. The client deleted the folder on the
/// device, with ignored files, new files and edits never sent. By R6 the
/// folder stays as it is, listed; back on Hearth, it comes from there, and
/// the old folder is set aside whole, ignored and unsent files too (E144).
#[test]
fn nextcloud_11114_a_team_folder_that_leaves_keeps_everything_on_the_device() {
    for cut in 0..30 {
        let what = format!("{cut} steps");
        let mut cfg = World::config(VolumeRules::LINUX);
        cfg.ignore.push(".git/".to_owned());
        let mut w = World::new(16_011, VolumeRules::LINUX);
        let mut e = Engine::new(new_store(&mut w), cfg).expect("valid settings");
        w.remote.add_mount("t:1", "team", "home:9", "Team", "ada");
        w.remote.client_write(&["Team", "plan.txt"], b"plan");
        w.remote.client_write(&["Team", "notes.txt"], b"notes");
        w.remote.client_write(&["Team", "src", "main.txt"], b"main");
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        let from = w.remote.log.len();
        w.fs.write(&["Team", ".git", "config"], b"only here");
        w.fs.write(&["Team", "src", "new.txt"], b"new work");
        w.fs.write(&["Team", "notes.txt"], b"my edit");
        let before = disk(&w);
        e.notify(Event::WatcherOverflow);
        steps_on(&mut w, &mut e, cut);
        w.remote.mount_mut("t:1").listed = false;
        look(&mut w, &mut e);
        for _ in 0..2 {
            assert_eq!(disk(&w), before, "{what}");
            assert_empty(&hearth(&w));
            nothing_deleted(&w, from, &what);
            let gone = (ProblemKind::MountGone, "Team".to_owned());
            assert!(listed(&e).contains(&gone), "{what}: {:?}", listed(&e));
            e = restarted(e);
            an_hour_later(&mut w, &mut e);
        }
        w.remote.mount_mut("t:1").listed = true;
        look(&mut w, &mut e);
        an_hour_later(&mut w, &mut e);
        for body in ["plan", "main"] {
            assert!(holds(&hearth(&w), body), "{what}: {body} not on Hearth");
            assert!(holds(&disk(&w), body), "{what}: {body} not on the disk");
        }
        assert!(!holds(&hearth(&w), "only here"), "{what}");
        assert_same_but(&w, &e, ".git/", &what);
        let l = listed(&e);
        assert!(
            matches!(l.as_slice(), [(ProblemKind::Recovered, _)]),
            "{what}: {l:?}"
        );
        nothing_deleted(&w, from, &what);
        assert_nothing_lost(&w, &[b"plan", b"notes", b"main", b"new work", b"my edit"]);
        assert_nothing_lost(&w, &[b"only here"]);
    }
}

/// nextcloud/desktop 11547 (the change offered for 11114): a folder is
/// deleted on the server while the device's copy holds an ignored file, a
/// new file and an edit, some levels deep. By rows B and F the new file and
/// the edit go up again at their places, the ignored file stays on the
/// device, and the rest goes. What had reached Hearth before the deletion
/// was deleted with the folder and stays deleted.
#[test]
fn nextcloud_11547_a_folder_deleted_there_keeps_what_was_never_sent() {
    for stop in [false, true] {
        for cut in 0..30 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_012,
                VolumeRules::LINUX,
                &[
                    (&["d", "plan.txt"], b"plan"),
                    (&["d", "notes.txt"], b"notes"),
                    (&["d", "deep", "in", "x.txt"], b"x"),
                ],
            );
            let from = w.remote.log.len();
            w.fs.write(&["d", "deep", "in", "~$x.txt"], b"only here");
            w.fs.write(&["d", "deep", "new.txt"], b"new work");
            w.fs.write(&["d", "notes.txt"], b"my edit");
            e.notify(Event::WatcherOverflow);
            steps_on(&mut w, &mut e, cut);
            let sent = hearth(&w);
            let mut want = Files::new();
            for (path, body) in [("d/deep/new.txt", "new work"), ("d/notes.txt", "my edit")] {
                if !holds(&sent, body) {
                    want.insert(path.to_owned(), body.to_owned());
                }
            }
            w.remote.client_delete(&["d"]);
            if stop {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            an_hour_later(&mut w, &mut e);
            assert_eq!(hearth(&w), want, "{what}");
            let ignored = w.fs.read_file(&["d", "deep", "in", "~$x.txt"]);
            assert_eq!(ignored.as_deref(), Some(&b"only here"[..]), "{what}");
            assert_same_but(&w, &e, "~$", &what);
            nothing_deleted(&w, from, &what);
            assert_nothing_lost(&w, &[b"plan", b"notes", b"x", b"new work", b"my edit"]);
        }
    }
}

/// nextcloud/desktop 8577, 5342, 10089 and 11449, opencloud-eu/desktop 1040:
/// a folder deleted by one person came back from another's Windows machine,
/// which could not remove its copy (a file in it open), or stayed there as a
/// tree of empty folders. Here the copy waits for the open file, is never
/// sent up, also over a stop, and goes once the file is closed.
#[test]
fn nextcloud_5342_a_folder_deleted_there_with_an_open_file_here_never_returns() {
    for cut in 0..40 {
        let what = format!("stopped after {cut} steps");
        let (mut w, mut e) = synced(16_013, VolumeRules::WINDOWS, &[(&["k.txt"], b"k")]);
        for i in 0..12 {
            let sub = format!("s{i}");
            let body = format!("file {i}");
            let path = ["top", sub.as_str(), "in", "f.txt"];
            w.remote.client_write(&path, body.as_bytes());
        }
        look(&mut w, &mut e);
        assert_converged(&w, &e);
        let open = ["top", "s3", "in", "f.txt"];
        w.fs.in_use.push(LocalPath::from_strs(&open));
        let from = w.remote.log.len();
        w.remote.client_delete(&["top"]);
        e.notify(Event::RemoteHint);
        steps_on(&mut w, &mut e, cut);
        e = restarted(e);
        look(&mut w, &mut e);
        an_hour_later(&mut w, &mut e);
        assert!(w.fs.exists(&open), "{what}: an open file was taken away");
        let kinds: Vec<ProblemKind> = listed(&e).into_iter().map(|p| p.0).collect();
        assert!(kinds.contains(&ProblemKind::InUse), "{what}: {kinds:?}");
        assert_eq!(hearth(&w), expected(&[("k.txt", "k")]), "{what}");
        w.fs.in_use.clear();
        an_hour_later(&mut w, &mut e);
        assert!(!w.fs.exists(&["top"]), "{what}: {:?}", w.fs.user_folders());
        assert_empty(&w.remote.folders());
        let sent = w.remote.log[from..].iter();
        let made = sent.filter(|r| *r == "make_folder" || *r == "create_file");
        assert_eq!(made.count(), 0, "{what}: sent up again");
        nothing_listed(&e, &what);
        assert_converged(&w, &e);
    }
}

/// nextcloud/desktop 10796: in a shared folder, files deleted by one of the
/// two people came back, also when the client was off during the deletion.
/// One file is deleted on the device and one on the web while the client is
/// stopped, for longer than Hearth keeps its markers or not.
#[test]
fn nextcloud_10796_files_deleted_in_a_share_stay_deleted_over_a_stop() {
    for away in [false, true] {
        for cut in 0..30 {
            let what = format!("away {away}, {cut} steps");
            let (mut w, mut e) = setup(16_014, VolumeRules::WINDOWS);
            w.remote.add_mount("s:1", "share", "home:9", "Team", "ada");
            w.remote.client_write(&["Team", "a.txt"], b"a");
            w.remote.client_write(&["Team", "b.txt"], b"b");
            w.remote.client_write(&["Team", "c.txt"], b"c");
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            w.fs.remove(&["Team", "a.txt"]);
            read(&mut e, &["Team"]);
            steps_on(&mut w, &mut e, cut);
            w.remote.client_delete(&["Team", "b.txt"]);
            if away {
                w.remote.expire_markers();
            }
            e = restarted(e);
            look(&mut w, &mut e);
            an_hour_later(&mut w, &mut e);
            assert_eq!(disk(&w), expected(&[("Team/c.txt", "c")]), "{what}");
            nothing_listed(&e, &what);
            assert_converged(&w, &e);
        }
    }
}

/// opencloud-eu/opencloud 2765 and 2971, opencloud-eu/desktop 830,
/// nextcloud/desktop 11665: the server said "not found", or failed, for
/// folders that were there, and clients deleted them on the devices and
/// then on the server. Every kind of reading request is refused, once and
/// three times, after a start with and without a cursor still good.
#[test]
fn opencloud_2765_not_found_for_what_is_there_deletes_nothing() {
    for request in ["mounts", "changes", "tree", "read"] {
        for (status, code) in [(404, "not_found"), (503, "unavailable")] {
            // Every session has its mounts: no 404 is given for them.
            if request == "mounts" && status == 404 {
                continue;
            }
            for case in 0..4 {
                let (expired, times) = (case & 1 != 0, if case & 2 == 0 { 1 } else { 3 });
                let what = format!("{request} {status}, {times} times, expired {expired}");
                let (mut w, e) = synced(
                    16_015,
                    VolumeRules::LINUX,
                    &[
                        (&["d", "a.txt"], b"a"),
                        (&["d", "in", "b.txt"], b"b"),
                        (&["e", "c.txt"], b"c"),
                    ],
                );
                w.remote.client_write(&["n", "new.txt"], b"new");
                let there = hearth(&w);
                let from = w.remote.log.len();
                if expired {
                    w.remote.expire_markers();
                }
                for _ in 0..times {
                    w.remote.faults.push_back(Fault::RefuseRequest(
                        request.into(),
                        status,
                        code.into(),
                    ));
                }
                let mut e = restarted(e);
                settle(&mut w, &mut e);
                for body in ["a", "b", "c"] {
                    assert!(holds(&disk(&w), body), "{what}: {body} was removed");
                }
                w.remote.faults.clear();
                an_hour_later(&mut w, &mut e);
                assert_eq!(hearth(&w), there, "{what}");
                assert_eq!(disk(&w), there, "{what}");
                nothing_deleted(&w, from, &what);
                assert_converged(&w, &e);
            }
        }
    }
}

/// opencloud-eu/opencloud 2971, further: the server's listing is answered as
/// good and leaves out a folder that is there. While the device's cursor is
/// good it asks for no listing, and nothing leaves it. After an expired one
/// a finished listing is believed, as docs/sync.md says: the synced copies
/// may leave the device, but nothing is deleted on Hearth, and the next
/// whole listing brings them back.
#[test]
fn opencloud_2971_a_listing_that_leaves_a_folder_out_deletes_nothing_on_hearth() {
    for expired in [false, true] {
        let what = format!("expired {expired}");
        let (mut w, e) = synced(
            16_016,
            VolumeRules::LINUX,
            &[
                (&["d", "a.txt"], b"a"),
                (&["d", "in", "b.txt"], b"b"),
                (&["e", "c.txt"], b"c"),
            ],
        );
        for path in [
            &["d"][..],
            &["d", "a.txt"],
            &["d", "in"],
            &["d", "in", "b.txt"],
        ] {
            let id = w.remote.id_at(path).expect("it is there");
            let id = id.0.parse().expect("the fake's ids are numbers");
            w.remote.listing_skips.insert(id);
        }
        w.remote.client_write(&["one.txt"], b"one");
        if expired {
            w.remote.expire_markers();
        }
        let from = w.remote.log.len();
        let mut e = restarted(e);
        look(&mut w, &mut e);
        an_hour_later(&mut w, &mut e);
        if !expired {
            assert_eq!(disk(&w), hearth(&w), "removed with a good cursor");
        }
        nothing_deleted(&w, from, &what);
        w.remote.listing_skips.clear();
        w.remote.client_write(&["two.txt"], b"two");
        w.remote.expire_markers();
        look(&mut w, &mut e);
        an_hour_later(&mut w, &mut e);
        let want = [
            ("d/a.txt", "a"),
            ("d/in/b.txt", "b"),
            ("e/c.txt", "c"),
            ("one.txt", "one"),
            ("two.txt", "two"),
        ];
        assert_eq!(hearth(&w), expected(&want), "{what}");
        nothing_deleted(&w, from, &what);
        assert_converged(&w, &e);
    }
}

// ----- an edit against a deletion, a creation against a creation -----

/// opencloud-eu/desktop 1379: a file is deleted on the server, and the
/// person saves it before the device has removed its copy: the save was
/// deleted. By row B it goes up again. (The save that lands between the look
/// and the removal itself: `r52_an_edit_that_lands_during_a_delete_goes_back_and_up`.)
#[test]
fn opencloud_1379_an_edit_before_the_removal_is_kept() {
    for case in 0..4 {
        let (by_rename, stop) = (case & 1 != 0, case & 2 != 0);
        for cut in 0..30 {
            let what = format!("by rename {by_rename}, stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_020,
                VolumeRules::LINUX,
                &[(&["d", "a.txt"], b"a"), (&["d", "k.txt"], b"k")],
            );
            w.remote.client_delete(&["d", "a.txt"]);
            e.notify(Event::RemoteHint);
            steps_on(&mut w, &mut e, cut);
            if by_rename {
                w.fs.save_by_rename(&["d", "a.txt"], b"edited");
            } else {
                w.fs.write(&["d", "a.txt"], b"edited");
            }
            if stop {
                e = restarted(e);
            }
            read(&mut e, &["d"]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let want = [("d/a.txt", "edited"), ("d/k.txt", "k")];
            assert_eq!(hearth(&w), expected(&want), "{what}");
            assert_eq!(disk(&w), expected(&want), "{what}");
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"a", b"edited"]);
        }
    }
}

/// nextcloud/desktop 11744: the same from the other side: the person saves
/// the file, and it is deleted on the server while the save is on its way.
/// The upload was refused for ever, for its condition named a file that was
/// gone. An edit that had reached Hearth was deleted there with the file,
/// and stays deleted; any other goes up as a new file.
#[test]
fn nextcloud_11744_an_edit_sent_to_a_file_just_deleted_goes_up_as_new() {
    for stop in [false, true] {
        let mut kept = 0;
        for cut in 0..30 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(16_021, VolumeRules::MACOS, &[(&["notes.txt"], b"old")]);
            w.fs.write(&["notes.txt"], b"edited");
            read(&mut e, &[]);
            steps_on(&mut w, &mut e, cut);
            let arrived = holds(&hearth(&w), "edited");
            w.remote.client_delete(&["notes.txt"]);
            if stop {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            an_hour_later(&mut w, &mut e);
            kept += usize::from(!arrived);
            assert_eq!(holds(&hearth(&w), "edited"), !arrived, "{what}");
            nothing_listed(&e, &what);
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"old", b"edited"]);
        }
        assert!(kept > 0, "the edit was always there first");
    }
}

/// nextcloud/desktop 11699: the person deletes a file (or its folder), and
/// somebody else saves it, or puts a new file beside it, before the deletion
/// arrives: the server deleted the newer content. By row E and I3 it stays,
/// and comes to the device.
#[test]
fn nextcloud_11699_a_delete_never_takes_a_content_the_device_has_not_seen() {
    for case in 0..6 {
        let (act, stop) = (case % 3, case >= 3);
        for cut in 0..40 {
            let what = format!("act {act}, stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_022,
                VolumeRules::LINUX,
                &[
                    (&["top", "d", "a.txt"], b"a"),
                    (&["top", "d", "b.txt"], b"b"),
                    (&["top", "k.txt"], b"k"),
                ],
            );
            if act == 0 {
                w.fs.remove(&["top", "d", "a.txt"]);
                read(&mut e, &["top", "d"]);
            } else {
                w.fs.remove(&["top", "d"]);
                read(&mut e, &["top"]);
            }
            steps_on(&mut w, &mut e, cut);
            let theirs = if act == 2 { "new.txt" } else { "a.txt" };
            w.remote.client_write(&["top", "d", theirs], b"theirs");
            if stop {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            an_hour_later(&mut w, &mut e);
            let path = format!("top/d/{theirs}");
            let there = hearth(&w);
            let kept = there.get(&path).map(String::as_str);
            assert_eq!(kept, Some("theirs"), "{what}");
            assert!(holds(&there, "k"), "{what}");
            assert_eq!(disk(&w), there, "{what}");
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"a", b"b", b"k", b"theirs"]);
        }
    }
}

/// nextcloud/desktop 11699 again: the longest such wait is the question
/// before many removals (11479 asks for one). A file saved on the web while
/// the question stands is not among those that "go on" deletes.
#[test]
fn nextcloud_11699_a_save_made_while_the_question_stands_is_not_deleted() {
    let name = |i: usize| format!("f{i}.txt");
    let (mut w, mut e) = setup(16_023, VolumeRules::LINUX);
    for i in 0..120 {
        let body = format!("old {i}");
        w.remote.client_write(&[name(i).as_str()], body.as_bytes());
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    for i in 0..=100 {
        w.fs.remove(&[name(i).as_str()]);
    }
    e.notify(Event::WatcherOverflow);
    let token = match run_to_idle(&mut e, &mut w, BOUND).expect("no store failure") {
        Settled::Paused(PauseReason::MassChange(v)) => v.token,
        other => panic!("no question: {other:?}"),
    };
    w.remote.client_write(&["f5.txt"], b"theirs");
    e.approve_mass_change(token);
    settle(&mut w, &mut e);
    look(&mut w, &mut e);
    let there = hearth(&w);
    assert_eq!(there.get("f5.txt").map(String::as_str), Some("theirs"));
    assert_eq!(there.len(), 20, "the others went: {:?}", there.keys());
    assert_converged(&w, &e);
}

/// opencloud-eu/desktop 1377: the server has a new file, and the person
/// makes one of the same name before it has come down: the person's was
/// overwritten. Here both contents stay.
#[test]
fn opencloud_1377_a_file_made_where_a_download_will_land_is_kept() {
    for stop in [false, true] {
        for cut in 0..30 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(16_024, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
            w.remote.client_write(&["n.txt"], b"theirs");
            e.notify(Event::RemoteHint);
            steps_on(&mut w, &mut e, cut);
            w.fs.write(&["n.txt"], b"written by the person");
            if stop {
                e = restarted(e);
            }
            read(&mut e, &[]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let there = hearth(&w);
            assert!(holds(&there, "written by the person"), "{what}: {there:?}");
            assert_eq!(disk(&w), there, "{what}");
            assert_converged(&w, &e);
            assert_nothing_lost(&w, &[b"theirs", b"written by the person"]);
        }
    }
}

// ----- what programs do in a folder -----

/// nextcloud/desktop 9858: a program makes its lock files beside a drawing
/// and removes them when it closes: the folders above were deleted on the
/// server. One of the two names is ignored here, the other is synced.
#[test]
fn nextcloud_9858_lock_files_that_come_and_go_take_no_folder_with_them() {
    for stop in [false, true] {
        for cut in 0..40 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_030,
                VolumeRules::WINDOWS,
                &[
                    (&["cad", "plans", "a.dwg"], b"drawing"),
                    (&["cad", "studies", "s.txt"], b"study"),
                ],
            );
            let before = hearth(&w);
            let folder = w.remote.id_at(&["cad", "plans"]);
            let from = w.remote.log.len();
            w.fs.write(&["cad", "plans", "~$a.dwg"], b"lock");
            w.fs.write(&["cad", "plans", "a.dwl"], b"lock too");
            read(&mut e, &["cad", "plans"]);
            steps_on(&mut w, &mut e, cut);
            w.fs.remove(&["cad", "plans", "~$a.dwg"]);
            w.fs.remove(&["cad", "plans", "a.dwl"]);
            if stop {
                e = restarted(e);
            }
            read(&mut e, &["cad", "plans"]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            assert_eq!(hearth(&w), before, "{what}");
            assert_eq!(w.remote.id_at(&["cad", "plans"]), folder, "{what}");
            let sent = deletes(&w, from);
            assert!(!sent.iter().any(|r| r == "delete_folder"), "{what}");
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 10645: a program saves by renaming the old version to a
/// name the ignore rules leave out and writing a new file under the old
/// name: the server kept the version before for good, and all looked synced.
#[test]
fn nextcloud_10645_saving_over_a_backup_with_an_ignored_name_goes_up() {
    for stop in [false, true] {
        for cut in 0..30 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_031,
                VolumeRules::MACOS,
                &[(&["scene.txt"], b"version 0"), (&["k.txt"], b"k")],
            );
            for save in 1..=3 {
                w.fs.remove(&["scene.tmp"]);
                w.fs.rename(&["scene.txt"], &["scene.tmp"]);
                read(&mut e, &[]);
                steps_on(&mut w, &mut e, cut);
                if stop {
                    e = restarted(e);
                }
                let body = format!("version {save}");
                w.fs.write(&["scene.txt"], body.as_bytes());
                read(&mut e, &[]);
                steps_on(&mut w, &mut e, cut / 2);
            }
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let want = [("k.txt", "k"), ("scene.txt", "version 3")];
            assert_eq!(hearth(&w), expected(&want), "{what}");
            let backup = w.fs.read_file(&["scene.tmp"]);
            assert_eq!(backup.as_deref(), Some(&b"version 2"[..]), "{what}");
            assert_same_but(&w, &e, ".tmp", &what);
            nothing_listed(&e, &what);
        }
    }
}

/// nextcloud/desktop 9641 and 11044: a file moved into the folder from
/// elsewhere, with its old times, was taken for one the server had deleted,
/// and removed. It comes in at any step of a run that also removes a file.
#[test]
fn nextcloud_9641_a_file_moved_in_from_outside_goes_up() {
    for stop in [false, true] {
        for cut in 0..30 {
            let what = format!("stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(
                16_032,
                VolumeRules::MACOS,
                &[(&["gone.txt"], b"gone"), (&["k.txt"], b"k")],
            );
            w.remote.client_delete(&["gone.txt"]);
            w.remote.client_write(&["n.txt"], b"n");
            e.notify(Event::RemoteHint);
            steps_on(&mut w, &mut e, cut);
            w.fs.write(&["in.sql"], b"moved in");
            w.fs.touch_before_birth(&["in.sql"], 500_000_000);
            if stop {
                e = restarted(e);
            }
            read(&mut e, &[]);
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let want = [("in.sql", "moved in"), ("k.txt", "k"), ("n.txt", "n")];
            assert_eq!(disk(&w), expected(&want), "{what}");
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 10099: a file put into a folder shared read-only was
/// deleted on the device. It stays where it is, listed, also over a stop.
#[test]
fn nextcloud_10099_a_file_put_into_a_read_only_share_stays() {
    for cut in 0..20 {
        let what = format!("{cut} steps");
        let (mut w, mut e) = setup(16_033, VolumeRules::MACOS);
        w.remote.add_mount("s:1", "share", "home:9", "Read", "ada");
        w.remote.mount_mut("s:1").perms = 1;
        w.remote.client_write(&["Read", "k.txt"], b"k");
        settle(&mut w, &mut e);
        let from = w.remote.log.len();
        w.remote.client_write(&["Read", "n.txt"], b"n");
        e.notify(Event::RemoteHint);
        steps_on(&mut w, &mut e, cut);
        w.fs.write(&["Read", "keepme.txt"], b"keep me");
        read(&mut e, &["Read"]);
        for _ in 0..2 {
            an_hour_later(&mut w, &mut e);
            assert!(holds(&disk(&w), "keep me"), "{what}: {:?}", disk(&w));
            assert!(!holds(&hearth(&w), "keep me"), "{what}");
            let told = (ProblemKind::ReadOnly, "Read/keepme.txt".to_owned());
            assert_eq!(listed(&e), [told], "{what}");
            e = restarted(e);
        }
        assert_same_but(&w, &e, "keepme", &what);
        nothing_deleted(&w, from, &what);
    }
}

/// nextcloud/desktop 11185: two names of one file (a hard link) in the
/// folder: the journal could not hold both, and each sync found one of them
/// lost. They are two files on Hearth, and at rest nothing is sent.
#[test]
fn nextcloud_11185_two_names_of_one_file_are_two_files_at_rest() {
    for rules in [VolumeRules::LINUX, VolumeRules::MACOS] {
        let what = format!("{rules:?}");
        let (mut w, mut e) = synced(16_034, rules, &[(&["d", "a.txt"], b"a")]);
        let from = w.remote.log.len();
        w.fs.hard_link(&["d", "a.txt"], &["d", "b.txt"]);
        read(&mut e, &["d"]);
        settle(&mut w, &mut e);
        let want = [("d/a.txt", "a"), ("d/b.txt", "a")];
        assert_eq!(hearth(&w), expected(&want), "{rules:?}");
        for _ in 0..2 {
            e = restarted(e);
            an_hour_later(&mut w, &mut e);
            assert_eq!(hearth(&w), expected(&want), "{rules:?}");
            nothing_deleted(&w, from, &what);
        }
        let made = w.remote.log.iter().filter(|r| *r == "create_file").count();
        assert_eq!(made, 1, "{rules:?}: sent again and again");
        // Written through one name, both have it.
        w.fs.write(&["d", "a.txt"], b"edited");
        read(&mut e, &["d"]);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        let want = [("d/a.txt", "edited"), ("d/b.txt", "edited")];
        assert_eq!(hearth(&w), expected(&want), "{rules:?}");
        nothing_deleted(&w, from, &what);
        assert_converged(&w, &e);
    }
}

/// Writes a file as the web does, or as the person on the device.
fn put(w: &mut World, web: bool, name: &str, body: &[u8]) {
    if web {
        w.remote.client_write(&[name], body);
    } else {
        w.fs.write(&[name], body);
    }
}

/// Deletes one so.
fn take(w: &mut World, web: bool, name: &str) {
    if web {
        w.remote.client_delete(&[name]);
    } else {
        w.fs.remove(&[name]);
    }
}

/// nextcloud/desktop 10537: a burst of writes and deletes on one side: a
/// deleted file came back on the other. The burst is made on the web or on
/// the device, in three parts with some steps between.
#[test]
fn nextcloud_10537_a_burst_of_writes_and_deletes_brings_nothing_back() {
    for case in 0..4 {
        let (web, stop) = (case & 1 != 0, case & 2 != 0);
        for cut in 0..40 {
            let what = format!("web {web}, stop {stop}, {cut} steps");
            let (mut w, mut e) = synced(16_035, VolumeRules::LINUX, &[(&["k.txt"], b"k")]);
            for name in ["t0", "t1", "t2", "t3", "t4", "t5"] {
                put(&mut w, web, name, name.as_bytes());
            }
            e.notify(Event::RemoteHint);
            read(&mut e, &[]);
            steps_on(&mut w, &mut e, cut);
            take(&mut w, web, "t0");
            take(&mut w, web, "t2");
            put(&mut w, web, "t1", b"again");
            e.notify(Event::RemoteHint);
            read(&mut e, &[]);
            steps_on(&mut w, &mut e, cut / 3);
            put(&mut w, web, "t2", b"made again");
            take(&mut w, web, "t2");
            take(&mut w, web, "t4");
            if stop {
                e = restarted(e);
            }
            look(&mut w, &mut e);
            an_hour_later(&mut w, &mut e);
            let want = [("k.txt", "k"), ("t1", "again"), ("t3", "t3"), ("t5", "t5")];
            assert_eq!(disk(&w), expected(&want), "{what}");
            assert_eq!(hearth(&w), expected(&want), "{what}");
            assert_converged(&w, &e);
        }
    }
}

// ----- transfers cut short -----

/// nextcloud/desktop 11691: the server failed one request right after it had
/// taken an upload; the file was recorded as synced, not found there at the
/// next run, and deleted on the device. Every request of an upload in chunks
/// is answered 503 three times, or takes effect with its answer lost.
#[test]
fn nextcloud_11691_an_upload_that_fails_at_any_request_keeps_the_file() {
    for case in 0..4 {
        let (lost, stop) = (case & 1 != 0, case & 2 != 0);
        for at in 0..16 {
            let what = format!("lost {lost}, stop {stop}, request {at}");
            let (mut w, mut e) = super::rulings_r20_r41::sessions(16_040);
            w.remote.client_write(&["d", "k.txt"], b"k");
            settle(&mut w, &mut e);
            w.fs.write(&["d", "photo.arw"], b"a photo sent in chunks");
            read(&mut e, &["d"]);
            let from = w.remote.log.len();
            for _ in 0..60 {
                if w.remote.log.len() >= from + at {
                    break;
                }
                steps_on(&mut w, &mut e, 1);
            }
            if lost {
                w.remote.faults.push_back(Fault::LostAfter);
            } else {
                let down = Fault::Refuse(503, "unavailable".into());
                w.remote.faults.extend([down.clone(), down.clone(), down]);
            }
            steps_on(&mut w, &mut e, 1);
            if stop {
                e = restarted(e);
            }
            an_hour_later(&mut w, &mut e);
            let want = [("d/k.txt", "k"), ("d/photo.arw", "a photo sent in chunks")];
            assert_eq!(disk(&w), expected(&want), "{what}");
            assert_eq!(hearth(&w), expected(&want), "{what}");
            nothing_deleted(&w, from, &what);
            assert_converged(&w, &e);
        }
    }
}

/// nextcloud/desktop 10547: the power went while files came down; after the
/// start their contents were empty, were taken for the person's edits, and
/// replaced the files on the server. What Hearth has never changes here,
/// and the device ends with it.
#[test]
fn nextcloud_10547_a_power_cut_during_downloads_sends_no_empty_file() {
    for cut in 0..40 {
        let what = format!("cut after {cut} steps");
        let (mut w, mut e) = synced(16_041, VolumeRules::LINUX, &[(&["d", "a.txt"], b"old")]);
        w.remote.client_write(&["d", "a.txt"], b"replaced");
        for i in 0..6 {
            let name = format!("n{i}.txt");
            let path = ["d", name.as_str()];
            let body = format!("new file {i}");
            w.remote.client_write(&path, body.as_bytes());
        }
        let there = hearth(&w);
        e.notify(Event::RemoteHint);
        steps_on(&mut w, &mut e, cut);
        w.fs.power_cut();
        let mut e = super::delta_review::power_cut(e);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        assert_eq!(hearth(&w), there, "{what}");
        assert_eq!(disk(&w), there, "{what}");
        assert_converged(&w, &e);
    }
}
