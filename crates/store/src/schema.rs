//! The schema, its settings and its migrations (docs/sync.md 3.2).
//!
//! Rows hold no path strings: a path is the chain of parents, so a rename
//! of a folder with a hundred thousand files changes one row, and a
//! million files fit the database budget of 7.9. Indexes are exactly the
//! lookups the core's `Store` interface makes.
//!
//! Migrations are forward-only: `PRAGMA user_version` names the schema;
//! each step from version n to n+1 is one transaction, tested on a copy of
//! every earlier version. A database from a newer engine is refused, never
//! guessed at.

use rusqlite::Connection;

use hearth_sync_core::store::{StoreError, StoreResult};

use crate::sql_err;

/// The schema this build writes.
pub(crate) const CURRENT: i64 = 21;

/// The settings of 3.2, each explicit.
pub(crate) fn configure(conn: &Connection) -> StoreResult<()> {
    // WAL: readers (the app, a file provider extension) beside the writer.
    let mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
        .map_err(sql_err)?;
    if mode != "wal" && mode != "memory" {
        // A file system without shared memory (a network mount): refused
        // as a place for the database (3.2).
        return Err(StoreError::Io(format!(
            "the database's folder does not support WAL (journal mode {mode})"
        )));
    }
    conn.execute_batch(
        "PRAGMA synchronous = FULL;
         PRAGMA foreign_keys = ON;
         PRAGMA locking_mode = NORMAL;",
    )
    .map_err(sql_err)?;
    // On Apple systems a plain fsync does not reach the platter.
    #[cfg(target_vendor = "apple")]
    conn.execute_batch("PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON;")
        .map_err(sql_err)?;
    Ok(())
}

