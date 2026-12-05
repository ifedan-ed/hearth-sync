//! The engine's state database: SQLite behind the core's `Store`
//! interface (docs/sync.md 3.2).
//!
//! Owns: the schema and its forward-only migrations, the pragmas (WAL,
//! full synchronous writes, full fsync on Apple systems), every query, and
//! the mapping of the core's rows to columns.
//!
//! Why its own crate: the choice of SQLite is then one crate, not the
//! engine; and a phone's file provider extension, which has a few
//! megabytes and a few milliseconds, can link the store and its read
//! functions without the planner or the scanner.
//!
//! Why SQLite and these settings: crash safety is the property this
//! database must not get wrong, and SQLite's own suite covers power loss at
//! every step. A batch is one transaction. `apply` commits under
//! `synchronous=FULL`, durable before it returns; `apply_unsynced` commits
//! under `synchronous=NORMAL`, which in WAL mode skips the flush of the log
//! but keeps every commit whole and in order: a power cut loses at most the
//! commits made since the log was last flushed, newest first. `sync`
//! flushes it, by committing one row (`durable_mark`) under `FULL`; the
//! flush is of the whole log file, so every earlier commit is durable with
//! it. WAL lets the app and a file provider extension read while the
//! engine writes.
//!
//! The constraints are the in-memory store's, one for one (the core's
//! conformance suite runs against both and compares them on random
//! batches), so a simulated run on `MemStore` speaks for this database.
//!
//! The database is a cache of facts, never the only copy of anything a
//! person saved: deleting it must lose no data (I12).
#![forbid(unsafe_code)]
// Clippy's pedantic group is on for this crate (AGENTS.md; review finding
// 15). It moves into the workspace's lint table once every crate is clean.
#![warn(clippy::pedantic)]

mod codec;
mod schema;

/// The statements that make an empty database of schema version 1. For
/// the migration tests only (each later version must be reached from a
/// copy of every earlier one, docs/sync.md 3.2); nothing else may use it.
#[doc(hidden)]
#[must_use]
pub fn schema_v1_for_tests() -> &'static str {
    schema::v1()
}

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use hearth_sync_core::ids::{FileId, Hash, MountId, NodeId, OpId, RemoteId};
use hearth_sync_core::names::NameKey;
use hearth_sync_core::store::{Batch, MetaKey, Store, StoreError, StoreResult, Write};
use hearth_sync_core::tree::{
    ConflictRow, FolderListRow, MassCountRow, MassItem, MountRow, NodeRecord, OpKind, OpRow,
    OpState, ProblemRow, RecoveredRow, Side, Subject, SwapMemberRow, TransferRow,
};

use codec::{
    CONFLICT_COLS, FOLDER_LIST_COLS, LOCAL_COLS, MASS_COUNT_COLS, MOUNT_COLS, OP_COLS,
    PROBLEM_COLS, RECOVERED_COLS, REMOTE_COLS, SWAP_COLS, SYNCED_COLS, TRANSFER_COLS, hash_of, int,
    mass_item, node_subject, print_column, put_conflict, put_folder_list, put_local,
    put_mass_count, put_mount, put_op, put_problem, put_recovered, put_remote, put_swap_member,
    put_synced, put_transfer, read_conflict, read_folder_list, read_local, read_mass_count,
    read_mount, read_op, read_problem, read_recovered, read_remote, read_swap_member, read_synced,
    read_transfer, side_code, subject_cols, uint, volume_col,
};

/// How many prepared statements the connection keeps: more than the store
/// has (`prepare_cached` everywhere), so none is prepared twice.
const STATEMENTS_KEPT: usize = 128;

/// The state database in a SQLite file.
pub struct SqliteStore {
    conn: Connection,
    fail_after: Option<usize>,
    /// The connection's `synchronous` setting now: `true` for `FULL`.
    full: bool,
    /// A commit was made under `NORMAL` since the log was last flushed.
    unsynced: bool,
    /// The value of the `durable_mark` row `sync` writes next.
    mark: u64,
}

/// A database error in the store's terms: a refused constraint is the
/// engine's bug; anything else is the disk's.
// By value: it is the callback of every `map_err(sql_err)`.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn sql_err(e: rusqlite::Error) -> StoreError {
    match &e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            StoreError::Constraint(e.to_string())
        }
        _ => StoreError::Io(e.to_string()),
    }
}

fn constraint<T>(msg: String) -> StoreResult<T> {
    Err(StoreError::Constraint(msg))
}

