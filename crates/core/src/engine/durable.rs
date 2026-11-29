//! When the engine's batches become durable (docs/core-design.md, "The
//! durability boundary").
//!
//! The engine commits every batch with `Store::apply_unsynced`, and makes
//! them durable with `Store::sync` only at the boundary: before a call to
//! the outside (the disk or Hearth) that could depend on one of them. A
//! power cut can then take away only batches no call made since depended
//! on, so whatever the next start finds, every call the outside saw was
//! made with its own rows, and the rows its recovery reads, durable.
//!
//! Which calls go ahead with batches pending (the rule, I11's purpose
//! kept):
//!
//! - The calls of a step of a file's transfer (a download, an upload),
//!   when every batch pending is about single items (no meta value, mount,
//!   selection, listing or count) and none of those items is on the
//!   step's footprint: the file's node, the folder it goes into, and every
//!   folder above either, on the disk, on Hearth and in the base, and the
//!   places its calls name (its name in its folder and the one it goes to,
//!   on the disk and on Hearth), which no pending batch may have given or
//!   taken from any item. Such a step reads and writes nothing those
//!   batches changed, and its calls change no folder; the batches it goes ahead of are other items'
//!   results, whose recovery reads nothing the step changes. Its own rows,
//!   written by an earlier step, are on the footprint, so they are durable
//!   before its first call. So many transfers in flight share one flush:
//!   one flush covers the results of the calls before it and the rows of
//!   the calls after it (the lead's grouping, 2026-11-29).
//! - A download's step on its own temporary file (its read from Hearth,
//!   its writes into the file, the hash read of it, its times, flush and
//!   look), once the operation's row that names the file is durable. That
//!   file is known to nothing but that row, and whatever the row says
//!   after a cut (an earlier count of bytes, `Transferring` instead of
//!   `Verified`), the next step reads the file again or resumes it and
//!   checks the hash before anything is visible (I4, I5).
//! - The root check's two reads (the root's marker and its volume), when
//!   every batch pending is about single items: a read changes nothing
//!   outside, so no recovery depends on it, and what the engine learns
//!   from it is committed after it like any other news. (Not after a
//!   wide batch: the root's own rows are meta values.)
//! - Every other call: everything committed is durable first.
//!
//! What this module keeps true:
//!
//! - `unsynced` is true exactly while a batch applied since the last
//!   `sync` may be lost.
//! - `pending_nodes` holds every node a batch applied since the last
//!   `sync` wrote rows of, `pending_places` every place (a folder and a
//!   name, on the disk or on Hearth) one of them gave to or took from an
//!   item, and `pending_wide` is true when one wrote more than single
//!   items or what it wrote is not known (a start). All are cleared only
//!   by `sync`.
//! - `step` is set only while `Engine::run_op` steps an operation the rule
//!   lets go ahead, with that step's footprint, read before the step makes
//!   any call or commits anything.
//! - `temp_durable` holds exactly the downloads whose durable row names
//!   their temporary file (`Transferring`, `Verified`): it is updated from
//!   the rows written since the last `sync` (`temp_pending`) only when
//!   they become durable.

use std::collections::{BTreeMap, BTreeSet};

use super::{Engine, EngineResult};
use crate::env::Env;
use crate::ids::{Kind, NodeId, OpId, RemoteId};
use crate::names::{NameKey, key_of_str, to_nfc};
use crate::store::{Batch, Store, Write, WriteAbout};
use crate::tree::{NodeRecord, OpKind, OpRow, OpState};

/// A place an item can hold: a folder and a name, on the disk (the
/// folder's node and the name's key on the volume) or on Hearth (the
/// folder's entry and the NFC name).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// On the disk.
    Disk(NodeId, NameKey),
    /// On Hearth.
    Hearth(RemoteId, String),
}

