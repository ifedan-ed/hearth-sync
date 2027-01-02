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
//! - The calls of a step of a file's transfer (a download, an upload) in a
//!   state that moves its bytes (not `Aborting`: see below), when every
//!   batch pending is about single items (no meta value, mount, selection,
//!   listing or count) and none of those items is on the step's
//!   footprint: the file's node, the folder it goes into, and every
//!   folder above either, on the disk, on Hearth and in the base, and the
//!   places its calls name (its name in its folder and the one it goes to,
//!   on the disk and on Hearth), which no item a pending batch wrote any
//!   row of (its pictures, its base, its operation, its dirty mark, its
//!   wait or its listing) held before that batch or holds after it. Such a step reads and writes nothing those
//!   batches changed, and its calls change no folder; the batches it goes ahead of are other items'
//!   results, whose recovery reads nothing the step changes. Its own rows,
//!   written by an earlier step, are on the footprint, so they are durable
//!   before its first call. So many transfers in flight share one flush:
//!   one flush covers the results of the calls before it and the rows of
//!   the calls after it (the lead's grouping, 2026-11-29). Every row a
//!   batch writes counts, the planner's bookkeeping included: the test
//!   kit's witness counts the same rows (review 2026-11-29 delta, F2), so
//!   the rule and its outside check are one rule.
//! - Not an upload in `Aborting`: its call (`upload_abort`) names the
//!   session's target as it was when the session began, which a resync
//!   may since have given to another node (a 412 `epoch`, R26); the
//!   pictures that make a footprint no longer show it (review 2026-11-29
//!   delta, F1). Nor a download in `Aborting`, which only clears its
//!   temporary file. Both are rare and flush first.
//! - A download's step on its own temporary file (its read from Hearth,
//!   its writes into the file, the hash read of it, its times, flush and
//!   look), once the operation's row that names the file is durable. That
//!   file is known to nothing but that row, and whatever the row says
//!   after a cut (an earlier count of bytes, `Transferring` instead of
//!   `Verified`), the next step reads the file again or resumes it and
//!   checks the hash before anything is visible (I4, I5). Not once a row
//!   of the download written since names another state (its swap, its
//!   abort): the exception follows the operation's present row.
//! - The root check's two reads (the root's marker and its volume), when
//!   every batch pending is about single items: a read changes nothing
//!   outside, so no recovery depends on it, and what the engine learns
//!   from it is committed after it like any other news. (Not after a
//!   wide batch: the root's own rows are meta values.)
//! - The scanner's read of a file at rest (the two looks at it and the
//!   read between them that hash it: `begin_read`), when every batch
//!   pending is about single items and none of them wrote a row of the
//!   file's node or of a folder above it by the disk's picture, or gave
//!   or took the place it is read at. A read changes nothing outside, so
//!   no recovery depends on it (as for the root's marker), and what it
//!   learns is committed after it like any other news; a cut that loses
//!   the hash has the file hashed again. With its own rows pending (the
//!   scan that found it) the read waits for them. Without this a first
//!   scan flushed once for every file it hashed: each hash's row was
//!   pending when the next file was looked at (200,000 files: twelve
//!   minutes before the first transfer; docs/performance.md,
//!   2026-12-10).
//! - Every other call: everything committed is durable first. A call a
//!   step makes for another item than its own (`outside_for_another`:
//!   the resync a refusal of the step's write starts clears the temporary
//!   files of the mount's other downloads) is one of these: the step's
//!   footprint covers its own item only, and another download's rows
//!   written by its own step and pending name the very file removed
//!   (the simulator's seeds 23805 and 23589).
//!
//! What this module keeps true:
//!
//! - `unsynced` is true exactly while a batch applied since the last
//!   `sync` may be lost.
//! - `pending_nodes` holds every node a batch applied since the last
//!   `sync` wrote rows of, `pending_places` every place (a folder and a
//!   name, on the disk or on Hearth) one of them gave to or took from an
//!   item (a row that waits without a key of its own still counts at its
//!   name: `disk_places`), and `pending_wide` is true when one wrote more than single
//!   items or what it wrote is not known (a start). All are cleared only
//!   by `sync`.
//! - `step` is set only while `Engine::run_op` steps a file's transfer;
//!   its footprint is read when a call of the step first meets batches
//!   pending, from the pictures and the base as they are then (`footprint` and
//!   `footprint_read` hold it for the rest of the step).
//! - `chains` holds, for folders, the folder and every folder above it,
//!   and the folder's entry on Hearth, as the store had them when read;
//!   `chain_entries` finds those folders by their entry; `chained` is
//!   every node in them. A batch that writes a node in `chained` empties
//!   all three, so no chain is ever read from rows that changed since.
//! - `noted` holds the nodes a batch since the last `sync` wrote any row
//!   of; the places each held before the first such batch, and every place
//!   a picture or base written since gives it, are in `pending_places`:
//!   their earlier places need not be read again.
//! - `temp_durable` holds exactly the downloads whose durable row names
//!   their temporary file (`Transferring`, `Verified`): it is updated from
//!   the rows written since the last `sync` (`temp_pending`) only when
//!   they become durable.

