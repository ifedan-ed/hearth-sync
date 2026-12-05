//! The core's rows to columns and back, one function per table.
//!
//! Numbers: SQLite integers are signed 64-bit; node ids, sizes and
//! sequence numbers are below 2^63 (ids are counters, sizes are bytes on a
//! disk, `seq` is below 2^53 by the contract): they are converted checked
//! (`int`, `uint`), a value out of range refused, never wrapped. A volume
//! id may use all 64 bits and is stored bit for bit (`volume_col`). File
//! ids are 128-bit and stored as 16 big-endian bytes. Enums
//! are stored as their stable codes; an unknown code is a corrupt row,
//! reported, never guessed.

use rusqlite::{Row, Transaction, params};

use hearth_sync_core::ids::{
    ConflictId, Cursor, Etag, FileId, Hash, Kind, MountId, NodeId, OpId, Perms, RecoveredId,
    RemoteId,
};
use hearth_sync_core::names::{LocalName, LocalPath, NameKey};
use hearth_sync_core::store::{StoreError, StoreResult};
use hearth_sync_core::tree::{
    Condition, ConflictRow, Crypt, FolderListRow, ListReason, Listing, LocalRow, MassCountRow,
    MassItem, MountKind, MountRow, OpKind, OpRow, OpState, ProblemKind, ProblemRow, QuietStamp,
    RecoveredRow, RemoteRow, RowSource, Side, Subject, SwapAt, SwapMemberRow, SwapStep, SyncedRow,
    TransferRow,
};

use crate::sql_err;

fn corrupt(what: &str) -> StoreError {
    StoreError::Corrupt(format!("unreadable {what}"))
}

/// A count, size, id or sequence number as SQLite's signed integer. None
/// reaches 2^63 (ids are counters from 1, sizes are bytes on a disk, `seq`
/// is below 2^53 by the contract); one that did would be the engine's bug,
/// so it is refused and the batch is not applied, never wrapped.
pub(crate) fn int(v: u64, what: &str) -> StoreResult<i64> {
    i64::try_from(v).map_err(|_| {
        StoreError::Constraint(format!("{what} {v} is beyond the database's integers"))
    })
}

/// A volume id is the system's own 64-bit number (a device number, a
/// volume serial), which may use every bit: it is stored bit for bit, the
/// top bit as SQLite's sign, and read back the same. It is only ever
/// compared for equality, never by size.
pub(crate) fn volume_col(v: u64) -> i64 {
    v.cast_signed()
}

/// The way back of `volume_col`.
fn volume_of(c: i64) -> u64 {
    c.cast_unsigned()
}

/// The way back: a negative number is a row this engine did not write.
pub(crate) fn uint(v: i64, what: &str) -> StoreResult<u64> {
    u64::try_from(v).map_err(|_| corrupt(what))
}

/// A small number (a code, a count of tries) out of its column: one out
/// of the type's range is a row this engine did not write.
fn small<T: TryFrom<i64>>(v: i64, what: &str) -> StoreResult<T> {
    T::try_from(v).map_err(|_| corrupt(what))
}

/// A mass-change item's row (`MassItem`): whether an approval carries it,
/// the kind of operation it was counted for (none in a row from before
/// schema 14), and its print as shown (none before schema 15, or without
/// an approval; the column holds the print's 64 bits as SQLite's signed
/// integer, `print_of_column`).
pub(crate) fn mass_item(
    approved: i64,
    kind: Option<i64>,
    shown: Option<i64>,
    place: Option<String>,
) -> StoreResult<MassItem> {
    let kind = match kind {
        None => None,
        Some(k) => {
            Some(OpKind::from_code(small(k, "kind code")?).ok_or_else(|| corrupt("op kind"))?)
        }
    };
    Ok(MassItem {
        kind,
        approved: approved != 0,
        shown: shown.map(print_of_column),
        place,
    })
}

/// A print (`MassItem::shown`) as SQLite's signed 64-bit integer: the same
/// 64 bits, read back by `print_of_column`. A print is only compared for
/// equality, so its sign means nothing.
pub(crate) fn print_column(print: u64) -> i64 {
    i64::from_le_bytes(print.to_le_bytes())
}

/// The print a column holds (`print_column`).
pub(crate) fn print_of_column(v: i64) -> u64 {
    u64::from_le_bytes(v.to_le_bytes())
}

fn kind_code(k: Kind) -> i64 {
    match k {
        Kind::File => 0,
        Kind::Folder => 1,
    }
}

fn kind_of(c: i64) -> StoreResult<Kind> {
    match c {
        0 => Ok(Kind::File),
        1 => Ok(Kind::Folder),
        _ => Err(corrupt("kind")),
    }
}