/// What the engine knows of its batches' durability.
#[derive(Debug)]
pub(super) struct Durability {
    /// A batch applied since the last `sync` may be lost to a power cut.
    unsynced: bool,
    /// The nodes whose rows the batches since the last `sync` wrote.
    pending_nodes: BTreeSet<NodeId>,
    /// The places those batches gave to or took from an item.
    pending_places: BTreeSet<Place>,
    /// A batch since the last `sync` wrote more than single items' rows,
    /// or what was written is not known.
    pending_wide: bool,
    /// The operation step under way that may go ahead of independent
    /// batches, and its footprint.
    step: Option<Footprint>,
    /// Downloads whose durable row names their temporary file.
    temp_durable: BTreeSet<OpId>,
    /// The operations written since the last `sync`, each with whether its
    /// last row written names its temporary file (false: another state, or
    /// removed).
    temp_pending: BTreeMap<OpId, bool>,
    /// How many times `sync` was called (the figures in
    /// docs/performance.md count flushes by it).
    syncs: u64,
}

/// A file transfer's step: the operation and the nodes its calls name or
/// reach (the module's rule).
#[derive(Debug)]
struct Footprint {
    /// The operation stepping.
    op: OpId,
    /// Its node.
    node: NodeId,
    /// Its node, the folder it goes into, and every folder above either.
    nodes: BTreeSet<NodeId>,
    /// The places its calls name: its own and the one it goes to.
    places: BTreeSet<Place>,
}

impl Durability {
    /// At a start: what an earlier life committed may not be durable yet
    /// (a process that stopped leaves its last commits in the system's
    /// buffers), and what it wrote is not known, so the first call to the
    /// outside makes it durable.
    pub(super) fn at_start() -> Durability {
        Durability {
            unsynced: true,
            pending_nodes: BTreeSet::new(),
            pending_places: BTreeSet::new(),
            pending_wide: true,
            step: None,
            temp_durable: BTreeSet::new(),
            temp_pending: BTreeMap::new(),
            syncs: 0,
        }
    }

    /// Whether the step under way may make its calls with the batches now
    /// pending (the module's rule).
    fn step_goes_ahead(&self) -> bool {
        self.step.as_ref().is_some_and(|f| {
            !self.pending_wide
                && self.pending_nodes.is_disjoint(&f.nodes)
                && self.pending_places.is_disjoint(&f.places)
        })
    }
}

/// Whether an operation's row names a temporary file the download's own
/// steps write and read.
fn names_its_temp(kind: OpKind, state: OpState) -> bool {
    kind == OpKind::Download && matches!(state, OpState::Transferring | OpState::Verified)
}

/// How many nodes a footprint may hold before it is taken as too large to
/// be worth reading (a step past it simply flushes first).
const FOOTPRINT_MAX: usize = 256;

impl<S: Store> Engine<S> {
    /// Applies a batch that need not be durable yet: it will be before the
    /// next call to the outside that could depend on it.
    pub(super) fn apply_batch(&mut self, batch: Batch) -> EngineResult<()> {
        for w in &batch {
            match w {
                Write::PutOp(o) => {
                    self.durability
                        .temp_pending
                        .insert(o.id, names_its_temp(o.kind, o.state));
                }
                Write::DelOp(id) => {
                    self.durability.temp_pending.insert(*id, false);
                }
                _ => {}
            }
            match w.about() {
                WriteAbout::Node(n) => {
                    self.durability.pending_nodes.insert(n);
                }
                WriteAbout::Nodes(a, b) => {
                    self.durability.pending_nodes.extend([a, b]);
                }
                WriteAbout::Op(id) => match self.node_of_op(id, &batch)? {
                    Some(n) => {
                        self.durability.pending_nodes.insert(n);
                    }
                    None => self.durability.pending_wide = true,
                },
                WriteAbout::Counter => {}
                WriteAbout::Everything => self.durability.pending_wide = true,
            }
        }
        self.note_places(&batch)?;
        self.store.apply_unsynced(batch)?;
        self.durability.unsynced = true;
        Ok(())
    }

