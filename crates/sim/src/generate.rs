//! Random scenarios from a seed: the simulator's own generator, weighted
//! toward the world-level faults the reference model's generator has no
//! words for (power cuts, torn writes, store failures inside a commit,
//! killed requests, throttling, duplicated requests, server errors, bit
//! rot, files in use, watcher overflows and misses, a rebuilt instance,
//! quota, files changed, removed or turned into folders behind Hearth's
//! back, time passing, a device signed out, a restore without new epochs,
//! a storage that is down, a share's top renamed by its owner, a file
//! changing while it is read), mixed with people's changes on every side,
//! the nasty names of docs/sync.md 7.7, names the default ignore rules
//! match (so that items are made under, renamed into and renamed out of
//! ignored names on every side: R21) and several mounts: a share, and
//! in some runs a storage outside the primary store (`external` or
//! `remote`, allowed by most devices' people, its far side renamed and
//! scanned), with folders a device may read and not write.
//!
//! The model's generator (crates/model, `generate`) is the other source of
//! scenarios; both write the same text format.
//!
//! Invariants:
//!
//! - The scenario for a seed depends on the seed and the settings alone:
//!   the same seed gives the same scenario on every machine (I13).
//! - The outside storage and the read-only places are drawn from a
//!   stream of their own (`Gen::extra`): a seed that draws neither is the
//!   scenario it was before they were added, so a seed's earlier class
//!   still holds for it.
//! - Whether a drawn database fault is a cut inside a write (`store-cut`)
//!   or just after an unsynced commit (`db-cut`) comes from a stream of
//!   its own too (`Gen::db_cut`): every other draw is as before, and a
//!   seed that draws no database fault is the scenario it was.
//! - Whether a drawn missed watcher hint is of the whole change
//!   (`watcher-miss`) or only of the folder a moved item entered
//!   (`watcher-miss-entered`) comes from its own stream (`Gen::entered`).
//! - A generated scenario ends every round with `settle`, confirms every
//!   pause it provokes on purpose; the `settle` itself lifts what a
//!   device or its network lost (docs/sim.md, "How a run goes", 4). The
//!   operator's refusals and quota stand through it (review
//!   N28): the listings they cause are judged at the settled point, each
//!   by what stands then (judge.rs, `listing_untrue`).
//! - Acts on paths that turn out not to exist are harmless: the runner
//!   skips them and logs `applied false`.
//! - A device's person never acts at or below `.hearthsync` at the
//!   device's sync root: that is the engine's own folder there (plan 3.7:
//!   hidden, never synced), and taking it away is the root marker's case
//!   (plan 3.11), which the root faults meet. The web may use the name:
//!   on Hearth it is an ordinary one, listed `engine_name` on the devices
//!   (R14). The draws are made as before, so every other op of a seed
//!   stays as it was.

use std::collections::BTreeSet;

use crate::rng::SimRng;
use crate::scenario::{
    Act, Admin, DeviceSpec, Fault, MountSpec, Op, RaceKind, RaceOrder, RefuseCode, Scenario, Side,
    StorageKind,
};
use crate::volume::VolumeKind;

/// The volumes a generated device's root is on: every kind but FAT (NFS,
/// without birth times, among them: its runs are judged by the world and
/// the engine only, as the model has no such volume yet) and HFS+, which
/// the engine refuses at set-up until a real disk is measured (the lead's
/// ruling on the eighth review's N2). APFS stands twice, in HFS+'s old
/// place, so every other draw of a seed stays as it was.
const ROOT_VOLUMES: [VolumeKind; 5] = [
    VolumeKind::Ext4,
    VolumeKind::Apfs,
    VolumeKind::Apfs,
    VolumeKind::Ntfs,
    VolumeKind::Nfs,
];

/// The corpus file every layer reads (docs/sync.md 7.7).
const CORPUS: &str = include_str!("../../core/corpus/nasty-names.txt");

/// The corpus' names that are text (names of raw bytes cannot be written
/// in a scenario; the core's own tests cover them).
pub fn corpus_names() -> Vec<String> {
    CORPUS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split('\t').next())
        .filter_map(unescape)
        .filter(|n| !n.contains('/') && !n.is_empty())
        .collect()
}

