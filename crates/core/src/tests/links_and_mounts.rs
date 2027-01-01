//! A synced file or folder whose place a symbolic link, a special file or
//! a mounted disk takes: the person moved it to another disk and left a
//! link, say. Nothing is deleted on Hearth, and it is listed, until what
//! stands there is taken away. It was deleted on Hearth, with everything
//! below it.

use super::*;
use crate::engine::Event;
use crate::tree::ProblemKind;

const DAY_NS: i64 = 86_400_000_000_000;

const ALL: [&str; 4] = ["a.txt", "docs/b.txt", "docs/in/c.txt", "other/d.txt"];

const FILES: [(&[&str], &[u8]); 4] = [
    (&["a.txt"], b"a"),
    (&["docs", "b.txt"], b"b"),
    (&["docs", "in", "c.txt"], b"c"),
    (&["other", "d.txt"], b"d"),
];

fn world(seed: u64) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, VolumeRules::LINUX);
    for (path, bytes) in FILES {
        w.remote.client_write(path, bytes);
    }
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// Everything is read, a day passes, and everything is read again.
fn a_day_later(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..3 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        settle(w, e);
        w.clock.advance(DAY_NS / 3);
        settle(w, e);
    }
}

fn listed(e: &Engine<MemStore>) -> Vec<(String, ProblemKind, String)> {
    let problems = e.observe().expect("observable").problems;
    let mut out: Vec<_> = problems
        .into_iter()
        .map(|p| (p.path, p.kind, p.reason))
        .collect();
    out.sort();
    out
}

/// What is listed as held at `path`, in its words.
fn held(e: &Engine<MemStore>, path: &str) -> Option<String> {
    listed(e)
        .into_iter()
        .find(|(p, _, why)| p == path && why.starts_with("not deleted on Hearth"))
        .map(|(_, _, why)| why)
}

/// The list holds the link at `path` alone.
fn only_the_link(e: &Engine<MemStore>, path: &str) {
    let all = listed(e);
    assert!(
        matches!(&all[..], [(p, ProblemKind::Symlink, _)] if p == path),
        "{all:?}"
    );
}

fn hearth(w: &World) -> Vec<String> {
    w.remote.files().into_keys().collect()
}

/// The person moves the item out of the synced folder and leaves a link.
fn moved_away(w: &mut World, at: &[&str]) {
    w.fs.remove(at);
    w.fs.symlink(at, "/mnt/big/it");
}

#[test]
fn a_link_left_at_a_synced_item_deletes_nothing_on_hearth() {
    for at in [&["a.txt"][..], &["docs"][..]] {
        for told_of in [&[][..], &["docs"][..], &["docs", "in"][..]] {
            let (mut w, mut e) = world(1);
            moved_away(&mut w, at);
            e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(
                told_of,
            )));
            a_day_later(&mut w, &mut e);
            assert_eq!(hearth(&w), ALL, "{at:?} {told_of:?}");
            let why = held(&e, at[0]).expect("listed");
            assert!(why.contains("a symbolic link stands in its place"), "{why}");
            // The rest goes on, a delete too.
            w.fs.write(&["other", "n.txt"], b"new");
            w.fs.remove(&["other", "d.txt"]);
            a_day_later(&mut w, &mut e);
            let want = ["a.txt", "docs/b.txt", "docs/in/c.txt", "other/n.txt"];
            assert_eq!(hearth(&w), want, "{at:?} {told_of:?}");
            // And after a start, which knows it from the disk alone.
            let cfg = e.config().clone();
            e = Engine::new(e.into_store(), cfg).expect("valid settings");
            a_day_later(&mut w, &mut e);
            assert_eq!(hearth(&w), want, "{at:?} {told_of:?}");
            assert!(held(&e, at[0]).is_some(), "{:?}", listed(&e));
        }
    }
}

/// The link goes too: that is an ordinary delete.
#[test]
fn a_link_removed_again_is_a_delete() {
    for (at, left) in [
        (&["a.txt"][..], &ALL[1..]),
        (&["docs"][..], &["a.txt", "other/d.txt"][..]),
    ] {
        let (mut w, mut e) = world(2);
        moved_away(&mut w, at);
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), ALL);
        w.fs.remove(at);
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), left);
        assert!(listed(&e).is_empty(), "{:?}", listed(&e));
        assert_converged(&w, &e);
    }
}