use std::collections::{BTreeMap, BTreeSet};

use super::{Engine, EngineResult};
use crate::env::Env;
use crate::ids::{Kind, NodeId, OpId, RemoteId};
use crate::names::{NameKey, key_of_str, name_key, to_nfc};
use crate::store::{Batch, Store, Write, WriteAbout};
use crate::tree::{LocalRow, NodeRecord, OpKind, OpRow, OpState};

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
    /// The file transfer whose step is under way.
    step: Option<OpRow>,
    /// The file the scanner is reading at rest (its hash), while it
    /// does (`begin_read`).
    reading: Option<NodeId>,
    /// Its footprint, once read (`None` in it: not a file's transfer
    /// after all, or too large to read).
    footprint: Option<Footprint>,
    /// Whether `footprint` was read in this step.
    footprint_read: bool,
    /// Folders' chains: the folder and every folder above it, and the
    /// folder's entry on Hearth.
    chains: BTreeMap<NodeId, (BTreeSet<NodeId>, Option<RemoteId>)>,
    /// The folders in `chains` by their entry on Hearth.
    chain_entries: BTreeMap<RemoteId, NodeId>,
    /// Every node in `chains`.
    chained: BTreeSet<NodeId>,
    /// The nodes whose present places are in `pending_places`.
    noted: BTreeSet<NodeId>,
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

