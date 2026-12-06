//! The core's interface to its state database (docs/sync.md 3.2), and the
//! consistency checker that runs after every simulated crash.
//!
//! Why the interface is shaped this way:
//!
//! - Reads are small and indexed (a node, its children, a lookup by id or
//!   by name key), so the planner works through indexes from a dirty set
//!   and never holds the tree in memory (3.12: a million files in 150 MB).
//! - Every change is a `Batch`: a list of writes applied all or nothing.
//!   A tree update and the journal entry of the operation that caused it
//!   commit together (3.2, "completion last"). There is no other way to
//!   write, so no code path can leave half a change behind.
//! - Two implementations follow the same contract: `MemStore` here (for
//!   the simulator, and the reference for the other) and the SQLite store
//!   in `hearth-sync-store`. The conformance suite (`store::conformance`)
//!   runs against both.

use std::fmt;

use crate::ids::{FileId, Hash, MountId, NodeId, OpId, RemoteId};
use crate::names::NameKey;
use crate::tree::{
    ConflictRow, FolderListRow, LocalRow, MassCountRow, MountRow, NodeRecord, OpKind, OpRow,
    OpState, ProblemRow, RecoveredRow, RemoteRow, Side, Subject, SwapMemberRow, SyncedRow,
    TransferRow,
};

#[cfg(any(test, feature = "testkit"))]
pub mod conformance;

/// Keys of the `meta` table: facts about the account, the server, the
/// device and the root, and the engine's counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MetaKey {
    /// Hearth's instance id the engine first connected to.
    InstanceId,
    /// The random id written in `.hearthsync/root` at set-up.
    RootMarker,
    /// The tag that begins every upload session id this store chooses
    /// (contract 10.1: chosen by the client, unique per account; the
    /// operation's id follows it). Random, written at the first start of
    /// the store, and never changed: a replaced root's new marker leaves
    /// it, so a session begun before is still aborted under its own id
    /// (R26), and a new store after a lost one draws its own, so its
    /// operation ids, which start again at 1, never name an old session.
    SessionTag,
    /// The sync root's volume id (`Fs::volume`), as found at set-up.
    Volume,
    /// What the sync root's volume answered to the probe
    /// (`volume::VolumeFacts::record`), stored at the first start and
    /// compared at every start (docs/sync.md 3.8): changed facts stop the
    /// engine (`PauseReason::VolumeChanged`) until the person sets the
    /// root up again (`Engine::confirm_replaced_root`), which stores the
    /// new ones. A store without it (one of schema 16 or older, or a lost
    /// database) takes the facts of its next start.
    VolumeFacts,
    /// The device id Hearth gave (sync-api.md 3).
    DeviceId,
    /// The last `mountsTag` read.
    MountsTag,
    /// The next node id to give.
    NextNode,
    /// The next operation id to give.
    NextOp,
    /// The next recovered file's id to give.
    NextRecovered,
    /// The next conflict record id to give.
    NextConflict,
    /// The feed round counter (contract 6.6 rule 7).
    FeedRound,
    /// The next listing generation.
    NextGeneration,
    /// The ignore rules, one per line.
    IgnoreRules,
    /// The node of the sync root, kept across a forgotten instance.
    RootNode,
    /// Present once this device has sent `X-Hearth-Epoch` with a write to
    /// this instance (sync-api.md 8.1): from then on every write carries
    /// it, whatever hello offers, since Hearth answers 428 to a write
    /// without it. Written before the first such write is sent; removed
    /// only with the instance (a new instance the person confirmed).
    EpochWrites,
    /// The mounts of an instance the person replaced by confirming a new
    /// one (E49): for each, its id, the node of its folder on the device,
    /// and whether it was an ask mount (`prompt: ask`) the person allowed.
    /// Written with the forgetting, removed by the first mounts answer
    /// applied after it, which takes a mount's folder as its root again
    /// when the folder is still at its place, and selects an allowed ask
    /// mount again.
    ForgottenMounts,
    /// The requests Hearth refused for the state they assumed (E23) and
    /// not yet sent again after a read of their entry: one line per node
    /// with an entry, the node's id and the entry's id, tab between.
    /// Written with the batches that change the set, so that a start (a
    /// power cut, a stop) holds what the life before held: the entry is
    /// read before any write of the node goes out (review 2026-11-29
    /// delta, F3). Absent when the set is empty.
    RefusedEntries,
    /// Written at a start that found the root's marker but a store that
    /// knew nothing (a lost database, I12): empty until the first mounts
    /// answer after it, which writes the ids of the mounts in it, one per
    /// line. Only a folder at the place of one of those mounts may be taken
    /// as the mount's folder for being the same as on Hearth (the lead's
    /// ruling Q1; review 2026-11-29 delta, F7): a mount that arrives later
    /// is new to the device, and a folder at its place is the person's
    /// (E49). Kept for the store's life: it only ever narrows.
    LostDatabaseMounts,
    /// The rule the stored name keys were built by
    /// (`names::VolumeRules::key_rule`). A start whose rules build keys
    /// otherwise (an engine whose comparison of case changed, or a newer
    /// Unicode version) builds every stored key again before anything is
    /// read by key, and stores its own rule. Absent in a store of an
    /// engine before the keys followed each system's measured case
    /// (2026-12-05), whose keys are then built again once.
    NameKeys,
}