    /// Notes the places a batch gives to or takes from items: each changed
    /// picture's place before it (read now, before the batch applies) and
    /// after it (from the row written).
    fn note_places(&mut self, batch: &Batch) -> EngineResult<()> {
        if self.durability.pending_wide {
            // No step goes ahead until the next `sync`, which forgets the
            // places: they need not be read.
            return Ok(());
        }
        let mut old: BTreeMap<NodeId, Option<NodeRecord>> = BTreeMap::new();
        for w in batch {
            let (n, new) = match w {
                Write::PutLocal(l) => (l.node, l.parent.map(|p| Place::Disk(p, l.key.clone()))),
                Write::PutRemote(r) => (
                    r.node,
                    r.parent.clone().map(|p| Place::Hearth(p, r.name.clone())),
                ),
                Write::DelLocal(n) | Write::DelRemote(n) | Write::DelNode(n) => (*n, None),
                _ => continue,
            };
            if let std::collections::btree_map::Entry::Vacant(v) = old.entry(n) {
                v.insert(self.store.node(n)?);
            }
            if let Some(rec) = old.get(&n).and_then(Option::as_ref) {
                self.durability.pending_places.extend(places_of(rec));
            }
            self.durability.pending_places.extend(new);
        }
        Ok(())
    }

    /// The node of an operation a write is about: the step's own, one the
    /// same batch writes, or the journal's (read before the batch applies,
    /// so a removed operation is still there).
    fn node_of_op(&self, id: OpId, batch: &Batch) -> EngineResult<Option<NodeId>> {
        if let Some(f) = &self.durability.step
            && f.op == id
        {
            return Ok(Some(f.node));
        }
        let written = batch.iter().find_map(|w| match w {
            Write::PutOp(o) if o.id == id => Some(o.node),
            _ => None,
        });
        if written.is_some() {
            return Ok(written);
        }
        Ok(self.store.op(id)?.map(|o| o.node))
    }

    /// Commits a batch of the person's or the host's choice (a call outside
    /// `step`), durable before the call returns: nothing may follow it for
    /// long.
    pub(super) fn commit_now(&mut self, batch: Batch) -> EngineResult<()> {
        self.commit(batch)?;
        self.make_durable()
    }

    /// Makes every batch applied so far durable.
    pub(super) fn make_durable(&mut self) -> EngineResult<()> {
        if !self.durability.unsynced {
            return Ok(());
        }
        self.store.sync()?;
        let d = &mut self.durability;
        d.unsynced = false;
        d.syncs += 1;
        d.pending_nodes.clear();
        d.pending_places.clear();
        d.pending_wide = false;
        for (id, names) in std::mem::take(&mut d.temp_pending) {
            if names {
                d.temp_durable.insert(id);
            } else {
                d.temp_durable.remove(&id);
            }
        }
        Ok(())
    }

    /// How many flushes this engine has asked of its store (for the
    /// benchmarks: docs/performance.md).
    #[must_use]
    pub fn flushes(&self) -> u64 {
        self.durability.syncs
    }

    /// The world, once every batch the call could depend on is durable:
    /// the one way the engine reaches the disk or Hearth (the module's
    /// rule).
    pub(super) fn outside<'e, 'w>(
        &mut self,
        env: &'e mut Env<'w>,
    ) -> EngineResult<&'e mut Env<'w>> {
        if self.durability.unsynced && !self.durability.step_goes_ahead() {
            self.make_durable()?;
        }
        Ok(env)
    }

    /// The world for the root check's reads (the module's rule): at once
    /// when every batch pending is about single items, else as `outside`.
    pub(super) fn outside_to_read_root<'e, 'w>(
        &mut self,
        env: &'e mut Env<'w>,
    ) -> EngineResult<&'e mut Env<'w>> {
        if self.durability.unsynced && self.durability.pending_wide {
            self.make_durable()?;
        }
        Ok(env)
    }

    /// The world for a download's step on its own temporary file: at once
    /// when the row that names the file is durable, else as `outside`
    /// (the module's exception).
    pub(super) fn outside_for_temp<'e, 'w>(
        &mut self,
        env: &'e mut Env<'w>,
        op: OpId,
    ) -> EngineResult<&'e mut Env<'w>> {
        if self.durability.temp_durable.contains(&op) {
            return Ok(env);
        }
        self.outside(env)
    }