/// A file transfer's step: the nodes its calls name or reach, and the
/// places they name (the module's rule).
#[derive(Debug)]
struct Footprint {
    /// Its node, the folder it goes into, and every folder above either.
    nodes: BTreeSet<NodeId>,
    /// The places its calls name: its own and the one it goes to.
    places: BTreeSet<Place>,
    /// Its own places, as its pictures held them when it was read.
    own: Vec<Place>,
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
            reading: None,
            footprint: None,
            footprint_read: false,
            chains: BTreeMap::new(),
            chain_entries: BTreeMap::new(),
            chained: BTreeSet::new(),
            noted: BTreeSet::new(),
            temp_durable: BTreeSet::new(),
            temp_pending: BTreeMap::new(),
            syncs: 0,
        }
    }

    /// Notes that a batch writes rows of a node: a chain through it may no
    /// longer be the store's.
    fn note_node(&mut self, n: NodeId) {
        self.pending_nodes.insert(n);
        if self.chained.contains(&n) {
            self.chains.clear();
            self.chain_entries.clear();
            self.chained.clear();
        }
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
        let mut about = Vec::with_capacity(batch.len());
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
                // A transfer row that records the place a download's file
                // goes aside to (a conflict copy's, 3.10) is what a crash
                // after that rename needs: no call on the temporary file
                // goes ahead of it (its witness counts the same). A guard
                // for a state not reached today: the engine writes an
                // aside place only after the `Swapping` row (a download's
                // replace, `MoveLocal`'s two-step rename, `DeleteLocal`'s
                // put-back), which already ends the exception, so only
                // the unit case reaches this arm (review 2026-11-30 delta,
                // G6). It is kept so that a later step writing an aside
                // place while the temp exception holds cannot go ahead of
                // it.
                Write::PutTransfer(t) if t.aside.is_some() => {
                    self.durability.temp_pending.insert(t.op, false);
                }
                _ => {}
            }
            match w.about() {
                WriteAbout::Node(n) => about.push(n),
                WriteAbout::Nodes(a, b) => about.extend([a, b]),
                WriteAbout::Op(id) => match self.node_of_op(id, &batch)? {
                    Some(n) => about.push(n),
                    // An operation neither the journal nor the batch knows:
                    // which item it is about cannot be told, so it counts
                    // as wide (the witness does the same).
                    None => self.durability.pending_wide = true,
                },
                WriteAbout::Counter => {}
                WriteAbout::Everything => self.durability.pending_wide = true,
            }
        }
        for &n in &about {
            self.durability.note_node(n);
        }
        self.note_places(&batch, &about)?;
        if batch
            .iter()
            .any(|w| matches!(w, Write::PutMount(_) | Write::DelMount(_)))
        {
            *self.mount_roots.borrow_mut() = None;
        }
        self.store.apply_unsynced(batch)?;
        self.durability.unsynced = true;
        Ok(())
    }

    /// Notes the places of the items a batch writes any row of (`about`):
    /// the places each held before it (read now, before the batch applies,
    /// for a node not written since the last `sync`; otherwise they are
    /// noted already), and the place each picture or base it writes gives
    /// (from the row written). A dirty mark or a wait changes no place, but
    /// the item's present place counts all the same: the rule counts every
    /// row (the module's comment), as its witness does.
    fn note_places(&mut self, batch: &Batch, about: &[NodeId]) -> EngineResult<()> {
        if self.durability.pending_wide {
            // No step goes ahead until the next `sync`, which forgets the
            // places: they need not be read.
            return Ok(());
        }
        for &n in about {
            if !self.durability.noted.insert(n) {
                continue;
            }
            // The step's own node: its places were read with its footprint,
            // and nothing wrote it since (it would be noted).
            let d = &mut self.durability;
            match (&d.step, &d.footprint) {
                (Some(op), Some(f)) if op.node == n => {
                    d.pending_places.extend(f.own.iter().cloned());
                }
                _ => {
                    if let Some(rec) = self.store.node(n)? {
                        let held = self.places_of(&rec);
                        self.durability.pending_places.extend(held);
                    }
                }
            }
        }
        for w in batch {
            let new = match w {
                Write::PutLocal(l) => {
                    let places = self.disk_places(l);
                    self.durability.pending_places.extend(places);
                    continue;
                }
                Write::PutRemote(r) => r.parent.clone().map(|p| Place::Hearth(p, r.name.clone())),
                Write::PutSynced(s) => s
                    .parent
                    .map(|p| Place::Disk(p, key_of_str(&s.name, &self.cfg.volume))),
                _ => continue,
            };
            self.durability.pending_places.extend(new);
        }
        Ok(())
    }

    /// The node of an operation a write is about: the step's own, one the
    /// same batch writes, or the journal's (read before the batch applies,
    /// so a removed operation is still there).
    fn node_of_op(&self, id: OpId, batch: &Batch) -> EngineResult<Option<NodeId>> {
        if let Some(op) = &self.durability.step
            && op.id == id
        {
            return Ok(Some(op.node));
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
        d.noted.clear();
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
        if self.durability.unsynced && !self.step_goes_ahead()? && !self.read_goes_ahead()? {
            self.make_durable()?;
        }
        Ok(env)
    }

    /// The world once everything committed is durable, whatever step is
    /// under way: for a call the step makes for another item than its own
    /// (the module's rule). The step's footprint says nothing of that
    /// item, so the call never goes ahead of a batch: the resync a 412
    /// `epoch` of the step's write starts removes the temporary file of
    /// each other download of the mount, whose last range's rows, written
    /// by its own step, may still be pending (seeds 23805 and 23589). A
    /// cut that kept the removal and lost those rows left the journal
    /// naming a file that was gone.
    pub(super) fn outside_for_another<'e, 'w>(
        &mut self,
        env: &'e mut Env<'w>,
    ) -> EngineResult<&'e mut Env<'w>> {
        self.make_durable()?;
        Ok(env)
    }

    /// Whether the step under way may make its calls with the batches now
    /// pending (the module's rule). Its own rows pending, or a wide batch,
    /// say no at once; otherwise its footprint is read, once a step.
    fn step_goes_ahead(&mut self) -> EngineResult<bool> {
        let d = &self.durability;
        let Some(op) = &d.step else {
            return Ok(false);
        };
        if d.pending_wide || d.pending_nodes.contains(&op.node) {
            return Ok(false);
        }
        if !d.footprint_read {
            let op = op.clone();
            self.durability.footprint = self.footprint(&op)?;
            self.durability.footprint_read = true;
        }
        let d = &self.durability;
        Ok(d.footprint.as_ref().is_some_and(|f| {
            d.pending_nodes.is_disjoint(&f.nodes) && d.pending_places.is_disjoint(&f.places)
        }))
    }

    /// Whether the scanner's read of a file at rest may be made with the
    /// batches now pending (the module's rule): every one of them is
    /// about single items, none wrote a row of the file's node or of a
    /// folder above it by the disk's picture, and none gave or took the
    /// place the file is read at.
    fn read_goes_ahead(&mut self) -> EngineResult<bool> {
        let d = &self.durability;
        let Some(n) = d.reading else {
            return Ok(false);
        };
        if d.pending_wide || d.pending_nodes.contains(&n) {
            return Ok(false);
        }
        let Some(rec) = self.store.node(n)? else {
            return Ok(false);
        };
        let own = self.places_of(&rec);
        let above = match rec.local.as_ref().and_then(|l| l.parent) {
            Some(folder) => match self.chain(folder)? {
                Some((chain, _)) => chain,
                None => return Ok(false),
            },
            None => BTreeSet::new(),
        };
        let d = &self.durability;
        Ok(
            d.pending_nodes.is_disjoint(&above)
                && own.iter().all(|p| !d.pending_places.contains(p)),
        )
    }

    /// Marks the scanner's read of one file at rest (the looks and the
    /// read that hash it): its calls may go ahead of batches about other
    /// items (the module's rule). Ended by `end_read`.
    pub(super) fn begin_read(&mut self, n: NodeId) {
        self.durability.reading = Some(n);
    }

    /// Marks the end of the scanner's read of a file.
    pub(super) fn end_read(&mut self) {
        self.durability.reading = None;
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
        if self.temp_row_durable(op) {
            return Ok(env);
        }
        self.outside(env)
    }

    /// Whether a download's calls on its own temporary file may be made
    /// with batches pending (the module's exception): the durable row
    /// names the file, and no row written since says otherwise (its
    /// witness checks the same, F8). Asked for one step's call
    /// (`outside_for_temp`) and for the calls of many downloads made
    /// together (`exec::group`).
    pub(super) fn temp_row_durable(&self, op: OpId) -> bool {
        self.durability.temp_durable.contains(&op)
            && self.durability.temp_pending.get(&op) != Some(&false)
    }

    /// Marks the start of an operation's step: a file's transfer may go
    /// ahead of batches about other items (the module's rule). Ended by
    /// `end_step`.
    pub(super) fn begin_step(&mut self, op: &OpRow) {
        let d = &mut self.durability;
        // Not `Aborting`: the module's rule says why.
        d.step = (matches!(
            op.kind,
            OpKind::Download | OpKind::Upload | OpKind::UploadNew
        ) && op.state != OpState::Aborting)
            .then(|| op.clone());
        d.footprint = None;
        d.footprint_read = false;
    }

    /// A transfer's footprint, from the pictures as they are now: none
    /// when its node is a folder in any picture, or the footprint is too
    /// large to be worth reading. Its own places are those its pictures
    /// and base hold (`places_of`); the place it goes to is named both on
    /// the disk (the folder's node) and on Hearth (the folder's entry), so
    /// a pending item's local picture or base at that place, which names
    /// it by the folder's node, meets it too.
    fn footprint(&mut self, op: &OpRow) -> EngineResult<Option<Footprint>> {
        let Some(rec) = self.store.node(op.node)? else {
            return Ok(None);
        };
        let kinds = [
            rec.local.as_ref().map(|l| l.kind),
            rec.remote.as_ref().map(|r| r.kind),
            rec.synced.as_ref().map(|s| s.kind),
        ];
        if kinds.contains(&Some(Kind::Folder)) {
            return Ok(None);
        }
        let mut nodes = BTreeSet::from([op.node]);
        let mut folders: Vec<NodeId> = Vec::new();
        folders.extend(rec.local.as_ref().and_then(|l| l.parent));
        folders.extend(rec.synced.as_ref().and_then(|s| s.parent));
        if let Some(p) = rec.remote.as_ref().and_then(|r| r.parent.as_ref()) {
            match self.durability.chain_entries.get(p) {
                Some(f) => folders.push(*f),
                None => folders.extend(self.store.node_by_remote(p)?),
            }
        }
        let own: Vec<Place> = self.places_of(&rec);
        folders.extend(op.target_parent);
        let mut places: BTreeSet<Place> = own.iter().cloned().collect();
        for f in folders {
            let Some((chain, entry)) = self.chain(f)? else {
                return Ok(None);
            };
            nodes.extend(chain);
            if Some(f) == op.target_parent
                && let Some(name) = &op.target_name
            {
                places.insert(Place::Disk(f, key_of_str(name, &self.cfg.volume)));
                places.extend(entry.map(|e| Place::Hearth(e, to_nfc(name))));
            }
        }
        Ok(Some(Footprint { nodes, places, own }))
    }

    /// A folder and every folder above it, by every picture, and the
    /// folder's entry on Hearth: from `chains`, or read and kept there
    /// (none when too large).
    fn chain(
        &mut self,
        folder: NodeId,
    ) -> EngineResult<Option<(BTreeSet<NodeId>, Option<RemoteId>)>> {
        if let Some(c) = self.durability.chains.get(&folder) {
            return Ok(Some(c.clone()));
        }
        let mut entry = None;
        let mut nodes = BTreeSet::new();
        let mut todo = vec![folder];
        while let Some(n) = todo.pop() {
            if !nodes.insert(n) {
                continue;
            }
            if nodes.len() > FOOTPRINT_MAX {
                return Ok(None);
            }
            let Some(r) = self.store.node(n)? else {
                continue;
            };
            if n == folder {
                entry = r.remote.as_ref().map(|x| x.id.clone());
            }
            todo.extend(r.local.and_then(|l| l.parent));
            todo.extend(r.synced.and_then(|s| s.parent));
            if let Some(p) = r.remote.and_then(|x| x.parent) {
                todo.extend(self.store.node_by_remote(&p)?);
            }
        }
        let d = &mut self.durability;
        d.chained.extend(nodes.iter().copied());
        if let Some(e) = &entry {
            d.chain_entries.insert(e.clone(), folder);
        }
        d.chains.insert(folder, (nodes.clone(), entry.clone()));
        Ok(Some((nodes, entry)))
    }

    /// Marks the end of an operation's step: later calls flush first again,
    /// unless another step's footprint lets them go ahead.
    pub(super) fn end_step(&mut self) {
        let d = &mut self.durability;
        d.step = None;
        d.footprint = None;
        d.footprint_read = false;
    }
}