impl MetaKey {
    /// Every key, for storage and dumps.
    pub const ALL: [MetaKey; 20] = [
        MetaKey::InstanceId,
        MetaKey::RootMarker,
        MetaKey::SessionTag,
        MetaKey::Volume,
        MetaKey::VolumeFacts,
        MetaKey::DeviceId,
        MetaKey::MountsTag,
        MetaKey::NextNode,
        MetaKey::NextOp,
        MetaKey::NextRecovered,
        MetaKey::NextConflict,
        MetaKey::FeedRound,
        MetaKey::NextGeneration,
        MetaKey::IgnoreRules,
        MetaKey::RootNode,
        MetaKey::EpochWrites,
        MetaKey::ForgottenMounts,
        MetaKey::RefusedEntries,
        MetaKey::LostDatabaseMounts,
        MetaKey::NameKeys,
    ];

    /// The key's name in the table.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            MetaKey::InstanceId => "instance_id",
            MetaKey::RootMarker => "root_marker",
            MetaKey::SessionTag => "session_tag",
            MetaKey::Volume => "volume",
            MetaKey::VolumeFacts => "volume_facts",
            MetaKey::DeviceId => "device_id",
            MetaKey::MountsTag => "mounts_tag",
            MetaKey::NextNode => "next_node",
            MetaKey::NextOp => "next_op",
            MetaKey::NextRecovered => "next_recovered",
            MetaKey::NextConflict => "next_conflict",
            MetaKey::FeedRound => "feed_round",
            MetaKey::NextGeneration => "next_generation",
            MetaKey::IgnoreRules => "ignore_rules",
            MetaKey::RootNode => "root_node",
            MetaKey::EpochWrites => "epoch_writes",
            MetaKey::ForgottenMounts => "forgotten_mounts",
            MetaKey::RefusedEntries => "refused_entries",
            MetaKey::LostDatabaseMounts => "lost_database_mounts",
            MetaKey::NameKeys => "name_keys",
        }
    }
}

/// The session tag a store of schema 9 or older used: the root marker's
/// first 16 letters and digits. The state database's step to schema 10
/// keeps it as `MetaKey::SessionTag`, so a session begun under it is
/// still aborted under its own id; a new store draws a random tag.
pub fn session_tag_of_marker(marker: &str) -> String {
    marker
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(16)
        .collect()
}

