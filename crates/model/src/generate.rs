//! The scenario generator: from a seed, a random scenario weighted
//! toward the cases that break sync engines (sync.md 7.2 "Generation",
//! 7.3 "Faults injected", 7.7 the names).
//!
//! It keeps a rough picture of the person's tree (Hearth's names, as if
//! every change synced at once) only to choose targets that probably
//! exist; an act whose target is gone when it runs is skipped, so the
//! picture does not need to be exact. The weights are in [`WEIGHTS`],
//! one table, and docs/model.md shows them.
//!
//! Invariants of this module:
//!
//! - A seed and a configuration give one scenario, on every machine and
//!   for ever: the only randomness is [`Rng`], and no map with a random
//!   order is walked.
//! - Every scenario ends in `settle`, and every `settle` is preceded by
//!   every device's confirmation, twice as many times over as there are
//!   devices and sides of mounts (one device's confirmed plan may pause
//!   the next, and a pause names exactly its crossings, MR2). The mass-change
//!   count runs across settled points until a confirmation (the lead's
//!   ruling R1W), so any round may bring the pause: a few deletes or
//!   edits added to what earlier rounds counted, beside the mass
//!   patterns, a folder deleted or made a file, a restore and a replaced
//!   root. A confirmation answers only a pause the device shows, so one
//!   too many lets nothing through (the mass-change check holds a runner
//!   to that); every device is online before those confirmations (a
//!   device shows its pause only online).
//! - A root that vanished is back before the round's `settle`.

use crate::apply::{Namespace, apply_act};
use crate::corpus::{CLASH_PAIRS, NAMES, long_names};
use crate::name::Volume;
use crate::rng::Rng;
use crate::scenario::{Act, AdminOp, DeviceSpec, FaultOp, MountSpec, Op, Scenario, Side};
use crate::tree::{IdTree, NodeId, ROOT, is_within};

/// Settings of a generated scenario.
#[derive(Debug, Clone)]
pub struct GenConfig {
    /// At most this many devices (at least one).
    pub max_devices: usize,
    /// At most this many rounds, each ending in `settle`.
    pub max_rounds: usize,
    /// At most this many patterns in a round.
    pub max_patterns: usize,
    /// Percent of new names taken from the nasty-names corpus.
    pub corpus_percent: u32,
}

impl GenConfig {
    /// Small scenarios: fast to run, easy to read when they fail.
    #[must_use]
    pub fn small() -> Self {
        GenConfig {
            max_devices: 3,
            max_rounds: 4,
            max_patterns: 10,
            corpus_percent: 35,
        }
    }
}

/// The patterns the generator chooses from, one per kind of trouble.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pattern {
    /// A new file.
    Create,
    /// New content for a file.
    Edit,
    /// A new folder.
    Mkdir,
    /// A rename in place.
    Rename,
    /// A move to another folder.
    Move,
    /// A rename that changes only the case of letters.
    CaseRename,
    /// A delete.
    Delete,
    /// A copy.
    Copy,
    /// A file becomes a folder or the reverse.
    Retype,
    /// A delete, then a new item at the same name.
    DeleteRecreate,
    /// An edit, a fault on the upload, another edit.
    EditDuringUpload,
    /// Two sides edit one file.
    ConcurrentEdit,
    /// A rename of the top of a deep folder chain.
    DeepRename,
    /// Two names one device would hold as one.
    ClashPair,
    /// A network or process fault.
    Fault,
    /// The root vanishing or replaced, the database deleted, a denied path.
    HeavyFault,
    /// Something the server or its operator does.
    Admin,
    /// A delete of many files at once.
    MassDelete,
    /// Many files overwritten at once (sync.md 3.17, R1: "ten thousand
    /// files encrypted by malware ... arrive as ten thousand edits").
    MassOverwrite,
    /// A change on Hearth's backend behind its back: an edit, a removal,
    /// a change of kind (R37, R52).
    Backend,
    /// Two names swapped, or three rotated, on a device in one go (R53).
    Swap,
}

/// The weights of the patterns. Weighted toward edits and conflicts, and
/// toward the nasty cases (concurrent edits, delete-then-recreate, names).
pub const WEIGHTS: &[(Pattern, u32)] = &[
    (Pattern::Create, 12),
    (Pattern::Edit, 12),
    (Pattern::Mkdir, 5),
    (Pattern::Rename, 6),
    (Pattern::Move, 5),
    (Pattern::CaseRename, 3),
    (Pattern::Delete, 7),
    (Pattern::Copy, 2),
    (Pattern::Retype, 3),
    (Pattern::DeleteRecreate, 4),
    (Pattern::EditDuringUpload, 3),
    (Pattern::ConcurrentEdit, 8),
    (Pattern::DeepRename, 2),
    (Pattern::ClashPair, 3),
    (Pattern::Fault, 12),
    (Pattern::HeavyFault, 3),
    (Pattern::Admin, 4),
    (Pattern::MassDelete, 1),
    (Pattern::MassOverwrite, 1),
    (Pattern::Backend, 3),
    (Pattern::Swap, 2),
];

const DEVICE_NAMES: &[&str] = &[
    "Lap",
    "Desk",
    "Phone-1",
    "My:PC|with a name over thirty characters",
];
// (At most three devices are generated, so the fourth name is only ever
// the first device's.)
const OFFSETS: &[i64] = &[0, 3600, -18_000, 19_800, 46_800];
const MOUNT: &str = "Team";
/// The second share (the review's note 36): R1's count per mount across
/// two shares, and moves between two mounts.
const SECOND_MOUNT: &str = "Club";
/// A third share, named as contract (o) numbers a mount placed where home
/// holds `Team`: a departed folder of it may meet `Team` arriving at its
/// place (the third review's finding 6).
const NUMBERED_MOUNT: &str = "Team (2)";
/// Storage outside the primary store (sync-api 4, `external` or `remote`;
/// plan 4.3), with and without a trash and versions: R56 keeps the
/// computer's trash there for what Hearth replaces without versions or
/// removes without a trash (the thirteenth review's finding 6: no
/// generated run reached R56).
const OUTSIDE_MOUNT: &str = "Ext";

/// The generator's working state.
struct Gen {
    rng: Rng,
    cfg: GenConfig,
    world: IdTree,
    next_id: NodeId,
    content: u64,
    names: u64,
    ops: Vec<Op>,
    devices: Vec<String>,
    /// The scenario's mounts by path, each with whether it is the
    /// person's now.
    mounts: Vec<(String, bool)>,
    /// A stream of its own for the second mount's choices, so that adding
    /// it left every scenario without one as it was (the seed archive's
    /// numbers keep their scenarios).
    second: Rng,
    /// A stream of its own for what came after the second mount (the
    /// mounts' kinds, plan 4.3; files in use, sync.md 3.10), so that
    /// adding them left every other choice of a scenario as it was.
    third: Rng,
    /// A stream of its own for the simulator's two words taken in after
    /// that (`root-vanish-at`, `edit-after-rename`), so that adding them
    /// left every other choice of a scenario as it was.
    fourth: Rng,
    /// A stream of its own for the mount rulings and the contract changes
    /// taken in after that (the third review's finding 12: a home entry
    /// holding a mount's name, a device's folder at an arriving mount's
    /// place, a mount's change of path, a departed folder meeting another
    /// mount; contract (p)'s policy), so that adding them left every other
    /// choice of a scenario as it was.
    fifth: Rng,
    /// A stream of its own for the outside storage ([`OUTSIDE_MOUNT`]),
    /// so that adding it left every scenario that does not draw it as it
    /// was.
    sixth: Rng,
    /// The outside storage's path in the person's tree now, when the
    /// scenario has one (it follows `admin mount-move`). Not among
    /// `mounts`: it never leaves or arrives, and no person's move crosses
    /// its edge ([`Gen::crosses_outside`]).
    outside: Option<String>,
    /// Files made in use in this round, (device, path): each ends before
    /// the round's `settle` or lasts on, by a draw of `third`.
    in_use_now: Vec<(String, String)>,
    /// Roots made to vanish in this round, to come back before the next
    /// `settle` (seed 2552: a mass pattern's own settle came while a root
    /// was away, and its confirmation answered nothing).
    away: Vec<String>,
    /// Devices a fault op took offline and none brought back yet (in name
    /// order): brought back before a round's confirmations.
    offline_now: std::collections::BTreeSet<String>,
    /// The picture as of the last `settle`: what `admin restore` brings
    /// Hearth back to (seed 6756: a folder made a file, then restored,
    /// held its sixty files again, and their delete went unconfirmed).
    at_settle: IdTree,
}