fn unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut cs = s.chars();
    while let Some(c) = cs.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match cs.next()? {
            '\\' => out.push('\\'),
            't' => out.push('\t'),
            'u' => {
                cs.next()?;
                let hex: String = cs.by_ref().take_while(|c| *c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The nasty-names corpus as scenarios: every name made on Hearth and
/// synced to one device of each kind of volume; and every name made on
/// each kind of volume and synced up. Names a side cannot hold are listed
/// there, and block nothing else (I10).
#[must_use]
pub fn names_scenarios() -> Vec<(String, Scenario)> {
    let names = corpus_names();
    let dev = |v: VolumeKind| DeviceSpec {
        name: format!("on-{}", v.code()),
        volume: v,
        utc_offset: 0,
    };
    let mut out = Vec::new();
    let mut ops = vec![Op::Person {
        side: Side::Web,
        act: Act::Mkdir {
            path: "names".into(),
        },
    }];
    for (i, n) in names.iter().enumerate() {
        ops.push(Op::Person {
            side: Side::Web,
            act: Act::Create {
                path: format!("names/{n}"),
                content: format!("c{}", 1000 + i),
            },
        });
    }
    ops.push(Op::Settle);
    out.push((
        "names/from-hearth-to-every-volume".to_owned(),
        Scenario {
            seed: 0,
            devices: VolumeKind::SYNCED.iter().map(|v| dev(*v)).collect(),
            mounts: Vec::new(),
            ops,
            // Every name is tried on every volume: one the volume or
            // Hearth cannot hold is refused to the person too.
            acts_may_fail: true,
            blocks: false,
            batch: false,
        },
    ));
    for v in VolumeKind::SYNCED {
        let d = dev(v);
        let mut ops = vec![Op::Settle];
        for (i, n) in names.iter().enumerate() {
            ops.push(Op::Person {
                side: Side::Device(d.name.clone()),
                act: Act::Create {
                    path: n.clone(),
                    content: format!("c{}", 2000 + i),
                },
            });
        }
        ops.push(Op::Settle);
        out.push((
            format!("names/from-{}-to-hearth", v.code()),
            Scenario {
                seed: 0,
                devices: if v == VolumeKind::Ext4 {
                    vec![d]
                } else {
                    vec![d, dev(VolumeKind::Ext4)]
                },
                mounts: Vec::new(),
                ops,
                acts_may_fail: true,
                blocks: false,
                batch: false,
            },
        ));
    }
    out
}

/// The generator's settings.
#[derive(Clone, Debug)]
pub struct GenConfig {
    /// At least this many devices...
    pub min_devices: usize,
    /// ...and at most this many (the plan's 7.3: two to five).
    pub max_devices: usize,
    /// At most this many rounds (each ends in `settle`).
    pub max_rounds: usize,
    /// At most this many acts and faults in a round.
    pub max_ops: usize,
    /// Percent of new names from the corpus.
    pub corpus_percent: u64,
    /// Percent of ops that are faults.
    pub fault_percent: u64,
    /// Percent of runs with a storage outside the primary store.
    pub outside_percent: u64,
    /// Percent of rounds that begin with a read-only place on a device.
    pub read_only_percent: u64,
}

/// The scenarios the rulings ask for that are one scenario per point of
/// a fault (plan 3.17, R24): the device killed at every disk call around
/// the swap of a conflicting download (`window-crash`: after the restart
/// the replaced, unsynced content must be at a real name again before
/// any request), and the same with the state database lost before the
/// restart (`window-double-fault`: the content is kept, in
/// `.hearthsync/recovered/` and listed `recovered` where nothing else has
/// it, and still there after a week: R52 keeps it for good). And R53's
/// swap-killed: two synced folders swapped on the device, the process
/// killed at each of the requests that carry the swap through on Hearth
/// in turn (`r53-swap-killed-<n>`, half of them after Hearth acted, as
/// the fault does), and the power cut at each disk call from the swap on
/// (`r53-swap-cut-<n>`): after the restart the run settles as without the
/// fault, and no transient name is left on Hearth (the judges' R15 and
/// R53).
///
/// # Panics
///
/// When the text written here is not a scenario: a fault of this
/// function, caught by the first test that lists the corpus.
#[must_use]
pub fn ruling_scenarios() -> Vec<(String, Scenario)> {
    const CALLS: u32 = 24;
    const SWAP_REQUESTS: u32 = 8;
    const SWAP_CALLS: u32 = 12;
    let text = |fault: &str, n: u32, tail: &str| {
        format!(
            "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\n\
             web create \"f.txt\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" edit \"f.txt\" c3\n\
             web edit \"f.txt\" c4\nrun 4\nfault \"Lap\" {fault} {n}\nfault \"Lap\" online\nsettle\n{tail}",
            crate::scenario::HEADER
        )
    };
    let parse = |t: String| Scenario::parse(&t).expect("the ruling scenarios parse");
    let swap = |fault: &str, n: u32| {
        format!(
            "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\n\
             web mkdir \"x\"\nweb mkdir \"y\"\nweb create \"x/in-x\" c1\nweb create \"y/in-y\" c2\nsettle\n\
             fault \"Lap\" {fault} {n}\n\
             \"Lap\" rename \"x\" \"t\"\nrun 0\n\"Lap\" rename \"y\" \"x\"\nrun 0\n\"Lap\" rename \"t\" \"y\"\nsettle\n\
             expect hearth \"x/in-y\" file c2\nexpect hearth \"y/in-x\" file c1\nexpect hearth \"t\" absent\n\
             expect never-sent \"Lap\" delete-folder\n",
            crate::scenario::HEADER
        )
    };
    let mut out = Vec::new();
    // The swap's requests: the feed and the wait around it, its three
    // moves, and the fetches by id after a restart.
    for n in 1..=SWAP_REQUESTS {
        out.push((
            format!("rulings/r53-swap-killed-{n:02}"),
            parse(swap("kill-at-request", n)),
        ));
    }
    for n in 1..=SWAP_CALLS {
        out.push((
            format!("rulings/r53-swap-cut-{n:02}"),
            parse(swap("power-cut", n)),
        ));
    }
    for n in 1..=CALLS {
        out.push((
            format!("rulings/r24-window-crash-{n:02}"),
            parse(text(
                "crash",
                n,
                "expect hearth \"f.txt\" file c4\nexpect hearth-holds c3\nexpect device-holds \"Lap\" c3\n",
            )),
        ));
        out.push((
            format!("rulings/r24-window-double-fault-{n:02}"),
            parse(text(
                "crash-db-lost",
                n,
                "wait 700000\nsettle\nexpect hearth \"f.txt\" file c4\n",
            )),
        ));
    }
    out
}

/// The races' families (review N35, "each at every point where it can
/// occur"): a person's change to the item of a transfer in flight at
/// each of its steps in turn. A large new file goes up in a session
/// (`races/upload-<kind>-<n>`: rename, move, edit, delete before the n-th
/// step of its upload); a large file edited on the web comes down in
/// ranges (`races/download-<kind>-<n>`: edit, rename, delete, remake
/// before the n-th step of its download). One of them falls just before
/// the step that finishes the session or swaps the file in, the narrowest
/// point: what the end-to-end kill stage found (a base at the file's
/// present place after an upload sent to the planned one) is met there.
/// The ranges stay inside the steps such a transfer takes, so every race
/// happens (`c28` is ten chunks up, `c11` seven ranges down).
///
/// # Panics
///
/// When a text written here does not parse: a fault of this function.
#[must_use]
pub fn race_scenarios() -> Vec<(String, Scenario)> {
    const UPLOAD_STEPS: u32 = 12;
    const DOWNLOAD_STEPS: u32 = 8;
    // Each race in both orders: the watcher late, and the change scanned
    // before the raced step (the kill stage's order).
    const ORDERS: [(RaceOrder, &str); 2] =
        [(RaceOrder::Late, ""), (RaceOrder::ThenScan, " then-scan")];
    let suffix = |o: RaceOrder| match o {
        RaceOrder::Late => "",
        RaceOrder::ThenScan => "-then-scan",
    };
    let parse = |t: String| Scenario::parse(&t).expect("the race scenarios parse");
    let head = |devices: &str| {
        format!(
            "{}\nseed 0\n{devices}---\nweb mkdir \"D\"\nsettle\n",
            crate::scenario::HEADER
        )
    };
    let mut out = Vec::new();
    for kind in [
        RaceKind::Rename,
        RaceKind::Move,
        RaceKind::Edit,
        RaceKind::Delete,
    ] {
        for n in 1..=UPLOAD_STEPS {
            for (order, word) in ORDERS {
                let text = format!(
                    "{}fault \"Lap\" race {} {n}{word}\nrun 0\n\"Lap\" create \"big.bin\" c28\nsettle\n",
                    head("device \"Lap\" ext4 +0\ndevice \"Desk\" ntfs +3600\n"),
                    kind.word()
                );
                let name = format!("races/upload-{}-{n:02}{}", kind.word(), suffix(order));
                out.push((name, parse(text)));
            }
        }
    }
    for kind in [
        RaceKind::Edit,
        RaceKind::Rename,
        RaceKind::Delete,
        RaceKind::Remake,
    ] {
        for n in 1..=DOWNLOAD_STEPS {
            for (order, word) in ORDERS {
                let text = format!(
                    "{}web create \"big.bin\" c28\nsettle\nfault \"Lap\" race {} {n}{word}\nrun 0\nweb edit \"big.bin\" c11\nsettle\n",
                    head("device \"Lap\" ext4 +0\n"),
                    kind.word()
                );
                let name = format!("races/download-{}-{n:02}{}", kind.word(), suffix(order));
                out.push((name, parse(text)));
            }
        }
    }
    out.extend(local_race_scenarios());
    out.extend(place_scenarios());
    out.extend(crash_scenarios());
    out.extend(pair_scenarios());
    out.extend(two_device_scenarios());
    out.extend(on_other_volumes(&out));
    out.extend(rights_scenarios());
    out.extend(rights_move_scenarios());
    out.extend(restore_scenarios());
    out.extend(late_answer_scenarios());
    out.extend(full_disk_scenarios());
    out.extend(clock_scenarios());
    out
}

/// The disk full at each write of an operation that changes the disk
/// (the lead, 2026-12-05: the half-done local operations by another door
/// than a crash): `races/full-<operation>-<n>`, the n-th write after the
/// fault is armed refused for lack of space. The operations: Hearth's
/// new content coming down, a new file coming down, the conflict copy
/// made where both sides edited, Hearth's rename, and a removal to the
/// computer's trash. The ranges end where the operation's writes do.
fn full_disk_scenarios() -> Vec<(String, Scenario)> {
    const BARE: &str = "mount \"Team\" trash=no versions=no perms=31 at-start=yes kind=share\n";
    let both_edit = "fault \"Lap\" offline\n\"Lap\" edit \"D/f.txt\" c2\nweb edit \"D/f.txt\" c3\nfault \"Lap\" online\n";
    let families: [(&str, &str, &str, &str, u32); 5] = [
        (
            "replace-file",
            "",
            "",
            "web edit \"D/big.bin\" c11\n",
            FULL_WRITES[0],
        ),
        (
            "new-file",
            "",
            "",
            "web create \"D/new.bin\" c28\n",
            FULL_WRITES[1],
        ),
        ("conflict-copy", "", "", both_edit, FULL_WRITES[2]),
        (
            "move-file",
            "",
            "",
            "web rename \"D/f.txt\" \"D/g.txt\"\n",
            FULL_WRITES[3],
        ),
        (
            "to-computer-trash",
            BARE,
            "web create \"Team/f.txt\" c1\n",
            "web delete \"Team/f.txt\"\n",
            FULL_WRITES[4],
        ),
    ];
    let mut out = Vec::new();
    for (word, mount, synced, act, writes) in families {
        for n in 1..=writes {
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\n{mount}---\nweb mkdir \"D\"\nweb create \"D/f.txt\" c1\nweb create \"D/big.bin\" c28\n{synced}settle\nfault \"Lap\" disk-full {n}\n{act}settle\n",
                crate::scenario::HEADER
            );
            out.push((
                format!("races/full-{word}-{n:02}"),
                Scenario::parse(&text).expect("the full-disk scenarios parse"),
            ));
        }
    }
    out
}

/// The writes each family of `full_disk_scenarios` is cut at, found by
/// running each with more.
const FULL_WRITES: [u32; 5] = [11, 8, 5, 1, 2];

/// The device's clock stepping between two conflict copies of one file
/// (the lead, 2026-12-05): `races/clock-<skew>[-taken]`. Both sides edit
/// the file twice, with the device's clock moved by the skew (seconds)
/// between the two conflicts, so that the second copy's time falls
/// before, on or after the first's; in the `-taken` scenes the person
/// has a file of their own under a conflict copy's name of that hour.
/// The copy's name carries the file's time in the device's time zone
/// (3.5.1); one copy per losing version is I9's. The time zone itself
/// is fixed per device in a scenario and does not change here.
fn clock_scenarios() -> Vec<(String, Scenario)> {
    let both = |mine: u32, theirs: u32| {
        format!(
            "fault \"Lap\" offline\n\"Lap\" edit \"D/f.txt\" c{mine}\nweb edit \"D/f.txt\" c{theirs}\nfault \"Lap\" online\nsettle\n"
        )
    };
    let mut out = Vec::new();
    for skew in [-86_400, -7200, -3600, -1, 1, 3600, 86_400] {
        for taken in [false, true] {
            let own = if taken {
                "\"Lap\" copy \"D/f.txt\" \"D/f (conflict Lap, 2026-11-25 14.03.23).txt\"\nsettle\n"
            } else {
                ""
            };
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"D\"\nweb create \"D/f.txt\" c1\nsettle\n{own}{}fault \"Lap\" skew {skew}\n{}{}",
                crate::scenario::HEADER,
                both(2, 3),
                both(4, 5),
                both(6, 7)
            );
            let word = if skew < 0 {
                format!("back-{}", -skew)
            } else {
                format!("on-{skew}")
            };
            out.push((
                format!("races/clock-{word}{}", if taken { "-taken" } else { "" }),
                Scenario::parse(&text).expect("the clock scenarios parse"),
            ));
        }
    }
    out
}

/// A share's rights taken away while an operation into it is in flight
/// (the lead, 2026-12-05): `races/rights-<operation>-<k>[-back]`. The
/// person's new file going up, their edit, rename, delete or new folder
/// in the share, or Hearth's new content coming down; after `k` engine
/// steps (none to eight) the share becomes read-only, and in the `-back`
/// scenes writable again twenty steps later. No time is given for a
/// retry: R46 has no timer for rights (the lead's rule for the final set,
/// 2026-12-05).
fn rights_scenarios() -> Vec<(String, Scenario)> {
    let acts = [
        ("upload", "\"Lap\" create \"Team/up.bin\" c28\n"),
        ("edit", "\"Lap\" edit \"Team/f.txt\" c2\n"),
        ("rename", "\"Lap\" rename \"Team/f.txt\" \"Team/g.txt\"\n"),
        ("delete", "\"Lap\" delete \"Team/f.txt\"\n"),
        ("mkdir", "\"Lap\" mkdir \"Team/new\"\n"),
        ("download", "web edit \"Team/big.bin\" c11\n"),
    ];
    let mut out = Vec::new();
    for (word, act) in acts {
        for k in 0..=8 {
            for back in [false, true] {
                let between = if k == 0 {
                    String::new()
                } else {
                    format!("run {k}\n")
                };
                // With the rights back nothing waits for a timer (R46). A
                // write refused 403 against the rights the device holds
                // has the mounts read again at once and goes again in the
                // same settle (docs/decisions.md, 2026-12-05). (An edit
                // the device made knowing the share read-only stays a
                // conflict copy.)
                let after = if back {
                    "run 20\nadmin share-perms \"Team\" 31\nsettle\n"
                } else {
                    ""
                };
                // The lead's rule for the final set (2026-12-05): an edit
                // whose upload was refused in flight (six to eight steps
                // in) is up once the rights are back, nothing listed.
                let end = if back && word == "edit" && k >= 6 {
                    "expect hearth \"Team/f.txt\" file c2\nexpect lists-nothing \"Lap\"\n"
                } else {
                    ""
                };
                let text = format!(
                    "{}\nseed 0\ndevice \"Lap\" ext4 +0\nmount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\nweb create \"Team/f.txt\" c1\nweb create \"Team/big.bin\" c28\nsettle\n{act}{between}admin share-perms \"Team\" 1\n{after}settle\n{end}",
                    crate::scenario::HEADER
                );
                out.push((
                    format!("races/rights-{word}-{k}{}", if back { "-back" } else { "" }),
                    Scenario::parse(&text).expect("the rights scenarios parse"),
                ));
            }
        }
    }
    out
}

/// A person's move or rename in a share refused 403 `no_permission`
/// against the rights the device holds (the lead's ruling of 2026-12-05,
/// beside the one on refused writes): the share turns read-only just
/// before the move is sent, and writable again after `k` engine steps
/// (none to four): `races/rights-<rename|move>-refused-<k>`. Such a
/// refusal has the mounts read once, and the item is planned on the
/// answer: rights back, the move is sent again; rights confirmed gone,
/// R18 (the move undone, or listed `read_only_move`); a second 403
/// against rights just read, R18 with no timer. Where the move's request
/// is the one engine step between the two changes of the rights (`k` = 1
/// for the rename, 2 for the move into a folder, which takes a step more
/// to plan; seen in the scenes' logs), the 403 comes and the mounts are
/// then read with the rights back: the move is up, nothing listed. The
/// other `k` are held by the judges alone (the rights may be read while
/// gone, and then R18 decides).
fn rights_move_scenarios() -> Vec<(String, Scenario)> {
    let acts = [
        (
            "rename",
            "\"Lap\" rename \"Team/f.txt\" \"Team/g.txt\"\n",
            "Team/g.txt",
            1,
        ),
        (
            "move",
            "\"Lap\" rename \"Team/f.txt\" \"Team/d/f.txt\"\n",
            "Team/d/f.txt",
            2,
        ),
    ];
    let mut out = Vec::new();
    for (word, act, to, refused_between) in acts {
        for k in 0..=4 {
            let end = if k == refused_between {
                format!(
                    "expect hearth \"{to}\" file c1\nexpect hearth \"Team/f.txt\" absent\nexpect device \"Lap\" \"{to}\" file c1\nexpect lists-nothing \"Lap\"\n"
                )
            } else {
                String::new()
            };
            let between = if k == 0 {
                String::new()
            } else {
                format!("run {k}\n")
            };
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\nmount \"Team\" trash=yes versions=yes perms=31 at-start=yes kind=share\n---\nweb mkdir \"Team/d\"\nweb create \"Team/f.txt\" c1\nsettle\n{act}admin share-perms \"Team\" 1\n{between}admin share-perms \"Team\" 31\nsettle\n{end}",
                crate::scenario::HEADER
            );
            out.push((
                format!("races/rights-{word}-refused-{k}"),
                Scenario::parse(&text).expect("the rights move scenarios parse"),
            ));
        }
    }
    out
}