/// The person puts the item back in the link's place, from the other disk
/// (new items to this one), one file changed there.
#[test]
fn an_item_put_back_syncs_again() {
    let (mut w, mut e) = world(3);
    moved_away(&mut w, &["a.txt"]);
    moved_away(&mut w, &["docs"]);
    a_day_later(&mut w, &mut e);
    assert_eq!(hearth(&w), ALL);
    w.fs.remove(&["a.txt"]);
    w.fs.remove(&["docs"]);
    for (path, bytes) in &FILES[..3] {
        w.fs.write(path, bytes);
    }
    w.fs.write(&["docs", "in", "c.txt"], b"edited on the other disk");
    a_day_later(&mut w, &mut e);
    assert_eq!(hearth(&w), ALL);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.remote.read_path(&["docs", "in", "c.txt"]).as_deref(),
        Some(&b"edited on the other disk"[..])
    );
}

/// A disk mounted on a synced folder, or on a file, hides it; it is there
/// again once the disk is taken off, with what was changed below meanwhile.
#[test]
fn an_item_something_is_mounted_on_is_held() {
    for told_of in [&[][..], &["docs", "in"][..]] {
        let (mut w, mut e) = world(4);
        w.fs.set_covered(&["a.txt"], true);
        w.fs.set_covered(&["docs"], true);
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(
            told_of,
        )));
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), ALL, "{told_of:?}");
        for at in ["a.txt", "docs"] {
            let why = held(&e, at).expect("listed");
            assert!(why.contains("a mounted disk or a special file"), "{why}");
        }
        w.fs.set_covered(&["a.txt"], false);
        w.fs.set_covered(&["docs"], false);
        w.fs.write(&["docs", "in", "c.txt"], b"edited out of sight");
        a_day_later(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "{:?}", listed(&e));
        assert_converged(&w, &e);
        assert_eq!(hearth(&w), ALL, "{told_of:?}");
        assert_eq!(
            w.remote.read_path(&["docs", "in", "c.txt"]).as_deref(),
            Some(&b"edited out of sight"[..])
        );
    }
}