    /// Marks the start of an operation's step: a file's transfer gets its
    /// footprint, read now, so its calls may go ahead of batches about
    /// other items (the module's rule). Ended by `end_step`.
    pub(super) fn begin_step(&mut self, op: &OpRow) -> EngineResult<()> {
        self.durability.step = None;
        if !matches!(
            op.kind,
            OpKind::Download | OpKind::Upload | OpKind::UploadNew
        ) {
            return Ok(());
        }
        let Some(rec) = self.store.node(op.node)? else {
            return Ok(());
        };
        let kinds = [
            rec.local.as_ref().map(|l| l.kind),
            rec.remote.as_ref().map(|r| r.kind),
            rec.synced.as_ref().map(|s| s.kind),
        ];
        if kinds.contains(&Some(Kind::Folder)) {
            return Ok(());
        }
        let mut nodes = BTreeSet::new();
        let mut todo: Vec<NodeId> = [Some(op.node), op.target_parent]
            .into_iter()
            .flatten()
            .collect();
        while let Some(n) = todo.pop() {
            if !nodes.insert(n) {
                continue;
            }
            if nodes.len() > FOOTPRINT_MAX {
                return Ok(());
            }
            let Some(r) = self.store.node(n)? else {
                continue;
            };
            todo.extend(r.local.and_then(|l| l.parent));
            todo.extend(r.synced.and_then(|s| s.parent));
            if let Some(p) = r.remote.and_then(|x| x.parent) {
                todo.extend(self.store.node_by_remote(&p)?);
            }
        }
        let mut places: BTreeSet<Place> = places_of(&rec).collect();
        if let (Some(parent), Some(name)) = (op.target_parent, &op.target_name) {
            places.insert(Place::Disk(parent, key_of_str(name, &self.cfg.volume)));
            if let Some(r) = self.store.node(parent)?.and_then(|p| p.remote) {
                places.insert(Place::Hearth(r.id, to_nfc(name)));
            }
        }
        self.durability.step = Some(Footprint {
            op: op.id,
            node: op.node,
            nodes,
            places,
        });
        Ok(())
    }

    /// Marks the end of an operation's step: later calls flush first again,
    /// unless another step's footprint lets them go ahead.
    pub(super) fn end_step(&mut self) {
        self.durability.step = None;
    }
}

/// The places a node's pictures hold now, on the disk and on Hearth.
fn places_of(rec: &NodeRecord) -> impl Iterator<Item = Place> + '_ {
    let disk = rec
        .local
        .as_ref()
        .and_then(|l| l.parent.map(|p| Place::Disk(p, l.key.clone())));
    let hearth = rec
        .remote
        .as_ref()
        .and_then(|r| r.parent.clone().map(|p| Place::Hearth(p, r.name.clone())));
    disk.into_iter().chain(hearth)
}

#[cfg(test)]
mod tests {
    //! The rule's conditions one by one, on a small tree: the root (1), a
    //! folder `d` (2) in it, files `a.txt` (3) and `old.txt` (4) in `d`,
    //! and a file of Hearth's (5) that a download brings into `d` as
    //! `new.txt`.

    use super::super::Engine;
    use crate::config::Config;
    use crate::ids::{FileId, Kind, MountId, NodeId, OpId};
    use crate::memstore::MemStore;
    use crate::names::{LocalName, NameKey, VolumeRules};
    use crate::store::{MetaKey, Store, Write};
    use crate::tree::{LocalRow, OpKind, OpRow, OpState};

    fn local(n: u64, parent: Option<u64>, name: &str, kind: Kind) -> Write {
        Write::PutLocal(LocalRow {
            node: NodeId(n),
            parent: parent.map(NodeId),
            name: LocalName(name.as_bytes().to_vec()),
            key: NameKey(name.to_owned()),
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
        })
    }