/// Hearth restored from its backup while an operation is in flight (the
/// lead, 2026-12-05; R22: the device resyncs without history, with a
/// journal that may name entries that are no longer there):
/// `races/restore-<operation>-<k>`, the restore after `k` engine steps
/// (none to eight) of the person's new file going up, their edit,
/// rename or delete, or Hearth's new content coming down.
fn restore_scenarios() -> Vec<(String, Scenario)> {
    let acts = [
        ("upload", "\"Lap\" create \"D/up.bin\" c28\n"),
        ("edit", "\"Lap\" edit \"D/f.txt\" c2\n"),
        ("rename", "\"Lap\" rename \"D/f.txt\" \"D/g.txt\"\n"),
        ("delete", "\"Lap\" delete \"D/f.txt\"\n"),
        ("folder-rename", "\"Lap\" rename \"D\" \"E\"\n"),
        ("download", "web edit \"D/big.bin\" c11\n"),
        ("hearths-rename", "web rename \"D/f.txt\" \"D/g.txt\"\n"),
    ];
    let mut out = Vec::new();
    for (word, act) in acts {
        for k in 0..=8 {
            let between = if k == 0 {
                String::new()
            } else {
                format!("run {k}\n")
            };
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"D\"\nweb create \"D/f.txt\" c1\nweb create \"D/big.bin\" c28\nsettle\n{act}{between}admin restore\nsettle\n",
                crate::scenario::HEADER
            );
            out.push((
                format!("races/restore-{word}-{k}"),
                Scenario::parse(&text).expect("the restore scenarios parse"),
            ));
        }
    }
    out
}

/// A mass-change pause left standing while the person and Hearth go on
/// changing things, and answered late (the lead, 2026-12-05):
/// `races/late-answer-<what>-<k>`. A folder of a hundred and ten files
/// is deleted on the web in one act, and the device pauses before the
/// first removal (the engine's line is a hundred in one run of it; under
/// R1 they were sixty files deleted one by one against a line of fifty,
/// counted across the engine's rests, which the engine no longer does); then, before the person's "go on", more files
/// are deleted on the web, or the person edits files of the plan, or
/// Hearth brings some of them back; the answer comes after `k` further
/// steps. What the approval then covers is the plan it answered.
fn late_answer_scenarios() -> Vec<(String, Scenario)> {
    use std::fmt::Write as _;
    let (mut many, mut gone, mut more, mut edits, mut back) = (
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    );
    for k in 0..110 {
        let _ = writeln!(many, "web create \"D/m{k}.txt\" c{}", k + 100);
    }
    for k in 110..140 {
        let _ = writeln!(many, "web create \"E/m{k}.txt\" c{}", k + 100);
    }
    gone.push_str("web delete \"D\"\n");
    for k in 110..140 {
        let _ = writeln!(more, "web delete \"E/m{k}.txt\"");
    }
    // Some files of the plan.
    for k in 105..110 {
        let _ = writeln!(edits, "\"Lap\" edit \"D/m{k}.txt\" c{}", k + 300);
    }
    // The folder comes back whole: a file of a deleted folder is not
    // restored by itself.
    back.push_str("web restore \"D\"\n");
    let whats = [
        ("more-deleted", more.as_str()),
        ("plan-edited-here", edits.as_str()),
        ("some-restored", back.as_str()),
    ];
    let mut out = Vec::new();
    for (word, what) in whats {
        for k in [0, 5, 50] {
            let between = if k == 0 {
                String::new()
            } else {
                format!("run {k}\n")
            };
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"D\"\nweb mkdir \"E\"\n{many}settle\n{gone}run 400\n{what}{between}confirm \"Lap\"\nsettle\nconfirm \"Lap\"\nsettle\n",
                crate::scenario::HEADER
            );
            out.push((
                format!("races/late-answer-{word}-{k}"),
                Scenario::parse(&text).expect("the late-answer scenarios parse"),
            ));
        }
    }
    out
}

/// The race scenes once more on the other volumes (the lead,
/// 2026-12-05): the families ran on ext4, and the engine's rules of
/// identity differ most elsewhere (no birth times and reused numbers on
/// nfs, case folding on ntfs and apfs, short names on fat). Taken: the
/// local races, the place scenes, and of the crash scenes the families
/// that failed at some head (a download cut, a removal to the computer's
/// trash, a share's folder made, the three renames) with their first
/// kind. Named `<scene>-<volume>`; the scene is the same text with Lap's
/// volume changed.
fn on_other_volumes(scenes: &[(String, Scenario)]) -> Vec<(String, Scenario)> {
    const CRASHES: [&str; 7] = [
        "races/crash-replace-file-edit-",
        "races/crash-new-file-edit-",
        "races/crash-to-computer-trash-edit-",
        "races/crash-mount-made-remake-full-",
        "races/crash-move-file-edit-",
        "races/crash-move-folder-remake-full-",
        "races/crash-move-mount-remake-full-",
    ];
    let taken = |name: &str| {
        name.starts_with("races/local-")
            || name.starts_with("races/place-")
            || CRASHES.iter().any(|c| name.starts_with(c))
    };
    let mut out = Vec::new();
    for (name, sc) in scenes.iter().filter(|(n, _)| taken(n)) {
        for volume in [
            VolumeKind::Nfs,
            VolumeKind::Ntfs,
            VolumeKind::Apfs,
            VolumeKind::Fat,
        ] {
            let named = format!("{name}-{}", volume.code());
            // Two `then-scan` orders cannot be seen on nfs (the engine's
            // read takes the operation away before its step).
            if [
                "races/local-remove-folder-move-then-scan-nfs",
                "races/local-remove-folder-rename-then-scan-nfs",
            ]
            .contains(&named.as_str())
            {
                continue;
            }
            let mut other = sc.clone();
            for d in &mut other.devices {
                d.volume = volume;
            }
            // A share's folder made again under the number it had, on a
            // volume without birth times, before the engine moves it for
            // Hearth's move of the share: the engine cannot tell it from
            // the share's own (limits 1 and 2 of "A folder's identity",
            // docs/core-design.md). The ruled end (nothing deleted in the
            // share, the share listed) is one reading; the share's files
            // read as the person's deletes is the other. The lead's rule
            // for the final set (2026-12-05): either is acceptable, so the
            // end is "converged or listed", which the judges hold (I8 with
            // its listings), and no `expect` line.
            if !volume.has_birth_times()
                && name.trim_end_matches("-then-scan") == "races/local-move-mount-remake"
            {
                other.ops.retain(|op| !matches!(op, Op::Expect(_)));
            }
            out.push((named, other));
        }
    }
    out
}