/// One change inside a batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// Set a meta value.
    PutMeta(MetaKey, String),
    /// Remove a meta value.
    DelMeta(MetaKey),
    /// Insert or replace a mount.
    PutMount(MountRow),
    /// Remove a mount (its nodes are removed by their own writes).
    DelMount(MountId),
    /// Create a node, or move it to another mount.
    PutNode(NodeId, MountId),
    /// Remove a node and every row about it (pictures, dirty mark,
    /// problems, the items a mass-change approval carried for it; an item
    /// of a running count stays: it is one of the count's, and in its line
    /// as an item that left the mount). Operations
    /// on it must be removed first.
    DelNode(NodeId),
    /// Insert or replace the remote picture. Fails if another node holds
    /// the same remote id.
    PutRemote(RemoteRow),
    /// Remove the remote picture.
    DelRemote(NodeId),
    /// Insert or replace the local picture. Fails if another node in the
    /// same folder holds the same name key.
    PutLocal(LocalRow),
    /// Remove the local picture.
    DelLocal(NodeId),
    /// Insert or replace the base.
    PutSynced(SyncedRow),
    /// Remove the base.
    DelSynced(NodeId),
    /// Insert or replace an operation.
    PutOp(OpRow),
    /// Remove an operation, its transfer and its swap members.
    DelOp(OpId),
    /// Insert or replace one member of a `SwapRemote` (by operation and
    /// position). Its operation and its node must exist; while it is
    /// there, its node cannot be removed (an operation acts on it).
    PutSwapMember(SwapMemberRow),
    /// Insert or replace a transfer's state. Its operation must exist.
    PutTransfer(TransferRow),
    /// Insert or replace a problem.
    PutProblem(ProblemRow),
    /// Remove a problem.
    DelProblem(Subject),
    /// Insert or replace a recovered file's record.
    PutRecovered(RecoveredRow),
    /// Remove a recovered file's record (the person took the file away).
    DelRecovered(crate::ids::RecoveredId),
    /// Record a conflict copy.
    PutConflict(ConflictRow),
    /// Mark a node as needing the planner (and end any wait of it).
    MarkDirty(NodeId),
    /// Park a dirty node until another node changes: the second id is the
    /// node it waits for, or `WAIT_ANY` for "any completed operation".
    /// Parked nodes are not returned by `dirty` (so a first sync of a
    /// million files does not plan the waiting ones again after every
    /// step), and are made dirty again by the engine in the batch that
    /// changes what they wait for.
    Wait(NodeId, NodeId),
    /// Unmark it (dirty or waiting).
    ClearDirty(NodeId),
    /// The person chose not to sync this folder (3.13).
    Unselect(NodeId),
    /// The person chose to sync it again.
    Reselect(NodeId),
    /// Insert or replace a folder's pending listing (by mount and folder).
    PutFolderList(FolderListRow),
    /// Remove a folder's pending listing: it was read to its last page, or
    /// is not needed any more.
    DelFolderList(MountId, RemoteId),
    /// Insert or replace the mass-change count of a mount and side.
    PutMassCount(MassCountRow),
    /// Remove the mass-change count of a mount and side, and every item
    /// recorded as counted in it.
    DelMassCount(MountId, Side),
    /// Record a node as counted in the mass-change count of a mount and
    /// side, so that a later pass does not count it again (E31: a file
    /// planned again and again was counted once per pass, "51 of 1").
    /// It records the kind of the operation counted and the item's place
    /// (`MassItem::place`), and replaces an item an approval carried (a
    /// new change of it counted afresh).
    PutMassCounted(MountId, Side, NodeId, OpKind, String),
    /// The item of a node leaves the mass-change count of a mount and
    /// side: the file it is was counted again under another node (put
    /// back as a new node, `MassItem::place`), whose item takes its place.
    DelMassCounted(MountId, Side, NodeId),
    /// The person approved a mass-change question, and this item was one
    /// it showed, counted for an operation of this kind, with this print
    /// of its entry, contents and places as shown (`MassItem::shown`). The
    /// item is kept, inserted where the question's own pass had not
    /// recorded it, as carried by that approval. Such an item is not
    /// counted again for the change approved while that change is still to
    /// be carried out as shown (planned again after a refusal, a restart
    /// or a resync), and it is not one of the next count's items. It
    /// leaves when the plan no longer holds that change as shown, when the
    /// operation that covers its node is done (both
    /// `DelApprovedMassCounted`), when its node is forgotten (`DelNode`),
    /// and with its count (`DelMassCount`); an item approved for a node
    /// already forgotten leaves with the answer that approves it. Any
    /// other change of the same file, or the same change after its content
    /// or place changed, counts afresh (R1, E59, MQ12; docs/core-design.md,
    /// the mass-change guard, point 4).
    ApproveMassItem(MountId, Side, NodeId, OpKind, u64),
    /// The items an approval carried for the node leave
    /// (`ApproveMassItem`), in every mount and side: an operation that
    /// covered it is done (its own, or a circle's it is a member of), or
    /// the plan no longer holds the change approved.
    DelApprovedMassCounted(NodeId),
    /// Record the person's Remove of a node listed `no_trash` (3.7, R52):
    /// where the computer has no trash for it, the node's removal or
    /// replace unlinks what it takes away if that is the content with this
    /// hash. Durable, because it is the person's explicit decision and must
    /// outlive a restart; bound to the content, so a file that changed
    /// since is asked about again. Its node must exist.
    PutRemovalApproval(NodeId, Hash),
    /// Remove the person's Remove of a node: used, or found to be for
    /// another content. `DelNode` removes it too.
    DelRemovalApproval(NodeId),
}

