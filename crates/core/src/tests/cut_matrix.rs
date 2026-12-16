//! Every act of the engine's own on the disk, cut at every call
//! (docs/plans/engine-reliable.md, piece 2).
//!
//! The engine follows a change of Hearth's by acting on the disk: a
//! rename, a folder made or removed, a file taken away, a download put
//! in place. Each act is several calls of the disk and one record, and
//! any call may fail, or the engine may stop right after it. A fault at
//! one such point used to be found only when a random seed happened to
//! land on it (E90 was found at seed 93806). Here each point is visited
//! on purpose.
//!
//! For every scene, on every kind of volume: the scene is run once
//! uncut, which says how many calls of the disk it takes and how it
//! ends. Then it is run again once for every one of those calls, with
//! that call failing, with the same engine going on (the watcher
//! telling of what the engine itself did, or telling nothing before the
//! failed step is tried again) and with a new engine started on the
//! store. A second test stops the engine inside a step instead:
//! for every write to its store that the uncut run made, the scene is
//! run with that write failing (the step ends there, whatever it had
//! already done on the disk, and its record is lost), and a new engine
//! is started on the store, once as after a process killed and once as
//! after a power cut. Every such run must end as the uncut run ended:
//!
//! - Hearth holds the same files and folders and the device the same
//!   files and folders (an empty folder is compared too);
//! - nothing is listed that the uncut run did not list;
//! - the store records the same conflicts (I9: one for each losing
//!   version, with the copy where it is and its content) and the same
//!   files kept in `recovered/`;
//! - no request that removes or moves anything on Hearth, and no folder
//!   made there, that the uncut run did not send: an act of the engine's
//!   own is never read as the person's (the journal is its witness).
//!
//! What a power cut is here, exactly. On the disk (`FakeFs::power_cut`):
//! every rename, exchange, removal and folder made whose folders were
//! not flushed is undone, all of them together; and every file the
//! engine wrote and did not flush has the content of its last flush
//! again (empty, for one made since). In the store: once for every
//! number of its batches not yet durable that may survive, the oldest
//! first (none, one, ... all). Not modelled: some of the pending changes
//! of names undone and others not; a file keeping a part of what was
//! written since its flush; a torn batch (the store's own tests hold
//! that a batch is whole or absent).
//!
//! The volumes are the ones whose answers differ for these acts: with
//! birth times and without (freed numbers handed out again on both, as
//! ext4 and NFS do), and the two that take names as one regardless of
//! case.

use super::*;
use crate::engine::Event;
use crate::testkit::{Settled, run_to_idle};
use crate::tree::ProblemKind;

/// A kind of volume a scene runs on.
#[derive(Clone, Copy, Debug)]
struct Volume {
    /// What it stands for, for a failure's text.
    name: &'static str,
    /// How it compares names.
    rules: VolumeRules,
    /// Whether it keeps birth times.
    birth_times: bool,
}

/// The volumes of the matrix.
const VOLUMES: [Volume; 4] = [
    Volume {
        name: "ext4",
        rules: VolumeRules::LINUX,
        birth_times: true,
    },
    Volume {
        name: "nfs (no birth times)",
        rules: VolumeRules::LINUX,
        birth_times: false,
    },
    Volume {
        name: "apfs",
        rules: VolumeRules::MACOS,
        birth_times: true,
    },
    Volume {
        name: "ntfs",
        rules: VolumeRules::WINDOWS,
        birth_times: true,
    },
];

/// One change of Hearth's that the engine follows on the disk, alone or
/// beside a change of the person's.
struct Scene {
    /// What it is, for a failure's text.
    name: &'static str,
    /// The change, made after the first sync.
    change: fn(&mut World),
    /// What comes before the change, with the engine going: a step of
    /// the person's that the engine has taken into its journal and not
    /// yet sent when the change is made.
    before: Option<fn(&mut World, &mut Engine<MemStore>)>,
    /// Whether the scene ends with a folder of the person's held out of
    /// sync (listed), so that the disk and Hearth differ at rest as they
    /// should. The ends are compared all the same.
    ends_held: bool,
}