/// Two devices of one person on the same item, one of them cut by a
/// crash (the lead, 2026-12-05): Lap and Desk both change one synced
/// file or folder while offline; Lap comes online first and has `k`
/// engine steps; then Desk comes online and its process is killed at
/// its n-th disk call, without and with an act of its person before the
/// restart (`-act`): `races/two-<Lap's act>-<Desk's act>-<k>-<n>[-act]`.
/// Two engines decide on one item here, each from its own picture, and
/// one of them twice.
fn two_device_scenarios() -> Vec<(String, Scenario)> {
    let f = "D/f.txt";
    // The word, Lap's act, Desk's act, and the person's act on Desk
    // after the crash with the item's two places there.
    // and how many disk calls Desk makes before it is quiet.
    let pairs: [(&str, &str, &str, &str, u32); 8] = [
        (
            "edit-edit",
            "\"Lap\" edit \"D/f.txt\" c2\n",
            "\"Desk\" edit \"D/f.txt\" c3\n",
            "edit \"D/f.txt\" \"D/f.txt\"",
            12,
        ),
        (
            "edit-rename",
            "\"Lap\" edit \"D/f.txt\" c2\n",
            "\"Desk\" rename \"D/f.txt\" \"D/g.txt\"\n",
            "edit \"D/g.txt\" \"D/f.txt\"",
            12,
        ),
        (
            "rename-edit",
            "\"Lap\" rename \"D/f.txt\" \"D/h.txt\"\n",
            "\"Desk\" edit \"D/f.txt\" c3\n",
            "edit \"D/f.txt\" \"D/h.txt\"",
            7,
        ),
        (
            "delete-edit",
            "\"Lap\" delete \"D/f.txt\"\n",
            "\"Desk\" edit \"D/f.txt\" c3\n",
            "edit \"D/f.txt\" \"D/f.txt\"",
            2,
        ),
        (
            "edit-delete",
            "\"Lap\" edit \"D/f.txt\" c2\n",
            "\"Desk\" delete \"D/f.txt\"\n",
            "remake \"D/f.txt\" \"D/f.txt\"",
            12,
        ),
        (
            "rename-rename",
            "\"Lap\" rename \"D/f.txt\" \"D/h.txt\"\n",
            "\"Desk\" rename \"D/f.txt\" \"D/g.txt\"\n",
            "edit \"D/g.txt\" \"D/h.txt\"",
            8,
        ),
        (
            "folder-rename-rename",
            "\"Lap\" rename \"D/sub\" \"D/a\"\n",
            "\"Desk\" rename \"D/sub\" \"D/b\"\n",
            "remake-full \"D/b\" \"D/a\"",
            8,
        ),
        (
            "folder-delete-edit",
            "\"Lap\" delete \"D/sub\"\n",
            "\"Desk\" edit \"D/sub/in.txt\" c3\n",
            "edit \"D/sub/in.txt\" \"D/sub/in.txt\"",
            2,
        ),
    ];
    let mut out = Vec::new();
    for (word, laps, desks, after, cuts) in pairs {
        for k in [0, 3] {
            for n in 1..=cuts {
                for act in [false, true] {
                    let between = if k == 0 {
                        String::new()
                    } else {
                        format!("run {k}\n")
                    };
                    let persons = if act {
                        format!("fault \"Desk\" after-crash 1 {after}\n")
                    } else {
                        String::new()
                    };
                    let text = format!(
                        "{}\nseed 0\ndevice \"Lap\" ext4 +0\ndevice \"Desk\" ntfs +3600\n---\nweb mkdir \"D\"\nweb create \"{f}\" c1\nweb mkdir \"D/sub\"\nweb create \"D/sub/in.txt\" c4\nsettle\nfault \"Lap\" offline\nfault \"Desk\" offline\n{laps}{desks}fault \"Lap\" online\n{between}{persons}fault \"Desk\" crash {n}\nfault \"Desk\" online\nsettle\n",
                        crate::scenario::HEADER
                    );
                    out.push((
                        format!(
                            "races/two-{word}-{k}-{n:02}{}",
                            if act { "-act" } else { "" }
                        ),
                        Scenario::parse(&text).expect("the two-device scenarios parse"),
                    ));
                }
            }
        }
    }
    out
}

/// Two operations on a folder and on a file in it in flight together
/// (the lead, 2026-12-04: a folder's rename with a child's download
/// landing): `races/pair-<first>-<second>-<k>`, the second act coming
/// after the engine had `k` steps on the first (none to eight, so the
/// second falls on every point of a transfer of several steps). The
/// file's side: Hearth's new content coming down in ranges, a new file
/// coming down, the person's new file going up, Hearth's delete of a
/// file. The folder's side: Hearth renames it, Hearth deletes it, the
/// person renames it; and Hearth's rename of the folder first with the
/// file's new content after it.
fn pair_scenarios() -> Vec<(String, Scenario)> {
    const STEPS: u32 = 8;
    let down = "web edit \"D/sub/big.bin\" c11\n";
    let new_down = "web create \"D/sub/new.bin\" c28\n";
    let up = "\"Lap\" create \"D/sub/up.bin\" c28\n";
    let gone = "web delete \"D/sub/f.txt\"\n";
    let renamed = "web rename \"D/sub\" \"D/sub2\"\n";
    let deleted = "web delete \"D/sub\"\n";
    let moved_here = "\"Lap\" rename \"D/sub\" \"D/sub2\"\n";
    let pairs = [
        ("download-renamed", down, renamed),
        ("download-deleted", down, deleted),
        ("download-moved-here", down, moved_here),
        ("new-download-renamed", new_down, renamed),
        ("new-download-moved-here", new_down, moved_here),
        ("upload-renamed", up, renamed),
        ("upload-deleted", up, deleted),
        ("upload-moved-here", up, moved_here),
        ("delete-renamed", gone, renamed),
        ("delete-moved-here", gone, moved_here),
        (
            "renamed-download",
            renamed,
            "web edit \"D/sub2/big.bin\" c11\n",
        ),
    ];
    let mut out = Vec::new();
    for (word, first, second) in pairs {
        for k in 0..=STEPS {
            let between = if k == 0 {
                String::new()
            } else {
                format!("run {k}\n")
            };
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"D\"\nweb mkdir \"D/sub\"\nweb create \"D/sub/big.bin\" c28\nweb create \"D/sub/f.txt\" c1\nsettle\n{first}{between}{second}settle\n",
                crate::scenario::HEADER
            );
            out.push((
                format!("races/pair-{word}-{k}"),
                Scenario::parse(&text).expect("the pair scenarios parse"),
            ));
        }
    }
    out
}

/// An operation cut by a crash, with a person's act before the restart
/// (the lead, 2026-12-04: the window between the two renames of a local
/// operation was found by reading the engine and had only scenes of the
/// engine's own kit): `races/crash-<operation>-<kind>-<n>`, the process
/// killed at the n-th disk call after the fault is armed (or, for an
/// upload, at the n-th request: the cut that falls after Hearth took the
/// file and before the device recorded it), and then `fault
/// after-crash`. The operations: Hearth's rename of a file, of a folder
/// and of a share; Hearth's delete of a file, also where it goes to the
/// computer's trash (a share without trash); Hearth's new content for a
/// file (the swap); a new file's download; a folder made; a share's
/// folder made on arrival; the person's new file going up; the conflict
/// copy made where both sides edited; and a mass change carried out
/// after its approval (`crash-approved-<n>`: no act of the person's,
/// the cut falls between the confirmation and its use). The ranges end
/// where the operation's cuts do (a crash that never comes is a finding
/// in a named scenario).
#[allow(clippy::too_many_lines)] // one table of families, a row each
fn crash_scenarios() -> Vec<(String, Scenario)> {
    use RaceKind::{Edit, Remake, RemakeFull};
    const FILE: [RaceKind; 2] = [Edit, Remake];
    const FOLDER: [RaceKind; 1] = [RemakeFull];
    const SHARE: &str = "mount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=share\n";
    const BARE: &str = "mount \"Team\" trash=no versions=no perms=31 at-start=yes kind=share\n";
    const LATER: &str = "mount \"Team\" trash=yes versions=no perms=31 at-start=no kind=share\n";
    let both_edit = "fault \"Lap\" offline\n\"Lap\" edit \"D/f.txt\" c2\nweb edit \"D/f.txt\" c3\nfault \"Lap\" online\n";
    let families = [
        CrashFamily::new(
            "move-file",
            "",
            "web create \"D/f.txt\" c1\n",
            "web rename \"D/f.txt\" \"D/g.txt\"\n",
            ("D/f.txt", "D/g.txt"),
            &FILE,
            4,
        ),
        CrashFamily::new(
            "move-folder",
            "",
            "web mkdir \"D/sub\"\nweb create \"D/sub/f.txt\" c1\n",
            "web rename \"D/sub\" \"D/sub2\"\n",
            ("D/sub", "D/sub2"),
            &FOLDER,
            4,
        ),
        CrashFamily::new(
            "move-mount",
            SHARE,
            "web create \"Team/plan.txt\" c1\nweb create \"Team/theirs.txt\" c2\n",
            "admin mount-move \"Team\" \"Crew\"\n",
            ("Team", "Crew"),
            &FOLDER,
            4,
        ),
        CrashFamily::new(
            "delete-file",
            "",
            "web create \"D/f.txt\" c1\n",
            "web delete \"D/f.txt\"\n",
            ("D/f.txt", "D/f.txt"),
            &FILE,
            11,
        ),
        CrashFamily::new(
            "replace-file",
            "",
            "web create \"D/f.txt\" c1\n",
            "web edit \"D/f.txt\" c3\n",
            ("D/f.txt", "D/f.txt"),
            &FILE,
            25,
        ),
        CrashFamily::new(
            "new-file",
            "",
            "",
            "web create \"D/n.txt\" c1\n",
            ("D/n.txt", "D/n.txt"),
            &FILE,
            22,
        ),
        CrashFamily::new(
            "mkdir",
            "",
            "",
            "web mkdir \"D/new\"\n",
            ("D/new", "D/new"),
            &FOLDER,
            7,
        ),
        CrashFamily::new(
            "mount-made",
            LATER,
            "",
            "admin share-arrive \"Team\"\n",
            ("Team", "Team"),
            &FOLDER,
            7,
        ),
        CrashFamily::new(
            "to-computer-trash",
            BARE,
            "web create \"Team/f.txt\" c1\n",
            "web delete \"Team/f.txt\"\n",
            ("Team/f.txt", "Team/f.txt"),
            &FILE,
            11,
        ),
        CrashFamily::new(
            "conflict-copy",
            "",
            "web create \"D/f.txt\" c1\n",
            both_edit,
            ("D/f.txt", "D/f.txt"),
            &FILE,
            30,
        ),
        CrashFamily {
            cut: "kill-at-request",
            ..CrashFamily::new(
                "upload",
                "",
                "",
                "\"Lap\" create \"D/u.txt\" c2\n",
                ("D/u.txt", "D/u.txt"),
                &FILE,
                27,
            )
        },
    ];
    let mut out = Vec::new();
    for f in families {
        for kind in f.kinds {
            // A kill at the first request comes before the engine has
            // read the folder: nothing of the upload is cut there.
            let first = if f.cut == "kill-at-request" { 2 } else { 1 };
            for n in first..=f.cuts {
                let (old, new) = f.places;
                let text = format!(
                    "{}\nseed 0\ndevice \"Lap\" ext4 +0\n{}---\nweb mkdir \"D\"\n{}settle\nfault \"Lap\" after-crash 1 {} \"{old}\" \"{new}\"\nfault \"Lap\" {} {n}\n{}settle\n",
                    crate::scenario::HEADER,
                    f.mount,
                    f.synced,
                    kind.word(),
                    f.cut,
                    f.act
                );
                out.push((
                    format!("races/crash-{}-{}-{n:02}", f.word, kind.word()),
                    Scenario::parse(&text).expect("the crash scenarios parse"),
                ));
            }
        }
        // A second crash inside the recovery from the first (the lead,
        // 2026-12-05: the journal's replay was the faulty path twice and
        // each scene ran it once): the process killed again `k` disk
        // calls after the first cut, and the person's act before the
        // second restart, `races/recrash-<operation>-<n>-<k>`. With the
        // family's first kind, where the cut is by disk calls.
        if f.cut == "crash" {
            let (old, new) = f.places;
            let kind = f.kinds[0].word();
            for n in 1..=f.cuts {
                for k in 1..=RECRASH_CALLS {
                    let text = format!(
                        "{}\nseed 0\ndevice \"Lap\" ext4 +0\n{}---\nweb mkdir \"D\"\n{}settle\nfault \"Lap\" after-crash 2 {kind} \"{old}\" \"{new}\"\nfault \"Lap\" crash {n}\nfault \"Lap\" crash {}\n{}settle\n",
                        crate::scenario::HEADER,
                        f.mount,
                        f.synced,
                        n + k,
                        f.act
                    );
                    out.push((
                        format!("races/recrash-{}-{n:02}-{k}", f.word),
                        Scenario::parse(&text).expect("the crash scenarios parse"),
                    ));
                }
            }
        }
    }
    out.extend(crash_approved_scenarios());
    out
}