/// What one write is about, for the durability boundary
/// (docs/core-design.md): the node or nodes whose rows it changes, the
/// operation whose rows it changes (its node is the store's to say), or
/// more than any one item (meta values, mounts, selection, folder
/// listings, mass counts, recovered files, a problem at a path).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteAbout {
    /// One node's rows.
    Node(NodeId),
    /// Two nodes' rows (a conflict copy and the node it came from).
    Nodes(NodeId, NodeId),
    /// An operation's rows: its own, its transfer, its swap members.
    Op(OpId),
    /// An id counter (`MetaKey::NextNode` and its kin), written in the
    /// same batch as the rows that use the ids it hands out: no call reads
    /// it, and a power cut that loses it loses those rows with it.
    Counter,
    /// Something wider than one item.
    Everything,
}

impl Write {
    /// What this write is about. Every variant is named, with no catch-all,
    /// so a new kind of write must say what it touches before it builds.
    #[must_use]
    pub fn about(&self) -> WriteAbout {
        match self {
            Write::PutNode(n, _)
            | Write::DelNode(n)
            | Write::DelRemote(n)
            | Write::DelLocal(n)
            | Write::DelSynced(n)
            | Write::MarkDirty(n)
            | Write::Wait(n, _)
            | Write::ClearDirty(n)
            | Write::PutRemovalApproval(n, _)
            | Write::DelRemovalApproval(n)
            // Removes only this node's approved items (in every mount and
            // side), written with its operation's end: no unapproved count
            // changes, so no other node's question can depend on it. As
            // wide it flushed before the next call after every finished
            // operation, a flush a file on a first sync (5,131 became
            // 10,180 in the benchmark of 2026-12-04).
            | Write::DelApprovedMassCounted(n)
            | Write::PutProblem(ProblemRow {
                subject: Subject::Node(n),
                ..
            })
            | Write::DelProblem(Subject::Node(n)) => WriteAbout::Node(*n),
            Write::PutRemote(r) => WriteAbout::Node(r.node),
            Write::PutLocal(l) => WriteAbout::Node(l.node),
            Write::PutSynced(s) => WriteAbout::Node(s.node),
            Write::PutOp(o) => WriteAbout::Node(o.node),
            Write::PutSwapMember(m) => WriteAbout::Node(m.node),
            Write::PutConflict(c) => WriteAbout::Nodes(c.node, c.copy),
            Write::DelOp(id) => WriteAbout::Op(*id),
            Write::PutTransfer(t) => WriteAbout::Op(t.op),
            Write::PutMeta(
                MetaKey::NextNode
                | MetaKey::NextOp
                | MetaKey::NextRecovered
                | MetaKey::NextConflict
                | MetaKey::FeedRound
                | MetaKey::NextGeneration,
                _,
            ) => WriteAbout::Counter,
            Write::PutProblem(_)
            | Write::DelProblem(_)
            | Write::PutMeta(..)
            | Write::DelMeta(_)
            | Write::PutMount(_)
            | Write::DelMount(_)
            | Write::PutRecovered(_)
            | Write::DelRecovered(_)
            | Write::Unselect(_)
            | Write::Reselect(_)
            | Write::PutFolderList(_)
            | Write::DelFolderList(..)
            | Write::PutMassCount(_)
            | Write::DelMassCount(..)
            | Write::PutMassCounted(..)
            | Write::DelMassCounted(..)
            | Write::ApproveMassItem(..) => WriteAbout::Everything,
        }
    }
}

/// A list of writes applied all or nothing.
pub type Batch = Vec<Write>;

/// The target of a wait for "any completed operation" (no node has id 0).
pub const WAIT_ANY: NodeId = NodeId(0);

