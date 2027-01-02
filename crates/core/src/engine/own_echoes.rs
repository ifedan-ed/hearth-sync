//! Which entries of Hearth's may be this device's own new items, heard
//! from the feed before the answer to their creation was.
//!
//! A creation may have reached Hearth without its answer reaching the
//! device (a stop, a lost connection; contract 8.5). Until its operation
//! has settled what Hearth holds (`settle_own_upload` pairs the entry with
//! the device's node, or finds none and lets go), an entry of that kind and
//! name in that folder, which the device holds nothing else of, is not
//! planned: no download. Without this, a file the person removed after the
//! request went out came back from Hearth as a new file.
//!
//! The answer is worked out from the journal alone, at every planning
//! pass, and asked with the record of the node in question. It was worked
//! out by reading every entry of the folder for each such operation: with
//! 168 of them in a folder of 173 entries a pass took 0.8 s, and a device
//! stopped with much to do was busy for minutes with nothing seen to happen
//! (E151). The test below keeps that form and compares the two.

use std::collections::BTreeMap;

use super::{Engine, EngineResult};
use crate::ids::{Kind, NodeId, RemoteId};
use crate::plan::OwnEchoes;
use crate::store::Store;
use crate::tree::{OpKind, OpRow, OpState};

/// Whether an operation's creation on Hearth may have been made without
/// this device hearing the answer: a one-request upload tried before (a
/// stop or a lost answer, `start_recover` marks it), or a session whose
/// finish was sent, one being aborted included: its finish may have made
/// the file before the abort came (E74). Until it is settled, an entry of
/// that name that the feed brings may be the device's own.
fn creation_possibly_sent(o: &OpRow) -> Option<Kind> {
    let tried = (o.state == OpState::Planned && o.attempt > 0) || o.state == OpState::Finishing;
    match o.kind {
        OpKind::UploadNew if tried || o.state == OpState::Aborting => Some(Kind::File),
        OpKind::MkdirRemote if tried => Some(Kind::Folder),
        _ => None,
    }
}

