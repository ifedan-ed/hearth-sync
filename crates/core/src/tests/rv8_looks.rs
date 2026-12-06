//! The executor's looks before it renames, steps aside or removes an
//! item on the disk (review of 2026-12-04, second round, findings 1 and
//! 2; the reviewer's scenes, with a restart added to each): an operation
//! runs only on the item its plan was made for, by the scanner's own
//! test, and a picture written after a rename carries a hash only for
//! the size and time it was read from. Every count of engine steps
//! before the person's act is tried.

use super::*;
use crate::engine::Event;
use crate::names::LocalPath;
use crate::tree::ProblemKind;
use crate::view;

fn listed(e: &Engine<MemStore>) -> Vec<(ProblemKind, String)> {
    e.observe()
        .expect("observable")
        .problems
        .into_iter()
        .map(|p| (p.kind, p.path))
        .collect()
}

fn look(w: &mut World, e: &mut Engine<MemStore>) {
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    settle(w, e);
}

/// The engine stopped and started again on its store, where `restart`.
fn maybe_restarted(e: Engine<MemStore>, restart: bool) -> Engine<MemStore> {
    maybe_restarted_on(e, restart, VolumeRules::LINUX)
}

/// As `maybe_restarted`, on a volume with these rules: a restart is given
/// the facts of the volume the engine was set up on, or it stops for a
/// changed volume (`PauseReason::VolumeChanged`).
fn maybe_restarted_on(e: Engine<MemStore>, restart: bool, rules: VolumeRules) -> Engine<MemStore> {
    if restart {
        Engine::new(e.into_store(), World::config(rules)).expect("valid settings")
    } else {
        e
    }
}

/// A device that synced the share `Team` (two files of other people's),
/// on a volume that hands freed numbers out again, with birth times.
fn share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["Team", "plan.txt"], b"plan v2");
    w.remote.client_write(&["home.txt"], b"home");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// What Hearth holds in the share itself (a folder of home at the same
/// path does not count): read with the share moved to a path of its own.
fn in_share(w: &mut World) -> Vec<String> {
    let was = std::mem::replace(&mut w.remote.mount_mut("team:1").path, "ZZ".into());
    let out = w
        .remote
        .files()
        .into_iter()
        .filter(|(k, _)| k.starts_with("ZZ/"))
        .map(|(k, v)| format!("Team/{}={}", &k[3..], String::from_utf8_lossy(&v)))
        .collect();
    w.remote.mount_mut("team:1").path = was;
    out
}

const WHOLE: [&str; 2] = ["Team/plan.txt=plan v2", "Team/theirs.txt=theirs"];