/// What went wrong in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// A write broke a promise of the schema (a duplicate name key, a
    /// remote id on two nodes, a transfer without its operation). Always
    /// a bug in the engine; the batch was not applied.
    Constraint(String),
    /// The database could not be read or written (disk full, I/O error).
    /// The last committed state stands.
    Io(String),
    /// The database's content is not what this engine wrote.
    Corrupt(String),
    /// A failure the tests injected.
    Injected,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Constraint(s) => write!(f, "store constraint: {s}"),
            StoreError::Io(s) => write!(f, "store I/O: {s}"),
            StoreError::Corrupt(s) => write!(f, "store corrupt: {s}"),
            StoreError::Injected => write!(f, "store failure injected by a test"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Shorthand for store results.
pub type StoreResult<T> = Result<T, StoreError>;

/// The state database as the core sees it. Lists come back sorted by their
/// key (node id, op id...) so nothing the engine decides depends on a
/// map's order (I13).
pub trait Store {
    /// A meta value.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn meta(&self, key: MetaKey) -> StoreResult<Option<String>>;
    /// Every mount, by id.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mounts(&self) -> StoreResult<Vec<MountRow>>;
    /// Everything about one node.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn node(&self, node: NodeId) -> StoreResult<Option<NodeRecord>>;
    /// The node holding a remote id.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn node_by_remote(&self, id: &RemoteId) -> StoreResult<Option<NodeId>>;
    /// The nodes whose local picture has this file id (hard links share
    /// one; usually zero or one).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn nodes_by_file_id(&self, fid: FileId) -> StoreResult<Vec<NodeId>>;
    /// The nodes whose local picture is in this folder.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn local_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>>;
    /// The node whose local picture is in this folder under this key.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn local_child_by_key(&self, parent: NodeId, key: &NameKey) -> StoreResult<Option<NodeId>>;
    /// The nodes whose remote picture names this folder as parent.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn remote_children(&self, parent: &RemoteId) -> StoreResult<Vec<NodeId>>;
    /// The nodes whose base names this folder as parent.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn synced_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>>;
    /// Every node of a mount (rare: end of a listing, resync).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mount_nodes(&self, mount: &MountId) -> StoreResult<Vec<NodeId>>;
    /// How many nodes a mount has (the mass-change guard's denominator).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn count_nodes(&self, mount: &MountId) -> StoreResult<u64>;
    /// Every node (observation and checks only).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn all_nodes(&self) -> StoreResult<Vec<NodeId>>;
    /// Every operation in flight.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn ops(&self) -> StoreResult<Vec<OpRow>>;
    /// One operation, by its id.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn op(&self, id: OpId) -> StoreResult<Option<OpRow>>;
    /// How many operations are in flight (the planner's budget).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read.
    fn op_count(&self) -> StoreResult<usize>;
    /// How many operations are runnable at `now_ns`: those with no retry
    /// time, or one not after `now_ns` (`OpRow::runnable_at`). The same set
    /// `runnable_ops` returns, counted from an index of the retry times
    /// rather than read row by row (docs/performance.md, 2026-11-29).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read.
    fn count_runnable_ops(&self, now_ns: i64) -> StoreResult<usize>;
    /// The next runnable operations at `now_ns` (as `count_runnable_ops`),
    /// lowest ids first: the `skip` lowest are passed over and at most
    /// `limit` are returned. The scheduler's choice among them is by
    /// position (I13), so the order is the journal's, by id, in every
    /// store; only the rows asked for are read and decoded.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn runnable_ops(&self, now_ns: i64, skip: usize, limit: usize) -> StoreResult<Vec<OpRow>>;
    /// The operations in any of these states, lowest ids first, from an
    /// index of the states. R24's window asks for `Swapping` and
    /// `Swapped`, which hold few operations at a time.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn ops_in_states(&self, states: &[OpState]) -> StoreResult<Vec<OpRow>>;
    /// The bytes the transfers of the operations of `kind` in `state`,
    /// other than `except` (none left out when `None`), have still to
    /// move: each transfer's `total` less its `done` (never below zero),
    /// summed without overflow. An operation without a transfer row adds
    /// nothing. A download's free-space check asks it for the other
    /// downloads under way, the space timer for all of them.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn transfer_bytes_left(
        &self,
        kind: OpKind,
        state: OpState,
        except: Option<OpId>,
    ) -> StoreResult<u64>;
    /// The operations on one node, lowest ids first (index `op_node`): to
    /// ask whether a node is in flight without reading the journal.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn ops_of_node(&self, node: NodeId) -> StoreResult<Vec<OpRow>>;
    /// The operations that hold a node as a member of their circle (R53),
    /// lowest ids first, once each (index `swap_member_node`).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read.
    fn swaps_holding(&self, node: NodeId) -> StoreResult<Vec<OpId>>;
    /// The earliest retry time of any operation that is after `now_ns`,
    /// when one has one (index `op_retry`): when an idle engine is to wake
    /// for the journal.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read.
    fn earliest_retry_after(&self, now_ns: i64) -> StoreResult<Option<i64>>;
    /// A transfer's state.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn transfer(&self, op: OpId) -> StoreResult<Option<TransferRow>>;
    /// The members of a `SwapRemote`, in the order of their steps.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn swap_members(&self, op: OpId) -> StoreResult<Vec<SwapMemberRow>>;
    /// Every problem.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn problems(&self) -> StoreResult<Vec<ProblemRow>>;
    /// The problem of one subject, by its key (review note 30: listing an
    /// item reads one row, not every one).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn problem(&self, subject: &Subject) -> StoreResult<Option<ProblemRow>>;
    /// Every recovered file's record.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn recovered(&self) -> StoreResult<Vec<RecoveredRow>>;
    /// Every recorded conflict copy.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn conflicts(&self) -> StoreResult<Vec<ConflictRow>>;
    /// Up to `limit` dirty nodes above `after`, lowest ids first (not the
    /// waiting ones).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn dirty(&self, after: Option<NodeId>, limit: usize) -> StoreResult<Vec<NodeId>>;
    /// The nodes waiting for `target` (or for `WAIT_ANY`).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn waiters_on(&self, target: NodeId) -> StoreResult<Vec<NodeId>>;
    /// Up to `limit` waiting nodes, lowest ids first.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn waiting(&self, limit: usize) -> StoreResult<Vec<NodeId>>;
    /// Nodes whose remote picture is marked departed (contract 6.6 rule 5).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn remote_departed(&self) -> StoreResult<Vec<NodeId>>;
    /// Nodes whose base is marked as trashed on Hearth (`SyncedRow::trashed`):
    /// few at any time, between a `trashed` marker and the local removal
    /// that follows it.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn synced_trashed(&self) -> StoreResult<Vec<NodeId>>;
    /// Folders the person chose not to sync.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn unselected(&self) -> StoreResult<Vec<NodeId>>;
    /// Every folder listing not yet read to its end, by mount and folder.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn folder_lists(&self) -> StoreResult<Vec<FolderListRow>>;
    /// Every mass-change count, by mount and side.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mass_counts(&self) -> StoreResult<Vec<MassCountRow>>;
    /// The node's item in the mass-change count of a mount and side
    /// (`Write::PutMassCounted`), counted since the last approval or
    /// carried by it (`Write::ApproveMassItem`); `None` when not
    /// counted.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mass_counted(
        &self,
        mount: &MountId,
        side: Side,
        node: NodeId,
    ) -> StoreResult<Option<crate::tree::MassItem>>;
    /// Every node counted in the mass-change count of a mount and side
    /// since its last approval (not those the approval carries), lowest
    /// first. Read when a count is over the absolute threshold (its items
    /// that left the mount are in the guard's line) and when a question
    /// shows the count.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mass_counted_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>>;
    /// Every node whose item in the mass-change count of a mount and side
    /// an approval carries (`Write::ApproveMassItem`), lowest first. Read
    /// when a count is over the absolute threshold: the files an approval
    /// is still removing are not among those that stay (the guard's line,
    /// the lead's ruling of 2026-12-05 on R1's denominator).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mass_approved_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>>;
    /// The node of the item counted since the last approval in the count
    /// of a mount and side at this place (`MassItem::place`), if any: the
    /// same file, counted under the node it had then.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn mass_counted_at(
        &self,
        mount: &MountId,
        side: Side,
        place: &str,
    ) -> StoreResult<Option<NodeId>>;
    /// The content the person chose Remove for, of a node listed
    /// `no_trash` (`Write::PutRemovalApproval`).
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read; `Corrupt` when a row read is
    /// not one this engine wrote.
    fn removal_approval(&self, node: NodeId) -> StoreResult<Option<Hash>>;
    /// Applies a batch: every write or none, durable before it returns,
    /// and with it every batch applied before.
    ///
    /// # Errors
    ///
    /// `Constraint` when a write breaks a promise of the schema (always the
    /// engine's bug); `Io` when the database cannot be written; `Injected`
    /// where a test asked for a failure (`fail_writes_after`). In each case
    /// nothing of the batch is applied.
    fn apply(&mut self, batch: Batch) -> StoreResult<()>;
    /// Applies a batch, every write or none, without waiting for it to be
    /// durable: a crash of the process keeps it, a power cut may lose it.
    /// What a power cut may lose is only ever a suffix of the batches
    /// applied since the last `sync` (or durable `apply`): never part of a
    /// batch, never a batch without the ones after it. Reads see it at
    /// once. The engine's rule for when it may act on the world with such
    /// batches pending is docs/core-design.md, "The durability boundary".
    ///
    /// # Errors
    ///
    /// As `apply`.
    fn apply_unsynced(&mut self, batch: Batch) -> StoreResult<()>;
    /// Makes every batch applied so far durable; nothing when none waits.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be flushed; the batches stay applied,
    /// and may still be lost to a power cut.
    fn sync(&mut self) -> StoreResult<()>;
    /// Makes the next `apply` calls fail at their `n`-th write (counting
    /// from zero, across calls) with `StoreError::Injected`, leaving the
    /// committed state as it was; `None` turns it off. For the crash tests
    /// and the simulator's power cuts (docs/sync.md 7.6).
    fn fail_writes_after(&mut self, n: Option<usize>);
}