fn hash_bytes(h: Option<&Hash>) -> Option<Vec<u8>> {
    h.map(|x| x.0.to_vec())
}

pub(crate) fn hash_of(b: Option<Vec<u8>>) -> StoreResult<Option<Hash>> {
    match b {
        None => Ok(None),
        Some(v) => {
            let a: [u8; 32] = v.try_into().map_err(|_| corrupt("hash"))?;
            Ok(Some(Hash(a)))
        }
    }
}

fn fid_bytes(f: FileId) -> Vec<u8> {
    f.id.to_be_bytes().to_vec()
}

fn fid_of(volume: i64, b: Vec<u8>) -> StoreResult<FileId> {
    let a: [u8; 16] = b.try_into().map_err(|_| corrupt("file id"))?;
    Ok(FileId {
        volume: volume_of(volume),
        id: u128::from_be_bytes(a),
    })
}

// ----- mount -----

/// The columns read for a mount.
pub(crate) const MOUNT_COLS: &str = "id, kind, storage, epoch, root_remote, root_node, local_path, perms, trash, versions, prompt_ask, selected, cursor, listing_reason, listing_page, listing_cursor, listing_generation, caught_up, caught_up_round, owner, owner_name";

fn mount_kind_code(k: MountKind) -> i64 {
    match k {
        MountKind::Home => 0,
        MountKind::Share => 1,
        MountKind::Team => 2,
        MountKind::Library => 3,
        MountKind::External => 4,
        MountKind::Remote => 5,
    }
}

fn mount_kind_of(c: i64) -> StoreResult<MountKind> {
    Ok(match c {
        0 => MountKind::Home,
        1 => MountKind::Share,
        2 => MountKind::Team,
        3 => MountKind::Library,
        4 => MountKind::External,
        5 => MountKind::Remote,
        _ => return Err(corrupt("mount kind")),
    })
}

fn reason_code(r: ListReason) -> i64 {
    match r {
        ListReason::First => 0,
        ListReason::Retention => 1,
        ListReason::Relist => 2,
        ListReason::Untrusted => 3,
    }
}

fn reason_of(c: i64) -> StoreResult<ListReason> {
    Ok(match c {
        0 => ListReason::First,
        1 => ListReason::Retention,
        2 => ListReason::Relist,
        3 => ListReason::Untrusted,
        _ => return Err(corrupt("listing reason")),
    })
}

/// A mount's path components joined by NUL (no component holds one).
fn path_text(parts: &[String]) -> Vec<u8> {
    parts.join("\0").into_bytes()
}

fn path_parts(b: Vec<u8>) -> StoreResult<Vec<String>> {
    if b.is_empty() {
        return Ok(Vec::new());
    }
    String::from_utf8(b)
        .map_err(|_| corrupt("mount path"))
        .map(|s| s.split('\0').map(str::to_owned).collect())
}