/// A random scenario for `seed`.
#[must_use]
pub fn generate(seed: u64, cfg: &GenConfig) -> Scenario {
    let mut g = Gen {
        rng: Rng::new(seed),
        cfg: cfg.clone(),
        world: IdTree::new(),
        next_id: 1,
        content: 0,
        names: 0,
        ops: Vec::new(),
        devices: Vec::new(),
        mounts: Vec::new(),
        second: Rng::new(seed ^ 0x5ec0_0d00_c1b0),
        third: Rng::new(seed ^ 0x0001_15e0_f11e),
        fourth: Rng::new(seed ^ 0x00f0_0e7e_d1a7),
        fifth: Rng::new(seed ^ 0x0f1f_7e5e_a5e5),
        sixth: Rng::new(seed ^ 0x0e47_0b5d_e0ff),
        outside: None,
        in_use_now: Vec::new(),
        away: Vec::new(),
        offline_now: std::collections::BTreeSet::new(),
        at_settle: IdTree::new(),
    };
    let n_devices = 1 + g.rng.below(cfg.max_devices.max(1));
    let mut devices = Vec::new();
    for (i, name) in DEVICE_NAMES.iter().take(n_devices).enumerate() {
        let volume = match g.rng.weighted(&[3, 2, 1, 3, 1]) {
            Some(v) => Volume::ALL[v],
            None => Volume::Ext4,
        };
        let offset = *g.rng.pick(OFFSETS).unwrap_or(&0);
        // The first device sometimes has the long, odd name that conflict
        // copy names must clean and cut (3.5.1).
        let name = if i == 0 && g.rng.chance(10) {
            DEVICE_NAMES[3]
        } else {
            name
        };
        let name = name.to_string();
        devices.push(DeviceSpec {
            name,
            volume,
            utc_offset_secs: offset,
        });
    }
    g.devices = devices.iter().map(|d| d.name.clone()).collect();
    let mut mounts = Vec::new();
    if g.rng.chance(30) {
        let at_start = g.rng.chance(70);
        mounts.push(MountSpec {
            path: MOUNT.into(),
            trash: g.rng.chance(70),
            versions: g.rng.chance(70),
            perms: *g.rng.pick(&[31u8, 31, 1, 5]).unwrap_or(&31),
            at_start,
            kind: g.kind(),
        });
        g.mounts.push((MOUNT.into(), at_start));
        if at_start {
            g.track_mount(MOUNT);
        }
    }
    if g.second.chance(20) {
        let at_start = g.second.chance(70);
        mounts.push(MountSpec {
            path: SECOND_MOUNT.into(),
            trash: g.second.chance(70),
            versions: g.second.chance(70),
            perms: *g.second.pick(&[31u8, 31, 1, 5]).unwrap_or(&31),
            at_start,
            kind: g.kind(),
        });
        g.mounts.push((SECOND_MOUNT.into(), at_start));
        if at_start {
            g.track_mount(SECOND_MOUNT);
        }
    }
    if !mounts.is_empty() && g.fifth.chance(15) {
        let at_start = g.fifth.chance(70);
        mounts.push(MountSpec {
            path: NUMBERED_MOUNT.into(),
            trash: g.fifth.chance(70),
            versions: g.fifth.chance(70),
            perms: 31,
            at_start,
            kind: "share".into(),
        });
        g.mounts.push((NUMBERED_MOUNT.into(), at_start));
        if at_start {
            g.track_mount(NUMBERED_MOUNT);
        }
    }
    mounts.extend(g.outside_storage());
    g.setup();
    let rounds = 1 + g.rng.below(cfg.max_rounds.max(1));
    for _ in 0..rounds {
        g.round();
    }
    Scenario {
        seed,
        devices,
        mounts,
        ops: g.ops,
    }
}

impl Gen {
    fn track_mount(&mut self, path: &str) {
        let mut next = self.next_id;
        apply_act(
            &mut self.world,
            Namespace::Hearth,
            &Act::Mkdir { path: path.into() },
            0,
            &mut next,
        );
        self.next_id = next;
    }

    fn content(&mut self) -> String {
        self.content += 1;
        format!("c{}", self.content)
    }

    fn plain_name(&mut self, folder: bool) -> String {
        self.names += 1;
        if folder {
            format!("d{}", self.names)
        } else {
            format!("f{}.txt", self.names)
        }
    }

    /// A new name: from the corpus now and then, else plain.
    fn name(&mut self, folder: bool) -> String {
        if self.rng.chance(self.cfg.corpus_percent) {
            if self.rng.chance(8) {
                let longs = long_names();
                if let Some((n, _)) = self.rng.pick(&longs) {
                    return n.clone();
                }
            }
            if let Some(n) = self.rng.pick(NAMES) {
                return n.name.to_string();
            }
        }
        self.plain_name(folder)
    }

    /// A name for an act on `side`. Names like the engine's own are made
    /// only on the web: a trace leaves such files out of a device's tree
    /// (docs/model-needs.md), so an act on one could not be followed.
    /// Ignored names are made and renamed into and out of on every side
    /// (3.17, R21 part 2 says what each means).
    fn name_for(&mut self, side: &Side, folder: bool) -> String {
        let n = self.name(folder);
        let engine =
            matches!(side, Side::Device(_)) && crate::name::is_engine_name(&n, true, Volume::Ext4);
        if engine { self.plain_name(folder) } else { n }
    }

    fn side(&mut self) -> Side {
        if self.rng.chance(30) || self.devices.is_empty() {
            Side::Web
        } else {
            let d = self.rng.pick(&self.devices).cloned().unwrap_or_default();
            Side::Device(d)
        }
    }

    fn device(&mut self) -> String {
        self.rng.pick(&self.devices).cloned().unwrap_or_default()
    }

    fn paths(&self, folders: bool) -> Vec<String> {
        self.world
            .nodes
            .iter()
            .filter(|(_, n)| n.kind.is_folder() == folders)
            .filter_map(|(id, _)| self.world.path(*id).map(|p| p.join("/")))
            .filter(|p| !self.mounts.iter().any(|(m, _)| m == p))
            .filter(|p| self.outside.as_ref() != Some(p))
            .collect()
    }

    fn folder(&mut self) -> String {
        let mut folders = self.paths(true);
        folders.extend(
            self.mounts
                .iter()
                .filter(|(_, present)| *present)
                .map(|(m, _)| m.clone()),
        );
        folders.extend(self.outside.clone());
        folders.push(String::new());
        self.rng.pick(&folders).cloned().unwrap_or_default()
    }

    /// Outside storage ([`OUTSIDE_MOUNT`]), now and then, from the sixth
    /// stream: of either kind, with and without a trash and versions (as
    /// the simulator's generator draws it), present from the start. A
    /// move across its edge is a copy and a delete (plan 4.3, contract
    /// item 19), which the stand-in does not play, so the generator makes
    /// none ([`Gen::crosses_outside`]).
    fn outside_storage(&mut self) -> Option<MountSpec> {
        if !self.sixth.chance(20) {
            return None;
        }
        let kind = if self.sixth.chance(50) {
            "external"
        } else {
            "remote"
        };
        let spec = MountSpec {
            path: OUTSIDE_MOUNT.into(),
            trash: self.sixth.chance(50),
            versions: self.sixth.chance(50),
            perms: 31,
            at_start: true,
            kind: kind.into(),
        };
        self.outside = Some(OUTSIDE_MOUNT.into());
        self.track_mount(OUTSIDE_MOUNT);
        Some(spec)
    }