    fn download(node: u64, name: &str) -> OpRow {
        OpRow {
            id: OpId(1),
            kind: OpKind::Download,
            node: NodeId(node),
            state: OpState::Planned,
            attempt: 0,
            next_try_ns: None,
            condition: None,
            target_parent: Some(NodeId(2)),
            target_name: Some(name.to_owned()),
            expect_hash: None,
            created_ns: 0,
        }
    }

    /// The tree durable, the download journalled, and the engine's start
    /// flushed.
    fn engine(op: &OpRow) -> Engine<MemStore> {
        let mut store = MemStore::new();
        let mut b = Vec::new();
        for n in 1..=5 {
            b.push(Write::PutNode(NodeId(n), MountId("home".into())));
        }
        b.push(local(1, None, "", Kind::Folder));
        b.push(local(2, Some(1), "d", Kind::Folder));
        b.push(local(3, Some(2), "a.txt", Kind::File));
        b.push(local(4, Some(2), "old.txt", Kind::File));
        b.push(Write::PutOp(op.clone()));
        store.apply(b).expect("applies");
        let cfg = Config::recommended("Laptop", VolumeRules::LINUX);
        let mut e = Engine::new(store, cfg).expect("valid settings");
        e.make_durable().expect("flushes");
        e
    }

    /// Whether the download's step may make its calls after `pending`.
    fn goes_ahead(op: &OpRow, pending: Vec<Write>) -> bool {
        let mut e = engine(op);
        e.apply_batch(pending).expect("applies");
        e.begin_step(op).expect("reads");
        let ahead = e.durability.step_goes_ahead();
        e.end_step();
        ahead
    }

    #[test]
    fn a_transfer_goes_ahead_of_another_items_rows() {
        let op = download(5, "new.txt");
        assert!(goes_ahead(&op, vec![Write::MarkDirty(NodeId(3))]));
        assert!(goes_ahead(
            &op,
            vec![local(3, Some(2), "a.txt", Kind::File)]
        ));
    }

    #[test]
    fn a_transfer_waits_for_its_own_rows() {
        let op = download(5, "new.txt");
        let mut again = op.clone();
        again.state = OpState::Transferring;
        assert!(!goes_ahead(&op, vec![Write::PutOp(again)]));
        assert!(!goes_ahead(&op, vec![Write::MarkDirty(NodeId(5))]));
    }

    #[test]
    fn a_transfer_waits_for_the_folders_above_it() {
        let op = download(5, "new.txt");
        assert!(!goes_ahead(&op, vec![local(2, Some(1), "e", Kind::Folder)]));
        assert!(!goes_ahead(&op, vec![Write::MarkDirty(NodeId(1))]));
    }

    #[test]
    fn a_transfer_waits_for_a_place_it_names_given_or_taken() {
        // Another file takes the name the download goes to.
        let op = download(5, "new.txt");
        assert!(!goes_ahead(
            &op,
            vec![local(3, Some(2), "new.txt", Kind::File)]
        ));
        // Another file leaves the name the download goes to.
        let op = download(5, "old.txt");
        assert!(!goes_ahead(
            &op,
            vec![local(4, Some(2), "gone.txt", Kind::File)]
        ));
    }

    #[test]
    fn a_transfer_waits_for_a_wide_batch() {
        let op = download(5, "new.txt");
        assert!(!goes_ahead(
            &op,
            vec![Write::PutMeta(MetaKey::MountsTag, "t".into())]
        ));
    }

    #[test]
    fn a_folders_step_and_a_start_go_ahead_of_nothing() {
        let mut op = download(2, "x");
        op.kind = OpKind::MkdirLocal;
        assert!(!goes_ahead(&op, vec![Write::MarkDirty(NodeId(3))]));
        // A new engine knows nothing of what its store holds unflushed.
        let op = download(5, "new.txt");
        let mut e = engine(&op);
        e.durability = super::Durability::at_start();
        e.begin_step(&op).expect("reads");
        assert!(!e.durability.step_goes_ahead());
    }
}