/// Finding 1: a file saved in place (same number) after the device's
/// last look and before the engine's own rename of it, which follows
/// Hearth's rename. The edit goes up at the new name. Before, the rename
/// ran on the number alone and the picture at the new name kept the hash
/// of the content before the save: nothing was sent, and Hearth's next
/// version replaced the edit as an unedited file, with no conflict copy
/// and nothing in the trash.
#[test]
fn rv8_q3_an_edit_in_place_just_before_the_engines_rename_of_the_file() {
    // With `keep_time` the save is of equal size and puts the old
    // modification time back (as some tools do): only the change time
    // tells, which the look compares as the scanner does.
    for (restart, keep_time) in [(false, false), (true, false), (false, true), (true, true)] {
        let edit: &[u8] = if keep_time {
            b"edited"
        } else {
            b"edited here!"
        };
        let mut bad = Vec::new();
        for steps in 0..14 {
            let (mut w, mut e) = synced(
                48_000 + steps,
                VolumeRules::LINUX,
                &[(&["f.txt"], b"synced")],
            );
            w.remote.client_move(&["f.txt"], &["g.txt"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            let at: &[&str] = if w.fs.exists(&["g.txt"]) {
                &["g.txt"]
            } else {
                &["f.txt"]
            };
            if keep_time {
                w.fs.write_keeping_mtime(at, edit);
            } else {
                w.fs.write(at, edit);
            }
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            // The watcher tells the folder, late.
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            if w.remote.read_path(&["g.txt"]).as_deref() != Some(edit) || !listed(&e).is_empty() {
                bad.push(steps);
            }
            // Hearth changes the file: nothing of the person's is lost.
            w.remote.client_write(&["g.txt"], b"web v2");
            look(&mut w, &mut e);
            assert_nothing_lost(&w, &[edit, b"web v2"]);
        }
        assert!(
            bad.is_empty(),
            "restart {restart}, keep_time {keep_time}: the edit never went up at steps {bad:?}"
        );
    }
}

/// Finding 1, the same for a file removed and made again under its freed
/// number: the new file goes up. Before, it was renamed, recorded with
/// the old file's hash, and never sent.
#[test]
fn rv8_q3_a_file_made_again_under_its_number_just_before_the_engines_rename() {
    for restart in [false, true] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..14 {
            let (mut w, mut e) = synced(
                48_020 + steps,
                VolumeRules::LINUX,
                &[(&["f.txt"], b"synced")],
            );
            w.fs.reuse_freed_ids();
            w.remote.client_move(&["f.txt"], &["g.txt"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.exists(&["g.txt"]) {
                continue;
            }
            tried += 1;
            let old = w.fs.file_id_at(&["f.txt"]);
            w.fs.remove(&["f.txt"]);
            w.fs.write(&["f.txt"], b"another file");
            assert_eq!(w.fs.file_id_at(&["f.txt"]), old, "the number was reused");
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            if !w.remote.files().values().any(|v| v == b"another file") {
                bad.push(steps);
            }
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "restart {restart}: the new file never went up at steps {bad:?}"
        );
    }
}

/// Finding 2: Hearth moves the share (`Team` to `Crew`); before the
/// engine's rename of its folder the person removes the folder and makes
/// one of its name, with a file, under the freed number. The folder is
/// the person's: nothing of it goes into the share and nothing of the
/// share is deleted on Hearth (the ruling of 2026-12-02). Before, the
/// new folder was renamed as the share's and its number and birth time
/// stored as the share folder's identity: the share on Hearth held only
/// the person's file.
#[test]
fn rv8_q3_a_shares_folder_made_again_just_before_the_engines_move_of_it() {
    for restart in [false, true] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..16 {
            let (mut w, mut e) = share(48_040 + steps);
            w.remote.mount_mut("team:1").path = "Crew".into();
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.exists(&["Crew"]) {
                continue;
            }
            tried += 1;
            let old = w.fs.file_id_at(&["Team"]);
            w.fs.remove(&["Team"]);
            w.fs.mkdir_all(&["Team"]);
            assert_eq!(w.fs.file_id_at(&["Team"]), old);
            w.fs.write(&["Team", "private.txt"], b"private");
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            if in_share(&mut w) != WHOLE {
                bad.push(steps);
            }
            assert!(
                w.fs.user_files().values().any(|v| v == b"private"),
                "the person's file is on the disk"
            );
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "restart {restart}: the person's file entered the share, or the share lost files, at steps {bad:?}"
        );
    }
}

/// The same look before a folder's removal: Hearth deletes a home
/// folder; before the engine removes it the person removes it and makes
/// one of its name with a file, under the number. The person's new file
/// stays where they put it.
#[test]
fn rv8_q3_a_home_folder_made_again_just_before_the_engines_removal_of_it() {
    for restart in [false, true] {
        let mut bad = Vec::new();
        for steps in 0..16 {
            let (mut w, mut e) = synced(
                48_060 + steps,
                VolumeRules::LINUX,
                &[(&["d", "a.txt"], b"a"), (&["d", "b.txt"], b"b")],
            );
            w.fs.reuse_freed_ids();
            w.remote.client_delete(&["d"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if !w.fs.exists(&["d"]) {
                continue;
            }
            w.fs.remove(&["d"]);
            w.fs.mkdir_all(&["d"]);
            w.fs.write(&["d", "new.txt"], b"new work");
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::root()));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            if w.fs.read_file(&["d", "new.txt"]).as_deref() != Some(&b"new work"[..]) {
                bad.push(steps);
            }
        }
        assert!(
            bad.is_empty(),
            "restart {restart}: the person's new file left its place at steps {bad:?}"
        );
    }
}

/// The same look before a step aside (a conflict copy's rename): the
/// folder `n1` stays on Hearth for an edit below it while the person
/// removed it and made a file of its name, which steps aside (E38).
/// Just before that rename the person saves the file again, in place and
/// of equal size. The copy on Hearth holds what the person saved last,
/// and nothing of theirs is lost. By the number alone, the copy's
/// picture kept the hash of the content before the save.
#[test]
fn rv8_q3_a_save_in_place_just_before_the_engines_step_aside_of_the_file() {
    for (restart, keep_time) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..24 {
            let (mut w, mut e) = synced(
                48_080 + steps,
                VolumeRules::LINUX,
                &[(&["n1", "n3"], b"c1")],
            );
            w.remote.client_write(&["n1", "n3"], b"c0");
            w.fs.remove(&["n1"]);
            w.fs.write(&["n1"], b"first save");
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.read_file(&["n1"]).as_deref() != Some(&b"first save"[..]) {
                continue;
            }
            tried += 1;
            if keep_time {
                w.fs.write_keeping_mtime(&["n1"], b"later save");
            } else {
                w.fs.write(&["n1"], b"later save");
            }
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let up = w.remote.files();
            if !up.values().any(|v| v == b"later save")
                || up.values().any(|v| v == b"first save")
                || !listed(&e).is_empty()
            {
                bad.push(steps);
            }
            assert_eq!(
                w.remote.read_path(&["n1", "n3"]).as_deref(),
                Some(&b"c0"[..])
            );
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "restart {restart}, keep_time {keep_time}: the last save is not what went up at steps {bad:?}"
        );
    }
}

/// The look knows a kind: a file removed and a FOLDER made at its name
/// under the freed number, just before the engine's rename of the file,
/// is not the file. The folder and what the person put in it go up as
/// theirs. Taken for the file, the folder was renamed under the file's
/// picture.
#[test]
fn rv8_q3_a_folder_made_under_a_files_number_just_before_the_engines_rename() {
    for restart in [false, true] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..14 {
            let (mut w, mut e) = synced(
                48_100 + steps,
                VolumeRules::LINUX,
                &[(&["f.txt"], b"synced")],
            );
            w.fs.reuse_freed_ids();
            w.remote.client_move(&["f.txt"], &["g.txt"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.exists(&["g.txt"]) {
                continue;
            }
            tried += 1;
            let old = w.fs.file_id_at(&["f.txt"]);
            w.fs.remove(&["f.txt"]);
            w.fs.mkdir_all(&["f.txt"]);
            assert_eq!(w.fs.file_id_at(&["f.txt"]), old, "the number was reused");
            w.fs.write(&["f.txt", "in.txt"], b"inside");
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            if w.remote.read_path(&["f.txt", "in.txt"]).as_deref() != Some(&b"inside"[..])
                || w.fs.read_file(&["f.txt", "in.txt"]).as_deref() != Some(&b"inside"[..])
            {
                bad.push(steps);
            }
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "restart {restart}: the person's folder was not left as theirs at steps {bad:?}"
        );
    }
}

/// The same look for an ordinary folder (the simulator's races
/// local-move-folder-remake and -remake-full): Hearth renames `D/sub` to
/// `D/sub2`; before the engine's rename the person removes `D/sub` and
/// makes it again, empty or with a file, under the freed number. The
/// rename does not run on the folder it was not planned for; the folder
/// is read, the old file's deletion goes to Hearth (Hearth's rename is
/// no edit), the person's new file is sent, and both sides end the
/// same with nothing listed. By the number alone the person's new
/// folder was renamed with the old picture: its file was never sent,
/// and Hearth kept a file the device no longer had.
///
/// The new folder ends at `D/sub2`: a folder of home made again at a
/// known folder's name keeps that folder's node (the scanner's rule
/// 2), so it is the folder Hearth renamed, and the rename runs on it by
/// a new plan. The same end as the person's act seen first and the
/// rename after (the lead's ruling of 2026-12-04).
#[test]
fn rv8_q3_a_home_folder_made_again_just_before_the_engines_move_of_it() {
    for (restart, full) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..16 {
            let (mut w, mut e) = synced(
                48_120 + steps,
                VolumeRules::LINUX,
                &[
                    (&["D", "sub", "f.txt"], b"synced"),
                    (&["D", "keep.txt"], b"keep"),
                ],
            );
            w.fs.reuse_freed_ids();
            w.remote.client_move(&["D", "sub"], &["D", "sub2"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.exists(&["D", "sub2"]) {
                continue;
            }
            tried += 1;
            let old = w.fs.file_id_at(&["D", "sub"]);
            w.fs.remove(&["D", "sub"]);
            w.fs.mkdir_all(&["D", "sub"]);
            assert_eq!(w.fs.file_id_at(&["D", "sub"]), old, "the number was reused");
            if full {
                w.fs.write(&["D", "sub", "private.txt"], b"private");
            }
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["D"])));
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            want.insert("D/keep.txt".into(), b"keep".to_vec());
            if full {
                want.insert("D/sub2/private.txt".into(), b"private".to_vec());
            }
            if w.remote.files() != want
                || w.fs.user_files() != want
                || !listed(&e).is_empty()
                || !w.fs.exists(&["D", "sub2"])
                || w.fs.exists(&["D", "sub"])
                || w.remote.id_at(&["D", "sub2"]).is_none()
                || w.remote.id_at(&["D", "sub"]).is_some()
            {
                bad.push(steps);
            }
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "restart {restart}, full {full}: not the ruled end at steps {bad:?}"
        );
    }
}