    /// A mount's kind, from a stream of its own: a share or a team
    /// folder of the primary store (outside storage is a mount of its
    /// own, [`OUTSIDE_MOUNT`]).
    fn kind(&mut self) -> String {
        if self.third.chance(50) {
            "share"
        } else {
            "team"
        }
        .to_string()
    }

    /// An existing item to act on.
    fn existing(&mut self, folders: bool) -> Option<String> {
        let all = self.paths(folders);
        self.rng.pick(&all).cloned()
    }

    /// Whether a move from `from` to `to` crosses the outside storage's
    /// edge: one of the two is in it and the other is not. Such a move is
    /// a copy and a delete (plan 4.3; the server refuses it by id,
    /// contract item 19), which the stand-in does not play: the generator
    /// leaves it out.
    fn crosses_outside(&self, from: &str, to: &str) -> bool {
        self.outside
            .as_ref()
            .is_some_and(|ext| is_within(from, ext) != is_within(to, ext))
    }

    /// A person's act, followed in the generator's picture. A move across
    /// the outside storage's edge is left out ([`Gen::crosses_outside`]).
    fn push(&mut self, side: Side, act: Act) {
        if let Act::Rename { from, to } = &act
            && self.crosses_outside(from, to)
        {
            return;
        }
        let mut next = self.next_id;
        apply_act(&mut self.world, Namespace::Hearth, &act, 0, &mut next);
        self.next_id = next;
        self.ops.push(Op::Person { side, act });
    }

    /// A fault's position: the device's n-th request or disk call from
    /// now, n in 1 to `most`.
    fn position(&mut self, most: u32) -> u32 {
        let n = self.rng.below(usize::try_from(most).unwrap_or(1));
        1 + u32::try_from(n).unwrap_or(0)
    }

    fn fault(&mut self, device: &str, fault: FaultOp) {
        match fault {
            FaultOp::Offline => {
                self.offline_now.insert(device.to_string());
            }
            FaultOp::Online => {
                self.offline_now.remove(device);
            }
            _ => {}
        }
        self.ops.push(Op::Fault {
            device: device.to_string(),
            fault,
        });
    }

    fn setup(&mut self) {
        for _ in 0..=self.rng.below(3) {
            let path = self.plain_name(true);
            self.push(Side::Web, Act::Mkdir { path });
        }
        for _ in 0..2 + self.rng.below(5) {
            let parent = self.folder();
            let name = self.plain_name(false);
            let content = self.content();
            self.push(
                Side::Web,
                Act::Create {
                    path: join(&parent, &name),
                    content,
                },
            );
        }
        self.ops.push(Op::Settle);
        self.at_settle = self.world.clone();
    }

    fn round(&mut self) {
        // Now and then time passes between rounds (from the second stream,
        // so the first one's choices stay as they were): an hour, which
        // ends no mass-change count, or two days, which end every count
        // (R1, option (b): a quiet day). Far from the day itself, which
        // the checker's unit tests hold to the second: a round's own steps
        // move the clock too.
        if self.second.chance(15)
            && let Some(secs) = self.second.pick(&[3_600u32, 172_800])
        {
            self.ops.push(Op::Wait { secs: *secs });
        }
        let mut offline = Vec::new();
        if self.rng.chance(45) {
            for d in self.devices.clone() {
                if self.rng.chance(60) {
                    self.fault(&d, FaultOp::Offline);
                    offline.push(d);
                }
            }
        }
        let weights: Vec<u32> = WEIGHTS.iter().map(|(_, w)| *w).collect();
        for _ in 0..=self.rng.below(self.cfg.max_patterns.max(1)) {
            let Some(i) = self.rng.weighted(&weights) else {
                break;
            };
            let pattern = WEIGHTS[i].0;
            match self.pattern(pattern) {
                After::Nothing => {}
                After::RootBack(d) => self.away.push(d),
            }
        }
        if self.fifth.chance(14) {
            self.mount_places();
        }
        for d in offline {
            self.fault(&d, FaultOp::Online);
        }
        self.settle();
        // Now and then the network changes under a device that has
        // nothing to do: it may answer only with a new wait (3.17, R25).
        if self.rng.chance(15) {
            let d = self.device();
            self.fault(&d, FaultOp::NetworkChange);
            self.settle();
        }
    }

    /// One of the cases of the mount rulings and contracts (o) and (p),
    /// from the fifth stream (the third review's finding 12):
    ///
    /// - home holds a mount's name, in its spelling or another case: a
    ///   mount arriving then is placed under a numbered name (contract
    ///   (o)); one there already refuses the name (409), and `team` is
    ///   another name;
    /// - a device's person, offline, makes a folder with a file of its
    ///   own at an absent mount's place, and the mount arrives meanwhile
    ///   (the lead's `mount_place_taken`, and R42 for another case);
    /// - a mount's change of path (`admin mount-move`, contract (o)), now
    ///   and then onto a folder a device's person made offline at the new
    ///   place (the fourth review's probe B);
    /// - a device's person, offline, deletes a mount's folder and makes a
    ///   folder of that name again with a file of their own, the mount
    ///   leaving and coming back between the two half the time (probes C
    ///   and A: the device knew the old folder as the mount's, not this
    ///   one);
    /// - a departed folder meets another mount: `Team (2)` leaves, home
    ///   takes `Team`, and `Team` arrives at `Team (2)` (R6);
    /// - an organisation's encryption policy (contract (p)): a device's
    ///   new folder directly in the root is refused, one inside another
    ///   is not; the policy is lifted again half the time.
    fn mount_places(&mut self) {
        let names: Vec<String> = self.mounts.iter().map(|(m, _)| m.clone()).collect();
        let absent: Vec<String> = self
            .mounts
            .iter()
            .filter(|(_, present)| !*present)
            .map(|(m, _)| m.clone())
            .collect();
        let present: Vec<String> = self
            .mounts
            .iter()
            .filter(|(_, present)| *present)
            .map(|(m, _)| m.clone())
            .collect();
        // A change of path may take the outside storage too (the
        // thirteenth review's finding 1: R56 after a mount move); it
        // takes part in no other case here, since it never leaves.
        let movable: Vec<String> = present
            .iter()
            .cloned()
            .chain(self.outside.as_ref().map(|_| OUTSIDE_MOUNT.to_string()))
            .collect();
        match self.fifth.below(6) {
            0 if !names.is_empty() => self.home_at_a_mounts_name(&names, &absent),
            1 if !absent.is_empty() && !self.devices.is_empty() => {
                self.folder_at_an_arriving_mount(&absent);
            }
            2 if !movable.is_empty() => self.move_a_mount(&movable),
            5 if !present.is_empty() && !self.devices.is_empty() => {
                self.mount_folder_made_again(&present);
            }
            3 if present.iter().any(|m| m == NUMBERED_MOUNT)
                && absent.iter().any(|m| m == MOUNT) =>
            {
                self.departed_folder_meets_another_mount();
            }
            _ if !self.devices.is_empty() => self.encryption_policy(),
            _ => {}
        }
    }

    /// A mount's name as a person spells a folder at its place: as it is,
    /// or in lower case now and then (another name to Hearth, one name to
    /// a volume that folds case: R42).
    fn spelled(&mut self, mount: &str) -> String {
        if self.fifth.chance(30) {
            mount.to_lowercase()
        } else {
            mount.to_string()
        }
    }

    /// Home makes a folder with a file at a mount's name; the first absent
    /// mount then arrives (contract (o): numbered where home holds its
    /// name).
    fn home_at_a_mounts_name(&mut self, names: &[String], absent: &[String]) {
        let m = self
            .fifth
            .pick(names)
            .expect("a mount, by the caller's guard")
            .clone();
        let path = self.spelled(&m);
        let file = format!("{path}/{}", self.plain_name(false));
        let content = self.content();
        self.ops.push(Op::Person {
            side: Side::Web,
            act: Act::Mkdir { path },
        });
        self.ops.push(Op::Person {
            side: Side::Web,
            act: Act::Create {
                path: file,
                content,
            },
        });
        if let Some(i) = absent
            .first()
            .and_then(|a| names.iter().position(|n| n == a))
        {
            self.mounts[i].1 = true;
            self.ops.push(Op::Admin(AdminOp::ShareArrive {
                path: names[i].clone(),
            }));
        }
    }