/// A mass removal's approval cut by a crash: a folder of 110 files deleted
/// on the web in one act,
/// the pause, the person's "go on", and the process killed at the n-th
/// disk call after it (`races/crash-approved-<n>`).
fn crash_approved_scenarios() -> Vec<(String, Scenario)> {
    use std::fmt::Write as _;
    let (mut many, mut gone) = (String::new(), String::new());
    for k in 0..110 {
        let _ = writeln!(many, "web create \"D/m{k}.txt\" c{}", k + 100);
    }
    gone.push_str("web delete \"D\"\n");
    (1..=APPROVED_CUTS)
        .map(|n| {
            let text = format!(
                "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"D\"\nweb create \"keep.txt\" c1\n{many}settle\n{gone}run 400\nfault \"Lap\" crash {n}\nconfirm \"Lap\"\nsettle\n",
                crate::scenario::HEADER
            );
            (
                format!("races/crash-approved-{n:02}"),
                Scenario::parse(&text).expect("the crash scenarios parse"),
            )
        })
        .collect()
}

/// One family of `crash_scenarios`.
struct CrashFamily {
    /// Its word in the scenes' names.
    word: &'static str,
    /// The scenario's mount line, or nothing.
    mount: &'static str,
    /// What is synced before the faults are armed.
    synced: &'static str,
    /// The act that makes the engine plan the operation.
    act: &'static str,
    /// The fault that kills the process: `crash` (the n-th disk call) or
    /// `kill-at-request` (the n-th request).
    cut: &'static str,
    /// The item's old and new place, for `after-crash`.
    places: (&'static str, &'static str),
    /// What the person does after the crash.
    kinds: &'static [RaceKind],
    /// How many cuts the operation has.
    cuts: u32,
}

impl CrashFamily {
    fn new(
        word: &'static str,
        mount: &'static str,
        synced: &'static str,
        act: &'static str,
        places: (&'static str, &'static str),
        kinds: &'static [RaceKind],
        cuts: u32,
    ) -> CrashFamily {
        CrashFamily {
            word,
            mount,
            synced,
            act,
            cut: "crash",
            places,
            kinds,
            cuts,
        }
    }
}

/// How many disk calls after the first cut the second falls, at most.
const RECRASH_CALLS: u32 = 3;
/// The disk calls a `crash-approved` scene is cut at.
const APPROVED_CUTS: u32 = 30;

/// The races on an operation that MAKES an item (the lead, 2026-12-04):
/// the person puts a file or a folder at the planned name just before
/// the operation's step, `races/place-<operation>-<file|folder>[-<n>]`.
/// The question: can a download or a rename into place replace what the
/// person just put there. The operations: a folder made (`mkdir`), a
/// small new file (`download`), a large new file at each step of its
/// download (`download-big`, the landing among them), Hearth's rename
/// arriving at its new name (`rename`), and a share's folder made when
/// the share arrives (`mount`), and a conflict copy's creation
/// (`conflict-copy`, by `fault place-at-copy`: the engine chooses that
/// name in the step that makes it, so the runner works it out).
fn place_scenarios() -> Vec<(String, Scenario)> {
    // As `race_scenarios`: the ranges a large file comes down in.
    const BIG_STEPS: u32 = 8;
    // The word, the mount line, what is synced first, the act that makes
    // the engine plan the operation, the place, and the steps raced.
    let families: [(&str, &str, &str, &str, &str, u32); 5] = [
        ("mkdir", "", "", "web mkdir \"D/new\"\n", "D/new", 1),
        (
            "download",
            "",
            "",
            "web create \"D/n.txt\" c1\n",
            "D/n.txt",
            1,
        ),
        (
            "download-big",
            "",
            "",
            "web create \"D/big.bin\" c28\n",
            "D/big.bin",
            BIG_STEPS,
        ),
        (
            "rename",
            "",
            "web create \"D/f.txt\" c1\n",
            "web rename \"D/f.txt\" \"D/g.txt\"\n",
            "D/g.txt",
            1,
        ),
        (
            "mount",
            "mount \"Team\" trash=yes versions=no perms=31 at-start=no kind=share\n",
            "",
            "admin share-arrive \"Team\"\n",
            "Team",
            1,
        ),
    ];
    let mut out = Vec::new();
    for (word, mount, synced, act, place, steps) in families {
        for what in ["file", "folder"] {
            for n in 1..=steps {
                let text = format!(
                    "{}\nseed 0\ndevice \"Lap\" ext4 +0\n{mount}---\nweb mkdir \"D\"\n{synced}settle\nfault \"Lap\" place {what} \"{place}\" {n}\nrun 0\n{act}settle\n",
                    crate::scenario::HEADER
                );
                let name = if steps == 1 {
                    format!("races/place-{word}-{what}")
                } else {
                    format!("races/place-{word}-{what}-{n:02}")
                };
                out.push((
                    name,
                    Scenario::parse(&text).expect("the place scenarios parse"),
                ));
            }
        }
    }
    out
}

/// The races on the engine's local operations (the lead, 2026-12-04,
/// after the engine's re-review found two data-loss paths in this
/// window that no seed had met): a person's change to the item of a
/// local operation between the planning pass that made it and the step
/// that carries it out, `races/local-<operation>-<kind>[-then-scan]`.
/// The operations: Hearth's rename of a file and of a folder
/// (`move-file`, `move-folder`), a share's move (`move-mount`), Hearth's
/// delete of a file and of an empty folder (`delete-file`,
/// `remove-folder`), and the conflict copy's rename where both sides
/// edited (`conflict-aside`). Each with every kind that can act on such
/// an item, in both orders. An operation that makes an item (a folder
/// made, a new file's download) has nothing on the disk for a race to
/// change and is not here.
fn local_race_scenarios() -> Vec<(String, Scenario)> {
    use RaceKind::{Delete, Edit, Move, Remake, RemakeFull, Rename};
    const FILE: [RaceKind; 5] = [Edit, Rename, Move, Delete, Remake];
    const FOLDER: [RaceKind; 5] = [Rename, Move, Delete, Remake, RemakeFull];
    // The operation's word, what is synced before the race is armed, and
    // the act that makes the engine plan the operation.
    let families: [(&str, &str, &str, &[RaceKind]); 6] = [
        (
            "move-file",
            "web create \"D/f.txt\" c1\n",
            "web rename \"D/f.txt\" \"D/g.txt\"\n",
            &FILE,
        ),
        (
            "move-folder",
            "web mkdir \"D/sub\"\nweb create \"D/sub/f.txt\" c1\n",
            "web rename \"D/sub\" \"D/sub2\"\n",
            &FOLDER,
        ),
        (
            "move-mount",
            "web create \"Team/plan.txt\" c1\nweb create \"Team/theirs.txt\" c2\n",
            "admin mount-move \"Team\" \"Crew\"\n",
            &FOLDER,
        ),
        (
            "delete-file",
            "web create \"D/f.txt\" c1\n",
            "web delete \"D/f.txt\"\n",
            &FILE,
        ),
        (
            "remove-folder",
            "web mkdir \"D/sub\"\n",
            "web delete \"D/sub\"\n",
            &FOLDER,
        ),
        (
            "conflict-aside",
            "web create \"D/f.txt\" c1\n",
            "fault \"Lap\" offline\n\"Lap\" edit \"D/f.txt\" c2\nweb edit \"D/f.txt\" c3\nfault \"Lap\" online\n",
            &FILE,
        ),
    ];
    let mut out = Vec::new();
    for (word, synced, act, kinds) in families {
        let mount = if word == "move-mount" {
            "mount \"Team\" trash=yes versions=no perms=31 at-start=yes kind=share\n"
        } else {
            ""
        };
        for kind in kinds {
            for (tail, suffix) in [("", ""), (" then-scan", "-then-scan")] {
                let text = format!(
                    "{}\nseed 0\ndevice \"Lap\" ext4 +0\n{mount}---\nweb mkdir \"D\"\n{synced}settle\nfault \"Lap\" race {} 1{tail}\n{act}settle\n{}",
                    crate::scenario::HEADER,
                    kind.word(),
                    local_race_end(word, *kind)
                );
                let name = format!("races/local-{word}-{}{suffix}", kind.word());
                // Three scenes cannot happen in the `then-scan` order: the
                // engine's read of the change takes the operation away
                // before its step, so the order is never seen and the
                // fault would be reported as one that never happened.
                if [
                    "races/local-conflict-aside-delete-then-scan",
                    "races/local-move-mount-delete-then-scan",
                    "races/local-remove-folder-remake-full-then-scan",
                ]
                .contains(&name.as_str())
                {
                    continue;
                }
                out.push((
                    name,
                    Scenario::parse(&text).expect("the local race scenarios parse"),
                ));
            }
        }
    }
    // The conflict copy's creation: both sides edited the file, and the
    // person puts an item at the name the copy is about to get.
    for what in ["file", "folder"] {
        let text = format!(
            "{}\nseed 0\ndevice \"Lap\" ext4 +0\n---\nweb mkdir \"D\"\nweb create \"D/f.txt\" c1\nsettle\nfault \"Lap\" offline\n\"Lap\" edit \"D/f.txt\" c2\nweb edit \"D/f.txt\" c3\nfault \"Lap\" place-at-copy {what} \"D/f.txt\"\nfault \"Lap\" online\nsettle\n",
            crate::scenario::HEADER
        );
        out.push((
            format!("races/place-conflict-copy-{what}"),
            Scenario::parse(&text).expect("the place scenarios parse"),
        ));
    }
    out
}

