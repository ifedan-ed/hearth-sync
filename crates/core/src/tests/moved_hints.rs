//! News of a change told under a path that the engine's own rename of a
//! folder has since changed (`engine/moved.rs`; the lead's ruling of
//! 2026-12-05): the person saves, adds or removes something inside a
//! folder just before the engine renames that folder (following Hearth's
//! move, or stepping it aside), and the watcher tells the folder late,
//! by the path it had then. The news is read where the folder is now.
//! Before, it fell on the folder above, whose read found the moved
//! folder as the engine had recorded it: the person's change waited,
//! unsent and unlisted, for the next full scan, on every volume.
//!
//! Every count of engine steps before the person's act is tried; no
//! scene asks for a full scan unless it says so.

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

fn hint(e: &mut Engine<MemStore>, path: &[&str]) {
    e.notify(Event::FolderChanged(LocalPath::from_strs(path)));
}

/// `D/sub/f.txt` and `D/sub/deep/g.txt` synced on a volume with or
/// without birth times; Hearth renames `D/sub` to `D/sub2` and the
/// engine steps `steps` times. False where the folder is renamed
/// already.
fn rename_planned(seed: u64, birth: bool, steps: u64) -> Option<(World, Engine<MemStore>)> {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    w.fs.birth_times = birth;
    w.remote.client_write(&["D", "sub", "f.txt"], b"synced");
    w.remote
        .client_write(&["D", "sub", "deep", "g.txt"], b"deep");
    w.remote.client_write(&["D", "keep.txt"], b"keep");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    w.remote.client_move(&["D", "sub"], &["D", "sub2"]);
    e.notify(Event::RemoteHint);
    for _ in 0..steps {
        let _ = e.step(&mut w.env()).expect("no store failure");
    }
    (!w.fs.exists(&["D", "sub2"])).then_some((w, e))
}

/// Both sides hold exactly `want`, and nothing is listed.
fn same(w: &World, e: &Engine<MemStore>, want: &[(&str, &[u8])]) -> bool {
    let want: BTreeMap<String, Vec<u8>> = want
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.to_vec()))
        .collect();
    w.remote.files() == want && w.fs.user_files() == want && listed(e).is_empty()
}

/// The lead's scene: a file added and a file edited in the folder just
/// before the engine's rename of it; the watcher tells the old path
/// late. Both go up at the folder's new place.
#[test]
fn news_under_the_old_path_of_a_folder_the_engine_renamed_is_read_at_its_new_place() {
    for birth in [true, false] {
        let mut bad = Vec::new();
        let mut tried = 0;
        for steps in 0..16 {
            let Some((mut w, mut e)) = rename_planned(50_000 + steps, birth, steps) else {
                continue;
            };
            tried += 1;
            w.fs.write(&["D", "sub", "new.txt"], b"new");
            w.fs.write(&["D", "sub", "f.txt"], b"edited here");
            settle(&mut w, &mut e);
            assert!(w.fs.exists(&["D", "sub2"]), "the engine renamed it");
            hint(&mut e, &["D", "sub"]);
            settle(&mut w, &mut e);
            if !same(
                &w,
                &e,
                &[
                    ("D/keep.txt", b"keep"),
                    ("D/sub2/f.txt", b"edited here"),
                    ("D/sub2/new.txt", b"new"),
                    ("D/sub2/deep/g.txt", b"deep"),
                ],
            ) {
                bad.push(steps);
            }
        }
        assert!(tried > 0, "the window was met");
        assert!(
            bad.is_empty(),
            "birth times {birth}: the person's changes were not read at steps {bad:?}"
        );
    }
}

