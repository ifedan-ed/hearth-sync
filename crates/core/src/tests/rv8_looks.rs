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
    if restart {
        Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings")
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