impl<S: Store> Engine<S> {
    /// The places on Hearth where a creation of this device's may already
    /// have made an entry, each with the creating node (the module's text).
    /// Of two creations of one kind at one place the later one counts.
    /// Reads each target folder's own record once, and nothing in it.
    pub(super) fn possible_own_echoes(&self, ops: &[OpRow]) -> EngineResult<OwnEchoes> {
        let mut folders: BTreeMap<NodeId, Option<RemoteId>> = BTreeMap::new();
        let mut out = OwnEchoes::default();
        for o in ops {
            let Some(kind) = creation_possibly_sent(o) else {
                continue;
            };
            let (Some(parent), Some(name)) = (o.target_parent, &o.target_name) else {
                continue;
            };
            let folder = if let Some(known) = folders.get(&parent) {
                known.clone()
            } else {
                let read = self.store.node(parent)?.and_then(|r| r.remote);
                let id = read.map(|r| r.id);
                folders.insert(parent, id.clone());
                id
            };
            if let Some(folder) = folder {
                out.insert(folder, kind, crate::names::to_nfc(name), o.node);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    //! The answer from the journal against the one read from the folders,
    //! on random states.

    use std::collections::BTreeMap;

    use super::super::{Engine, EngineResult};
    use super::creation_possibly_sent;
    use crate::config::Config;
    use crate::ids::{FileId, Hash, Kind, MountId, NodeId, OpId, RemoteId};
    use crate::memstore::MemStore;
    use crate::names::{LocalName, NameKey, VolumeRules};
    use crate::store::conformance::Rng;
    use crate::store::{Store, Write};
    use crate::tree::{Crypt, LocalRow, OpKind, OpRow, OpState, RemoteRow, RowSource, SyncedRow};

    /// The answer as it was worked out before: every entry of the target
    /// folder read for each operation. Kept here, as it was, to be compared
    /// with; nothing else uses it.
    fn read_from_the_folders(
        e: &Engine<MemStore>,
        ops: &[OpRow],
    ) -> EngineResult<BTreeMap<NodeId, NodeId>> {
        let mut out = BTreeMap::new();
        for o in ops {
            let Some(kind) = creation_possibly_sent(o) else {
                continue;
            };
            let (Some(parent), Some(name)) = (o.target_parent, &o.target_name) else {
                continue;
            };
            let Some(pid) = e.store.node(parent)?.and_then(|r| r.remote).map(|r| r.id) else {
                continue;
            };
            let name = crate::names::to_nfc(name);
            for c in e.store.remote_children(&pid)? {
                let Some(rec) = e.store.node(c)? else {
                    continue;
                };
                if let Some(r) = &rec.remote
                    && r.kind == kind
                    && r.name == name
                    && rec.local.is_none()
                    && rec.synced.is_none()
                {
                    out.insert(c, o.node);
                }
            }
        }
        Ok(out)
    }

    /// Names that differ only in case, in their Unicode form, or not at
    /// all: `é` composed and not, the Ångström sign and the letter it is
    /// one name with.
    const NAMES: [&str; 9] = [
        "a.txt",
        "A.txt",
        "caf\u{e9}",
        "cafe\u{301}",
        "CAF\u{c9}",
        "\u{212b}",
        "\u{c5}",
        "A\u{30a}",
        "b",
    ];

    const NODES: u64 = 40;

    fn name(rng: &mut Rng) -> String {
        NAMES[rng.index(NAMES.len())].to_owned()
    }

    /// Hearth's id of a node. An entry may name a folder this device has
    /// no node of, or has on the device alone.
    fn id(n: u64) -> RemoteId {
        RemoteId(format!("r{n}"))
    }

    /// Hearth's row of a node: a node of 1 to 12 is a folder, in one of
    /// them with a lower number.
    fn remote_row(rng: &mut Rng, n: u64, mount: &MountId) -> RemoteRow {
        RemoteRow {
            node: NodeId(n),
            id: id(n),
            mount: mount.clone(),
            parent: (n > 2).then(|| id(1 + rng.below((n - 1).min(12)))),
            name: name(rng),
            kind: if n <= 12 { Kind::Folder } else { Kind::File },
            size: 1,
            mtime_us: 1,
            etag: None,
            hash: None,
            exec: false,
            seq: n,
            crypt: Crypt::None,
            departed: (rng.below(8) == 0).then_some(1),
            listed: 0,
            source: RowSource::Feed,
        }
    }

    /// Two mounts, folders in folders (some not on Hearth yet), entries
    /// held by Hearth alone or by the device too, and a journal with
    /// creations at every state, often several of one name.
    fn random_engine(rng: &mut Rng) -> Engine<MemStore> {
        let mut store = MemStore::new();
        let mut b = Vec::new();
        for n in 1..=NODES {
            let mount = MountId(if rng.below(3) == 0 { "share" } else { "home" }.into());
            b.push(Write::PutNode(NodeId(n), mount.clone()));
            let on_hearth = rng.below(5) > 0;
            if on_hearth {
                b.push(Write::PutRemote(remote_row(rng, n, &mount)));
            }
            if !on_hearth || rng.below(4) == 0 {
                let kind = if n <= 12 { Kind::Folder } else { Kind::File };
                b.push(Write::PutLocal(LocalRow {
                    node: NodeId(n),
                    parent: (n > 1).then_some(NodeId(1)),
                    // One key each: the store holds a name once in a folder.
                    name: LocalName(format!("n{n}").into_bytes()),
                    key: NameKey(format!("n{n}")),
                    kind,
                    file_id: FileId {
                        volume: 1,
                        id: u128::from(n),
                    },
                    size: 0,
                    mtime_ns: 1,
                    ctime_ns: 1,
                    exec: false,
                    hash: None,
                    birth_ns: None,
                }));
            }
            if rng.below(5) == 0 {
                let kind = if n <= 12 { Kind::Folder } else { Kind::File };
                b.push(Write::PutSynced(SyncedRow::of_hearth(
                    NodeId(n),
                    Some(NodeId(1)),
                    name(rng),
                    crate::tree::HearthHolds {
                        kind,
                        size: 1,
                        hash: Some(Hash::of(b"x")),
                        etag: None,
                        exec: false,
                    },
                    None,
                )));
            }
        }
        for o in 1..=5 + rng.below(40) {
            let kind = match rng.below(8) {
                0..4 => OpKind::UploadNew,
                4..7 => OpKind::MkdirRemote,
                _ => OpKind::ALL[rng.index(OpKind::ALL.len())],
            };
            let state = if rng.below(2) == 0 {
                OpState::Planned
            } else {
                OpState::ALL[rng.index(OpState::ALL.len())]
            };
            b.push(Write::PutOp(OpRow {
                id: OpId(o),
                kind,
                node: NodeId(1 + rng.below(NODES)),
                state,
                attempt: u32::from(rng.below(3) > 0),
                next_try_ns: None,
                condition: None,
                target_parent: (rng.below(10) > 0).then(|| NodeId(1 + rng.below(13))),
                target_name: (rng.below(10) > 0).then(|| name(rng)),
                expect_hash: None,
                created_ns: 0,
                sent_mtime_us: None,
            }));
        }
        store.apply(b).expect("a valid state");
        let cfg = Config::recommended("Laptop", crate::testkit::kit_volume(VolumeRules::LINUX));
        Engine::new(store, cfg).expect("valid settings")
    }

    /// Both answers about every node, and how many echoes there were.
    fn compare(e: &Engine<MemStore>, seed: u64) -> usize {
        let ops = e.store.ops().expect("reads");
        let old = read_from_the_folders(e, &ops).expect("reads");
        let new = e.possible_own_echoes(&ops).expect("reads");
        for n in e.store.all_nodes().expect("reads") {
            let rec = e.store.node(n).expect("reads").expect("a node");
            assert_eq!(
                new.creator_of(&rec),
                old.get(&n).copied(),
                "seed {seed}, {rec:?}\n{ops:#?}"
            );
        }
        old.len()
    }

    /// A thousand creations that may have been sent, in a folder of ten
    /// thousand entries: the folder's own record is read, once, and no
    /// entry's. Read from the folder it was ten million records, 474 s for
    /// each planning pass.
    #[test]
    fn e151_a_large_folder_is_not_read() {
        let mut rng = Rng(1);
        let home = MountId("home".into());
        let mut b = Vec::new();
        for n in 1..=10_001 {
            b.push(Write::PutNode(NodeId(n), home.clone()));
            b.push(Write::PutRemote(RemoteRow {
                parent: (n > 1).then(|| id(1)),
                name: format!("f{n}"),
                ..remote_row(&mut rng, n, &home)
            }));
        }
        for o in 1..=1000 {
            b.push(Write::PutOp(OpRow {
                id: OpId(o),
                kind: OpKind::UploadNew,
                node: NodeId(1 + o),
                state: OpState::Planned,
                attempt: 1,
                next_try_ns: None,
                condition: None,
                target_parent: Some(NodeId(1)),
                target_name: Some(format!("new{o}")),
                expect_hash: None,
                created_ns: 0,
                sent_mtime_us: None,
            }));
        }
        let mut store = MemStore::new();
        store.apply(b).expect("a valid state");
        let cfg = Config::recommended("Laptop", crate::testkit::kit_volume(VolumeRules::LINUX));
        let e = Engine::new(store, cfg).expect("valid settings");
        let ops = e.store.ops().expect("reads");
        let before = e.store.nodes_read();
        e.possible_own_echoes(&ops).expect("reads");
        assert_eq!(e.store.nodes_read() - before, 1);
    }

    #[test]
    fn e151_the_journals_answer_is_the_folders_answer() {
        let (mut echoes, mut states) = (0, 0);
        for seed in 0..4000 {
            let mut rng = Rng(seed);
            let mut e = random_engine(&mut rng);
            let found = compare(&e, seed);
            echoes += found;
            states += usize::from(found > 0);
            // Entries renamed and moved on Hearth meanwhile.
            for _ in 0..4 {
                let n = 3 + rng.below(NODES - 2);
                let Some(rec) = e.store.node(NodeId(n)).expect("reads") else {
                    continue;
                };
                if rec.remote.is_some() {
                    let row = remote_row(&mut rng, n, &rec.mount);
                    e.store
                        .apply(vec![Write::PutRemote(row)])
                        .expect("a valid row");
                }
            }
            echoes += compare(&e, seed);
        }
        // Enough of them had something to compare.
        assert!(
            states > 1000 && echoes > 4000,
            "{echoes} echoes, {states} states"
        );
    }
}
