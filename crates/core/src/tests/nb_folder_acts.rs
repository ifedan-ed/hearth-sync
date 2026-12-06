//! The engine's own act on a folder whose identity the disk cannot
//! prove (the simulator's scenes races/local-move-folder-remake-nfs,
//! -remake-then-scan-nfs, -remake-full-nfs and
//! races/local-move-mount-remake-nfs, -remake-then-scan-nfs).
//!
//! On a volume that keeps no birth times and hands a freed number out
//! again, a folder deleted and made again between the plan and the step
//! has the known folder's number and nothing else to tell it by, so the
//! look before the step takes it for the known one (the one rule of
//! docs/core-design.md, "A folder's identity"). The step then renamed
//! it, and nothing read it afterwards: the pictures of what the old
//! folder held stood as if on the disk, the watcher's late news of the
//! old path fell on a place that no longer exists, and the two sides
//! stayed apart with nothing listed. A folder the engine acted on by a
//! number alone is now read with everything below it.
//!
//! Every count of engine steps before the person's act is tried, and
//! the only news afterwards is the watcher's, late, of the places the
//! person touched: never a full scan, which would hide the fault.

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

/// A volume that hands freed numbers out again and keeps no birth
/// times, set before anything is synced: no picture has a birth time.
fn nfs(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, e) = setup(seed, VolumeRules::LINUX);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = false;
    (w, e)
}

/// The watcher's late news of what the person did in `folder`, by the
/// path it had when they did it, and of the folder above it.
fn late_news(w: &mut World, e: &mut Engine<MemStore>, above: &[&str], folder: &[&str]) {
    settle(w, e);
    e.notify(Event::FolderChanged(LocalPath::from_strs(above)));
    e.notify(Event::FolderChanged(LocalPath::from_strs(folder)));
    settle(w, e);
}

/// The watcher's late news of the folder above alone: a watcher that
/// adds its watch on a folder only once it has seen it made says
/// nothing of what was made in it before then (inotify's race). The
/// folder made again is then named by no news at all, under its old
/// path or its new one, and only the engine's own read after its
/// rename looks inside it (`read_a_folder_known_by_its_number_alone`;
/// mutants NB2 and NB4, which the old path's news, followed since
/// `moved`, hid).
fn late_news_of_the_folder_above(w: &mut World, e: &mut Engine<MemStore>, above: &[&str]) {
    settle(w, e);
    e.notify(Event::FolderChanged(LocalPath::from_strs(above)));
    settle(w, e);
}

/// The person deletes the folder at `at` and makes a folder there; the
/// volume gives it the number the old one had.
fn remake(w: &mut World, at: &[&str]) {
    let old = w.fs.file_id_at(at);
    w.fs.remove(at);
    w.fs.mkdir_all(at);
    assert_eq!(w.fs.file_id_at(at), old, "the number was reused");
}