/// The same two levels down: the change is in `D/sub/deep`, and only
/// that folder is told. A removal there reaches Hearth as well.
#[test]
fn news_two_levels_below_the_old_path_is_read_at_the_new_place() {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..16 {
        let Some((mut w, mut e)) = rename_planned(50_020 + steps, true, steps) else {
            continue;
        };
        tried += 1;
        w.fs.write(&["D", "sub", "deep", "new2.txt"], b"new2");
        w.fs.remove(&["D", "sub", "deep", "g.txt"]);
        settle(&mut w, &mut e);
        hint(&mut e, &["D", "sub", "deep"]);
        settle(&mut w, &mut e);
        if !same(
            &w,
            &e,
            &[
                ("D/keep.txt", b"keep"),
                ("D/sub2/f.txt", b"synced"),
                ("D/sub2/deep/new2.txt", b"new2"),
            ],
        ) {
            bad.push(steps);
        }
    }
    assert!(tried > 0, "the window was met");
    assert!(bad.is_empty(), "not read at steps {bad:?}");
}

/// The old name retaken: after the engine's rename the person makes a
/// folder at the old name, with a file. One hint for that path is news
/// of both folders: the new one goes up as a new folder, and what was
/// saved in the old one before its rename goes up at its new place.
#[test]
fn news_under_an_old_path_the_person_has_taken_again_reads_both_places() {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..16 {
        let Some((mut w, mut e)) = rename_planned(50_040 + steps, true, steps) else {
            continue;
        };
        tried += 1;
        w.fs.write(&["D", "sub", "new.txt"], b"new");
        settle(&mut w, &mut e);
        assert!(w.fs.exists(&["D", "sub2"]), "the engine renamed it");
        w.fs.write(&["D", "sub", "mine.txt"], b"mine");
        hint(&mut e, &["D", "sub"]);
        settle(&mut w, &mut e);
        if !same(
            &w,
            &e,
            &[
                ("D/keep.txt", b"keep"),
                ("D/sub/mine.txt", b"mine"),
                ("D/sub2/f.txt", b"synced"),
                ("D/sub2/new.txt", b"new"),
                ("D/sub2/deep/g.txt", b"deep"),
            ],
        ) {
            bad.push(steps);
        }
    }
    assert!(tried > 0, "the window was met");
    assert!(
        bad.is_empty(),
        "one of the two places was not read at steps {bad:?}"
    );
}