/// A link at a name nothing synced has is listed, as ever, and no more.
#[test]
fn a_link_at_a_new_name_is_only_listed() {
    let (mut w, mut e) = world(5);
    w.fs.symlink(&["docs", "link"], "/mnt/big");
    a_day_later(&mut w, &mut e);
    only_the_link(&e, "docs/link");
    assert_eq!(hearth(&w), ALL);
    w.fs.remove(&["docs", "link"]);
    a_day_later(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_eq!(hearth(&w), ALL);
}

/// Moved within the synced folder, with a link left at the old name: a
/// move, and nothing is held.
#[test]
fn an_item_moved_inside_with_a_link_left_is_moved() {
    for told_of in [&["docs"][..], &["other"][..], &[][..]] {
        let (mut w, mut e) = world(6);
        w.fs.rename(&["docs"], &["other", "docs"]);
        w.fs.symlink(&["docs"], "other/docs");
        e.notify(Event::FolderChanged(crate::names::LocalPath::from_strs(
            told_of,
        )));
        a_day_later(&mut w, &mut e);
        only_the_link(&e, "docs");
        assert_eq!(
            hearth(&w),
            [
                "a.txt",
                "other/d.txt",
                "other/docs/b.txt",
                "other/docs/in/c.txt"
            ],
            "{told_of:?}"
        );
    }
}

/// Hearth changes, renames and deletes what is held: the link is left
/// alone. What Hearth deleted is not held any longer.
#[test]
fn changes_on_hearth_leave_the_link_alone() {
    let (mut w, mut e) = world(7);
    moved_away(&mut w, &["a.txt"]);
    moved_away(&mut w, &["docs"]);
    a_day_later(&mut w, &mut e);
    w.remote.client_write(&["a.txt"], b"edited on Hearth");
    w.remote
        .client_write(&["docs", "new.txt"], b"new on Hearth");
    w.remote.client_delete(&["docs", "in"]);
    a_day_later(&mut w, &mut e);
    assert!(w.fs.exists(&["a.txt"]) && w.fs.exists(&["docs"]));
    assert!(w.fs.read_file(&["a.txt"]).is_none(), "still the link");
    assert_eq!(
        hearth(&w),
        ["a.txt", "docs/b.txt", "docs/new.txt", "other/d.txt"]
    );
    assert!(held(&e, "docs").is_some(), "{:?}", listed(&e));

    w.remote.client_move(&["a.txt"], &["z.txt"]);
    w.remote.client_move(&["docs"], &["papers"]);
    a_day_later(&mut w, &mut e);
    assert!(w.fs.exists(&["a.txt"]) && w.fs.exists(&["docs"]));
    assert!(!w.fs.exists(&["z.txt"]) && !w.fs.exists(&["papers"]));
    assert_eq!(
        hearth(&w),
        ["other/d.txt", "papers/b.txt", "papers/new.txt", "z.txt"]
    );

    w.remote.client_delete(&["z.txt"]);
    w.remote.client_delete(&["papers"]);
    a_day_later(&mut w, &mut e);
    assert!(w.fs.exists(&["a.txt"]) && w.fs.exists(&["docs"]));
    let kinds: Vec<_> = listed(&e).into_iter().map(|(p, k, _)| (p, k)).collect();
    assert_eq!(
        kinds,
        [
            ("a.txt".to_owned(), ProblemKind::Symlink),
            ("docs".to_owned(), ProblemKind::Symlink)
        ]
    );
    assert_eq!(hearth(&w), ["other/d.txt"]);
}

/// Edited on Hearth while the link stood there, and the link is removed:
/// the edit survives the delete, as any edit does.
#[test]
fn an_edit_on_hearth_comes_down_once_the_link_is_gone() {
    let (mut w, mut e) = world(8);
    moved_away(&mut w, &["a.txt"]);
    a_day_later(&mut w, &mut e);
    w.remote.client_write(&["a.txt"], b"edited on Hearth");
    a_day_later(&mut w, &mut e);
    w.fs.remove(&["a.txt"]);
    a_day_later(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
    assert_eq!(
        w.fs.read_file(&["a.txt"]).as_deref(),
        Some(&b"edited on Hearth"[..])
    );
}

/// A new file moved away at any step of its way to Hearth, a link left.
#[test]
fn a_new_file_replaced_by_a_link_on_its_way_up() {
    for steps in 0..40 {
        let (mut w, mut e) = world(9);
        w.fs.write(&["n.txt"], b"new");
        e.notify(Event::WatcherOverflow);
        for _ in 0..steps {
            let _ = step_or_wake(&mut w, &mut e);
        }
        let sent = w.remote.read_path(&["n.txt"]).is_some();
        moved_away(&mut w, &["n.txt"]);
        a_day_later(&mut w, &mut e);
        let there = hearth(&w).contains(&"n.txt".to_owned());
        assert!(there || !sent, "deleted on Hearth after {steps}");
        w.fs.remove(&["n.txt"]);
        a_day_later(&mut w, &mut e);
        assert!(listed(&e).is_empty(), "after {steps}: {:?}", listed(&e));
        assert_converged(&w, &e);
        assert_eq!(hearth(&w), ALL, "after {steps}");
    }
}

/// Something that never syncs stands at a name of its own, and Hearth then
/// gets a file, or a folder with things in it, of that name. The download
/// was made, found no place and was planned again, without end.
#[test]
fn what_hearth_makes_at_the_name_of_a_link_waits_for_it() {
    type Put = fn(&mut World);
    let puts: [(Put, ProblemKind); 3] = [
        (|w| w.fs.symlink(&["it"], "/mnt/big"), ProblemKind::Symlink),
        (
            |w| {
                w.fs.mkdir_all(&["it"]);
                w.fs.set_covered(&["it"], true);
            },
            ProblemKind::Special,
        ),
        (
            |w| {
                w.fs.write(&["it"], b"in the cloud");
                w.fs.set_placeholder(&["it"], true);
            },
            ProblemKind::Special,
        ),
    ];
    for (put, kind) in puts {
        for files in [
            &[&["it"][..]][..],
            &[&["it", "x.txt"], &["it", "in", "y.txt"]],
        ] {
            let (mut w, mut e) = world(10);
            put(&mut w);
            a_day_later(&mut w, &mut e);
            for path in files {
                w.remote.client_write(path, b"from Hearth");
            }
            let all = hearth(&w);
            let waits = |w: &World, e: &Engine<MemStore>| {
                let mut kinds: Vec<_> = listed(e).into_iter().map(|(p, k, _)| (p, k)).collect();
                kinds.sort_by_key(|(_, k)| *k == ProblemKind::NameClash);
                let it = "it".to_owned();
                assert_eq!(kinds, [(it.clone(), kind), (it, ProblemKind::NameClash)]);
                assert_eq!(hearth(w), all);
            };
            a_day_later(&mut w, &mut e);
            waits(&w, &e);
            // At rest: nothing is read from Hearth again.
            let from = w.remote.log.len();
            a_day_later(&mut w, &mut e);
            let asked = &w.remote.log[from..];
            assert!(!asked.iter().any(|r| r == "read"), "{asked:?}");
            // The same after a start, which knows it from the disk alone.
            let cfg = e.config().clone();
            e = Engine::new(e.into_store(), cfg).expect("valid settings");
            a_day_later(&mut w, &mut e);
            waits(&w, &e);
            w.fs.remove(&["it"]);
            a_day_later(&mut w, &mut e);
            assert!(listed(&e).is_empty(), "{:?}", listed(&e));
            assert_converged(&w, &e);
            assert_eq!(hearth(&w), all);
            for path in files {
                assert_eq!(w.fs.read_file(path).as_deref(), Some(&b"from Hearth"[..]));
            }
        }
    }
}

/// The same of a file Hearth renames to a link's name: it stays where it
/// is on the device until the link goes.
#[test]
fn a_file_hearth_renames_to_the_name_of_a_link_waits_for_it() {
    let (mut w, mut e) = world(11);
    w.fs.symlink(&["link"], "/mnt/big");
    a_day_later(&mut w, &mut e);
    w.remote.client_move(&["a.txt"], &["link"]);
    a_day_later(&mut w, &mut e);
    assert_eq!(w.fs.read_file(&["a.txt"]).as_deref(), Some(&b"a"[..]));
    assert!(
        listed(&e)
            .iter()
            .any(|(_, k, _)| *k == ProblemKind::NameClash),
        "{:?}",
        listed(&e)
    );
    w.fs.remove(&["link"]);
    a_day_later(&mut w, &mut e);
    assert!(listed(&e).is_empty(), "{:?}", listed(&e));
    assert_converged(&w, &e);
    assert_eq!(w.fs.read_file(&["link"]).as_deref(), Some(&b"a"[..]));
}

/// What Hearth deletes while a disk is mounted over it, or while it is a
/// placeholder, is deleted here once it is there again: the old files were
/// under the disk all the time and went up again as new ones. What the
/// person changed or made in it meanwhile survives, as any edit does.
#[test]
fn what_hearth_deletes_under_a_mounted_disk_is_deleted_once_it_is_off() {
    let covers: [fn(&mut World, bool); 2] = [
        |w, on| w.fs.set_covered(&["docs"], on),
        |w, on| w.fs.set_placeholder(&["docs"], on),
    ];
    for cover in covers {
        for (changed, start) in [(false, false), (false, true), (true, false), (true, true)] {
            let (mut w, mut e) = world(12);
            cover(&mut w, true);
            a_day_later(&mut w, &mut e);
            w.remote.client_delete(&["docs"]);
            a_day_later(&mut w, &mut e);
            let all = listed(&e);
            assert!(
                all.iter()
                    .any(|(p, _, why)| p == "docs" && why.starts_with("deleted on Hearth")),
                "{all:?}"
            );
            if start {
                let cfg = e.config().clone();
                e = Engine::new(e.into_store(), cfg).expect("valid settings");
                a_day_later(&mut w, &mut e);
            }
            cover(&mut w, false);
            if changed {
                w.fs.write(&["docs", "in", "c.txt"], b"edited out of sight");
                w.fs.write(&["docs", "new.txt"], b"made out of sight");
            }
            a_day_later(&mut w, &mut e);
            assert!(listed(&e).is_empty(), "{:?}", listed(&e));
            assert_converged(&w, &e);
            if changed {
                let want = ["a.txt", "docs/in/c.txt", "docs/new.txt", "other/d.txt"];
                assert_eq!(hearth(&w), want, "start: {start}");
                assert_eq!(
                    w.remote.read_path(&["docs", "in", "c.txt"]).as_deref(),
                    Some(&b"edited out of sight"[..])
                );
            } else {
                assert!(!w.fs.exists(&["docs"]), "start: {start}");
                assert_eq!(hearth(&w), ["a.txt", "other/d.txt"], "start: {start}");
            }
        }
    }
}

/// Where a name in another case is the same name, a link holds it too:
/// against Hearth's new file, and in a synced folder's place.
#[test]
fn a_link_in_another_case_holds_the_name() {
    for volume in [VolumeRules::WINDOWS, VolumeRules::MACOS] {
        let (mut w, mut e) = setup(13, volume);
        for (path, bytes) in FILES {
            w.remote.client_write(path, bytes);
        }
        settle(&mut w, &mut e);
        w.fs.symlink(&["Link"], "/mnt/big");
        w.fs.remove(&["docs"]);
        w.fs.symlink(&["DOCS"], "/mnt/docs");
        a_day_later(&mut w, &mut e);
        assert_eq!(hearth(&w), ALL);
        w.remote.client_write(&["link"], b"from Hearth");
        a_day_later(&mut w, &mut e);
        let want = [
            "a.txt",
            "docs/b.txt",
            "docs/in/c.txt",
            "link",
            "other/d.txt",
        ];
        assert_eq!(hearth(&w), want);
        let all = listed(&e);
        assert!(
            all.iter().any(|(_, k, _)| *k == ProblemKind::NameClash),
            "{all:?}"
        );
        assert!(held(&e, "docs").is_some(), "{all:?}");
        w.fs.remove(&["Link"]);
        a_day_later(&mut w, &mut e);
        assert_eq!(
            w.fs.read_file(&["link"]).as_deref(),
            Some(&b"from Hearth"[..])
        );
        assert_eq!(hearth(&w), want);
    }
}
