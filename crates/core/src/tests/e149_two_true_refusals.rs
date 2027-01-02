//! E149, found by the end-to-end stage of kills on 2027-01-02: a file's
//! download was refused 412, rightly, and the device restarted. The file's
//! next download, of the newer version, was refused 412 as well, rightly
//! again, for the file had changed once more. The engine took the second
//! for an answer that cannot be true (6.6 rule 9) and gave up every base of
//! the mount: the moves and removals not yet sent were forgotten, and what
//! the person had renamed and deleted came back.
//!
//! In every scene here Hearth says only what is true after the first
//! refusal. So the mount is never listed again, and a rename the person
//! made meanwhile, not yet sent, stands on both sides at the end.

use super::delta_review::{restart, step_until_sent};
use super::*;
use crate::engine::{Event, StepOutcome};
use crate::names::LocalPath;
use crate::testkit::{FakeRemote, Fault};

/// The file whose unsent rename is at stake.
const OTHER: (&[&str], &[u8]) = (&["old name.txt"], b"other");

/// One request refused twice: what the person or the web does to have it
/// sent, its name, and the change on Hearth that makes the second refusal
/// true.
struct Scene {
    name: &'static str,
    request: &'static str,
    act: fn(&mut World),
    change: fn(&mut FakeRemote),
}

/// Another client saves the file again with the same content: a new etag
/// and number, and nothing to decide anew.
fn saved_again(r: &mut FakeRemote) {
    let body = r.files()["d/f.txt"].clone();
    r.client_write(&["d", "f.txt"], &body);
}

const SCENES: [Scene; 14] = [
    Scene {
        name: "a download, the file changed",
        request: "read",
        act: |w| w.remote.client_write(&["d", "f.txt"], b"c2"),
        change: |r| r.client_write(&["d", "f.txt"], b"c3"),
    },
    Scene {
        name: "a download, the file renamed",
        request: "read",
        act: |w| w.remote.client_write(&["d", "f.txt"], b"c2"),
        change: |r| r.client_move(&["d", "f.txt"], &["d", "g.txt"]),
    },
    Scene {
        name: "a download, the file gone",
        request: "read",
        act: |w| w.remote.client_write(&["d", "f.txt"], b"c2"),
        change: |r| r.client_delete(&["d", "f.txt"]),
    },
    Scene {
        name: "a replace, the file saved again",
        request: "replace_content",
        act: |w| w.fs.write(&["d", "f.txt"], b"edited"),
        change: saved_again,
    },
    Scene {
        name: "a replace, the file changed",
        request: "replace_content",
        act: |w| w.fs.write(&["d", "f.txt"], b"edited"),
        change: |r| r.client_write(&["d", "f.txt"], b"c3"),
    },
    Scene {
        name: "a replace, the file gone",
        request: "replace_content",
        act: |w| w.fs.write(&["d", "f.txt"], b"edited"),
        change: |r| r.client_delete(&["d", "f.txt"]),
    },
    Scene {
        name: "a large replace at its start",
        request: "upload_start",
        act: |w| w.fs.write(&["d", "f.txt"], &[b'x'; 5_000]),
        change: saved_again,
    },
    Scene {
        name: "a large replace at its finish",
        request: "upload_finish",
        act: |w| w.fs.write(&["d", "f.txt"], &[b'x'; 5_000]),
        change: saved_again,
    },
    Scene {
        name: "a move, the file saved again",
        request: "move",
        act: |w| w.fs.rename(&["d", "f.txt"], &["d", "g.txt"]),
        change: saved_again,
    },
    Scene {
        name: "a move, its new name taken",
        request: "move",
        act: |w| w.fs.rename(&["d", "f.txt"], &["d", "g.txt"]),
        change: |r| r.client_write(&["d", "g.txt"], b"another"),
    },
    Scene {
        name: "a folder's move, the folder changed",
        request: "move",
        act: |w| w.fs.rename(&["d"], &["e"]),
        change: |r| r.client_change_folder(&["d"]),
    },
    Scene {
        name: "a removal, the file saved again",
        request: "delete_file",
        act: |w| w.fs.remove(&["d", "f.txt"]),
        change: saved_again,
    },
    Scene {
        name: "a folder's removal, a file put in it",
        request: "delete_folder",
        act: |w| {
            w.fs.remove(&["d", "f.txt"]);
            w.fs.remove(&["d"]);
        },
        change: |r| r.client_write(&["d", "new.txt"], b"new"),
    },
    Scene {
        name: "a new file, its name taken",
        request: "create_file",
        act: |w| w.fs.write(&["d", "n.txt"], b"new here"),
        change: |r| r.client_write(&["d", "n.txt"], b"new there"),
    },
];

/// The engine over `store`, sending a file over 1,000 bytes in parts.
fn engine(store: MemStore) -> Engine<MemStore> {
    let mut cfg = World::config(VolumeRules::LINUX);
    cfg.small_file_max = 1_000;
    Engine::new(store, cfg).expect("ok")
}