/// The person moves `full/a.txt` into the share `team`, and the engine
/// runs until that move is in its journal, not yet sent.
fn a_move_into_the_share_journalled(w: &mut World, e: &mut Engine<MemStore>) {
    use crate::store::Store;
    w.fs.rename(&["full", "a.txt"], &["team", "a.txt"]);
    e.notify(Event::WatcherOverflow);
    let mut steps = 0;
    while !e
        .store()
        .ops()
        .expect("readable")
        .iter()
        .any(|o| o.kind == crate::tree::OpKind::MoveRemote)
    {
        steps += 1;
        assert!(steps < BOUND, "the move was never planned");
        if step_or_wake(w, e) != crate::engine::StepOutcome::Worked {
            e.wait_remote(&mut w.env(), 0).expect("ok");
        }
    }
}

/// The scenes: one for every way the engine changes the disk.
const SCENES: [Scene; 19] = [
    Scene {
        name: "an empty folder moved into a share",
        change: |w| w.remote.client_move(&["empty"], &["team", "sub", "moved"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a full folder moved into a share",
        change: |w| w.remote.client_move(&["full"], &["team", "sub", "moved"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "an empty folder moved inside home",
        change: |w| w.remote.client_move(&["empty"], &["other", "moved"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a full folder renamed",
        change: |w| w.remote.client_move(&["full"], &["renamed"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a file moved to another folder",
        change: |w| {
            w.remote
                .client_move(&["full", "a.txt"], &["other", "a2.txt"]);
        },
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a folder renamed by case alone",
        change: |w| w.remote.client_move(&["full"], &["FULL"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a file renamed by case alone",
        change: |w| w.remote.client_move(&["full", "a.txt"], &["full", "A.txt"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a folder made, with a file in it",
        change: |w| w.remote.client_write(&["new", "n.txt"], b"new file"),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a file replaced",
        change: |w| {
            w.remote
                .client_write(&["full", "a.txt"], b"a, second version");
        },
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a file deleted",
        change: |w| w.remote.client_delete(&["full", "a.txt"]),
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a folder deleted with what it holds",
        change: |w| w.remote.client_delete(&["full"]),
        before: None,
        ends_held: false,
    },
    // The scenes below have the person's change beside Hearth's: the
    // person's item steps aside as a conflict copy, or is looked at under
    // a temporary name before anything replaces or removes it (R24).
    Scene {
        name: "a file edited on both sides",
        change: |w| {
            w.fs.write(&["full", "a.txt"], b"a, the person's version");
            w.remote
                .client_write(&["full", "a.txt"], b"a, second version");
        },
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a file edited here and deleted on Hearth",
        change: |w| {
            w.fs.write(&["full", "a.txt"], b"a, the person's version");
            w.remote.client_delete(&["full", "a.txt"]);
        },
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a file made here where Hearth makes a folder",
        change: |w| {
            w.fs.write(&["clash"], b"the person's file");
            w.remote
                .client_write(&["clash", "in.txt"], b"in the folder");
        },
        before: None,
        ends_held: false,
    },
    Scene {
        name: "a folder made here where Hearth makes a file",
        change: |w| {
            w.fs.write(&["clash", "mine.txt"], b"the person's file");
            w.remote.client_write(&["clash"], b"Hearth's file");
        },
        before: None,
        ends_held: false,
    },
    // E95, the lead's ruling of 2026-12-15: Hearth's edited file steps
    // aside on Hearth for the person's folder (the scene of its review,
    // which found two faults only by adding it). Hearth's edit has a
    // real modification time, as every file of Hearth's has: the copy's
    // name is dated by it (R11), so a run that makes the copy an hour
    // later names it as the uncut run does.
    Scene {
        name: "a folder put in place of a file Hearth edited",
        change: |w| {
            use crate::env::Clock;
            let saved_us = w.clock.now_ns() / 1000;
            w.remote
                .client_write_at(&["full", "a.txt"], b"a, edited on Hearth", saved_us);
            w.fs.remove(&["full", "a.txt"]);
            w.fs.mkdir_all(&["full", "a.txt"]);
            w.fs.write(&["full", "a.txt", "in.txt"], b"in the person's folder");
        },
        before: None,
        ends_held: false,
    },
    // A folder that steps aside on the disk, and an empty one: after a
    // cut between its rename and its record, a volume without birth
    // times cannot prove it is the folder the tree knows, and only the
    // operation's row says so, to the read (`moved_here_by_the_journal`)
    // and to a start (`start_recover`, `begun_on_disk`).
    // (The share gives no right to delete, so Hearth's file comes back
    // under its name and the person's folder steps aside: the ruling on
    // seed 21452, docs/decisions.md 2026-12-04.)
    Scene {
        name: "an empty folder put in place of a file its share will not delete",
        change: |w| {
            w.fs.remove(&["kept", "held.txt"]);
            w.fs.mkdir_all(&["kept", "held.txt"]);
        },
        before: None,
        ends_held: false,
    },
    // A move into a share in the journal, not yet sent, when the person
    // removes the share's folder and makes a folder of their own at its
    // place (theirs, E70): the journalled move must not go out, whatever
    // call fails and whether or not anything is told before the retry
    // (E102). The file put into their folder is held there with it
    // (E100); the file removed with the share's folder comes back.
    Scene {
        name: "a move into a share journalled, then the file put into the person's own folder at the share's place",
        change: |w| {
            w.fs.rename(&["team", "a.txt"], &["a.txt"]);
            w.fs.remove(&["team", "sub"]);
            w.fs.remove(&["team"]);
            w.fs.mkdir_all(&["team"]);
            w.fs.rename(&["a.txt"], &["team", "a.txt"]);
        },
        before: Some(a_move_into_the_share_journalled),
        ends_held: true,
    },
    Scene {
        name: "a move into a share journalled, then the share's folder removed with the file and the person's own made",
        change: |w| {
            w.fs.remove(&["team", "a.txt"]);
            w.fs.remove(&["team", "sub"]);
            w.fs.remove(&["team"]);
            w.fs.mkdir_all(&["team"]);
        },
        before: Some(a_move_into_the_share_journalled),
        ends_held: true,
    },
];

/// The synced start of every scene: in home an empty folder, a folder
/// with two files and another folder; a share with a folder in it; a
/// share with a file in it that the device may not delete.
fn start(seed: u64, v: Volume) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = setup(seed, v.rules);
    w.fs.reuse_freed_ids();
    w.fs.birth_times = v.birth_times;
    w.remote
        .add_mount("team:1", "share", "team:1", "team", "ada");
    w.remote.client_mkdir(&["team", "sub"]);
    // A second share, in which the device may do everything but delete.
    w.remote
        .add_mount("kept:1", "share", "kept:1", "kept", "bob");
    w.remote.mount_mut("kept:1").perms = 31 & !8;
    w.remote
        .client_write(&["kept", "held.txt"], b"held by its share");
    w.remote.client_mkdir(&["empty"]);
    w.remote.client_mkdir(&["other"]);
    w.remote
        .client_write(&["full", "a.txt"], b"a, first version");
    w.remote.client_write(&["full", "b.txt"], b"b");
    settle(&mut w, &mut e);
    assert_converged(&w, &e);
    (w, e)
}

/// The start of a scene: `start`, and what the scene has come before its
/// change.
fn prepared(seed: u64, v: Volume, scene: &Scene) -> (World, Engine<MemStore>) {
    let (mut w, mut e) = start(seed, v);
    if let Some(before) = scene.before {
        before(&mut w, &mut e);
    }
    (w, e)
}

/// How a run ended, as far as the matrix compares it.
#[derive(Debug, PartialEq, Eq)]
struct End {
    /// Hearth's files.
    hearth: BTreeMap<String, Vec<u8>>,
    /// The device's files.
    device: BTreeMap<String, Vec<u8>>,
    /// Hearth's folders, the empty ones among them.
    hearth_folders: BTreeSet<String>,
    /// The device's folders.
    device_folders: BTreeSet<String>,
    /// What is listed.
    listed: Vec<(ProblemKind, String)>,
    /// The conflicts the store records (I9: one per losing version):
    /// where the item is whose name both versions wanted, where the
    /// losing version's copy is, and its content.
    conflicts: Vec<(String, String, Option<Hash>)>,
    /// What the store records as kept in `.hearthsync/recovered/`: where
    /// it was found, and its content.
    recovered: Vec<(String, Option<Hash>)>,
    /// The requests sent since the change that remove, move or make
    /// something on Hearth.
    changes_sent: Vec<String>,
}

impl End {
    /// Where another end differs from this one, in a few words.
    fn difference(&self, got: &End) -> String {
        let mut out = Vec::new();
        if self.hearth != got.hearth {
            out.push(format!(
                "Hearth holds {:?}, not {:?}",
                got.hearth.keys().collect::<Vec<_>>(),
                self.hearth.keys().collect::<Vec<_>>()
            ));
        }
        if self.device != got.device {
            out.push(format!(
                "the device holds {:?}, not {:?}",
                got.device.keys().collect::<Vec<_>>(),
                self.device.keys().collect::<Vec<_>>()
            ));
        }
        if self.hearth_folders != got.hearth_folders {
            out.push(format!(
                "Hearth's folders are {:?}, not {:?}",
                got.hearth_folders, self.hearth_folders
            ));
        }
        if self.device_folders != got.device_folders {
            out.push(format!(
                "the device's folders are {:?}, not {:?}",
                got.device_folders, self.device_folders
            ));
        }
        if self.listed != got.listed {
            out.push(format!("listed {:?}, not {:?}", got.listed, self.listed));
        }
        if self.conflicts != got.conflicts {
            out.push(format!(
                "the conflicts recorded are {:?}, not {:?}",
                got.conflicts, self.conflicts
            ));
        }
        if self.recovered != got.recovered {
            out.push(format!(
                "recovered {:?}, not {:?}",
                got.recovered, self.recovered
            ));
        }
        if self.changes_sent != got.changes_sent {
            out.push(format!(
                "sent {:?}, not {:?}",
                got.changes_sent, self.changes_sent
            ));
        }
        out.join("; ")
    }
}

/// Reads the end of a run whose requests since the change begin at `from`.
fn end_of(w: &World, e: &Engine<MemStore>, from: usize) -> End {
    use crate::store::Store;
    let store = e.store();
    let place = |n| {
        crate::view::local_path(store, n)
            .expect("readable")
            .map_or_else(|| "(no place)".to_owned(), |p| p.display())
    };
    let mut conflicts: Vec<_> = store
        .conflicts()
        .expect("readable")
        .into_iter()
        .map(|c| (place(c.node), place(c.copy), c.hash))
        .collect();
    conflicts.sort();
    let mut recovered: Vec<_> = store
        .recovered()
        .expect("readable")
        .into_iter()
        .map(|r| (r.original.display(), r.hash))
        .collect();
    recovered.sort();
    End {
        hearth: w.remote.files(),
        device: w.fs.user_files(),
        hearth_folders: w.remote.folders(),
        device_folders: w.fs.user_folders(),
        conflicts,
        recovered,
        listed: e
            .observe()
            .expect("observable")
            .problems
            .into_iter()
            .map(|p| (p.kind, p.path))
            .collect(),
        changes_sent: w.remote.log[from..]
            .iter()
            .filter(|r| {
                r.starts_with("delete") || r.starts_with("move") || r.starts_with("make_folder")
            })
            .cloned()
            .collect(),
    }
}

/// Runs the engine until it rests. A stop for the root is answered as a
/// host answers it once the disk is well again (a failed look at the
/// root's marker or its volume stops the engine, I6): the engine is told
/// to go on.
fn rest(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..8 {
        match run_to_idle(e, w, BOUND).expect("no store failure") {
            Settled::Idle { .. } => return,
            Settled::Paused(crate::engine::PauseReason::RootUnavailable) => e.resume(),
            other => panic!("did not settle: {other:?}"),
        }
    }
    panic!("stopped for the root again and again");
}

/// Lets the engine come to rest after a fault: the step that failed is
/// tried again when its wait is over, and the watcher tells once more of
/// everything, as it does of the engine's own acts.
fn come_to_rest(w: &mut World, e: &mut Engine<MemStore>) {
    for _ in 0..3 {
        e.notify(Event::WatcherOverflow);
        e.notify(Event::RemoteHint);
        rest(w, e);
        w.clock.advance(3_600_000_000_000);
        rest(w, e);
    }
}

/// What the uncut run of a scene took and how it ended.
struct Uncut {
    /// The index of its first call of the disk.
    first: usize,
    /// The index after its last call of the disk.
    last: usize,
    /// How many rows it wrote to the store.
    writes: usize,
    /// Its end.
    end: End,
}

/// The scene uncut.
fn uncut(seed: u64, v: Volume, scene: &Scene) -> Uncut {
    let (mut w, mut e) = prepared(seed, v, scene);
    let from = w.remote.log.len();
    let written = e.store().writes_applied();
    (scene.change)(&mut w);
    // After the change: a rename of the person's is a call of the disk
    // too, and not one of the engine's to cut.
    let first = w.fs.calls.len();
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    rest(&mut w, &mut e);
    let last = w.fs.calls.len();
    let writes = usize::try_from(e.store().writes_applied() - written).expect("few writes");
    come_to_rest(&mut w, &mut e);
    if !scene.ends_held {
        assert_converged(&w, &e);
    }
    Uncut {
        first,
        last,
        writes,
        end: end_of(&w, &e, from),
    }
}

/// The scene with the engine stopped at its `at`-th write to the store
/// after the change: that write and its whole batch fail, the step ends
/// there, and a new engine is started on the store as it stands. With
/// `power`, the stop is a power cut, once for every number of the
/// store's batches not yet durable that may survive it (the oldest
/// `keep` of them, as a database's log keeps a prefix): the disk undoes
/// every change of a name whose folders were not flushed and gives every
/// file the engine wrote and did not flush the content of its last flush
/// (`FakeFs::power_cut`, which says its limits). The ends of all of
/// them; none when the run made fewer writes than that before it rested.
fn stopped(seed: u64, v: Volume, scene: &Scene, at: usize, power: bool) -> Option<Vec<End>> {
    let mut ends = Vec::new();
    let mut keep = 0;
    loop {
        let (end, pending) = stopped_keeping(seed, v, scene, at, power.then_some(keep))?;
        ends.push(end);
        keep += 1;
        if !power || keep > pending {
            return Some(ends);
        }
    }
}

/// One stop (`stopped`): with `keep`, a power cut after which that many
/// of the store's pending batches survive. With the end, how many
/// batches were pending at the stop.
fn stopped_keeping(
    seed: u64,
    v: Volume,
    scene: &Scene,
    at: usize,
    keep: Option<usize>,
) -> Option<(End, usize)> {
    use crate::store::Store;
    let (mut w, mut e) = prepared(seed, v, scene);
    let from = w.remote.log.len();
    (scene.change)(&mut w);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    e.store_mut().fail_writes_after(Some(at));
    if run_to_idle(&mut e, &mut w, BOUND).is_ok() {
        return None;
    }
    let mut store = e.into_store();
    store.fail_writes_after(None);
    let pending = store.unsynced_batches();
    if let Some(keep) = keep {
        w.fs.power_cut();
        store.lose_unsynced(keep);
    }
    let mut e = Engine::new(store, World::config(v.rules)).expect("valid settings");
    come_to_rest(&mut w, &mut e);
    if !scene.ends_held {
        assert_converged(&w, &e);
    }
    Some((end_of(&w, &e, from), pending))
}

/// What follows a failed call of the disk.
#[derive(Clone, Copy, Debug)]
enum AfterCut {
    /// The same engine goes on, the watcher telling of everything.
    News,
    /// A new engine is started on the store.
    Start,
    /// The same engine goes on and nothing is told before the failed
    /// step is tried again: the watcher lost the engine's own act, or
    /// tells it late (the review of E90, finding 1).
    NoNews,
}

/// The scene with the disk's call `at` failing, then going on as `after`
/// says.
fn cut(seed: u64, v: Volume, scene: &Scene, at: usize, after: AfterCut) -> End {
    let (mut w, mut e) = prepared(seed, v, scene);
    let from = w.remote.log.len();
    (scene.change)(&mut w);
    e.notify(Event::WatcherOverflow);
    e.notify(Event::RemoteHint);
    w.fs.fail_at = Some((at, crate::fs::FsError::Io("cut".into())));
    for _ in 0..BOUND {
        if w.fs.fail_at.is_none() {
            break;
        }
        let _ = step_or_wake(&mut w, &mut e);
    }
    assert!(w.fs.fail_at.is_none(), "the cut at call {at} was met");
    let mut e = match after {
        AfterCut::Start => {
            Engine::new(e.into_store(), World::config(v.rules)).expect("valid settings")
        }
        AfterCut::News => e,
        AfterCut::NoNews => {
            // The step's own retry comes before any read.
            let mut e = e;
            rest(&mut w, &mut e);
            w.clock.advance(3_600_000_000_000);
            rest(&mut w, &mut e);
            e
        }
    };
    come_to_rest(&mut w, &mut e);
    if !scene.ends_held {
        assert_converged(&w, &e);
    }
    end_of(&w, &e, from)
}

/// Whether a scene is not run on a volume. The scenes that end with the
/// person's own folder held at a share's place need the volume to tell
/// that folder from the share's: without birth times a folder made
/// again at the place under the same number is taken for the share's
/// (the limit docs/core-design.md states for such volumes), the scene
/// then ends another way, and the order of two requests in it differs
/// from run to run.
fn skipped(scene: &Scene, v: Volume) -> bool {
    scene.ends_held && !v.birth_times
}

/// The seed of a scene on a volume: every pair has its own.
fn seed_of(scene: usize, volume: usize) -> u64 {
    70_000 + 100 * u64::try_from(scene).expect("small") + u64::try_from(volume).expect("small")
}

/// Fails when any run differed, with every difference in the text.
fn assert_none_wrong(wrong: &[String], runs: usize) {
    assert!(runs > 0, "the matrix ran");
    assert!(
        wrong.is_empty(),
        "{} of {runs} cut runs did not end as uncut:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The matrix of failed calls. Every difference from the uncut end is
/// collected, so one run shows all of them.
#[test]
fn every_disk_act_cut_at_every_call_ends_as_uncut() {
    let mut wrong = Vec::new();
    let mut runs = 0_usize;
    for (s, scene) in SCENES.iter().enumerate() {
        for (i, v) in VOLUMES.iter().enumerate() {
            if skipped(scene, *v) {
                continue;
            }
            let seed = seed_of(s, i);
            let wanted = uncut(seed, *v, scene);
            assert!(
                wanted.last > wanted.first,
                "{}: the scene acts on the disk",
                scene.name
            );
            for at in wanted.first..wanted.last {
                for after in [AfterCut::News, AfterCut::Start, AfterCut::NoNews] {
                    runs += 1;
                    let what = format!(
                        "{} on {}, the scene's call {} of the disk failing, then {after:?}",
                        scene.name,
                        v.name,
                        at - wanted.first
                    );
                    match std::panic::catch_unwind(|| cut(seed, *v, scene, at, after)) {
                        Ok(got) if got == wanted.end => {}
                        Ok(got) => wrong.push(format!("{what}: {}", wanted.end.difference(&got))),
                        Err(_) => {
                            wrong.push(format!("{what}: the run failed (its panic is above)"));
                        }
                    }
                }
            }
        }
    }
    assert_none_wrong(&wrong, runs);
}

/// The matrix of stops inside a step: the engine stopped at every write
/// to its store, then started again (E90's cut, the simulator's seed
/// 93806, is one of these: the write that records a rename already made).
#[test]
fn every_step_stopped_at_every_write_ends_as_uncut() {
    let mut wrong = Vec::new();
    let mut runs = 0_usize;
    for (s, scene) in SCENES.iter().enumerate() {
        for (i, v) in VOLUMES.iter().enumerate() {
            if skipped(scene, *v) {
                continue;
            }
            let seed = seed_of(s, i);
            let wanted = uncut(seed, *v, scene);
            assert!(wanted.writes > 0, "{}: the scene writes rows", scene.name);
            for at in 0..wanted.writes {
                for power in [false, true] {
                    let what = format!(
                        "{} on {}, stopped at the scene's write {at} to the store, power cut {power}",
                        scene.name, v.name
                    );
                    match std::panic::catch_unwind(|| stopped(seed, *v, scene, at, power)) {
                        Ok(None) => {}
                        Ok(Some(ends)) => {
                            for (kept, got) in ends.iter().enumerate() {
                                runs += 1;
                                if *got != wanted.end {
                                    wrong.push(format!(
                                        "{what} (the store keeping {kept} of its pending \
                                         batches): {}",
                                        wanted.end.difference(got)
                                    ));
                                }
                            }
                        }
                        Err(_) => {
                            runs += 1;
                            wrong.push(format!("{what}: the run failed (its panic is above)"));
                        }
                    }
                }
            }
        }
    }
    assert_none_wrong(&wrong, runs);
}