/// The ends the lead ruled for the local races the engine once lost
/// (2026-12-04), as `expect` lines; the same in both orders. Every other
/// scene is held by the judges alone.
fn local_race_end(word: &str, kind: RaceKind) -> &'static str {
    match (word, kind) {
        // The rename and the edit both land on the entry.
        ("move-file", RaceKind::Edit) => {
            "expect hearth \"D/g.txt\" file c90000\nexpect device \"Lap\" \"D/g.txt\" file c90000\nexpect hearth \"D/f.txt\" absent\n"
        }
        // Plan 3.4 rule 2: a home folder made again at a known folder's
        // name keeps the node, so the person's new folder is the one
        // Hearth renamed, and their delete of the old file goes to Hearth:
        // as in the serial order "the person remakes, Hearth renames".
        ("move-folder", RaceKind::Remake) => {
            "expect hearth \"D/sub2\" folder\nexpect hearth \"D/sub2/f.txt\" absent\nexpect hearth \"D/sub\" absent\nexpect device \"Lap\" \"D/sub\" absent\n"
        }
        ("move-folder", RaceKind::RemakeFull) => {
            "expect hearth \"D/sub2/private.txt\" file c90000\nexpect device \"Lap\" \"D/sub2/private.txt\" file c90000\nexpect hearth \"D/sub2/f.txt\" absent\nexpect hearth \"D/sub\" absent\nexpect device \"Lap\" \"D/sub\" absent\n"
        }
        // The ruling of 2026-12-02: the share is listed
        // mount_root_missing, nothing goes into it and nothing is deleted
        // in it; the person's folder stays theirs.
        ("move-mount", RaceKind::Delete | RaceKind::Remake) => {
            "expect hearth \"Crew/plan.txt\" file c1\nexpect hearth \"Crew/theirs.txt\" file c2\nexpect never-sent \"Lap\" delete-file\nexpect never-sent \"Lap\" delete-folder\n"
        }
        ("move-mount", RaceKind::RemakeFull) => {
            "expect hearth \"Crew/plan.txt\" file c1\nexpect hearth \"Crew/theirs.txt\" file c2\nexpect hearth \"Crew/private.txt\" absent\nexpect never-sent \"Lap\" delete-file\nexpect never-sent \"Lap\" delete-folder\n"
        }
        _ => "",
    }
}

/// Every named scenario that is generated, not a file: the names corpus,
/// the rulings' families and the races'.
#[must_use]
pub fn generated_named() -> Vec<(String, Scenario)> {
    let mut all = names_scenarios();
    all.extend(ruling_scenarios());
    all.extend(race_scenarios());
    all
}

impl GenConfig {
    /// Small scenarios: fast, and readable when they fail.
    #[must_use]
    pub fn small() -> GenConfig {
        GenConfig {
            min_devices: 2,
            max_devices: 5,
            max_rounds: 3,
            max_ops: 12,
            corpus_percent: 25,
            fault_percent: 30,
            outside_percent: 15,
            read_only_percent: 10,
        }
    }
}

struct Gen {
    rng: SimRng,
    /// The stream of the outside storage and the read-only places, apart
    /// from `rng` (the module's invariants).
    extra: SimRng,
    /// The stream that picks `db-cut` or `store-cut` (the module's
    /// invariants).
    db_cut: SimRng,
    /// The stream that picks `watcher-miss` or `watcher-miss-entered`.
    entered: SimRng,
    cfg: GenConfig,
    corpus: Vec<String>,
    devices: Vec<String>,
    /// The shares (the operator's acts on a mount take the first).
    mounts: Vec<String>,
    /// The outside storage's path, when the run has one.
    outside: Option<String>,
    /// Names the far side's renames give (`far1`, `far2`, ...), counted
    /// apart from `next_name` so that the main stream's names stay.
    next_far: u32,
    /// Paths believed to exist (files and folders), by the generator's
    /// rough idea; acts on missing paths are skipped by the runner.
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
    next_name: u32,
    next_content: u32,
    ops: Vec<Op>,
}

/// A scenario from a seed.
#[must_use]
pub fn generate(seed: u64, cfg: &GenConfig) -> Scenario {
    let mut g = Gen {
        rng: SimRng::split(seed, "generate"),
        extra: SimRng::split(seed, "generate:extra"),
        db_cut: SimRng::split(seed, "generate:db-cut"),
        entered: SimRng::split(seed, "generate:watcher-miss-entered"),
        cfg: cfg.clone(),
        corpus: corpus_names(),
        devices: Vec::new(),
        mounts: Vec::new(),
        outside: None,
        next_far: 0,
        files: BTreeSet::new(),
        folders: BTreeSet::new(),
        next_name: 0,
        next_content: 0,
        ops: Vec::new(),
    };
    let names = ["Lap", "Desk", "Work", "Old", "Tab"];
    let n_dev = crate::index_of(g.rng.range(
        cfg.min_devices.max(1) as u64,
        cfg.max_devices.clamp(1, names.len()) as u64,
    ));
    let mut devices = Vec::new();
    for name in names.iter().take(n_dev) {
        // FAT is refused as a sync root by default (plan 3.7): no device
        // of a generated run is one (review N17). The names corpus still
        // syncs every name to FAT (`names_scenarios`).
        let volume = *g.rng.pick(&ROOT_VOLUMES).unwrap_or(&VolumeKind::Ext4);
        let utc_offset = *g
            .rng
            .pick(&[0i64, 3600, -18_000, 19_800, 46_800])
            .unwrap_or(&0);
        devices.push(DeviceSpec {
            name: (*name).to_owned(),
            volume,
            utc_offset,
        });
        g.devices.push((*name).to_owned());
    }
    let mut mounts = Vec::new();
    if g.rng.chance(35) {
        let perms = *g.rng.pick(&[31u32, 31, 15, 7, 5, 1]).unwrap_or(&31);
        let at_start = g.rng.chance(80);
        mounts.push(MountSpec {
            path: "Team".into(),
            kind: StorageKind::Share,
            trash: g.rng.chance(70),
            versions: g.rng.chance(70),
            perms,
            at_start,
        });
        g.mounts.push("Team".into());
        if at_start {
            g.folders.insert("Team".into());
        }
    }
    // Storage outside the primary store (sync-api.md 4, plan 4.3): moves
    // across its edge a copy and a delete, its far side seen only at
    // Hearth's scan. Hearth says to ask about it; most devices' people
    // allow it after the first settle, some never. With and without a
    // trash and versions: R56 (2026-12-06) keeps the computer's trash
    // there for what Hearth replaces without versions or removes without
    // a trash, and follows Hearth otherwise.
    if g.extra.chance(cfg.outside_percent) {
        let kind = if g.extra.chance(50) {
            StorageKind::External
        } else {
            StorageKind::Remote
        };
        mounts.push(MountSpec {
            path: "Ext".into(),
            kind,
            trash: g.extra.chance(50),
            versions: g.extra.chance(50),
            perms: 31,
            at_start: true,
        });
        g.outside = Some("Ext".into());
        g.folders.insert("Ext".into());
    }
    // A few things on Hearth to start from.
    for _ in 0..g.rng.range(0, 4) {
        g.web_seed();
    }
    g.ops.push(Op::Settle);
    if let Some(ext) = g.outside.clone() {
        for d in g.devices.clone() {
            if g.extra.chance(80) {
                g.ops.push(Op::AllowMount {
                    device: d,
                    path: ext.clone(),
                });
            }
        }
    }
    let rounds = g.rng.range(1, cfg.max_rounds.max(1) as u64);
    for _ in 0..rounds {
        g.round();
        g.ops.push(Op::Settle);
    }
    Scenario {
        seed,
        devices,
        mounts,
        ops: g.ops,
        acts_may_fail: false,
        // Half the generated runs have Hearth offer block transfer. Drawn
        // from a stream of its own, so a seed's acts are what they were
        // before the choice existed.
        blocks: SimRng::split(seed, "generate:blocks").chance(50),
        // And half have it offer batches of small files (contract 22), by
        // a stream of its own for the same reason: the other half keeps
        // an older Hearth's one request a file under the same engine.
        batch: SimRng::split(seed, "generate:batch").chance(50),
    }
}

impl Gen {
    fn name(&mut self) -> String {
        if self.rng.chance(self.cfg.corpus_percent)
            && let Some(n) = self.rng.pick(&self.corpus).cloned()
        {
            return n;
        }
        self.next_name += 1;
        // R21: about one name in twelve is one the default ignore rules
        // match or one of the engine's own, so that creations, and the
        // renames that take a name from this same pool, go into and out
        // of ignored names on the devices and on Hearth.
        if self.rng.chance(8) {
            let n = self.next_name;
            return match self.rng.below(5) {
                0 => format!("n{n}.tmp"),
                1 => format!("~$n{n}.docx"),
                2 => "Thumbs.db".to_owned(),
                3 => ".DS_Store".to_owned(),
                _ => format!("n{n}.hearthtmp"),
            };
        }
        let ext = *self
            .rng
            .pick(&["txt", "pdf", "md", "jpg", ""])
            .unwrap_or(&"");
        if ext.is_empty() {
            format!("n{}", self.next_name)
        } else {
            format!("n{}.{ext}", self.next_name)
        }
    }

    fn content(&mut self) -> String {
        if self.rng.chance(4) {
            return "c0".into();
        }
        self.next_content += 1;
        format!("c{}", self.next_content)
    }

    fn folder(&mut self) -> String {
        let all: Vec<String> = std::iter::once(String::new())
            .chain(self.folders.iter().cloned())
            .collect();
        self.rng.pick(&all).cloned().unwrap_or_default()
    }

    fn join(parent: &str, name: &str) -> String {
        if parent.is_empty() {
            name.to_owned()
        } else {
            format!("{parent}/{name}")
        }
    }

    fn side(&mut self) -> Side {
        if self.rng.chance(30) {
            Side::Web
        } else {
            Side::Device(self.rng.pick(&self.devices).cloned().unwrap_or_default())
        }
    }

    /// A person's act, left out when it is a device's in the engine's
    /// own folder (`in_engine_folder`; quick seeds 20172 and 20342 on
    /// 2f0eff8 had a person retype that folder, or copy a file into it,
    /// and the world's R52 judge took the file there for a copy the
    /// engine kept).
    fn person(&mut self, side: Side, act: Act) {
        if matches!(side, Side::Device(_)) && act_paths(&act).iter().any(|p| in_engine_folder(p)) {
            return;
        }
        self.ops.push(Op::Person { side, act });
    }