/// Version 1: the tables of 3.2.
const V1: &str = "
CREATE TABLE meta(
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE mount(
    id TEXT PRIMARY KEY,
    kind INTEGER NOT NULL,
    storage TEXT NOT NULL,
    epoch TEXT NOT NULL,
    root_remote TEXT NOT NULL,
    root_node INTEGER NOT NULL,
    local_path BLOB NOT NULL,
    perms INTEGER NOT NULL,
    trash INTEGER NOT NULL,
    versions INTEGER NOT NULL,
    prompt_ask INTEGER NOT NULL,
    selected INTEGER NOT NULL,
    cursor TEXT,
    listing_reason INTEGER,
    listing_page TEXT,
    listing_cursor TEXT,
    listing_generation INTEGER,
    caught_up INTEGER NOT NULL,
    caught_up_round INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE node(
    id INTEGER PRIMARY KEY,
    mount TEXT NOT NULL
);
CREATE INDEX node_mount ON node(mount, id);

CREATE TABLE remote(
    node INTEGER PRIMARY KEY REFERENCES node(id),
    remote_id TEXT NOT NULL UNIQUE,
    mount TEXT NOT NULL,
    parent TEXT,
    name TEXT NOT NULL,
    is_dir INTEGER NOT NULL,
    size INTEGER NOT NULL,
    mtime_us INTEGER NOT NULL,
    etag TEXT,
    hash BLOB,
    exec INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    crypt INTEGER NOT NULL,
    departed INTEGER,
    listed INTEGER NOT NULL
);
CREATE INDEX remote_parent ON remote(parent, node);
CREATE INDEX remote_departed ON remote(departed) WHERE departed IS NOT NULL;

CREATE TABLE local(
    node INTEGER PRIMARY KEY REFERENCES node(id),
    parent INTEGER,
    name BLOB NOT NULL,
    name_key TEXT NOT NULL,
    is_dir INTEGER NOT NULL,
    volume INTEGER NOT NULL,
    file_id BLOB NOT NULL,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    ctime_ns INTEGER NOT NULL,
    exec INTEGER NOT NULL,
    hash BLOB
);
CREATE UNIQUE INDEX local_key ON local(parent, name_key);
CREATE INDEX local_file ON local(volume, file_id);

CREATE TABLE synced(
    node INTEGER PRIMARY KEY REFERENCES node(id),
    parent INTEGER,
    name TEXT NOT NULL,
    is_dir INTEGER NOT NULL,
    size INTEGER NOT NULL,
    hash BLOB,
    remote_etag TEXT,
    local_volume INTEGER NOT NULL,
    local_file_id BLOB NOT NULL,
    local_mtime_ns INTEGER NOT NULL,
    exec INTEGER NOT NULL
);
CREATE INDEX synced_parent ON synced(parent);

CREATE TABLE op(
    id INTEGER PRIMARY KEY,
    kind INTEGER NOT NULL,
    node INTEGER NOT NULL REFERENCES node(id),
    state INTEGER NOT NULL,
    attempt INTEGER NOT NULL,
    next_try_ns INTEGER,
    cond_kind INTEGER,
    cond_text TEXT,
    cond_hash BLOB,
    cond_seq INTEGER,
    target_parent INTEGER,
    target_name TEXT,
    expect_hash BLOB,
    created_ns INTEGER NOT NULL
);
CREATE INDEX op_node ON op(node);

CREATE TABLE transfer(
    op INTEGER PRIMARY KEY REFERENCES op(id),
    temp BLOB,
    upload_id TEXT,
    total INTEGER NOT NULL,
    chunk_size INTEGER NOT NULL,
    done INTEGER NOT NULL,
    expect_etag TEXT,
    new_volume INTEGER,
    new_file_id BLOB,
    aside BLOB
);

CREATE TABLE problem(
    subject_kind INTEGER NOT NULL,
    subject BLOB NOT NULL,
    kind INTEGER NOT NULL,
    reason TEXT NOT NULL,
    first_ns INTEGER NOT NULL,
    last_ns INTEGER NOT NULL,
    count INTEGER NOT NULL,
    PRIMARY KEY(subject_kind, subject)
) WITHOUT ROWID;

CREATE TABLE held(
    id INTEGER PRIMARY KEY,
    original BLOB NOT NULL,
    held BLOB NOT NULL,
    hash BLOB,
    size INTEGER NOT NULL,
    reason INTEGER NOT NULL,
    basis INTEGER NOT NULL,
    mount TEXT NOT NULL,
    at_ns INTEGER NOT NULL
);

CREATE TABLE conflict(
    id INTEGER PRIMARY KEY,
    node INTEGER NOT NULL,
    copy INTEGER NOT NULL,
    hash BLOB,
    name TEXT NOT NULL,
    at_ns INTEGER NOT NULL
);

CREATE TABLE dirty(
    node INTEGER PRIMARY KEY REFERENCES node(id),
    waits_on INTEGER
);
CREATE INDEX dirty_waits ON dirty(waits_on) WHERE waits_on IS NOT NULL;
CREATE TABLE unselected(node INTEGER PRIMARY KEY);
";

/// Version 2 (contract 2026-11-25 (f)): a mount's `owner` key and the
/// name shown for it (R35), and on a base the id of Hearth's entry that
/// left by a `trashed` marker (R37), with an index of the few bases so
/// marked. A mount row written by version 1 has
/// an empty owner until the mounts are read again, which every start does
/// before anything else of Hearth's side; a base written by version 1 is
/// not marked, the side that proves nothing.
const V2: &str = "
ALTER TABLE mount ADD COLUMN owner TEXT NOT NULL DEFAULT '';
ALTER TABLE mount ADD COLUMN owner_name TEXT NOT NULL DEFAULT '';
ALTER TABLE synced ADD COLUMN trashed TEXT;
CREATE INDEX synced_trashed ON synced(node) WHERE trashed IS NOT NULL;
";

/// Version 3: the folders whose listing Hearth asked for and that are not
/// listed to the end yet (sync-api.md 6.3; before, kept in memory only and
/// lost at a stop), and the mass-change guard's counts across planning
/// passes (R1). A database of version 2 has neither: a folder listing that
/// was pending when it was written is lost as it was before, and the
/// counting starts from zero.
const V3: &str = "
CREATE TABLE folder_list(
    mount TEXT NOT NULL,
    folder TEXT NOT NULL,
    page TEXT,
    PRIMARY KEY(mount, folder)
) WITHOUT ROWID;

CREATE TABLE mass_count(
    mount TEXT NOT NULL,
    side INTEGER NOT NULL,
    count INTEGER NOT NULL,
    total INTEGER,
    examples BLOB NOT NULL,
    PRIMARY KEY(mount, side)
) WITHOUT ROWID;
";

/// Version 4: the items each mass-change count has counted (E31), so that
/// an item planned again is not counted again ("51 of 1"). A count of
/// version 3 is kept without its items: what it counted may be counted
/// once more, which can only make the guard ask sooner.
const V4: &str = "
CREATE TABLE mass_counted(
    mount TEXT NOT NULL,
    side INTEGER NOT NULL,
    node INTEGER NOT NULL,
    PRIMARY KEY(mount, side, node)
) WITHOUT ROWID;
";

/// Version 5 (R52, 2026-11-27): devices keep no copies of what sync removes
/// or replaces, so the holding area's table goes. What it recorded is
/// kept as a `recovered` row with its original place, so that the person
/// still sees where each file came from; the engine's next start moves the
/// files from `.hearthsync/held/` into `.hearthsync/recovered/`, lists each
/// once and never removes one (`take_stock_of_recovered`). The reason and
/// the emptying basis are dropped: nothing is emptied any more, so neither
/// has a use (findings 4, 12 and 13 of the review go with them). The
/// meta key of the holding area's ids becomes the recovered files', and its
/// last trimming time goes.
const V5: &str = "
CREATE TABLE recovered(
    id INTEGER PRIMARY KEY,
    original BLOB NOT NULL,
    place BLOB NOT NULL,
    hash BLOB,
    size INTEGER NOT NULL,
    at_ns INTEGER NOT NULL
);
INSERT INTO recovered(id, original, place, hash, size, at_ns)
    SELECT id, original, held, hash, size, at_ns FROM held;
DROP TABLE held;
UPDATE meta SET key = 'next_recovered' WHERE key = 'next_held';
DELETE FROM meta WHERE key = 'last_purge';
";

/// Version 6 (R52, the lead's ruling of 2026-11-28): the person's Remove of
/// an item listed `no_trash`, with the hash of the content it is for. It
/// was kept in memory, so after a restart the item was listed again and
/// the person's explicit decision lost. A database of version 5 has none:
/// what was approved before the upgrade is asked again.
const V6: &str = "
CREATE TABLE removal_approval(
    node INTEGER PRIMARY KEY REFERENCES node(id),
    hash BLOB NOT NULL
) WITHOUT ROWID;
";

/// Version 7 (R53): the members of a `SwapRemote`, the one operation that
/// carries a circle of names swapped on the device through on Hearth. A
/// database of version 6 has no such operation (the step aside was then a
/// plain move), so the table starts empty.
const V7: &str = "
CREATE TABLE swap_member(
    op INTEGER NOT NULL REFERENCES op(id),
    ord INTEGER NOT NULL,
    node INTEGER NOT NULL REFERENCES node(id),
    step INTEGER NOT NULL,
    from_parent INTEGER,
    from_name TEXT,
    to_parent INTEGER,
    to_name TEXT NOT NULL,
    cond_kind INTEGER,
    cond_text TEXT,
    cond_hash BLOB,
    cond_seq INTEGER,
    at INTEGER NOT NULL,
    verify INTEGER NOT NULL,
    PRIMARY KEY(op, ord)
) WITHOUT ROWID;
CREATE INDEX swap_member_node ON swap_member(node);
";

/// Version 8 (R1, Maintainer 2026-11-28): each mass-change count's quiet
/// reading (`QuietStamp`): the boot and the machine's elapsed time at the
/// reading, the quiet time seen up to it, and the wall clock for display.
/// A count of version 7 has none, and so never ends by quiet time until
/// its next counted change reads it (in doubt, the count goes on).
const V8: &str = "
ALTER TABLE mass_count ADD COLUMN quiet_boot TEXT;
ALTER TABLE mass_count ADD COLUMN quiet_mono INTEGER;
ALTER TABLE mass_count ADD COLUMN quiet_ns INTEGER;
ALTER TABLE mass_count ADD COLUMN quiet_wall INTEGER;
";

/// Version 9 (E36, plan 3.4 rule 3 at Hearth 517c4d97): each local
/// picture's birth time, where the disk keeps one, by which the scanner
/// tells a folder moved from a reused inode. A picture of version 8 has
/// none until its next read, and is matched by the known-child rule
/// meanwhile, as on a system without birth times.
const V9: &str = "
ALTER TABLE local ADD COLUMN birth_ns INTEGER;
";

/// Version 10 (review note 22, R26): the upload session tag is a fact of
/// its own (`MetaKey::SessionTag`), no longer read from the root marker,
/// which a replaced root changes under sessions still to be aborted. A
/// database of version 9 keeps the tag its sessions were started under,
/// taken from its marker as version 9 took it
/// (`store::session_tag_of_marker`); one without a marker has had no
/// session yet and draws its tag at its next start. No table changes.
fn to_v10(conn: &Connection) -> StoreResult<()> {
    let marker: Option<String> = match conn.query_row(
        "SELECT value FROM meta WHERE key = 'root_marker'",
        [],
        |r| r.get(0),
    ) {
        Ok(m) => Some(m),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return Err(sql_err(e)),
    };
    if let Some(m) = marker {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES ('session_tag', ?1)",
            [hearth_sync_core::store::session_tag_of_marker(&m)],
        )
        .map_err(sql_err)?;
    }
    conn.execute_batch("PRAGMA user_version = 10;")
        .map_err(sql_err)
}

/// Version 11 (docs/performance.md, 2026-11-29): indexes for the reads
/// every step makes, so none of them reads a whole table. No column
/// changes, so a database of version 10 keeps every row as it is.
///
/// - `op_retry`: the journal by retry time. The runnable operations are
///   counted as every operation less those whose retry time is still
///   ahead (`Store::count_runnable_ops`): a count of the table's pages and
///   a range of this index, which holds few retry times ahead at once.
/// - `op_runnable`: the journal's ids with their retry times, in id order,
///   so the runnable operation at a position is found by stepping over
///   small index entries, not rows (`Store::runnable_ops`).
/// - `op_state`: the journal by state and kind, for R24's window and the
///   bytes the downloads under way have still to write.
/// - `dirty_ready`: the dirty nodes that wait for nothing, in node order.
///   In a first sync nearly every file waits for its folder, and the
///   planner's page of dirty nodes stepped over every waiting one.
/// - `remote_departed`, again, on the node (it was on the departed mark):
///   the read of the few departed entries, in node order, now walks those
///   entries alone instead of every remote picture.
///
/// Each statement may meet its index already made (a database a test
/// marked as an older version without undoing this one), so each is
/// written to be repeated.
const V11: &str = "
CREATE INDEX IF NOT EXISTS op_retry ON op(next_try_ns);
CREATE INDEX IF NOT EXISTS op_runnable ON op(id, next_try_ns);
CREATE INDEX IF NOT EXISTS op_state ON op(state, kind);
CREATE INDEX IF NOT EXISTS dirty_ready ON dirty(node) WHERE waits_on IS NULL;
DROP INDEX IF EXISTS remote_departed;
CREATE INDEX remote_departed ON remote(node) WHERE departed IS NOT NULL;
";

/// Version 12 (review 2026-11-29 finding 5): which reading of Hearth last
/// set each remote picture (`RowSource`: 0 the feed, 1 a listing, 2 an
/// answer), so a marker is judged against it (docs/core-design.md, "Which
/// reading set a remote row"). A row of an earlier version is taken as the
/// feed's: a marker at its number applies to it, as every marker did
/// before, and it may be one kept aside for its parent (rule 3).
///
/// SQLite has no "add a column if it is missing", so the step looks first:
/// a database a test marked as an older version without undoing this one
/// already has the column, and the step is then the version number alone.
fn to_v12(conn: &Connection) -> StoreResult<()> {
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('remote') WHERE name = 'source'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let add = if has == 0 {
        "ALTER TABLE remote ADD COLUMN source INTEGER NOT NULL DEFAULT 0;"
    } else {
        ""
    };
    step(conn, 11, 12, add)
}

/// Version 13 (review 2026-11-29 delta, F6): on a base, whether Hearth's
/// entry left by a removal marker of its own (`SyncedRow::removed_alone`,
/// R8). A base of an earlier version is not marked, the reading R8 had
/// before: a file it keeps is uploaded again, nothing is lost. As
/// version 12, the step looks for each column first.
fn to_v13(conn: &Connection) -> StoreResult<()> {
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('synced') WHERE name = 'removed_alone'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let add = if has == 0 {
        "ALTER TABLE synced ADD COLUMN removed_alone INTEGER NOT NULL DEFAULT 0;"
    } else {
        ""
    };
    step(conn, 12, 13, add)
}

/// Whether the database has a table of this name. The steps of the old
/// mass-change guard's tables (versions 14 to 18) look first: a database
/// of version 20 marked as an older version, which a test makes and a
/// half-finished step never does, has none of them, and the step is then
/// its version number alone (version 20 drops them anyway).
fn has_table(conn: &Connection, name: &str) -> StoreResult<bool> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .map_err(sql_err)
}

