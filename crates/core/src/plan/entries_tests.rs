//! The check of a place on Hearth (`Planner::check_remote_target`) with
//! only the entries of the name's key, against the same check with every
//! entry of the folder, as it was before E151, on random states. All that
//! follows the choice of the entries is the same code.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use super::{OwnEchoes, Planner, Target};
use crate::config::Config;
use crate::ids::{Cursor, Etag, FileId, Hash, Kind, MountId, NodeId, Perms, RemoteId};
use crate::ignore::IgnoreRules;
use crate::memstore::MemStore;
use crate::names::{LocalName, VolumeRules, key_of_str};
use crate::store::conformance::Rng;
use crate::store::{Store, Write};
use crate::tree::{
    Crypt, HearthHolds, LocalRow, MountKind, MountRow, ProblemKind, RemoteRow, RowSource, SyncedRow,
};

/// Names that are one under some volume's rules: in case, in Unicode form,
/// in both; and one that is like no other.
const NAMES: [&str; 10] = [
    "a.txt",
    "A.txt",
    "A.TXT",
    "caf\u{e9}",
    "cafe\u{301}",
    "CAF\u{c9}",
    "\u{212b}",
    "\u{c5}",
    "a\u{30a}",
    "b",
];

/// Folders on both sides, the sync root first.
const FOLDERS: u64 = 4;
const NODES: u64 = 30;

fn id(n: u64) -> RemoteId {
    RemoteId(format!("r{n}"))
}

fn kind(n: u64) -> Kind {
    if n <= FOLDERS || n.is_multiple_of(4) {
        Kind::Folder
    } else {
        Kind::File
    }
}

fn hash(rng: &mut Rng, n: u64) -> Option<Hash> {
    let some = [None, Some(Hash::of(b"x")), Some(Hash::of(b"y"))][rng.index(3)];
    some.filter(|_| kind(n) == Kind::File)
}

fn home() -> MountRow {
    MountRow {
        id: MountId("home".into()),
        kind: MountKind::Home,
        storage: "home:1".into(),
        epoch: "e1".into(),
        root_remote: id(1),
        root_node: NodeId(1),
        local_path: vec![],
        perms: Perms(31),
        owner: "owner".into(),
        owner_name: "Owner".into(),
        trash: true,
        versions: true,
        prompt_ask: false,
        selected: true,
        cursor: Some(Cursor("c1".into())),
        listing: None,
        caught_up: true,
        caught_up_round: 1,
    }
}

fn remote(rng: &mut Rng, n: u64, parent: Option<u64>, name: &str) -> RemoteRow {
    RemoteRow {
        node: NodeId(n),
        id: id(n),
        mount: MountId("home".into()),
        parent: parent.map(id),
        // As the feed's names are held.
        name: crate::names::to_nfc(name),
        kind: kind(n),
        size: 1,
        mtime_us: 1,
        etag: Some(Etag(format!("e{n}"))),
        hash: hash(rng, n),
        exec: false,
        seq: n,
        crypt: Crypt::None,
        departed: (n > FOLDERS && rng.below(5) == 0).then_some(1),
        listed: 0,
        source: RowSource::Feed,
    }
}

fn local(
    rng: &mut Rng,
    n: u64,
    parent: Option<u64>,
    name: String,
    rules: &VolumeRules,
) -> LocalRow {
    LocalRow {
        node: NodeId(n),
        parent: parent.map(NodeId),
        key: key_of_str(&name, rules),
        name: LocalName(name.into_bytes()),
        kind: kind(n),
        file_id: FileId {
            volume: 1,
            id: u128::from(n),
        },
        size: 1,
        mtime_ns: 1,
        ctime_ns: 1,
        exec: false,
        hash: hash(rng, n),
        birth_ns: None,
    }
}

fn synced(rng: &mut Rng, n: u64, parent: Option<u64>, name: &str) -> SyncedRow {
    let holds = HearthHolds {
        kind: kind(n),
        size: 1,
        hash: hash(rng, n),
        etag: Some(Etag(format!("e{n}"))),
        exec: false,
    };
    SyncedRow::of_hearth(
        NodeId(n),
        parent.map(NodeId),
        crate::names::to_nfc(name),
        holds,
        None,
    )
}

/// A few folders on both sides, and in them items that the device alone
/// holds, Hearth alone, or both, at one place or at two, so that many names
/// of one key meet in one folder on Hearth.
fn random_store(rng: &mut Rng, rules: &VolumeRules) -> MemStore {
    let mut b = vec![Write::PutMount(home())];
    let mut taken = BTreeSet::new();
    for n in 1..=NODES {
        b.push(Write::PutNode(NodeId(n), MountId("home".into())));
        let folder = n <= FOLDERS;
        let parent = (n > 1).then(|| 1 + rng.below((n - 1).min(FOLDERS)));
        let name = match n {
            1 => String::new(),
            _ if folder => format!("d{n}"),
            _ => NAMES[rng.index(NAMES.len())].to_owned(),
        };
        let (on_hearth, on_disk, base) = if folder {
            (true, true, true)
        } else {
            [
                (true, false, false),
                (true, false, false),
                (false, true, false),
                (false, true, false),
                (true, true, true),
                (true, false, true),
                (false, true, true),
            ][rng.index(7)]
        };
        if on_hearth {
            b.push(Write::PutRemote(remote(rng, n, parent, &name)));
        }
        if base {
            b.push(Write::PutSynced(synced(rng, n, parent, &name)));
        }
        if on_disk {
            let (here, name) = if !folder && rng.below(2) == 0 {
                let other = NAMES[rng.index(NAMES.len())].to_owned();
                (Some(1 + rng.below(FOLDERS)), other)
            } else {
                (parent, name)
            };
            let l = local(rng, n, here, name, rules);
            if taken.insert((here, l.key.clone())) {
                b.push(Write::PutLocal(l));
            }
        }
    }
    let mut store = MemStore::new();
    store.apply(b).expect("a valid state");
    store
}