    /// A device's person, offline, makes a folder with a file at an absent
    /// mount's place, and the mount arrives meanwhile, with a file of its
    /// own (the lead's `mount_place_taken`).
    fn folder_at_an_arriving_mount(&mut self, absent: &[String]) {
        let m = self
            .fifth
            .pick(absent)
            .expect("an absent mount, by the caller's guard")
            .clone();
        let d = self
            .fifth
            .pick(&self.devices)
            .expect("a device, by the caller's guard")
            .clone();
        let path = self.spelled(&m);
        if !self.offline_now.contains(&d) {
            self.fault(&d, FaultOp::Offline);
        }
        let file = format!("{path}/{}", self.plain_name(false));
        let content = self.content();
        self.ops.push(Op::Person {
            side: Side::Device(d.clone()),
            act: Act::Mkdir { path },
        });
        self.ops.push(Op::Person {
            side: Side::Device(d),
            act: Act::Create {
                path: file,
                content,
            },
        });
        if let Some(i) = self.mounts.iter().position(|(n, _)| *n == m) {
            self.mounts[i].1 = true;
        }
        self.ops
            .push(Op::Admin(AdminOp::ShareArrive { path: m.clone() }));
        let theirs = format!("{m}/{}", self.plain_name(false));
        let content = self.content();
        self.ops.push(Op::Person {
            side: Side::Web,
            act: Act::Create {
                path: theirs,
                content,
            },
        });
    }

    /// A mount's change of path (contract (o)); now and then onto a folder
    /// with a file that a device's person made offline at the new place
    /// (probe B: the device never knew that folder as the mount's).
    fn move_a_mount(&mut self, present: &[String]) {
        let m = self
            .fifth
            .pick(present)
            .expect("a present mount, by the caller's guard")
            .clone();
        let to = format!("{m} {}", self.plain_name(true));
        if !self.devices.is_empty() && self.fifth.chance(30) {
            let d = self
                .fifth
                .pick(&self.devices)
                .expect("a device, by the guard above")
                .clone();
            if !self.offline_now.contains(&d) {
                self.fault(&d, FaultOp::Offline);
            }
            let file = format!("{to}/{}", self.plain_name(false));
            let content = self.content();
            self.ops.push(Op::Person {
                side: Side::Device(d.clone()),
                act: Act::Mkdir { path: to.clone() },
            });
            self.ops.push(Op::Person {
                side: Side::Device(d),
                act: Act::Create {
                    path: file,
                    content,
                },
            });
        }
        // Where the mount is in the generator's picture: the outside
        // storage's path follows its moves (no person's move may cross
        // its edge where it is now); a share is looked for at its name.
        let from = match &self.outside {
            Some(at) if m == OUTSIDE_MOUNT => at.clone(),
            _ => m.clone(),
        };
        let mut next = self.next_id;
        apply_act(
            &mut self.world,
            Namespace::Hearth,
            &Act::Rename {
                from,
                to: to.clone(),
            },
            0,
            &mut next,
        );
        self.next_id = next;
        if m == OUTSIDE_MOUNT && self.outside.is_some() {
            self.outside = Some(to.clone());
        }
        self.ops
            .push(Op::Admin(AdminOp::MountMove { mount: m, to }));
    }

    /// A device's person, offline, deletes a present mount's folder and
    /// makes a folder of that name again, with a file of their own: the
    /// lead on probe C (the new folder is not the one the device knew; it
    /// is listed `mount_place_taken`). Half the time the mount leaves
    /// before the delete and comes back after the new folder is made
    /// (probe A: the departed folder deleted, a new one at its place).
    fn mount_folder_made_again(&mut self, present: &[String]) {
        let m = self
            .fifth
            .pick(present)
            .expect("a present mount, by the caller's guard")
            .clone();
        let d = self
            .fifth
            .pick(&self.devices)
            .expect("a device, by the caller's guard")
            .clone();
        let away = self.fifth.chance(50);
        if away {
            self.ops
                .push(Op::Admin(AdminOp::ShareLeave { path: m.clone() }));
        }
        if !self.offline_now.contains(&d) {
            self.fault(&d, FaultOp::Offline);
        }
        let file = format!("{m}/{}", self.plain_name(false));
        let content = self.content();
        for act in [
            Act::Delete { path: m.clone() },
            Act::Mkdir { path: m.clone() },
            Act::Create {
                path: file,
                content,
            },
        ] {
            self.ops.push(Op::Person {
                side: Side::Device(d.clone()),
                act,
            });
        }
        if away {
            self.ops.push(Op::Admin(AdminOp::ShareArrive { path: m }));
        }
    }

    /// `Team (2)` leaves, home takes `Team`, and `Team` arrives at `Team
    /// (2)`, the departed folder's place (R6: "something else").
    fn departed_folder_meets_another_mount(&mut self) {
        for (m, now) in &mut self.mounts {
            if m == NUMBERED_MOUNT || m == MOUNT {
                *now = !*now;
            }
        }
        self.ops.push(Op::Admin(AdminOp::ShareLeave {
            path: NUMBERED_MOUNT.into(),
        }));
        self.ops.push(Op::Person {
            side: Side::Web,
            act: Act::Mkdir { path: MOUNT.into() },
        });
        self.ops
            .push(Op::Admin(AdminOp::ShareArrive { path: MOUNT.into() }));
        let file = format!("{NUMBERED_MOUNT}/{}", self.plain_name(false));
        let content = self.content();
        self.ops.push(Op::Person {
            side: Side::Web,
            act: Act::Create {
                path: file,
                content,
            },
        });
    }

    /// The encryption policy (contract (p)): a device's new folder
    /// directly in the root, a file in it, and a folder inside another;
    /// lifted again half the time.
    fn encryption_policy(&mut self) {
        let d = self
            .fifth
            .pick(&self.devices)
            .expect("a device, by the caller's guard")
            .clone();
        self.ops.push(Op::Admin(AdminOp::E2eeRequired { on: true }));
        let top = self.plain_name(true);
        let inner = self.folder();
        let made = [
            Act::Mkdir { path: top.clone() },
            Act::Create {
                path: format!("{top}/{}", self.plain_name(false)),
                content: self.content(),
            },
            Act::Mkdir {
                path: crate::tree::join(&inner, &self.plain_name(true)),
            },
        ];
        for act in made {
            self.push(Side::Device(d.clone()), act);
        }
        if self.fifth.chance(50) {
            self.ops
                .push(Op::Admin(AdminOp::E2eeRequired { on: false }));
        }
    }

    /// `settle`, after the confirmations a pause waits for.
    fn settle(&mut self) {
        // A root comes back first, so that a pause it brings is one the
        // confirmations answer.
        for d in std::mem::take(&mut self.away) {
            self.fault(&d, FaultOp::RootBack);
        }
        // A file in use is let go before the settle half the time; the
        // other half it stays in use to the end of the run, and the
        // settle finds it listed.
        for (d, path) in std::mem::take(&mut self.in_use_now) {
            if self.third.chance(50) {
                self.fault(&d, FaultOp::InUseEnd(path));
            }
        }
        // A person answers the pause a device shows, and a confirmation
        // where nothing waits does nothing (docs/model.md, the guard).
        // Any round may bring a pause (R1W: the count runs across settled
        // points, so a few deletes may be the ones that cross; and the
        // generator's picture cannot tell what a delete takes away, seeds
        // 4050 and 8424), so every `settle` is preceded by the
        // confirmations. One device's confirmed plan may pause another
        // (the deletes it sends are news to the others), so the person
        // looks at every device once more for each device there is: a
        // chain of pauses as long as the devices are many is answered
        // before `settle`.
        //
        // A device shows its pause only once it is online: the person
        // confirms after bringing every device back (seed 7784: a device
        // offline from a pattern came back only at the `settle`, paused,
        // with its confirmation given before).
        for d in std::mem::take(&mut self.offline_now) {
            self.fault(&d, FaultOp::Online);
        }
        // A pause names exactly its crossings (the lead's MR2), so a
        // confirmed plan whose approved items take another side or mount
        // past the line pauses once more: the person looks again for each
        // side of each mount as well (seed 6630 of the proof on 4901640: a
        // chain of three pauses on two devices).
        let mounts = self.mounts.len() + usize::from(self.outside.is_some());
        let rounds = 2 * self.devices.len() * (1 + mounts);
        for _ in 0..rounds {
            for d in self.devices.clone() {
                self.ops.push(Op::Confirm { device: d });
            }
        }
        self.ops.push(Op::Settle);
    }