    fn web_seed(&mut self) {
        let parent = self.folder();
        let name = self.name();
        let path = Gen::join(&parent, &name);
        if self.rng.chance(40) {
            self.person(Side::Web, Act::Mkdir { path: path.clone() });
            self.folders.insert(path);
        } else {
            let content = self.content();
            self.person(
                Side::Web,
                Act::Create {
                    path: path.clone(),
                    content,
                },
            );
            self.files.insert(path);
        }
    }

    fn any_file(&mut self) -> Option<String> {
        let v: Vec<String> = self.files.iter().cloned().collect();
        self.rng.pick(&v).cloned()
    }

    fn any_item(&mut self) -> Option<String> {
        let v: Vec<String> = self
            .files
            .iter()
            .chain(self.folders.iter())
            .filter(|p| !self.mounts.contains(p) && self.outside.as_ref() != Some(*p))
            .cloned()
            .collect();
        self.rng.pick(&v).cloned()
    }

    fn forget(&mut self, path: &str) {
        let pre = format!("{path}/");
        self.files.retain(|p| p != path && !p.starts_with(&pre));
        self.folders.retain(|p| p != path && !p.starts_with(&pre));
    }

    fn round(&mut self) {
        // Some devices start the round offline, so their changes meet the
        // others' at once.
        let offline: Vec<String> = self
            .devices
            .iter()
            .filter(|_| self.rng.chance(20))
            .cloned()
            .collect();
        for d in &offline {
            self.ops.push(Op::Fault {
                device: d.clone(),
                fault: Fault::Offline,
            });
        }
        self.read_only_place();
        let n = self.rng.range(1, self.cfg.max_ops as u64);
        for _ in 0..n {
            if self.rng.chance(self.cfg.fault_percent) {
                self.fault();
            } else {
                self.act();
            }
        }
        self.far_side();
        for d in offline {
            self.ops.push(Op::Fault {
                device: d,
                fault: Fault::Online,
            });
        }
    }

    /// In some rounds, from the extra stream: a place on one device that
    /// may be read and not written (`fault read-only`: a folder without
    /// write permission, a volume mounted read-only; `Fs::may_write_in`
    /// answers false there), for the round; the settle lifts it.
    fn read_only_place(&mut self) {
        if !self.extra.chance(self.cfg.read_only_percent) {
            return;
        }
        let items: Vec<String> = self.files.iter().chain(&self.folders).cloned().collect();
        let (Some(d), Some(p)) = (
            self.extra.pick(&self.devices).cloned(),
            self.extra.pick(&items).cloned(),
        ) else {
            return;
        };
        self.ops.push(Op::Fault {
            device: d,
            fault: Fault::ReadOnly(p),
        });
    }

    /// At the end of a round of a run with an outside storage, from the
    /// extra stream: an item in it renamed on its far side, behind
    /// Hearth's back (sync-api.md 4), and sometimes Hearth's scan before
    /// the settle (which scans as well), so that the devices meet the
    /// far side's change in the middle of their work.
    fn far_side(&mut self) {
        let Some(ext) = self.outside.clone() else {
            return;
        };
        let inside: Vec<String> = self
            .files
            .iter()
            .chain(&self.folders)
            .filter(|p| p.starts_with(&format!("{ext}/")))
            .cloned()
            .collect();
        if self.extra.chance(30)
            && let Some(from) = self.extra.pick(&inside).cloned()
        {
            self.next_far += 1;
            let parent = from.rsplit_once('/').map_or("", |(a, _)| a);
            let to = Gen::join(parent, &format!("far{}", self.next_far));
            let was_folder = self.folders.contains(&from);
            self.forget(&from);
            if was_folder {
                self.folders.insert(to.clone());
            } else {
                self.files.insert(to.clone());
            }
            self.ops.push(Op::Admin(Admin::BackendRename(from, to)));
        }
        if self.extra.chance(30) {
            self.ops.push(Op::Admin(Admin::Scan));
        }
    }