/// Version 14 (the simulator's E59): on a mass-change count's item,
/// whether the person's approval of the count carries it (then a write
/// per count; per item since version 15), and the kind of operation it
/// was counted for (`MassItem`; none for an earlier row). An item of an earlier version is taken
/// as counted since the last approval, the reading it had before: it is
/// not counted again until the count ends, which can only make the guard
/// ask later for that one file, as every version before did. As version
/// 12, the step looks for each column first. The index finds the items an
/// approval carried for a node, read in the batch of every operation done.
fn to_v14(conn: &Connection) -> StoreResult<()> {
    if !has_table(conn, "mass_counted")? {
        return step(conn, 13, 14, "");
    }
    let has = |column: &str| -> StoreResult<bool> {
        conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('mass_counted') WHERE name = ?1",
            [column],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .map_err(sql_err)
    };
    let mut add = String::new();
    if !has("approved")? {
        add.push_str("ALTER TABLE mass_counted ADD COLUMN approved INTEGER NOT NULL DEFAULT 0;");
    }
    if !has("kind")? {
        add.push_str("ALTER TABLE mass_counted ADD COLUMN kind INTEGER;");
    }
    // `DelApprovedMassCounted` is in the batch of every operation done:
    // found by the node through this index, never by a walk of the items.
    step(
        conn,
        13,
        14,
        &format!(
            "{add} CREATE INDEX IF NOT EXISTS mass_counted_approved \
             ON mass_counted(node) WHERE approved = 1;"
        ),
    )
}

