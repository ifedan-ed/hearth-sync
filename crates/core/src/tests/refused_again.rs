//! A request Hearth refuses again and again (E23, E149): the one item waits,
//! listed, and is tried again by itself. The mount is not listed anew, and
//! what the person did elsewhere in it, not sent yet, stands. Only an entry
//! read by its id with a lower number than it is held with has the mount
//! resynced (6.6 rule 9).

use super::*;
use crate::engine::{Event, StepOutcome};
use crate::env::Clock;
use crate::ids::{Etag, Kind, RemoteId};
use crate::remote::{Details, Entry};
use crate::store::Store;
use crate::testkit::{FakeRemote, Fault};
use crate::tree::ProblemKind;

type Web = fn(&mut FakeRemote);
type Files = BTreeMap<String, Vec<u8>>;
/// A request, and what the person or the web does to have it sent.
type Act = (&'static str, fn(&mut World));

const F: (&[&str], &[u8]) = (&["d", "f.txt"], b"c1");
/// The file whose unsent rename is at stake.
const OTHER: (&[&str], &[u8]) = (&["old name.txt"], b"other");

fn start(seed: u64) -> (World, Engine<MemStore>, usize) {
    let (mut w, e) = synced(seed, VolumeRules::LINUX, &[F, OTHER]);
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 1_000;
    let mut e = Engine::new(e.into_store(), cfg).expect("ok");
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    (w, e, from)
}

fn count(w: &World, from: usize, request: &str) -> usize {
    w.remote.log[from..]
        .iter()
        .filter(|r| *r == request)
        .count()
}

/// One step, the clock moved to the next timer and the feed waited for as
/// the client does.
fn go_on(w: &mut World, e: &mut Engine<MemStore>) {
    if step_or_wake(w, e) != StepOutcome::Worked {
        e.wait_remote(&mut w.env(), 0).expect("ok");
    }
}

fn until_sent(w: &mut World, e: &mut Engine<MemStore>, from: usize, request: &str, k: usize) {
    for _ in 0..BOUND {
        if count(w, from, request) >= k {
            return;
        }
        go_on(w, e);
    }
    panic!(
        "{request} was not sent {k} times: {:?}",
        &w.remote.log[from..]
    );
}

/// The request is refused, truly: `act` comes just before it, and `undo`
/// before the device has read the feed.
fn refused_truly(
    w: &mut World,
    e: &mut Engine<MemStore>,
    from: usize,
    request: &str,
    act: Web,
    undo: Web,
) {
    w.remote.before = Some((request.into(), act));
    e.notify(Event::WatcherOverflow);
    until_sent(w, e, from, request, 1);
    undo(&mut w.remote);
}

fn rename_other(w: &mut World, e: &mut Engine<MemStore>) {
    w.fs.rename(OTHER.0, &["new name.txt"]);
    e.notify(Event::WatcherOverflow);
}

/// Both sides at rest, alike, with the person's rename, nothing listed and
/// no listing of the mount.
fn ends_well(name: &str, w: &mut World, e: &mut Engine<MemStore>, from: usize) -> Files {
    assert_eq!(count(w, from, "tree"), 0, "{name}: listed anew");
    let pages = w.remote.whole_mount_pages;
    rename_other(w, e);
    settle(w, e);
    e.notify(Event::RemoteHint);
    settle(w, e);
    assert!(w.remote.before.is_none(), "{name}: the change never came");
    // A folder that went to another mount is listed; a mount never is.
    assert_eq!(
        w.remote.whole_mount_pages, pages,
        "{name}: the mount listed anew"
    );
    let here = w.fs.user_files();
    assert_eq!(here, w.remote.files(), "{name}");
    assert!(
        here.contains_key("new name.txt"),
        "{name}: {:?}",
        here.keys()
    );
    assert!(
        !here.contains_key("old name.txt"),
        "{name}: {:?}",
        here.keys()
    );
    let listed = e.observe().expect("ok").problems;
    assert!(listed.is_empty(), "{name}: {listed:?}");
    here
}

fn names(f: &Files) -> Vec<&str> {
    f.keys().map(String::as_str).collect()
}

fn busy(w: &mut World, request: &str) {
    w.remote.faults.push_back(Fault::RefuseRequest(
        request.into(),
        503,
        "unavailable".into(),
    ));
}

/// The wanted name is taken, free, and taken again by another file, which
/// the feed tells before the second refusal or after it.
#[test]
fn a_name_taken_twice_keeps_the_bases() {
    for heard in [true, false] {
        let (mut w, mut e, from) = start(1600);
        w.fs.rename(F.0, &["d", "g.txt"]);
        let x: Web = |r| r.client_write(&["d", "g.txt"], b"x");
        let y: Web = |r| r.client_write(&["d", "g.txt"], b"y");
        refused_truly(&mut w, &mut e, from, "move", x, |r| {
            r.client_delete(&["d", "g.txt"]);
        });
        if heard {
            busy(&mut w, "move");
            until_sent(&mut w, &mut e, from, "move", 2);
            y(&mut w.remote);
            e.notify(Event::RemoteHint);
        } else {
            w.remote.before = Some(("move".into(), y));
        }
        let end = ends_well("name", &mut w, &mut e, from);
        for b in [&b"c1"[..], b"y"] {
            assert!(end.values().any(|v| v == b), "heard {heard}: {end:?}");
        }
    }
}

/// The same for a new file, small, and large with its name taken before the
/// finish.
#[test]
fn a_new_file_whose_name_is_taken_twice_goes_up() {
    for large in [false, true] {
        let (mut w, mut e, from) = start(1601);
        let body = vec![b'x'; if large { 5_000 } else { 5 }];
        w.fs.write(&["d", "n.txt"], &body);
        let first = if large { "upload_start" } else { "create_file" };
        let x: Web = |r| r.client_write(&["d", "n.txt"], b"x");
        refused_truly(&mut w, &mut e, from, first, x, |r| {
            r.client_delete(&["d", "n.txt"]);
        });
        busy(&mut w, if large { "upload_finish" } else { first });
        until_sent(&mut w, &mut e, from, first, 2);
        w.remote.client_write(&["d", "n.txt"], b"y");
        e.notify(Event::RemoteHint);
        let end = ends_well("new", &mut w, &mut e, from);
        for b in [&body[..], b"y"] {
            assert!(end.values().any(|v| v == b), "large {large}: {end:?}");
        }
    }
}

/// The item was moved into a share, whose storage counts lower: a number of
/// one storage says nothing of another's.
#[test]
fn an_item_moved_into_a_share_with_lower_numbers_keeps_the_bases() {
    let (mut w, mut e, _) = start(1602);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a");
    for i in 0..30u8 {
        w.remote.client_write(&["busy.txt"], &[i]);
    }
    w.remote.client_write(F.0, b"c1b");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(F.0, &["d", "g.txt"]);
    let x: Web = |r| r.client_write(&["d", "g.txt"], b"x");
    refused_truly(&mut w, &mut e, from, "move", x, |r| {
        r.client_delete(&["d", "g.txt"]);
    });
    w.remote.before = Some(("move".into(), |r| {
        r.client_move(F.0, &["Team", "f.txt"]);
    }));
    until_sent(&mut w, &mut e, from, "move", 2);
    let end = ends_well("share", &mut w, &mut e, from);
    assert!(end.values().any(|v| v == b"c1b"), "{end:?}");
}

/// A share comes to the wanted name between two tries.
#[test]
fn a_share_placed_at_the_wanted_name_keeps_the_bases() {
    let (mut w, mut e, from) = start(1603);
    w.fs.rename(F.0, &["Team"]);
    let x: Web = |r| r.client_write(&["Team"], b"x");
    refused_truly(&mut w, &mut e, from, "move", x, |r| {
        r.client_delete(&["Team"]);
    });
    w.remote.before = Some(("move".into(), |r| {
        r.add_mount("team:1", "share", "team:1", "Team", "ada");
    }));
    until_sent(&mut w, &mut e, from, "move", 2);
    rename_other(&mut w, &mut e);
    settle(&mut w, &mut e);
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    // The share itself is listed for the first time; home is not.
    let here = w.fs.user_files();
    assert!(here.contains_key("new name.txt"), "{:?}", names(&here));
    assert!(!here.contains_key("old name.txt"), "{:?}", names(&here));
    assert!(here.values().any(|v| v == F.1), "{here:?}");
    // The person's file stands where the share is to come, and waits.
    let listed = e.observe().expect("ok").problems;
    assert!(here == w.remote.files() || !listed.is_empty(), "{here:?}");
}

/// A folder moved below one that was moved into it, twice.
#[test]
fn a_folder_moved_into_itself_twice_keeps_the_bases() {
    let (mut w, mut e, _) = start(1604);
    w.remote.client_write(&["a", "1.txt"], b"1");
    w.remote.client_write(&["b", "c", "2.txt"], b"2");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.fs.rename(&["a"], &["b", "c", "a"]);
    let into: Web = |r| r.client_move(&["b"], &["a", "b"]);
    refused_truly(&mut w, &mut e, from, "move", into, |r| {
        r.client_move(&["a", "b"], &["b"]);
    });
    w.remote.before = Some(("move".into(), into));
    until_sent(&mut w, &mut e, from, "move", 2);
    let end = ends_well("into itself", &mut w, &mut e, from);
    for b in [&b"1"[..], b"2"] {
        assert!(end.values().any(|v| v == b), "{end:?}");
    }
}

/// The item itself is saved elsewhere with the same content between two
/// tries of its move, and the feed tells.
#[test]
fn an_item_saved_again_between_two_tries_is_moved() {
    let (mut w, mut e, from) = start(1605);
    w.fs.rename(F.0, &["d", "g.txt"]);
    let x: Web = |r| r.client_write(&["d", "g.txt"], b"x");
    refused_truly(&mut w, &mut e, from, "move", x, |r| {
        r.client_delete(&["d", "g.txt"]);
    });
    busy(&mut w, "move");
    until_sent(&mut w, &mut e, from, "move", 2);
    w.remote.client_write(F.0, F.1);
    e.notify(Event::RemoteHint);
    let end = ends_well("saved", &mut w, &mut e, from);
    assert_eq!(names(&end), ["d/g.txt", "new name.txt"]);
}

fn entry(id: RemoteId, parent: Option<RemoteId>, name: String, k: u64) -> Entry {
    Entry {
        id,
        parent,
        name,
        kind: Kind::File,
        size: Some(2),
        mtime_us: 1,
        etag: Some(Etag(format!("x{k}"))),
        hash: None,
        exec: false,
        perms: None,
        crypt: None,
        seq: 1_000 + k,
        list: false,
    }
}

/// A request refused every time, with nothing said or because the item was
/// saved again just before, truly each time: a few tries, then one in two
/// minutes. The rest of the mount goes on, the item is listed, and once the
/// refusals end it goes through by itself.
#[test]
fn a_request_refused_every_time_is_tried_now_and_then() {
    let acts: [Act; 5] = [
        ("read", |w| w.remote.client_write(F.0, b"c2")),
        ("replace_content", |w| w.fs.write(F.0, b"edited")),
        ("move", |w| w.fs.rename(F.0, &["d", "g.txt"])),
        ("delete_file", |w| w.fs.remove(F.0)),
        ("create_file", |w| w.fs.write(&["d", "n.txt"], b"new")),
    ];
    let mut wrong = Vec::new();
    for (request, act) in acts {
        for (what, status, code) in [
            ("412", 412, "precondition"),
            ("409", 409, "exists"),
            ("saved again", 0, ""),
        ] {
            if status == 0 && request == "create_file" {
                continue;
            }
            let (mut w, mut e, from) = start(1606);
            let at = format!("{request}, {what}");
            act(&mut w);
            if request != "move" {
                rename_other(&mut w, &mut e);
            }
            e.notify(Event::WatcherOverflow);
            e.notify(Event::RemoteHint);
            let began = w.clock.now_ns();
            let mut steps = 0;
            while w.clock.now_ns() - began < 1_200_000_000_000 && steps < 20_000 {
                steps += 1;
                if status == 0 {
                    w.remote.before = Some((request.into(), |r| {
                        let body = r.files()["d/f.txt"].clone();
                        r.client_write(F.0, &body);
                    }));
                } else if w.remote.faults.is_empty() {
                    w.remote.faults.push_back(Fault::RefuseRequest(
                        request.into(),
                        status,
                        code.into(),
                    ));
                }
                let sent = w.remote.log.len();
                go_on(&mut w, &mut e);
                let asked = i64::try_from(w.remote.log.len() - sent).expect("few");
                w.clock.advance(50_000_000 * asked);
            }
            // Twenty minutes: five tries and ten.
            let n = count(&w, from, request);
            if !(5..=16).contains(&n) {
                wrong.push(format!("{at}: sent {n} times in {steps} steps"));
            }
            if count(&w, from, "tree") > 0 {
                wrong.push(format!("{at}: the mount listed anew"));
            }
            if request != "move" && !w.remote.files().contains_key("new name.txt") {
                wrong.push(format!("{at}: the rest of the mount waits"));
            }
            let listed = e.observe().expect("ok").problems;
            if !listed.iter().any(|p| p.kind == ProblemKind::Refused) {
                wrong.push(format!("{at}: not listed: {listed:?}"));
            }
            w.remote.faults.clear();
            w.remote.before = None;
            settle(&mut w, &mut e);
            if w.fs.user_files() != w.remote.files() {
                wrong.push(format!("{at}: not the same at the end"));
            }
            if !e.observe().expect("ok").problems.is_empty() {
                wrong.push(format!("{at}: still listed"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Four refusals in a row, each of them true, are no reason to list an
/// item or to have it wait.
#[test]
fn four_refusals_in_a_row_list_nothing() {
    let (mut w, mut e, from) = start(1614);
    for _ in 0..4 {
        w.remote.faults.push_back(Fault::RefuseRequest(
            "move".into(),
            412,
            "precondition".into(),
        ));
    }
    let began = w.clock.now_ns();
    w.fs.rename(F.0, &["d", "g.txt"]);
    e.notify(Event::WatcherOverflow);
    while !w.remote.files().contains_key("d/g.txt") {
        go_on(&mut w, &mut e);
        let listed = e.observe().expect("ok").problems;
        assert!(listed.is_empty(), "{listed:?}");
    }
    assert!(w.clock.now_ns() - began < 60_000_000_000, "it waited");
    assert_eq!(count(&w, from, "move"), 5);
}

/// An item that waits is not tried for everything that has it planned
/// again: its file saved with the same content, or changed on Hearth once
/// more while its download is refused.
#[test]
fn what_marks_a_waiting_item_does_not_send_it() {
    for request in ["move", "read"] {
        let (mut w, mut e, _) = start(1615);
        let refuse = |w: &mut World| {
            if w.remote.faults.is_empty() {
                w.remote.faults.push_back(Fault::RefuseRequest(
                    request.into(),
                    412,
                    "precondition".into(),
                ));
            }
        };
        if request == "move" {
            w.fs.rename(F.0, &["d", "g.txt"]);
        } else {
            w.remote.client_write(F.0, b"web");
        }
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        while e.observe().expect("ok").problems.is_empty() {
            refuse(&mut w);
            go_on(&mut w, &mut e);
        }
        let (from, began) = (w.remote.log.len(), w.clock.now_ns());
        let mut marks = 0u32;
        while w.clock.now_ns() - began < 600_000_000_000 {
            marks += 1;
            if request == "move" {
                w.fs.write(&["d", "g.txt"], F.1);
                e.notify(Event::WatcherOverflow);
            } else {
                w.remote
                    .client_write(F.0, format!("web {marks}").as_bytes());
                e.notify(Event::RemoteHint);
            }
            for _ in 0..12 {
                refuse(&mut w);
                if e.step(&mut w.env()).expect("ok") != StepOutcome::Worked {
                    e.wait_remote(&mut w.env(), 0).expect("ok");
                }
            }
            w.clock.advance(10_000_000_000);
        }
        let n = count(&w, from, request);
        assert!((3..=6).contains(&n), "{request}: {n} in ten minutes");
        w.remote.faults.clear();
        settle(&mut w, &mut e);
        assert_eq!(w.fs.user_files(), w.remote.files(), "{request}");
        let listed = e.observe().expect("ok").problems;
        assert!(listed.is_empty(), "{request}: {listed:?}");
    }
}

/// Many items refused for good: twenty of them are tried in one period.
#[test]
fn of_many_refused_items_twenty_are_tried_at_a_time() {
    let (mut w, mut e, _) = start(1607);
    for i in 0..50 {
        w.fs.write(&["d", &format!("n{i}.txt")], format!("new {i}").as_bytes());
    }
    e.notify(Event::WatcherOverflow);
    let refuse = |w: &mut World| {
        while w.remote.faults.len() < 60 {
            w.remote.faults.push_back(Fault::RefuseRequest(
                "create_file".into(),
                412,
                "precondition".into(),
            ));
        }
    };
    while e.observe().expect("ok").problems.len() < 50 {
        refuse(&mut w);
        go_on(&mut w, &mut e);
    }
    let from = w.remote.log.len();
    let began = w.clock.now_ns();
    for _ in 0..BOUND {
        if w.clock.now_ns() - began > 590_000_000_000 {
            break;
        }
        refuse(&mut w);
        go_on(&mut w, &mut e);
    }
    let n = count(&w, from, "create_file");
    assert!((60..=100).contains(&n), "{n} in ten minutes");
}

/// A refusal carries the item's entry from a share that counts higher, in a
/// folder the device does not know, or in its own folder, held in home and
/// moved into the share; then it is moved back, and home counts lower. That
/// is no entry older than it is held.
#[test]
fn a_number_of_another_storage_in_a_refusal_is_not_held() {
    for (restarted, folder) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut w, mut e, _) = start(1612);
        w.remote
            .add_mount("team:1", "share", "team:1", "Team", "ada");
        for i in 0..60u8 {
            w.remote.client_write(&["Team", "busy.txt"], &[i]);
        }
        e.notify(Event::RemoteHint);
        settle(&mut w, &mut e);
        let from = w.remote.log.len();
        let there: fn(&mut FakeRemote) = if folder {
            |r| {
                r.client_move(&["d"], &["Team", "d"]);
                r.client_write(&["Team", "d", "f.txt"], b"web");
            }
        } else {
            |r| {
                r.client_mkdir(&["Team", "q"]);
                r.client_move(F.0, &["Team", "q", "f.txt"]);
                r.client_write(&["Team", "q", "f.txt"], b"web");
            }
        };
        w.remote.before = Some(("replace_content".into(), there));
        w.fs.write(F.0, b"mine");
        e.notify(Event::WatcherOverflow);
        until_sent(&mut w, &mut e, from, "replace_content", 1);
        if folder {
            w.remote.client_move(&["Team", "d"], &["d"]);
        } else {
            w.remote.client_move(&["Team", "q", "f.txt"], F.0);
        }
        e.notify(Event::RemoteHint);
        if restarted {
            e = restart(e);
        }
        let end = ends_well("share", &mut w, &mut e, from);
        for b in [&b"mine"[..], b"web"] {
            assert!(end.values().any(|v| v == b), "{restarted}: {end:?}");
        }
    }
}

/// Hearth was restored from a backup in the same epoch and has counted past
/// the device's cursor: an entry read by its id is older than it is held,
/// and still so after the mounts and the feed were read. The mount is
/// resynced without its bases, and nothing is lost.
#[test]
fn an_entry_read_older_than_it_is_held_has_the_mount_resynced() {
    for restarted in [false, true] {
        let (mut w, mut e, from) = start(1608);
        w.remote.numbered(F.0, 1);
        refuse_the_move(&mut w, &mut e, from);
        if restarted {
            e = restart(e);
        }
        settle(&mut w, &mut e);
        assert!(count(&w, from, "tree") > 0, "{:?}", &w.remote.log[from..]);
        assert!(count(&w, from, "entry") >= 2, "believed at once");
        // Between the two reads the mounts are asked for: one that came to
        // another storage has other numbers.
        let log = &w.remote.log[from..];
        let read = log.iter().position(|r| r == "entry").expect("read");
        let again = log[read + 1..].iter().position(|r| r == "entry");
        let between = &log[read + 1..][..again.expect("read again")];
        assert!(between.iter().any(|r| r == "mounts"), "{log:?}");
        assert_eq!(w.fs.user_files(), w.remote.files());
        assert!(w.fs.user_files().values().any(|v| v == F.1));
        let listed = e.observe().expect("ok").problems;
        assert!(listed.is_empty(), "{listed:?}");
    }
}

fn restart(e: Engine<MemStore>) -> Engine<MemStore> {
    super::delta_review::restart(e)
}

fn refuse_the_move(w: &mut World, e: &mut Engine<MemStore>, from: usize) {
    w.remote.faults.push_back(Fault::RefuseRequest(
        "move".into(),
        412,
        "precondition".into(),
    ));
    w.fs.rename(F.0, &["d", "g.txt"]);
    e.notify(Event::WatcherOverflow);
    until_sent(w, e, from, "move", 1);
}

/// Older once, and not when it is read again: nothing is believed.
#[test]
fn an_entry_read_older_once_keeps_the_bases() {
    let (mut w, mut e, from) = start(1609);
    let id = w.remote.id_at(F.0).expect("there");
    let node = e.store().node_by_remote(&id).expect("ok").expect("held");
    let held = e.store().node(node).expect("ok").and_then(|r| r.remote);
    w.remote.numbered(F.0, 1);
    refuse_the_move(&mut w, &mut e, from);
    until_sent(&mut w, &mut e, from, "entry", 1);
    w.remote.numbered(F.0, held.expect("held").seq);
    let end = ends_well("once", &mut w, &mut e, from);
    assert_eq!(names(&end), ["d/g.txt", "new name.txt"]);
}

/// Older once, and the person renames the item again before the second
/// read: the other request waits for that read as well.
#[test]
fn an_entry_read_older_holds_every_request_of_the_item() {
    let (mut w, mut e, from) = start(1613);
    w.remote.numbered(F.0, 1);
    refuse_the_move(&mut w, &mut e, from);
    until_sent(&mut w, &mut e, from, "entry", 1);
    w.fs.rename(&["d", "g.txt"], &["d", "h.txt"]);
    e.notify(Event::WatcherOverflow);
    let read = w.remote.log.len();
    until_sent(&mut w, &mut e, read, "entry", 1);
    assert_eq!(count(&w, read, "move"), 0, "{:?}", &w.remote.log[read..]);
}

/// Only a read by id counts: a refusal that carries an older entry does
/// not. (A first answer given again: `e150_finish_answered_again`.)
#[test]
fn an_older_entry_in_a_refusal_keeps_the_bases() {
    let (mut w, mut e, from) = start(1610);
    for _ in 0..3 {
        let mut d = Details::default();
        let id = w.remote.id_at(F.0).expect("there");
        let mut old = entry(id, w.remote.id_at(&["d"]), "f.txt".into(), 0);
        old.seq = 1;
        d.entry = Some(old);
        w.remote.faults.push_back(Fault::RefuseWith(
            "move".into(),
            412,
            "precondition".into(),
            Box::new(d),
        ));
    }
    w.fs.rename(F.0, &["d", "g.txt"]);
    e.notify(Event::WatcherOverflow);
    until_sent(&mut w, &mut e, from, "move", 3);
    let end = ends_well("refusal", &mut w, &mut e, from);
    assert_eq!(names(&end), ["d/g.txt", "new name.txt"]);
}

/// A share keeps its id and comes to another storage, which counts lower,
/// between the device's last look at the mounts and its read of the entry:
/// what was not sent in home stands.
#[test]
fn a_share_that_came_to_another_storage_keeps_the_bases_of_home() {
    let (mut w, mut e, _) = start(1611);
    w.remote
        .add_mount("team:1", "share", "team:1", "Team", "ada");
    w.remote.client_write(&["Team", "a.txt"], b"a");
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote.faults.push_back(Fault::RefuseRequest(
        "move".into(),
        412,
        "precondition".into(),
    ));
    w.fs.rename(&["Team", "a.txt"], &["Team", "b.txt"]);
    e.notify(Event::WatcherOverflow);
    until_sent(&mut w, &mut e, from, "move", 1);
    w.remote.mount_mut("team:1").storage = "other".into();
    w.remote.numbered(&["Team", "a.txt"], 1);
    rename_other(&mut w, &mut e);
    settle(&mut w, &mut e);
    let here = w.fs.user_files();
    assert!(here.contains_key("new name.txt"), "{:?}", names(&here));
    assert!(!here.contains_key("old name.txt"), "{:?}", names(&here));
    assert!(here.values().any(|v| v == b"a"), "{:?}", names(&here));
}