impl SqliteStore {
    /// Opens (or creates) the database at a path, applying the settings of
    /// 3.2 and the migrations up to the current schema. The path must be
    /// outside the synced folder and on a local file system (WAL needs
    /// shared memory); the host checks both.
    ///
    /// # Errors
    ///
    /// `Io` when the file cannot be opened or its settings applied (a
    /// missing folder, no space, a read-only volume); `Corrupt` when it
    /// holds a schema newer than this engine's, or one a migration cannot
    /// read.
    pub fn open(path: &Path) -> StoreResult<SqliteStore> {
        let conn = Connection::open(path).map_err(sql_err)?;
        Self::init(conn)
    }

    /// A database in memory (tests and benchmarks).
    ///
    /// # Errors
    ///
    /// `Io` when SQLite cannot make it (no memory).
    pub fn open_in_memory() -> StoreResult<SqliteStore> {
        let conn = Connection::open_in_memory().map_err(sql_err)?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> StoreResult<SqliteStore> {
        schema::configure(&conn)?;
        schema::migrate(&conn)?;
        // Every statement of the store is prepared once and kept: about
        // fifty are in use, and with rusqlite's default of 16 kept each
        // step prepared most of them again (docs/performance.md,
        // 2026-11-29). A kept statement is a few kilobytes.
        conn.set_prepared_statement_cache_capacity(STATEMENTS_KEPT);
        // Each `sync` writes a new value, so the row always changes.
        let mark = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'durable_mark'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(sql_err)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        Ok(SqliteStore {
            conn,
            fail_after: None,
            full: true,
            unsynced: false,
            mark,
        })
    }

    /// Sets `synchronous` for the next commits, when it is not already so.
    fn set_full(&mut self, full: bool) -> StoreResult<()> {
        if self.full != full {
            let sql = if full {
                "PRAGMA synchronous = FULL"
            } else {
                "PRAGMA synchronous = NORMAL"
            };
            self.conn.execute_batch(sql).map_err(sql_err)?;
            self.full = full;
        }
        Ok(())
    }

    /// One batch as one transaction, committed under the setting in force.
    fn commit_batch(&mut self, batch: &Batch) -> StoreResult<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        for w in batch {
            if let Some(n) = self.fail_after.as_mut() {
                if *n == 0 {
                    // Dropping the transaction rolls it back: nothing of
                    // the batch remains, as after a crash before commit.
                    return Err(StoreError::Injected);
                }
                *n -= 1;
            }
            Self::apply_one(&tx, w)?;
        }
        tx.commit().map_err(sql_err)
    }

    /// The schema version of the open database.
    ///
    /// # Errors
    ///
    /// `Io` when the database cannot be read.
    pub fn schema_version(&self) -> StoreResult<i64> {
        self.conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(sql_err)
    }