    // One arm per pattern of the weights table, in its order: a reader
    // checks a pattern against docs/model.md in one place.
    #[allow(clippy::too_many_lines)]
    fn pattern(&mut self, p: Pattern) -> After {
        match p {
            Pattern::Create => {
                let (side, parent, content) = (self.side(), self.folder(), self.content());
                let name = self.name_for(&side, false);
                self.push(
                    side,
                    Act::Create {
                        path: join(&parent, &name),
                        content,
                    },
                );
            }
            Pattern::Edit => {
                if let Some(path) = self.existing(false) {
                    let (side, content) = (self.side(), self.content());
                    self.push(side, Act::Edit { path, content });
                }
            }
            Pattern::Mkdir => {
                let (side, parent) = (self.side(), self.folder());
                let name = self.name_for(&side, true);
                self.push(
                    side,
                    Act::Mkdir {
                        path: join(&parent, &name),
                    },
                );
            }
            Pattern::Rename => {
                let folder = self.rng.chance(30);
                if let Some(from) = self.existing(folder) {
                    let side = self.side();
                    let name = self.name_for(&side, false);
                    let to = join(parent(&from), &name);
                    self.push(side, Act::Rename { from, to });
                }
            }
            Pattern::Move => {
                let folder = self.rng.chance(40);
                if let Some(from) = self.existing(folder) {
                    let (side, folder) = (self.side(), self.folder());
                    let to = join(&folder, last(&from));
                    self.push(side, Act::Rename { from, to });
                }
            }
            Pattern::CaseRename => {
                let folder = self.rng.chance(30);
                if let Some(from) = self.existing(folder) {
                    let side = self.side();
                    let name = last(&from);
                    let flipped: String = name
                        .chars()
                        .map(|c| {
                            if c.is_lowercase() {
                                c.to_uppercase().next().unwrap_or(c)
                            } else {
                                c.to_lowercase().next().unwrap_or(c)
                            }
                        })
                        .collect();
                    let to = join(parent(&from), &flipped);
                    self.push(side, Act::Rename { from, to });
                }
            }
            Pattern::Delete => {
                let folder = self.rng.chance(25);
                if let Some(path) = self.existing(folder) {
                    let side = self.side();
                    self.push(side, Act::Delete { path });
                }
            }
            Pattern::Copy => {
                if let Some(from) = self.existing(false) {
                    let (side, folder) = (self.side(), self.folder());
                    let name = self.name_for(&side, false);
                    self.push(
                        side,
                        Act::Copy {
                            from,
                            to: join(&folder, &name),
                        },
                    );
                }
            }
            Pattern::Retype => {
                let folder = self.rng.chance(30);
                if let Some(path) = self.existing(folder) {
                    let (side, content) = (self.side(), self.content());
                    self.push(side, Act::Retype { path, content });
                }
            }
            Pattern::DeleteRecreate => {
                if let Some(path) = self.existing(false) {
                    let side = self.side();
                    self.push(side.clone(), Act::Delete { path: path.clone() });
                    let content = self.content();
                    if self.rng.chance(30) {
                        self.push(side, Act::Mkdir { path });
                    } else {
                        self.push(side, Act::Create { path, content });
                    }
                }
            }
            Pattern::EditDuringUpload => {
                if let Some(path) = self.existing(false) {
                    let d = self.device();
                    let c1 = self.content();
                    self.push(
                        Side::Device(d.clone()),
                        Act::Edit {
                            path: path.clone(),
                            content: c1,
                        },
                    );
                    let fault = match self.rng.below(3) {
                        0 => FaultOp::LoseAnswer(1),
                        1 => FaultOp::Stall(1),
                        _ => FaultOp::Crash(self.position(4)),
                    };
                    self.fault(&d, fault);
                    let c2 = self.content();
                    self.push(Side::Device(d), Act::Edit { path, content: c2 });
                }
            }
            // A quarter of the time (from the second stream, so the first
            // one's choices stay as they were) the two sides meet on a
            // folder: both move it, or one moves it and the other deletes
            // it, so that every span reaches the folder cells of moves
            // (sync.md 3.5, 7.2: `folder:move/move`, `folder:move/delete`
            // and the reverse were missed in half the spans on 6df8de2).
            //
            // The two sides are never one: a web act against a web act
            // would only find the folder gone. The renames leave the
            // generator's picture as it is (which of the two wins is the
            // merge's to say; a later act on a path that is gone is
            // skipped); the delete takes the folder out of it.
            Pattern::ConcurrentEdit if self.second.chance(25) && !self.paths(true).is_empty() => {
                if let Some(folder) = self.existing(true) {
                    let a = self.side();
                    let mut b = self.side();
                    if b == a {
                        b = if a == Side::Web {
                            Side::Device(self.device())
                        } else {
                            Side::Web
                        };
                    }
                    let deletes = self.second.chance(40);
                    for (i, side) in [a, b].into_iter().enumerate() {
                        if i == 1 && deletes {
                            self.push(
                                side,
                                Act::Delete {
                                    path: folder.clone(),
                                },
                            );
                            continue;
                        }
                        let mut parent = self.folder();
                        if is_within(&parent, &folder) {
                            parent = String::new();
                        }
                        let to = join(&parent, &self.plain_name(true));
                        if self.crosses_outside(&folder, &to) {
                            continue;
                        }
                        self.ops.push(Op::Person {
                            side,
                            act: Act::Rename {
                                from: folder.clone(),
                                to,
                            },
                        });
                    }
                }
            }
            Pattern::ConcurrentEdit => {
                if let Some(path) = self.existing(false) {
                    let a = self.side();
                    let mut b = self.side();
                    if b == a {
                        b = Side::Web;
                    }
                    // Sometimes each side also moves the file (or only
                    // moves it), so that the cells of moves against moves
                    // and edits are reached (sync.md 3.5: C, and A at a
                    // new place; the review's finding 35).
                    let moving = self.rng.chance(35);
                    for side in [a, b] {
                        let content = self.content();
                        if self.rng.chance(15) {
                            self.push(side, Act::Delete { path: path.clone() });
                            continue;
                        }
                        let edit = !moving || self.rng.chance(60);
                        if edit {
                            self.push(
                                side.clone(),
                                Act::Edit {
                                    path: path.clone(),
                                    content,
                                },
                            );
                        }
                        if moving {
                            let to = join(&self.folder(), &self.name_for(&side, false));
                            if self.crosses_outside(&path, &to) {
                                continue;
                            }
                            self.ops.push(Op::Person {
                                side,
                                act: Act::Rename {
                                    from: path.clone(),
                                    to,
                                },
                            });
                        }
                    }
                }
            }
            Pattern::DeepRename => {
                let side = self.side();
                let depth = 4 + self.rng.below(24);
                let mut path = self.plain_name(true);
                let top = path.clone();
                self.push(side.clone(), Act::Mkdir { path: path.clone() });
                for _ in 0..depth {
                    let n = format!("level-{}", self.rng.below(1000));
                    path = join(&path, &n);
                    self.push(side.clone(), Act::Mkdir { path: path.clone() });
                }
                let content = self.content();
                self.push(
                    side.clone(),
                    Act::Create {
                        path: join(&path, "deep.txt"),
                        content,
                    },
                );
                self.settle();
                let renamer = self.side();
                let to = self.plain_name(true);
                self.push(renamer, Act::Rename { from: top, to });
            }
            Pattern::ClashPair => {
                if let Some(&(a, b)) = self.rng.pick(CLASH_PAIRS) {
                    let folder = self.folder();
                    // The second name on the web, or, now and then, on
                    // the same device: a volume that keeps bytes as given
                    // then holds both spellings of one name (3.17, R4).
                    let s1 = self.side();
                    let s2 = if matches!(s1, Side::Device(_)) && self.rng.chance(40) {
                        s1.clone()
                    } else {
                        Side::Web
                    };
                    let (c1, c2) = (self.content(), self.content());
                    self.push(
                        s1,
                        Act::Create {
                            path: join(&folder, a),
                            content: c1,
                        },
                    );
                    self.push(
                        s2,
                        Act::Create {
                            path: join(&folder, b),
                            content: c2,
                        },
                    );
                }
            }
            Pattern::Fault => {
                let d = self.device();
                let n = self.position(8);
                let fault = match self.rng.below(8) {
                    0 => FaultOp::Drop(n),
                    1 => FaultOp::Stall(n),
                    2 => FaultOp::LoseAnswer(n),
                    3 => FaultOp::Crash(n),
                    4 => FaultOp::DiskFull(n),
                    5 => FaultOp::Corrupt(n),
                    6 => FaultOp::NetworkChange,
                    _ => FaultOp::Skew(
                        *self
                            .rng
                            .pick(&[-86_400 * 365 * 3, -3600, 3600, 86_400 * 400])
                            .unwrap_or(&0),
                    ),
                };
                self.fault(&d, fault);
                // Now and then a file of the device is in use by another
                // program (3.10; 7.3: "a file locked by another program"),
                // from a stream of its own.
                if self.third.chance(15) {
                    let files = self.paths(false);
                    if let Some(path) = self.third.pick(&files).cloned() {
                        self.fault(&d, FaultOp::InUse(path.clone()));
                        self.in_use_now.push((d.clone(), path));
                    }
                }
                // Now and then the root goes inside the device's next
                // step (to come back before the round's settle), or a
                // program writes into a file the engine has just moved to
                // its temporary name; from a stream of its own.
                if self.fourth.chance(10) {
                    self.fault(&d, FaultOp::RootVanishAt(1));
                    self.away.push(d.clone());
                }
                if self.fourth.chance(10) {
                    let n = 1 + u32::try_from(self.fourth.below(2)).unwrap_or(0);
                    let content = self.content();
                    self.fault(&d, FaultOp::EditAfterRename(n, content));
                }
            }
            Pattern::HeavyFault => {
                let d = self.device();
                match self.rng.below(5) {
                    0 => {
                        self.fault(&d, FaultOp::RootVanish);
                        return After::RootBack(d);
                    }
                    1 => self.fault(&d, FaultOp::RootReplaced),
                    2 => self.fault(&d, FaultOp::DbDeleted),
                    3 => {
                        if let Some(p) = self.existing(false) {
                            self.fault(&d, FaultOp::Deny(p));
                        }
                    }
                    // The computer has no trash for the root (R52); now
                    // and then the person presses "Remove" on a file of
                    // it (on one that is not listed it does nothing).
                    _ => {
                        self.fault(&d, FaultOp::NoTrash);
                        if self.rng.chance(50)
                            && let Some(path) = self.existing(false)
                        {
                            self.ops.push(Op::Remove { device: d, path });
                        }
                    }
                }
            }
            Pattern::Admin => {
                let op = match self.rng.below(7) {
                    0 => AdminOp::Restart,
                    1 => AdminOp::CursorExpire,
                    2 => AdminOp::EmptyTrash,
                    3 => AdminOp::Restore,
                    4 => match self.existing(false) {
                        Some(path) => AdminOp::Refuse {
                            path,
                            code: self
                                .rng
                                .pick(&[
                                    "locked",
                                    "quota",
                                    "virus",
                                    "forbidden",
                                    "scan_unavailable",
                                ])
                                .copied()
                                .unwrap_or("locked")
                                .to_string(),
                        },
                        None => AdminOp::Restart,
                    },
                    _ if !self.mounts.is_empty() => {
                        // One of the mounts (the second stream chooses
                        // between two): it leaves if it is the person's,
                        // else it arrives.
                        let which = if self.mounts.len() > 1 {
                            self.second.below(self.mounts.len())
                        } else {
                            0
                        };
                        let (path, present) = self.mounts[which].clone();
                        self.mounts[which].1 = !present;
                        if present {
                            if let Some(id) = self.world.child_named(ROOT, &path) {
                                for gone in self.world.subtree(id) {
                                    self.world.nodes.remove(&gone);
                                }
                            }
                            AdminOp::ShareLeave { path }
                        } else {
                            self.track_mount(&path);
                            AdminOp::ShareArrive { path }
                        }
                    }
                    _ => AdminOp::Restart,
                };
                // A restore brings Hearth back to an older day, which reads
                // to every device as a mass change (3.11, R22): the person
                // answers each pause before the round settles, as the
                // simulator's generator does (the lead's MG1).
                let restored = op == AdminOp::Restore;
                if restored {
                    self.world = self.at_settle.clone();
                }
                // Half the restores fall between a device's plan and its
                // write: the device's edit is planned on Hearth as it was
                // and arrives after the restore (contract (l), the
                // simulator's E30). From the second stream, so that the
                // first one's scenarios stay as they were.
                let under_write = if restored && self.second.chance(50) {
                    self.existing(false)
                } else {
                    None
                };
                if let Some(path) = under_write {
                    let d = self.device();
                    self.fault(&d, FaultOp::RestoreUnderWrite);
                    let content = self.content();
                    self.push(Side::Device(d), Act::Edit { path, content });
                } else {
                    self.ops.push(Op::Admin(op));
                }
            }
            Pattern::MassDelete => {
                let side = Side::Web;
                let folder = self.plain_name(true);
                self.push(
                    side.clone(),
                    Act::Mkdir {
                        path: folder.clone(),
                    },
                );
                for i in 0..60 {
                    let content = self.content();
                    self.push(
                        side.clone(),
                        Act::Create {
                            path: format!("{folder}/m{i}.txt"),
                            content,
                        },
                    );
                }
                self.settle();
                let deleter = self.side();
                self.push(deleter, Act::Delete { path: folder });
            }
            Pattern::MassOverwrite => {
                let folder = self.plain_name(true);
                self.push(
                    Side::Web,
                    Act::Mkdir {
                        path: folder.clone(),
                    },
                );
                for i in 0..60 {
                    let content = self.content();
                    self.push(
                        Side::Web,
                        Act::Create {
                            path: format!("{folder}/m{i}.txt"),
                            content,
                        },
                    );
                }
                self.settle();
                // One device away while the web overwrites them all: it
                // meets sixty overwrites at once.
                let away = self.device();
                self.fault(&away, FaultOp::Offline);
                for i in 0..60 {
                    let content = self.content();
                    self.push(
                        Side::Web,
                        Act::Edit {
                            path: format!("{folder}/m{i}.txt"),
                            content,
                        },
                    );
                }
                self.fault(&away, FaultOp::Online);
            }
            Pattern::Backend => {
                if let Some(path) = self.existing(false) {
                    let op = match self.rng.below(3) {
                        0 => AdminOp::BackendEdit {
                            path,
                            content: self.content(),
                        },
                        1 => {
                            self.forget(&path);
                            AdminOp::BackendDelete { path }
                        }
                        _ => {
                            let content = self.content();
                            // The picture follows the change of kind.
                            let mut next = self.next_id;
                            let act = Act::Retype {
                                path: path.clone(),
                                content: content.clone(),
                            };
                            apply_act(&mut self.world, Namespace::Hearth, &act, 0, &mut next);
                            self.next_id = next;
                            AdminOp::BackendRetype { path, content }
                        }
                    };
                    self.ops.push(Op::Admin(op));
                }
            }
            Pattern::Swap => {
                // Offline, so that the device meets the whole circle at
                // once (R53: "or a tool does it in one step").
                let d = self.device();
                let folder = self.folder();
                let members: Vec<String> = self
                    .paths(false)
                    .into_iter()
                    .filter(|p| parent(p) == folder)
                    .take(if self.rng.chance(30) { 3 } else { 2 })
                    .collect();
                if members.len() >= 2 {
                    let side = Side::Device(d.clone());
                    let aside = join(&folder, &format!("swap-{}", self.content()));
                    self.fault(&d, FaultOp::Offline);
                    self.push(
                        side.clone(),
                        Act::Rename {
                            from: members[0].clone(),
                            to: aside.clone(),
                        },
                    );
                    for pair in members.windows(2) {
                        self.push(
                            side.clone(),
                            Act::Rename {
                                from: pair[1].clone(),
                                to: pair[0].clone(),
                            },
                        );
                    }
                    if let Some(last) = members.last() {
                        self.push(
                            side,
                            Act::Rename {
                                from: aside,
                                to: last.clone(),
                            },
                        );
                    }
                    self.fault(&d, FaultOp::Online);
                }
            }
        }
        After::Nothing
    }