/// A chain: the engine renames the folder, then renames it again, then
/// moves the folder above it; the news of the first place, and of a
/// place of the second, come after all three. Each is read where its
/// folder is now.
#[test]
fn news_under_an_old_path_follows_a_chain_of_the_engines_moves() {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..16 {
        let Some((mut w, mut e)) = rename_planned(50_060 + steps, true, steps) else {
            continue;
        };
        tried += 1;
        w.fs.write(&["D", "sub", "new.txt"], b"new");
        settle(&mut w, &mut e);
        w.fs.write(&["D", "sub2", "deep", "new2.txt"], b"new2");
        w.remote.client_move(&["D", "sub2"], &["D", "sub3"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.remote.client_move(&["D"], &["E"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(
            w.fs.exists(&["E", "sub3", "deep"]),
            "the engine moved all three"
        );
        hint(&mut e, &["D", "sub"]);
        hint(&mut e, &["D", "sub2", "deep"]);
        settle(&mut w, &mut e);
        if !same(
            &w,
            &e,
            &[
                ("E/keep.txt", b"keep"),
                ("E/sub3/f.txt", b"synced"),
                ("E/sub3/new.txt", b"new"),
                ("E/sub3/deep/g.txt", b"deep"),
                ("E/sub3/deep/new2.txt", b"new2"),
            ],
        ) {
            bad.push(steps);
        }
    }
    assert!(tried > 0, "the window was met");
    assert!(
        bad.is_empty(),
        "not read through the chain at steps {bad:?}"
    );
}

/// The folder above moved first: the engine moves `D` to `E`, then
/// renames `E/sub` to `E/sub2`. News of `D/sub` leads to `E/sub`, which
/// is an old place itself, and on to `E/sub2`.
#[test]
fn news_under_an_old_path_follows_a_move_of_the_folder_above_and_then_its_own() {
    let (mut w, mut e) = synced(
        50_090,
        VolumeRules::LINUX,
        &[(&["D", "sub", "f.txt"], b"synced")],
    );
    w.fs.write(&["D", "sub", "new.txt"], b"new");
    w.remote.client_move(&["D"], &["E"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    w.remote.client_move(&["E", "sub"], &["E", "sub2"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(
        w.fs.exists(&["E", "sub2", "new.txt"]),
        "the engine moved both"
    );
    hint(&mut e, &["D", "sub"]);
    settle(&mut w, &mut e);
    assert!(same(
        &w,
        &e,
        &[("E/sub2/f.txt", b"synced"), ("E/sub2/new.txt", b"new")],
    ));
}

/// E115, found by the soak (its round of 2026-12-23 with seed
/// 1797996775): the engine moves `A` into `B`, then `B` to the name `A`,
/// so the first folder stands inside its own old place (`A/A2`). News of
/// any path there led to `A/A2`, from that to `A/A2/A2` and so on, each a
/// new path: the client took all the memory of the machine and was killed.
/// The news is read at the old place and at the new one, and the walk
/// ends. (Without the rule this test does not end either.)
#[test]
fn e115_news_of_a_folder_moved_into_its_own_old_place_is_read_and_the_walk_ends() {
    let told: [&[&str]; 4] = [&["A"], &["A", "A2"], &["B"], &["B", "A2"]];
    for (i, path) in (0u64..).zip(told) {
        let (mut w, mut e) = synced(
            50_160 + i,
            VolumeRules::LINUX,
            &[(&["A", "f.txt"], b"first"), (&["B", "g.txt"], b"second")],
        );
        w.fs.write(&["A", "new.txt"], b"new");
        w.remote.client_move(&["A"], &["B", "A2"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        w.remote.client_move(&["B"], &["A"]);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        assert!(
            w.fs.exists(&["A", "A2", "new.txt"]) && w.fs.exists(&["A", "g.txt"]),
            "the engine moved both"
        );
        hint(&mut e, path);
        settle(&mut w, &mut e);
        assert!(
            same(
                &w,
                &e,
                &[
                    ("A/g.txt", b"second"),
                    ("A/A2/f.txt", b"first"),
                    ("A/A2/new.txt", b"new"),
                ],
            ),
            "told {path:?}"
        );
    }
}

/// A folder the engine renamed and then renamed back is at its old
/// place: news of it is read there, once, and leads nowhere else.
#[test]
fn news_of_a_folder_the_engine_renamed_and_renamed_back_is_read_where_it_is() {
    let (mut w, mut e) = rename_planned(50_080, true, 0).expect("not renamed at no steps");
    settle(&mut w, &mut e);
    w.remote.client_move(&["D", "sub2"], &["D", "sub"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    assert!(w.fs.exists(&["D", "sub", "f.txt"]));
    w.fs.write(&["D", "sub", "new.txt"], b"new");
    let before = w.fs.calls.len();
    hint(&mut e, &["D", "sub"]);
    settle(&mut w, &mut e);
    assert!(same(
        &w,
        &e,
        &[
            ("D/keep.txt", b"keep"),
            ("D/sub/f.txt", b"synced"),
            ("D/sub/new.txt", b"new"),
            ("D/sub/deep/g.txt", b"deep"),
        ],
    ));
    let lists = w.fs.calls[before..]
        .iter()
        .filter(|c| **c == "list_dir")
        .count();
    assert_eq!(lists, 1, "the one folder told is read, once");
}

/// A restart in between: the old places are memory, and a start reads
/// everything, so the person's change is found by that read and the
/// late news of the old path changes nothing.
#[test]
fn after_a_restart_the_starts_full_scan_reads_what_news_of_an_old_path_would() {
    let mut tried = 0;
    for steps in 0..16 {
        let Some((mut w, mut e)) = rename_planned(50_100 + steps, true, steps) else {
            continue;
        };
        tried += 1;
        w.fs.write(&["D", "sub", "new.txt"], b"new");
        settle(&mut w, &mut e);
        let mut e =
            Engine::new(e.into_store(), World::config(VolumeRules::LINUX)).expect("valid settings");
        settle(&mut w, &mut e);
        hint(&mut e, &["D", "sub"]);
        settle(&mut w, &mut e);
        assert!(
            same(
                &w,
                &e,
                &[
                    ("D/keep.txt", b"keep"),
                    ("D/sub2/f.txt", b"synced"),
                    ("D/sub2/new.txt", b"new"),
                    ("D/sub2/deep/g.txt", b"deep"),
                ],
            ),
            "steps {steps}"
        );
    }
    assert!(tried > 0, "the window was met");
}

/// The end of the memory: once a full scan that began after the rename
/// has read every folder, news of the old path is read at the place it
/// names only (here the folder above, the nearest the tree knows): one
/// folder listed. Until then it is two, the folder above and the moved
/// folder.
#[test]
fn an_old_path_is_forgotten_once_a_full_scan_has_read_over_the_new_place() {
    let lists_for_a_hint = |w: &mut World, e: &mut Engine<MemStore>| {
        let before = w.fs.calls.len();
        hint(e, &["D", "sub"]);
        settle(w, e);
        w.fs.calls[before..]
            .iter()
            .filter(|c| **c == "list_dir")
            .count()
    };
    let (mut w, mut e) = rename_planned(50_120, true, 0).expect("not renamed at no steps");
    settle(&mut w, &mut e);
    assert_eq!(lists_for_a_hint(&mut w, &mut e), 2, "before a full scan");
    assert_eq!(
        lists_for_a_hint(&mut w, &mut e),
        2,
        "a hint does not end it"
    );
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    assert_eq!(lists_for_a_hint(&mut w, &mut e), 1, "after a full scan");
    assert_converged(&w, &e);
}

/// A folder the engine stepped aside (R51: the person renamed their
/// synced folder onto the name of a folder Hearth made meanwhile): a
/// file saved in it just before, told late under the name it had, goes
/// up in the folder under its new name.
#[test]
fn news_under_the_old_name_of_a_folder_the_engine_stepped_aside_is_read_at_its_new_name() {
    let mut bad = Vec::new();
    let mut tried = 0;
    for steps in 0..24 {
        let (mut w, mut e) = synced(
            50_140 + steps,
            VolumeRules::LINUX,
            &[
                (&["D", "mine", "f.txt"], b"synced"),
                (&["D", "keep.txt"], b"keep"),
            ],
        );
        w.remote.client_write(&["D", "theirs", "t.txt"], b"theirs");
        w.fs.rename(&["D", "mine"], &["D", "theirs"]);
        hint(&mut e, &["D"]);
        e.notify(Event::RemoteHint);
        for _ in 0..steps {
            let _ = e.step(&mut w.env()).expect("no store failure");
        }
        if !w.fs.exists(&["D", "theirs", "f.txt"]) || w.fs.exists(&["D", "theirs", "t.txt"]) {
            continue;
        }
        tried += 1;
        w.fs.write(&["D", "theirs", "new.txt"], b"new");
        settle(&mut w, &mut e);
        hint(&mut e, &["D", "theirs"]);
        settle(&mut w, &mut e);
        let (r, d) = (w.remote.files(), w.fs.user_files());
        if r != d || !listed(&e).is_empty() || !r.values().any(|v| v == b"new") || r.len() != 4 {
            bad.push(steps);
        }
    }
    assert!(tried > 0, "the window was met");
    assert!(
        bad.is_empty(),
        "the person's file was not read at steps {bad:?}"
    );
}