    fn ids(&self, sql: &str, p: impl rusqlite::Params) -> StoreResult<Vec<NodeId>> {
        let mut st = self.conn.prepare_cached(sql).map_err(sql_err)?;
        let rows = st.query_map(p, |r| r.get::<_, i64>(0)).map_err(sql_err)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(NodeId(uint(r.map_err(sql_err)?, "node id")?));
        }
        Ok(out)
    }

    /// The operations a query of `OP_COLS` returns, in its order.
    fn op_rows(&self, sql: &str, p: impl rusqlite::Params) -> StoreResult<Vec<OpRow>> {
        let mut st = self.conn.prepare_cached(sql).map_err(sql_err)?;
        let rows = st.query_map(p, read_op).map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    fn exists(tx: &Transaction<'_>, sql: &str, p: impl rusqlite::Params) -> StoreResult<bool> {
        tx.prepare_cached(sql)
            .map_err(sql_err)?
            .exists(p)
            .map_err(sql_err)
    }

    fn need_node(tx: &Transaction<'_>, n: NodeId) -> StoreResult<()> {
        if Self::exists(tx, "SELECT 1 FROM node WHERE id = ?1", [int(n.0, "id")?])? {
            Ok(())
        } else {
            constraint(format!("{n} does not exist"))
        }
    }

    fn exec(tx: &Transaction<'_>, sql: &str, p: impl rusqlite::Params) -> StoreResult<()> {
        tx.prepare_cached(sql)
            .map_err(sql_err)?
            .execute(p)
            .map_err(sql_err)
            .map(|_| ())
    }

    /// Applies one write inside the batch's transaction, with the same
    /// constraints as the in-memory store.
    // One arm per kind of write: the one place that says what each does in
    // SQL, read top to bottom; split, the arms would hide among helpers.
    #[allow(clippy::too_many_lines)]
    fn apply_one(tx: &Transaction<'_>, w: &Write) -> StoreResult<()> {
        match w {
            Write::PutMeta(k, v) => Self::exec(
                tx,
                "INSERT INTO meta(key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k.as_str(), v],
            ),
            Write::DelMeta(k) => Self::exec(tx, "DELETE FROM meta WHERE key = ?1", [k.as_str()]),
            Write::PutMount(m) => put_mount(tx, m),
            Write::DelMount(id) => Self::exec(tx, "DELETE FROM mount WHERE id = ?1", [&id.0]),
            Write::PutNode(n, m) => Self::exec(
                tx,
                "INSERT INTO node(id, mount) VALUES (?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET mount = excluded.mount",
                params![int(n.0, "id")?, m.0],
            ),
            Write::DelNode(n) => {
                let id = int(n.0, "id")?;
                if Self::exists(tx, "SELECT 1 FROM op WHERE node = ?1", [id])?
                    || Self::exists(tx, "SELECT 1 FROM swap_member WHERE node = ?1", [id])?
                {
                    return constraint(format!("{n} removed while an operation acts on it"));
                }
                if Self::exists(tx, "SELECT 1 FROM local WHERE parent = ?1", [id])?
                    || Self::exists(tx, "SELECT 1 FROM synced WHERE parent = ?1", [id])?
                {
                    return constraint(format!("{n} removed while it has children"));
                }
                Self::need_node(tx, *n)?;
                for sql in [
                    "DELETE FROM remote WHERE node = ?1",
                    "DELETE FROM local WHERE node = ?1",
                    "DELETE FROM synced WHERE node = ?1",
                    "DELETE FROM dirty WHERE node = ?1",
                    "DELETE FROM unselected WHERE node = ?1",
                    "DELETE FROM removal_approval WHERE node = ?1",
                    // The items an approval carried for it: there is no
                    // change of a forgotten node left to carry out. The
                    // count's own items stay (its denominator counts the
                    // files that left since the counting began).
                    "DELETE FROM mass_counted WHERE node = ?1 AND approved = 1",
                    "DELETE FROM node WHERE id = ?1",
                ] {
                    Self::exec(tx, sql, [id])?;
                }
                Self::exec(
                    tx,
                    "DELETE FROM problem WHERE subject_kind = 0 AND subject = ?1",
                    [node_subject(*n)],
                )
            }
            Write::PutRemote(r) => {
                Self::need_node(tx, r.node)?;
                put_remote(tx, r)
            }
            Write::DelRemote(n) => {
                Self::need_node(tx, *n)?;
                Self::exec(tx, "DELETE FROM remote WHERE node = ?1", [int(n.0, "id")?])
            }
            Write::PutLocal(l) => {
                Self::need_node(tx, l.node)?;
                put_local(tx, l)
            }
            Write::DelLocal(n) => {
                if Self::exists(
                    tx,
                    "SELECT 1 FROM local WHERE parent = ?1",
                    [int(n.0, "id")?],
                )? {
                    return constraint(format!("local row of {n} removed while it has children"));
                }
                Self::need_node(tx, *n)?;
                Self::exec(tx, "DELETE FROM local WHERE node = ?1", [int(n.0, "id")?])
            }
            Write::PutSynced(s) => {
                Self::need_node(tx, s.node)?;
                put_synced(tx, s)
            }
            Write::DelSynced(n) => {
                Self::need_node(tx, *n)?;
                Self::exec(tx, "DELETE FROM synced WHERE node = ?1", [int(n.0, "id")?])
            }
            Write::MarkOutsideVersions(n) => {
                Self::need_node(tx, *n)?;
                Self::exec(
                    tx,
                    "UPDATE synced SET outside_versions = 1 WHERE node = ?1",
                    [int(n.0, "id")?],
                )
            }
            Write::PutOp(o) => {
                if Self::need_node(tx, o.node).is_err() {
                    return constraint(format!("{} on missing {}", o.id, o.node));
                }
                put_op(tx, o)
            }
            Write::DelOp(id) => {
                Self::exec(
                    tx,
                    "DELETE FROM swap_member WHERE op = ?1",
                    [int(id.0, "id")?],
                )?;
                Self::exec(tx, "DELETE FROM transfer WHERE op = ?1", [int(id.0, "id")?])?;
                Self::exec(tx, "DELETE FROM op WHERE id = ?1", [int(id.0, "id")?])
            }
            Write::PutTransfer(t) => {
                if !Self::exists(tx, "SELECT 1 FROM op WHERE id = ?1", [int(t.op.0, "id")?])? {
                    return constraint(format!("transfer of missing {}", t.op));
                }
                put_transfer(tx, t)
            }
            Write::PutProblem(p) => put_problem(tx, p),
            Write::DelProblem(s) => {
                let (k, b) = subject_cols(s);
                Self::exec(
                    tx,
                    "DELETE FROM problem WHERE subject_kind = ?1 AND subject = ?2",
                    params![k, b],
                )
            }
            Write::PutRecovered(r) => put_recovered(tx, r),
            Write::DelRecovered(id) => Self::exec(
                tx,
                "DELETE FROM recovered WHERE id = ?1",
                [int(id.0, "id")?],
            ),
            Write::PutConflict(c) => put_conflict(tx, c),
            Write::MarkDirty(n) => {
                if Self::need_node(tx, *n).is_err() {
                    return constraint(format!("dirty mark on missing {n}"));
                }
                Self::exec(
                    tx,
                    "INSERT INTO dirty(node, waits_on) VALUES (?1, NULL)
                     ON CONFLICT(node) DO UPDATE SET waits_on = NULL",
                    [int(n.0, "id")?],
                )
            }
            Write::Wait(n, t) => {
                if Self::need_node(tx, *n).is_err() {
                    return constraint(format!("wait of missing {n}"));
                }
                Self::exec(
                    tx,
                    "INSERT INTO dirty(node, waits_on) VALUES (?1, ?2)
                     ON CONFLICT(node) DO UPDATE SET waits_on = excluded.waits_on",
                    params![int(n.0, "id")?, int(t.0, "id")?],
                )
            }
            Write::ClearDirty(n) => {
                Self::exec(tx, "DELETE FROM dirty WHERE node = ?1", [int(n.0, "id")?])
            }
            Write::Unselect(n) => Self::exec(
                tx,
                "INSERT OR IGNORE INTO unselected(node) VALUES (?1)",
                [int(n.0, "id")?],
            ),
            Write::Reselect(n) => Self::exec(
                tx,
                "DELETE FROM unselected WHERE node = ?1",
                [int(n.0, "id")?],
            ),
            Write::PutFolderList(f) => put_folder_list(tx, f),
            Write::DelFolderList(m, f) => Self::exec(
                tx,
                "DELETE FROM folder_list WHERE mount = ?1 AND folder = ?2",
                params![m.0, f.0],
            ),
            Write::PutMassCount(c) => put_mass_count(tx, c),
            Write::DelMassCount(m, side) => {
                Self::exec(
                    tx,
                    "DELETE FROM mass_counted WHERE mount = ?1 AND side = ?2",
                    params![m.0, side_code(*side)],
                )?;
                Self::exec(
                    tx,
                    "DELETE FROM mass_count WHERE mount = ?1 AND side = ?2",
                    params![m.0, side_code(*side)],
                )
            }
            // A new item, or a new change of one an approval carried; an
            // item counted since the approval stays as it was.
            Write::PutMassCounted(m, side, n, kind, place) => Self::exec(
                tx,
                "INSERT INTO mass_counted(mount, side, node, approved, kind, shown, place) \
                 VALUES (?1, ?2, ?3, 0, ?4, NULL, ?5) \
                 ON CONFLICT(mount, side, node) DO UPDATE SET approved = 0, kind = ?4, \
                 shown = NULL, place = ?5 WHERE approved = 1",
                params![
                    m.0,
                    side_code(*side),
                    int(n.0, "id")?,
                    i64::from(kind.code()),
                    place
                ],
            ),
            Write::DelMassCounted(m, side, n) => Self::exec(
                tx,
                "DELETE FROM mass_counted WHERE mount = ?1 AND side = ?2 AND node = ?3",
                params![m.0, side_code(*side), int(n.0, "id")?],
            ),
            Write::ApproveMassItem(m, side, n, kind, shown) => Self::exec(
                tx,
                "INSERT INTO mass_counted(mount, side, node, approved, kind, shown) \
                 VALUES (?1, ?2, ?3, 1, ?4, ?5) \
                 ON CONFLICT(mount, side, node) DO UPDATE SET approved = 1, kind = ?4, \
                 shown = ?5",
                params![
                    m.0,
                    side_code(*side),
                    int(n.0, "id")?,
                    i64::from(kind.code()),
                    print_column(*shown)
                ],
            ),
            Write::DelApprovedMassCounted(n) => Self::exec(
                tx,
                "DELETE FROM mass_counted WHERE node = ?1 AND approved = 1",
                params![int(n.0, "id")?],
            ),
            Write::PutSwapMember(m) => {
                if !Self::exists(tx, "SELECT 1 FROM op WHERE id = ?1", [int(m.op.0, "id")?])? {
                    return constraint(format!("swap member of missing {}", m.op));
                }
                if Self::need_node(tx, m.node).is_err() {
                    return constraint(format!("swap member {} missing", m.node));
                }
                put_swap_member(tx, m)
            }
            Write::PutRemovalApproval(n, h) => {
                if Self::need_node(tx, *n).is_err() {
                    return constraint(format!("removal approval of missing {n}"));
                }
                Self::exec(
                    tx,
                    "INSERT OR REPLACE INTO removal_approval(node, hash) VALUES (?1, ?2)",
                    params![int(n.0, "id")?, h.0.to_vec()],
                )
            }
            Write::DelRemovalApproval(n) => Self::exec(
                tx,
                "DELETE FROM removal_approval WHERE node = ?1",
                [int(n.0, "id")?],
            ),
        }
    }
}