/// Checks the schema's promises (docs/sync.md 3.2): every local parent
/// exists and is a folder, no cycles, unique name keys per folder, every
/// base parent exists, no operation on a missing node, every transfer has
/// its operation, every mount's root node exists, every node of a mount the
/// store has (once it has any: E49). Returns what is wrong;
/// empty means consistent. Runs after every simulated crash (I11).
///
/// # Errors
///
/// The store's own, from its reads (`Io`, `Corrupt`).
pub fn check_consistency(store: &dyn Store) -> StoreResult<Vec<String>> {
    let mut bad = Vec::new();
    let nodes = store.all_nodes()?;
    let mounts: std::collections::BTreeSet<_> = store.mounts()?.into_iter().map(|m| m.id).collect();
    for &n in &nodes {
        let Some(rec) = store.node(n)? else {
            bad.push(format!("{n} listed but not readable"));
            continue;
        };
        // A node is of a mount the store has: one left behind in a mount
        // that was forgotten would be planned by rules of nothing. Not
        // while the store holds no mount at all: that is the window E49
        // makes on purpose, a new instance confirmed and its first mounts
        // answer not yet applied (`forget_remote_history` deletes every
        // mount row and keeps each node under its mount's id, which the
        // answer gives again). Nothing is planned in that window (no
        // mount, no plan), and a start in it converges (the simulator's
        // seeds 24188 and 23408, the lead's ruling of 2026-12-06). Only
        // this check waits for the answer; every other one runs.
        if !mounts.is_empty() && !mounts.contains(&rec.mount) {
            bad.push(format!("{n}: its mount {} is not in the store", rec.mount));
        }
        if let Some(l) = &rec.local {
            if l.node != n {
                bad.push(format!("{n}: local row names {}", l.node));
            }
            if let Some(p) = l.parent {
                match store.node(p)? {
                    Some(pr) => match &pr.local {
                        Some(pl) if pl.kind == crate::ids::Kind::Folder => {}
                        Some(_) => bad.push(format!("{n}: local parent {p} is a file")),
                        None => bad.push(format!("{n}: local parent {p} has no local row")),
                    },
                    None => bad.push(format!("{n}: local parent {p} missing")),
                }
                if store.local_child_by_key(p, &l.key)? != Some(n) {
                    bad.push(format!("{n}: name key not indexed under {p}"));
                }
            }
            // Walk up: a cycle would never reach a root.
            let mut seen = 0usize;
            let mut cur = l.parent;
            while let Some(p) = cur {
                seen += 1;
                if seen > nodes.len() + 1 {
                    bad.push(format!("{n}: local parents form a cycle"));
                    break;
                }
                cur = store.node(p)?.and_then(|r| r.local).and_then(|l| l.parent);
            }
        }
        if let Some(s) = &rec.synced
            && let Some(p) = s.parent
            && store.node(p)?.is_none()
        {
            bad.push(format!("{n}: base parent {p} missing"));
        }
        if let Some(r) = &rec.remote
            && store.node_by_remote(&r.id)? != Some(n)
        {
            bad.push(format!("{n}: remote id {} not indexed", r.id));
        }
    }
    for op in store.ops()? {
        if store.node(op.node)?.is_none() {
            bad.push(format!("{}: node {} missing", op.id, op.node));
        }
    }
    for m in store.mounts()? {
        if store.node(m.root_node)?.is_none() {
            bad.push(format!("mount {}: root node {} missing", m.id, m.root_node));
        }
    }
    Ok(bad)
}