/// Version 15 (the simulator's seed 20619; MQ12, the fourth review's must
/// fix 2): an approved mass-change item keeps the print of its entry,
/// contents and places as the question showed it, and is carried only
/// while they are the same. An item an earlier version approved has none,
/// and counts afresh at its next plan: in doubt, the guard asks. As
/// versions 12 and 14, the step looks for the column first.
fn to_v15(conn: &Connection) -> StoreResult<()> {
    if !has_table(conn, "mass_counted")? {
        return step(conn, 14, 15, "");
    }
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('mass_counted') WHERE name = 'shown'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let add = if has == 0 {
        "ALTER TABLE mass_counted ADD COLUMN shown INTEGER;"
    } else {
        ""
    };
    step(conn, 14, 15, add)
}

/// Version 16 (the sixth review, F1): a mass-change count keeps no
/// denominator. The line is read from the tree at every pass that judges
/// the count (docs/core-design.md, the mass-change guard, point 2); a
/// kept number outlived what it stood for (the mount shrank by what the
/// count did not count, and 199 of 249 files went with no question). The
/// column goes, and with it every number an earlier version kept. As
/// versions 12, 14 and 15, the step looks for the column first.
fn to_v16(conn: &Connection) -> StoreResult<()> {
    if !has_table(conn, "mass_count")? {
        return step(conn, 15, 16, "");
    }
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('mass_count') WHERE name = 'total'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let drop = if has == 0 {
        ""
    } else {
        "ALTER TABLE mass_count DROP COLUMN total;"
    };
    step(conn, 15, 16, drop)
}