/// The second half alone: a rename finished after a crash runs with no
/// look. Hearth's case-only rename goes through a temporary name; the
/// second rename is refused once, and before the next try a program that
/// holds the file open saves into it (it is under the temporary name
/// then). The picture written at the new name carries no hash for that
/// size and time: the file is read and the save goes up. With the old
/// hash it was recorded as synced and never sent.
#[test]
fn rv8_q3_a_save_into_the_file_between_the_two_renames_of_a_case_only_rename() {
    for restart in [false, true] {
        // The index of the second rename among the engine's calls.
        let second = {
            let (mut w, mut e) = synced(48_140, VolumeRules::MACOS, &[(&["readme"], b"r")]);
            w.remote.client_move(&["readme"], &["README"]);
            e.notify(Event::RemoteHint);
            settle(&mut w, &mut e);
            let at: Vec<usize> = (0..w.fs.calls.len())
                .filter(|i| w.fs.calls[*i] == "rename_noreplace")
                .collect();
            at[at.len() - 1]
        };
        let (mut w, mut e) = synced(48_140, VolumeRules::MACOS, &[(&["readme"], b"r")]);
        w.remote.client_move(&["readme"], &["README"]);
        e.notify(Event::RemoteHint);
        w.fs.fail_at = Some((second, crate::fs::FsError::Io("refused once".into())));
        for _ in 0..BOUND {
            if w.fs.fail_at.is_none() {
                break;
            }
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        assert!(w.fs.fail_at.is_none(), "the fault was met");
        let held: Vec<String> =
            w.fs.files()
                .into_iter()
                .filter_map(|f| view::path_strs(&f.path).map(|p| p.join("/")))
                .filter(|p| p.ends_with(crate::names::TEMP_SUFFIX))
                .collect();
        assert_eq!(
            held.len(),
            1,
            "the file is under the temporary name: {held:?}"
        );
        w.fs.write(&[held[0].as_str()], b"saved through the open file");
        let mut e = maybe_restarted_on(e, restart, VolumeRules::MACOS);
        settle(&mut w, &mut e);
        look(&mut w, &mut e);
        assert_eq!(
            w.remote.read_path(&["README"]).as_deref(),
            Some(&b"saved through the open file"[..]),
            "restart {restart}"
        );
        assert_converged(&w, &e);
    }
}

/// A file of the person's at an arriving share's place (the simulator's
/// race place-mount-file: the file made just before the step that makes
/// the share's folder, the watcher late; every count of steps, the file
/// there before the first step included). It is the person's: listed
/// `mount_place_taken`, never sent into the share, and the share waits
/// (the ruling on E49). When the person moves it away the share comes
/// down and the file goes up into home. Before, the file waited for the
/// share's folder and the folder for the file's name: both were listed
/// `Stuck`, and so was the share's file.
#[test]
fn rv8_place_a_file_at_an_arriving_shares_place_is_the_persons_and_the_share_waits() {
    for restart in [false, true] {
        let mut tried = 0;
        for steps in 0..14 {
            let (mut w, mut e) = synced(
                48_160 + steps,
                VolumeRules::LINUX,
                &[(&["home.txt"], b"home")],
            );
            w.remote
                .add_mount("team:1", "share", "team:1", "Team", "ada");
            w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.exists(&["Team"]) {
                continue;
            }
            tried += 1;
            w.fs.write(&["Team"], b"my file");
            let mut e = maybe_restarted(e, restart);
            settle(&mut w, &mut e);
            e.notify(Event::FolderChanged(LocalPath::root()));
            settle(&mut w, &mut e);
            look(&mut w, &mut e);
            let tag = format!("restart {restart}, steps {steps}");
            assert_eq!(
                listed(&e),
                vec![(ProblemKind::MountPlaceTaken, "Team".to_owned())],
                "{tag}"
            );
            assert_eq!(
                w.fs.read_file(&["Team"]).as_deref(),
                Some(&b"my file"[..]),
                "{tag}"
            );
            assert_eq!(in_share(&mut w), ["Team/theirs.txt=theirs"], "{tag}");
            assert!(!w.remote.files().values().any(|v| v == b"my file"), "{tag}");
            // The person moves the file away.
            w.fs.rename(&["Team"], &["mine.txt"]);
            look(&mut w, &mut e);
            assert!(listed(&e).is_empty(), "{tag}: {:?}", listed(&e));
            assert_eq!(
                w.fs.read_file(&["Team", "theirs.txt"]).as_deref(),
                Some(&b"theirs"[..]),
                "{tag}"
            );
            assert_eq!(
                w.remote.read_path(&["mine.txt"]).as_deref(),
                Some(&b"my file"[..])
            );
            assert_eq!(in_share(&mut w), ["Team/theirs.txt=theirs"], "{tag}");
            assert_converged(&w, &e);
        }
        assert!(tried > 0, "the window was met");
    }
}

/// Finding 8 of the second review: a program rewrites a file again and
/// again while the engine has Hearth's rename of it to follow, with
/// `every` steps of the engine between two writes. Where the engine
/// never gets to send anything (each write is read and planned, and the
/// next one comes before the step), the file is listed
/// `still_changing` while the program writes: before, 400 writes ended
/// with nothing sent and nothing listed. When the program stops, the
/// rename is followed, the last content goes up and the listing ends,
/// at every rate.
#[test]
fn rv8_fix_a_file_rewritten_continuously_while_its_rename_is_to_follow() {
    for every in [1usize, 2, 3, 5, 8, 13, 40] {
        let (mut w, mut e) = synced(
            48_900 + every as u64,
            VolumeRules::LINUX,
            &[(&["f.txt"], b"synced")],
        );
        w.remote.client_move(&["f.txt"], &["g.txt"]);
        e.notify(Event::RemoteHint);
        let from = w.remote.log.len();
        let rounds = 400;
        for i in 0..rounds {
            let at: &[&str] = if w.fs.exists(&["g.txt"]) {
                &["g.txt"]
            } else {
                &["f.txt"]
            };
            w.fs.write(at, format!("version {i} of the file").as_bytes());
            e.notify(Event::FolderChanged(LocalPath::root()));
            for _ in 0..every {
                let _ = step_or_wake(&mut w, &mut e);
            }
        }
        let sent = w.remote.log[from..]
            .iter()
            .filter(|r| ["create_file", "replace_content", "upload_start"].contains(&r.as_str()))
            .count();
        if sent == 0 {
            assert!(
                listed(&e)
                    .iter()
                    .any(|(k, _)| *k == ProblemKind::StillChanging),
                "every {every}: nothing was sent in {rounds} writes and nothing says why: {:?}",
                listed(&e)
            );
        }
        // The program stops.
        settle(&mut w, &mut e);
        e.notify(Event::FolderChanged(LocalPath::root()));
        settle(&mut w, &mut e);
        let last = format!("version {} of the file", rounds - 1);
        assert_eq!(
            w.remote.read_path(&["g.txt"]).as_deref(),
            Some(last.as_bytes()),
            "every {every}"
        );
        assert!(listed(&e).is_empty(), "every {every}: {:?}", listed(&e));
        assert_converged(&w, &e);
    }
}

/// The other side of the count: a file saved again and again, each save
/// synced (or found to change nothing) before the next, is never listed
/// `still_changing`, however many saves there are. The count is of
/// changes in a row with nothing synced between.
#[test]
fn rv8_fix_a_file_saved_many_times_with_each_save_synced_is_never_listed_still_changing() {
    for same_content in [false, true] {
        let (mut w, mut e) = synced(48_950, VolumeRules::LINUX, &[(&["f.txt"], b"synced")]);
        for i in 0..12 {
            let body = if same_content {
                b"synced".to_vec()
            } else {
                format!("save {i}").into_bytes()
            };
            w.fs.write(&["f.txt"], &body);
            e.notify(Event::FolderChanged(LocalPath::root()));
            for _ in 0..BOUND {
                assert!(
                    listed(&e).is_empty(),
                    "same_content {same_content}, save {i}: {:?}",
                    listed(&e)
                );
                if step_or_wake(&mut w, &mut e) != crate::engine::StepOutcome::Worked {
                    break;
                }
            }
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
        }
    }
}
