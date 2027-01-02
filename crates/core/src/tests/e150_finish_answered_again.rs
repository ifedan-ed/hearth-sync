//! E150 and E148: a large file's finish that had succeeded is asked again,
//! its answer lost or the device stopped, and gets its first answer once
//! more (sync-api.md 8.5, 10.5). Meanwhile the file was renamed, moved,
//! changed, removed or replaced on Hearth. What was sent is the base, and
//! Hearth's entry as it is now decides, as for any synced file: no whole
//! listing, and no file left on this device alone. Where the entry can no
//! longer be this file's, the file stays and goes up as a new one.

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::names::LocalPath;
use crate::store::Store;
use crate::testkit::{FakeRemote, Fault};

/// The large file as the device sends it.
const SENT: [u8; 5_000] = [b'x'; 5_000];
/// The person's edit of it, made after it was sent.
const EDIT: [u8; 6_000] = [b'e'; 6_000];

type Files = BTreeMap<String, Vec<u8>>;

/// What the person does, by name.
type Act = (&'static str, fn(&mut World));

/// The engine over `store`, sending a file over 1,000 bytes in parts.
fn engine(store: MemStore) -> Engine<MemStore> {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 1_000;
    Engine::new(store, cfg).expect("ok")
}

fn files(of: &[(&str, &[u8])]) -> Files {
    of.iter()
        .map(|(n, b)| ((*n).to_owned(), b.to_vec()))
        .collect()
}

fn sent(w: &World, from: usize, request: &str) -> usize {
    w.remote.log[from..]
        .iter()
        .filter(|r| *r == request)
        .count()
}

/// Steps until `done`; false when it never was.
fn until(
    w: &mut World,
    e: &mut Engine<MemStore>,
    mut done: impl FnMut(&World, &Engine<MemStore>) -> bool,
) -> bool {
    for _ in 0..2_000 {
        if done(w, e) {
            return true;
        }
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    false
}

/// What another client does to the file, and what stands on both sides at
/// the end when the person did nothing more.
struct Change {
    name: &'static str,
    act: fn(&mut FakeRemote),
    end: &'static [(&'static str, &'static [u8])],
}

const CHANGES: [Change; 7] = [
    Change {
        name: "nothing",
        act: |_| {},
        end: &[("d/big.bin", &SENT)],
    },
    Change {
        name: "renamed",
        act: |r| r.client_move(&["d", "big.bin"], &["d", "new.bin"]),
        end: &[("d/new.bin", &SENT)],
    },
    Change {
        name: "moved",
        act: |r| r.client_move(&["d", "big.bin"], &["e", "big.bin"]),
        end: &[("e/big.bin", &SENT)],
    },
    Change {
        name: "moved into a share",
        act: |r| r.client_move(&["d", "big.bin"], &["Team", "big.bin"]),
        end: &[("Team/big.bin", &SENT)],
    },
    Change {
        name: "changed",
        act: |r| r.client_write(&["d", "big.bin"], b"web"),
        end: &[("d/big.bin", b"web")],
    },
    Change {
        name: "removed",
        act: |r| r.client_delete(&["d", "big.bin"]),
        // Who removed it cannot be told: it goes up once more.
        end: &[("d/big.bin", &SENT)],
    },
    Change {
        name: "replaced",
        act: |r| {
            r.client_move(&["d", "big.bin"], &["d", "new.bin"]);
            r.client_write(&["d", "big.bin"], b"another");
        },
        end: &[("d/big.bin", b"another"), ("d/new.bin", &SENT)],
    },
];

/// How the finish comes to be asked again, and when Hearth changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// The answer is lost; the feed brings the change before the repeat.
    FeedFirst,
    /// The answer is lost; the change comes just before the repeat.
    FeedAfter,
    /// As `FeedFirst`, and what the feed brought is on the disk before.
    OnTheDisk,
    /// The answer is lost and the device stops; the change, a start.
    Restarted,
}

const WHENS: [When; 4] = [
    When::FeedFirst,
    When::FeedAfter,
    When::OnTheDisk,
    When::Restarted,
];

/// The file is sent and made on Hearth, and its answer lost. `replace`: it
/// was synced before with other content.
fn made_unheard(seed: u64, replace: bool) -> (World, Engine<MemStore>, usize) {
    let (mut w, e) = setup(seed, VolumeRules::LINUX);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "t.txt"], b"t");
    w.remote.client_write(&["d", "a.txt"], b"a");
    w.remote.client_write(&["e", "b.txt"], b"b");
    w.remote.client_write(&["old name.txt"], b"other");
    if replace {
        w.remote.client_write(&["d", "big.bin"], b"before");
    }
    let mut e = engine(e.into_store());
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    let from = w.remote.log.len();
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("upload_finish".into()));
    w.fs.write(&["d", "big.bin"], &SENT);
    e.notify(Event::WatcherOverflow);
    assert!(until(&mut w, &mut e, |w, _| sent(w, from, "upload_finish") == 1));
    assert_eq!(w.remote.files()["d/big.bin"], SENT);
    (w, e, from)
}