/// Version 17 (the volume probe, docs/sync.md 3.8): the root's volume
/// facts are kept in the meta table (`MetaKey::VolumeFacts`), so no table
/// changes and no row is touched; a database without them takes the facts
/// of its next start. The step exists for the number: an engine of an
/// older schema refuses this database ("from a newer engine"), where it
/// would otherwise sync a root without checking its stored facts, and
/// keep them through a confirmed new root it set up on another disk, so
/// that the next newer engine stopped for a change it never made.
const V17: &str = "";

/// Version 18 (the seventh review, F3): a mass-change count's item keeps
/// its place, the whole path of the file within the mount (`MassItem::
/// place`), so that a file removed, put back and removed again is counted
/// once, though it comes back as a new node; looked up by the place
/// (`Store::mass_counted_at`). An item of an earlier version has none,
/// and stays as it was counted. As versions 12, 14 to 16, the step looks
/// for the column first.
fn to_v18(conn: &Connection) -> StoreResult<()> {
    if !has_table(conn, "mass_counted")? {
        return step(conn, 17, 18, "");
    }
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('mass_counted') WHERE name = 'place'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let add = if has == 0 {
        "ALTER TABLE mass_counted ADD COLUMN place TEXT;"
    } else {
        ""
    };
    step(
        conn,
        17,
        18,
        &format!(
            "{add} CREATE INDEX IF NOT EXISTS mass_counted_place \
             ON mass_counted(mount, side, place) WHERE approved = 0;"
        ),
    )
}