    /// Takes `path` out of the generator's picture (an act the picture
    /// does not follow by itself).
    fn forget(&mut self, path: &str) {
        if let Some(id) = crate::apply::lookup(&self.world, Namespace::Hearth, path) {
            for gone in self.world.subtree(id) {
                self.world.nodes.remove(&gone);
            }
        }
    }
}

/// What a round must do after a pattern, before it settles.
enum After {
    Nothing,
    /// The device's root comes back.
    RootBack(String),
}

/// Whether any name on `path` is one the default rules ignore (sync.md
/// 3.14); `is_folder` says what the last name is.
#[cfg(test)]
fn has_ignored_name(path: &str, is_folder: bool) -> bool {
    let names: Vec<&str> = path.split('/').collect();
    names
        .iter()
        .enumerate()
        .any(|(i, name)| crate::name::is_ignored(name, i == 0, i + 1 < names.len() || is_folder))
}

fn join(parent: &str, name: &str) -> String {
    crate::tree::join(parent, name)
}

fn parent(path: &str) -> &str {
    crate::tree::parent_path(path)
}

fn last(path: &str) -> &str {
    crate::tree::base_name(path)
}

/// The kind of an op, for the coverage report: the act, admin op or
/// fault without its arguments.
pub fn op_kind(op: &Op) -> String {
    let text = crate::scenario::op_text(op);
    let words = scenario_words(&text);
    match op {
        Op::Person { side, .. } => {
            let who = if *side == Side::Web { "web" } else { "device" };
            format!("{who} {}", words.get(1).map_or("", String::as_str))
        }
        Op::Admin(_) => format!("admin {}", words.get(1).map_or("", String::as_str)),
        Op::Fault { .. } => format!("fault {}", words.get(2).map_or("", String::as_str)),
        Op::Confirm { .. } => "confirm".into(),
        Op::Remove { .. } => "remove".into(),
        Op::Settle => "settle".into(),
        Op::Wait { .. } => "wait".into(),
    }
}