/// The person's renaming of another file, not sent yet: a whole listing
/// without the bases would undo it.
fn rename_another(w: &mut World, e: &mut Engine<MemStore>) {
    w.fs.rename(&["old name.txt"], &["new name.txt"]);
    e.notify(Event::WatcherOverflow);
}

/// The files in short: each path, its size and its first letter.
fn show(f: &Files) -> Vec<String> {
    f.iter()
        .map(|(n, b)| format!("{n}:{}{}", b.len(), b.first().map_or(' ', |c| *c as char)))
        .collect()
}

/// Both sides at rest, and what is wrong: `end` beside the files that were
/// there, or, without it, only that both sides hold the same.
fn ended(
    w: &mut World,
    e: &mut Engine<MemStore>,
    from: usize,
    end: Option<&Files>,
    heard_first: bool,
    kept: &[&[u8]],
) -> Vec<String> {
    settle(w, e);
    e.notify(Event::RemoteHint);
    e.notify(Event::WatcherOverflow);
    settle(w, e);
    let mut wrong = Vec::new();
    if sent(w, from, "tree") > 0 {
        wrong.push("listed again".to_owned());
    }
    let (here, there) = (w.fs.user_files(), w.remote.files());
    if here != there {
        wrong.push(format!("{:?} here, {:?} there", show(&here), show(&there)));
    }
    let mut all = files(&[
        ("Team/t.txt", b"t"),
        ("d/a.txt", b"a"),
        ("e/b.txt", b"b"),
        ("new name.txt", b"other"),
    ]);
    if let Some(end) = end {
        all.extend(end.clone());
        // Where the feed brought the file's new place first, its old name
        // may stay beside it (or as a conflict copy, the name taken).
        let mut there = there.clone();
        there.retain(|n, b| {
            let old_name = n.starts_with("d/big") && b[..] == SENT;
            !(old_name && heard_first) || all.contains_key(n)
        });
        if there != all {
            wrong.push(format!("{:?}, not {:?}", show(&there), show(&all)));
        }
    }
    for k in kept {
        if !there.values().any(|b| b == k) {
            wrong.push(format!("{}.. is nowhere: {:?}", k[0] as char, show(&there)));
        }
    }
    let listed = e.observe().expect("ok").problems;
    if !listed.is_empty() {
        wrong.push(format!("listed: {listed:?}"));
    }
    wrong
}

/// Brings the change at its time, up to just before the repeat.
fn change(w: &mut World, e: Engine<MemStore>, c: &Change, when: When) -> Engine<MemStore> {
    let mut e = e;
    match when {
        When::FeedFirst => {
            (c.act)(&mut w.remote);
            e.notify(Event::RemoteHint);
        }
        When::FeedAfter => w.remote.before = Some(("upload_finish".into(), c.act)),
        When::OnTheDisk => {
            (c.act)(&mut w.remote);
            e.notify(Event::RemoteHint);
            let (from, before) = (w.remote.log.len(), w.fs.user_files());
            // Where the file's own name is not free, nothing lands first.
            until(w, &mut e, |w, _| {
                w.fs.user_files().len() > before.len() || sent(w, from, "upload_finish") > 0
            });
        }
        When::Restarted => {
            (c.act)(&mut w.remote);
            e = engine(e.into_store());
        }
    }
    e
}