/// Version 19 (the eleventh review, F3): an operation of a counted kind
/// keeps the mount whose mass-change count its change was planned in
/// (`OpRow::counted_in`), so that a change whose item was heard in another
/// mount since leaves that count and no other. An operation of an earlier
/// version has none, and is judged by the marks alone, as before. As
/// version 18, the step looks for the column first.
fn to_v19(conn: &Connection) -> StoreResult<()> {
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('op') WHERE name = 'counted_in'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let add = if has == 0 {
        "ALTER TABLE op ADD COLUMN counted_in TEXT;"
    } else {
        ""
    };
    step(conn, 18, 19, add)
}

/// Version 20 (the engine's simplification of 2026-12-06,
/// docs/decisions.md): the old mass-change guard and the computer's
/// trash are gone from the engine, and with them their rows and codes.
///
/// - The guard's tables (`mass_count`, `mass_counted`), the person's
///   Remove of an item listed `no_trash` (`removal_approval`) and an
///   operation's count (`op.counted_in`) are dropped: nothing reads them.
/// - The operation state "on its way into the computer's trash" (code 7)
///   is taken out: an operation found in it waits with the examined,
///   synced content under its temporary name, which is what `Swapped`
///   (4) means, so it becomes `Swapped` and its step examines the file
///   again and removes it (the content is the synced one, I1). The two
///   states after it move down by one, as `OpState::ALL` now lists them.
/// - The listing kind `no_trash` (code 20) is taken out: such a listing
///   is dropped and the kinds after it move down by one, as
///   `ProblemKind::ALL` now lists them. Where one was dropped, every node
///   is planned again once (a dirty mark), so the item it held back is
///   decided by today's rules rather than left unplanned.
///
/// As versions 12 and 14 to 19, the step looks for each table and column
/// first, so a database a test marked as an older version without undoing
/// this one migrates the same.
fn to_v20(conn: &Connection) -> StoreResult<()> {
    let has = |sql: &str| -> StoreResult<bool> {
        conn.query_row(sql, [], |r| r.get::<_, i64>(0))
            .map(|n| n > 0)
            .map_err(sql_err)
    };
    let mut statements = String::from(
        "INSERT OR IGNORE INTO dirty(node, waits_on) SELECT id, NULL FROM node \
           WHERE EXISTS (SELECT 1 FROM problem WHERE kind = 20); \
         DELETE FROM problem WHERE kind = 20; \
         UPDATE problem SET kind = kind - 1 WHERE kind > 20; \
         UPDATE op SET state = 4 WHERE state = 7; \
         UPDATE op SET state = state - 1 WHERE state > 7; \
         DROP TABLE IF EXISTS mass_counted; \
         DROP TABLE IF EXISTS mass_count; \
         DROP TABLE IF EXISTS removal_approval;",
    );
    if has("SELECT COUNT(*) FROM pragma_table_info('op') WHERE name = 'counted_in'")? {
        statements.push_str(" ALTER TABLE op DROP COLUMN counted_in;");
    }
    step(conn, 19, 20, &statements)
}