fn said(t: &Target) -> String {
    match t {
        Target::Free => "free".into(),
        Target::Wait(on) => format!("wait {on:?}"),
        Target::Instead(d) => format!("instead {d:?}"),
    }
}

/// How often a place was asked about whose folder on Hearth held this.
#[derive(Debug, Default)]
struct Met {
    /// The name only as the volume's rules see it, for a new item.
    by_rules_only: usize,
    /// Exactly the name, on its way out.
    departed: usize,
    /// Several entries of the name's key.
    several: usize,
    /// Any answer but "free".
    not_free: usize,
}

impl Met {
    fn note(&mut self, store: &MemStore, n: NodeId, place: &crate::view::Place, r: &VolumeRules) {
        let rec = store.node(n).expect("reads").expect("a node");
        let Some(folder) = place.parent.and_then(|f| store.node(f).expect("reads")) else {
            return;
        };
        let folder = folder.remote.expect("every folder is on Hearth").id;
        let key = key_of_str(&place.name, r);
        let of_key: Vec<RemoteRow> = store
            .remote_children(&folder)
            .expect("reads")
            .into_iter()
            .filter(|o| *o != n)
            .filter_map(|o| store.node(o).expect("reads")?.remote)
            .filter(|e| key_of_str(&e.name, r) == key)
            .collect();
        let exact: Vec<_> = of_key.iter().filter(|e| e.name == place.name).collect();
        let new = rec.remote.is_none() && rec.synced.is_none();
        self.several += usize::from(of_key.len() > 1);
        self.departed += usize::from(exact.iter().any(|e| e.departed.is_some()));
        self.by_rules_only += usize::from(new && exact.is_empty() && !of_key.is_empty());
    }
}

fn some(rng: &mut Rng, one_in: u64) -> BTreeSet<NodeId> {
    (FOLDERS + 1..=NODES)
        .filter(|_| rng.below(one_in) == 0)
        .map(NodeId)
        .collect()
}

fn compare(seed: u64, rules: VolumeRules, met: &mut Met) {
    let mut rng = Rng(seed);
    let store = random_store(&mut rng, &rules);
    let cfg = Config::recommended("Laptop", crate::testkit::kit_volume(rules));
    let mounts: BTreeMap<_, _> = [(MountId("home".into()), home())].into();
    let none = BTreeSet::new();
    let in_flight = some(&mut rng, 8);
    let refused = some(&mut rng, 10);
    let unconfirmed = some(&mut rng, 15);
    let listed = [
        ProblemKind::NameClash,
        ProblemKind::Locked,
        ProblemKind::Refused,
    ];
    let problems: BTreeMap<NodeId, ProblemKind> = some(&mut rng, 8)
        .into_iter()
        .map(|n| (n, listed[rng.index(3)]))
        .collect();
    let mut echoes = OwnEchoes::default();
    for n in some(&mut rng, 6) {
        let name = crate::names::to_nfc(NAMES[rng.index(NAMES.len())]);
        echoes.insert(id(1 + rng.below(FOLDERS)), kind(n.0), name, n);
    }
    let ignore = IgnoreRules::new(&cfg.ignore).0;
    let no_ignored = BTreeMap::new();
    let (next_new, next_old) = (Cell::new(1000), Cell::new(1000));
    let planner = |next| {
        let mut p = Planner::new(
            &store,
            &cfg,
            &mounts,
            &none,
            &none,
            &unconfirmed,
            &ignore,
            &no_ignored,
            in_flight.clone(),
            &none,
            250,
            &problems,
            &refused,
            NodeId(1),
            next,
            BTreeMap::new(),
            0,
        );
        p.own_echoes = echoes.clone();
        p
    };
    // One planner each for all the nodes, as in a pass.
    let new = planner(&next_new);
    let mut old = planner(&next_old);
    old.whole_folders = true;
    for n in (2..=NODES).map(NodeId) {
        let rec = store.node(n).expect("reads").expect("a node");
        if let Some((place, _)) = new.place_onto_hearth(&rec).expect("reads") {
            let a = said(&new.check_remote_target(&rec, &place).expect("reads"));
            let b = said(&old.check_remote_target(&rec, &place).expect("reads"));
            assert_eq!(a, b, "seed {seed}, {rules:?}, {place:?}, {rec:?}");
            met.not_free += usize::from(a != "free");
            met.note(&store, n, &place, &rules);
        }
        // The whole decision, and what is noted beside it.
        let a = (new.plan(n).expect("reads"), new.take_note(n));
        let b = (old.plan(n).expect("reads"), old.take_note(n));
        assert_eq!(a, b, "seed {seed}, {rules:?}, {rec:?}");
    }
    assert_eq!(new.take_blockers(), old.take_blockers(), "seed {seed}");
    assert_eq!(next_new.get(), next_old.get(), "seed {seed}");
}

#[test]
fn e151_the_names_entries_decide_as_the_whole_folder_did() {
    for rules in [VolumeRules::LINUX, VolumeRules::WINDOWS, VolumeRules::MACOS] {
        let mut met = Met::default();
        for seed in 0..1000 {
            compare(seed, rules, &mut met);
        }
        // What the comparison is about was there often enough; on Linux no
        // two names are one.
        let linux = rules == VolumeRules::LINUX;
        assert!(
            (linux || met.by_rules_only > 500)
                && met.departed > 500
                && met.several > 500
                && met.not_free > 2000,
            "{rules:?}: {met:?}"
        );
    }
}