/// Every change, at every time, for a new file and for new content of one.
#[test]
fn what_was_done_elsewhere_to_a_file_just_sent_comes_down() {
    let mut wrong = Vec::new();
    for replace in [false, true] {
        for (i, c) in CHANGES.iter().enumerate() {
            for when in WHENS {
                let (mut w, e, from) = made_unheard(1500 + i as u64, replace);
                let mut e = change(&mut w, e, c, when);
                rename_another(&mut w, &mut e);
                let end = files(c.end);
                for x in ended(
                    &mut w,
                    &mut e,
                    from,
                    Some(&end),
                    when != When::FeedAfter || c.name == "moved into a share",
                    &[],
                ) {
                    wrong.push(format!("replace {replace}, {}, {when:?}: {x}", c.name));
                }
                assert_nothing_lost(&w, &[&SENT, b"other"]);
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same with the person's edit of the file made since it was sent: the
/// edit is on both sides at the end, and so is what Hearth then had.
#[test]
fn an_edit_made_since_is_kept_beside_what_was_done_elsewhere() {
    let mut wrong = Vec::new();
    for replace in [false, true] {
        for (i, c) in CHANGES.iter().enumerate() {
            for when in WHENS {
                let (mut w, e, from) = made_unheard(1510 + i as u64, replace);
                w.fs.write(&["d", "big.bin"], &EDIT);
                let mut e = change(&mut w, e, c, when);
                rename_another(&mut w, &mut e);
                let mut kept: Vec<&[u8]> = vec![&EDIT];
                kept.extend(c.end.iter().map(|(_, b)| *b).filter(|b| *b != SENT));
                for x in ended(&mut w, &mut e, from, None, false, &kept) {
                    wrong.push(format!("replace {replace}, {}, {when:?}: {x}", c.name));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What the feed brought is on the disk as an item of its own, and the
/// person renames, edits or removes it before the finish is answered again:
/// the file sent stays until that is settled, and nothing of it is lost.
#[test]
fn the_file_stays_while_its_other_place_is_not_settled() {
    let acts: [Act; 3] = [
        ("renamed", |w| {
            w.fs.rename(&["d", "new.bin"], &["d", "mine.bin"]);
        }),
        ("edited", |w| w.fs.write(&["d", "new.bin"], &EDIT)),
        ("removed", |w| w.fs.remove(&["d", "new.bin"])),
    ];
    let mut wrong = Vec::new();
    for (i, (name, act)) in acts.into_iter().enumerate() {
        for told in [false, true] {
            let (mut w, e, from) = made_unheard(1520 + i as u64, false);
            let mut e = change(&mut w, e, &CHANGES[1], When::OnTheDisk);
            assert!(w.fs.exists(&["d", "new.bin"]), "{name}: not on the disk");
            act(&mut w);
            if told {
                e.notify(Event::WatcherOverflow);
            }
            let other = w.fs.user_files();
            // Until Hearth has what the person did, both places stand.
            let there = w.remote.files();
            while w.remote.files() == there && sent(&w, from, "upload_finish") < 2 {
                assert!(w.fs.exists(&["d", "big.bin"]), "{name}: gone too early");
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            assert!(!other.is_empty());
            rename_another(&mut w, &mut e);
            let kept: &[&[u8]] = match name {
                "edited" => &[&EDIT],
                _ => &[&SENT],
            };
            for x in ended(&mut w, &mut e, from, None, false, kept) {
                wrong.push(format!("{name}, told {told}: {x}"));
            }
            assert_nothing_lost(&w, &[&SENT]);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A stop, or a power cut, at every step from the change to the end: the
/// next start comes to the same end.
#[test]
fn a_stop_at_any_step_comes_to_the_same_end() {
    let mut wrong = Vec::new();
    for (i, c) in CHANGES.iter().enumerate() {
        for when in [When::FeedFirst, When::OnTheDisk] {
            for cut in [false, true] {
                for steps in 0..60 {
                    let (mut w, e, from) = made_unheard(1530 + i as u64, false);
                    let mut e = change(&mut w, e, c, when);
                    rename_another(&mut w, &mut e);
                    for _ in 0..steps {
                        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                            e.wait_remote(&mut w.env(), 0).expect("ok");
                        }
                    }
                    let mut store = e.into_store();
                    if cut {
                        store.lose_unsynced(0);
                    }
                    let mut e = engine(store);
                    let end = files(c.end);
                    for x in ended(&mut w, &mut e, from, Some(&end), true, &[]) {
                        wrong.push(format!(
                            "{}, {when:?}, cut {cut}, step {steps}: {x}",
                            c.name
                        ));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The entry is not found because its share was withdrawn, or Hearth was
/// restored since: the rules for that decide, and the file is not removed
/// as one deleted on Hearth.
#[test]
fn a_not_found_of_a_share_or_a_restore_removes_nothing() {
    for withdrawn in [true, false] {
        let (mut w, mut e, from) = made_unheard(1540, false);
        w.fs.write(&["Team", "big.bin"], &EDIT);
        w.remote
            .faults
            .push_back(Fault::LoseAnswerTo("upload_finish".into()));
        e.notify(Event::WatcherOverflow);
        let made = |w: &World, _: &Engine<MemStore>| w.remote.files().contains_key("Team/big.bin");
        assert!(until(&mut w, &mut e, made), "{withdrawn}");
        w.remote.client_delete(&["Team", "big.bin"]);
        if withdrawn {
            w.remote.mount_mut("team:1").listed = false;
        } else {
            w.remote.new_epoch("e2");
        }
        settle(&mut w, &mut e);
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let here = w.fs.user_files();
        assert!(
            here.values().any(|b| *b == EDIT),
            "withdrawn {withdrawn}: {:?}, {:?}",
            here.keys(),
            &w.remote.log[from..]
        );
    }
}

/// The entry, read by its id, is older than the first answer says: nothing
/// tells what became of the file, so it stays and is planned anew, and the
/// mount is not listed again.
#[test]
fn an_entry_older_than_its_first_answer_takes_nothing_away() {
    let (mut w, mut e, from) = made_unheard(1590, false);
    w.remote.numbered(&["d", "big.bin"], 1);
    rename_another(&mut w, &mut e);
    let end = files(&[("d/big.bin", &SENT)]);
    let wrong = ended(&mut w, &mut e, from, Some(&end), false, &[]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// E148 (the simulator's seed 232167): the finish is answered 202, the file
/// is there a moment later, and the change comes before the device asks
/// again. Removed elsewhere, it goes up once more, and does not stay as a
/// file that is on this device alone and counts as synced.
#[test]
fn what_was_done_after_a_finish_answered_202_comes_down() {
    let mut wrong = Vec::new();
    for (i, c) in CHANGES.iter().enumerate() {
        for restarted in [false, true] {
            let (mut w, mut e, _) = made_unheard(1580 + i as u64, false);
            // The first file ends; a second is sent and answered 202.
            settle(&mut w, &mut e);
            w.fs.remove(&["d", "big.bin"]);
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            assert!(!w.remote.files().contains_key("d/big.bin"));
            let from = w.remote.log.len();
            w.remote.slow_finishes = 1;
            w.fs.write(&["d", "big.bin"], &SENT);
            e.notify(Event::WatcherOverflow);
            assert!(until(&mut w, &mut e, |w, _| sent(w, from, "upload_finish") == 1));
            assert!(!w.remote.files().contains_key("d/big.bin"), "answered 202");
            w.remote.joins_are_done();
            (c.act)(&mut w.remote);
            if restarted {
                e = engine(e.into_store());
            } else {
                e.notify(Event::RemoteHint);
            }
            rename_another(&mut w, &mut e);
            let end = files(c.end);
            for x in ended(&mut w, &mut e, from, Some(&end), true, &[]) {
                wrong.push(format!("{}, restarted {restarted}: {x}", c.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// By blocks, a finish asked again gets its first answer just the same.
#[test]
fn a_file_sent_by_blocks_is_settled_the_same_way() {
    let mut wrong = Vec::new();
    for (i, c) in CHANGES.iter().enumerate() {
        for restarted in [false, true] {
            let (cfg, limits) = super::blocks::small_blocks();
            let mut w = World::new(1570 + i as u64, VolumeRules::LINUX);
            w.remote.limits.blocks = Some(limits);
            w.remote
                .add_mount("team:1", "share", "team:1", "Team", "ada");
            w.remote.client_write(&["Team", "t.txt"], b"t");
            w.remote.client_write(&["d", "a.txt"], b"a");
            w.remote.client_write(&["e", "b.txt"], b"b");
            w.remote.client_write(&["old name.txt"], b"other");
            let mut e = Engine::new(new_store(&mut w), cfg.clone()).expect("ok");
            settle(&mut w, &mut e);
            let from = w.remote.log.len();
            w.remote
                .faults
                .push_back(Fault::LoseAnswerTo("blocks_finish".into()));
            w.fs.write(&["d", "big.bin"], &SENT);
            e.notify(Event::WatcherOverflow);
            let asked = until(&mut w, &mut e, |w, _| sent(w, from, "blocks_finish") == 1);
            assert!(asked, "{:?}", &w.remote.log[from..]);
            (c.act)(&mut w.remote);
            if restarted {
                e = Engine::new(e.into_store(), cfg).expect("ok");
            } else {
                e.notify(Event::RemoteHint);
            }
            rename_another(&mut w, &mut e);
            let end = files(c.end);
            for x in ended(&mut w, &mut e, from, Some(&end), true, &[]) {
                wrong.push(format!("{}, restarted {restarted}: {x}", c.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Renamed elsewhere, and both names on this disk: the person removes,
/// edits or renames the second and keeps the first, at any step until the
/// first is gone. The content stands on the device and on Hearth at the
/// end, in a mount that keeps no trash too.
#[test]
fn the_first_name_is_kept_when_the_person_takes_the_second() {
    let acts: [Act; 3] = [
        ("removes", |w| w.fs.remove(&["Team", "new.bin"])),
        ("edits", |w| w.fs.write(&["Team", "new.bin"], &EDIT)),
        ("renames", |w| {
            w.fs.rename(&["Team", "new.bin"], &["Team", "mine.bin"]);
        }),
    ];
    let mut wrong = Vec::new();
    let mut played = [0; 3];
    for (i, (name, act)) in acts.into_iter().enumerate() {
        for trash in [false, true] {
            for told in [false, true] {
                for steps in 0..60 {
                    let (mut w, mut e) = setup(1595, VolumeRules::LINUX);
                    w.remote
                        .add_mount("team:1", "share", "team:1", "Team", "ada");
                    w.remote.mount_mut("team:1").trash = trash;
                    w.remote.mount_mut("team:1").versions = trash;
                    w.remote.client_write(&["Team", "t.txt"], b"t");
                    e = engine(e.into_store());
                    settle(&mut w, &mut e);
                    let from = w.remote.log.len();
                    w.remote
                        .faults
                        .push_back(Fault::LoseAnswerTo("upload_finish".into()));
                    w.fs.write(&["Team", "big.bin"], &SENT);
                    e.notify(Event::WatcherOverflow);
                    assert!(until(&mut w, &mut e, |w, _| sent(w, from, "upload_finish") == 1));
                    w.remote
                        .client_move(&["Team", "big.bin"], &["Team", "new.bin"]);
                    e.notify(Event::RemoteHint);
                    let second =
                        |w: &World, _: &Engine<MemStore>| w.fs.exists(&["Team", "new.bin"]);
                    assert!(until(&mut w, &mut e, second));
                    for _ in 0..steps {
                        if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                            e.wait_remote(&mut w.env(), 0).expect("ok");
                        }
                    }
                    if !w.fs.exists(&["Team", "big.bin"]) {
                        break;
                    }
                    played[i] += 1;
                    act(&mut w);
                    if told {
                        e.notify(Event::WatcherOverflow);
                    }
                    settle(&mut w, &mut e);
                    e.notify(Event::WatcherOverflow);
                    e.notify(Event::RemoteHint);
                    settle(&mut w, &mut e);
                    let (here, there) = (w.fs.user_files(), w.remote.files());
                    let at = format!("{name}, trash {trash}, told {told}, step {steps}");
                    if !here.values().any(|b| b[..] == SENT) {
                        wrong.push(format!("{at}: gone from here: {:?}", here.keys()));
                    }
                    if here != there {
                        wrong.push(format!("{at}: {:?}, {:?}", here.keys(), there.keys()));
                    }
                    if !e.observe().expect("ok").problems.is_empty() {
                        wrong.push(format!("{at}: listed"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(played.iter().all(|n| *n > 8), "{played:?}");
}

/// A large new file in a share with no trash and no versions, its finish
/// unheard, renamed elsewhere, and both names on this disk.
fn both_names(seed: u64, pieces: u64) -> (World, Engine<MemStore>, usize) {
    let (mut w, e) = setup(seed, VolumeRules::LINUX);
    for (id, name) in [("a:1", "Aaa"), ("team:1", "Team")] {
        w.remote.add_mount(id, "share", id, name, "ada");
        w.remote.mount_mut(id).trash = false;
        w.remote.mount_mut(id).versions = false;
        w.remote.client_write(&[name, "t.txt"], b"t");
    }
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 1_000;
    cfg.range_size = pieces;
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote
        .faults
        .push_back(Fault::LoseAnswerTo("upload_finish".into()));
    w.fs.write(&["Team", "big.bin"], &SENT);
    e.notify(Event::WatcherOverflow);
    assert!(until(&mut w, &mut e, |w, _| sent(w, from, "upload_finish") == 1));
    w.remote
        .client_move(&["Team", "big.bin"], &["Team", "new.bin"]);
    e.notify(Event::RemoteHint);
    let second = |w: &World, _: &Engine<MemStore>| w.fs.exists(&["Team", "new.bin"]);
    assert!(until(&mut w, &mut e, second));
    assert!(w.fs.exists(&["Team", "big.bin"]));
    (w, e, from)
}

/// At rest, the first name stands on the disk and on Hearth with the
/// content sent, and both sides are alike.
fn first_name_kept(w: &mut World, e: &mut Engine<MemStore>, at: &str) {
    for _ in 0..2 {
        settle(w, e);
        e.notify(Event::RemoteHint);
        e.notify(Event::WatcherOverflow);
    }
    settle(w, e);
    let (here, there) = (w.fs.user_files(), w.remote.files());
    assert_eq!(
        here.get("Team/big.bin").map(Vec::as_slice),
        Some(&SENT[..]),
        "{at}"
    );
    assert!(here == there, "{at}: {:?}, {:?}", here.keys(), there.keys());
    let listed = e.observe().expect("ok").problems;
    assert!(listed.is_empty(), "{at}: {listed:?}");
}

/// Renamed elsewhere and nothing more: both names stay, here and on
/// Hearth, and that is the end: nothing is sent or fetched again, in the
/// next rounds or after a start.
#[test]
fn a_file_renamed_elsewhere_stands_under_both_names_and_rests() {
    let (mut w, mut e, from) = both_names(1596, 1 << 20);
    first_name_kept(&mut w, &mut e, "renamed");
    assert_eq!(w.fs.user_files()["Team/new.bin"], SENT);
    assert_eq!(sent(&w, from, "tree"), 0);
    let rest = w.remote.log.len();
    first_name_kept(&mut w, &mut e, "the next rounds");
    let mut e = engine(e.into_store());
    first_name_kept(&mut w, &mut e, "after a start");
    for request in ["upload_start", "create_file", "read", "move", "delete_file"] {
        assert_eq!(sent(&w, rest, request), 0, "{request}");
    }
    assert_eq!(w.fs.user_files().len(), 4);
}

/// The second name moves on to another share, and the person removes it
/// there, while a program holds the first one open.
#[test]
fn the_first_name_is_kept_when_the_second_moves_on_and_goes() {
    for restarted in [false, true] {
        let (mut w, mut e, _) = both_names(1597, 1 << 20);
        w.fs.in_use.push(LocalPath::from_strs(&["Team", "big.bin"]));
        let some_steps = |w: &mut World, e: &mut Engine<MemStore>| {
            for _ in 0..80 {
                if step_or_wake(w, e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
        };
        some_steps(&mut w, &mut e);
        w.remote
            .client_move(&["Team", "new.bin"], &["Aaa", "new.bin"]);
        e.notify(Event::RemoteHint);
        some_steps(&mut w, &mut e);
        assert!(w.fs.exists(&["Aaa", "new.bin"]));
        w.fs.remove(&["Aaa", "new.bin"]);
        e.notify(Event::WatcherOverflow);
        some_steps(&mut w, &mut e);
        w.fs.in_use.clear();
        if restarted {
            e = engine(e.into_store());
        }
        first_name_kept(&mut w, &mut e, "moved on");
    }
}

/// The person edits the second name, whole or its first piece alone, just
/// before any call the engine makes on the disk.
#[test]
fn the_first_name_is_kept_when_the_second_is_edited_at_any_call() {
    let edits: [fn(&mut crate::testkit::FakeFs); 2] = [
        |f| f.write(&["Team", "new.bin"], &EDIT),
        |f| {
            let mut b = SENT.to_vec();
            b[..1_000].fill(b'E');
            f.write(&["Team", "new.bin"], &b);
        },
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        for k in 0..60 {
            let (mut w, mut e, _) = both_names(1598, 1_000);
            w.fs.person_acts_at = Some((w.fs.calls.len() + k, edit));
            first_name_kept(&mut w, &mut e, &format!("edit {i}, call {k}"));
            if w.fs.person_acts_at.is_some() {
                assert!(k > 10, "only {k} calls");
                break;
            }
        }
    }
}

/// Something done on Hearth, and that with a number for a new name.
type Web = fn(&mut FakeRemote);
type Taken = fn(&mut FakeRemote, usize);

/// An hour, in nanoseconds.
const HOUR: i64 = 3_600_000_000_000;

/// A share whose numbers are far above home's.
fn a_busy_share(w: &mut World, e: Engine<MemStore>) -> Engine<MemStore> {
    for i in 0..60u8 {
        w.remote.client_write(&["Team", "t.txt"], &[i]);
    }
    let mut e = engine(e.into_store());
    e.notify(Event::RemoteHint);
    settle(w, &mut e);
    e
}

/// The file, or its folder, goes to a share just before the read for the
/// repeated finish, and back: the share's number is not held as home's, or
/// home's later news would count as older and the file leave the device.
#[test]
fn a_number_read_while_it_was_in_a_share_is_not_held() {
    let acts: [Act; 3] = [
        ("nothing", |_| {}),
        ("renames", |w| {
            w.fs.rename(&["d", "big.bin"], &["d", "big2.bin"]);
        }),
        ("saves", |w| w.fs.write(&["d", "big.bin"], &EDIT)),
    ];
    for (name, act) in acts {
        for alone in [false, true] {
            let (mut w, e) = setup(1599, VolumeRules::LINUX);
            w.remote
                .add_mount("team:1", "share", "team:1", "Team", "ada");
            w.remote.client_write(&["d", "a.txt"], b"a");
            let mut e = a_busy_share(&mut w, e);
            let (from, pages) = (w.remote.log.len(), w.remote.whole_mount_pages);
            w.remote
                .faults
                .push_back(Fault::LoseAnswerTo("upload_finish".into()));
            w.fs.write(&["d", "big.bin"], &SENT);
            e.notify(Event::WatcherOverflow);
            assert!(until(&mut w, &mut e, |w, _| sent(w, from, "upload_finish") == 1));
            let (there, back): (Web, Web) = if alone {
                (
                    |r| r.client_move(&["d", "big.bin"], &["Team", "big.bin"]),
                    |r| r.client_move(&["Team", "big.bin"], &["d", "big.bin"]),
                )
            } else {
                (
                    |r| r.client_move(&["d"], &["Team", "d"]),
                    |r| r.client_move(&["Team", "d"], &["d"]),
                )
            };
            w.remote.before = Some(("entry".into(), there));
            assert!(until(&mut w, &mut e, |w, e| w.remote.before.is_none()
                && e.store().ops().expect("ok").is_empty()));
            back(&mut w.remote);
            act(&mut w);
            let at = format!("{name}, alone {alone}");
            for _ in 0..2 {
                e.notify(Event::WatcherOverflow);
                e.notify(Event::RemoteHint);
                settle(&mut w, &mut e);
                let (here, there) = (w.fs.user_files(), w.remote.files());
                assert!(here == there, "{at}: {:?}, {:?}", show(&here), show(&there));
                let last = if name == "saves" {
                    &EDIT[..]
                } else {
                    &SENT[..]
                };
                assert!(
                    here.values().any(|b| b[..] == *last),
                    "{at}: {:?}",
                    show(&here)
                );
                let listed = e.observe().expect("ok").problems;
                assert!(listed.is_empty(), "{at}: {listed:?}");
                e = engine(e.into_store());
            }
            assert_eq!(w.remote.whole_mount_pages, pages, "{at}");
        }
    }
}

/// Something on Hearth takes each new file away before its finish is asked
/// again (an inbox a rule empties). Every try leaves one more copy there:
/// after five the file is listed, and sent once an hour. Once the files are
/// left alone it goes up and rests.
#[test]
fn a_file_taken_away_each_time_is_not_sent_without_end() {
    let acts: [(&str, Taken); 3] = [
        ("moved where it is not synced", |r, k| {
            r.client_move(&["d", "big.bin"], &["Far", &format!("{k}.bin")]);
        }),
        ("removed", |r, _| r.client_delete(&["d", "big.bin"])),
        ("moved and changed", |r, k| {
            let to = format!("{k}.bin");
            r.client_move(&["d", "big.bin"], &["e", &to]);
            r.client_write(&["e", &to], to.as_bytes());
        }),
    ];
    for (name, act) in acts {
        let (mut w, mut e, _) = made_unheard(1600, false);
        settle(&mut w, &mut e);
        w.fs.remove(&["d", "big.bin"]);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        w.remote.add_mount("far:1", "share", "far:1", "Far", "ada");
        w.remote.mount_mut("far:1").prompt = "ask".into();
        w.fs.write(&["d", "big.bin"], &SENT);
        e.notify(Event::WatcherOverflow);
        let (start, mut made, mut listed_at) = (w.clock.now_ns(), 0, None);
        while w.clock.now_ns() - start < 3 * HOUR {
            if w.remote.slow_finishes == 0 {
                w.remote.slow_finishes = 1;
            }
            let before = w.remote.log.len();
            let did = step_or_wake(&mut w, &mut e);
            if did != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                w.clock.advance(1_000_000_000);
            }
            w.clock
                .advance(50_000_000 * i64::try_from(w.remote.log.len() - before).expect("few"));
            if w.remote.log[before..].iter().any(|r| r == "upload_finish") {
                w.remote.joins_are_done();
            }
            if w.remote.files().contains_key("d/big.bin") {
                made += 1;
                act(&mut w.remote, made);
                e.notify(Event::RemoteHint);
            }
            if listed_at.is_none() && !e.observe().expect("ok").problems.is_empty() {
                listed_at = Some(made);
            }
        }
        // Five at once, and one after each hour.
        assert!(
            (6..=8).contains(&made),
            "{name}: {made} copies in three hours"
        );
        assert_eq!(listed_at, Some(5), "{name}");
        w.remote.slow_finishes = 0;
        w.clock.advance(HOUR);
        settle(&mut w, &mut e);
        // What went where it is not synced is on Hearth only.
        let mut there = w.remote.files();
        there.retain(|n, _| !n.starts_with("Far/"));
        assert_eq!(w.fs.user_files(), there, "{name}");
        assert_eq!(there["d/big.bin"], SENT, "{name}");
        let listed = e.observe().expect("ok").problems;
        assert!(listed.is_empty(), "{name}: {listed:?}");
    }
}

/// Steps until `name` is on Hearth, and the seconds that took.
fn seconds_until_there(w: &mut World, e: &mut Engine<MemStore>, names: &[&str]) -> i64 {
    let start = w.clock.now_ns();
    for _ in 0..20_000 {
        if names.iter().any(|n| w.remote.files().contains_key(*n)) {
            return (w.clock.now_ns() - start) / 1_000_000_000;
        }
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
            w.clock.advance(1_000_000_000);
        }
    }
    panic!("{names:?} never came");
}

/// Listed after five sendings, or five refusals, the item waits an hour, or
/// two minutes; saved or renamed by the person, it goes up at once.
#[test]
fn what_the_person_does_ends_the_wait() {
    let acts: [Act; 3] = [
        ("nothing", |_| {}),
        ("saves", |w| w.fs.write(&["d", "big.bin"], &EDIT)),
        ("renames", |w| {
            w.fs.rename(&["d", "big.bin"], &["d", "mine.bin"]);
        }),
    ];
    for (name, act) in acts {
        for sendings in [true, false] {
            let (mut w, mut e, _) = made_unheard(1602, false);
            settle(&mut w, &mut e);
            w.fs.remove(&["d", "big.bin"]);
            e.notify(Event::WatcherOverflow);
            settle(&mut w, &mut e);
            if !sendings {
                for _ in 0..5 {
                    w.remote.faults.push_back(Fault::RefuseRequest(
                        "upload_start".into(),
                        409,
                        "exists".into(),
                    ));
                }
            }
            w.fs.write(&["d", "big.bin"], &SENT);
            e.notify(Event::WatcherOverflow);
            let listed = |e: &Engine<MemStore>| !e.observe().expect("ok").problems.is_empty();
            while !(listed(&e) && e.store().ops().expect("ok").is_empty()) {
                if sendings && w.remote.slow_finishes == 0 {
                    w.remote.slow_finishes = 1;
                }
                let before = w.remote.log.len();
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                    w.clock.advance(1_000_000_000);
                }
                if w.remote.log[before..].iter().any(|r| r == "upload_finish") {
                    w.remote.joins_are_done();
                }
                if w.remote.files().contains_key("d/big.bin") {
                    w.remote.client_delete(&["d", "big.bin"]);
                    e.notify(Event::RemoteHint);
                }
            }
            w.remote.slow_finishes = 0;
            act(&mut w);
            e.notify(Event::WatcherOverflow);
            let took = seconds_until_there(&mut w, &mut e, &["d/big.bin", "d/mine.bin"]);
            let right = match (name, sendings) {
                ("nothing", true) => 3_500..=3_700,
                ("nothing", false) => 100..=130,
                _ => 0..=30,
            };
            assert!(right.contains(&took), "{name}, {sendings}: {took} s");
            settle(&mut w, &mut e);
            assert_eq!(w.fs.user_files(), w.remote.files(), "{name}, {sendings}");
            assert!(!listed(&e), "{name}, {sendings}");
        }
    }
}

/// Refusals before it do not count for a sending: taken away once, the file
/// goes up again at once, or after the two minutes of a refused item.
#[test]
fn a_sending_after_many_refusals_is_the_first() {
    for refusals in [0, 4, 10, 15, 20] {
        let (mut w, mut e, _) = made_unheard(1603, false);
        settle(&mut w, &mut e);
        w.fs.remove(&["d", "big.bin"]);
        e.notify(Event::WatcherOverflow);
        settle(&mut w, &mut e);
        for _ in 0..refusals {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "upload_start".into(),
                409,
                "exists".into(),
            ));
        }
        w.remote.slow_finishes = 1;
        w.fs.write(&["d", "big.bin"], &SENT);
        e.notify(Event::WatcherOverflow);
        let from = w.remote.log.len();
        for _ in 0..20_000 {
            if sent(&w, from, "upload_finish") == 1 {
                break;
            }
            if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                e.wait_remote(&mut w.env(), 0).expect("ok");
                w.clock.advance(1_000_000_000);
            }
        }
        w.remote.joins_are_done();
        w.remote.client_delete(&["d", "big.bin"]);
        let took = seconds_until_there(&mut w, &mut e, &["d/big.bin"]);
        assert!(took <= 130, "{refusals} refusals: {took} s");
    }
}

/// One change elsewhere, and a start after any step: it comes to rest, the
/// file sent at most once more, and no start after that sends anything.
#[test]
fn it_comes_to_rest_whatever_was_done_and_wherever_it_stops() {
    let acts: [(&str, Web); 4] = [
        ("renamed", |r| {
            r.client_move(&["d", "big.bin"], &["d", "new.bin"]);
        }),
        ("removed", |r| r.client_delete(&["d", "big.bin"])),
        ("moved to a share", |r| {
            r.client_move(&["d", "big.bin"], &["Team", "big.bin"]);
        }),
        ("folder moved to a share", |r| {
            r.client_move(&["d"], &["Team", "d"]);
        }),
    ];
    for (name, act) in acts {
        for k in 0..40 {
            let (mut w, mut e, from) = made_unheard(1601, false);
            let pages = w.remote.whole_mount_pages;
            act(&mut w.remote);
            e.notify(Event::RemoteHint);
            for _ in 0..k {
                if step_or_wake(&mut w, &mut e) != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            let mut e = engine(e.into_store());
            settle(&mut w, &mut e);
            let rest = w.remote.log.len();
            for _ in 0..2 {
                e = engine(e.into_store());
                settle(&mut w, &mut e);
            }
            let at = format!("{name}, step {k}");
            let (here, there) = (w.fs.user_files(), w.remote.files());
            assert!(here == there, "{at}: {:?}, {:?}", show(&here), show(&there));
            assert!(
                here.values().any(|b| b[..] == SENT),
                "{at}: {:?}",
                show(&here)
            );
            assert!(e.observe().expect("ok").problems.is_empty(), "{at}");
            assert_eq!(w.remote.whole_mount_pages, pages, "{at}");
            // The lost one, its repeat, and the file as a new one.
            assert!(sent(&w, from, "upload_finish") <= 3, "{at}");
            for request in ["upload_start", "create_file", "copy", "read", "move"] {
                assert_eq!(sent(&w, rest, request), 0, "{at}: {request}");
            }
        }
    }
}

/// Moved on Hearth to where this device does not sync: the file stays, and
/// goes up again as a new one.
#[test]
fn moved_to_a_folder_not_synced_here_it_stays() {
    let (mut w, mut e, from) = made_unheard(1560, false);
    w.remote.add_mount("far:1", "share", "far:1", "Far", "ada");
    w.remote.mount_mut("far:1").prompt = "ask".into();
    w.remote.client_move(&["d", "big.bin"], &["Far", "big.bin"]);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let here = w.fs.user_files();
    assert_eq!(here.get("d/big.bin").map(Vec::as_slice), Some(&SENT[..]));
    assert!(w.remote.files().contains_key("d/big.bin"));
    let listed = e.observe().expect("ok").problems;
    assert!(listed.is_empty(), "{listed:?}");
    assert_eq!(sent(&w, from, "tree"), 0);
}