impl<S: Store> Engine<S> {
    /// The places a local picture names on the disk. A row whose place
    /// another item took waits under a key no name has (`scan`'s `gone`
    /// keys, `startup::parking_key`) and keeps its name until it is found
    /// again. The place of that name counts as well: a batch that moves the
    /// row on took it from there, as the disk and the witness name it.
    fn disk_places(&self, l: &LocalRow) -> Vec<Place> {
        let Some(p) = l.parent else {
            return Vec::new();
        };
        let mut places = vec![Place::Disk(p, l.key.clone())];
        if l.key.0.starts_with('\0')
            && let Some(key) = name_key(&l.name, &self.cfg.volume)
        {
            places.push(Place::Disk(p, key));
        }
        places
    }

    /// The places a node's pictures and base hold now: its local picture's
    /// and its base's on the disk (by the folder's node and the volume's
    /// key of the name), its remote picture's on Hearth.
    fn places_of(&self, rec: &NodeRecord) -> Vec<Place> {
        let disk = rec.local.as_ref().map_or_default(|l| self.disk_places(l));
        let base = rec.synced.as_ref().and_then(|s| {
            s.parent
                .map(|p| Place::Disk(p, key_of_str(&s.name, &self.cfg.volume)))
        });
        let hearth = rec
            .remote
            .as_ref()
            .and_then(|r| r.parent.clone().map(|p| Place::Hearth(p, r.name.clone())));
        disk.into_iter().chain(base).chain(hearth).collect()
    }
}