/// Scene A. `D/sub/f.txt` is synced; Hearth renames `D/sub` to
/// `D/sub2`; before the engine's rename the person deletes `D/sub` and
/// makes it again (with `private.txt` where `full`). The folder of home
/// made again at the known folder's name is that folder (3.4 rule 2):
/// it ends at `D/sub2`, the person's delete of `f.txt` reaches Hearth
/// and their new file goes up. Before: `D/sub2` on the device empty (or
/// with `private.txt`), `D/sub2/f.txt` on Hearth for good, nothing
/// listed.
#[test]
fn nfs_a_home_folder_made_again_just_before_the_engines_move_of_it() {
    // `old_pictures`: the volume keeps birth times, and the pictures
    // are from before they were stored (synced without, read with).
    for (full, old_pictures, above_only) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (false, false, true),
        (true, false, true),
        (true, true, true),
    ] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..16 {
            let (mut w, mut e) = nfs(49_000 + steps);
            w.remote.client_write(&["D", "sub", "f.txt"], b"synced");
            w.remote
                .client_write(&["D", "sub", "deep", "g.txt"], b"deep");
            w.remote.client_write(&["D", "keep.txt"], b"keep");
            settle(&mut w, &mut e);
            assert_converged(&w, &e);
            w.fs.birth_times = old_pictures;
            w.remote.client_move(&["D", "sub"], &["D", "sub2"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if w.fs.exists(&["D", "sub2"]) {
                continue;
            }
            tried += 1;
            let deep = w.fs.file_id_at(&["D", "sub", "deep"]).expect("synced");
            remake(&mut w, &["D", "sub"]);
            if full {
                // A folder below, made again as well, under the number
                // the old one below had: known by its number too, so
                // only a read of everything below shows what it holds.
                w.fs.mkdir_reusing_id(&["D", "sub", "deep"], deep);
                w.fs.write(&["D", "sub", "private.txt"], b"private");
                w.fs.write(&["D", "sub", "deep", "other.txt"], b"other");
            }
            if above_only {
                late_news_of_the_folder_above(&mut w, &mut e, &["D"]);
            } else {
                late_news(&mut w, &mut e, &["D"], &["D", "sub"]);
            }
            let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            want.insert("D/keep.txt".into(), b"keep".to_vec());
            if full {
                want.insert("D/sub2/private.txt".into(), b"private".to_vec());
                want.insert("D/sub2/deep/other.txt".into(), b"other".to_vec());
            }
            if w.remote.files() != want
                || w.fs.user_files() != want
                || !listed(&e).is_empty()
                || !w.fs.exists(&["D", "sub2"])
                || w.fs.exists(&["D", "sub"])
                || w.remote.id_at(&["D", "sub2"]).is_none()
                || w.remote.id_at(&["D", "sub"]).is_some()
                || w.remote.id_at(&["D", "sub2", "deep"]).is_some() != full
            {
                bad.push(steps);
            }
            assert_nothing_lost(&w, &[b"synced", b"deep", b"keep"]);
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "full {full}, old pictures {old_pictures}, news of the folder above only {above_only}: the two sides are apart, or something is listed, at steps {bad:?}"
        );
    }
}

/// Scene A in the other order: the watcher's news of the folder above
/// is read before the engine's rename. That read takes the folder made
/// again for the known one by its number and does not look inside it,
/// so the rename still runs on it: the same end.
#[test]
fn nfs_a_home_folder_made_again_and_the_folder_above_read_before_the_engines_move() {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..16 {
        let (mut w, mut e) = nfs(49_020 + steps);
        w.remote.client_write(&["D", "sub", "f.txt"], b"synced");
        w.remote.client_write(&["D", "keep.txt"], b"keep");
        settle(&mut w, &mut e);
        w.remote.client_move(&["D", "sub"], &["D", "sub2"]);
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        if w.fs.exists(&["D", "sub2"]) {
            continue;
        }
        tried += 1;
        remake(&mut w, &["D", "sub"]);
        w.fs.write(&["D", "sub", "private.txt"], b"private");
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["D"])));
        late_news(&mut w, &mut e, &["D"], &["D", "sub"]);
        let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        want.insert("D/keep.txt".into(), b"keep".to_vec());
        want.insert("D/sub2/private.txt".into(), b"private".to_vec());
        if w.remote.files() != want || w.fs.user_files() != want || !listed(&e).is_empty() {
            bad.push(steps);
        }
    }
    assert!(tried > 0, "the window was met");
    assert!(bad.is_empty(), "the two sides are apart at steps {bad:?}");
}

/// A device that synced the share `Team` (two files of other people's)
/// on such a volume.
fn nfs_share(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = nfs(seed);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "theirs.txt"], b"theirs");
    w.remote.client_write(&["Team", "plan.txt"], b"plan v2");
    w.remote.client_write(&["home.txt"], b"home");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The share is moved to `Crew` on Hearth and the engine stepped `steps`