/// Writes a mount.
pub(crate) fn put_mount(tx: &Transaction<'_>, m: &MountRow) -> StoreResult<()> {
    let l = m.listing.as_ref();
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO mount({MOUNT_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)"
    ))
    .map_err(sql_err)?
    .execute(params![
        m.id.0,
        mount_kind_code(m.kind),
        m.storage,
        m.epoch,
        m.root_remote.0,
        int(m.root_node.0, "root node")?,
        path_text(&m.local_path),
        i64::from(m.perms.0),
        m.trash,
        m.versions,
        m.prompt_ask,
        m.selected,
        m.cursor.as_ref().map(|c| c.0.clone()),
        l.map(|l| reason_code(l.reason)),
        l.and_then(|l| l.page.clone()),
        l.and_then(|l| l.cursor.as_ref().map(|c| c.0.clone())),
        l.map(|l| int(l.generation, "generation")).transpose()?,
        m.caught_up,
        int(m.caught_up_round, "caught up round")?,
        m.owner,
        m.owner_name,
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a mount.
pub(crate) fn read_mount(r: &Row<'_>) -> rusqlite::Result<StoreResult<MountRow>> {
    let id: String = r.get(0)?;
    let kind: i64 = r.get(1)?;
    let storage: String = r.get(2)?;
    let epoch: String = r.get(3)?;
    let root_remote: String = r.get(4)?;
    let root_node: i64 = r.get(5)?;
    let path: Vec<u8> = r.get(6)?;
    let perms: i64 = r.get(7)?;
    let trash: bool = r.get(8)?;
    let versions: bool = r.get(9)?;
    let prompt_ask: bool = r.get(10)?;
    let selected: bool = r.get(11)?;
    let cursor: Option<String> = r.get(12)?;
    let reason: Option<i64> = r.get(13)?;
    let page: Option<String> = r.get(14)?;
    let lcursor: Option<String> = r.get(15)?;
    let generation: Option<i64> = r.get(16)?;
    let caught_up: bool = r.get(17)?;
    let round: i64 = r.get(18)?;
    let owner: String = r.get(19)?;
    let owner_name: String = r.get(20)?;
    Ok((|| {
        let listing = match reason {
            None => None,
            Some(c) => Some(Listing {
                reason: reason_of(c)?,
                page,
                cursor: lcursor.map(Cursor),
                // Written with every listing (`put_mount`); one without
                // it is not this engine's row, never guessed (note 37).
                generation: generation
                    .and_then(|g| u64::try_from(g).ok())
                    .ok_or_else(|| corrupt("listing generation"))?,
            }),
        };
        Ok(MountRow {
            id: MountId(id),
            kind: mount_kind_of(kind)?,
            storage,
            epoch,
            root_remote: RemoteId(root_remote),
            root_node: NodeId(uint(root_node, "root node")?),
            local_path: path_parts(path)?,
            perms: Perms(small(perms, "perms")?),
            owner,
            owner_name,
            trash,
            versions,
            prompt_ask,
            selected,
            cursor: cursor.map(Cursor),
            listing,
            caught_up,
            caught_up_round: uint(round, "round")?,
        })
    })())
}

// ----- remote -----

/// The columns read for a remote picture.
pub(crate) const REMOTE_COLS: &str = "node, remote_id, mount, parent, name, is_dir, size, mtime_us, etag, hash, exec, seq, crypt, departed, listed, source";

fn source_code(s: RowSource) -> i64 {
    match s {
        RowSource::Feed => 0,
        RowSource::Listing => 1,
        RowSource::Answer => 2,
    }
}

fn source_of(c: i64) -> StoreResult<RowSource> {
    Ok(match c {
        0 => RowSource::Feed,
        1 => RowSource::Listing,
        2 => RowSource::Answer,
        _ => return Err(corrupt("source")),
    })
}

fn crypt_code(c: Crypt) -> i64 {
    match c {
        Crypt::None => 0,
        Crypt::Rest => 1,
        Crypt::E2ee => 2,
    }
}

fn crypt_of(c: i64) -> StoreResult<Crypt> {
    Ok(match c {
        0 => Crypt::None,
        1 => Crypt::Rest,
        2 => Crypt::E2ee,
        _ => return Err(corrupt("crypt")),
    })
}

/// Writes a remote picture.
pub(crate) fn put_remote(tx: &Transaction<'_>, x: &RemoteRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT INTO remote({REMOTE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(node) DO UPDATE SET remote_id = excluded.remote_id, mount = excluded.mount,
           parent = excluded.parent, name = excluded.name, is_dir = excluded.is_dir,
           size = excluded.size, mtime_us = excluded.mtime_us, etag = excluded.etag,
           hash = excluded.hash, exec = excluded.exec, seq = excluded.seq,
           crypt = excluded.crypt, departed = excluded.departed, listed = excluded.listed,
           source = excluded.source"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(x.node.0, "node")?,
        x.id.0,
        x.mount.0,
        x.parent.as_ref().map(|p| p.0.clone()),
        x.name,
        kind_code(x.kind),
        int(x.size, "size")?,
        x.mtime_us,
        x.etag.as_ref().map(|e| e.0.clone()),
        hash_bytes(x.hash.as_ref()),
        x.exec,
        int(x.seq, "seq")?,
        crypt_code(x.crypt),
        x.departed.map(|d| int(d, "d")).transpose()?,
        int(x.listed, "listed")?,
        source_code(x.source),
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a remote picture.
pub(crate) fn read_remote(r: &Row<'_>) -> rusqlite::Result<StoreResult<RemoteRow>> {
    let kind = kind_of(r.get(5)?);
    let hash = hash_of(r.get(9)?);
    let crypt = crypt_of(r.get(12)?);
    let departed: Option<i64> = r.get(13)?;
    let node: i64 = r.get(0)?;
    let id: String = r.get(1)?;
    let mount: String = r.get(2)?;
    let parent: Option<String> = r.get(3)?;
    let name: String = r.get(4)?;
    let size: i64 = r.get(6)?;
    let mtime_us: i64 = r.get(7)?;
    let etag: Option<String> = r.get(8)?;
    let exec: bool = r.get(10)?;
    let seq: i64 = r.get(11)?;
    let listed: i64 = r.get(14)?;
    let source = source_of(r.get(15)?);
    Ok((|| {
        Ok(RemoteRow {
            node: NodeId(uint(node, "node")?),
            id: RemoteId(id),
            mount: MountId(mount),
            parent: parent.map(RemoteId),
            name,
            kind: kind?,
            size: uint(size, "size")?,
            mtime_us,
            etag: etag.map(Etag),
            hash: hash?,
            exec,
            seq: uint(seq, "seq")?,
            crypt: crypt?,
            departed: departed.map(|d| uint(d, "d")).transpose()?,
            listed: uint(listed, "listed")?,
            source: source?,
        })
    })())
}

// ----- local -----

/// The columns read for a local picture.
pub(crate) const LOCAL_COLS: &str = "node, parent, name, name_key, is_dir, volume, file_id, size, mtime_ns, ctime_ns, exec, hash, birth_ns";

/// Writes a local picture.
pub(crate) fn put_local(tx: &Transaction<'_>, x: &LocalRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT INTO local({LOCAL_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(node) DO UPDATE SET parent = excluded.parent, name = excluded.name,
           name_key = excluded.name_key, is_dir = excluded.is_dir, volume = excluded.volume,
           file_id = excluded.file_id, size = excluded.size, mtime_ns = excluded.mtime_ns,
           ctime_ns = excluded.ctime_ns, exec = excluded.exec, hash = excluded.hash,
           birth_ns = excluded.birth_ns"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(x.node.0, "node")?,
        x.parent.map(|p| int(p.0, "p")).transpose()?,
        x.name.0,
        x.key.0,
        kind_code(x.kind),
        volume_col(x.file_id.volume),
        fid_bytes(x.file_id),
        int(x.size, "size")?,
        x.mtime_ns,
        x.ctime_ns,
        x.exec,
        hash_bytes(x.hash.as_ref()),
        x.birth_ns,
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a local picture.
pub(crate) fn read_local(r: &Row<'_>) -> rusqlite::Result<StoreResult<LocalRow>> {
    let node: i64 = r.get(0)?;
    let parent: Option<i64> = r.get(1)?;
    let name: Vec<u8> = r.get(2)?;
    let key: String = r.get(3)?;
    let kind = kind_of(r.get(4)?);
    let fid = fid_of(r.get(5)?, r.get(6)?);
    let size: i64 = r.get(7)?;
    let mtime_ns: i64 = r.get(8)?;
    let ctime_ns: i64 = r.get(9)?;
    let exec: bool = r.get(10)?;
    let hash = hash_of(r.get(11)?);
    let birth_ns: Option<i64> = r.get(12)?;
    Ok((|| {
        Ok(LocalRow {
            node: NodeId(uint(node, "node")?),
            parent: parent.map(|p| uint(p, "node").map(NodeId)).transpose()?,
            name: LocalName(name),
            key: NameKey(key),
            kind: kind?,
            file_id: fid?,
            size: uint(size, "size")?,
            mtime_ns,
            ctime_ns,
            exec,
            hash: hash?,
            birth_ns,
        })
    })())
}

// ----- synced -----

/// The columns read for a base.
pub(crate) const SYNCED_COLS: &str = "node, parent, name, is_dir, size, hash, remote_etag, local_volume, local_file_id, local_mtime_ns, exec, trashed, removed_alone, outside_versions";

/// Writes a base.
pub(crate) fn put_synced(tx: &Transaction<'_>, x: &SyncedRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO synced({SYNCED_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(x.node.0, "node")?,
        x.parent.map(|p| int(p.0, "p")).transpose()?,
        x.name,
        kind_code(x.kind),
        int(x.size, "size")?,
        hash_bytes(x.hash.as_ref()),
        x.remote_etag.as_ref().map(|e| e.0.clone()),
        volume_col(x.local_file_id.volume),
        fid_bytes(x.local_file_id),
        x.local_mtime_ns,
        x.exec,
        x.trashed.as_ref().map(|t| t.0.clone()),
        x.removed_alone,
        x.outside_versions,
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a base.
pub(crate) fn read_synced(r: &Row<'_>) -> rusqlite::Result<StoreResult<SyncedRow>> {
    let node: i64 = r.get(0)?;
    let parent: Option<i64> = r.get(1)?;
    let name: String = r.get(2)?;
    let kind = kind_of(r.get(3)?);
    let size: i64 = r.get(4)?;
    let hash = hash_of(r.get(5)?);
    let etag: Option<String> = r.get(6)?;
    let fid = fid_of(r.get(7)?, r.get(8)?);
    let mtime: i64 = r.get(9)?;
    let exec: bool = r.get(10)?;
    let trashed: Option<String> = r.get(11)?;
    let removed_alone: bool = r.get(12)?;
    let outside_versions: bool = r.get(13)?;
    Ok((|| {
        Ok(SyncedRow {
            node: NodeId(uint(node, "node")?),
            parent: parent.map(|p| uint(p, "node").map(NodeId)).transpose()?,
            name,
            kind: kind?,
            size: uint(size, "size")?,
            hash: hash?,
            remote_etag: etag.map(Etag),
            local_file_id: fid?,
            local_mtime_ns: mtime,
            exec,
            trashed: trashed.map(RemoteId),
            removed_alone,
            outside_versions,
        })
    })())
}

// ----- op and transfer -----

/// The columns read for an operation.
pub(crate) const OP_COLS: &str = "id, kind, node, state, attempt, next_try_ns, cond_kind, cond_text, cond_hash, cond_seq, target_parent, target_name, expect_hash, created_ns, counted_in";

/// A condition's columns: its kind, its text, its hash, its sequence number.
type CondCols = (Option<i64>, Option<String>, Option<Vec<u8>>, Option<i64>);

/// A condition as its columns.
fn cond_cols(c: Option<&Condition>) -> StoreResult<CondCols> {
    Ok(match c {
        None => (None, None, None, None),
        Some(Condition::IfMatch(e)) => (Some(0), Some(e.0.clone()), None, None),
        Some(Condition::IfHash(h)) => (Some(1), None, Some(h.0.to_vec()), None),
        Some(Condition::IfNoneMatch) => (Some(2), None, None, None),
        Some(Condition::IfSeq(s)) => (Some(3), None, None, Some(int(*s, "condition seq")?)),
        Some(Condition::UnchangedSince(c)) => (Some(4), Some(c.0.clone()), None, None),
    })
}

fn cond_of(
    k: Option<i64>,
    t: Option<String>,
    h: Option<Vec<u8>>,
    s: Option<i64>,
) -> StoreResult<Option<Condition>> {
    Ok(match k {
        None => None,
        Some(0) => Some(Condition::IfMatch(Etag(
            t.ok_or_else(|| corrupt("condition"))?,
        ))),
        Some(1) => Some(Condition::IfHash(
            hash_of(h)?.ok_or_else(|| corrupt("condition"))?,
        )),
        Some(2) => Some(Condition::IfNoneMatch),
        Some(3) => Some(Condition::IfSeq(uint(
            s.ok_or_else(|| corrupt("condition"))?,
            "condition seq",
        )?)),
        Some(4) => Some(Condition::UnchangedSince(Cursor(
            t.ok_or_else(|| corrupt("condition"))?,
        ))),
        Some(_) => return Err(corrupt("condition")),
    })
}

/// Writes an operation.
pub(crate) fn put_op(tx: &Transaction<'_>, o: &OpRow) -> StoreResult<()> {
    let (ck, ct, ch, cs) = cond_cols(o.condition.as_ref())?;
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO op({OP_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(o.id.0, "id")?,
        i64::from(o.kind.code()),
        int(o.node.0, "node")?,
        i64::from(o.state.code()),
        i64::from(o.attempt),
        o.next_try_ns,
        ck,
        ct,
        ch,
        cs,
        o.target_parent.map(|p| int(p.0, "p")).transpose()?,
        o.target_name,
        hash_bytes(o.expect_hash.as_ref()),
        o.created_ns,
        o.counted_in.as_ref().map(|m| m.0.as_str()),
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads an operation.
pub(crate) fn read_op(r: &Row<'_>) -> rusqlite::Result<StoreResult<OpRow>> {
    let id: i64 = r.get(0)?;
    let kind: i64 = r.get(1)?;
    let node: i64 = r.get(2)?;
    let state: i64 = r.get(3)?;
    let attempt: i64 = r.get(4)?;
    let next: Option<i64> = r.get(5)?;
    let cond = cond_of(r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?);
    let tp: Option<i64> = r.get(10)?;
    let tn: Option<String> = r.get(11)?;
    let eh = hash_of(r.get(12)?);
    let created: i64 = r.get(13)?;
    let counted_in: Option<String> = r.get(14)?;
    Ok((|| {
        Ok(OpRow {
            id: OpId(uint(id, "id")?),
            kind: OpKind::from_code(small(kind, "kind code")?).ok_or_else(|| corrupt("op kind"))?,
            node: NodeId(uint(node, "node")?),
            state: OpState::from_code(small(state, "state code")?)
                .ok_or_else(|| corrupt("op state"))?,
            attempt: small(attempt, "attempt")?,
            next_try_ns: next,
            condition: cond?,
            target_parent: tp.map(|p| uint(p, "node").map(NodeId)).transpose()?,
            target_name: tn,
            expect_hash: eh?,
            created_ns: created,
            counted_in: counted_in.map(MountId),
        })
    })())
}

/// The columns read for a transfer.
pub(crate) const TRANSFER_COLS: &str =
    "op, temp, upload_id, total, chunk_size, done, expect_etag, new_volume, new_file_id, aside";

/// Writes a transfer.
pub(crate) fn put_transfer(tx: &Transaction<'_>, t: &TransferRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO transfer({TRANSFER_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(t.op.0, "op")?,
        t.temp.as_ref().map(LocalPath::encode),
        t.upload_id,
        int(t.total, "total")?,
        int(t.chunk_size, "chunk size")?,
        int(t.done, "done")?,
        t.expect_etag.as_ref().map(|e| e.0.clone()),
        t.new_file_id.map(|f| volume_col(f.volume)),
        t.new_file_id.map(fid_bytes),
        t.aside.as_ref().map(LocalPath::encode),
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a transfer.
pub(crate) fn read_transfer(r: &Row<'_>) -> rusqlite::Result<StoreResult<TransferRow>> {
    let op: i64 = r.get(0)?;
    let temp: Option<Vec<u8>> = r.get(1)?;
    let upload: Option<String> = r.get(2)?;
    let total: i64 = r.get(3)?;
    let cs: i64 = r.get(4)?;
    let done: i64 = r.get(5)?;
    let etag: Option<String> = r.get(6)?;
    let nv: Option<i64> = r.get(7)?;
    let nf: Option<Vec<u8>> = r.get(8)?;
    let aside: Option<Vec<u8>> = r.get(9)?;
    Ok((|| {
        let new_file_id = match (nv, nf) {
            (Some(v), Some(f)) => Some(fid_of(v, f)?),
            _ => None,
        };
        Ok(TransferRow {
            op: OpId(uint(op, "op")?),
            temp: temp.map(|t| LocalPath::decode(&t)),
            upload_id: upload,
            total: uint(total, "total")?,
            chunk_size: uint(cs, "cs")?,
            done: uint(done, "done")?,
            expect_etag: etag.map(Etag),
            new_file_id,
            aside: aside.map(|a| LocalPath::decode(&a)),
        })
    })())
}

// ----- swap members -----

/// The columns read for a member of a `SwapRemote`.
pub(crate) const SWAP_COLS: &str = "op, ord, node, step, from_parent, from_name, to_parent, to_name, cond_kind, cond_text, cond_hash, cond_seq, at, verify";

/// Writes a member of a `SwapRemote`.
pub(crate) fn put_swap_member(tx: &Transaction<'_>, m: &SwapMemberRow) -> StoreResult<()> {
    let (ck, ct, ch, cs) = cond_cols(m.condition.as_ref())?;
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO swap_member({SWAP_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(m.op.0, "op")?,
        i64::from(m.ord),
        int(m.node.0, "node")?,
        i64::from(m.step.code()),
        m.from_parent.map(|p| int(p.0, "p")).transpose()?,
        m.from_name,
        m.to_parent.map(|p| int(p.0, "p")).transpose()?,
        m.to_name,
        ck,
        ct,
        ch,
        cs,
        i64::from(m.at.code()),
        m.verify,
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a member of a `SwapRemote`.
pub(crate) fn read_swap_member(r: &Row<'_>) -> rusqlite::Result<StoreResult<SwapMemberRow>> {
    let op: i64 = r.get(0)?;
    let ord: i64 = r.get(1)?;
    let node: i64 = r.get(2)?;
    let step: i64 = r.get(3)?;
    let from_parent: Option<i64> = r.get(4)?;
    let from_name: Option<String> = r.get(5)?;
    let to_parent: Option<i64> = r.get(6)?;
    let to_name: String = r.get(7)?;
    let (ck, ct, ch, cs) = (r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?);
    let at: i64 = r.get(12)?;
    let verify: bool = r.get(13)?;
    Ok((|| {
        Ok(SwapMemberRow {
            op: OpId(uint(op, "op")?),
            ord: u32::try_from(ord).map_err(|_| corrupt("swap member order"))?,
            node: NodeId(uint(node, "node")?),
            step: u8::try_from(step)
                .ok()
                .and_then(SwapStep::from_code)
                .ok_or_else(|| corrupt("swap step"))?,
            from_parent: from_parent
                .map(|p| uint(p, "node").map(NodeId))
                .transpose()?,
            from_name,
            to_parent: to_parent.map(|p| uint(p, "node").map(NodeId)).transpose()?,
            to_name,
            condition: cond_of(ck, ct, ch, cs)?,
            at: u8::try_from(at)
                .ok()
                .and_then(SwapAt::from_code)
                .ok_or_else(|| corrupt("swap place"))?,
            verify,
        })
    })())
}

// ----- problem, recovered, conflict -----

/// The columns read for a problem.
pub(crate) const PROBLEM_COLS: &str =
    "subject_kind, subject, kind, reason, first_ns, last_ns, count";

/// A node subject's key bytes.
pub(crate) fn node_subject(n: NodeId) -> Vec<u8> {
    n.0.to_be_bytes().to_vec()
}

/// A subject as (kind, key) columns.
pub(crate) fn subject_cols(s: &Subject) -> (i64, Vec<u8>) {
    match s {
        Subject::Node(n) => (0, node_subject(*n)),
        Subject::Path(p) => (1, p.encode()),
    }
}

/// Writes a problem.
pub(crate) fn put_problem(tx: &Transaction<'_>, p: &ProblemRow) -> StoreResult<()> {
    let (k, b) = subject_cols(&p.subject);
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO problem({PROBLEM_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
    ))
    .map_err(sql_err)?
    .execute(params![
        k,
        b,
        i64::from(p.kind.code()),
        p.reason,
        p.first_ns,
        p.last_ns,
        i64::from(p.count),
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a problem.
pub(crate) fn read_problem(r: &Row<'_>) -> rusqlite::Result<StoreResult<ProblemRow>> {
    let sk: i64 = r.get(0)?;
    let sb: Vec<u8> = r.get(1)?;
    let kind: i64 = r.get(2)?;
    let reason: String = r.get(3)?;
    let first: i64 = r.get(4)?;
    let last: i64 = r.get(5)?;
    let count: i64 = r.get(6)?;
    Ok((|| {
        let subject = match sk {
            0 => {
                let a: [u8; 8] = sb.try_into().map_err(|_| corrupt("problem subject"))?;
                Subject::Node(NodeId(u64::from_be_bytes(a)))
            }
            1 => Subject::Path(LocalPath::decode(&sb)),
            _ => return Err(corrupt("problem subject")),
        };
        Ok(ProblemRow {
            subject,
            kind: ProblemKind::from_code(small(kind, "kind code")?)
                .ok_or_else(|| corrupt("problem kind"))?,
            reason,
            first_ns: first,
            last_ns: last,
            count: small(count, "count")?,
        })
    })())
}

/// The columns read for a recovered file's record.
pub(crate) const RECOVERED_COLS: &str = "id, original, place, hash, size, at_ns";

/// Writes a recovered file's record.
pub(crate) fn put_recovered(tx: &Transaction<'_>, r: &RecoveredRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO recovered({RECOVERED_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(r.id.0, "id")?,
        r.original.encode(),
        r.place.encode(),
        hash_bytes(r.hash.as_ref()),
        int(r.size, "size")?,
        r.at_ns,
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a recovered file's record.
pub(crate) fn read_recovered(r: &Row<'_>) -> rusqlite::Result<StoreResult<RecoveredRow>> {
    let id: i64 = r.get(0)?;
    let original: Vec<u8> = r.get(1)?;
    let place: Vec<u8> = r.get(2)?;
    let hash = hash_of(r.get(3)?);
    let size: i64 = r.get(4)?;
    let at: i64 = r.get(5)?;
    Ok((|| {
        Ok(RecoveredRow {
            id: RecoveredId(uint(id, "id")?),
            original: LocalPath::decode(&original),
            place: LocalPath::decode(&place),
            hash: hash?,
            size: uint(size, "size")?,
            at_ns: at,
        })
    })())
}

/// The columns read for a conflict record.
pub(crate) const CONFLICT_COLS: &str = "id, node, copy, hash, name, at_ns";

/// Writes a conflict record.
pub(crate) fn put_conflict(tx: &Transaction<'_>, c: &ConflictRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO conflict({CONFLICT_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
    ))
    .map_err(sql_err)?
    .execute(params![
        int(c.id.0, "id")?,
        int(c.node.0, "node")?,
        int(c.copy.0, "copy")?,
        hash_bytes(c.hash.as_ref()),
        c.name,
        c.at_ns,
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a conflict record.
pub(crate) fn read_conflict(r: &Row<'_>) -> rusqlite::Result<StoreResult<ConflictRow>> {
    let id: i64 = r.get(0)?;
    let node: i64 = r.get(1)?;
    let copy: i64 = r.get(2)?;
    let hash = hash_of(r.get(3)?);
    let name: String = r.get(4)?;
    let at: i64 = r.get(5)?;
    Ok((|| {
        Ok(ConflictRow {
            id: ConflictId(uint(id, "id")?),
            node: NodeId(uint(node, "node")?),
            copy: NodeId(uint(copy, "copy")?),
            hash: hash?,
            name,
            at_ns: at,
        })
    })())
}

// ----- folder_list -----

/// The columns read for a pending folder listing.
pub(crate) const FOLDER_LIST_COLS: &str = "mount, folder, page";

/// Writes a pending folder listing.
pub(crate) fn put_folder_list(tx: &Transaction<'_>, f: &FolderListRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO folder_list({FOLDER_LIST_COLS}) VALUES (?1, ?2, ?3)"
    ))
    .map_err(sql_err)?
    .execute(params![f.mount.0, f.folder.0, f.page])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a pending folder listing.
pub(crate) fn read_folder_list(r: &Row<'_>) -> rusqlite::Result<StoreResult<FolderListRow>> {
    let mount: String = r.get(0)?;
    let folder: String = r.get(1)?;
    let page: Option<String> = r.get(2)?;
    Ok(Ok(FolderListRow {
        mount: MountId(mount),
        folder: RemoteId(folder),
        page,
    }))
}

// ----- mass_count -----

/// The columns read for a mass-change count.
pub(crate) const MASS_COUNT_COLS: &str =
    "mount, side, count, examples, quiet_boot, quiet_mono, quiet_ns, quiet_wall";

/// The stable code of a side.
pub(crate) fn side_code(s: Side) -> i64 {
    match s {
        Side::Local => 0,
        Side::Remote => 1,
    }
}

fn side_of(c: i64) -> StoreResult<Side> {
    match c {
        0 => Ok(Side::Local),
        1 => Ok(Side::Remote),
        _ => Err(corrupt("side")),
    }
}

/// A list of texts as one value: each one's length in four big-endian
/// bytes, then its bytes. Any text, an empty one included, comes back as
/// it went in.
fn texts_bytes(texts: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for t in texts {
        // Example paths are short; a text over 4 GiB cannot be shown.
        let len = u32::try_from(t.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&t.as_bytes()[..len as usize]);
    }
    out
}

fn texts_of(b: &[u8]) -> StoreResult<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = b;
    while !rest.is_empty() {
        let (len, tail) = rest
            .split_at_checked(4)
            .ok_or_else(|| corrupt("examples"))?;
        let len = u32::from_be_bytes(len.try_into().map_err(|_| corrupt("examples"))?) as usize;
        let (text, tail) = tail
            .split_at_checked(len)
            .ok_or_else(|| corrupt("examples"))?;
        out.push(String::from_utf8(text.to_vec()).map_err(|_| corrupt("examples"))?);
        rest = tail;
    }
    Ok(out)
}

/// Writes a mass-change count.
pub(crate) fn put_mass_count(tx: &Transaction<'_>, c: &MassCountRow) -> StoreResult<()> {
    tx.prepare_cached(&format!(
        "INSERT OR REPLACE INTO mass_count({MASS_COUNT_COLS}) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
    ))
    .map_err(sql_err)?
    .execute(params![
        c.mount.0,
        side_code(c.side),
        int(c.count, "count")?,
        texts_bytes(&c.examples),
        c.quiet.as_ref().map(|q| q.boot_id.clone()),
        c.quiet
            .as_ref()
            .map(|q| int(q.monotonic_ns, "monotonic ns"))
            .transpose()?,
        c.quiet
            .as_ref()
            .map(|q| int(q.quiet_ns, "quiet ns"))
            .transpose()?,
        c.quiet.as_ref().map(|q| q.wall_ns),
    ])
    .map_err(sql_err)
    .map(|_| ())
}

/// Reads a mass-change count.
pub(crate) fn read_mass_count(r: &Row<'_>) -> rusqlite::Result<StoreResult<MassCountRow>> {
    let mount: String = r.get(0)?;
    let side: i64 = r.get(1)?;
    let count: i64 = r.get(2)?;
    let examples: Vec<u8> = r.get(3)?;
    let boot: Option<String> = r.get(4)?;
    let mono: Option<i64> = r.get(5)?;
    let quiet_ns: Option<i64> = r.get(6)?;
    let wall: Option<i64> = r.get(7)?;
    Ok((|| {
        // All four or none: a reading in part is a corrupt row, never
        // filled in with a guess.
        let quiet = match (boot, mono, quiet_ns, wall) {
            (Some(boot_id), Some(m), Some(q), Some(wall_ns)) => Some(QuietStamp {
                boot_id,
                monotonic_ns: uint(m, "m")?,
                quiet_ns: uint(q, "q")?,
                wall_ns,
            }),
            (None, None, None, None) => None,
            _ => return Err(corrupt("quiet reading")),
        };
        Ok(MassCountRow {
            mount: MountId(mount),
            side: side_of(side)?,
            count: uint(count, "count")?,
            examples: texts_of(&examples)?,
            quiet,
        })
    })())
}