#[cfg(test)]
mod tests {
    //! The rule's conditions one by one, on a small tree: the root (1), a
    //! folder `d` (2) in it, files `a.txt` (3) and `old.txt` (4) in `d`,
    //! a file of Hearth's (5) that a download brings into `d` as
    //! `new.txt`, and two nodes (6, 7) a test gives pictures.

    use super::super::Engine;
    use crate::config::Config;
    use crate::ids::{FileId, Kind, MountId, NodeId, OpId, RemoteId};
    use crate::memstore::MemStore;
    use crate::names::{LocalName, NameKey, VolumeRules};
    use crate::store::{MetaKey, Store, Write};
    use crate::tree::{Crypt, LocalRow, OpKind, OpRow, OpState, RemoteRow, RowSource};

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
            sent_mtime_us: None,
        }
    }

    /// The tree durable, the download journalled, and the engine's start
    /// flushed.
    fn engine(op: &OpRow) -> Engine<MemStore> {
        let mut store = MemStore::new();
        let mut b = Vec::new();
        for n in 1..=7 {
            b.push(Write::PutNode(NodeId(n), MountId("home".into())));
        }
        b.push(local(1, None, "", Kind::Folder));
        b.push(local(2, Some(1), "d", Kind::Folder));
        b.push(local(3, Some(2), "a.txt", Kind::File));
        b.push(local(4, Some(2), "old.txt", Kind::File));
        b.push(Write::PutOp(op.clone()));
        store.apply(b).expect("applies");
        let cfg = Config::recommended("Laptop", crate::testkit::kit_volume(VolumeRules::LINUX));
        let mut e = Engine::new(store, cfg).expect("valid settings");
        e.make_durable().expect("flushes");
        e
    }

    /// Whether the download's step may make its calls after `pending`.
    fn goes_ahead(op: &OpRow, pending: Vec<Write>) -> bool {
        let mut e = engine(op);
        e.apply_batch(pending).expect("applies");
        e.begin_step(op);
        let ahead = e.step_goes_ahead().expect("reads");
        e.end_step();
        ahead
    }

    /// The temp exception (rule 3): a call on a download's temporary file
    /// goes ahead of the batches written since its row was durable,
    /// unless one of them records where the file goes aside (a conflict
    /// copy's place, 3.10), which a crash after that rename needs: then it
    /// flushes first. Mutant X3 of the delta review routed the conflict
    /// copy's rename through the exception, and nothing saw it.
    #[test]
    fn a_call_on_the_temp_waits_for_the_place_it_goes_aside_to() {
        let mut op = download(5, "new.txt");
        op.state = OpState::Transferring;
        let row = |aside: Option<&str>, done: u64| crate::tree::TransferRow {
            op: op.id,
            temp: Some(crate::names::LocalPath::from_strs(&[".hearthsync", "t"])),
            upload_id: None,
            total: 8,
            chunk_size: 0,
            done,
            expect_etag: None,
            new_file_id: None,
            aside: aside.map(|a| crate::names::LocalPath::from_strs(&["d", a])),
            blocks: false,
        };
        let mut w = crate::testkit::World::new(1, VolumeRules::LINUX);
        for (pending, flushes) in [
            (row(None, 4), false),
            (row(Some("new (conflict).txt"), 8), true),
        ] {
            let mut e = engine(&op);
            e.apply_batch(vec![
                Write::PutOp(op.clone()),
                Write::PutTransfer(row(None, 0)),
            ])
            .expect("applies");
            e.make_durable().expect("flushes");
            e.apply_batch(vec![Write::PutTransfer(pending)])
                .expect("applies");
            let mut env = w.env();
            e.outside_for_temp(&mut env, op.id).expect("ok");
            assert_eq!(
                e.store().unsynced_batches() == 0,
                flushes,
                "aside: {flushes}"
            );
        }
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

    /// A Hearth picture of node `n` in the folder entry `parent`.
    fn remote(n: u64, parent: Option<&str>, name: &str, kind: Kind) -> Write {
        Write::PutRemote(RemoteRow {
            node: NodeId(n),
            id: RemoteId(format!("e{n}")),
            mount: MountId("home".into()),
            parent: parent.map(|p| RemoteId(p.into())),
            name: name.into(),
            kind,
            size: 0,
            mtime_us: 0,
            etag: None,
            hash: None,
            exec: false,
            seq: 1,
            crypt: Crypt::None,
            departed: None,
            listed: 0,
            source: RowSource::Feed,
        })
    }

    #[test]
    fn an_upload_waits_for_a_batch_that_gives_its_place_on_hearth() {
        // `d` is on Hearth as `e2`; the person's new `new.txt` (6) goes up
        // into it. Another item (7), a file only Hearth has, is given the
        // place `new.txt` in `e2`: only the Hearth place meets it (it has
        // no local picture, so no place on the disk).
        let mut op = download(6, "new.txt");
        op.kind = OpKind::UploadNew;
        let mut e = engine(&op);
        e.apply_batch(vec![
            local(6, Some(2), "new.txt", Kind::File),
            remote(2, Some("e1"), "d", Kind::Folder),
        ])
        .expect("applies");
        e.make_durable().expect("flushes");
        e.apply_batch(vec![remote(7, Some("e2"), "new.txt", Kind::File)])
            .expect("applies");
        e.begin_step(&op);
        assert!(!e.step_goes_ahead().expect("reads"));
        e.end_step();
        // The same file given another name goes ahead.
        let mut e = engine(&op);
        e.apply_batch(vec![
            local(6, Some(2), "new.txt", Kind::File),
            remote(2, Some("e1"), "d", Kind::Folder),
        ])
        .expect("applies");
        e.make_durable().expect("flushes");
        e.apply_batch(vec![remote(7, Some("e2"), "other.txt", Kind::File)])
            .expect("applies");
        e.begin_step(&op);
        assert!(e.step_goes_ahead().expect("reads"));
        e.end_step();
    }

    #[test]
    fn a_transfer_waits_for_a_wait_or_a_listing_on_an_item_at_its_place() {
        // The person's own `new.txt` (6) stands where the download goes;
        // a batch that only parks it (a wait) or lists it still meets the
        // download's place: the rule counts every row (F2).
        let op = download(5, "new.txt");
        let mut e = engine(&op);
        e.apply_batch(vec![local(6, Some(2), "new.txt", Kind::File)])
            .expect("applies");
        e.make_durable().expect("flushes");
        e.apply_batch(vec![Write::Wait(NodeId(6), NodeId(5))])
            .expect("applies");
        e.begin_step(&op);
        assert!(!e.step_goes_ahead().expect("reads"));
        e.end_step();
    }

    #[test]
    fn a_transfer_waits_for_a_write_about_an_operation_nobody_knows() {
        // Which item it is about cannot be told: it counts as wide (F15).
        let op = download(5, "new.txt");
        assert!(!goes_ahead(&op, vec![Write::DelOp(OpId(99))]));
    }

    #[test]
    fn an_aborting_transfer_goes_ahead_of_nothing() {
        // F1: an abort names the session's target as it was, which the
        // pictures may no longer show.
        let mut op = download(5, "new.txt");
        op.kind = OpKind::Upload;
        op.state = OpState::Aborting;
        assert!(!goes_ahead(&op, vec![Write::MarkDirty(NodeId(3))]));
    }

    #[test]
    fn a_chain_is_read_again_after_a_folder_moves() {
        // The footprint is read (and `d`'s chain kept), then `d` moves into
        // a new folder `e` (6), which becomes durable: a batch on `e` must
        // stop the download, so the kept chain cannot be the old one.
        let op = download(5, "new.txt");
        let mut e = engine(&op);
        e.apply_batch(vec![Write::MarkDirty(NodeId(3))])
            .expect("applies");
        e.begin_step(&op);
        assert!(e.step_goes_ahead().expect("reads"));
        e.end_step();
        e.apply_batch(vec![
            local(6, Some(1), "e", Kind::Folder),
            local(2, Some(6), "d", Kind::Folder),
        ])
        .expect("applies");
        e.make_durable().expect("flushes");
        e.apply_batch(vec![Write::MarkDirty(NodeId(6))])
            .expect("applies");
        e.begin_step(&op);
        assert!(!e.step_goes_ahead().expect("reads"));
        e.end_step();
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
        e.begin_step(&op);
        assert!(!e.step_goes_ahead().expect("reads"));
    }
}