/// Version 21 (phase 2, block transfer): a transfer says whether its
/// upload session is a block session (contract 21.5), so that a status,
/// a finish or an abort after a restart goes to that session's own
/// address. Every transfer written before is a whole-file one. The
/// column is added only where it is missing: the migration tests make
/// an older version from a database of today by steps backwards that
/// need not know of it.
fn to_v21(conn: &Connection) -> StoreResult<()> {
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('transfer') WHERE name = 'blocks'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let statements = if has > 0 {
        ""
    } else {
        "ALTER TABLE transfer ADD COLUMN blocks INTEGER NOT NULL DEFAULT 0;"
    };
    step(conn, 20, 21, statements)
}

/// Brings the database to the current schema, one version at a time.
pub(crate) fn migrate(conn: &Connection) -> StoreResult<()> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(sql_err)?;
    if version > CURRENT {
        return Err(StoreError::Corrupt(format!(
            "the database is schema {version}, from a newer engine than this one ({CURRENT})"
        )));
    }
    // Versions 1 to 9: each one batch of statements, applied in its own
    // transaction with its version number.
    for (to, statements) in (1_i64..).zip([V1, V2, V3, V4, V5, V6, V7, V8, V9]) {
        step(conn, version, to, statements)?;
    }
    if version < 10 {
        conn.execute_batch("BEGIN IMMEDIATE;").map_err(sql_err)?;
        if let Err(e) = to_v10(conn) {
            // The step is all or nothing, as the others: what it wrote is
            // rolled back and the database stays at version 9. Should the
            // rollback fail too, the open fails with the first error and
            // SQLite rolls the transaction back when the connection closes.
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(e);
        }
        conn.execute_batch("COMMIT;").map_err(sql_err)?;
    }
    step(conn, version, 11, V11)?;
    if version < 12 {
        to_v12(conn)?;
    }
    if version < 13 {
        to_v13(conn)?;
    }
    if version < 14 {
        to_v14(conn)?;
    }
    if version < 15 {
        to_v15(conn)?;
    }
    if version < 16 {
        to_v16(conn)?;
    }
    step(conn, version, 17, V17)?;
    if version < 18 {
        to_v18(conn)?;
    }
    if version < 19 {
        to_v19(conn)?;
    }
    if version < 20 {
        to_v20(conn)?;
    }
    if version < 21 {
        to_v21(conn)?;
    }
    sent_time(conn)
}

/// The time of an upload's file as it is sent (`OpRow::sent_mtime_us`,
/// E153), with no new version: an older program names its columns, so it
/// reads this table as before and leaves the time out of what it writes. An
/// upload without the time is never taken for what Hearth made of it where a
/// removal would follow.
fn sent_time(conn: &Connection) -> StoreResult<()> {
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('op') WHERE name = 'sent_mtime_us'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if has == 0 {
        conn.execute_batch("ALTER TABLE op ADD COLUMN sent_mtime_us INTEGER;")
            .map_err(sql_err)?;
    }
    Ok(())
}

/// One step of `migrate`: the statements that bring a database to
/// version `to`, in one transaction with the new version number, when the
/// database is older than that.
fn step(conn: &Connection, version: i64, to: i64, statements: &str) -> StoreResult<()> {
    if version >= to {
        return Ok(());
    }
    conn.execute_batch(&format!(
        "BEGIN IMMEDIATE; {statements} PRAGMA user_version = {to}; COMMIT;"
    ))
    .map_err(sql_err)
}

/// The statements that make an empty database of schema version 1, for
/// the migration test: every later version is reached from a copy of it.
pub(crate) const fn v1() -> &'static str {
    V1
}