    #[allow(clippy::too_many_lines)] // one arm per kind of act a person can do; splitting it would scatter the weights
    fn act(&mut self) {
        let side = self.side();
        match self.rng.below(14) {
            0..=3 => {
                let parent = self.folder();
                let name = self.name();
                let path = Gen::join(&parent, &name);
                let content = self.content();
                self.person(
                    side,
                    Act::Create {
                        path: path.clone(),
                        content,
                    },
                );
                self.files.insert(path);
            }
            4..=6 => {
                if let Some(path) = self.any_file() {
                    let content = self.content();
                    self.person(side, Act::Edit { path, content });
                }
            }
            7 => {
                // The same file changed on two sides.
                if let Some(path) = self.any_file() {
                    let (a, b) = (self.content(), self.content());
                    let other = self.side();
                    self.person(
                        side,
                        Act::Edit {
                            path: path.clone(),
                            content: a,
                        },
                    );
                    if self.rng.chance(25) {
                        self.person(other, Act::Delete { path });
                    } else {
                        self.person(other, Act::Edit { path, content: b });
                    }
                }
            }
            8 => {
                let parent = self.folder();
                let name = self.name();
                let path = Gen::join(&parent, &name);
                self.person(side, Act::Mkdir { path: path.clone() });
                self.folders.insert(path);
            }
            9 => {
                if let Some(path) = self.any_item() {
                    self.person(side, Act::Delete { path: path.clone() });
                    self.forget(&path);
                }
            }
            10 | 11 => {
                if let Some(from) = self.any_item() {
                    let to = if self.rng.chance(30) {
                        // Case-only rename.
                        let (p, n) = from
                            .rsplit_once('/')
                            .map_or(("", from.as_str()), |(a, b)| (a, b));
                        let flipped: String = n
                            .chars()
                            .map(|c| {
                                if c.is_lowercase() {
                                    c.to_uppercase().next().unwrap_or(c)
                                } else {
                                    c.to_lowercase().next().unwrap_or(c)
                                }
                            })
                            .collect();
                        Gen::join(p, &flipped)
                    } else {
                        let parent = self.folder();
                        let name = self.name();
                        Gen::join(&parent, &name)
                    };
                    if !to.starts_with(&format!("{from}/")) {
                        let was_folder = self.folders.contains(&from);
                        self.person(
                            side,
                            Act::Rename {
                                from: from.clone(),
                                to: to.clone(),
                            },
                        );
                        self.forget(&from);
                        if was_folder {
                            self.folders.insert(to)
                        } else {
                            self.files.insert(to)
                        };
                    }
                }
            }
            12 => {
                if let Some(from) = self.any_file() {
                    let parent = self.folder();
                    let name = self.name();
                    let to = Gen::join(&parent, &name);
                    self.person(
                        side,
                        Act::Copy {
                            from,
                            to: to.clone(),
                        },
                    );
                    self.files.insert(to);
                }
            }
            _ => {
                if let Some(path) = self.any_item() {
                    let content = self.content();
                    let was_folder = self.folders.contains(&path);
                    self.person(
                        side,
                        Act::Retype {
                            path: path.clone(),
                            content,
                        },
                    );
                    self.forget(&path);
                    if was_folder {
                        self.files.insert(path)
                    } else {
                        self.folders.insert(path)
                    };
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)] // one arm per fault the generator draws
    fn fault(&mut self) {
        let Some(d) = self.rng.pick(&self.devices).cloned() else {
            return;
        };
        let n = self.rng.small(1, 12);
        let fault = match self.rng.below(35) {
            0 | 1 => Fault::Drop(n),
            2 => Fault::Stall(n),
            3 | 4 => Fault::LoseAnswer(n),
            5 | 6 => Fault::Crash(n * 3),
            7 | 8 => Fault::PowerCut(n * 3),
            // Half the database's faults cut the power just after a
            // commit not yet durable, the window a cut at a disk call never
            // meets while the engine keeps its boundary (`SimStore`).
            9 if self.db_cut.chance(50) => Fault::DbCut(n),
            9 => Fault::StoreCut(n),
            // Half the deaths at a request are power cuts (review P8).
            10 if self.rng.chance(50) => Fault::PowerCutAtRequest(n),
            10 => Fault::KillAtRequest(n),
            11 => Fault::Throttle(n),
            12 => Fault::ServerError(n),
            13 => Fault::Unavailable(n),
            14 => Fault::Duplicate(n),
            15 => Fault::Corrupt(self.rng.small(1, 3)),
            16 => Fault::Bitrot(n),
            17 => Fault::Skew(
                *self
                    .rng
                    .pick(&[3600i64, -7200, 86_400 * 365 * 3, -86_400 * 30])
                    .unwrap_or(&3600),
            ),
            18 => Fault::WatcherOverflow,
            19 if self.entered.chance(50) => Fault::WatcherMissEntered,
            19 => Fault::WatcherMiss,
            20 => {
                // The root goes, or an empty folder without the marker
                // takes its place, and it comes back. The watcher
                // overflows meanwhile, so the engine reads the root while
                // it is not there (I6; review N34).
                let gone = if self.rng.below(2) == 0 {
                    Fault::RootVanish
                } else {
                    Fault::RootReplaced
                };
                self.ops.push(Op::Fault {
                    device: d.clone(),
                    fault: gone,
                });
                self.ops.push(Op::Fault {
                    device: d.clone(),
                    fault: Fault::WatcherOverflow,
                });
                self.ops.push(Op::Run(self.rng.small(0, 20)));
                Fault::RootBack
            }
            21 => Fault::DbDeleted,
            22 => Fault::DiskFull(n),
            23 => match self.any_item() {
                Some(p) => Fault::Deny(p),
                None => Fault::Drop(n),
            },
            24 => match self.any_file() {
                Some(p) => Fault::InUse(p),
                None => Fault::Drop(n),
            },
            25 => Fault::Draining(n),
            26 => Fault::CorruptUpload(self.rng.small(1, 3)),
            27 => match self.any_file() {
                Some(p) => {
                    let c = self.content();
                    Fault::ChangeDuringRead(p, c)
                }
                None => Fault::Drop(n),
            },
            28 => {
                // Hearth stops serving the device; then serves it again
                // and the person connects again.
                let how = self
                    .rng
                    .pick(&[
                        Fault::SignedOut,
                        Fault::Revoked,
                        Fault::ClientRefused,
                        Fault::AccountDisabled,
                        Fault::ApiUnsupported,
                    ])
                    .cloned()
                    .unwrap_or(Fault::SignedOut);
                self.ops.push(Op::Fault {
                    device: d.clone(),
                    fault: how,
                });
                self.ops.push(Op::Run(self.rng.small(5, 40)));
                self.ops.push(Op::Fault {
                    device: d.clone(),
                    fault: Fault::Served,
                });
                self.ops.push(Op::Confirm { device: d });
                return;
            }
            29 => {
                // Another volume answers at the root's path for a while.
                self.ops.push(Op::Fault {
                    device: d.clone(),
                    fault: Fault::VolumeChanged,
                });
                self.ops.push(Op::Fault {
                    device: d.clone(),
                    fault: Fault::WatcherOverflow,
                });
                self.ops.push(Op::Run(self.rng.small(0, 20)));
                Fault::RootBack
            }
            // N35: a person's change between an operation's planning and
            // its step, of any kind, at one of the next few such steps.
            31 | 32 => {
                let kind = *self.rng.pick(&RaceKind::ALL).unwrap_or(&RaceKind::Edit);
                let at = self.rng.small(1, 4);
                let order = if self.rng.chance(50) {
                    RaceOrder::ThenScan
                } else {
                    RaceOrder::Late
                };
                Fault::Race(kind, at, order)
            }
            // R1's quiet day on the machine's time on: a reboot whose time
            // off is short, an hour, or more than a day.
            33 => Fault::Reboot(*self.rng.pick(&[60u32, 3_600, 90_000]).unwrap_or(&60)),
            // Plan 3.4 rule 3: the next item made takes the number of the
            // one removed last, so only its birth time tells them apart.
            34 => Fault::ReuseNumber,
            _ => return self.admin(),
        };
        self.ops.push(Op::Fault { device: d, fault });
    }

    #[allow(clippy::too_many_lines)] // one arm per operator act
    fn admin(&mut self) {
        let a = match self.rng.below(19) {
            0 => Admin::Restart,
            // R37: removed, or of another kind, behind Hearth's back.
            15 => match self.any_item() {
                Some(p) => {
                    self.forget(&p);
                    Admin::BackendDelete(p)
                }
                None => Admin::Restart,
            },
            16 => match self.any_item() {
                Some(p) => {
                    let c = self.content();
                    let was_folder = self.folders.contains(&p);
                    self.forget(&p);
                    if was_folder {
                        self.files.insert(p.clone())
                    } else {
                        self.folders.insert(p.clone())
                    };
                    Admin::BackendRetype(p, c)
                }
                None => Admin::Restart,
            },
            // R31: a storage is down for a while, a share's or home's.
            17 => {
                let m = match self.mounts.first().cloned() {
                    Some(m) if self.rng.chance(70) => m,
                    _ => String::new(),
                };
                self.ops.push(Op::Admin(Admin::StorageDown(m.clone())));
                self.ops.push(Op::Run(self.rng.small(1, 40)));
                Admin::StorageUp(m)
            }
            // R30: the owner renames the shared folder's top.
            18 => match self.mounts.first().cloned() {
                Some(m) => {
                    self.next_name += 1;
                    Admin::ShareTopRename(m, format!("top{}", self.next_name))
                }
                None => Admin::Restart,
            },
            1 => Admin::CursorExpire,
            2 => Admin::EmptyTrash,
            3 => match self.any_item() {
                Some(p) => Admin::Refuse(
                    p,
                    *self
                        .rng
                        .pick(&[
                            RefuseCode::Locked,
                            RefuseCode::Quota,
                            RefuseCode::Virus,
                            RefuseCode::Forbidden,
                            RefuseCode::ScanUnavailable,
                        ])
                        .unwrap_or(&RefuseCode::Locked),
                ),
                None => Admin::Restart,
            },
            4 => match self.any_file() {
                Some(p) => {
                    let c = self.content();
                    self.ops.push(Op::Admin(Admin::BackendChange(p, c)));
                    Admin::HashAll
                }
                None => Admin::Restart,
            },
            5 => Admin::Quota(self.rng.range(2_000, 200_000)),
            6 => match self.mounts.first().cloned() {
                Some(m) => {
                    let leave = self.rng.chance(50);
                    if leave {
                        Admin::ShareLeave(m)
                    } else {
                        Admin::ShareArrive(m)
                    }
                }
                None => Admin::CursorExpire,
            },
            // A restore, or (contract (l), E30) one that lands between a
            // device's plan of a write and its arrival: the device's
            // epochs are then stale, and the write must be refused.
            7 => {
                if let Some(d) = self.rng.pick(&self.devices.clone()).cloned()
                    && self.rng.chance(50)
                {
                    self.ops.push(Op::Fault {
                        device: d,
                        fault: Fault::RestoreUnderWrite,
                    });
                    // The restore comes with the device's next write: the
                    // person's "go on" to the mass change it may bring,
                    // as after any restore.
                    for d in self.devices.clone() {
                        self.ops.push(Op::Confirm { device: d });
                    }
                    return;
                }
                Admin::Restore
            }
            // A database put back by hand: found by the guard within its
            // minute, or (review N10) in a way it never finds.
            8 => {
                if self.rng.below(3) == 0 {
                    Admin::RestoreUnseen
                } else {
                    Admin::RestoreByHand
                }
            }
            // Days pass: the holding time, an upload session's life, the
            // slow timers (finding 22 of the review).
            9 => Admin::Wait(
                *self
                    .rng
                    .pick(&[3_700, 22_000, 90_000, 700_000, 2_700_000])
                    .unwrap_or(&3_700),
            ),
            10 => match self.any_item() {
                Some(p) => {
                    self.files.remove(&p);
                    self.folders.remove(&p);
                    self.ops.push(Op::Person {
                        side: Side::Web,
                        act: Act::Delete { path: p.clone() },
                    });
                    self.ops.push(Op::Run(self.rng.small(0, 30)));
                    self.ops.push(Op::Person {
                        side: Side::Web,
                        act: Act::Restore { path: p },
                    });
                    return;
                }
                None => Admin::Restart,
            },
            11 => match self.mounts.first().cloned() {
                Some(m) => Admin::SharePerms(m, *self.rng.pick(&[1u32, 7, 15, 31]).unwrap_or(&1)),
                None => Admin::Restart,
            },
            12 => {
                self.ops.push(Op::Admin(Admin::Maintenance(true)));
                self.ops.push(Op::Run(self.rng.small(1, 30)));
                Admin::Maintenance(false)
            }
            13 => {
                // A rebuilt, empty instance: every device pauses and asks.
                self.ops.push(Op::Admin(Admin::NewInstanceEmpty));
                for d in self.devices.clone() {
                    self.ops.push(Op::Run(40));
                    self.ops.push(Op::Confirm { device: d });
                }
                self.files.clear();
                let keep: BTreeSet<String> = self.mounts.iter().cloned().collect();
                self.folders.retain(|f| keep.contains(f));
                return;
            }
            _ => {
                // A rebuilt instance: every device pauses and asks.
                self.ops.push(Op::Admin(Admin::NewInstance));
                for d in self.devices.clone() {
                    self.ops.push(Op::Run(40));
                    self.ops.push(Op::Confirm { device: d });
                }
                return;
            }
        };
        // A restore puts Hearth back by a day's work: every device may see
        // that as a mass change and pause (R1; each pause is still judged
        // due). The person's "go on" stands until the next settle
        // (quick seeds 20, 119, 147 on sim-fix 0c6c53d ended unconfirmed).
        let restore = matches!(a, Admin::Restore | Admin::RestoreUnseen);
        self.ops.push(Op::Admin(a));
        if restore {
            for d in self.devices.clone() {
                self.ops.push(Op::Confirm { device: d });
            }
        }
    }
}

/// Every path an act names.
fn act_paths(act: &Act) -> Vec<&str> {
    match act {
        Act::Create { path, .. }
        | Act::Edit { path, .. }
        | Act::Mkdir { path }
        | Act::Delete { path }
        | Act::Retype { path, .. }
        | Act::Touch { path, .. }
        | Act::Symlink { path, .. }
        | Act::Restore { path } => vec![path.as_str()],
        Act::Rename { from, to } | Act::Copy { from, to } => vec![from.as_str(), to.as_str()],
    }
}

/// Whether a scenario path is at or below `.hearthsync` at a device's
/// sync root, the engine's own folder there. Compared without case: on a
/// volume that ignores case (APFS, HFS+, NTFS, as most roots are) a case
/// flip of the name, which the generator's case-only renames make, is the
/// same folder.
fn in_engine_folder(path: &str) -> bool {
    path.split('/')
        .next()
        .is_some_and(|first| first.eq_ignore_ascii_case(hearth_sync_core::names::ENGINE_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_scenario_and_text_round_trips() {
        for seed in 0..50 {
            let a = generate(seed, &GenConfig::small());
            assert_eq!(a, generate(seed, &GenConfig::small()));
            assert_eq!(Scenario::parse(&a.to_text()).unwrap(), a);
        }
        assert!(corpus_names().len() > 40);
    }

    /// A restore may make every device pause for a mass change (R1), so
    /// every generated restore is followed by a `confirm` for each
    /// device (quick seeds 20, 119, 147 on sim-fix 0c6c53d).
    #[test]
    fn every_generated_restore_is_confirmed_by_every_device() {
        let mut restores = 0;
        for seed in 0..400 {
            let sc = generate(seed, &GenConfig::small());
            for (i, op) in sc.ops.iter().enumerate() {
                if !matches!(op, Op::Admin(Admin::Restore | Admin::RestoreUnseen)) {
                    continue;
                }
                restores += 1;
                let confirmed: Vec<&String> = sc.ops[i + 1..]
                    .iter()
                    .map_while(|o| match o {
                        Op::Confirm { device } => Some(device),
                        _ => None,
                    })
                    .collect();
                assert_eq!(confirmed.len(), sc.devices.len(), "seed {seed}");
            }
        }
        assert!(
            restores > 0,
            "no seed of 400 restores: the test tests nothing"
        );
    }

    /// A device's person never acts in the engine's own folder at the
    /// root, while the web does use the name (the corpus has it).
    #[test]
    fn no_device_act_is_in_the_engine_folder() {
        let mut on_web = 0;
        for seed in 0..400 {
            let sc = generate(seed, &GenConfig::small());
            for op in &sc.ops {
                let Op::Person { side, act } = op else {
                    continue;
                };
                let inside = act_paths(act).iter().any(|p| in_engine_folder(p));
                match side {
                    Side::Device(d) => assert!(!inside, "seed {seed}: {d} {act:?}"),
                    Side::Web => on_web += usize::from(inside),
                }
            }
        }
        assert!(
            on_web > 0,
            "the web never used the name: the test tests nothing"
        );
        assert!(in_engine_folder(".HearthSync/n2"));
        assert!(!in_engine_folder("d/.hearthsync"));
    }
}