impl Store for SqliteStore {
    fn meta(&self, key: MetaKey) -> StoreResult<Option<String>> {
        self.conn
            .prepare_cached("SELECT value FROM meta WHERE key = ?1")
            .map_err(sql_err)?
            .query_row([key.as_str()], |r| r.get(0))
            .optional()
            .map_err(sql_err)
    }

    fn mounts(&self) -> StoreResult<Vec<MountRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!("SELECT {MOUNT_COLS} FROM mount ORDER BY id"))
            .map_err(sql_err)?;
        let rows = st.query_map([], read_mount).map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    fn node(&self, node: NodeId) -> StoreResult<Option<NodeRecord>> {
        let id = int(node.0, "id")?;
        let mount: Option<String> = self
            .conn
            .prepare_cached("SELECT mount FROM node WHERE id = ?1")
            .map_err(sql_err)?
            .query_row([id], |r| r.get(0))
            .optional()
            .map_err(sql_err)?;
        let Some(mount) = mount else {
            return Ok(None);
        };
        let remote = self
            .conn
            .prepare_cached(&format!("SELECT {REMOTE_COLS} FROM remote WHERE node = ?1"))
            .map_err(sql_err)?
            .query_row([id], read_remote)
            .optional()
            .map_err(sql_err)?
            .transpose()?;
        let local = self
            .conn
            .prepare_cached(&format!("SELECT {LOCAL_COLS} FROM local WHERE node = ?1"))
            .map_err(sql_err)?
            .query_row([id], read_local)
            .optional()
            .map_err(sql_err)?
            .transpose()?;
        let synced = self
            .conn
            .prepare_cached(&format!("SELECT {SYNCED_COLS} FROM synced WHERE node = ?1"))
            .map_err(sql_err)?
            .query_row([id], read_synced)
            .optional()
            .map_err(sql_err)?
            .transpose()?;
        Ok(Some(NodeRecord {
            node,
            mount: MountId(mount),
            remote,
            local,
            synced,
        }))
    }

    fn node_by_remote(&self, id: &RemoteId) -> StoreResult<Option<NodeId>> {
        Ok(self
            .ids("SELECT node FROM remote WHERE remote_id = ?1", [&id.0])?
            .into_iter()
            .next())
    }

    fn nodes_by_file_id(&self, fid: FileId) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM local WHERE volume = ?1 AND file_id = ?2 ORDER BY node",
            params![volume_col(fid.volume), fid.id.to_be_bytes().to_vec()],
        )
    }

    fn local_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM local WHERE parent = ?1 ORDER BY node",
            [int(parent.0, "id")?],
        )
    }

    fn local_child_by_key(&self, parent: NodeId, key: &NameKey) -> StoreResult<Option<NodeId>> {
        Ok(self
            .ids(
                "SELECT node FROM local WHERE parent = ?1 AND name_key = ?2",
                params![int(parent.0, "id")?, key.0],
            )?
            .into_iter()
            .next())
    }

    fn remote_children(&self, parent: &RemoteId) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM remote WHERE parent = ?1 ORDER BY node",
            [&parent.0],
        )
    }

    fn synced_children(&self, parent: NodeId) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM synced WHERE parent = ?1 ORDER BY node",
            [int(parent.0, "id")?],
        )
    }

    fn mount_nodes(&self, mount: &MountId) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT id FROM node WHERE mount = ?1 ORDER BY id",
            [&mount.0],
        )
    }

    fn count_nodes(&self, mount: &MountId) -> StoreResult<u64> {
        self.conn
            .prepare_cached("SELECT count(*) FROM node WHERE mount = ?1")
            .map_err(sql_err)?
            .query_row([&mount.0], |r| r.get::<_, i64>(0))
            .map_err(sql_err)
            .and_then(|c| uint(c, "count"))
    }

    fn all_nodes(&self) -> StoreResult<Vec<NodeId>> {
        self.ids("SELECT id FROM node ORDER BY id", [])
    }

    fn ops(&self) -> StoreResult<Vec<OpRow>> {
        self.op_rows(&format!("SELECT {OP_COLS} FROM op ORDER BY id"), [])
    }

    fn op(&self, id: OpId) -> StoreResult<Option<OpRow>> {
        self.conn
            .prepare_cached(&format!("SELECT {OP_COLS} FROM op WHERE id = ?1"))
            .map_err(sql_err)?
            .query_row([int(id.0, "id")?], read_op)
            .optional()
            .map_err(sql_err)?
            .transpose()
    }

    fn op_count(&self) -> StoreResult<usize> {
        let n: i64 = self
            .conn
            .prepare_cached("SELECT count(*) FROM op")
            .map_err(sql_err)?
            .query_row([], |r| r.get(0))
            .map_err(sql_err)?;
        usize::try_from(n).map_err(|_| StoreError::Corrupt("a negative count".into()))
    }

    // Every operation, counted from the table's pages, less those whose
    // retry time is still ahead, a range of `op_retry` (schema 11) that
    // holds few at once: no row of the journal is read.
    fn count_runnable_ops(&self, now_ns: i64) -> StoreResult<usize> {
        let n: i64 = self
            .conn
            .prepare_cached(
                "SELECT (SELECT count(*) FROM op) \
                 - (SELECT count(*) FROM op INDEXED BY op_retry WHERE next_try_ns > ?1)",
            )
            .map_err(sql_err)?
            .query_row([now_ns], |r| r.get(0))
            .map_err(sql_err)?;
        usize::try_from(n).map_err(|_| StoreError::Corrupt("a negative count".into()))
    }

    // The ids by `op_runnable` (schema 11), id and retry time side by side
    // in id order: the `skip` runnable ones are stepped over in the index,
    // and only the `limit` rows returned are read and decoded. The first
    // runnable operation, what a real host's scheduler takes, is one entry
    // and one row.
    fn runnable_ops(&self, now_ns: i64, skip: usize, limit: usize) -> StoreResult<Vec<OpRow>> {
        let skip = i64::try_from(skip).unwrap_or(i64::MAX);
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.op_rows(
            &format!(
                "SELECT {OP_COLS} FROM op WHERE id IN (\
                 SELECT id FROM op INDEXED BY op_runnable \
                 WHERE next_try_ns IS NULL OR next_try_ns <= ?1 \
                 ORDER BY id LIMIT ?3 OFFSET ?2) ORDER BY id"
            ),
            params![now_ns, skip, limit],
        )
    }

    fn ops_in_states(&self, states: &[OpState]) -> StoreResult<Vec<OpRow>> {
        if states.is_empty() {
            return Ok(Vec::new());
        }
        // The states' codes are the engine's own small numbers, never
        // outside input, so they are written into the statement; each list
        // asked for is one cached statement.
        let codes: Vec<String> = states.iter().map(|s| s.code().to_string()).collect();
        self.op_rows(
            &format!(
                "SELECT {OP_COLS} FROM op INDEXED BY op_state WHERE state IN ({}) ORDER BY id",
                codes.join(", ")
            ),
            [],
        )
    }

    fn transfer_bytes_left(
        &self,
        kind: OpKind,
        state: OpState,
        except: Option<OpId>,
    ) -> StoreResult<u64> {
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT transfer.total, transfer.done \
                 FROM op INDEXED BY op_state JOIN transfer ON transfer.op = op.id \
                 WHERE op.state = ?1 AND op.kind = ?2 AND (?3 IS NULL OR op.id != ?3)",
            )
            .map_err(sql_err)?;
        let rows = st
            .query_map(
                params![
                    i64::from(state.code()),
                    i64::from(kind.code()),
                    except.map(|o| int(o.0, "id")).transpose()?
                ],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .map_err(sql_err)?;
        // Summed here, as the in-memory store sums: saturating, so the
        // answer is the same in both and never an overflow error.
        let mut left: u64 = 0;
        for r in rows {
            let (total, done) = r.map_err(sql_err)?;
            let (total, done) = (uint(total, "size")?, uint(done, "size")?);
            left = left.saturating_add(total.saturating_sub(done));
        }
        Ok(left)
    }

    fn transfer(&self, op: OpId) -> StoreResult<Option<TransferRow>> {
        self.conn
            .prepare_cached(&format!(
                "SELECT {TRANSFER_COLS} FROM transfer WHERE op = ?1"
            ))
            .map_err(sql_err)?
            .query_row([int(op.0, "id")?], read_transfer)
            .optional()
            .map_err(sql_err)?
            .transpose()
    }

    fn problems(&self) -> StoreResult<Vec<ProblemRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!("SELECT {PROBLEM_COLS} FROM problem"))
            .map_err(sql_err)?;
        let rows = st.query_map([], read_problem).map_err(sql_err)?;
        let mut v: Vec<ProblemRow> = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        // The in-memory store's order: by subject.
        v.sort_by(|a, b| a.subject.cmp(&b.subject));
        Ok(v)
    }

    fn problem(&self, subject: &Subject) -> StoreResult<Option<ProblemRow>> {
        let (k, b) = subject_cols(subject);
        self.conn
            .prepare_cached(&format!(
                "SELECT {PROBLEM_COLS} FROM problem WHERE subject_kind = ?1 AND subject = ?2"
            ))
            .map_err(sql_err)?
            .query_row(params![k, b], read_problem)
            .optional()
            .map_err(sql_err)?
            .transpose()
    }

    fn recovered(&self) -> StoreResult<Vec<RecoveredRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!(
                "SELECT {RECOVERED_COLS} FROM recovered ORDER BY id"
            ))
            .map_err(sql_err)?;
        let rows = st.query_map([], read_recovered).map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    fn conflicts(&self) -> StoreResult<Vec<ConflictRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!("SELECT {CONFLICT_COLS} FROM conflict ORDER BY id"))
            .map_err(sql_err)?;
        let rows = st.query_map([], read_conflict).map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    // `INDEXED BY` on the reads every step makes: the statement fails to
    // prepare rather than fall back to reading the whole table should the
    // index ever not serve it (docs/performance.md, 2026-11-29).
    fn dirty(&self, after: Option<NodeId>, limit: usize) -> StoreResult<Vec<NodeId>> {
        let after = match after {
            None => -1,
            Some(a) => int(a.0, "id")?,
        };
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.ids(
            "SELECT node FROM dirty INDEXED BY dirty_ready \
             WHERE node > ?1 AND waits_on IS NULL ORDER BY node LIMIT ?2",
            params![after, limit],
        )
    }

    fn waiters_on(&self, target: NodeId) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM dirty WHERE waits_on = ?1 ORDER BY node",
            [int(target.0, "id")?],
        )
    }

    fn waiting(&self, limit: usize) -> StoreResult<Vec<NodeId>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.ids(
            "SELECT node FROM dirty WHERE waits_on IS NOT NULL ORDER BY node LIMIT ?1",
            [limit],
        )
    }

    fn remote_departed(&self) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM remote INDEXED BY remote_departed \
             WHERE departed IS NOT NULL ORDER BY node",
            [],
        )
    }

    fn synced_trashed(&self) -> StoreResult<Vec<NodeId>> {
        self.ids(
            "SELECT node FROM synced WHERE trashed IS NOT NULL ORDER BY node",
            [],
        )
    }

    fn unselected(&self) -> StoreResult<Vec<NodeId>> {
        self.ids("SELECT node FROM unselected ORDER BY node", [])
    }

    fn folder_lists(&self) -> StoreResult<Vec<FolderListRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!(
                "SELECT {FOLDER_LIST_COLS} FROM folder_list ORDER BY mount, folder"
            ))
            .map_err(sql_err)?;
        let rows = st.query_map([], read_folder_list).map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    fn mass_counts(&self) -> StoreResult<Vec<MassCountRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!(
                "SELECT {MASS_COUNT_COLS} FROM mass_count ORDER BY mount, side"
            ))
            .map_err(sql_err)?;
        let rows = st.query_map([], read_mass_count).map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    fn mass_counted(
        &self,
        mount: &MountId,
        side: Side,
        node: NodeId,
    ) -> StoreResult<Option<MassItem>> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT approved, kind, shown, place FROM mass_counted \
                 WHERE mount = ?1 AND side = ?2 AND node = ?3",
            )
            .map_err(sql_err)?
            .query_row(params![mount.0, side_code(side), int(node.0, "id")?], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .optional()
            .map_err(sql_err)?;
        row.map(|(a, k, p, at)| mass_item(a, k, p, at)).transpose()
    }

    fn mass_counted_at(
        &self,
        mount: &MountId,
        side: Side,
        place: &str,
    ) -> StoreResult<Option<NodeId>> {
        let node: Option<i64> = self
            .conn
            .prepare_cached(
                "SELECT node FROM mass_counted \
                 WHERE mount = ?1 AND side = ?2 AND place = ?3 AND approved = 0 \
                 ORDER BY node LIMIT 1",
            )
            .map_err(sql_err)?
            .query_row(params![mount.0, side_code(side), place], |r| r.get(0))
            .optional()
            .map_err(sql_err)?;
        node.map(|n| uint(n, "node id").map(NodeId)).transpose()
    }

    fn mass_counted_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT node FROM mass_counted WHERE mount = ?1 AND side = ?2 AND approved = 0 \
                 ORDER BY node",
            )
            .map_err(sql_err)?;
        let rows = st
            .query_map(params![mount.0, side_code(side)], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(NodeId(uint(r.map_err(sql_err)?, "node id")?));
        }
        Ok(v)
    }

    fn mass_approved_nodes(&self, mount: &MountId, side: Side) -> StoreResult<Vec<NodeId>> {
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT node FROM mass_counted WHERE mount = ?1 AND side = ?2 AND approved = 1 \
                 ORDER BY node",
            )
            .map_err(sql_err)?;
        let rows = st
            .query_map(params![mount.0, side_code(side)], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(NodeId(uint(r.map_err(sql_err)?, "node id")?));
        }
        Ok(v)
    }

    fn ops_of_node(&self, node: NodeId) -> StoreResult<Vec<OpRow>> {
        self.op_rows(
            &format!("SELECT {OP_COLS} FROM op INDEXED BY op_node WHERE node = ?1 ORDER BY id"),
            [int(node.0, "id")?],
        )
    }

    fn swaps_holding(&self, node: NodeId) -> StoreResult<Vec<OpId>> {
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT DISTINCT op FROM swap_member INDEXED BY swap_member_node
                 WHERE node = ?1 ORDER BY op",
            )
            .map_err(sql_err)?;
        let rows = st
            .query_map([int(node.0, "id")?], |r| r.get::<_, i64>(0))
            .map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(OpId(uint(r.map_err(sql_err)?, "op id")?));
        }
        Ok(v)
    }

    fn earliest_retry_after(&self, now_ns: i64) -> StoreResult<Option<i64>> {
        self.conn
            .prepare_cached(
                "SELECT min(next_try_ns) FROM op INDEXED BY op_retry WHERE next_try_ns > ?1",
            )
            .map_err(sql_err)?
            .query_row([now_ns], |r| r.get::<_, Option<i64>>(0))
            .map_err(sql_err)
    }

    fn swap_members(&self, op: OpId) -> StoreResult<Vec<SwapMemberRow>> {
        let mut st = self
            .conn
            .prepare_cached(&format!(
                "SELECT {SWAP_COLS} FROM swap_member WHERE op = ?1 ORDER BY ord"
            ))
            .map_err(sql_err)?;
        let rows = st
            .query_map([int(op.0, "id")?], read_swap_member)
            .map_err(sql_err)?;
        let mut v = Vec::new();
        for r in rows {
            v.push(r.map_err(sql_err)??);
        }
        Ok(v)
    }

    fn removal_approval(&self, node: NodeId) -> StoreResult<Option<Hash>> {
        let b: Option<Vec<u8>> = self
            .conn
            .prepare_cached("SELECT hash FROM removal_approval WHERE node = ?1")
            .map_err(sql_err)?
            .query_row([int(node.0, "id")?], |r| r.get(0))
            .optional()
            .map_err(sql_err)?;
        hash_of(b)
    }

    fn apply(&mut self, batch: Batch) -> StoreResult<()> {
        self.set_full(true)?;
        self.commit_batch(&batch)?;
        // The flush of the log made every earlier commit durable too.
        self.unsynced = false;
        Ok(())
    }

    fn apply_unsynced(&mut self, batch: Batch) -> StoreResult<()> {
        self.set_full(false)?;
        self.commit_batch(&batch)?;
        self.unsynced = true;
        Ok(())
    }

    fn sync(&mut self) -> StoreResult<()> {
        if !self.unsynced {
            return Ok(());
        }
        // A commit with nothing written flushes nothing, so `sync` writes
        // one row of its own: the number of flushes so far, read by no one.
        self.set_full(true)?;
        self.mark = self.mark.wrapping_add(1);
        self.conn
            .prepare_cached(
                "INSERT INTO meta(key, value) VALUES ('durable_mark', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .and_then(|mut st| st.execute([self.mark.to_string()]))
            .map_err(sql_err)?;
        self.unsynced = false;
        Ok(())
    }

    fn fail_writes_after(&mut self, n: Option<usize>) {
        self.fail_after = n;
    }
}