/// The words of one scenario line, with quoted words as one word each.
fn scenario_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => out.push(std::mem::take(&mut word)),
            _ => word.push(c),
        }
    }
    out.push(word);
    out
}

/// How often each kind of op appears in `scenarios`.
#[must_use]
pub fn op_histogram(scenarios: &[Scenario]) -> std::collections::BTreeMap<String, usize> {
    let mut out = std::collections::BTreeMap::new();
    for s in scenarios {
        for op in &s.ops {
            *out.entry(op_kind(op)).or_insert(0) += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_scenario() {
        let a = generate(42, &GenConfig::small());
        let b = generate(42, &GenConfig::small());
        assert_eq!(a, b);
        assert_ne!(a, generate(43, &GenConfig::small()));
    }

    /// R21 part 2 rules on renames into and out of ignored names, so the
    /// generator makes them: some scenario of the first thousands does
    /// each (the cases the ruling's tests a to c are about).
    /// Plan 3.10 (the review of 2026-11-28, finding 11): files in use are
    /// generated, some let go before the settle and some left in use.
    #[test]
    fn files_in_use_are_generated_and_let_go() {
        let (mut used, mut ended) = (0, 0);
        for seed in 0..500 {
            for op in &generate(seed, &GenConfig::small()).ops {
                match op {
                    Op::Fault {
                        fault: FaultOp::InUse(_),
                        ..
                    } => used += 1,
                    Op::Fault {
                        fault: FaultOp::InUseEnd(_),
                        ..
                    } => ended += 1,
                    _ => {}
                }
            }
        }
        assert!(used > ended && ended > 0, "in use {used}, let go {ended}");
    }

    /// The third review's finding 12: the mount rulings and contracts (o)
    /// and (p) are generated: a home entry at a mount's name (both
    /// spellings), a device's folder at an absent mount's place made
    /// offline with the arrival after it, a mount's change of path, a
    /// departed `Team (2)` meeting `Team`, and the encryption policy.
    #[test]
    fn mount_rulings_and_contracts_o_and_p_are_generated() {
        let (mut home_names, mut taken, mut moved, mut met, mut policy) = (0, 0, 0, 0, 0);
        let (mut onto, mut again) = (0, 0);
        let mut spellings = std::collections::BTreeSet::new();
        for seed in 0..3000 {
            let sc = generate(seed, &GenConfig::small());
            let names: Vec<&str> = sc.mounts.iter().map(|m| m.path.as_str()).collect();
            for (i, op) in sc.ops.iter().enumerate() {
                match op {
                    Op::Person {
                        side,
                        act: Act::Mkdir { path },
                    } if names.iter().any(|m| m.eq_ignore_ascii_case(path)) => {
                        spellings.insert(path.clone());
                        match side {
                            Side::Web => home_names += 1,
                            Side::Device(_) => taken += 1,
                        }
                    }
                    Op::Admin(AdminOp::MountMove { to, .. }) => {
                        moved += 1;
                        let made = sc.ops[..i].iter().any(|o| {
                            matches!(o, Op::Person { side: Side::Device(_), act: Act::Mkdir { path } } if path == to)
                        });
                        if made {
                            onto += 1;
                        }
                    }
                    Op::Person {
                        side: Side::Device(_),
                        act: Act::Delete { path },
                    } if names.contains(&path.as_str())
                        && matches!(sc.ops.get(i + 1), Some(Op::Person { act: Act::Mkdir { path: p }, .. }) if p == path) =>
                    {
                        again += 1;
                    }
                    Op::Admin(AdminOp::ShareLeave { path }) if path == NUMBERED_MOUNT => {
                        if matches!(sc.ops.get(i + 2), Some(Op::Admin(AdminOp::ShareArrive { path })) if path == MOUNT)
                        {
                            met += 1;
                        }
                    }
                    Op::Admin(AdminOp::E2eeRequired { on: true }) => policy += 1,
                    _ => {}
                }
            }
        }
        for (what, n) in [
            ("a home entry at a mount's name", home_names),
            ("a device's folder at a mount's place", taken),
            ("a mount's change of path", moved),
            ("a departed folder meeting another mount", met),
            ("the encryption policy", policy),
            ("a mount moved onto a device's own folder", onto),
            ("a mount's folder deleted and made again", again),
        ] {
            assert!(n > 0, "{what} never generated");
        }
        assert!(
            spellings.contains("team") && spellings.contains("Team"),
            "{spellings:?}"
        );
    }

    /// The thirteenth review's finding 6: outside storage is generated, of
    /// both kinds, with and without a trash and with and without versions,
    /// now and then moved by `admin mount-move`; and no person's move
    /// crosses its edge, where it is at that moment (plan 4.3: such a move
    /// is a copy and a delete, which the stand-in does not play).
    #[test]
    fn outside_storage_is_generated_and_no_move_crosses_its_edge() {
        let mut drawn = std::collections::BTreeSet::new();
        let mut moved = 0;
        for seed in 0..2000 {
            let sc = generate(seed, &GenConfig::small());
            let Some(m) = sc.mounts.iter().find(|m| m.is_external()) else {
                continue;
            };
            drawn.insert((m.kind.clone(), m.trash, m.versions));
            let mut at = m.path.clone();
            for op in &sc.ops {
                match op {
                    Op::Admin(AdminOp::MountMove { mount, to }) if *mount == m.path => {
                        at.clone_from(to);
                        moved += 1;
                    }
                    Op::Person {
                        act: Act::Rename { from, to },
                        ..
                    } => assert_eq!(
                        is_within(from, &at),
                        is_within(to, &at),
                        "seed {seed}: {from:?} to {to:?} crosses the edge of {at:?}"
                    ),
                    _ => {}
                }
            }
        }
        assert_eq!(drawn.len(), 8, "kinds, trash and versions drawn: {drawn:?}");
        assert!(moved > 0, "outside storage never moved");
    }

    /// The simulator's two words (a root that goes inside a step, a
    /// program's write under the temporary name) are generated, and every
    /// root set to go is brought back before the round's settle.
    #[test]
    fn roots_that_vanish_in_a_step_and_writes_under_temporary_names_are_generated() {
        let (mut vanish, mut written) = (0, 0);
        for seed in 0..500 {
            let ops = generate(seed, &GenConfig::small()).ops;
            for (i, op) in ops.iter().enumerate() {
                match op {
                    Op::Fault {
                        device,
                        fault: FaultOp::RootVanishAt(_),
                    } => {
                        vanish += 1;
                        let back = ops[i..].iter().take_while(|o| **o != Op::Settle).any(|o| {
                            *o == Op::Fault {
                                device: device.clone(),
                                fault: FaultOp::RootBack,
                            }
                        });
                        assert!(
                            back,
                            "seed {seed}: the root of {device} is not brought back"
                        );
                    }
                    Op::Fault {
                        fault: FaultOp::EditAfterRename(..),
                        ..
                    } => written += 1,
                    _ => {}
                }
            }
        }
        assert!(
            vanish > 0 && written > 0,
            "vanish {vanish}, written {written}"
        );
    }

    #[test]
    fn renames_into_and_out_of_ignored_names_are_generated() {
        let (mut into, mut out_of) = (0, 0);
        for seed in 0..3000 {
            for op in &generate(seed, &GenConfig::small()).ops {
                if let Op::Person {
                    act: Act::Rename { from, to },
                    ..
                } = op
                {
                    let ignored = |p: &str| has_ignored_name(p, false) || has_ignored_name(p, true);
                    into += usize::from(!ignored(from) && ignored(to));
                    out_of += usize::from(ignored(from) && !ignored(to));
                }
            }
        }
        assert!(into > 0 && out_of > 0, "into {into}, out of {out_of}");
    }

    /// The lead's MG1 (the simulator's quick seeds 119 and 147): a
    /// restore reads as a mass change to every device, so every device
    /// is confirmed after it and before the round's `settle`.
    #[test]
    fn mg1_every_device_is_confirmed_after_a_restore() {
        let mut restores = 0;
        for seed in 0..3000 {
            let s = generate(seed, &GenConfig::small());
            let mut waiting: Option<std::collections::BTreeSet<String>> = None;
            for op in &s.ops {
                match op {
                    Op::Admin(AdminOp::Restore) => {
                        restores += 1;
                        waiting = Some(
                            s.devices
                                .iter()
                                .map(|d| d.name.clone())
                                .collect::<std::collections::BTreeSet<_>>(),
                        );
                    }
                    Op::Confirm { device } => {
                        if let Some(w) = waiting.as_mut() {
                            w.remove(device);
                        }
                    }
                    Op::Settle => {
                        let left = waiting.take().unwrap_or_default();
                        assert!(left.is_empty(), "seed {seed}: {left:?} not confirmed");
                    }
                    _ => {}
                }
            }
        }
        assert!(restores > 0);
    }

    /// The folder cells of moves (sync.md 3.5, 7.2): two sides move one
    /// folder, or one moves it and another deletes it, within a round,
    /// often enough that a span of seeds meets both (on 6df8de2 half the
    /// spans of 2000 seeds missed `folder:move/move` or
    /// `folder:move/delete`). Counted in the first 500 seeds; the
    /// property run with `MODEL_REQUIRE_CELLS=1` is the gate itself.
    #[test]
    fn folders_are_moved_against_moves_and_deletes() {
        let (mut move_move, mut move_delete) = (0, 0);
        for seed in 0..500 {
            let s = generate(seed, &GenConfig::small());
            // The folders made so far, and per round the sides that moved
            // each folder path.
            let mut folders: std::collections::BTreeSet<&String> =
                std::collections::BTreeSet::new();
            let mut moved: Vec<(String, Side)> = Vec::new();
            for op in &s.ops {
                match op {
                    Op::Settle => moved.clear(),
                    Op::Person {
                        act: Act::Mkdir { path },
                        ..
                    } => {
                        folders.insert(path);
                    }
                    Op::Person {
                        side,
                        act: Act::Rename { from, .. },
                    } if folders.contains(from) => {
                        if moved.iter().any(|(p, other)| p == from && other != side) {
                            move_move += 1;
                        }
                        moved.push((from.clone(), side.clone()));
                    }
                    Op::Person {
                        side,
                        act: Act::Delete { path },
                    } if moved.iter().any(|(p, other)| p == path && other != side) => {
                        move_delete += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(
            move_move >= 10 && move_delete >= 10,
            "move/move {move_move}, move/delete {move_delete}"
        );
    }

    /// Seed 2552: a confirmation answers a pause only when the device's
    /// root is there to pause; every root made to vanish comes back before
    /// the next confirmation and `settle`, also a mass pattern's own.
    #[test]
    fn seed_2552_no_confirmation_while_a_root_is_away() {
        for seed in 0..3000 {
            let s = generate(seed, &GenConfig::small());
            let mut away: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            for op in &s.ops {
                match op {
                    Op::Fault {
                        device,
                        fault: FaultOp::RootVanish,
                    } => {
                        away.insert(device);
                    }
                    Op::Fault {
                        device,
                        fault: FaultOp::RootBack,
                    } => {
                        away.remove(device.as_str());
                    }
                    Op::Confirm { .. } | Op::Settle => {
                        assert!(away.is_empty(), "seed {seed}: {away:?} away at {op:?}");
                    }
                    _ => {}
                }
            }
        }
    }

    /// Seed 7784: a device a pattern took offline is back before the
    /// confirmations, so that the pause it meets is one they answer.
    #[test]
    fn seed_7784_every_device_is_online_at_a_confirmation() {
        for seed in 0..3000 {
            let s = generate(seed, &GenConfig::small());
            let mut offline: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            for op in &s.ops {
                match op {
                    Op::Fault {
                        device,
                        fault: FaultOp::Offline,
                    } => {
                        offline.insert(device);
                    }
                    Op::Fault {
                        device,
                        fault: FaultOp::Online,
                    } => {
                        offline.remove(device.as_str());
                    }
                    Op::Confirm { .. } => {
                        assert!(
                            offline.is_empty(),
                            "seed {seed}: {offline:?} offline at {op:?}"
                        );
                    }
                    Op::Settle => offline.clear(),
                    _ => {}
                }
            }
        }
    }

    /// Seed 8424: every delete or type change, whatever the picture
    /// holds at its path, is followed by every device's confirmation
    /// before the round's `settle`.
    #[test]
    fn seed_8424_a_delete_of_anything_is_confirmed() {
        for seed in 0..3000 {
            let s = generate(seed, &GenConfig::small());
            let mut waiting: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            for op in &s.ops {
                match op {
                    Op::Person {
                        act: Act::Delete { .. } | Act::Retype { .. },
                        ..
                    }
                    | Op::Admin(AdminOp::BackendDelete { .. } | AdminOp::BackendRetype { .. }) => {
                        waiting = s.devices.iter().map(|d| d.name.as_str()).collect();
                    }
                    Op::Confirm { device } => {
                        waiting.remove(device.as_str());
                    }
                    Op::Settle => {
                        assert!(waiting.is_empty(), "seed {seed}: {waiting:?} not confirmed");
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn scenarios_round_trip_as_text() {
        for seed in 0..200 {
            let s = generate(seed, &GenConfig::small());
            assert_eq!(
                Scenario::parse(&s.to_text()).as_ref(),
                Ok(&s),
                "seed {seed}"
            );
            assert_eq!(s.ops.last(), Some(&Op::Settle));
        }
    }
}