/// times; false where its folder has been renamed already.
fn share_move_planned(w: &mut World, e: &mut Engine<MemStore>, steps: u64) -> bool {
    w.remote.mount_mut("team:1").path = "Crew".into();
    e.notify(Event::RemoteHint);
    for _ in 0..steps {
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    !w.fs.exists(&["Crew"])
}

/// Scene B. The share `Team` is moved to `Crew` on Hearth; before the
/// engine's rename of its folder the person deletes `Team` and makes it
/// again, empty. On such a volume that is the folder emptied (limit 1 of
/// "A folder's identity"): the share's files are the person's deletions
/// and leave Hearth, into its trash. Before: an empty `Crew` on the
/// device, both files in Hearth's `Crew` for good, never brought down,
/// nothing listed.
#[test]
fn nfs_accepted_limit_a_shares_folder_made_again_empty_just_before_the_engines_move_reads_as_emptied()
 {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..16 {
        let (mut w, mut e) = nfs_share(49_040 + steps);
        if !share_move_planned(&mut w, &mut e, steps) {
            continue;
        }
        tried += 1;
        remake(&mut w, &["Team"]);
        late_news(&mut w, &mut e, &[], &["Team"]);
        let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        want.insert("home.txt".into(), b"home".to_vec());
        if w.remote.files() != want
            || w.fs.user_files() != want
            || !listed(&e).is_empty()
            || !w.fs.exists(&["Crew"])
            || w.fs.exists(&["Team"])
        {
            bad.push(steps);
        }
        assert_nothing_lost(&w, &[b"theirs", b"plan v2", b"home"]);
    }
    assert!(tried > 0, "the window was met");
    assert!(
        bad.is_empty(),
        "the two sides are apart with nothing listed at steps {bad:?}"
    );
}

/// The same behind R1's question: a share of many files whose folder is
/// made again empty before the engine's move asks before the first
/// removal, and nothing has left Hearth.
#[test]
fn nfs_a_large_shares_folder_made_again_empty_just_before_the_engines_move_asks_first() {
    let mut tried = 0;
    for steps in 0..16 {
        let (mut w, mut e) = nfs_share(49_060 + steps);
        for i in 0..110 {
            w.remote
                .client_write(&["Team", format!("m{i:03}.txt").as_str()], b"m");
        }
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        if !share_move_planned(&mut w, &mut e, steps) {
            continue;
        }
        tried += 1;
        remake(&mut w, &["Team"]);
        // The engine's move first, then the watcher's news, late.
        let mut asked = super::e54_e61::run_to_question(&mut w, &mut e);
        if asked.is_none() {
            e.notify(Event::FolderChanged(LocalPath::root()));
            e.notify(Event::FolderChanged(LocalPath::from_strs(&["Team"])));
            asked = super::e54_e61::run_to_question(&mut w, &mut e);
        }
        assert!(
            asked.is_some(),
            "steps {steps}: R1 asks before the first removal"
        );
        assert_eq!(
            w.remote.files().len(),
            113,
            "steps {steps}: nothing has left Hearth"
        );
    }
    assert!(tried > 0, "the window was met");
}

/// Scene B with a file under a name the share had (limit 2): the folder
/// reads as the known one, so after the engine's move the person's file
/// replaces the share's on Hearth and the share's other file reads as
/// deleted. Before: the person's `plan.txt` in `Crew` on the device and
/// the share's two files on Hearth, for good, nothing listed.
#[test]
fn nfs_accepted_limit_a_shares_folder_made_again_with_an_old_name_just_before_the_engines_move_reads_as_edited()
 {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..16 {
        let (mut w, mut e) = nfs_share(49_080 + steps);
        if !share_move_planned(&mut w, &mut e, steps) {
            continue;
        }
        tried += 1;
        remake(&mut w, &["Team"]);
        w.fs.write(&["Team", "plan.txt"], b"my own plan");
        late_news(&mut w, &mut e, &[], &["Team"]);
        let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        want.insert("home.txt".into(), b"home".to_vec());
        want.insert("Crew/plan.txt".into(), b"my own plan".to_vec());
        if w.remote.files() != want || w.fs.user_files() != want || !listed(&e).is_empty() {
            bad.push(steps);
        }
        assert_nothing_lost(&w, &[b"theirs", b"plan v2", b"my own plan"]);
    }
    assert!(tried > 0, "the window was met");
    assert!(bad.is_empty(), "the two sides are apart at steps {bad:?}");
}

/// Scene B with only new items: by the one rule that is not the share's
/// folder, the engine's move does not run, and the ruling of 2026-12-02
/// holds as on any volume: nothing goes into the share, nothing of it
/// is deleted, and it is listed. (A neighbour that passed before.)
#[test]
fn nfs_a_shares_folder_made_again_with_new_items_just_before_the_engines_move_is_the_persons() {
    let mut tried = 0;
    for steps in 0..16 {
        let (mut w, mut e) = nfs_share(49_100 + steps);
        if !share_move_planned(&mut w, &mut e, steps) {
            continue;
        }
        tried += 1;
        remake(&mut w, &["Team"]);
        w.fs.write(&["Team", "private.txt"], b"private");
        late_news(&mut w, &mut e, &[], &["Team"]);
        let files = w.remote.files();
        assert_eq!(
            files.get("Crew/plan.txt").map(Vec::as_slice),
            Some(&b"plan v2"[..]),
            "steps {steps}"
        );
        assert_eq!(
            files.get("Crew/theirs.txt").map(Vec::as_slice),
            Some(&b"theirs"[..]),
            "steps {steps}"
        );
        assert!(
            !files.contains_key("Crew/private.txt"),
            "steps {steps}: the person's file is not in the share: {files:?} {:?}",
            listed(&e)
        );
        assert!(
            w.fs.user_files().values().any(|v| v == b"private"),
            "steps {steps}: the person's file is on the disk"
        );
        let l = listed(&e);
        assert!(
            l.iter().any(|(k, _)| *k == ProblemKind::MountRootMissing),
            "steps {steps}: {l:?} {files:?}"
        );
    }
    assert!(tried > 0, "the window was met");
}

/// The step aside of a folder (R51: the person moved a synced folder
/// onto the name of a folder Hearth made meanwhile, and theirs takes a
/// conflict copy's name): made again just before that rename, with
/// another file in it, the folder read after the rename shows what it
/// holds, and both sides end the same.
#[test]
fn nfs_a_folder_made_again_just_before_the_engines_step_aside_of_it() {
    for above_only in [false, true] {
        nfs_a_folder_made_again_just_before_the_engines_step_aside(above_only);
    }
}

/// The scene above, with the watcher's news of both folders or of the
/// folder above alone.
fn nfs_a_folder_made_again_just_before_the_engines_step_aside(above_only: bool) {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..24 {
        let (mut w, mut e) = nfs(49_120 + steps);
        w.remote.client_write(&["D", "mine", "f.txt"], b"synced");
        w.remote.client_write(&["D", "keep.txt"], b"keep");
        settle(&mut w, &mut e);
        // Hearth makes D/theirs; the person, not knowing, renames
        // D/mine to D/theirs.
        w.remote.client_write(&["D", "theirs", "t.txt"], b"theirs");
        w.fs.rename(&["D", "mine"], &["D", "theirs"]);
        e.notify(Event::FolderChanged(LocalPath::from_strs(&["D"])));
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        // The window: the person's folder is still at the name, and
        // Hearth's has not come down.
        if !w.fs.exists(&["D", "theirs", "f.txt"]) || w.fs.exists(&["D", "theirs", "t.txt"]) {
            continue;
        }
        tried += 1;
        remake(&mut w, &["D", "theirs"]);
        w.fs.write(&["D", "theirs", "private.txt"], b"private");
        if above_only {
            late_news_of_the_folder_above(&mut w, &mut e, &["D"]);
        } else {
            late_news(&mut w, &mut e, &["D"], &["D", "theirs"]);
        }
        // Whatever names the two folders end under, both sides hold
        // the same files, the deleted one is on neither, and nothing
        // is listed.
        let (r, d) = (w.remote.files(), w.fs.user_files());
        if r != d
            || !listed(&e).is_empty()
            || r.values().any(|v| v == b"synced")
            || !r.values().any(|v| v == b"private")
            || !r.values().any(|v| v == b"theirs")
        {
            bad.push(steps);
        }
    }
    assert!(tried > 0, "the window was met");
    assert!(
        bad.is_empty(),
        "news of the folder above only {above_only}: the two sides are apart at steps {bad:?}"
    );
}

/// A folder's removal on such a volume needs no read of its own, and
/// has none: Hearth deletes an empty folder; made again with a file
/// before the engine's removal, the removal finds it not empty and the
/// folder is read; made again empty, the empty folder goes, as Hearth's
/// did. (Neighbours that passed before.)
#[test]
fn nfs_a_folder_made_again_just_before_the_engines_removal_of_it() {
    for full in [false, true] {
        let mut tried = 0;
        for steps in 0..16 {
            let (mut w, mut e) = nfs(49_150 + steps);
            w.remote.client_write(&["D", "keep.txt"], b"keep");
            w.remote.client_mkdir(&["D", "sub"]);
            settle(&mut w, &mut e);
            assert!(w.fs.exists(&["D", "sub"]));
            w.remote.client_delete(&["D", "sub"]);
            e.notify(Event::RemoteHint);
            for _ in 0..steps {
                let _ = e.step(&mut w.env()).expect("no store failure");
            }
            if !w.fs.exists(&["D", "sub"]) {
                continue;
            }
            tried += 1;
            remake(&mut w, &["D", "sub"]);
            if full {
                w.fs.write(&["D", "sub", "private.txt"], b"private");
            }
            late_news(&mut w, &mut e, &["D"], &["D", "sub"]);
            let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            want.insert("D/keep.txt".into(), b"keep".to_vec());
            if full {
                want.insert("D/sub/private.txt".into(), b"private".to_vec());
            }
            assert_eq!(w.remote.files(), want, "full {full}, steps {steps}");
            assert_eq!(w.fs.user_files(), want, "full {full}, steps {steps}");
            assert_empty(&listed(&e));
            assert_eq!(
                w.fs.exists(&["D", "sub"]),
                full,
                "full {full}, steps {steps}"
            );
        }
        assert!(tried > 0, "the window was met");
    }
}

/// Where the volume keeps birth times the look tells a folder made
/// again, and the read after the engine's act is not spent: the
/// engine's move of a folder lists nothing. Without them it lists the
/// folder and the one below it, once each.
#[test]
fn with_birth_times_the_engines_move_of_a_folder_reads_nothing_below_it() {
    let mut reads = Vec::new();
    for birth in [true, false] {
        let (mut w, mut e) = setup(49_170, VolumeRules::LINUX);
        w.fs.reuse_freed_ids();
        w.fs.birth_times = birth;
        w.remote.client_write(&["D", "sub", "f.txt"], b"synced");
        w.remote
            .client_write(&["D", "sub", "deep", "g.txt"], b"deep");
        settle(&mut w, &mut e);
        w.remote.client_move(&["D", "sub"], &["D", "sub2"]);
        e.notify(Event::RemoteHint);
        let before = w.fs.calls.len();
        settle(&mut w, &mut e);
        assert_converged(&w, &e);
        assert!(w.fs.exists(&["D", "sub2", "deep", "g.txt"]));
        reads.push(
            w.fs.calls[before..]
                .iter()
                .filter(|c| **c == "list_dir")
                .count(),
        );
    }
    assert_eq!(reads, [0, 2], "folders listed: with birth times, without");
}

/// The read is for folders: the engine's rename of a file on such a
/// volume lists no folder (the look before it compares the file's size
/// and times, and its picture says what it was read from).
#[test]
fn nfs_the_engines_move_of_a_file_reads_no_folder() {
    let (mut w, mut e) = nfs(49_180);
    w.remote.client_write(&["D", "f.txt"], b"synced");
    settle(&mut w, &mut e);
    w.remote.client_move(&["D", "f.txt"], &["D", "g.txt"]);
    e.notify(Event::RemoteHint);
    let before = w.fs.calls.len();
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    assert!(w.fs.exists(&["D", "g.txt"]));
    assert!(
        !w.fs.calls[before..].contains(&"list_dir"),
        "{:?}",
        &w.fs.calls[before..]
    );
}