/// Steps until the request was sent `k` times since `from`; false when it
/// was not.
fn sent(w: &mut World, e: &mut Engine<MemStore>, from: usize, request: &str, k: usize) -> bool {
    for _ in 0..BOUND / 10 {
        if w.remote.log[from..]
            .iter()
            .filter(|r| *r == request)
            .count()
            >= k
        {
            return true;
        }
        if step_or_wake(w, e) != StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
    false
}

/// Plays one scene; what is wrong at its end.
fn play(s: &Scene, seed: u64, restarted: bool) -> Vec<String> {
    let (mut w, mut e) = synced(seed, VolumeRules::LINUX, &[(&["d", "f.txt"], b"c1"), OTHER]);
    e = engine(e.into_store());
    settle(&mut w, &mut e);
    let from = w.remote.log.len();
    w.remote.faults.push_back(Fault::RefuseRequest(
        s.request.into(),
        412,
        "precondition".into(),
    ));
    (s.act)(&mut w);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    if !sent(&mut w, &mut e, from, s.request, 1) {
        return vec!["not sent once".into()];
    }
    if restarted {
        e = engine(e.into_store());
    }
    w.remote.before = Some((s.request.into(), s.change));
    if !sent(&mut w, &mut e, from, s.request, 2) {
        return vec![format!("not sent twice: {:?}", &w.remote.log[from..])];
    }
    w.fs.rename(OTHER.0, &["new name.txt"]);
    e.notify(Event::WatcherOverflow);
    settle(&mut w, &mut e);
    // A change made between a read of the feed and the request is told by
    // the feed at the latest.
    e.notify(Event::RemoteHint);
    settle(&mut w, &mut e);
    let mut wrong = Vec::new();
    if w.remote.before.is_some() {
        wrong.push("the change was never made".into());
    }
    if w.remote.log[from..].iter().any(|r| r == "tree") {
        wrong.push("the mount was listed again".into());
    }
    let here = w.fs.user_files();
    let there = w.remote.files();
    if here != there {
        wrong.push(format!("not the same: {here:?} and {there:?}"));
    }
    if here.contains_key("old name.txt") || !here.contains_key("new name.txt") {
        wrong.push(format!("the rename was undone: {:?}", here.keys()));
    }
    let listed = e.observe().expect("observable").problems;
    if !listed.is_empty() {
        wrong.push(format!("listed: {listed:?}"));
    }
    // A creation has no entry to read: the feed round is what its repeat
    // waits for, which the watch does not count.
    if s.request != "create_file" && !w.remote.repeated.is_empty() {
        wrong.push(format!("sent again with no news: {:?}", w.remote.repeated));
    }
    wrong
}

/// Every conditioned request, the device restarted between the two
/// refusals or not.
#[test]
fn two_true_refusals_of_one_item_keep_the_bases() {
    let mut wrong = Vec::new();
    for (i, s) in SCENES.iter().enumerate() {
        for restarted in [false, true] {
            // A folder's removal is refused for what is below it, which its
            // entry does not show: only the feed tells. A true first
            // refusal moves the cursor its condition names, so the second
            // is of another request, unless a start forgot the first.
            if s.request == "delete_folder" && !restarted {
                continue;
            }
            let seed = 1490 + i as u64;
            for w in play(s, seed, restarted) {
                wrong.push(format!("{}, restarted {restarted}: {w}", s.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The failure as it was found, each refusal Hearth's own: the web saves
/// the file before each of two downloads, with a restart between.
#[test]
fn two_saves_and_a_restart_bring_no_old_name_back() {
    let (mut w, mut e) = synced(1489, VolumeRules::LINUX, &[(&["d", "f.txt"], b"c1"), OTHER]);
    let from = w.remote.log.len();
    w.remote.client_write(&["d", "f.txt"], b"c2");
    w.remote.before = Some(("read".into(), |r| r.client_write(&["d", "f.txt"], b"c3")));
    e.notify(Event::RemoteHint);
    step_until_sent(&mut w, &mut e, from, "read", 1);
    let mut e = restart(e);
    w.remote.before = Some(("read".into(), |r| r.client_write(&["d", "f.txt"], b"c4")));
    step_until_sent(&mut w, &mut e, from, "read", 2);
    w.fs.rename(OTHER.0, &["new name.txt"]);
    w.fs.write(&["d", "mine.txt"], b"mine");
    e.notify(Event::FolderChanged(LocalPath::root()));
    e.notify(Event::FolderChanged(LocalPath::from_strs(&["d"])));
    settle(&mut w, &mut e);
    assert!(w.remote.before.is_none());
    assert!(!w.remote.log[from..].iter().any(|r| r == "tree"));
    assert_converged(&w, &e);
    let names: Vec<String> = w.fs.user_files().into_keys().collect();
    assert_eq!(names, ["d/f.txt", "d/mine.txt", "new name.txt"]);
    assert_eq!(w.fs.user_files()["d/f.txt"], b"c4");
}
